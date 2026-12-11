//! Overworld generation timing: `worldgen_1t [chunks] [reps] [threads]`, prints cps per rep.
//! `threads` (default 1) shares one generator across that many workers pulling chunks from a
//! common counter, so the same binary measures single-thread cost and in-process scaling.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use ferrite_server::game::{ChunkGenerator, Dimension, RustGenerator};
use ferrite_world::RuntimeRegistry;

fn main() {
    let mut args = std::env::args().skip(1);
    let chunks: i32 = args.next().and_then(|v| v.parse().ok()).unwrap_or(64);
    let reps: i32 = args.next().and_then(|v| v.parse().ok()).unwrap_or(5);
    let threads: usize = args.next().and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
    let vanilla = Path::new("vanilla/26.3/generated");
    let registry = Arc::new(RuntimeRegistry::load(vanilla).unwrap());
    let generator = RustGenerator::with_vanilla_data(12345, registry, vanilla);
    for i in 0..4 {
        std::hint::black_box(
            generator
                .generate(Dimension::Overworld, 1000 + i, 1000)
                .unwrap(),
        );
    }
    let stages = std::env::var_os("FERRITE_STAGES").is_some();
    ferrite_worldgen::stage::set_enabled(stages);
    for rep in 0..reps {
        if stages {
            let _ = ferrite_worldgen::stage::take();
        }
        let next = std::sync::atomic::AtomicI32::new(0);
        let started = Instant::now();
        std::thread::scope(|scope| {
            for _ in 0..threads {
                scope.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if i >= chunks {
                            break;
                        }
                        let (cx, cz) = (
                            i % 8
                                + if std::env::var_os("FERRITE_SAME").is_some() {
                                    0
                                } else {
                                    rep * 8
                                },
                            i / 8,
                        );
                        std::hint::black_box(
                            generator.generate(Dimension::Overworld, cx, cz).unwrap(),
                        );
                    }
                });
            }
        });
        let secs = started.elapsed().as_secs_f64();
        println!("{:.2}", f64::from(chunks) / secs);
        if stages {
            let table = ferrite_worldgen::stage::take();
            let total: u64 = table.iter().map(|(_, ns)| ns).sum();
            for (name, ns) in &table {
                let ms = *ns as f64 / 1e6 / f64::from(chunks);
                let pct = *ns as f64 * 100.0 / total.max(1) as f64;
                println!("  {name:<36} {ms:8.3} ms/chunk {pct:5.1}%");
            }
            println!(
                "  {:<36} {:8.3} ms/chunk",
                "TOTAL",
                total as f64 / 1e6 / f64::from(chunks)
            );
        }
    }
}
