# Ferrite 1.2.2 performance

Measured 2026-12-09 on the same shared 12-vCPU Xeon 8358 (6 cores + SMT), `--release`,
fat LTO, mimalloc. The 800-bot game-loop matrix was **not** rerun for this release; the
v1.2.1 matrix remains the reference for tick latency.

## Overworld worldgen

`cargo run -p ferrite-server --release --example worldgen_bench`

| Build | 1 thread | 4 threads | 12 threads | 12T p50 |
|---|---:|---:|---:|---:|
| v1.2.1 | 15.5 cps | 51.8 cps | 81.7 cps | 124.70 ms |
| v1.2.2 | **18.5 cps** | **60.1 cps** | **107.9 cps** | **94.82 ms** |

- 1 thread: **+19%**
- 12 threads: **+32%** (`5.48x` scaling on 6 physical cores)
- Nether 12T: `182.6 -> 190.4 cps`; End 12T: `1652.5 -> 1816.5 cps`

The remaining time is dominated by feature replay (`block_at`, `apply_with_overlay`,
`place_ore`), noise sampling and biome lookup. The 2x target was **not** reached.

## Pregeneration

`cargo run -p ferrite-server --release --example pregen_bench -- <chunks> both`

| Chunks | Old cached path | Direct-save path | Speedup |
|---:|---:|---:|---:|
| 512 | 63.9 cps | **119.3 cps** | **1.87x** |
| 1024 | 74.2 cps | **113.0 cps** | **1.52x** |
| 2048 | 84.0 cps | **116.6 cps** | **1.39x** |

The old path encoded a compressed `level_chunk_with_light` frame for every generated
chunk and rewrote the whole `.fworld` blob every 256 chunks. The new path serializes each
column once, writes it straight to the store, and flushes the blob once when the job ends.

## Raw files

- `worldgen-121.csv` / `worldgen-122.csv`: thread-scaling and per-dimension rows.
- `pregen-122.txt`: pregen A/B output.
