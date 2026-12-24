//! Build with cargo rustc --example path_bench -- -O
#![allow(dead_code)]
#[path = "../src/search.rs"]
mod search;
#[path = "../src/sim.rs"]
mod sim;
#[path = "../src/trace.rs"]
mod trace;

use search::{START, plan, valley};
use std::hint::black_box;

fn main() {
    let mode: usize = std::env::args()
        .nth(1)
        .expect("mode number")
        .parse()
        .unwrap();
    let mut result = 0u64;
    match mode {
        5 | 9 => {
            let map = valley();
            for n in 0..if mode == 5 { 8000 } else { 600 } {
                let goal = [46, 0, 255, 112 + 3][n % 4];
                let p = plan(black_box(&map), START, goal, mode);
                result += (p.route.len() + p.seen.len()) as u64;
                black_box(p);
            }
        }
        4 | 6 | 7 | 8 => {
            let mut l = sim::Lab {
                mode,
                ..Default::default()
            };
            for _ in 0..match mode {
                4 => 1000,
                7 => 5,
                _ => 60,
            } {
                l.reset();
                l.reveal = f32::MAX;
                for _ in 0..1200 {
                    black_box(&mut l).step(1. / 120.);
                }
                for a in &l.agents {
                    result += u64::from(a.cost.to_bits());
                }
            }
        }
        _ => panic!("use mode 4 through 9"),
    }
    println!("{mode} {result}");
}
