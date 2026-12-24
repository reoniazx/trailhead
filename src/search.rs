use bevy::prelude::*;
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, VecDeque},
};

pub const MIN_SIDE: usize = 16;
pub const MAX_SIDE: usize = 256;
pub const START: usize = 193;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Map(Vec<u8>); // 0 blocked, otherwise time per step

impl std::ops::Deref for Map {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.0
    }
}
impl std::ops::DerefMut for Map {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.0
    }
}
impl Map {
    pub fn from_tiles(tiles: Vec<u8>) -> Option<Self> {
        let side = tiles.len().isqrt();
        (side.is_power_of_two()
            && (MIN_SIDE..=MAX_SIDE).contains(&side)
            && side * side == tiles.len())
        .then_some(Self(tiles))
    }
    pub fn grass(side: usize) -> Self {
        Self::from_tiles(vec![1; side * side]).unwrap()
    }
    pub fn side(&self) -> usize {
        self.len().isqrt()
    }
    pub fn point(&self, i: usize) -> Vec3 {
        let n = self.side();
        Vec3::new((i % n) as f32, 0., (i / n) as f32)
    }
    pub fn cell(&self, p: Vec3) -> Option<usize> {
        let n = self.side() as i32;
        let (x, z) = (p.x.round() as i32, p.z.round() as i32);
        ((0..n).contains(&x) && (0..n).contains(&z)).then_some((z * n + x) as usize)
    }
}
pub const MODES: [&str; 10] = [
    "Direct",
    "Depth first",
    "Breadth first",
    "Dijkstra",
    "A* search",
    "NavMesh",
    "Boids",
    "RVO",
    "Flow field",
    "Octree",
];
pub fn valley() -> Map {
    let mut map = Map::grass(MIN_SIDE);
    for (i, tile) in map.iter_mut().enumerate() {
        let (x, z) = (i % MIN_SIDE, i / MIN_SIDE);
        *tile = match (x, z) {
            (4, 4..=13)
            | (5..=6, 4)
            | (11, 2..=10)
            | (12..=13, 10)
            | (1..=2, 2..=3)
            | (13..=14, 13..=14)
            | (6, 10..=11)
            | (9, 0..=1)
            | (0, 7)
            | (15, 6) => 0,
            (7..=8, 2..=14) if z != 5 => 6,
            _ => 1,
        }
    }
    map
}
#[derive(Default)]
pub struct Plan {
    pub route: Vec<Vec3>,
    pub seen: Vec<usize>,
    // Grid predecessors (next hops for reverse search), or parent regions.
    pub field: Vec<usize>,
    pub cost: Vec<u32>,
    pub region_cost: Vec<f32>,
    pub boxes: Vec<Region>,
    pub found: bool,
}
#[trace_macro::trace]
pub fn plan(map: &Map, start: usize, end: usize, mode: usize) -> Plan {
    let n = map.side();
    let mut p = Plan::default();
    if mode == 0 {
        let a = map.point(start);
        let b = map.point(end);
        p.route.push(a);
        let steps = n * 16;
        for k in 1..=steps {
            let v = a.lerp(b, k as f32 / steps as f32);
            let i = map.cell(v).unwrap();
            if map[i] == 0 {
                return p;
            }
            if p.seen.last() != Some(&i) {
                p.seen.push(i);
            }
            p.route.push(v);
        }
        p.found = true;
        return p;
    }
    if mode == 5 || mode == 9 {
        return regions(map, start, end, mode == 9);
    }
    grid_plan(map, start, end, mode, false)
}

// Complete the distance table on demand without changing the recorded search.
pub fn distances(map: &Map, start: usize) -> Plan {
    grid_plan(map, start, start, 3, true)
}

#[trace_macro::trace]
fn grid_plan(map: &Map, start: usize, end: usize, mode: usize, exhaustive: bool) -> Plan {
    let mut p = Plan::default();
    let n = map.side();
    let reverse = mode == 8;
    let (source, target) = if reverse { (end, start) } else { (start, end) };
    let mut prev = vec![map.len(); map.len()];
    let mut cost = vec![u32::MAX; map.len()];
    cost[source] = 0;
    let mut queue = VecDeque::from([source]);
    let mut heap = BinaryHeap::from([Reverse((0, 0, source))]);
    let weighted = mode >= 3;
    loop {
        let i = if weighted {
            let Some(Reverse((_, d, i))) = heap.pop() else {
                break;
            };
            if cost[i] != d {
                continue;
            }
            i
        } else if mode == 1 {
            let Some(i) = queue.pop_back() else { break };
            i
        } else {
            let Some(i) = queue.pop_front() else { break };
            i
        };
        p.seen.push(i);
        if i == target && !reverse && !exhaustive {
            break;
        }
        for j in [i + 1, i.wrapping_sub(n), i.wrapping_sub(1), i + n] {
            if j >= map.len() || map[j] == 0 || (j % n).abs_diff(i % n) > 1 {
                continue;
            }
            let step_cost = if weighted {
                map[if reverse { i } else { j }] as u32
            } else {
                1
            };
            let d = cost[i] + step_cost;
            if d >= cost[j] || (!weighted && cost[j] != u32::MAX) {
                continue;
            }
            cost[j] = d;
            prev[j] = i;
            if weighted {
                let h = if (4..=7).contains(&mode) {
                    (j % n).abs_diff(target % n) + (j / n).abs_diff(target / n)
                } else {
                    0
                };
                heap.push(Reverse((d + h as u32, d, j)));
            } else {
                queue.push_back(j)
            }
        }
    }
    if cost[target] != u32::MAX {
        p.found = true;
        let mut i = target;
        while i != map.len() {
            p.route.push(map.point(i));
            i = prev[i]
        }
        if !reverse {
            p.route.reverse()
        }
    }
    p.field = prev;
    p.cost = cost;
    p
}

// Bounds use cell edges. A portal exists only for a shared face with positive area.
#[derive(Clone, Copy)]
pub struct Region {
    pub lo: Vec3,
    pub hi: Vec3,
}
impl Region {
    pub fn center(self) -> Vec3 {
        (self.lo + self.hi) * 0.5
    }
    pub fn contains(self, v: Vec3) -> bool {
        v.cmpge(self.lo).all() && v.cmplt(self.hi).all()
    }
    #[trace_macro::trace]
    fn portal(self, b: Self) -> Option<Vec3> {
        let lo = self.lo.max(b.lo);
        let hi = self.hi.min(b.hi);
        (hi.cmpge(lo).all() && hi.cmpeq(lo).bitmask().count_ones() == 1).then_some((hi + lo) * 0.5)
    }
}
#[trace_macro::trace]
fn octants(map: &Map, lo: UVec3, size: u32, out: &mut Vec<Region>) {
    let hi = lo + size;
    let occupied = lo.y < 2
        && (lo.z..hi.z)
            .any(|z| (lo.x..hi.x).any(|x| map[(z * map.side() as u32 + x) as usize] == 0));
    if !occupied {
        out.push(Region {
            lo: lo.as_vec3() - 0.5,
            hi: hi.as_vec3() - 0.5,
        });
    } else if size > 1 {
        for i in 0..8 {
            let offset = UVec3::new(i & 1, (i >> 1) & 1, i >> 2);
            octants(map, lo + offset * (size / 2), size / 2, out)
        }
    }
}
#[trace_macro::trace]
fn rectangles(map: &Map) -> Vec<Region> {
    let n = map.side();
    let mut free = map.clone();
    let mut result = vec![];
    for i in 0..map.len() {
        let t = free[i];
        if t == 0 {
            continue;
        }
        let w = (i..i + n - i % n).take_while(|&j| free[j] == t).count();
        let mut j = i;
        while j < map.len() && free[j..j + w].iter().all(|&v| v == t) {
            free[j..j + w].fill(0);
            j += n
        }
        let lo = map.point(i) - 0.5;
        result.push(Region {
            lo,
            hi: lo + Vec3::new(w as f32, 1., ((j - i) / n) as f32),
        });
    }
    result
}
#[trace_macro::trace]
fn regions(map: &Map, start: usize, end: usize, fly: bool) -> Plan {
    let n = map.side();
    let mut p = Plan::default();
    if fly {
        octants(map, UVec3::ZERO, n as u32, &mut p.boxes)
    } else {
        p.boxes = rectangles(map)
    }
    let boxes = &p.boxes;
    // Index projected regions by 8x8 patches. Include shared edges on both
    // sides so even an octree portal at a patch boundary remains reachable.
    let bins = if boxes.len() > 256 { n / 8 } else { 1 };
    let bucket = |v: f32| (((v + 0.5) as usize) / 8).min(bins - 1);
    let patches = |r: Region| {
        (bucket(r.lo.z)..=bucket(r.hi.z))
            .flat_map(move |z| (bucket(r.lo.x)..=bucket(r.hi.x)).map(move |x| z * bins + x))
    };
    let mut index = vec![Vec::new(); bins * bins];
    for (j, &r) in boxes.iter().enumerate() {
        for k in patches(r) {
            index[k].push(j);
        }
    }
    let mut checked = vec![usize::MAX; boxes.len()];
    let locate = |v| boxes.iter().position(|b| b.contains(v)).unwrap();
    let a = locate(map.point(start));
    let b = locate(map.point(end));
    p.region_cost = vec![f32::INFINITY; boxes.len()];
    let dist = &mut p.region_cost;
    dist[a] = 0.;
    p.field = vec![a; boxes.len()];
    let parent = &mut p.field;
    let mut closed = vec![false; boxes.len()];
    let weight = |i: usize| {
        if fly {
            1.
        } else {
            map[map.cell(boxes[i].center()).unwrap()] as f32
        }
    };
    // Distances are finite and nonnegative, so their IEEE bits sort in
    // numeric order. Use the region index to preserve ties from the linear scan.
    let mut open = BinaryHeap::from([Reverse((0_u32, a))]);
    loop {
        let Some(Reverse((_, i))) = open.pop() else {
            return p;
        };
        if closed[i] {
            continue;
        }
        closed[i] = true;
        p.seen.push(i);
        if i == b {
            break;
        }
        for &j in patches(boxes[i]).flat_map(|k| &index[k]) {
            if closed[j] || checked[j] == i {
                continue;
            }
            checked[j] = i;
            let r = boxes[j];
            if let Some(mid) = r.portal(boxes[i]) {
                let d = dist[i]
                    + boxes[i].center().distance(mid) * weight(i)
                    + mid.distance(r.center()) * weight(j);
                if d < dist[j] {
                    dist[j] = d;
                    parent[j] = i;
                    let score = d + r.center().distance(boxes[b].center());
                    open.push(Reverse((score.to_bits(), j)));
                }
            }
        }
    }
    p.found = true;
    p.route.push(map.point(end));
    let mut j = b;
    while j != a {
        let i = parent[j];
        let region = boxes[j];
        let entry = region.portal(boxes[i]).unwrap();
        let exit = *p.route.last().unwrap();
        // Portals on the same face can have a blocked neighbor between them.
        // Bend into the interior instead of walking along that boundary.
        let mid = entry.midpoint(exit);
        if mid.cmpeq(region.lo).any() || mid.cmpeq(region.hi).any() {
            p.route.push(mid.lerp(region.center(), 0.25));
        }
        p.route.push(entry);
        j = i
    }
    p.route.push(map.point(start));
    p.route.reverse();
    p
}
