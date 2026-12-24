mod code;
mod details;
mod editor;
#[cfg(target_os = "macos")]
mod gestures;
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
const MUTED: Color = Color::srgb(0.62, 0.74, 0.8);

fn main() {
    App::new()
        .add_plugins(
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
        .add_plugins(UiMaterialPlugin::<view::Glass>::default())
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
        .add_systems(
            Startup,
            (setup, code::setup, editor::setup, view::cameras).chain(),
        )
        .add_systems(
            Update,
            (
                view::resize,
                select_row,
                controls,
                editor::select,
                view::navigate,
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
        )
        .run();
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
    let panel_node = Node {
        position_type: PositionType::Absolute,
        width: px(view::SIZE.x),
        height: px(view::SIZE.y),
        padding: UiRect::all(px(19)),
        flex_direction: FlexDirection::Column,
        border_radius: BorderRadius::all(px(26)),
        ..default()
    };
    c.spawn((panel_node,view::Panel)).with_children(|panel| {
        let label = |s:&str,size:f32,color| (
            Text::new(s),TextFont{font_size:FontSize::Px(size),..default()},TextColor(color)
        );
        panel.spawn(label("Trailhead     ::",23.,Color::WHITE));
        panel.spawn((code::Action::Toggle,Interaction::default(),label("Pathfinding lab    [J] Code",14.,MINT)));
        #[cfg(target_os = "macos")]
        panel.spawn((gestures::Status,label(gestures::OFF,12.,MINT),Node{height:px(16.),..default()}));
        #[cfg(not(target_os = "macos"))]
        panel.spawn(Node{height:px(16.),..default()});
        for (i,name) in MODES.iter().enumerate() {
            panel.spawn((
                Row(i),Interaction::default(),
                label(&format!("  {}   {}",(i+1)%10,name),16.,Color::WHITE),
                Node{height:px(29.),padding:UiRect::top(px(4)),border_radius:BorderRadius::all(px(10)),..default()},
                BackgroundColor(Color::NONE)
            ));
        }
        panel.spawn(Node{height:px(9.),..default()});
        panel.spawn((Readout,label("",14.,GOLD)));
        panel.spawn(Node{margin:UiRect::vertical(px(5)),height:px(24),column_gap:px(6),..default()})
            .with_children(|row| {
                for toggle in [details::Toggle::Details,details::Toggle::Costs] {
                    row.spawn((toggle, Interaction::default(),label("",13.,MINT),
                        Node{width:px(103),height:px(24),padding:UiRect::top(px(3)),border_radius:BorderRadius::all(px(7)),..default()},
                        BackgroundColor(Color::srgba(0.1,0.6,0.55,0.22))));
                }
            });
        let help = "Drag orbit   Scroll zoom\nWASD pan     X recenter\nR replay     C reset\nF speed      Space pause\nV path       H hide UI\nP view   N random   K costs";
        panel.spawn((details::Help(help),label(help,13.,MUTED)));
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
fn select_row(rows: Query<(&Row, &Interaction), Changed<Interaction>>, mut lab: ResMut<Lab>) {
    for (row, interaction) in &rows {
        if *interaction == Interaction::Pressed {
            lab.mode = row.0;
            lab.dirty = true
        }
    }
}
fn controls(keys: Res<ButtonInput<KeyCode>>, mut lab: ResMut<Lab>) {
    use KeyCode::*;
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
    inspector: Res<details::Inspector>,
    mut info: Single<&mut Text, With<Readout>>,
    mut rows: Query<(&Row, &Interaction, &mut BackgroundColor, &mut TextColor)>,
    mut c: Commands,
    mut captured: Local<bool>,
) {
    for (row, interaction, mut bg, mut fg) in &mut rows {
        let selected = row.0 == lab.mode;
        bg.0 = if selected {
            MINT
        } else if *interaction == Interaction::Hovered {
            Color::srgba(1., 1., 1., 0.12)
        } else {
            Color::NONE
        };
        fg.0 = if selected {
            Color::srgb_u8(12, 28, 39)
        } else {
            Color::WHITE
        };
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
    info.0 = format!(
        "{}   /   {}x\n\nExplored      {}\nLead cost     {:.1}\nAt flag       {}/{}\n\nGrass +1  Mud +3  Water +6\n\n{tip}",
        status,
        lab.speed,
        seen,
        lab.agents[0].cost,
        arrived,
        lab.agents.len()
    );
    if !*captured && lab.agents[0].cost >= 10. && std::env::var_os("TRAIL_CAPTURE").is_some() {
        *captured = true;
        c.spawn(Screenshot::primary_window())
            .observe(save_to_disk("preview.png"));
    }
}
