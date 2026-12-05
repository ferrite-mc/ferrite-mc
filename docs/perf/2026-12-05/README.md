# Ferrite (MC 26.3) — worldgen benchmark re-run (2026-12-05)

Same harness as [`../2026-12-02/README.md`](../2026-12-02/README.md) §2:

```sh
cargo run --release -p ferrite-server --example worldgen_bench -- /tmp/worldgen-2026-12-05.csv
```

Seed `12345`, 256 chunks × 5 reps for the thread scaling and 128 chunks × 3 reps for the
dimensions, `--release` (`lto = "fat"`, `codegen-units = 1`, `mimalloc`).

**The host was loaded: 1-minute load average `10.02` on 12 logical CPUs** (the 2026-12-02 run
measured `4.6–11.0`). The numbers below are indicative only and are **not** comparable with
that report; they exist so the next quiet run has a baseline at this commit. Do not read the
drop against 2026-12-02 (`24.8 ch/s` at 1 thread, `126.5 ch/s` at 12) as a regression without
a quiet re-run.

## Overworld thread scaling (256 chunks × 5 reps)

| Threads | Median `chunks/s` | Min–Max | Speedup | Efficiency | `p50` ms/chunk | `p99` ms/chunk |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | `17.7` | `12.2–18.3` | `1.00×` | `100.0%` | `54.39` | `90.55` |
| 2 | `32.6` | `32.3–33.2` | `1.84×` | `92.0%` | `58.69` | `99.92` |
| 3 | `46.2` | `46.1–47.5` | `2.61×` | `87.0%` | `62.51` | `104.39` |
| 4 | `58.9` | `56.3–62.3` | `3.33×` | `83.3%` | `64.68` | `116.94` |
| 5 | `63.7` | `55.9–73.5` | `3.60×` | `72.0%` | `76.31` | `124.38` |
| 6 | `69.6` | `68.9–76.0` | `3.93×` | `65.5%` | `82.49` | `133.76` |
| 7 | `78.4` | `75.2–80.2` | `4.43×` | `63.3%` | `87.59` | `136.98` |
| 8 | `83.6` | `82.6–85.0` | `4.72×` | `59.0%` | `91.20` | `148.42` |
| 9 | `88.4` | `88.0–89.7` | `5.00×` | `55.5%` | `95.67` | `162.11` |
| 10 | `90.2` | `89.4–91.1` | `5.10×` | `51.0%` | `99.14` | `227.86` |
| 11 | `100.9` | `95.6–103.3` | `5.70×` | `51.8%` | `99.16` | `228.85` |
| 12 | `92.7` | `90.9–94.2` | `5.24×` | `43.7%` | `111.89` | `280.98` |

## Dimension throughput (128 chunks × 3 reps)

| Dimension | `1T` | `4T` | `12T` | `12T` ms/chunk | `12T` `p99` ms |
|---|---:|---:|---:|---:|---:|
| **Overworld** | `17.0 ch/s` | `55.4 ch/s` | `88.1 ch/s` | `11.348 ms` | `310.51 ms` |
| **Nether** | `41.3 ch/s` | `124.9 ch/s` | `206.2 ch/s` | `4.849 ms` | `148.06 ms` |
| **The End** | `348.0 ch/s` | `974.7 ch/s` | `1,615.2 ch/s` | `0.619 ms` | `18.61 ms` |

## Startup parse (2026-12-05)

`rust_ore_features.rs` parsed every placed feature once per biome entry: `every_biome_feature_parses`
made 2,726 calls for only 211 distinct placed features and spent 96.6 s (debug) in `parse_placed`.
`parse_placed` (and `read_json`, which `load_biomes` re-reads per decoration step) now memoise per
data root. The test takes 5.4 s (17.9x); the server loads the same 2,726 biome entries per
step, so its startup spends that parse once too. Measured in debug on the loaded host above; the
memo removes work, so the direction does not depend on host load, only a precise release figure does.

## Raw data

[`raw/worldgen.csv`](raw/worldgen.csv) is the unedited `worldgen_bench` CSV (one row per
trial), [`raw/worldgen.txt`](raw/worldgen.txt) the console summary.
