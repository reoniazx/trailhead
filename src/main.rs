mod code;
mod details;
mod editor;
#[cfg(target_os = "macos")]
mod gestures;
#[cfg(target_os = "macos")]
mod macos_window;
mod search;
mod sim;
mod trace;
mod view;
use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
};
use search::*;
use sim::*;
const MINT: Color = Color::srgb(0.43, 0.95, 0.76);
const GOLD: Color = Color::srgb(1., 0.77, 0.3);
const WHITE: Color = Color::srgb_u8(245, 245, 245);
const WHITE_SOFT: Color = Color::srgb_u8(205, 205, 205);
const WHITE_MUTED: Color = Color::srgb_u8(160, 160, 160);
const WHITE_DIM: Color = Color::srgb_u8(88, 88, 88);

fn main() {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: if std::path::Path::new("assets/Fox.glb").is_file() {
                    std::env::current_dir()
                        .unwrap()
                        .join("assets")
                        .to_string_lossy()
                        .into_owned()
                } else {
                    "assets".into()
                },
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Trailhead   /   Pathfinding lab".into(),
                    #[cfg(target_os = "macos")]
                    transparent: true,
                    #[cfg(target_os = "macos")]
                    titlebar_transparent: true,
                    #[cfg(target_os = "macos")]
                    fullsize_content_view: true,
                    #[cfg(target_os = "macos")]
                    composite_alpha_mode: bevy::window::CompositeAlphaMode::PostMultiplied,
                    resolution: (1280, 800).into(),
                    ..default()
                }),
                ..default()
            }),
    )
    .insert_resource(ClearColor(if cfg!(target_os = "macos") {
        Color::NONE
    } else {
        Color::BLACK
    }))
    .insert_resource(GlobalAmbientLight {
        brightness: 650.,
        ..default()
    })
    .init_resource::<details::Inspector>()
    .init_resource::<Lab>()
    .init_resource::<code::Code>()
    .init_resource::<editor::Editor>()
    .init_resource::<FoxInput>()
    .add_systems(Startup, (setup, spawn_sidebar, view::cameras).chain())
    .add_systems(
        Update,
        (
            view::resize,
            select_row,
            controls,
            editor::select,
            view::navigate,
            view::display_fov,
            code::input,
            details::toggle,
            rebuild,
            advance,
            draw,
            animate,
            hud,
            editor::display,
            details::describe,
            details::labels,
            code::display,
        )
            .chain(),
    );
    #[cfg(target_os = "macos")]
    app.add_systems(PostUpdate, macos_window::style);
    app.run();
}
#[derive(Component)]
enum Terrain {
    Base,
    Chunk(usize),
    Tile(usize),
    Actor,
}

fn tile_style(i: usize, kind: u8) -> (usize, usize) {
    let seed = (i * 197 + i * i * 13) % 101;
    (
        seed,
        match kind {
            0 => 0,
            6 => 4,
            3 => 10,
            _ => 1 + seed % 3,
        },
    )
}

// Batch large boards into independently replaceable patches of colored quads.
const CHUNK: usize = 16;
const BATCH_TREES_FROM: usize = 128;
fn chunk_origin(i: usize, side: usize) -> usize {
    (i / side / CHUNK * side + i % side / CHUNK) * CHUNK
}
fn ground_mesh(map: &Map, origin: usize) -> Mesh {
    use bevy::{
        asset::RenderAssetUsages, mesh::Indices, render::render_resource::PrimitiveTopology,
    };
    let mut positions = Vec::with_capacity(CHUNK * CHUNK * 4);
    let mut colors = Vec::with_capacity(positions.capacity());
    let mut indices = Vec::with_capacity(CHUNK * CHUNK * 6);
    for row in 0..CHUNK {
        for col in 0..CHUNK {
            let i = origin + row * map.side() + col;
            let p = map.point(i);
            let (r, g, b) = PALETTE[tile_style(i, map[i]).1];
            let rgba = Color::srgb_u8(r, g, b).to_linear().to_f32_array();
            let v = positions.len() as u32;
            for (x, z) in [(-1., -1.), (-1., 1.), (1., 1.), (1., -1.)] {
                positions.push([p.x + x * 0.49, 0., p.z + z * 0.49]);
                colors.push(rgba);
            }
            indices.extend([v, v + 1, v + 2, v, v + 2, v + 3]);

            // Dense forests can otherwise spawn tens of thousands of scene instances.
            if map.side() >= BATCH_TREES_FROM && map[i] == 0 {
                let height = 0.95 + tile_style(i, 0).0 as f32 * 0.005;
                let base = positions.len() as u32;
                for (x, z) in [(-0.42, -0.42), (-0.42, 0.42), (0.42, 0.42), (0.42, -0.42)] {
                    positions.push([p.x + x, 0.03, p.z + z]);
                    colors.push(Color::srgb_u8(24, 79, 54).to_linear().to_f32_array());
                }
                positions.push([p.x, height, p.z]);
                colors.push(Color::srgb_u8(102, 179, 81).to_linear().to_f32_array());
                for k in 0..4 {
                    indices.extend([base + k, base + (k + 1) % 4, base + 4]);
                }
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0., 1., 0.]; positions.len()])
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}
#[derive(Component)]
struct Fox(usize);
#[derive(Component)]
struct Readout;
#[derive(Component)]
struct FoxCount;
#[derive(Resource, Default)]
struct FoxInput {
    editing: bool,
    buffer: String,
    last_click: f64,
}
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum FoxButton {
    Minus,
    Plus,
}
#[derive(Component)]
struct Row(usize);
#[derive(Resource)]
struct Art {
    cube: Handle<Mesh>,
    ground: Handle<StandardMaterial>,
    tiles: Vec<Handle<StandardMaterial>>,
    graph: Handle<AnimationGraph>,
    run: AnimationNodeIndex,
}
const PALETTE: [(u8, u8, u8); 12] = [
    (85, 135, 83),
    (139, 191, 110),
    (150, 199, 117),
    (131, 184, 104),
    (48, 158, 192),
    (68, 53, 52),
    (247, 190, 72),
    (87, 148, 69),
    (216, 247, 255),
    (113, 77, 55),
    (174, 110, 68),
    (213, 153, 94),
];
fn setup(
    mut c: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    assets: Res<AssetServer>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
) {
    let (graph, run) =
        AnimationGraph::from_clip(assets.load(GltfAssetLabel::Animation(2).from_asset("Fox.glb")));
    let cube = meshes.add(Cuboid::default());
    let tiles: Vec<_> = PALETTE
        .into_iter()
        .map(|(r, g, b)| mats.add(Color::srgb_u8(r, g, b)))
        .collect();
    c.insert_resource(Art {
        cube,
        ground: mats.add(Color::WHITE),
        tiles,
        graph: graphs.add(graph),
        run,
    });
    c.spawn((
        DirectionalLight {
            shadow_maps_enabled: true,
            illuminance: 9500.,
            ..default()
        },
        Transform::from_xyz(-6., 11., 4.).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

fn spawn_sidebar(mut c: Commands) {
    c.spawn((
        view::Panel,
        BackgroundColor(Color::srgb_u8(8, 8, 8)),
        BorderColor::all(Color::srgba(1., 1., 1., 0.22)),
        Node {
            position_type: PositionType::Absolute,
            width: px(view::SIZE.x),
            padding: UiRect::all(px(15)),
            border: UiRect::all(px(1)),
            flex_direction: FlexDirection::Column,
            row_gap: px(8),
            border_radius: BorderRadius::all(px(24)),
            ..default()
        },
    ))
    .with_children(|panel| {
        let label = |value: &str, size: f32, color| {
            (Text::new(value), TextFont::from_font_size(size), TextColor(color))
        };
        panel
            .spawn(Node {
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            })
            .with_children(|header| {
                header.spawn(label("Trailhead", 23., WHITE));
                header
                    .spawn(Node {
                        align_items: AlignItems::Center,
                        column_gap: px(5),
                        ..default()
                    })
                    .with_children(|controls| {
                        let button = |b: FoxButton, symbol: &str| {
                            (
                                b,
                                Interaction::default(),
                                label(symbol, 14., WHITE),
                                TextLayout::justify(Justify::Center),
                                Node {
                                    width: px(24),
                                    height: px(22),
                                    padding: UiRect::top(px(2)),
                                    border_radius: BorderRadius::all(px(7)),
                                    ..default()
                                },
                                BackgroundColor(Color::srgba(1., 1., 1., 0.12)),
                            )
                        };
                        controls.spawn(label("Foxes", 12., WHITE_SOFT));
                        controls.spawn(button(FoxButton::Minus, "-"));
                        controls.spawn((
                            FoxCount,
                            Interaction::default(),
                            label("1", 13., WHITE),
                            TextLayout::justify(Justify::Center),
                            Node {
                                width: px(38),
                                height: px(22),
                                padding: UiRect::top(px(2)),
                                border_radius: BorderRadius::all(px(6)),
                                ..default()
                            },
                            BackgroundColor(Color::NONE),
                        ));
                        controls.spawn(button(FoxButton::Plus, "+"));
                    });
                header.spawn((
                    code::Action::Toggle,
                    Interaction::default(),
                    label("[J] Code", 14., WHITE_SOFT),
                ));
            });
        #[cfg(target_os = "macos")]
        panel.spawn((gestures::Status, label(gestures::OFF, 12., WHITE_SOFT)));
        panel
            .spawn(Node {
                display: Display::Grid,
                grid_template_columns: RepeatedGridTrack::flex(2, 1.),
                column_gap: px(6),
                row_gap: px(3),
                ..default()
            })
            .with_children(|grid| {
                for (i, name) in MODES.iter().enumerate() {
                    grid.spawn((
                        Row(i),
                        Interaction::default(),
                        label(&format!("{}   {}", (i + 1) % 10, name), 14., WHITE_SOFT),
                        Node {
                            height: px(23),
                            padding: UiRect::axes(px(8), px(2)),
                            border_radius: BorderRadius::all(px(7)),
                            ..default()
                        },
                        BackgroundColor(Color::NONE),
                    ));
                }
            });
        editor::spawn_tools(panel);
        panel
            .spawn(Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|row| {
                row.spawn(Node {
                    column_gap: px(5),
                    ..default()
                })
                .with_children(|buttons| {
                    for toggle in [details::Toggle::Details, details::Toggle::Costs] {
                        buttons.spawn((
                            toggle,
                            Interaction::default(),
                            label("", 12., WHITE_SOFT),
                            Node {
                                width: px(95),
                                height: px(24),
                                padding: UiRect::top(px(4)),
                                border_radius: BorderRadius::all(px(7)),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(1., 1., 1., 0.12)),
                        ));
                    }
                });
                view::spawn_fov(row);
            });
        panel.spawn((Readout, label("", 14., WHITE)));
        code::spawn_panel(panel);
        let help = "Drag orbit   Scroll zoom   WASD pan   X recenter\nSpace play/pause   F speed   R replay   C reset\nP view   V path   N random   -/+ foxes   H hide UI";
        panel.spawn((
            details::Help(help),
            label(help, 13., WHITE_MUTED),
            Node {
                margin: UiRect::top(Val::Auto),
                ..default()
            },
        ));
    });
}

fn rebuild(
    mut c: Commands,
    mut lab: ResMut<Lab>,
    art: Res<Art>,
    assets: Res<AssetServer>,
    old: Query<(Entity, &Terrain)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut previous: Local<Option<Map>>,
) {
    if !lab.dirty {
        return;
    }
    lab.reset();
    let side = lab.map.side();
    let prev = previous.as_ref().filter(|m| m.side() == side);
    let large = side > 32;
    let mut changed = std::collections::HashSet::new();
    if large {
        for (i, &v) in lab.map.iter().enumerate() {
            if prev.is_none_or(|m| m[i] != v) {
                changed.insert(chunk_origin(i, side));
            }
        }
    }
    for (e, t) in &old {
        if prev.is_some_and(|m| match *t {
            Terrain::Tile(i) => m[i] == lab.map[i],
            Terrain::Chunk(i) => !changed.contains(&i),
            Terrain::Base => true,
            Terrain::Actor => false,
        }) {
            continue;
        }
        c.entity(e).despawn()
    }
    if prev.is_none() {
        let mid = (side as f32 - 1.) / 2.;
        let width = side as f32 - 0.09;
        let (y, h) = if large { (-0.64, 1.2) } else { (-0.9, 0.68) };
        c.spawn((
            Terrain::Base,
            Mesh3d(art.cube.clone()),
            MeshMaterial3d(art.tiles[5].clone()),
            Transform::from_xyz(mid, y, mid).with_scale(Vec3::new(width, h, width)),
        ));
    }
    for origin in changed {
        c.spawn((
            Terrain::Chunk(origin),
            Mesh3d(meshes.add(ground_mesh(&lab.map, origin))),
            MeshMaterial3d(art.ground.clone()),
        ));
    }
    let scene =
        |file: &'static str| WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(file)));
    for (i, &kind) in lab.map.iter().enumerate() {
        if side >= BATCH_TREES_FROM
            || (large && kind != 0)
            || prev.is_some_and(|map| map[i] == kind)
        {
            continue;
        }
        let p = lab.map.point(i);
        let (seed, color) = tile_style(i, kind);
        if !large {
            c.spawn((
                Terrain::Tile(i),
                Mesh3d(art.cube.clone()),
                MeshMaterial3d(art.tiles[color].clone()),
                Transform::from_translation(p - Vec3::Y * 0.16)
                    .with_scale(Vec3::new(0.979, 0.32, 0.979)),
            ));
            let mut block = |offset: Vec3, size: Vec3, index: usize| {
                c.spawn((
                    Terrain::Tile(i),
                    Mesh3d(art.cube.clone()),
                    MeshMaterial3d(art.tiles[index].clone()),
                    Transform::from_translation(p + offset).with_scale(size),
                ));
            };
            let depth = 0.32 + seed as f32 * 0.003;
            block(
                Vec3::Y * (-0.3 - depth / 2.),
                Vec3::new(0.991, depth, 0.991),
                9,
            );
            if kind == 1 && seed % 3 == 0 {
                for k in -1..=1 {
                    let h = if k == 0 { 0.15 } else { 0.09 };
                    block(
                        Vec3::new(0.27 + k as f32 * 0.069, h / 2., -0.27),
                        Vec3::new(0.048, h, 0.048),
                        7,
                    );
                }
                if seed % 2 == 0 {
                    block(Vec3::new(0.27, 0.17, -0.27), Vec3::splat(0.095), 6);
                }
            }
            if kind == 3 {
                for k in [-1., 1.] {
                    block(
                        Vec3::new(0.21 * k, 0.01, -0.17 * k),
                        Vec3::new(0.15, 0.02, 0.09),
                        11,
                    );
                    block(
                        Vec3::new(0.31 * k, 0.012, 0.29 * k),
                        Vec3::new(0.08, 0.03, 0.06),
                        9,
                    );
                }
            }
            if kind == 6 {
                for k in [-1., 1.] {
                    block(
                        Vec3::new(k * 0.18, 0.008, k * 0.24),
                        Vec3::new(0.12 + seed as f32 * 0.002, 0.012, 0.032),
                        8,
                    );
                }
            }
        }
        if kind == 0 {
            c.spawn((
                Terrain::Tile(i),
                scene("tree_single_A.gltf"),
                Transform::from_translation(p)
                    .with_scale(Vec3::splat(1.3 + seed as f32 * 0.004))
                    .with_rotation(Quat::from_rotation_y(seed as f32)),
            ));
            c.spawn((
                Terrain::Tile(i),
                scene("rock_single_A.gltf"),
                Transform::from_translation(p + Vec3::new(0.21, 0., 0.24))
                    .with_scale(Vec3::splat(2.1)),
            ));
        }
    }
    *previous = Some(lab.map.clone());
    c.spawn((
        Terrain::Actor,
        scene("flag_red.gltf"),
        Transform::from_translation(lab.map.point(lab.goal))
            .with_scale(Vec3::splat(6.))
            .with_rotation(Quat::from_rotation_y(-1.15)),
    ));
    for (i, a) in lab.agents.iter().enumerate() {
        c.spawn((
            Terrain::Actor,
            Fox(i),
            scene("Fox.glb"),
            Transform::from_translation(a.pos).with_scale(Vec3::splat(if lab.agents.len() == 1 {
                0.011
            } else {
                0.006
            })),
        ));
    }
}
fn select_row(
    rows: Query<(&Row, &Interaction), Changed<Interaction>>,
    fox_buttons: Query<(&FoxButton, &Interaction), Changed<Interaction>>,
    fox_count: Query<&Interaction, (With<FoxCount>, Changed<Interaction>)>,
    time: Res<Time>,
    mut fox_input: ResMut<FoxInput>,
    mut lab: ResMut<Lab>,
) {
    for interaction in &fox_count {
        if *interaction == Interaction::Pressed {
            let now = time.elapsed_secs_f64();
            if !fox_input.editing && now - fox_input.last_click <= 0.45 {
                fox_input.editing = true;
                fox_input.buffer = lab.agent_count().to_string();
                fox_input.last_click = 0.;
            } else if !fox_input.editing {
                fox_input.last_click = now;
            }
        }
    }
    for (row, interaction) in &rows {
        if *interaction == Interaction::Pressed {
            fox_input.editing = false;
            fox_input.buffer.clear();
            lab.mode = row.0;
            lab.dirty = true
        }
    }
    for (button, interaction) in &fox_buttons {
        if *interaction == Interaction::Pressed {
            fox_input.editing = false;
            fox_input.buffer.clear();
            let delta = match button {
                FoxButton::Minus => -1,
                FoxButton::Plus => 1,
            };
            lab.adjust_agents(delta);
        }
    }
}
fn controls(
    keys: Res<ButtonInput<KeyCode>>,
    mut fox_input: ResMut<FoxInput>,
    mut lab: ResMut<Lab>,
) {
    use KeyCode::*;
    if fox_input.editing {
        for (i, k) in [
            Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
        ]
        .iter()
        .enumerate()
        {
            if keys.just_pressed(*k) && fox_input.buffer.len() < 3 {
                fox_input.buffer.push((b'0' + i as u8) as char);
            }
        }
        for (i, k) in [
            Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8,
            Numpad9,
        ]
        .iter()
        .enumerate()
        {
            if keys.just_pressed(*k) && fox_input.buffer.len() < 3 {
                fox_input.buffer.push((b'0' + i as u8) as char);
            }
        }
        if keys.just_pressed(Backspace) {
            fox_input.buffer.pop();
        }
        if keys.just_pressed(Enter) || keys.just_pressed(NumpadEnter) {
            if let Ok(value) = fox_input.buffer.parse::<usize>() {
                lab.set_agents(value);
            }
            fox_input.editing = false;
            fox_input.buffer.clear();
        } else if keys.just_pressed(Escape) {
            fox_input.editing = false;
            fox_input.buffer.clear();
        }
        return;
    }
    for (i, k) in [
        Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0,
    ]
    .iter()
    .enumerate()
    {
        if keys.just_pressed(*k) {
            lab.mode = i;
            lab.dirty = true
        }
    }
    if keys.just_pressed(Equal) || keys.just_pressed(NumpadAdd) {
        lab.adjust_agents(1);
    }
    if keys.just_pressed(Minus) || keys.just_pressed(NumpadSubtract) {
        lab.adjust_agents(-1);
    }
    if keys.just_pressed(KeyR) {
        lab.dirty = true
    }
    if keys.just_pressed(Space) {
        lab.paused = !lab.paused
    }
    if keys.just_pressed(KeyV) {
        lab.overlay = !lab.overlay
    }
    if keys.just_pressed(KeyF) {
        lab.speed = if lab.speed >= 4. { 0.5 } else { lab.speed * 2. }
    }
}
fn advance(mut lab: ResMut<Lab>, time: Res<Time>, mut code: ResMut<code::Code>) {
    if code.open {
        code.advance(&mut lab, time.delta_secs());
        return;
    }
    if lab.paused {
        return;
    }
    let mut dt = time.delta_secs() * lab.speed;
    while dt > 0.00001 {
        let step = dt.min(1. / 120.);
        lab.step(step);
        dt -= step
    }
}

#[cfg(test)]
mod playback_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn startup_waits_for_space() {
        let mut lab = Lab::default();
        lab.reset();
        let start = lab.agents[0].pos;
        let mut time: Time = Time::default();
        time.advance_by(Duration::from_secs(5));
        let mut app = App::new();
        app.insert_resource(lab)
            .insert_resource(time)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<FoxInput>()
            .init_resource::<code::Code>()
            .add_systems(Update, (controls, advance).chain());

        app.update();
        let lab = app.world().resource::<Lab>();
        assert_eq!(lab.reveal, 0.);
        assert_eq!(lab.agents[0].pos, start);

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Space);
        app.update();
        let lab = app.world().resource::<Lab>();
        assert!(!lab.paused);
        assert!(lab.reveal > 0.);
        assert_ne!(lab.agents[0].pos, start);
    }

    #[test]
    fn adjust_character_count_with_keys_and_buttons() {
        let mut lab = Lab::default();
        lab.reset();
        assert_eq!(lab.agents.len(), 1);
        let mut app = App::new();
        app.insert_resource(lab)
            .insert_resource(Time::<()>::default())
            .init_resource::<FoxInput>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(
                Update,
                (
                    select_row,
                    controls,
                    |mut lab: ResMut<Lab>| {
                        if lab.dirty {
                            lab.reset();
                        }
                    },
                )
                    .chain(),
            );

        let plus = app
            .world_mut()
            .spawn((FoxButton::Plus, Interaction::Pressed))
            .id();
        let minus = app
            .world_mut()
            .spawn((FoxButton::Minus, Interaction::None))
            .id();
        let count_ui = app
            .world_mut()
            .spawn((FoxCount, Interaction::None))
            .id();
        app.update();
        assert_eq!(app.world().resource::<Lab>().agents.len(), 2);

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Equal);
        app.update();
        assert_eq!(app.world().resource::<Lab>().agents.len(), 3);

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        *app.world_mut().get_mut::<Interaction>(plus).unwrap() = Interaction::None;
        *app.world_mut().get_mut::<Interaction>(minus).unwrap() = Interaction::Pressed;
        app.update();
        assert_eq!(app.world().resource::<Lab>().agents.len(), 2);

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Minus);
        app.update();
        assert_eq!(app.world().resource::<Lab>().agents.len(), 1);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Minus);
        app.update();
        assert_eq!(app.world().resource::<Lab>().agents.len(), 1);

        // Double-click FoxCount to type a number and press Enter to confirm.
        *app.world_mut().get_mut::<Interaction>(minus).unwrap() = Interaction::None;
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs(1));
        *app.world_mut().get_mut::<Interaction>(count_ui).unwrap() = Interaction::Pressed;
        app.update();
        assert!(!app.world().resource::<FoxInput>().editing);

        *app.world_mut().get_mut::<Interaction>(count_ui).unwrap() = Interaction::None;
        app.update();
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(200));
        *app.world_mut().get_mut::<Interaction>(count_ui).unwrap() = Interaction::Pressed;
        app.update();
        assert!(app.world().resource::<FoxInput>().editing);

        let initial_mode = app.world().resource::<Lab>().mode;
        app.world_mut().resource_mut::<FoxInput>().buffer.clear();
        for key in [KeyCode::Digit2, KeyCode::Digit5] {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
            app.update();
        }
        assert_eq!(app.world().resource::<Lab>().mode, initial_mode);
        assert_eq!(app.world().resource::<FoxInput>().buffer, "25");

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        assert!(!app.world().resource::<FoxInput>().editing);
        assert_eq!(app.world().resource::<Lab>().agents.len(), 25);
    }
}

fn draw(lab: Res<Lab>, mut foxes: Query<(&Fox, &mut Transform, &mut Visibility)>, mut g: Gizmos) {
    for (f, mut t, mut vis) in &mut foxes {
        let a = &lab.agents[f.0];
        *vis = if f.0 != 0 && a.finished() && a.pos.distance(lab.map.point(lab.goal)) < 0.2 {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        t.translation = a.pos + Vec3::Y * 0.04;
        if a.vel.length_squared() > 0.001 {
            t.rotation = Quat::from_rotation_arc(Vec3::Z, a.vel.normalize())
        }
    }
    let lift = Vec3::Y * 0.07;
    for (i, color) in [(lab.start, MINT), (lab.goal, GOLD)] {
        g.circle(
            Isometry3d::new(
                lab.map.point(i) + lift,
                Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            ),
            0.48,
            color,
        );
    }
    if !lab.overlay {
        return;
    }
    let p = &lab.plan;
    // Bound debug geometry on large boards without changing the search.
    let stride = p.seen.len().div_ceil(2048).max(1);
    for &i in p.seen.iter().take(lab.reveal as usize).step_by(stride) {
        if p.boxes.is_empty() {
            let pos = lab.map.point(i) + lift;
            if lab.mode == 8
                && let Some(&j) = p.field.get(i).filter(|&&j| j < lab.map.len())
            {
                let d = lab.map.point(j) - lab.map.point(i);
                g.arrow(pos - d * 0.26, pos + d * 0.26, Color::WHITE);
            } else {
                g.circle(
                    Isometry3d::new(pos, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                    0.085,
                    Color::WHITE,
                );
            }
        } else {
            let b = p.boxes[i];
            let mut scale = b.hi - b.lo;
            let mut center = b.center();
            if lab.mode == 5 {
                scale.y = 0.01;
                center.y = 0.05
            }
            g.cube(
                Transform::from_translation(center).with_scale(scale * 0.99),
                MINT,
            );
        }
    }
    if lab.reveal >= p.seen.len() as f32 {
        for w in p.route.windows(2) {
            let offset = (w[1] - w[0]).cross(Vec3::Y).normalize_or_zero() * 0.045;
            for d in [-offset, Vec3::ZERO, offset] {
                g.line(w[0] + lift + d, w[1] + lift + d, GOLD)
            }
        }
    }
}
fn animate(
    mut c: Commands,
    lab: Res<Lab>,
    art: Res<Art>,
    mut players: Query<(Entity, &mut AnimationPlayer)>,
    children: Query<&Children>,
    foxes: Query<(Entity, &Fox)>,
) {
    for (root, f) in &foxes {
        let a = &lab.agents[f.0];
        for child in children.iter_descendants(root) {
            if let Ok((entity, mut player)) = players.get_mut(child) {
                if player.animation(art.run).is_none() {
                    player.play(art.run).repeat();
                    c.entity(entity)
                        .insert(AnimationGraphHandle(art.graph.clone()));
                }
                if let Some(run) = player.animation_mut(art.run) {
                    run.set_speed(if lab.paused {
                        0.
                    } else {
                        lab.speed * a.vel.length() / 3.
                    });
                }
            }
        }
    }
}
fn hud(
    lab: Res<Lab>,
    fox_input: Res<FoxInput>,
    code: Res<code::Code>,
    inspector: Res<details::Inspector>,
    mut info: Single<&mut Text, With<Readout>>,
    mut fox_count: Single<
        (&mut Text, &Interaction, &mut BackgroundColor),
        (With<FoxCount>, Without<Readout>, Without<Row>, Without<FoxButton>),
    >,
    mut fox_buttons: Query<(&Interaction, &mut BackgroundColor), (With<FoxButton>, Without<Row>)>,
    mut rows: Query<(&Row, &Interaction, &mut BackgroundColor, &mut TextColor)>,
    mut c: Commands,
    mut captured: Local<bool>,
) {
    for (row, interaction, mut bg, mut fg) in &mut rows {
        let selected = row.0 == lab.mode;
        bg.0 = if selected {
            WHITE
        } else if *interaction == Interaction::Hovered {
            Color::srgba(1., 1., 1., 0.12)
        } else {
            Color::NONE
        };
        fg.0 = if selected { Color::BLACK } else { WHITE_SOFT };
    }
    let total = lab.plan.seen.len();
    let seen = (lab.reveal as usize).min(total);
    let status = if lab.paused {
        "PAUSED"
    } else if seen < total {
        "SEARCHING"
    } else if lab.agents.iter().any(|a| !a.finished()) {
        "MOVING"
    } else if !lab.plan.found
        || lab
            .agents
            .iter()
            .any(|a| a.pos.distance(lab.map.point(lab.goal)) > 0.01)
    {
        "BLOCKED"
    } else {
        "ARRIVED"
    };
    let arrived = lab
        .agents
        .iter()
        .filter(|a| a.finished() && a.pos.distance(lab.map.point(lab.goal)) < 0.01)
        .count();
    let tip = [
        "Straight to the flag\nStops at obstacles",
        "Stack / LIFO\nDeep branches first",
        "Queue / FIFO\nFewest grid steps",
        "Lowest cost first\nWater slows travel",
        "Cost + Manhattan\nremaining distance",
        "A* on rectangles\nCross shared edges",
        "Separate, align and\nsteer to the flock",
        "Predict collisions\nShare the turn",
        "One reverse search\nShared directions",
        "3D cubic regions\nFly over trees",
    ][lab.mode];
    let live;
    let tip = if inspector.enabled && matches!(lab.mode, 6 | 7) {
        let leader = &lab.agents[0];
        let distances = lab
            .agents
            .iter()
            .skip(1)
            .filter(|a| !a.finished())
            .map(|a| leader.pos.distance(a.pos));
        let speed = leader.vel.length();
        live = if lab.mode == 6 {
            let count = distances.filter(|&d| d > 0.001 && d < 1.7).count();
            format!("Neighbors   {count}\nLeader speed   {speed:.2}")
        } else {
            let count = distances.filter(|&d| d > 0. && d <= 3.).count();
            format!("In range   {count}   /   0.55 s\nLeader speed   {speed:.2}")
        };
        &live
    } else if inspector.enabled && lab.mode == 3 {
        "Mint   explored\nWhite   extra distances"
    } else {
        tip
    };
    let speed = lab.speed;
    let cost = lab.agents[0].cost;
    let count = lab.agents.len();
    if fox_input.editing {
        fox_count.0.0 = format!("{}|", fox_input.buffer);
        fox_count.2.0 = Color::srgba(1., 1., 1., 0.22);
    } else {
        fox_count.0.0 = lab.agent_count().to_string();
        fox_count.2.0 = if *fox_count.1 == Interaction::Hovered {
            Color::srgba(1., 1., 1., 0.08)
        } else {
            Color::NONE
        };
    }
    for (interaction, mut bg) in &mut fox_buttons {
        bg.0 = match *interaction {
            Interaction::Pressed => Color::srgba(1., 1., 1., 0.30),
            Interaction::Hovered => Color::srgba(1., 1., 1., 0.22),
            Interaction::None => Color::srgba(1., 1., 1., 0.12),
        };
    }
    info.0 = if code.open {
        format!(
            "{status}   /   {speed}x\nExplored {seen}    Lead cost {cost:.1}    At flag {arrived}/{count}"
        )
    } else {
        format!(
            "{status}   /   {speed}x\n\nExplored {seen}    Lead cost {cost:.1}    At flag {arrived}/{count}\n\nGrass +1  Mud +3  Water +6\n\n{tip}"
        )
    };
    if !*captured && lab.agents[0].cost >= 10. && std::env::var_os("TRAIL_CAPTURE").is_some() {
        *captured = true;
        c.spawn(Screenshot::primary_window())
            .observe(save_to_disk("assets/preview.png"));
    }
}
