use crate::{
    GOLD, Lab, MINT,
    editor::{Editor, coord},
    view::Panel,
};
use bevy::prelude::*;

#[derive(Resource, Default)]
pub struct Inspector {
    pub enabled: bool,
    terrain: bool,
    order: Vec<usize>,
    extra: Option<crate::Plan>,
}

#[derive(Component)]
pub enum Toggle {
    Details,
    Costs,
}
#[derive(Component)]
pub struct Help(pub &'static str);
#[derive(Component)]
pub struct Value;

pub fn toggle(
    keys: Res<ButtonInput<KeyCode>>,
    lab: Res<Lab>,
    mut buttons: Query<(&Toggle, Ref<Interaction>, &mut Text)>,
    mut inspector: ResMut<Inspector>,
) {
    if lab.dirty {
        inspector.order.clear();
        inspector.extra = None;
    }
    let mut costs = keys.just_pressed(KeyCode::KeyK);
    let mut details = keys.just_pressed(KeyCode::KeyL);
    for (button, state, _) in &buttons {
        if state.is_changed() && *state == Interaction::Pressed {
            match button {
                Toggle::Costs => costs = true,
                Toggle::Details => details = true,
            }
        }
    }
    if costs {
        inspector.terrain = !inspector.terrain;
    }
    if details {
        inspector.enabled = !inspector.enabled;
        inspector.terrain = false;
    }
    for (button, _, mut text) in &mut buttons {
        let label = match (button, inspector.enabled, inspector.terrain) {
            (Toggle::Details, true, _) => "  [L] Details ON",
            (Toggle::Details, false, _) => "  [L] Details",
            (Toggle::Costs, _, true) => "  [K] Costs ON",
            (Toggle::Costs, _, false) => "  [K] Costs",
        };
        if text.0 != label {
            text.0 = label.into();
        }
    }
}

fn metric(l: &Lab, i: usize, order: usize) -> u32 {
    match l.mode {
        0 | 1 => order as u32,
        4 | 6 | 7 => l.plan.cost[i] + heuristic(l, i),
        5 | 9 => i as u32 + 1,
        _ => l.plan.cost[i],
    }
}

fn heuristic(l: &Lab, i: usize) -> u32 {
    let n = l.map.side();
    ((i % n).abs_diff(l.goal % n) + (i / n).abs_diff(l.goal / n)) as u32
}

fn inspect(l: &Lab, hover: Option<usize>, inspector: &Inspector) -> String {
    let legend = [
        "Line sample order",
        "DFS visit order",
        "Steps from Start",
        "Cost from Start (g)",
        "A* score   f = g + h",
        "Rectangle ID",
        "Leader A*   f = g + h",
        "Leader A*   f = g + h",
        "Cost to Flag",
        "Octree region ID",
    ][l.mode];
    let p = &l.plan;
    let seen = (l.reveal as usize).min(p.seen.len());
    let region = matches!(l.mode, 5 | 9);
    let current = p.seen[..seen].last().copied();
    let n = l.map.side();
    let mut text = format!("{legend}\n");
    if let Some(i) = hover {
        text += &format!("{}   ", coord(i, n));
        if l.map[i] == 0 {
            return text + "Tree / blocked";
        }
        if l.mode == 9 {
            text += "Flight / no penalty\n";
        } else {
            text += &format!(
                "+{}   {:.1} tiles/s\n",
                l.map[i],
                crate::ground_speed(l.map[i])
            );
        }
    } else if current.is_none() {
        return text + "Hover a tile to inspect";
    } else {
        text += "Latest visit\n";
    }
    let node = match hover {
        Some(i) if region => p.boxes.iter().position(|r| r.contains(l.map.point(i))),
        Some(i) => Some(i),
        None => current,
    };
    let Some(i) = node else {
        return text + "No ground region";
    };
    let rank = inspector.order[i];
    let id = if region {
        format!("Region #{}", i + 1)
    } else {
        coord(i, n)
    };
    if rank == 0
        && let Some(full) = &inspector.extra
    {
        if full.cost[i] == u32::MAX {
            return text + "Unreachable";
        }
        return text
            + &format!(
                "Beyond goal search\ng = {}  ({} + {})\nParent   {}",
                full.cost[i],
                full.cost[full.field[i]],
                l.map[i],
                coord(full.field[i], n)
            );
    }
    if rank == 0 || rank > seen {
        return text
            + &id
            + if seen < p.seen.len() {
                "   Not visited yet"
            } else if l.mode == 0 {
                "   Off line"
            } else {
                "   Not expanded"
            };
    }
    text += &format!("{id}   Visit #{rank}\n");
    if region {
        let size = p.boxes[i].hi - p.boxes[i].lo;
        return text
            + &format!(
                "Size {} x {} x {}\nRegion g = {:.2}",
                size.x, size.y, size.z, p.region_cost[i]
            );
    }
    if l.mode == 0 {
        return text
            + &format!(
                "Distance from Start  {:.1}",
                l.map.point(i).distance(l.map.point(l.start))
            );
    }
    let g = p.cost[i];
    text += &match l.mode {
        1 => format!("Depth {g}"),
        2 => format!("{g} steps"),
        3 if i != l.start => format!("g = {g}  ({} + {})", p.cost[p.field[i]], l.map[i]),
        3 => "g = 0  (Start)".into(),
        8 => format!("Remaining cost {g}"),
        _ => format!("g {g}   h {}   f {}", heuristic(l, i), metric(l, i, rank)),
    };
    if p.field[i] < l.map.len() {
        let link = if l.mode == 8 { "Next" } else { "Parent" };
        text += &format!("\n{link}   {}", coord(p.field[i], n));
    }

    text
}

pub fn describe(
    lab: Res<Lab>,
    editor: Res<Editor>,
    mut inspector: ResMut<Inspector>,
    mut help: Single<(&Help, &mut Text)>,
) {
    if !inspector.enabled {
        if help.1.0 != help.0.0 {
            help.1.0 = help.0.0.into();
        }
        inspector.order.clear();
        return;
    }
    if inspector.order.is_empty() {
        let len = if matches!(lab.mode, 5 | 9) {
            lab.plan.boxes.len()
        } else {
            lab.map.len()
        };
        inspector.order.clear();
        inspector.order.resize(len, 0);
        for (k, &i) in lab.plan.seen.iter().enumerate() {
            inspector.order[i] = k + 1;
        }
    }
    if lab.mode == 3 && lab.reveal as usize >= lab.plan.seen.len() && inspector.extra.is_none() {
        inspector.extra = Some(crate::distances(&lab.map, lab.start));
    }
    let text = inspect(&lab, editor.hover, &inspector);
    if help.1.0 != text {
        help.1.0 = text;
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct Screen<'w, 's> {
    camera: Single<'w, 's, (&'static Camera, &'static GlobalTransform), With<Camera3d>>,
    window: Single<'w, 's, &'static Window>,
    scale: Res<'w, UiScale>,
    panel: Single<'w, 's, &'static Node, (With<Panel>, Without<Value>)>,
}

// Project a bounded neighborhood into the UI so the numbers stay upright on rotation.
pub fn labels(
    mut commands: Commands,
    l: Res<Lab>,
    inspector: Res<Inspector>,
    editor: Res<Editor>,
    screen: Screen,
    mut values: Query<(&mut Node, &mut Text, &mut TextColor), With<Value>>,
) {
    let visible = (inspector.enabled || inspector.terrain) && screen.panel.display != Display::None;
    let mut pool = values.iter_mut();
    let (cam, tr) = *screen.camera;
    if visible && let Some(viewport) = cam.logical_viewport_size() {
        let size = screen.window.size() / screen.scale.0;
        let seen = (l.reveal as usize).min(l.plan.seen.len());
        let mut used: Vec<Rect> = Vec::new();
        let mut emit = |i: usize, point: Vec3, highlight: bool| {
            let rank = if inspector.terrain {
                0
            } else {
                inspector.order[i]
            };
            let value = if inspector.terrain {
                if l.map[i] == 0 {
                    return;
                }
                u32::from(l.map[i])
            } else if rank == 0 {
                let Some(full) = &inspector.extra else { return };
                if full.cost[i] == u32::MAX {
                    return;
                }
                full.cost[i]
            } else if rank <= seen {
                metric(&l, i, rank)
            } else {
                return;
            };
            let Ok(pos) = cam.world_to_viewport(tr, point) else {
                return;
            };
            let pos = pos * size / viewport;
            if !pos.cmpge(Vec2::ZERO).all() || !pos.cmplt(size).all() {
                return;
            }
            let width = if inspector.terrain {
                24.
            } else {
                7. * (value.checked_ilog10().unwrap_or(0) + 1) as f32 + 7.
            };
            let rect = Rect::from_center_size(pos, Vec2::new(width, 16.));
            if used.iter().any(|r| !r.intersect(rect).is_empty()) {
                return;
            }
            used.push(rect);
            let color = if highlight {
                GOLD
            } else if inspector.terrain {
                match value {
                    6 => Color::srgb_u8(108, 209, 255),
                    3 => Color::srgb_u8(246, 173, 116),
                    _ => MINT,
                }
            } else if rank == 0 {
                Color::WHITE
            } else {
                MINT
            };
            let node = Node {
                position_type: PositionType::Absolute,
                left: px(rect.min.x),
                top: px(rect.min.y),
                width: px(width),
                height: px(16.),
                border_radius: BorderRadius::all(px(4)),
                ..default()
            };
            let label = if inspector.terrain {
                format!("+{value}")
            } else {
                value.to_string()
            };
            if let Some((mut n, mut t, mut c)) = pool.next() {
                n.set_if_neq(node);
                if t.0 != label {
                    t.0 = label;
                }
                c.set_if_neq(TextColor(color));
            } else {
                commands.spawn((
                    Value,
                    node,
                    Text::new(label),
                    TextColor(color),
                    TextFont {
                        font_size: FontSize::Px(12.),
                        ..default()
                    },
                    TextLayout::justify(Justify::Center),
                    GlobalZIndex(-1),
                    BackgroundColor(Color::srgba(0.025, 0.09, 0.11, 0.88)),
                    Pickable::IGNORE,
                ));
            }
        };
        if !inspector.terrain && matches!(l.mode, 5 | 9) {
            for &i in l.plan.seen[..seen].iter().rev().take(289) {
                let r = l.plan.boxes[i];
                emit(
                    i,
                    r.center(),
                    editor.hover.is_some_and(|h| r.contains(l.map.point(h))),
                );
            }
        } else {
            let focus = editor
                .hover
                .or_else(|| {
                    if inspector.terrain {
                        None
                    } else {
                        l.plan.seen[..seen].last().copied()
                    }
                })
                .unwrap_or(l.start);
            let n = l.map.side();
            let (x, z) = (focus % n, focus / n);
            emit(focus, l.map.point(focus), true);
            let left = x.saturating_sub(8).min(n.saturating_sub(17));
            let top = z.saturating_sub(8).min(n.saturating_sub(17));
            for row in top..(top + 17).min(n) {
                for col in left..(left + 17).min(n) {
                    let i = row * n + col;
                    if i != focus {
                        emit(i, l.map.point(i), false);
                    }
                }
            }
        }
    }
    for (mut node, _, _) in pool {
        if node.display != Display::None {
            node.display = Display::None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Map;

    #[test]
    fn weighted_scores_and_reverse_costs() {
        let mut lab = Lab {
            map: Map::grass(16),
            start: 0,
            goal: 2,
            mode: 3,
            ..default()
        };
        lab.map[1] = 6;
        lab.map[255] = 0;
        lab.reset();
        assert_eq!(lab.plan.cost[2], 4);
        let full = crate::distances(&lab.map, 0);
        assert_eq!(full.cost[1], 6);
        assert_eq!(full.cost[255], u32::MAX);
        assert!(!lab.plan.seen.contains(&1));
        let mut inspector = Inspector {
            extra: Some(full),
            order: vec![0; 256],
            enabled: true,
            terrain: false,
        };
        for (rank, &i) in lab.plan.seen.iter().enumerate() {
            inspector.order[i] = rank + 1;
        }
        lab.reveal = lab.plan.seen.len() as f32;
        assert!(inspect(&lab, Some(1), &inspector).contains("g = 6"));
        assert!(inspect(&lab, Some(2), &inspector).contains("g = 4"));
        assert!(inspect(&lab, Some(255), &inspector).contains("blocked"));
        lab.mode = 4;
        lab.reset();
        assert_eq!(metric(&lab, 16, 2), 4);
        lab.mode = 8;
        lab.reset();
        assert_eq!(lab.plan.cost[1], 1);
        assert_eq!(lab.plan.field[1], 2);
    }

    #[test]
    fn ui_replays_all_modes_and_hides_labels() {
        let mut app = App::new();
        app.init_resource::<Inspector>()
            .init_resource::<Editor>()
            .init_resource::<UiScale>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(Lab {
                map: crate::valley(),
                ..default()
            })
            .add_systems(
                Update,
                (
                    toggle,
                    |mut lab: ResMut<Lab>| {
                        if lab.dirty {
                            lab.reset();
                        }
                    },
                    describe,
                    labels,
                )
                    .chain(),
            );
        let w = app.world_mut();
        w.spawn((Toggle::Details, Interaction::Pressed, Text::default()));
        let costs = w
            .spawn((Toggle::Costs, Interaction::None, Text::default()))
            .id();
        let help = w.spawn((Help("controls"), Text::default())).id();
        w.spawn((Panel, Node::default()));
        w.spawn(Window::default());
        let mut camera = Camera::default();
        camera.computed.target_info = Some(bevy::camera::RenderTargetInfo {
            physical_size: UVec2::new(1280, 800),
            scale_factor: 1.,
        });
        camera.computed.clip_from_view = Mat4::orthographic_rh(-10., 10., -10., 10., 0.1, 50.);
        let tr = Transform::from_xyz(8., 20., 8.).looking_at(Vec3::new(8., 0., 8.), Vec3::NEG_Z);
        w.spawn((Camera3d::default(), camera, GlobalTransform::from(tr)));
        for mode in 0..10 {
            let mut lab = app.world_mut().resource_mut::<Lab>();
            lab.mode = mode;
            lab.dirty = true;
            app.update();
            assert!(app.world().get::<Text>(help).unwrap().0.contains("Hover"));
            app.world_mut().resource_mut::<Lab>().reveal = 100000.;
            app.update();
            let w = app.world_mut();
            assert!(w.get::<Text>(help).unwrap().0.contains("Visit #"));
            assert!(
                w.query_filtered::<&Node, With<Value>>()
                    .iter(w)
                    .any(|n| n.display != Display::None)
            );
        }
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyL);
        app.update();
        let w = app.world_mut();
        assert_eq!(w.get::<Text>(help).unwrap().0, "controls");
        assert!(
            w.query_filtered::<&Node, With<Value>>()
                .iter(w)
                .all(|n| n.display == Display::None)
        );
        w.resource_mut::<ButtonInput<KeyCode>>().clear();
        *w.get_mut::<Interaction>(costs).unwrap() = Interaction::Pressed;
        w.resource_mut::<Lab>().map[0] = 3;
        app.update();
        let w = app.world_mut();
        let labels: Vec<_> = w
            .query_filtered::<(&Node, &Text), With<Value>>()
            .iter(w)
            .filter(|(node, _)| node.display != Display::None)
            .map(|(_, text)| text.0.as_str())
            .collect();
        for cost in ["+1", "+3", "+6"] {
            assert!(labels.contains(&cost));
        }
    }
}
