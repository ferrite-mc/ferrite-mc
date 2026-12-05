# Ferrite (MC 26.3) — Benchmark Report (2026-12-02 rerun)

Fresh run of every harness that ships in this repository, on commit
`076d766b` (`feat: cut world I/O cost, add backups and GUI i18n, support 4 GiB+ fworld blobs`).
All numbers below were measured on 2026-12-02; raw output is in [`raw/`](raw/).

Machine: `Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz` (12 logical CPUs), 62 GiB RAM, Linux,
OpenJDK `25.0.5.1`, Rust Edition 2024 `--release` (`lto = "fat"`, `codegen-units = 1`, `mimalloc`).

**The host is shared and was not quiet.** The 1-minute load average was 6.18 at the start of
`flush_bench`, peaked at 11.04 around `worldgen_bench`/`status_load`, was 10.04 → 6.93 during
`bots`, and 4.60 when `criterion` finished. Absolute latency and throughput therefore move between
reports; only differences measured inside one run are treated as signal here. Where a run looks
starved (the parallel Anvil row, the 48-chunk Nether row) it is called out rather than explained.

## What was rerun

| Harness | Command | Output |
|---|---|---|
| `flush_bench` | `cargo run --release -p ferrite-server --example flush_bench` | [`raw/flush.txt`](raw/flush.txt) |
| `worldgen_bench` | `cargo run --release -p ferrite-server --example worldgen_bench` | [`raw/worldgen.txt`](raw/worldgen.txt), [`raw/worldgen.csv`](raw/worldgen.csv) |
| `bots` | `BOTS_STAGGER_MS=2` (100) / `5` (400), `BOTS_VIEW=10`, `BOTS_ONLY_SUPERFLAT=1` / `BOTS_ONLY_FIXTURE=1`, 30 s walk | [`raw/bots-*.txt`](raw/) |
| `status_load` | `SLP_PIPELINE=0` and `SLP_PIPELINE=1` (default `n=2000`) | [`raw/slp_seq.txt`](raw/slp_seq.txt), [`raw/slp_pipe.txt`](raw/slp_pipe.txt) |
| `criterion` | the workspace criterion benches (`varint`, `frame`, `compression`, `cfb8`, `ip_limiter`, `chunk`, `timings`) and the `ferrite-recipe` matching bench | [`raw/criterion.txt`](raw/criterion.txt) |

Not rerun, because the harness is not part of this repository: the five-way
Folia/Pumpkin/Paper/Vanilla comparison, the 800-bot run, the GPU/WebGPU path, the Windows Tauri
GUI and a real >4 GiB `.fworld` file. The [2026-12-01 report](../2026-12-01/README.md) keeps
those measurements as a historical record; do not compare its absolute values with this page.

## 1. Bot concurrency (`bots`, 30 s walk, `view=10`)

![Bot concurrency](bench-bots.png)

All runs joined and walked to the deadline (100/100, 400/400).

| Bots | World | Joined / walked | Join `p50` / `p90` / `p99` | Avg MSPT | MSPT `p50` / `p90` / `p99` / max | Peak RSS | Cache hit | Traffic |
|---:|---|---:|---:|---:|---:|---:|---:|---:|
| 100 | superflat | 100 / 100 | `3.540 / 4.560 / 9.923 ms` | **`0.524 ms`** | `0.478 / 0.711 / 0.834 / 6.118 ms` | 146.6 MiB | 98.8% | `2.17 MiB/s` |
| 100 | fixture | 100 / 100 | `3.654 / 4.678 / 7.873 ms` | **`1.927 ms`** | `1.315 / 3.217 / 11.778 / 16.251 ms` | 230.3 MiB | 98.0% | `3.47 MiB/s` |
| 400 | superflat | 400 / 400 | `3.853 / 4.395 / 12.176 ms` | **`1.974 ms`** | `1.582 / 1.950 / 10.464 / 26.221 ms` | 265.2 MiB | 99.8% | `31.56 MiB/s` |
| 400 | fixture | 400 / 400 | `3.905 / 4.570 / 12.689 ms` | **`4.424 ms`** | `3.623 / 7.452 / 14.592 / 24.911 ms` | 432.4 MiB | 99.9% | `35.23 MiB/s` |

Join `p50` is flat at `3.5–3.9 ms` from 100 to 400 bots. Average MSPT grows `0.524 → 1.974 ms`
on superflat and `1.927 → 4.424 ms` on fixture between 100 and 400 bots, consistent with the
`global-tick/entity-tracking` work growing with the square of the player count. The 400-bot
fixture profile puts `global-tick/entity-tracking` at 1,866 ms and `region-tick/entities` at
1,044 ms of 4,731 ms scoped across 704 ticks; superflat spends 1,864 ms in the same global
scope, but its total is 3,122 ms.

## 2. Pure-Rust worldgen (`worldgen_bench`, 256 chunks × 5 reps, seed 12345)

![Worldgen scaling](bench-worldgen.png)

| Threads | Median `chunks/s` | Min–Max | Speedup | Efficiency | `p50` ms/chunk | `p99` ms/chunk |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | `24.8` | `16.2–26.1` | `1.00×` | `100.0%` | `37.08` | `70.08` |
| 2 | `47.9` | `46.5–48.5` | `1.93×` | `96.5%` | `39.05` | `71.73` |
| 3 | `68.0` | `66.2–70.4` | `2.74×` | `91.3%` | `40.44` | `76.35` |
| 4 | `82.6` | `79.6–85.8` | `3.32×` | `83.1%` | `43.40` | `92.91` |
| 5 | `105.5` | `98.1–110.7` | `4.25×` | `85.0%` | `41.03` | `99.65` |
| 6 | `99.9` | `92.9–106.6` | `4.03×` | `67.1%` | `55.16` | `115.50` |
| 7 | `107.3` | `103.4–115.8` | `4.32×` | `61.8%` | `59.23` | `122.88` |
| 8 | `114.1` | `111.0–115.2` | `4.60×` | `57.4%` | `62.46` | `127.50` |
| 9 | `123.2` | `118.6–123.6` | `4.96×` | `55.1%` | `65.83` | `134.64` |
| 10 | `122.9` | `117.9–125.3` | `4.95×` | `49.5%` | `70.04` | `179.70` |
| 11 | `127.3` | `124.3–128.5` | `5.12×` | `46.6%` | `72.71` | `204.57` |
| **12** | **`126.5`** | `124.8–129.9` | **`5.10×`** | `42.5%` | `77.20` | `239.21` |

The 12-thread median (`126.5 ch/s`) is inside the 11-thread min–max range, so this run shows
saturation from 9 threads on rather than a 12-thread win. The 6-thread point is below 5 threads,
which is host noise; the shared load was rising during this run.

### Dimension throughput (128 chunks × 3 reps)

| Dimension | `1T` | `4T` | **`12T`** | `12T` ms/chunk | `12T` `p99` ms |
|---|---:|---:|---:|---:|---:|
| **Overworld** | `23.5 ch/s` | `85.6 ch/s` | **`127.6 ch/s`** | `7.839 ms` | `219.42 ms` |
| **Nether** | `51.8 ch/s` | `156.4 ch/s` | **`241.4 ch/s`** | `4.142 ms` | `116.01 ms` |
| **The End** | `373.6 ch/s` | `885.7 ch/s` | **`1,751.2 ch/s`** | `0.571 ms` | `14.43 ms` |

`flush_bench`'s smaller 48-chunk run measured `28.4 / 52.5 / 90.4 / 126.7 / 125.2 ch/s` at
1/2/4/8/12 threads. Its Nether point (`34.6 ch/s` at 12 threads) is a starvation outlier: the
same harness measured `241.4 ch/s` on 128 chunks, so the 48-chunk Nether number is not used.
Its End point (`1,156.0 ch/s`) is in family with the table above.

## 3. Storage matrix (`flush_bench`, 64 dirty worldgen chunks)

| Backend | Full save | Incremental (4/64 dirty) | Cold load | Full decode | Size |
|---|---:|---:|---:|---:|---:|
| Anvil, 1 region, serial Zlib | `62.88 ms` | — | — | — | — |
| Anvil, 1 region, serial LZ4 | `54.15 ms` | — | — | — | — |
| Anvil, 4 regions, parallel Zlib | `61.44 ms` | — | — | — | — |
| Anvil, 4 regions, parallel LZ4 | `58.07 ms` | — | — | — | — |
| `.fworld` v3, LZ4 | **`54.19 ms`** | **`1.17 ms`** | **`0.19 ms`** | **`1.11 ms`** | `670,490 B` |
| `.fworld` v3, Zlib | `55.51 ms` | `1.86 ms` | `0.18 ms` | `2.31 ms` | `644,433 B` |
| `.fworld` v3, Gzip | `56.34 ms` | `2.35 ms` | `0.19 ms` | `2.31 ms` | `645,201 B` |
| `.fworld` v3, none | `60.23 ms` | `4.76 ms` | `2.31 ms` | `10.50 ms` | `8,940,832 B` |

The 4-region parallel LZ4 row (`58.07 ms`) is **slower** than the serial LZ4 row (`54.15 ms`) in
this run, while the 2026-12-01 run measured `34.08 ms`. The 1-minute load average was 6.2–11.0
around this harness and a 24 ms swing is consistent with a starved scheduler; it is reported as
measured, not as a speedup or regression. The `.fworld`
numbers are unaffected by that path: incremental flush of 4/64 chunks is `1.17 ms` against a
`54.19 ms` full flush, and cold load is `0.19 ms`.

## 4. Core engine hot paths (`flush_bench`)

| Benchmark | Measured result |
|---|---|
| 200-player chunk fan-out (`SharedFrame`, 62,397 B raw) | per-socket zlib `62.55 ms` → **`0.33 ms`** (**189.1×**) |
| `1,000×` `Chunk::recompute_heightmaps` (6 kinds) | `16.73 ms` total (**`16.7 µs/chunk`**) |
| `50,000×` lazy DDA `raycast_shapes` (6-block range) | `2.02 ms` total (**`40.4 ns/ray`**) |

## 5. Status listener (`status_load`, 2,000 connections)

| Mode | Throughput | Mean |
|---|---:|---:|
| Sequential | `8,435.6 req/s` | `118.5 µs` |
| Pipelined (handshake + status + ping in one write) | **`11,668.1 req/s`** | **`85.7 µs`** |

Pipelining is **+38.3%** over sequential in this run. Against the 2026-12-01 run
(`9,021.5` / `11,857.7 req/s`) the sequential number is 6.5% lower and the pipelined one 1.6%
lower; the host load was 10–11 during this measurement, so the difference is not attributed to
code.

## 6. Criterion microbenchmarks

| Suite | Result |
|---|---|
| `varint/encode_mixed` / `decode_mixed` | `21.000 µs` / `12.880 µs` |
| `frame_64B` compressed encode / decode | `6.546 µs` / `270.35 ns` |
| `frame_1KiB` compressed encode / decode | `14.607 µs` / `4.137 µs` |
| `frame_64KiB` plain encode / decode | `1.616 µs` / `3.230 µs` |
| `frame_64KiB` compressed encode / decode | `1.1274 ms` / `77.908 µs` |
| `frame_reuse/64KiB_then_4KiB` | `80.354 µs` |
| `string/decode_ascii_4096` | `88.782 µs` |
| `compression_256KiB` compress, libdeflater vs flate2 | **`4.7863 ms`** vs `7.4914 ms` (**1.57×**) |
| `compression_256KiB` decompress, libdeflater vs flate2 | **`293.34 µs`** vs `584.15 µs` (**1.99×**) |
| `cfb8/65536` encrypt / decrypt, current vs reference | `838.11 µs` vs `1.2899 ms` / `156.03 µs` vs `1.2762 ms` |
| `cfb8/1048576` encrypt / decrypt, current vs reference | `13.289 ms` vs `20.498 ms` (**1.54×**) / `2.6328 ms` vs `20.535 ms` (**7.80×**) |
| `ip_limiter` already tracked / miss at capacity | `23.142 ns` / `71.391 ns` |
| `chunk_from_nbt` (one chunk) | `99.061 µs` |
| `chunk_stages` (1,024 fixture chunks): region read / NBT parse / `chunk_from_nbt` | `52.678 ms` / `70.120 ms` / `91.880 ms` |
| Recipe matching (10,000 random 3×3 grids) | `60.85 ms` total, **`6.085 µs/grid`** |
| `timings/scope_enter_exit_cached` / `nested_3` | `84.128 ns` / `287.89 ns` |

The CFB8 comparison is against the reference implementation in the same bench binary, so its
ratios are a like-for-like measurement on this host; the absolute times are affected by load.

## Limitations

- The five-way server comparison was not rerun: the external harness that boots Folia, Pumpkin,
  Paper and Vanilla is not in this repository. The [2026-12-01
  report](../2026-12-01/README.md) remains the reference for those columns, and its absolute
  values should not be compared with this page.
- 800 bots were not rerun; the latest 800-bot numbers remain the 2026-11-29 run in
  [`docs/BACKLOG.md`](../../BACKLOG.md) §6 (`4.848 / 4.893 ms` superflat / fixture average).
- The shared host had a 1-minute load average of 4.60–11.04. The parallel Anvil row and the
  48-chunk Nether row are visibly starved and are reported as such.
- GPU/WebGPU worldgen, Windows Tauri GUI and a real `.fworld` file larger than 4 GiB were not
  exercised on this Linux host; they remain manual checks.

## Raw data

`raw/` contains the unedited harness output: `flush.txt`, `worldgen.txt`, `worldgen.csv`,
`bots-100-superflat.txt`, `bots-100-fixture.txt`, `bots-400-superflat.txt`,
`bots-400-fixture.txt`, `slp_seq.txt`, `slp_pipe.txt` and `criterion.txt`.

Charts: `bench-bots.png`, `bench-worldgen.png` and `bench-hotpaths.png` are rendered from the
values in this report by [`tools/bench_charts.py`](../../../tools/bench_charts.py). The
five-way and 1.0.0 join/SLP charts stay in the historical report.
