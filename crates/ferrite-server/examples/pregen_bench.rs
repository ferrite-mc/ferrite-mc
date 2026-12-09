//! Measures `/pregen` throughput for a full generated area.
//!
//! `cargo run -p ferrite-server --release --example pregen_bench -- [chunks] [old|new|both]`
//!
//! The old path generated through the chunk cache (encoding a compressed play packet for every
//! chunk) and flushed the whole `.fworld` blob every 256 chunks. The new path writes each column
//! once and flushes at the end.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use ferrite_server::game::{AnvilChunkSource, ChunkGenerator, Dimension, RustGenerator};
use ferrite_world::{BlobCompression, RuntimeRegistry};

fn run(
    mode: &str,
    chunks: usize,
    terrain: Arc<dyn ChunkGenerator>,
    registry: Arc<RuntimeRegistry>,
) -> f64 {
    let dir = std::env::temp_dir().join(format!("ferrite-pregen-{mode}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let blob = dir.join("world.fworld");
    let source = AnvilChunkSource::with_fworld(
        blob.clone(),
        Arc::clone(&registry),
        Some(terrain),
        Dimension::Overworld,
        BlobCompression::Zstd,
        [0, 64, 0],
    )
    .unwrap();
    let width = (chunks as f64).sqrt().ceil() as i32;
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let started = Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..12 {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    if index >= chunks {
                        break;
                    }
                    let x = index as i32 % width;
                    let z = index as i32 / width;
                    if mode == "new" {
                        let _ = source.pregenerate_chunk(x, z).unwrap();
                    } else if source.ensure_chunk_loaded(x, z, std::time::Duration::from_secs(30))
                        && (done.fetch_add(1, Ordering::AcqRel) + 1).is_multiple_of(256)
                    {
                        rt.block_on(source.flush_all()).unwrap();
                    }
                }
            });
        }
    });
    rt.block_on(source.flush_all()).unwrap();
    let secs = started.elapsed().as_secs_f64();
    let size = std::fs::metadata(&blob).map(|m| m.len()).unwrap_or(0);
    println!(
        "{mode:>3}: {chunks} chunks in {secs:.2}s = {:.1} chunks/s, blob {:.1} MiB",
        chunks as f64 / secs,
        size as f64 / (1024.0 * 1024.0)
    );
    let _ = std::fs::remove_dir_all(&dir);
    secs
}

fn main() {
    let chunks = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(1024);
    let mode = std::env::args().nth(2).unwrap_or_else(|| "both".to_owned());
    let vanilla = Path::new("vanilla/26.3/generated");
    let registry = Arc::new(RuntimeRegistry::load(vanilla).unwrap());
    let terrain: Arc<dyn ChunkGenerator> = Arc::new(RustGenerator::with_vanilla_data(
        12345,
        Arc::clone(&registry),
        vanilla,
    ));
    println!("pregen {chunks} chunks, 12 workers, zstd fworld");
    let old = (mode == "both" || mode == "old")
        .then(|| run("old", chunks, Arc::clone(&terrain), Arc::clone(&registry)));
    let new = (mode == "both" || mode == "new").then(|| run("new", chunks, terrain, registry));
    if let (Some(old), Some(new)) = (old, new) {
        println!("speedup: {:.2}x", old / new);
    }
}
