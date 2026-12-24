use crate::{GOLD, Lab, MAX_SIDE, MIN_SIDE, MINT, MUTED, Map, START, valley};
use bevy::prelude::*;
use std::fs;

pub const SIZE: Vec2 = Vec2::new(804., 88.);
const FILE: &str = "trailhead.map";
#[derive(Component)]
pub struct Dock;
#[derive(Component, Default, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Start,
    #[default]
    Flag,
    Tree,
    Water,
    Mud,
    Grass,
    Undo,
    Redo,
    Random,
    Clear,
    Save,
    Load,
    Grow,
    Shrink,
}
use Tool::*;
impl Tool {
    pub fn brush(self) -> bool {
        matches!(self, Tree | Water | Mud | Grass)
    }
    fn color(self) -> Color {
        match self {
            Flag => GOLD,
            Water => Color::srgb_u8(108, 209, 255),
            Mud => Color::srgb_u8(246, 173, 116),
            Tree => Color::srgb_u8(154, 228, 115),
            Grass => Color::srgb_u8(216, 246, 158),
            _ => MINT,
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
struct Board {
    map: Map,
    start: usize,
    goal: usize,
}
impl Board {
    fn random(side: usize, rng: &mut fastrand::Rng) -> Self {
        let mut map = Map::grass(side);
        // Scatter overlapping patches, scaling both their size and count with the board.
        let radius = side.isqrt() / 2;
        for kind in [6, 3, 0] {
            let coverage = if kind == 0 { 24 } else { 14 };
            let mut remaining = map.len() * coverage / 100;
            while remaining > 0 {
                let x = rng.usize(0..side);
                let z = rng.usize(0..side);
                let r = rng.usize(1..=radius);
                for row in z.saturating_sub(r)..=(z + r).min(side - 1) {
                    for col in x.saturating_sub(r)..=(x + r).min(side - 1) {
                        if row.abs_diff(z).pow(2) + col.abs_diff(x).pow(2) <= r * r {
                            map[row * side + col] = kind;
                            remaining = remaining.saturating_sub(1);
                        }
                    }
                }
            }
        }

        // Pick opposite corners, with room for variation within each corner.
        let span = side / 3;
        let mut offset = || rng.usize(0..span) + side * rng.usize(0..span);
        let mut start = offset();
        let mut goal = map.len() - 1 - offset();
        if rng.bool() {
            start += side - span;
            goal -= side - span;
        }
        if rng.bool() {
            std::mem::swap(&mut start, &mut goal);
        }
        // Clear only trees on a winding four-way path, retaining terrain costs.
        let (mut x, mut z) = (start % side, start / side);
        let (gx, gz) = (goal % side, goal / side);
        while (x, z) != (gx, gz) {
            let tile = &mut map[z * side + x];
            *tile = (*tile).max(1);
            if z == gz || (x != gx && rng.bool()) {
                x = gx.clamp(x.saturating_sub(1), x + 1);
            } else {
                z = gz.clamp(z.saturating_sub(1), z + 1);
            }
        }
        map[start] = 1;
        map[goal] = 1;
        Self { map, start, goal }
    }
    fn resized(l: &Lab, side: usize) -> Self {
        let old = l.map.side();
        let mut map = Map::grass(side);
        let width = old.min(side);
        for (src, dst) in l.map.chunks(old).zip(map.chunks_mut(side)) {
            dst[..width].copy_from_slice(&src[..width]);
        }
        let a = l.map.point(l.start);
        let b = l.map.point(l.goal);
        let (start, goal) = match (map.cell(a), map.cell(b)) {
            (Some(start), Some(goal)) => (start, goal),
            (Some(start), None) => (start, Self::relocate(&mut map, start, b)),
            (None, Some(goal)) => (Self::relocate(&mut map, goal, a), goal),
            (None, None) => {
                let start = (0..map.len())
                    .min_by_key(|&i| (map[i] == 0, map.point(i).distance_squared(a) as usize))
                    .unwrap();
                map[start] = map[start].max(1);
                (start, Self::relocate(&mut map, start, b))
            }
        };
        Self { map, start, goal }
    }

    fn relocate(map: &mut Map, anchor: usize, target: Vec3) -> usize {
        // Flow field visits the entire connected component of the retained marker.
        let field = crate::plan(map, anchor, anchor, 8);
        let distance = |&i: &usize| map.point(i).distance_squared(target) as usize;
        if let Some(i) = field
            .seen
            .into_iter()
            .filter(|&i| i != anchor)
            .min_by_key(distance)
        {
            return i;
        }
        // An isolated marker needs exactly one adjacent tree removed.
        let neighbor = (0..map.len())
            .filter(|&i| map.point(i).distance_squared(map.point(anchor)) == 1.)
            .min_by_key(distance)
            .unwrap();
        map[neighbor] = 1;
        neighbor
    }

    fn current(l: &Lab) -> Self {
        Self {
            map: l.map.clone(),
            start: l.start,
            goal: l.goal,
        }
    }
    fn apply(self, l: &mut Lab) {
        l.map = self.map;
        l.start = self.start;
        l.goal = self.goal;
        l.dirty = true;
    }
    fn encode(&self) -> String {
        let mut s = format!("{} {}\n", self.start, self.goal);
        for row in self.map.chunks(self.map.side()) {
            for &v in row {
                s.push((b'0' + v) as char)
            }
            s.push('\n')
        }
        s
    }
    fn decode(s: &str) -> Option<Self> {
        let (head, body) = s.split_once('\n')?;
        let (a, b) = head.split_once(' ')?;
        let start: usize = a.parse().ok()?;
        let goal: usize = b.trim().parse().ok()?;
        let map = Map::from_tiles(
            body.bytes()
                .filter(|c| !c.is_ascii_whitespace())
                .map(|v| v.wrapping_sub(b'0'))
                .collect(),
        )?;
        (start < map.len()
            && goal < map.len()
            && start != goal
            && map[start] != 0
            && map[goal] != 0
            && map.iter().all(|v| matches!(v, 0 | 1 | 3 | 6)))
        .then_some(Self { map, start, goal })
    }
}
#[derive(Resource, Default)]
pub struct Editor {
    pub tool: Tool,
    pub hover: Option<usize>,
    undo: Vec<Board>,
    redo: Vec<Board>,
    stroke: bool,
    notice: &'static str,
    remaining: f32,
}
impl Editor {
    fn valid(&self, l: &Lab, i: usize, t: Tool) -> bool {
        match t {
            Start => i != l.goal && l.map[i] != 0,
            Flag => i != l.start && l.map[i] != 0,
            Tree => i != l.start && i != l.goal,
            _ => true,
        }
    }
    fn message(&mut self, msg: &'static str) {
        self.notice = msg;
        self.remaining = 2.;
    }
    fn change(&mut self, l: &mut Lab, next: Board) {
        let old = Board::current(l);
        if old == next {
            return;
        }
        if !self.stroke {
            if self.undo.len() >= 128 {
                self.undo.remove(0);
            }
            self.undo.push(old);
            self.redo.clear();
        }
        next.apply(l);
        self.remaining = 0.;
    }
    pub fn end(&mut self) {
        self.stroke = false;
    }
    pub fn paint(&mut self, l: &mut Lab, i: usize, t: Tool) {
        if !self.valid(l, i, t) {
            return;
        }
        let mut next = Board::current(l);
        match t {
            Start => next.start = i,
            Flag => next.goal = i,
            Tree => next.map[i] = 0,
            Water => next.map[i] = 6,
            Mud => next.map[i] = 3,
            Grass => next.map[i] = 1,
            _ => return,
        }
        if next != Board::current(l) {
            self.change(l, next);
            self.stroke = true;
        }
    }
    fn action(&mut self, l: &mut Lab, t: Tool) {
        self.end();
        self.remaining = 0.;
        match t {
            Undo => {
                if let Some(b) = self.undo.pop() {
                    self.redo.push(Board::current(l));
                    b.apply(l)
                }
            }
            Redo => {
                if let Some(b) = self.redo.pop() {
                    self.undo.push(Board::current(l));
                    b.apply(l)
                }
            }
            Random => {
                self.change(l, Board::random(l.map.side(), &mut fastrand::Rng::new()));
                self.message("Random map    N to reroll    Z to undo");
            }
            Clear => self.change(
                l,
                Board {
                    map: Map::grass(l.map.side()),
                    ..Board::current(l)
                },
            ),
            Grow | Shrink => {
                let old = l.map.side();
                let side = if t == Grow { old * 2 } else { old / 2 };
                if !(MIN_SIDE..=MAX_SIDE).contains(&side) {
                    self.message(if t == Grow {
                        "Maximum map size"
                    } else {
                        "Minimum map size"
                    });
                    return;
                }
                self.change(l, Board::resized(l, side));
                self.message(if t == Grow {
                    "Expanded map"
                } else {
                    "Cropped map    Z to undo"
                });
            }
            Save => {
                let tmp = "trailhead.map.tmp";
                let ok = fs::write(tmp, Board::current(l).encode())
                    .and_then(|_| fs::rename(tmp, FILE))
                    .is_ok();
                self.message(if ok { "Map saved" } else { "Save failed" })
            }
            Load => {
                if let Some(b) = fs::read_to_string(FILE)
                    .ok()
                    .and_then(|s| Board::decode(&s))
                {
                    self.change(l, b);
                    self.message("Map loaded")
                } else {
                    self.message("Missing or invalid map")
                }
            }
            _ => self.tool = t,
        }
    }
}
#[derive(Component)]
pub struct Hint;
pub fn setup(mut c: Commands) {
    c.spawn((
        Dock,
        Node {
            position_type: PositionType::Absolute,
            width: px(SIZE.x),
            height: px(SIZE.y),
            padding: UiRect::axes(px(16), px(12)),
            flex_direction: FlexDirection::Column,
            row_gap: px(7),
            ..default()
        },
    ))
    .with_children(|p| {
        p.spawn(Node {
            column_gap: px(5),
            ..default()
        })
        .with_children(|row| {
            for (t, name) in [
                (Start, "Start"),
                (Flag, "Flag"),
                (Tree, "Tree"),
                (Water, "Water"),
                (Mud, "Mud"),
                (Grass, "Grass"),
                (Undo, "Undo"),
                (Redo, "Redo"),
                (Random, "Random"),
                (Clear, "Clear"),
                (Save, "Save"),
                (Load, "Load"),
                (Shrink, "Map -"),
                (Grow, "Map +"),
            ] {
                row.spawn((
                    Button,
                    t,
                    Node {
                        width: px(if t == Random { 65 } else { 49 }),
                        height: px(34),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        border_radius: BorderRadius::all(px(11)),
                        ..default()
                    },
                ))
                .with_child((
                    Text::new(name),
                    TextFont {
                        font_size: FontSize::Px(14.),
                        ..default()
                    },
                ));
            }
        });
        p.spawn((
            Hint,
            Text::default(),
            TextFont {
                font_size: FontSize::Px(13.),
                ..default()
            },
            TextColor(MUTED),
        ));
    });
}
pub fn select(
    mut e: ResMut<Editor>,
    mut l: ResMut<Lab>,
    buttons: Query<(&Tool, &Interaction), Changed<Interaction>>,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
) {
    use KeyCode::*;
    e.remaining -= time.delta_secs();
    for (&t, &state) in &buttons {
        if state == Interaction::Pressed {
            e.action(&mut l, t);
        }
    }
    for (k, t) in [
        (BracketLeft, Shrink),
        (BracketRight, Grow),
        (KeyN, Random),
        (KeyB, Start),
        (KeyG, Flag),
        (Escape, Flag),
        (KeyT, Tree),
        (KeyU, Water),
        (KeyM, Mud),
        (KeyI, Grass),
        (KeyZ, Tool::Undo),
        (KeyY, Redo),
    ] {
        if keys.just_pressed(k) {
            e.action(&mut l, t)
        }
    }
    if keys.just_pressed(KeyC) {
        e.end();
        e.change(
            &mut l,
            Board {
                map: valley(),
                start: START,
                goal: 46,
            },
        );
    }
}
pub fn coord(i: usize, side: usize) -> String {
    let mut col = i % side + 1;
    let mut label = String::new();
    while col > 0 {
        col -= 1;
        label.insert(0, (b'A' + (col % 26) as u8) as char);
        col /= 26;
    }
    format!("{label}{}", i / side + 1)
}
pub fn display(
    e: Res<Editor>,
    l: Res<Lab>,
    mut hint: Single<&mut Text, With<Hint>>,
    mut buttons: Query<(&Tool, &Interaction, &mut BackgroundColor, &Children)>,
    mut labels: Query<&mut TextColor>,
    mut g: Gizmos,
) {
    let side = l.map.side();
    for (&t, &state, mut bg, kids) in &mut buttons {
        let disabled = (t == Undo && e.undo.is_empty())
            || (t == Redo && e.redo.is_empty())
            || (t == Grow && side == MAX_SIDE)
            || (t == Shrink && side == MIN_SIDE);
        let selected = t == e.tool;
        bg.0 = if selected {
            t.color()
        } else {
            Color::srgba(
                1.,
                1.,
                1.,
                if state != Interaction::None {
                    0.22
                } else {
                    0.07
                },
            )
        };
        if let Ok(mut label) = labels.get_mut(kids[0]) {
            label.0 = if selected {
                Color::BLACK
            } else if disabled {
                Color::srgb(0.5, 0.52, 0.54)
            } else if t.brush() || t == Start || t == Flag {
                t.color()
            } else {
                Color::WHITE
            };
        }
    }
    let mut detail = if e.tool.brush() {
        "Drag to paint    Alt + drag to orbit"
    } else {
        "Click to place    Drag to orbit"
    };
    let mut tile = String::new();
    if let Some(i) = e.hover {
        let valid = e.valid(&l, i, e.tool);
        let color = if valid {
            e.tool.color()
        } else {
            Color::srgb(1., 0.2, 0.2)
        };
        if !valid {
            detail = "Protected tile or blocked destination"
        }
        for w in [0.91, 0.96] {
            g.cube(
                Transform::from_translation(l.map.point(i) + Vec3::Y * 0.065)
                    .with_scale(Vec3::new(w, 0.08, w)),
                color,
            );
        }
        tile = format!(
            "{}   {}",
            coord(i, side),
            match l.map[i] {
                0 => "Tree / blocked",
                6 => "Water +6",
                3 => "Mud +3",
                _ => "Grass +1",
            }
        );
    }
    if e.remaining > 0. {
        detail = e.notice
    }
    let trees = l.map.iter().filter(|&&v| v == 0).count();
    hint.0 = format!(
        "  {side}x{side}   |   {} > {}   |   {trees} trees   |   {detail}    {tile}",
        coord(l.start, side),
        coord(l.goal, side)
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn random_maps_are_playable_and_serializable() {
        let mut rng = fastrand::Rng::with_seed(42);
        for side in [16, 32, 64, 128, 256] {
            for _ in 0..8 {
                let b = Board::random(side, &mut rng);
                assert_eq!(b.map.side(), side);
                assert!(Board::decode(&b.encode()).as_ref() == Some(&b));
                assert!(crate::plan(&b.map, b.start, b.goal, 2).found);
                for kind in [0, 1, 3, 6] {
                    assert!(b.map.contains(&kind));
                }
            }
        }
    }

    #[test]
    fn random_map_is_one_edit() {
        let mut l = Lab::default();
        let mut e = Editor::default();
        e.action(&mut l, Grow);
        let old = Board::current(&l);
        e.action(&mut l, Random);
        let new = Board::current(&l);
        assert_eq!(new.map.side(), old.map.side());
        assert!(new != old);
        e.action(&mut l, Undo);
        assert!(Board::current(&l) == old);
        e.action(&mut l, Redo);
        assert!(Board::current(&l) == new);
    }

    #[test]
    fn stroke_history_and_protection() {
        let mut l = Lab::default();
        let mut e = Editor::default();
        let old = Board::current(&l);
        for i in [0, 1, 2, old.start, old.goal] {
            e.paint(&mut l, i, Tree);
        }
        e.end();
        assert_eq!(l.map[..3], [0; 3]);
        assert!(l.map[l.start] > 0 && l.map[l.goal] > 0);
        e.paint(&mut l, 1, Start);
        e.paint(&mut l, old.start, Flag);
        assert_eq!((l.start, l.goal), (old.start, old.goal));
        e.action(&mut l, Undo);
        assert!(Board::current(&l) == old);
        e.action(&mut l, Redo);
        assert_eq!(l.map[..3], [0; 3]);
        e.action(&mut l, Clear);
        assert_eq!(l.map, Map::grass(16));
        e.action(&mut l, Undo);
        e.paint(&mut l, 1, Mud);
        e.action(&mut l, Redo);
        assert_eq!(l.map[1], 3);
    }
    #[test]
    fn saved_map_validation() {
        let mut b = Board::current(&Lab::default());
        b.map[0] = 3;
        assert!(Board::decode(&b.encode()) == Some(b.clone()));
        assert!(Board::decode("0 1\n111").is_none());
        b.map[b.start] = 0;
        assert!(Board::decode(&b.encode()).is_none());
        b.goal = b.map.len();
        assert!(Board::decode(&b.encode()).is_none());
    }
    #[test]
    fn shrink_random_boards_to_minimum() {
        let mut rng = fastrand::Rng::with_seed(123);
        let mut l = Lab::default();
        let mut e = Editor::default();
        for _ in 0..8 {
            let original = Board::random(MAX_SIDE, &mut rng);
            original.clone().apply(&mut l);
            for side in [128, 64, 32, 16, 16] {
                e.action(&mut l, Shrink);
                assert_eq!(l.map.side(), side);
                assert!(Board::decode(&Board::current(&l).encode()).is_some());
            }
            for _ in 0..4 {
                e.action(&mut l, Undo);
            }
            assert!(Board::current(&l) == original);
        }
    }

    #[test]
    fn crop_with_blocked_or_isolated_markers() {
        for (start, goal) in [(0, 1023), (1023, 0), (1022, 1023)] {
            let mut l = Lab {
                map: Map::grass(32),
                start,
                goal,
                ..default()
            };
            l.map.fill(0);
            l.map[start] = 3;
            l.map[goal] = 6;
            let b = Board::resized(&l, 16);
            assert_ne!(b.start, b.goal);
            assert!(crate::plan(&b.map, b.start, b.goal, 2).found);
            assert_eq!(b.map.iter().filter(|&&v| v != 0).count(), 2);
            if start == 0 || goal == 0 {
                assert_eq!(b.map[0], l.map[0]);
            }
        }
    }

    #[test]
    fn resize_history_and_save() {
        let mut l = Lab::default();
        let mut e = Editor::default();
        let original = Board::current(&l);
        for side in [32, 64, 128, 256] {
            e.action(&mut l, Grow);
            assert_eq!(l.map.side(), side);
            assert_eq!(l.map.point(l.start), original.map.point(original.start));
            assert_eq!(l.map.point(l.goal), original.map.point(original.goal));
            for i in 0..256 {
                assert_eq!(
                    l.map[l.map.cell(original.map.point(i)).unwrap()],
                    original.map[i]
                );
            }
            assert_eq!(l.map[side * side - 1], 1);
            let b = Board::current(&l);
            assert!(Board::decode(&b.encode()) == Some(b));
        }
        e.action(&mut l, Grow);
        assert_eq!(l.map.side(), 256);
        e.paint(&mut l, 65535, Flag);
        e.action(&mut l, Shrink);
        assert_eq!(l.map.side(), 128);
        assert_eq!(l.goal, 128 * 128 - 1);
        e.action(&mut l, Undo);
        assert_eq!(l.goal, 65535);
        e.action(&mut l, Undo);
        e.paint(&mut l, 65535, Mud);
        e.action(&mut l, Shrink);
        assert_eq!(l.map.side(), 128);
        e.action(&mut l, Undo);
        assert_eq!(l.map[65535], 3);
        e.action(&mut l, Redo);
        for _ in 0..3 {
            e.action(&mut l, Shrink);
        }
        assert!(Board::current(&l) == original);
        assert_eq!(coord(65535, 256), "IV256");
        assert_eq!(coord(26, 32), "AA1");
        assert!(Board::decode(&format!("0 1\n{}", "1".repeat(17 * 17))).is_none());
    }
    #[test]
    fn largest_board_all_modes() {
        let mut l = Lab {
            map: Map::grass(MAX_SIDE),
            start: 0,
            goal: MAX_SIDE * MAX_SIDE - 1,
            ..default()
        };
        for mode in 0..10 {
            l.mode = mode;
            l.reset();
            assert!(l.plan.found, "mode {mode}");
            assert_eq!(l.plan.route.last(), Some(&l.map.point(l.goal)));
            if mode == 8 {
                assert_eq!(l.plan.seen.len(), l.map.len());
            }
        }
        assert_eq!(l.map.cell(Vec3::new(256., 0., 0.)), None);
        assert_eq!(plan_distance(&l), 510);
        fn plan_distance(l: &Lab) -> usize {
            crate::plan(&l.map, l.start, l.goal, 4).route.len() - 1
        }
    }
    #[test]
    fn fragmented_regions() {
        let mut map = Map::grass(64);
        for i in 0..map.len() {
            if i % 64 % 2 == 1 && i / 64 % 2 == 0 {
                map[i] = 0;
            }
        }
        for mode in [5, 9] {
            let p = crate::plan(&map, 0, map.len() - 1, mode);
            assert!(p.boxes.len() > 256 && p.found);
        }
    }
    #[test]
    fn custom_start_all_modes() {
        let mut l = Lab::default();
        let mut e = Editor::default();
        e.action(&mut l, Clear);
        e.paint(&mut l, 255, Start);
        e.end();
        e.paint(&mut l, 0, Flag);
        for mode in 0..10 {
            l.mode = mode;
            l.reset();
            assert_eq!(l.agents[0].pos, l.map.point(255));
            assert_eq!(l.plan.route.first(), Some(&l.map.point(255)));
            assert_eq!(l.plan.route.last(), Some(&l.map.point(0)));
            assert!(
                l.agents
                    .iter()
                    .all(|a| a.pos.distance(l.map.point(255)) < 7.)
            );
        }
    }
}
