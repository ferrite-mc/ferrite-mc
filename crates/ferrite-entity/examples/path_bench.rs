//! Detailed A* pathfinding measurement across the shapes mob navigation asks for:
//! an open floor at several distances, a wall detour, and an enclosed / unreachable
//! goal (full search budget). Reports mean and tail latencies plus waypoint counts.
//!
//! Run with
//! `cargo run --release -p ferrite-entity --example path_bench -- [csv-path]`.

use ferrite_data::blocks;
use ferrite_entity::path::{find_path, find_path_best_effort};
use ferrite_entity::physics::BlockGetter;
use std::fs::File;
use std::hint::black_box;
use std::io::{BufWriter, Write};
use std::time::Instant;

/// A flat stone floor at `y = 64` with an optional wall on `x = 8`.
struct World {
    stone: u16,
    air: u16,
    /// `true` adds a wall at `x = 8`, `y = 64..67`, `z = -12..=12`.
    wall: bool,
    /// `true` seals the goal in a 3×3×3 stone box.
    sealed_goal: bool,
}

impl BlockGetter for World {
    fn block_state(&self, x: i32, y: i32, z: i32) -> Option<u16> {
        if self.sealed_goal
            && (23..=25).contains(&x)
            && (64..=66).contains(&y)
            && (-1..=1).contains(&z)
        {
            return Some(self.stone);
        }
        if self.wall && x == 8 && (64..67).contains(&y) && (-12..=12).contains(&z) {
            return Some(self.stone);
        }
        Some(if y < 64 { self.stone } else { self.air })
    }
}

struct Scenario {
    name: &'static str,
    start: [i32; 3],
    goal: [i32; 3],
    range: i32,
    wall: bool,
    sealed: bool,
    best_effort: bool,
    iters: usize,
}

fn percentile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = (((sorted.len() - 1) as f64) * q).round() as usize;
    sorted[idx]
}

fn main() {
    let stone = blocks::default_state("stone").expect("stone state");
    let air = blocks::default_state("air").expect("air state");

    let scenarios = [
        Scenario {
            name: "open_floor_8",
            start: [0, 64, 0],
            goal: [8, 64, 0],
            range: 16,
            wall: false,
            sealed: false,
            best_effort: false,
            iters: 2_000,
        },
        Scenario {
            name: "open_floor_16",
            start: [0, 64, 0],
            goal: [16, 64, 0],
            range: 24,
            wall: false,
            sealed: false,
            best_effort: false,
            iters: 2_000,
        },
        Scenario {
            name: "open_floor_32",
            start: [0, 64, 0],
            goal: [32, 64, 0],
            range: 40,
            wall: false,
            sealed: false,
            best_effort: false,
            iters: 1_000,
        },
        Scenario {
            name: "open_floor_48",
            start: [0, 64, 0],
            goal: [48, 64, 0],
            range: 56,
            wall: false,
            sealed: false,
            best_effort: false,
            iters: 500,
        },
        Scenario {
            name: "wall_detour",
            start: [0, 64, 0],
            goal: [24, 64, 0],
            range: 32,
            wall: true,
            sealed: false,
            best_effort: false,
            iters: 1_000,
        },
        Scenario {
            name: "enclosed_goal",
            start: [0, 64, 0],
            goal: [24, 64, 0],
            range: 32,
            wall: false,
            sealed: true,
            best_effort: false,
            iters: 500,
        },
        Scenario {
            name: "enclosed_best_effort",
            start: [0, 64, 0],
            goal: [24, 64, 0],
            range: 32,
            wall: false,
            sealed: true,
            best_effort: true,
            iters: 500,
        },
    ];

    let csv_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "path_bench.csv".to_owned());
    let mut csv = BufWriter::new(File::create(&csv_path).expect("create csv"));
    writeln!(
        csv,
        "scenario,range,iters,mean_us,p50_us,p95_us,p99_us,max_us,paths_per_s,mean_waypoints,found"
    )
    .unwrap();

    println!("Ferrite A* pathfinding — detailed measurement");
    println!("budget: max_nodes capped at 4096, weighted A* (1.5x heuristic), flat floor y=64");
    println!();
    println!(
        "{:<22} {:>6} {:>9} {:>9} {:>9} {:>9} {:>8} {:>8}",
        "scenario", "iters", "p50 us", "p95 us", "p99 us", "mean us", "wp", "found"
    );

    for s in &scenarios {
        let world = World {
            stone,
            air,
            wall: s.wall,
            sealed_goal: s.sealed,
        };
        // Warm the thread-local scratch tables away from the timed loop.
        for _ in 0..16 {
            black_box(if s.best_effort {
                find_path_best_effort(&world, s.start, s.goal, s.range, &Default::default())
            } else {
                find_path(&world, s.start, s.goal, s.range)
            });
        }

        let mut timings = Vec::with_capacity(s.iters);
        let mut waypoints = 0usize;
        let mut found = 0usize;
        let wall_start = Instant::now();
        for _ in 0..s.iters {
            let t0 = Instant::now();
            let path = if s.best_effort {
                find_path_best_effort(&world, s.start, s.goal, s.range, &Default::default())
            } else {
                find_path(&world, s.start, s.goal, s.range)
            };
            timings.push(t0.elapsed().as_secs_f64() * 1e6);
            waypoints += path.len();
            if !path.is_empty() {
                found += 1;
            }
            black_box(path);
        }
        let wall = wall_start.elapsed().as_secs_f64();
        timings.sort_by(f64::total_cmp);
        let mean = timings.iter().sum::<f64>() / timings.len() as f64;
        let p50 = percentile(&timings, 0.50);
        let p95 = percentile(&timings, 0.95);
        let p99 = percentile(&timings, 0.99);
        let max = timings.last().copied().unwrap_or(0.0);
        let mean_wp = waypoints as f64 / s.iters as f64;
        let paths_per_s = s.iters as f64 / wall.max(1e-9);

        println!(
            "{:<22} {:>6} {p50:>9.1} {p95:>9.1} {p99:>9.1} {mean:>9.1} {mean_wp:>8.1} {:>4}/{:<4}",
            s.name, s.iters, found, s.iters
        );
        writeln!(
            csv,
            "{},{},{},{mean:.3},{p50:.3},{p95:.3},{p99:.3},{max:.3},{paths_per_s:.1},{mean_wp:.2},{found}",
            s.name, s.range, s.iters
        )
        .unwrap();
    }

    csv.flush().unwrap();
    println!("\nCSV: {csv_path}");
}
