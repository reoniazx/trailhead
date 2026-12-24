use crate::{
    GOLD, Lab, MINT, MODES, MUTED,
    trace::{self, Event},
};
use bevy::prelude::*;
use crossbeam_channel::{Receiver, TryRecvError};
use std::sync::LazyLock;

static SEARCH: LazyLock<Vec<&str>> = LazyLock::new(|| include_str!("search.rs").lines().collect());
static SIM: LazyLock<Vec<&str>> = LazyLock::new(|| include_str!("sim.rs").lines().collect());
pub const SIZE: Vec2 = Vec2::new(660., 428.);
const ROWS: usize = 15;

#[derive(Component)]
pub struct Panel;
#[derive(Component, PartialEq)]
pub enum Action {
    Toggle,
    Play,
    Step,
    Visit,
    Move,
}
#[derive(Component)]
pub enum Label {
    Header,
    Row(usize),
    Watch,
}

#[derive(Resource, Default)]
pub struct Code {
    pub open: bool,
    pub pos: Option<Vec2>,
    pub drag: Option<Vec2>,
    pub hidden: bool,
    search: Option<Receiver<Event>>,
    motion: std::vec::IntoIter<Event>,
    pending: Vec<(Vec3, Vec3, usize, f32)>,
    line: usize,
    in_sim: bool,
    watch: String,
    hits: usize,
    counts: [Vec<usize>; 2],
    credit: f32,
    step: bool,
    visit: bool,
    done: bool,
}

pub fn setup(mut c: Commands) {
    c.spawn((
        Panel,
        Interaction::default(),
        GlobalZIndex(12),
        BackgroundColor(Color::srgba(0.025, 0.055, 0.09, 0.97)),
        Node {
            position_type: PositionType::Absolute,
            display: Display::None,
            width: px(SIZE.x),
            height: px(SIZE.y),
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(14)),
            border_radius: BorderRadius::all(px(15)),
            overflow: Overflow::clip(),
            ..default()
        },
    ))
    .with_children(|p| {
        let label = |row, h, size| {
            (
                row,
                Text::default(),
                TextLayout::no_wrap(),
                TextFont {
                    font_size: FontSize::Px(size),
                    ..default()
                },
                TextColor(MINT),
                BackgroundColor(Color::NONE),
                Node {
                    height: px(h),
                    width: percent(100),
                    ..default()
                },
            )
        };
        p.spawn(label(Label::Header, 33., 16.));
        for i in 0..ROWS {
            p.spawn(label(Label::Row(i), 20., 15.));
        }
        p.spawn(label(Label::Watch, 36., 15.));
        p.spawn(Node {
            column_gap: px(8),
            ..default()
        })
        .with_children(|bar| {
            for (action, name) in [
                (Action::Play, "Space  Play / Pause"),
                (Action::Step, ".  Step"),
                (Action::Visit, "Enter  Node"),
                (Action::Move, "O  Motion"),
                (Action::Toggle, "J  Close"),
            ] {
                bar.spawn((
                    action,
                    Interaction::default(),
                    Text::new(name),
                    TextColor(MINT),
                    TextFont {
                        font_size: FontSize::Px(14.),
                        ..default()
                    },
                    Node {
                        height: px(28),
                        padding: UiRect::axes(px(10), px(4)),
                        border_radius: BorderRadius::all(px(6)),
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.09, 0.21, 0.26)),
                ));
            }
        });
    });
}

pub fn input(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Query<(&Action, &Interaction), Changed<Interaction>>,
    mut code: ResMut<Code>,
    mut lab: ResMut<Lab>,
) {
    let pressed = |a| {
        buttons
            .iter()
            .any(|(b, s)| *b == a && *s == Interaction::Pressed)
    };
    if keys.just_pressed(KeyCode::KeyJ) || pressed(Action::Toggle) {
        code.open = !code.open;
        if code.open {
            lab.dirty = true;
        } else {
            code.search = None;
            code.motion = Default::default();
            code.pending.clear();
        }
    }
    if !code.open {
        return;
    }
    if lab.dirty {
        *code = Code {
            open: true,
            pos: code.pos,
            hidden: code.hidden,
            search: Some(trace::search(&lab)),
            step: true,
            ..default()
        };
    }
    if pressed(Action::Play) {
        lab.paused = !lab.paused;
    }
    if keys.just_pressed(KeyCode::Space) || pressed(Action::Play) {
        code.visit = false;
    }
    if keys.just_pressed(KeyCode::Period) || pressed(Action::Step) {
        lab.paused = true;
        code.visit = false;
        code.step = true;
    }
    if code.search.is_some() && (keys.just_pressed(KeyCode::Enter) || pressed(Action::Visit)) {
        lab.paused = true;
        code.visit = true;
    }
    if code.search.is_some() && (keys.just_pressed(KeyCode::KeyO) || pressed(Action::Move)) {
        code.search = None;
        code.visit = false;
        lab.reveal = lab.plan.seen.len() as f32;
        code.step = true;
    }
}

impl Code {
    pub fn advance(&mut self, lab: &mut Lab, dt: f32) {
        if self.done {
            return;
        }
        if !lab.paused {
            self.credit = (self.credit + dt * lab.speed * 6.).min(1.5);
        }
        if !self.visit && !self.step && (lab.paused || self.credit < 1.) {
            return;
        }
        // Seek in bounded slices so input and rendering stay responsive.
        for _ in 0..2048 {
            let event = if let Some(rx) = &self.search {
                match rx.try_recv() {
                    Ok(e) => e,
                    Err(TryRecvError::Empty) => return,
                    Err(TryRecvError::Disconnected) => {
                        self.search = None;
                        self.visit = false;
                        self.step = true;
                        continue;
                    }
                }
            } else {
                if self.motion.len() == 0 {
                    if lab.agents.iter().all(|a| a.finished()) {
                        self.done = true;
                        return;
                    }
                    // Commit the simulated tick only when the presenter reaches
                    // its last statement. Paths are immutable during movement.
                    self.pending
                        .extend(lab.agents.iter().map(|a| (a.pos, a.vel, a.next, a.cost)));
                    self.motion = trace::motion(lab).into_iter();
                    for (a, state) in lab.agents.iter_mut().zip(&mut self.pending) {
                        let next = (a.pos, a.vel, a.next, a.cost);
                        (a.pos, a.vel, a.next, a.cost) = *state;
                        *state = next;
                    }
                }
                let event = self.motion.next().unwrap();
                if self.motion.len() == 0 {
                    for (a, state) in lab.agents.iter_mut().zip(self.pending.drain(..)) {
                        (a.pos, a.vel, a.next, a.cost) = state;
                    }
                }
                event
            };
            self.hits += 1;
            if !self.in_sim && self.search.is_none() {
                self.in_sim = true;
                self.watch.clear();
            }
            self.line = event.line;
            let counters = &mut self.counts[usize::from(self.in_sim)];
            if counters.len() <= event.line {
                counters.resize(event.line + 1, 0);
            }
            counters[event.line] += 1;
            if !event.value.is_empty() {
                self.watch = format!(
                    "{} L{}   {}",
                    if self.in_sim { "sim.rs" } else { "search.rs" },
                    event.line,
                    event.value
                );
            }
            if let Some(n) = event.seen {
                lab.reveal = n as f32;
                self.visit = false;
            }
            if !self.visit {
                self.credit = if self.step { 0. } else { self.credit - 1. };
                self.step = false;
                break;
            }
        }
    }
}

pub fn display(
    code: Res<Code>,
    lab: Res<Lab>,
    scale: Res<UiScale>,
    mut panel: Single<&mut Node, With<Panel>>,
    mut labels: Query<(
        &Label,
        &mut Text,
        &mut TextColor,
        &mut BackgroundColor,
        &mut TextFont,
    )>,
    mut previous: Local<String>,
) {
    let visible = code.open && !code.hidden;
    panel.display = if visible {
        Display::Flex
    } else {
        Display::None
    };
    let pos = code.pos.unwrap_or_default() / scale.0;
    panel.left = px(pos.x);
    panel.top = px(pos.y);
    if !visible {
        return;
    }
    let (file, lines) = if code.in_sim {
        ("sim.rs", &*SIM)
    } else {
        ("search.rs", &*SEARCH)
    };
    let state = if code.done {
        "DONE"
    } else if code.visit {
        "SEEK"
    } else if lab.paused {
        "PAUSED"
    } else {
        "LIVE"
    };
    let count = code.counts[usize::from(code.in_sim)]
        .get(code.line)
        .copied()
        .unwrap_or(0);
    let header = format!(
        "RUST   {}    {}:{}    {}    #{}    Line hits {}",
        MODES[lab.mode], file, code.line, state, code.hits, count
    );
    if *previous == header && code.hits > 1 {
        return;
    }
    previous.clone_from(&header);
    let start = code.line.saturating_sub(ROWS / 2 + 1);
    for (label, mut text, mut color, mut bg, mut font) in &mut labels {
        let value = match *label {
            Label::Header => header.clone(),
            Label::Watch => format!("Last value    {}", code.watch),
            Label::Row(i) => {
                let n = start + i + 1;
                let active = n == code.line;
                let line = lines.get(n - 1).copied().unwrap_or("");
                color.0 = if active {
                    GOLD
                } else if line.trim_start().starts_with("//") {
                    MUTED
                } else {
                    Color::srgb(0.83, 0.89, 0.96)
                };
                bg.0 = if active {
                    Color::srgb(0.21, 0.17, 0.095)
                } else {
                    Color::NONE
                };
                format!("{} {n:3}  {line}", if active { ">" } else { " " })
            }
        };
        if text.0 != value {
            let max = if matches!(label, Label::Header) {
                16.
            } else {
                15.
            };
            font.font_size = FontSize::Px((1000. / value.chars().count() as f32).min(max));
            text.0 = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_locations_and_visits_match_all_modes() {
        for mode in 0..MODES.len() {
            let mut lab = Lab { mode, ..default() };
            lab.reset();
            let mut seen = 0;
            let mut assignment = false;
            for event in trace::search(&lab) {
                let line = SEARCH[event.line - 1].trim();
                assert!(!line.is_empty() && !line.starts_with("#["), "{line}");
                if let Some(n) = event.seen {
                    assert!(line.contains("p.seen.push(i)"), "{line}");
                    assert_eq!(n, seen + 1);
                    assert_eq!(event.value, format!("i = {}", lab.plan.seen[seen]));
                    seen = n;
                }
                if line.contains("cost[j] = d") {
                    assert!(event.value.starts_with("cost["), "{}", event.value);
                    assignment = true;
                }
                assert!(event.value.len() < 150);
            }
            assert_eq!(seen, lab.plan.seen.len());
            if mode == 3 {
                assert!(assignment);
            }
            lab.reveal = seen as f32;
            let events = trace::motion(&mut lab);
            let lines: Vec<_> = events.iter().map(|e| SIM[e.line - 1].trim()).collect();
            assert!(lines.contains(&"a.pos = next;"), "{lines:?}");
            if mode == 6 {
                assert!(lines.contains(&"let len = d.length();"));
            }
            if mode == 7 {
                assert!(lines.contains(&"let v = turn * pref;"));
            }
        }
    }

    #[test]
    fn panel_steps_seeks_and_resets() {
        let mut app = App::new();
        app.init_resource::<Code>()
            .init_resource::<Lab>()
            .init_resource::<UiScale>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (
                    input,
                    |mut lab: ResMut<Lab>| {
                        if lab.dirty {
                            lab.reset();
                        }
                    },
                    crate::advance,
                    display,
                )
                    .chain(),
            )
            .init_resource::<Time>();
        app.world_mut().resource_mut::<Lab>().paused = true;
        let press = |app: &mut App, key| {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
        };
        let wait = |app: &mut App| {
            for _ in 0..100 {
                let code = app.world().resource::<Code>();
                if !code.step && !code.visit {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
                app.update();
            }
            panic!("trace stalled");
        };
        press(&mut app, KeyCode::KeyJ);
        wait(&mut app);
        app.update();
        assert_eq!(app.world().resource::<Code>().hits, 1);
        press(&mut app, KeyCode::Period);
        wait(&mut app);
        assert_eq!(app.world().resource::<Code>().hits, 2);
        press(&mut app, KeyCode::Enter);
        wait(&mut app);
        assert_eq!(app.world().resource::<Lab>().reveal, 1.);
        press(&mut app, KeyCode::KeyO);
        assert!(app.world().resource::<Code>().in_sim);
        assert_eq!(app.world().resource::<Lab>().agents[0].cost, 0.);
        let remaining = app.world().resource::<Code>().motion.len();
        for _ in 0..remaining {
            press(&mut app, KeyCode::Period);
        }
        assert!(app.world().resource::<Lab>().agents[0].cost > 0.);
        app.world_mut().resource_mut::<Lab>().dirty = true;
        app.update();
        wait(&mut app);
        assert_eq!(app.world().resource::<Lab>().reveal, 0.);
        let world = app.world_mut();
        assert!(
            world
                .query::<(&Label, &Text)>()
                .iter(world)
                .any(|(l, t)| matches!(l, Label::Row(_))
                    && t.0.starts_with('>')
                    && t.0.contains("let n = map.side()"))
        );
        press(&mut app, KeyCode::KeyJ);
        assert!(!app.world().resource::<Code>().open);
    }
}
