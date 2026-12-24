use crate::{
    Lab, MIN_SIDE,
    editor::{self, Dock, Editor, Tool},
};
use bevy::{
    camera::{RenderTarget, ScalingMode},
    input::mouse::{AccumulatedMouseScroll, MouseScrollUnit},
    prelude::*,
    reflect::TypePath,
    render::render_resource::{AsBindGroup, TextureFormat},
    shader::ShaderRef,
};

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct Glass {
    #[texture(0)]
    #[sampler(1)]
    scene: Handle<Image>,
}
impl UiMaterial for Glass {
    fn fragment_shader() -> ShaderRef {
        "glass.wgsl".into()
    }
}
#[derive(Component)]
pub struct Panel;
#[derive(Resource)]
pub struct Backdrop(Handle<Image>);
pub const SIZE: Vec2 = Vec2::new(250., 702.);
// Full-size macOS content includes the native title bar, in logical points.
const TITLE_BAR_HEIGHT: f32 = if cfg!(target_os = "macos") { 32. } else { 0. };

pub fn cameras(
    mut c: Commands,
    primary: Single<(Entity, &Window), With<bevy::window::PrimaryWindow>>,
    #[cfg(target_os = "macos")] _main_thread: bevy::ecs::system::NonSendMarker,
    mut images: ResMut<Assets<Image>>,
    mut glass: ResMut<Assets<Glass>>,
    panel: Single<Entity, With<Panel>>,
    dock: Single<Entity, With<Dock>>,
) {
    let scene = images.add(target(primary.1));
    c.spawn((
        Camera3d::default(),
        Camera {
            order: -1,
            ..default()
        },
        RenderTarget::Image(scene.clone().into()),
        Projection::Orthographic(OrthographicProjection::default_3d()),
    ));
    // Let the native blur show through both the scene and the title bar.
    #[cfg(target_os = "macos")]
    bevy::winit::WINIT_WINDOWS.with_borrow(|windows| {
        if let Some(native) = windows.get_window(primary.0) {
            native.set_blur(true);
        }
    });
    c.spawn((Camera2d, IsDefaultUiCamera));
    c.spawn((
        ImageNode::new(scene.clone()),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        GlobalZIndex(-10),
        Pickable::IGNORE,
    ));
    c.insert_resource(Backdrop(scene.clone()));
    c.entity(*dock).insert(MaterialNode(glass.add(Glass {
        scene: scene.clone(),
    })));
    c.entity(*panel)
        .insert(MaterialNode(glass.add(Glass { scene })));
}
fn target(window: &Window) -> Image {
    Image::new_target_texture(
        window.physical_width().max(1),
        window.physical_height().max(1),
        TextureFormat::Rgba8UnormSrgb,
        None,
    )
}
pub fn resize(window: Single<&Window>, scene: Res<Backdrop>, mut images: ResMut<Assets<Image>>) {
    if window.physical_size().min_element() > 0
        && let Some(img) = images.get(&scene.0)
        && img.size() != window.physical_size()
    {
        *images.get_mut(&scene.0).unwrap() = target(&window);
    }
}
enum Drag {
    Panel(Vec2),
    Pending(Vec2),
    Paint(Option<usize>, Tool),
    Orbit,
    Pan,
}
pub struct Rig {
    side: usize,
    yaw: f32,
    tilt: f32,
    zoom: f32,
    pan: Vec3,
    previous: Vec2,
    drag: Option<Drag>,
    panel: Vec2,
    hidden: bool,
}
impl Default for Rig {
    fn default() -> Self {
        Self {
            side: MIN_SIDE,
            yaw: 0.46,
            tilt: 0.86,
            zoom: 1.,
            pan: Vec3::ZERO,
            previous: Vec2::ZERO,
            drag: None,
            panel: Vec2::new(24., TITLE_BAR_HEIGHT + 24.),
            hidden: false,
        }
    }
}
impl Rig {
    // Once the pointer crosses the threshold, returning to the starting
    // position must not turn an orbit into a flag placement.
    fn drag_delta(&mut self, pos: Vec2) -> Vec2 {
        if let Some(Drag::Pending(start)) = self.drag {
            if pos.distance(start) < 4. {
                return Vec2::ZERO;
            }
            self.drag = Some(Drag::Orbit);
            return pos - start;
        }
        pos - self.previous
    }

    fn motion(&mut self, keys: &ButtonInput<KeyCode>, dt: f32, delta: Vec2, scale: f32) {
        use KeyCode::*;
        let axis = |a, b| (keys.pressed(a) as i32 - keys.pressed(b) as i32) as f32;
        self.yaw += dt * axis(KeyE, KeyQ);
        self.tilt += dt * axis(ArrowUp, ArrowDown);
        let mut pan = Vec2::new(axis(KeyD, KeyA), axis(KeyS, KeyW)) * dt * 10. * self.side as f32
            / MIN_SIDE as f32
            / self.zoom;
        match self.drag {
            Some(Drag::Orbit) => {
                self.yaw -= delta.x * 0.006;
                self.tilt += delta.y * 0.005;
            }
            Some(Drag::Pan) => pan -= delta * scale / Vec2::new(1., self.tilt.sin()),
            _ => {}
        }
        self.tilt = self.tilt.clamp(0.18, 1.55);
        self.pan = (self.pan + Quat::from_rotation_y(self.yaw) * Vec3::new(pan.x, 0., pan.y))
            .clamp_length_max(self.side as f32 * 0.875);
    }
}
#[derive(bevy::ecs::system::SystemParam)]
pub struct Controls<'w, 's> {
    rig: Local<'s, Rig>,
    #[cfg(target_os = "macos")]
    hands: Local<'s, crate::gestures::Hands>,
    code: ResMut<'w, crate::code::Code>,
    editor: ResMut<'w, Editor>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
    scroll: Res<'w, AccumulatedMouseScroll>,
    time: Res<'w, Time>,
}
type Floating = Or<(With<Dock>, With<Panel>)>;
pub fn navigate(
    input: Controls,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform, &mut Transform, &mut Projection), With<Camera3d>>,
    mut panels: Query<(&mut Node, Option<&Dock>), Floating>,
    mut ui: ResMut<UiScale>,
    mut lab: ResMut<Lab>,
    #[cfg(target_os = "macos")] mut status: Single<&mut Text, With<crate::gestures::Status>>,
) {
    let Controls {
        mut rig,
        #[cfg(target_os = "macos")]
        mut hands,
        keys,
        mut editor,
        mut code,
        mouse,
        scroll,
        time,
    } = input;
    use KeyCode::*;
    let (cam, global, mut tr, mut proj) = camera.into_inner();
    let size = window.size();
    if size.min_element() < 1. {
        return;
    }
    let s = ((size.y - TITLE_BAR_HEIGHT - 32.) / SIZE.y)
        .min(size.x / 1130.)
        .clamp(0.35, 1.);
    if ui.0 != s {
        ui.0 = s;
    }
    if keys.just_pressed(KeyH) {
        rig.hidden = !rig.hidden;
        rig.drag = None
    }
    if keys.just_pressed(KeyX) {
        code.pos = None;
        *rig = Rig::default()
    }
    let side = lab.map.side();
    let ratio = side as f32 / MIN_SIDE as f32;
    if rig.side != side {
        rig.side = side;
        rig.pan = Vec3::ZERO;
        rig.zoom = 1.;
        rig.drag = None;
        editor.end();
    }
    let display = if rig.hidden {
        Display::None
    } else {
        Display::Flex
    };
    let pos = window.cursor_position().unwrap_or(rig.previous);
    let gap = if rig.hidden {
        0.
    } else {
        (SIZE.x * s + 28.).min(size.x * 0.48)
    };
    let dock = Vec2::new(
        (size.x + gap - editor::SIZE.x * s) * 0.5,
        TITLE_BAR_HEIGHT + 14. * s,
    );
    let on_panel = !rig.hidden && Rect::from_corners(rig.panel, rig.panel + SIZE * s).contains(pos);
    code.hidden = rig.hidden;
    let code_size = crate::code::SIZE * s;
    let min = Vec2::new(8., TITLE_BAR_HEIGHT + 8.);
    let max = (size - code_size - 8.).max(min);
    let mut origin = code.pos.unwrap_or(max).clamp(min, max);
    let on_code =
        code.open && !rig.hidden && Rect::from_corners(origin, origin + code_size).contains(pos);
    if !mouse.pressed(MouseButton::Left) || !code.open || rig.hidden {
        code.drag = None;
    } else if mouse.just_pressed(MouseButton::Left) && on_code && pos.y < origin.y + 45. * s {
        code.drag = Some(pos - origin);
    }
    if let Some(offset) = code.drag {
        origin = (pos - offset).clamp(min, max);
    }
    if code.open || code.pos.is_none() {
        code.pos = Some(origin);
    }
    let over = on_code
        || code.drag.is_some()
        || pos.y < TITLE_BAR_HEIGHT
        || on_panel
        || (!rig.hidden && Rect::from_corners(dock, dock + editor::SIZE * s).contains(pos));
    let left = MouseButton::Left;
    let middle = MouseButton::Middle;
    if window.cursor_position().is_some()
        && (mouse.just_pressed(left) || mouse.just_pressed(middle))
    {
        rig.previous = pos;
        rig.drag = if over {
            (!on_code && on_panel && pos.y < rig.panel.y + 46. * s)
                .then_some(Drag::Panel(pos - rig.panel))
        } else if mouse.pressed(middle) || keys.pressed(ShiftLeft) || keys.pressed(ShiftRight) {
            Some(Drag::Pan)
        } else {
            if keys.pressed(AltLeft) || keys.pressed(AltRight) {
                Some(Drag::Orbit)
            } else if editor.tool.brush() {
                editor.end();
                Some(Drag::Paint(None, editor.tool))
            } else {
                Some(Drag::Pending(pos))
            }
        };
    }
    let delta = rig.drag_delta(pos);
    if let Some(Drag::Panel(offset)) = rig.drag {
        rig.panel = pos - offset
    }
    let min_panel = Vec2::new(8., TITLE_BAR_HEIGHT + 8.);
    rig.panel = rig
        .panel
        .clamp(min_panel, (size - SIZE * s - 8.).max(min_panel));
    for (mut node, is_dock) in &mut panels {
        let loc = if is_dock.is_some() { dock } else { rig.panel };
        node.display = display;
        node.left = px(loc.x / s);
        node.top = px(loc.y / s);
    }
    let click = mouse.just_released(left) && matches!(rig.drag, Some(Drag::Pending(_)));
    rig.previous = pos;
    let dt = time.delta_secs();
    let wheel = if over {
        0.
    } else {
        scroll.delta.y
            * match scroll.unit {
                MouseScrollUnit::Line => 0.12,
                MouseScrollUnit::Pixel => 0.003,
            }
    };
    let zoom_key = (keys.pressed(Equal) as i32 - keys.pressed(Minus) as i32) as f32;
    rig.zoom = (rig.zoom * (wheel + zoom_key * dt).exp()).clamp(0.5, 5. * ratio);
    if keys.just_pressed(KeyX) {
        *proj = Projection::Orthographic(OrthographicProjection::default_3d());
    } else if keys.just_pressed(KeyP) {
        *proj = match *proj {
            Projection::Orthographic(_) => {
                Projection::Perspective(PerspectiveProjection::default())
            }
            _ => Projection::Orthographic(OrthographicProjection::default_3d()),
        };
    }
    let reserved_top =
        (TITLE_BAR_HEIGHT + if rig.hidden { 0. } else { 108. * s }).min(size.y * 0.45);
    // Leave the board visible beside the source when the panel sits on the right.
    let right = if code.open && !rig.hidden && origin.x > gap + size.x * 0.18 {
        size.x - origin.x
    } else {
        0.
    };
    let height = (20. / (1. - reserved_top / size.y)).max(23. * size.y / (size.x - gap - right))
        * ratio
        / rig.zoom;
    #[cfg(target_os = "macos")]
    {
        use crate::gestures::Mode;
        let available = window.focused
            && rig.drag.is_none()
            && code.drag.is_none()
            && !mouse.pressed(left)
            && !mouse.pressed(middle)
            && !keys.just_pressed(KeyX);
        let motion = hands.poll(keys.just_pressed(Slash), available, dt);
        if status.0 != hands.message {
            hands.message.clone_into(&mut status.0);
        }
        if let Some((mode, movement)) = motion {
            // Reuse the same axes, zoom compensation and limits as pointer drags.
            rig.drag = Some(match mode {
                Mode::Pan => Drag::Pan,
                Mode::Orbit => Drag::Orbit,
            });
            let pixels = movement * size.y * 1.6;
            rig.motion(&keys, dt, pixels, height / size.y);
            rig.drag = None;
        } else {
            rig.motion(&keys, dt, delta, height / size.y);
        }
    }
    #[cfg(not(target_os = "macos"))]
    rig.motion(&keys, dt, delta, height / size.y);
    let rot = Quat::from_rotation_y(rig.yaw);
    let center = (side as f32 - 1.) * 0.5;
    let focus = Vec3::new(center, 0., center) + rig.pan
        - rot * Vec3::Z * (reserved_top * 0.5 * height / size.y / rig.tilt.sin())
        - rot * Vec3::X * ((gap - right) * 0.5 * height / size.y);
    let distance = match &mut *proj {
        Projection::Perspective(p) => {
            p.fov = 0.65;
            p.far = 5000.;
            height * 0.6 / (p.fov * 0.5).tan()
        }
        _ => 42. * ratio,
    };
    *tr = Transform::from_translation(
        focus + rot * Vec3::new(0., rig.tilt.sin(), rig.tilt.cos()) * distance,
    )
    .looking_at(focus, Vec3::Y);
    if let Projection::Orthographic(o) = &mut *proj {
        o.scaling_mode = ScalingMode::FixedVertical {
            viewport_height: height,
        }
    }
    editor.hover = None;
    if !over
        && window.cursor_position().is_some()
        && let Ok(ray) = cam.viewport_to_world(
            global,
            pos * cam.logical_viewport_size().unwrap_or(size) / size,
        )
        && let Some(hit) = ray.plane_intersection_point(Vec3::ZERO, InfinitePlane3d::new(Vec3::Y))
    {
        editor.hover = lab.map.cell(hit);
    }
    if let Some(i) = editor.hover {
        if let Some(Drag::Paint(last, t)) = &mut rig.drag {
            let a = lab.map.point(last.unwrap_or(i));
            let b = lab.map.point(i);
            let steps = (a.distance(b) * 2.).ceil().max(1.) as usize;
            for j in 1..=steps {
                if let Some(k) = lab.map.cell(a.lerp(b, j as f32 / steps as f32)) {
                    editor.paint(&mut lab, k, *t)
                }
            }
            *last = Some(i);
        } else if click || mouse.just_pressed(MouseButton::Right) {
            let t = if click {
                editor.tool
            } else {
                match lab.map[i] {
                    0 => Tool::Water,
                    6 | 3 => Tool::Grass,
                    _ => Tool::Tree,
                }
            };
            editor.end();
            editor.paint(&mut lab, i, t);
            editor.end();
        }
    } else if let Some(Drag::Paint(last, _)) = &mut rig.drag {
        *last = None;
    }
    if !mouse.pressed(left) && !mouse.pressed(middle) {
        rig.drag = None
    }
    if !mouse.pressed(left) {
        editor.end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dragging_back_does_not_move_flag() {
        let mut rig = Rig {
            drag: Some(Drag::Pending(Vec2::ZERO)),
            ..default()
        };
        assert_eq!(rig.drag_delta(Vec2::ONE), Vec2::ZERO);
        assert!(matches!(rig.drag, Some(Drag::Pending(_))));
        rig.drag_delta(Vec2::splat(24.));
        rig.drag_delta(Vec2::ZERO);
        assert!(matches!(rig.drag, Some(Drag::Orbit)));
    }
    #[test]
    fn orbit_and_camera_relative_pan() {
        let keys = ButtonInput::default();
        let mut rig = Rig {
            drag: Some(Drag::Orbit),
            ..default()
        };
        let yaw = rig.yaw;
        rig.motion(&keys, 0., Vec2::new(20., 500.), 0.025);
        assert!(rig.yaw < yaw && rig.tilt < std::f32::consts::FRAC_PI_2);
        rig.drag = Some(Drag::Pan);
        rig.motion(&keys, 0., Vec2::new(40., 0.), 0.025);
        let right = Quat::from_rotation_y(rig.yaw) * Vec3::X;
        assert!((rig.pan + right).length() < 0.001);
    }
}
