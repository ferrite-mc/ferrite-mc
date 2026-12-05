# Ferrite (MC 26.3) — pre-release benchmark rerun (2026-12-05)

Every harness that ships in this repository, rerun on commit `15d4f950` (the 0.5.0
pre-release tree) with the commands from [`../2026-12-02/README.md`](../2026-12-02/README.md).
Raw output is in [`raw/`](raw/); the earlier loaded-host worldgen-only run is kept in
[`raw-loaded/`](raw-loaded/).

Machine: `Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz` (12 logical CPUs), 62 GiB RAM, Linux,
OpenJDK `25.0.5.1`, Rust Edition 2024 `--release` (`lto = "fat"`, `codegen-units = 1`,
`mimalloc`).

**The host is shared and was not quiet.** `raw/env.txt` records the 1-minute load average of
`4.74` at the start; it peaked at `15.42` during the 400-bot runs and was `5.46` when
`criterion` finished. The bot runs therefore competed with their own load ramp, so their
absolute values move between reports; only differences measured inside this run are treated as
signal. The worldgen rows are labelled with the same caveat.

## What was rerun

| Harness | Command | Output |
|---|---|---|
| `flush_bench` | `target/release/examples/flush_bench` | [`raw/flush.txt`](raw/flush.txt) |
| `worldgen_bench` | `target/release/examples/worldgen_bench raw/worldgen.csv` | [`raw/worldgen.txt`](raw/worldgen.txt), [`raw/worldgen.csv`](raw/worldgen.csv) |
| `bots` | `BOTS_STAGGER_MS=2` (100) / `5` (400), `BOTS_VIEW=10`, `BOTS_ONLY_SUPERFLAT=1` / `BOTS_ONLY_FIXTURE=1`, 30 s walk | [`raw/bots-*.txt`](raw/) |
| `status_load` | `SLP_PIPELINE=0` and `SLP_PIPELINE=1` (default `n=2000`) | [`raw/slp_seq.txt`](raw/slp_seq.txt), [`raw/slp_pipe.txt`](raw/slp_pipe.txt) |
| `criterion` | `cargo bench -p ferrite-protocol -p ferrite-net -p ferrite-world -p ferrite-profiler -p ferrite-recipe` | [`raw/criterion.txt`](raw/criterion.txt) |

Not rerun, because the harness is not part of this repository: the five-way
Folia/Pumpkin/Paper/Vanilla comparison, the 800-bot run, the GPU/WebGPU path, the Windows
Tauri GUI and a real `.fworld` file larger than 4 GiB. The [2026-12-01
report](../2026-12-01/README.md) keeps those measurements as a historical record; do not
compare its absolute values with this page.

## 1. Bot concurrency (`bots`, 30 s walk, `view=10`)

![Bot concurrency](bench-bots.png)

All runs joined and walked to the deadline (100/100, 400/400). Raw per-run output includes
the coordinator arms and the profiler tree.

| Bots | World | Join `p50` / `p99` | Avg MSPT | MSPT `p50` / `p90` / `p99` / max | Peak RSS | CPU | Cache hit | Traffic |
|---:|---|---:|---:|---:|---:|---:|---:|---:|
| 100 | superflat | `3.507 / 5.077 ms` | **`0.574 ms`** | `0.538 / 0.746 / 0.917 / 7.821 ms` | 142.9 MiB | 31.0% | 98.4% | `2.17 MiB/s` |
| 100 | fixture | `3.626 / 5.568 ms` | **`1.988 ms`** | `1.333 / 3.864 / 9.709 / 15.291 ms` | 222.6 MiB | 42.9% | 98.0% | `3.49 MiB/s` |
| 400 | superflat | `3.872 / 14.721 ms` | **`1.871 ms`** | `1.628 / 1.996 / 8.270 / 14.265 ms` | 312.8 MiB | 386.4% | 99.9% | `31.60 MiB/s` |
| 400 | fixture | `3.951 / 15.516 ms` | **`4.911 ms`** | `3.678 / 9.089 / 15.650 / 34.954 ms` | 443.3 MiB | 402.7% | 99.9% | `35.15 MiB/s` |

Join `p50` is flat at `3.5–4.0 ms` from 100 to 400 bots, inside the 2026-12-02 range
(`3.540–3.905 ms`). Against 2026-12-02, average MSPT is +9.5% on 100-bot superflat
(`0.574` vs `0.524 ms`), -5.2% on 400-bot superflat (`1.871` vs `1.974 ms`), +3.2% on
100-bot fixture (`1.988` vs `1.927 ms`) and +11.0% on 400-bot fixture (`4.911` vs
`4.424 ms`). The 1-minute load average rose from `7.72` to `15.42` across those four runs, and
the direction is mixed between worlds and sizes, so **no tick-time change is claimed**. The
`region-tick/containers` scope is now `10.719 ms / 665 calls` (2026-12-02 400-bot superflat:
the inventory-menu revision fast path is much cheaper than the 0.909 s scope of 2026-11-23).

## 2. Pure-Rust worldgen (`worldgen_bench`, seed `12345`)

![Worldgen scaling](bench-worldgen.png)

### Overworld thread scaling (256 chunks × 5 reps)

| Threads | Median `chunks/s` | Min–Max | Speedup | Efficiency | `p50` ms/chunk | `p99` ms/chunk |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | `17.1` | `12.6–17.7` | `1.00×` | `100.0%` | `55.59` | `91.83` |
| 2 | `32.7` | `32.3–33.8` | `1.91×` | `95.5%` | `58.29` | `98.61` |
| 3 | `45.9` | `44.8–46.1` | `2.68×` | `89.3%` | `62.08` | `107.85` |
| 4 | `56.9` | `50.6–57.1` | `3.32×` | `83.1%` | `66.35` | `121.78` |
| 5 | `62.2` | `60.7–66.6` | `3.63×` | `72.6%` | `77.73` | `135.22` |
| 6 | `71.0` | `65.1–77.5` | `4.15×` | `69.1%` | `80.49` | `136.57` |
| 7 | `74.9` | `74.3–78.6` | `4.37×` | `62.5%` | `90.60` | `151.33` |
| 8 | `80.3` | `78.9–82.3` | `4.69×` | `58.6%` | `95.89` | `158.17` |
| 9 | `84.3` | `83.6–84.6` | `4.92×` | `54.7%` | `99.30` | `172.07` |
| 10 | `86.8` | `84.6–88.2` | `5.07×` | `50.7%` | `101.80` | `229.99` |
| 11 | **`89.0`** | `86.4–89.8` | **`5.20×`** | `47.3%` | `109.78` | `247.51` |
| 12 | `87.4` | `86.5–89.1` | `5.10×` | `42.5%` | `124.20` | `284.42` |

The 12-thread median is inside the 11-thread min–max range, so this run saturates from 9
threads on rather than showing a 12-thread win. Absolute throughput sits below the quiet
2026-12-02 run (`24.8 → 126.5 chunks/s`, `5.10×`); with a load average of `4.7–15.4` the
scaling shape, not the level, is the comparable part.

### Dimension throughput (128 chunks × 3 reps)

| Dimension | `1T` | `4T` | `12T` | `12T` ms/chunk | `12T` `p99` ms |
|---|---:|---:|---:|---:|---:|
| **Overworld** | `17.2 ch/s` | `53.8 ch/s` | `82.6 ch/s` | `12.103 ms` | `305.79 ms` |
| **Nether** | `42.8 ch/s` | `132.9 ch/s` | `202.6 ch/s` | `4.936 ms` | `148.14 ms` |
| **The End** | `348.3 ch/s` | `999.6 ch/s` | `1,657.1 ch/s` | `0.603 ms` | `16.18 ms` |

`flush_bench`'s smaller 48-chunk row measured `18.0 / 35.4 / 60.0 / 83.0 / 99.0 chunks/s` at
1/2/4/8/12 threads (`5.49×`). Its 48-chunk Nether point (`34.2 ch/s`) is a starvation
outlier: the same harness measured `202.6 ch/s` on 128 chunks, so the 48-chunk Nether number is
not used. Its End point (`1,234.3 ch/s`) is in family with the table above.

## 3. Storage matrix (`flush_bench`, 64 dirty worldgen chunks)

| Backend | Full save | Incremental (4/64 dirty) | Cold load | Full decode | Size |
|---|---:|---:|---:|---:|---:|
| Anvil, 1 region, serial Zlib | `60.38 ms` | — | — | — | — |
| Anvil, 1 region, serial LZ4 | `51.86 ms` | — | — | — | — |
| Anvil, 4 regions, parallel Zlib | `59.60 ms` | — | — | — | — |
| Anvil, 4 regions, parallel LZ4 | `53.90 ms` | — | — | — | — |
| `.fworld` v3, LZ4 | **`54.01 ms`** | **`1.26 ms`** | **`0.19 ms`** | **`1.06 ms`** | `713,814 B` |
| `.fworld` v3, Zlib | `48.14 ms` | `1.91 ms` | `0.18 ms` | `2.32 ms` | `685,384 B` |
| `.fworld` v3, Gzip | `54.59 ms` | `1.84 ms` | `0.19 ms` | `2.62 ms` | `686,152 B` |
| `.fworld` v3, none | `64.70 ms` | `5.89 ms` | `2.35 ms` | `11.03 ms` | `8,851,483 B` |

The 4-region parallel LZ4 row (`53.90 ms`) is again slower than the serial LZ4 row
(`51.86 ms`), as in 2026-12-02 (`58.07` vs `54.15 ms`); the 2026-12-01 run measured
`34.08 ms`. With the host under load this is reported as measured, not as a speedup or a
regression. The `.fworld` incremental flush is `1.26 ms` against a `54.01 ms` full flush, and
the cold load stays at `0.19 ms`.

## 4. Core engine hot paths (`flush_bench`)

| Benchmark | Measured result |
|---|---|
| 200-player chunk fan-out (`SharedFrame`, 58,992 B raw) | per-socket zlib `70.40 ms` → **`0.30 ms`** (**234.4×**) |
| `1,000×` `Chunk::recompute_heightmaps` (6 kinds) | `16.43 ms` total (**`16.4 µs/chunk`**) |
| `50,000×` lazy DDA `raycast_shapes` (6-block range) | `2.03 ms` total (**`40.6 ns/ray`**) |

The fan-out ratio moved from `189.1×` to `234.4×` because the inline baseline grew
(`62.55 → 70.40 ms`), not because `SharedFrame` changed (`0.33 → 0.30 ms`, inside this
harness's own repeat spread).

## 5. Status listener (`status_load`, 2,000 connections)

| Mode | Throughput | Mean |
|---|---:|---:|
| Sequential | `8,547.2 req/s` | `117.0 µs` |
| Pipelined (handshake + status + ping in one write) | **`11,575.7 req/s`** | **`86.4 µs`** |

Pipelining is **+35.4%** over sequential in this run (2026-12-02: `+38.3%`,
`8,435.6` / `11,668.1 req/s`). The load average was `15.42` here and `10–11` there, so the
difference is not attributed to code.

## 6. Criterion microbenchmarks

| Suite | Result (median) |
|---|---|
| `varint/encode_mixed` / `decode_mixed` | `19.642 µs` / `12.081 µs` |
| `frame_64B` compressed encode / decode | `6.4541 µs` / `278.65 ns` |
| `frame_1KiB` compressed encode / decode | `15.120 µs` / `4.1392 µs` |
| `frame_64KiB` plain encode / decode | `1.6379 µs` / `3.6606 µs` |
| `frame_64KiB` compressed encode / decode | `1.1418 ms` / `76.164 µs` |
| `frame_reuse/64KiB_then_4KiB` | `80.156 µs` |
| `string/decode_ascii_4096` | `80.993 µs` |
| `compression_256KiB` compress, libdeflater vs flate2 | **`4.7873 ms`** vs `7.6559 ms` (**1.60×**) |
| `compression_256KiB` decompress, libdeflater vs flate2 | **`286.20 µs`** vs `587.99 µs` (**2.05×**) |
| `cfb8/65536` encrypt / decrypt, current vs reference | `848.55 µs` vs `1.2883 ms` (**1.52×**) / `151.66 µs` vs `1.2955 ms` (**8.54×**) |
| `cfb8/1048576` encrypt / decrypt, current vs reference | `13.385 ms` vs `20.607 ms` (**1.54×**) / `2.6191 ms` vs `20.470 ms` (**7.82×**) |
| `ip_limiter` already tracked / miss at capacity | `25.708 ns` / `72.812 ns` |
| `chunk_from_nbt` (one chunk) | `102.67 µs` |
| `chunk_stages` (1,024 fixture chunks): region read / NBT parse / `chunk_from_nbt` | `46.032 ms` / `70.694 ms` / `94.887 ms` |
| Recipe matching (10,000 random 3×3 grids) | `61.23 ms` total, **`6.123 µs/grid`** |
| `timings/scope_enter_exit_cached` / `nested_3` | `85.785 ns` / `274.73 ns` |

The CFB8 comparison runs against the reference implementation in the same bench binary, so its
ratios are like-for-like on this host; the absolute times follow the load. All 36 criterion
measurements completed; no bench was skipped or failed.

## 7. Startup worldgen data parse (2026-12-05)

`rust_ore_features.rs` parsed every placed feature once per biome entry:
`every_biome_feature_parses` made 2,726 calls for only 211 distinct placed features and
spent 96.6 s (debug) in `parse_placed`. `parse_placed` (and `read_json`, which `load_biomes`
re-reads per decoration step) now memoise per data root. The test takes 5.4 s (17.9×); the
server loads the same 2,726 biome entries per step, so its startup spends that parse once
too. Measured in debug on the loaded host above; the memo removes work, so the direction does
not depend on host load, only a precise release figure does.

## Limitations

- The five-way server comparison was not rerun: the external harness that boots Folia,
  Pumpkin, Paper and Vanilla is not in this repository. The [2026-12-01
  report](../2026-12-01/README.md) remains the reference for those columns, and its absolute
  values should not be compared with this page.
- The host was not quiet: the 1-minute load average was `4.74–15.42`. Absolute values differ
  from the 2026-12-02 run and are only read as indicative; the comparisons inside this page
  are the signal.
- 800 bots were not rerun; the latest 800-bot numbers remain the 2026-11-29 run in
  [`docs/BACKLOG.md`](../../BACKLOG.md) §6 (`4.848 / 4.893 ms` superflat / fixture average).
- GPU/WebGPU worldgen, Windows Tauri GUI and a real `.fworld` file larger than 4 GiB were not
  exercised on this Linux host; they remain manual checks.

## Raw data

`raw/` contains the unedited harness output: `env.txt`, `progress.log`, `flush.txt`,
`worldgen.txt`, `worldgen.csv`, `bots-100-superflat.txt`, `bots-100-fixture.txt`,
`bots-400-superflat.txt`, `bots-400-fixture.txt`, `slp_seq.txt`, `slp_pipe.txt` and
`criterion.txt`. `raw-loaded/` keeps the earlier 2026-12-05 worldgen run that was taken on a
quiet-ish host (load `10.02`) before this full rerun.

Charts: `bench-bots.png`, `bench-worldgen.png` and `bench-hotpaths.png` are rendered from the
values in this report by [`tools/bench_charts.py`](../../../tools/bench_charts.py). The
five-way and join/SLP charts stay in the historical report.
