use crate::{
    Lab, MIN_SIDE,
    editor::{Editor, Tool},
};
use bevy::{
    camera::{RenderTarget, ScalingMode},
    input::mouse::{AccumulatedMouseScroll, MouseScrollUnit},
    prelude::*,
    render::render_resource::TextureFormat,
    ui_widgets::{
        Slider, SliderPrecision, SliderRange, SliderThumb, SliderValue, TrackClick,
        slider_self_update,
    },
};

#[derive(Component)]
pub struct Panel;
#[derive(Resource)]
pub struct Backdrop(Handle<Image>);
pub const SIZE: Vec2 = Vec2::new(440., 736.);
const SIDEBAR_MARGIN: f32 = 16.;
const DEFAULT_FOV: f32 = 30_f32.to_radians();
const FOV_THUMB_SIZE: f32 = 12.;
// Full-size macOS content includes the native title bar, in logical points.
const TITLE_BAR_HEIGHT: f32 = if cfg!(target_os = "macos") { 32. } else { 0. };

#[derive(Component)]
pub(crate) struct FovSlider;

#[derive(Component)]
pub(crate) struct FovLabel;

pub fn spawn_fov(row: &mut ChildSpawnerCommands) {
    row.spawn(Node {
        align_items: AlignItems::Center,
        column_gap: px(8),
        flex_shrink: 0.,
        ..default()
    })
    .with_children(|row| {
        row.spawn((
            FovLabel,
            Text::default(),
            TextFont::from_font_size(13.),
            TextColor(crate::WHITE_MUTED),
            Node {
                width: px(64),
                ..default()
            },
        ));
        row.spawn((
            FovSlider,
            Name::new("Field of view"),
            Slider {
                track_click: TrackClick::Snap,
                ..default()
            },
            SliderValue(DEFAULT_FOV.to_degrees()),
            SliderRange::new(30., 110.),
            SliderPrecision(0),
            Node {
                width: px(132),
                height: px(20),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .observe(slider_self_update)
        .with_children(|slider| {
            slider.spawn((
                Node {
                    height: px(4),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BackgroundColor(Color::srgba(1., 1., 1., 0.24)),
                Pickable::IGNORE,
            ));
            slider
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(0),
                        right: px(FOV_THUMB_SIZE),
                        top: px(4),
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_child((
                    SliderThumb,
                    Node {
                        position_type: PositionType::Absolute,
                        width: px(FOV_THUMB_SIZE),
                        height: px(FOV_THUMB_SIZE),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BackgroundColor(crate::WHITE),
                ));
        });
    });
}

pub fn display_fov(
    slider: Query<(&SliderValue, &SliderRange), (With<FovSlider>, Changed<SliderValue>)>,
    mut label: Single<&mut Text, With<FovLabel>>,
    mut thumb: Single<&mut Node, With<SliderThumb>>,
) {
    if let Ok((value, range)) = slider.single() {
        label.0 = format!("FOV {:.0}°", value.0);
        thumb.left = percent(range.thumb_position(value.0) * 100.);
    }
}

pub fn cameras(
    mut c: Commands,
    primary: Single<&Window, With<bevy::window::PrimaryWindow>>,
    mut images: ResMut<Assets<Image>>,
) {
    let scene = images.add(target(&primary));
    c.spawn((
        Camera3d::default(),
        Camera {
            order: -1,
            ..default()
        },
        RenderTarget::Image(scene.clone().into()),
        Projection::Orthographic(OrthographicProjection::default_3d()),
    ));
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
    c.insert_resource(Backdrop(scene));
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
    editor: ResMut<'w, Editor>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
    scroll: Res<'w, AccumulatedMouseScroll>,
    time: Res<'w, Time>,
    fov: Single<'w, 's, Ref<'static, SliderValue>, With<FovSlider>>,
}
pub fn navigate(
    input: Controls,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform, &mut Transform, &mut Projection), With<Camera3d>>,
    mut panel: Single<&mut Node, With<Panel>>,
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
        mouse,
        scroll,
        time,
        fov,
    } = input;
    use KeyCode::*;
    let (cam, global, mut tr, mut proj) = camera.into_inner();
    let size = window.size();
    if size.min_element() < 1. {
        return;
    }
    let s = ((size.y - TITLE_BAR_HEIGHT - 2. * SIDEBAR_MARGIN) / SIZE.y)
        .min(size.x / 1000.)
        .clamp(0.1, 1.);
    if ui.0 != s {
        ui.0 = s;
    }
    if keys.just_pressed(KeyH) {
        rig.hidden = !rig.hidden;
        rig.drag = None
    }
    if keys.just_pressed(KeyX) {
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
    let panel_origin = Vec2::new(SIDEBAR_MARGIN, TITLE_BAR_HEIGHT + SIDEBAR_MARGIN);
    panel.display = if rig.hidden {
        Display::None
    } else {
        Display::Flex
    };
    panel.left = px(panel_origin.x / s);
    panel.top = px(panel_origin.y / s);
    panel.bottom = px(SIDEBAR_MARGIN / s);
    let pos = window.cursor_position().unwrap_or(rig.previous);
    let panel_size = Vec2::new(
        SIZE.x * s,
        (size.y - panel_origin.y - SIDEBAR_MARGIN).max(0.),
    );
    let panel_edge = panel_origin + panel_size;
    let gap = if rig.hidden {
        0.
    } else {
        (panel_edge.x + SIDEBAR_MARGIN).min(size.x * 0.48)
    };
    let over = pos.y < TITLE_BAR_HEIGHT
        || (!rig.hidden && Rect::from_corners(panel_origin, panel_edge).contains(pos));
    let left = MouseButton::Left;
    let middle = MouseButton::Middle;
    if window.cursor_position().is_some()
        && (mouse.just_pressed(left) || mouse.just_pressed(middle))
    {
        rig.previous = pos;
        rig.drag = if over {
            None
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
    if keys.just_pressed(KeyX)
        || (keys.just_pressed(KeyP) && matches!(*proj, Projection::Perspective(_)))
    {
        *proj = Projection::Orthographic(OrthographicProjection::default_3d());
    } else if matches!(*proj, Projection::Orthographic(_))
        && (keys.just_pressed(KeyP) || (fov.is_changed() && !fov.is_added()))
    {
        *proj = Projection::Perspective(PerspectiveProjection::default());
    }
    let reserved_top = TITLE_BAR_HEIGHT.min(size.y * 0.45);
    let framing_height =
        (20. / (1. - reserved_top / size.y)).max(23. * size.y / (size.x - gap)) * ratio / rig.zoom;
    let (distance, height) = match &mut *proj {
        Projection::Perspective(p) => {
            p.fov = fov.0.to_radians();
            p.far = 5000.;
            // Base the orbit distance on the original lens so FOV and zoom are independent.
            let default_half_angle = (DEFAULT_FOV * 0.5).tan();
            (
                framing_height * 0.6 / default_half_angle,
                framing_height * (p.fov * 0.5).tan() / default_half_angle,
            )
        }
        _ => (42. * ratio, framing_height),
    };
    #[cfg(target_os = "macos")]
    {
        use crate::gestures::Mode;
        let available = window.focused
            && rig.drag.is_none()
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
        - rot * Vec3::X * (gap * 0.5 * height / size.y);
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
    fn sidebar_contains_all_controls_with_code_open() {
        use bevy::{
            input::InputPlugin, picking::DefaultPickingPlugins, text::TextPlugin, ui::UiPlugin,
            window::WindowPlugin,
        };

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            ImagePlugin::default(),
            WindowPlugin::default(),
            InputPlugin,
            TextPlugin,
            UiPlugin,
            DefaultPickingPlugins,
        ))
        .init_asset::<TextureAtlasLayout>()
        .init_resource::<Lab>()
        .init_resource::<crate::FoxInput>()
        .init_resource::<Editor>()
        .init_resource::<crate::details::Inspector>()
        .init_resource::<crate::code::Code>()
        .add_systems(Startup, crate::spawn_sidebar)
        .add_systems(
            Update,
            (navigate, display_fov, crate::hud, crate::code::display).chain(),
        );
        let world = app.world_mut();
        world.spawn(Camera3d::default());
        let mut camera = Camera::default();
        camera.computed.target_info = Some(bevy::camera::RenderTargetInfo {
            physical_size: UVec2::new(1280, 720),
            scale_factor: 1.,
        });
        world.spawn((Camera2d, camera, IsDefaultUiCamera));
        world.resource_mut::<Lab>().reset();
        world.resource_mut::<crate::code::Code>().open = true;
        app.update();

        let world = app.world_mut();
        world
            .query_filtered::<&mut Text, With<crate::details::Help>>()
            .single_mut(world)
            .unwrap()
            .0 = "A* score  f = g + h\nAA10   +6   0.5 tiles/s\nAA10   Visit #200\ng 20   h 10   f 30\nParent   AA9".into();
        world.query_filtered::<&mut Text, With<crate::editor::Hint>>()
            .single_mut(world)
            .unwrap()
            .0 = "256x256   |   A256 > IV256   |   12000 trees   |   Drag to paint    Alt + drag to orbit    IV256   Water +6".into();
        app.update();

        let world = app.world_mut();
        let panel = world
            .query_filtered::<Entity, With<Panel>>()
            .single(world)
            .unwrap();
        let bounds = |entity| {
            let center = world
                .get::<UiGlobalTransform>(entity)
                .unwrap()
                .affine()
                .translation;
            let half_size = world.get::<ComputedNode>(entity).unwrap().size() * 0.5;
            Rect::from_corners(center - half_size, center + half_size)
        };
        let sidebar = bounds(panel);
        assert!(sidebar.width() > 300. && sidebar.max.x < 640.);
        let mut controls = 0;
        for entity in world.iter_entities() {
            if entity.contains::<Tool>()
                || entity.contains::<FovSlider>()
                || entity.contains::<crate::code::Panel>()
                || entity.contains::<crate::code::Action>()
                || entity.contains::<crate::Row>()
                || entity.contains::<crate::Readout>()
                || entity.contains::<crate::editor::Hint>()
                || entity.contains::<crate::details::Help>()
            {
                let control = bounds(entity.id());
                assert!(control.width() > 0. && control.height() > 0.);
                assert!(
                    sidebar.contains(control.min) && sidebar.contains(control.max),
                    "{control:?} outside {sidebar:?}"
                );
                controls += 1;
            }
        }
        assert_eq!(controls, 35);
    }

    #[test]
    fn sidebar_fills_height_and_keeps_help_at_the_bottom() {
        use bevy::{
            input::InputPlugin,
            picking::DefaultPickingPlugins,
            text::TextPlugin,
            ui::UiPlugin,
            window::{PrimaryWindow, WindowPlugin},
        };

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            ImagePlugin::default(),
            WindowPlugin::default(),
            InputPlugin,
            TextPlugin,
            UiPlugin,
            DefaultPickingPlugins,
        ))
        .init_asset::<TextureAtlasLayout>()
        .init_resource::<Lab>()
        .init_resource::<crate::FoxInput>()
        .init_resource::<Editor>()
        .init_resource::<crate::details::Inspector>()
        .init_resource::<crate::code::Code>()
        .add_systems(Startup, crate::spawn_sidebar)
        .add_systems(
            Update,
            (navigate, display_fov, crate::hud, crate::code::display).chain(),
        );
        let world = app.world_mut();
        world.spawn(Camera3d::default());
        let camera = world
            .spawn((Camera2d, Camera::default(), IsDefaultUiCamera))
            .id();
        world.resource_mut::<Lab>().reset();
        let resize = |app: &mut App, width: u32, height: u32| {
            let world = app.world_mut();
            let window = world
                .query_filtered::<Entity, With<PrimaryWindow>>()
                .single(world)
                .unwrap();
            world
                .get_mut::<Window>(window)
                .unwrap()
                .resolution
                .set(width as f32, height as f32);
            let mut camera = world.get_mut::<Camera>(camera).unwrap();
            camera.computed.target_info = Some(bevy::camera::RenderTargetInfo {
                physical_size: UVec2::new(width, height),
                scale_factor: 1.,
            });
            app.update();
        };

        for (width, height) in [(1600, 1100), (1100, 760)] {
            resize(&mut app, width, height);
            let world = app.world_mut();
            let panel = world
                .query_filtered::<Entity, With<Panel>>()
                .single(world)
                .unwrap();
            let help = world
                .query_filtered::<Entity, With<crate::details::Help>>()
                .single(world)
                .unwrap();
            let bounds = |entity| {
                let center = world
                    .get::<UiGlobalTransform>(entity)
                    .unwrap()
                    .affine()
                    .translation;
                let half_size = world.get::<ComputedNode>(entity).unwrap().size() * 0.5;
                Rect::from_corners(center - half_size, center + half_size)
            };
            let sidebar = bounds(panel);
            let help = bounds(help);
            let top = TITLE_BAR_HEIGHT + SIDEBAR_MARGIN;
            let bottom = height as f32 - SIDEBAR_MARGIN;
            let s = ((bottom - top) / SIZE.y)
                .min(width as f32 / 1000.)
                .clamp(0.1, 1.);
            assert!((sidebar.min.y - top).abs() < 0.5, "{sidebar:?}");
            assert!((sidebar.max.y - bottom).abs() < 0.5, "{sidebar:?}");
            assert!((sidebar.min.x - SIDEBAR_MARGIN).abs() < 0.5, "{sidebar:?}");
            assert!((sidebar.width() - SIZE.x * s).abs() < 0.5, "{sidebar:?}");
            assert!((help.max.y - (bottom - 16. * s)).abs() < 1.5, "{help:?}");
            assert!(help.min.y > top + 200., "{help:?}");
        }
    }

    #[test]
    fn fov_slider_changes_perspective_and_remembers_value() {
        use bevy::ui_widgets::{SetSliderValue, SliderPlugin, SliderValueChange};

        let mut app = App::new();
        app.add_plugins(SliderPlugin)
            .init_resource::<Lab>()
            .init_resource::<Editor>()
            .init_resource::<crate::code::Code>()
            .init_resource::<UiScale>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<Time>()
            .add_systems(Startup, crate::spawn_sidebar)
            .add_systems(Update, (navigate, display_fov).chain());
        let world = app.world_mut();
        world.spawn(Window::default());
        let camera = world
            .spawn((
                Camera3d::default(),
                Projection::Orthographic(OrthographicProjection::default_3d()),
            ))
            .id();
        app.update();
        let projection = |app: &App| app.world().get::<Projection>(camera).unwrap().clone();
        assert!(matches!(projection(&app), Projection::Orthographic(_)));

        let world = app.world_mut();
        let slider = world
            .query_filtered::<Entity, With<FovSlider>>()
            .single(world)
            .unwrap();
        world.trigger(SetSliderValue {
            entity: slider,
            change: SliderValueChange::Absolute(130.),
        });
        app.update();
        let assert_wide = |app: &App| {
            assert!(
                matches!(projection(app), Projection::Perspective(p) if (p.fov.to_degrees() - 110.).abs() < 0.001)
            );
        };
        assert_wide(&app);
        let world = app.world_mut();
        let mut label = world.query_filtered::<&Text, With<FovLabel>>();
        assert_eq!(label.single(world).unwrap().0, "FOV 110°");

        let toggle = |app: &mut App| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(KeyCode::KeyP);
            app.update();
        };
        toggle(&mut app);
        assert!(matches!(projection(&app), Projection::Orthographic(_)));
        toggle(&mut app);
        assert_wide(&app);
    }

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
