use crate::search::*;
use bevy::prelude::*;

const BASE_SPEED: f32 = 3.0;

#[trace_macro::trace]
pub fn ground_speed(cost: u8) -> f32 {
    BASE_SPEED / cost.max(1) as f32
}

#[derive(Clone)]
pub struct Agent {
    pub pos: Vec3,
    pub vel: Vec3,
    pub path: Vec<Vec3>,
    pub next: usize,
    pub cost: f32,
}
impl Agent {
    pub fn finished(&self) -> bool {
        self.next >= self.path.len()
    }
}
#[derive(Resource)]
pub struct Lab {
    pub map: Map,
    pub start: usize,
    pub goal: usize,
    pub mode: usize,
    pub agent_count: Option<usize>,
    pub plan: Plan,
    pub agents: Vec<Agent>,
    pub(crate) peers: Vec<(Vec3, Vec3)>,
    pub paused: bool,
    pub speed: f32,
    pub reveal: f32,
    pub overlay: bool,
    pub dirty: bool,
}
impl Default for Lab {
    fn default() -> Self {
        Self {
            map: Map::grass(MIN_SIDE),
            start: START,
            goal: 46,
            mode: 4,
            agent_count: None,
            plan: Plan::default(),
            agents: vec![],
            peers: Vec::new(),
            paused: true,
            speed: 1.,
            reveal: 0.,
            overlay: true,
            dirty: true,
        }
    }
}
impl Lab {
    pub const MAX_AGENTS: usize = 128;
    pub fn default_agent_count(mode: usize) -> usize {
        match mode {
            6 | 7 => 12,
            8 => 32,
            _ => 1,
        }
    }
    pub fn agent_count(&self) -> usize {
        let max = self.map.len().saturating_sub(1).clamp(1, Self::MAX_AGENTS);
        self.agent_count
            .unwrap_or_else(|| Self::default_agent_count(self.mode))
            .clamp(1, max)
    }
    pub fn set_agents(&mut self, count: usize) {
        let max = self.map.len().saturating_sub(1).clamp(1, Self::MAX_AGENTS);
        let next = count.clamp(1, max);
        if next != self.agent_count() {
            self.agent_count = Some(next);
            self.dirty = true;
        }
    }
    pub fn adjust_agents(&mut self, delta: isize) {
        self.set_agents(self.agent_count().saturating_add_signed(delta));
    }
    pub fn reset(&mut self) {
        self.plan = plan(&self.map, self.start, self.goal, self.mode);
        self.reveal = 0.;
        self.dirty = false;
        self.agents.clear();
        let count = self.agent_count();
        let mut spawns = vec![self.start];
        if count > 1 {
            spawns.extend(
                (0..self.map.len())
                    .filter(|&i| i != self.start && i != self.goal && self.map[i] > 0),
            );
            let start = self.map.point(self.start);
            let key = |&i: &usize| (self.map.point(i).distance_squared(start) as u32, i);
            if spawns.len() > count {
                spawns.select_nth_unstable_by_key(count, key);
                spawns.truncate(count);
            }
            spawns.sort_by_key(key);
        }
        for i in spawns.into_iter().take(count) {
            let path = if i == self.start {
                self.plan.route.clone()
            } else if self.mode == 8 {
                let mut path = vec![self.map.point(i)];
                let mut j = i;
                while self.plan.field[j] != self.map.len() {
                    j = self.plan.field[j];
                    path.push(self.map.point(j))
                }
                path
            } else {
                plan(&self.map, i, self.goal, self.mode).route
            };
            self.agents.push(Agent {
                pos: self.map.point(i),
                vel: Vec3::ZERO,
                path,
                next: 1,
                cost: 0.,
            });
        }
    }
    #[trace_macro::trace]
    pub fn step(&mut self, dt: f32) {
        if self.reveal < self.plan.seen.len() as f32 {
            self.reveal += dt * (self.plan.seen.len() as f32 / 4.).max(85.);
            return;
        }
        let group = matches!(self.mode, 6 | 7);
        // Snapshot before moving anyone so every agent sees the same instant.
        if group {
            self.peers.clear();
            self.peers.extend(
                self.agents
                    .iter()
                    .filter(|a| !a.finished())
                    .map(|a| (a.pos, a.vel)),
            );
        }
        for a in &mut self.agents {
            if a.finished() {
                a.vel = Vec3::ZERO;
                continue;
            }
            let delta = a.path[a.next] - a.pos;
            let speed = if self.mode == 9 {
                BASE_SPEED
            } else {
                // A mesh segment stays inside a single terrain region.
                let sample = if self.mode == 5 {
                    a.path[a.next - 1].midpoint(a.path[a.next])
                } else {
                    a.path[a.next]
                };
                ground_speed(self.map[self.map.cell(sample).unwrap()])
            };
            let pref = delta.normalize_or_zero() * speed;
            let v = match self.mode {
                6 => boids(a, &self.peers, pref),
                7 => avoid(a, &self.peers, pref, &self.map),
                _ => pref,
            };
            let mut next = a.pos + v * dt;
            let reached = delta.length() <= speed * dt + if group { 0.09 } else { 0. };
            if reached {
                next = a.path[a.next];
                a.next += 1
            }
            if self.mode != 9 && !walkable(&self.map, next) {
                let fallback = a.pos + pref * dt;
                next = if walkable(&self.map, fallback) {
                    fallback
                } else {
                    a.pos
                }
            }
            a.vel = (next - a.pos) / dt;
            a.cost += a.pos.distance(next) * BASE_SPEED / speed;
            a.pos = next;
            crate::trace::finish_agent();
        }
    }
}
#[trace_macro::trace]
fn walkable(map: &Map, p: Vec3) -> bool {
    map.cell(p).is_some_and(|i| map[i] != 0)
}
#[trace_macro::trace]
fn boids(a: &Agent, peers: &[(Vec3, Vec3)], pref: Vec3) -> Vec3 {
    let (mut separate, mut align, mut center, mut n) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, 0.);
    for &(pos, v) in peers {
        let d = a.pos - pos;
        let len = d.length();
        if len > 0.001 && len < 1.7 {
            separate += d / len * (0.85 - len).max(0.) * 5.;
            align += v - a.vel;
            center -= d;
            n += 1.;
        }
    }
    if n == 0. {
        return pref;
    }
    (pref + separate + (align * 0.16 + center * 0.35) / n).clamp_length_max(pref.length())
}
// Sample possible velocities. In the reciprocal frame each agent assumes
// the other takes the opposite velocity change over the prediction horizon.
#[trace_macro::trace]
fn avoid(a: &Agent, peers: &[(Vec3, Vec3)], pref: Vec3, map: &Map) -> Vec3 {
    let mut best = (f32::INFINITY, pref);
    static TURNS: std::sync::LazyLock<[Quat; 21]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|i| Quat::from_rotation_y((i as f32 - 10.) * 0.15))
    });
    for &turn in TURNS.iter() {
        let v = turn * pref;
        // Collision penalties can only increase, and ties keep the first turn.
        let mut penalty = v.distance(pref);
        if penalty >= best.0 {
            continue;
        }
        if !walkable(map, a.pos + v * 0.09) {
            continue;
        }
        for &(pos, vel) in peers {
            let d = pos - a.pos;
            if d.length_squared() > 9. || d == Vec3::ZERO {
                continue;
            }
            let relative = 2. * v - a.vel - vel;
            let t = (d.dot(relative) / relative.length_squared().max(0.001)).clamp(0., 0.55);
            if t > 0. && (d - relative * t).length() < 0.45 {
                penalty += 1. / (0.1 + t);
                if penalty >= best.0 {
                    break;
                }
            }
        }
        if penalty < best.0 {
            best = (penalty, v)
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;
    fn weight(p: &Plan, m: &Map) -> u32 {
        p.route
            .iter()
            .skip(1)
            .map(|&v| m[m.cell(v).unwrap()] as u32)
            .sum()
    }
    #[test]
    fn optimal_routes() {
        let map = valley();
        for i in 0..map.len() {
            if map[i] == 0 {
                continue;
            }
            let d = plan(&map, START, i, 3);
            for mode in [4, 8] {
                let route = plan(&map, START, i, mode);
                assert_eq!(d.found, route.found);
                assert_eq!(weight(&route, &map), weight(&d, &map));
            }
        }
    }
    #[test]
    fn entry_weights_match_travel_time_and_cost() {
        for weight in [1, 3, 6] {
            let mut lab = Lab {
                map: Map::grass(16),
                start: 0,
                goal: 1,
                mode: 3,
                ..default()
            };
            lab.map[0] = 6;
            lab.map[1] = weight;
            lab.reset();
            lab.reveal = lab.plan.seen.len() as f32;
            let mut ticks = 0;
            while !lab.agents[0].finished() {
                lab.step(1. / 120.);
                ticks += 1;
                assert!(ticks <= 241);
            }
            assert!((ticks - 40 * i32::from(weight)).abs() <= 1);
            assert_eq!(lab.plan.cost[1], u32::from(weight));
            assert!((lab.agents[0].cost - f32::from(weight)).abs() < 0.001);
        }
    }
    #[test]
    fn river() {
        let mut m = Map::grass(16);
        m[1] = 6;
        assert_eq!(weight(&plan(&m, 0, 2, 2), &m), 7);
        assert_eq!(weight(&plan(&m, 0, 2, 4), &m), 4);
    }
    #[test]
    fn fly_over() {
        let mut m = Map::grass(16);
        m[16..32].fill(0);
        for mode in 0..9 {
            assert!(!plan(&m, 0, 32, mode).found)
        }
        let flight = plan(&m, 0, 32, 9);
        assert!(flight.found);
        assert!(flight.route.iter().any(|p| p.y >= 1.5));
    }
    #[test]
    fn valley_replay() {
        for mode in 0..10 {
            let mut lab = Lab {
                map: valley(),
                mode,
                ..default()
            };
            lab.reset();
            for _ in 0..12000 {
                lab.step(1. / 120.);
                if lab.agents.iter().all(Agent::finished) {
                    break;
                }
            }
            let arrived = lab
                .agents
                .iter()
                .filter(|a| a.pos == lab.map.point(lab.goal))
                .count();
            println!(
                "{mode} {arrived} of {} cost {} visits {}",
                lab.agents.len(),
                lab.agents[0].cost,
                lab.plan.seen.len()
            );
            assert_eq!(arrived, if mode == 0 { 0 } else { lab.agents.len() });
        }
    }
}
