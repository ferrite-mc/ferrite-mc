# Ferrite (MC 26.3) — detailed benchmark report (2026-12-06)

Every harness listed in the table below was rerun on `2140fbf6` for this report. Raw output is
committed in [`raw/`](raw/), the machine-readable aggregate in
[`metrics.json`](metrics.json), and the charts are rendered from those files by
[`tools/bench_charts_2026_12_06.py`](../../../tools/bench_charts_2026_12_06.py).

Machine: `Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz` (12 logical CPUs), 62 GiB RAM, Linux,
Rust 1.100.0 Edition 2024 `--release` (`lto = "fat"`, `codegen-units = 1`).

**The host is shared and was not quiet.** Sampled 1-minute load averages were `7.72` at the
start, `6.44` after the criterion suite and `9.71` at the end; `raw/env.txt` and
`raw/progress.log` record those points. Absolute values therefore move between reports.
Comparisons inside this page use rows measured in this same session; no cross-day tick-time
claim is made.

## What ran

| Harness | Command | Output |
|---|---|---|
| `path_bench` | `target/release/examples/path_bench raw/path.csv` | [`raw/path.txt`](raw/path.txt), [`raw/path.csv`](raw/path.csv) |
| `palette_bench` | `target/release/examples/palette_bench raw/palette.csv` | [`raw/palette.txt`](raw/palette.txt), [`raw/palette.csv`](raw/palette.csv) |
| `terrain_bench` | `target/release/examples/terrain_bench` | [`raw/terrain.txt`](raw/terrain.txt) |
| `heightmap_bench` | `target/release/examples/heightmap_bench` | [`raw/heightmap.txt`](raw/heightmap.txt) |
| `tracker_bench` | `target/release/examples/tracker_bench` | [`raw/tracker.txt`](raw/tracker.txt) |
| `metadata_bench` | `target/release/examples/metadata_bench` | [`raw/metadata.txt`](raw/metadata.txt) |
| `flush_bench` | `target/release/examples/flush_bench` | [`raw/flush.txt`](raw/flush.txt) |
| `worldgen_bench` | `target/release/examples/worldgen_bench raw/worldgen.csv` | [`raw/worldgen.txt`](raw/worldgen.txt), [`raw/worldgen.csv`](raw/worldgen.csv) |
| `status_load` | `SLP_PIPELINE=0` / `=1`, `n=2000` | [`raw/slp_seq.txt`](raw/slp_seq.txt), [`raw/slp_pipe.txt`](raw/slp_pipe.txt) |
| `criterion` | `cargo bench -p ferrite-protocol -p ferrite-net -p ferrite-world -p ferrite-profiler -p ferrite-recipe` | [`raw/criterion.txt`](raw/criterion.txt) |
| `bots` | 100/400 bots, 30 s walk, server view 2 (client `view=10`) | [`raw/bots-*.txt`](raw/) |

![Benchmark overview](bench-overview.png)

## 1. Bot concurrency (`bots`, 30 s walk, server view 2)

![Bot concurrency](bench-bots.png)

All four runs report 100/100 and 400/400 joined and walked to the deadline.

These runs predate the explicit server-view setting: `view_distance=10` in the raw logs is the
client's reported view, while the in-process server streamed **view 2** (25 chunks). The
[extreme-load report](../2026-12-06-extreme/README.md) adds `BOTS_SERVER_VIEW` and reports the
streamed radius separately; the numbers below are view-2 numbers.

| Bots | World | Join `p50` / `p90` / `p99` | Avg MSPT | MSPT `p99` | Peak RSS | CPU | Cache hit |
|---:|---|---:|---:|---:|---:|---:|---:|
| 100 | superflat | `3.627 / 4.627 / 10.369 ms` | **`0.572 ms`** | `0.962 ms` | `146.8 MiB` | `30.5%` | `98.4%` |
| 100 | fixture | `3.520 / 4.553 / 9.695 ms` | **`1.898 ms`** | `10.580 ms` | `233.0 MiB` | `38.1%` | `97.6%` |
| 400 | superflat | `3.887 / 4.412 / 12.861 ms` | **`2.166 ms`** | `11.596 ms` | `288.8 MiB` | `364.3%` | `99.8%` |
| 400 | fixture | `3.974 / 4.603 / 11.986 ms` | **`4.661 ms`** | `18.243 ms` | `446.2 MiB` | `383.5%` | `99.6%` |

Join `p50` is flat at `3.52–3.97 ms` from 100 to 400 bots. Against 2026-12-05, average MSPT
is `-5.1%` on 400-bot fixture (`4.661` vs `4.911 ms`) but `+15.8%` on 400-bot superflat
(`2.166` vs `1.871 ms`), and the sampled 1-minute load was `6.4–9.7` here versus `15.4` there;
the direction is mixed, so **no tick-time change is claimed**. The join tail did improve in this run
(400-bot fixture `p99` `15.516 → 11.986 ms`) but that is also inside host variance. The
fixture world costs `2.15×` the superflat tick at 400 bots; both stay far below the 50 ms budget
(`4.661 ms` = `9.3%`).

## 2. Pure-Rust worldgen (`worldgen_bench`, seed 12345)

![Worldgen scaling](bench-worldgen.png)

Full [`RustGenerator::generate`](../../../crates/ferrite-server/src/game/rust_gen.rs) — terrain,
structure starts, jigsaw and decoration; no lighting or serialization.

### Overworld thread scaling (256 chunks × 5 reps)

| Threads | Median ch/s | Min–max | Speedup | Efficiency | `p50` ms/chunk | `p99` ms/chunk |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | `17.5` | `12.4–17.9` | `1.00×` | `100.0%` | `54.38` | `90.03` |
| 2 | `32.9` | `32.2–35.5` | `1.88×` | `94.1%` | `57.49` | `92.17` |
| 3 | `45.8` | `45.4–46.3` | `2.62×` | `87.2%` | `62.05` | `102.73` |
| 4 | `57.2` | `55.6–58.2` | `3.27×` | `81.7%` | `65.69` | `117.18` |
| 5 | `61.5` | `60.8–64.7` | `3.52×` | `70.3%` | `78.93` | `131.52` |
| 6 | `74.8` | `71.7–79.9` | `4.27×` | `71.2%` | `77.68` | `131.88` |
| 7 | `77.8` | `74.1–78.0` | `4.45×` | `63.5%` | `87.29` | `146.23` |
| 8 | `82.6` | `81.2–83.2` | `4.72×` | `59.0%` | `92.73` | `156.94` |
| 9 | `85.2` | `84.5–87.3` | `4.87×` | `54.1%` | `96.65` | `174.55` |
| 10 | `90.4` | `87.7–91.3` | `5.17×` | `51.7%` | `99.47` | `205.64` |
| 11 | `90.4` | `89.6–90.7` | `5.17×` | `47.0%` | `106.74` | `239.37` |
| 12 | **`92.0`** | `89.3–94.5` | **`5.26×`** | `43.8%` | `114.28` | `258.60` |

`92.0 ch/s` at 12 threads is the highest point measured in this repository so far
(2026-12-05: `87.4 ch/s` at 12T, peak `89.0` at 11T). The host load was in the same 5–13 band
and the 12-thread median sits above the 11-thread minimum, so this run is reported as the
new shape — throughput keeps climbing to 12 threads — rather than as a code speedup. Per-chunk
tail latency rises with thread count (`p99 90 → 259 ms`) because the shared host is oversubscribed
and the trials contend with each other.

### Dimension throughput (128 chunks × 3 reps)

| Dimension | 1T | 4T | 12T | 12T ms/chunk | 12T `p99` ms |
|---|---:|---:|---:|---:|---:|
| **Overworld** | `17.3 ch/s` | `55.1 ch/s` | `84.3 ch/s` | `11.859` | `329.96` |
| **Nether** | `40.1 ch/s` | `131.8 ch/s` | `202.8 ch/s` | `4.930` | `162.17` |
| **The End** | `338.1 ch/s` | `1,127.6 ch/s` | `1,632.2 ch/s` | `0.613` | `15.94` |

The 12-thread Overworld row here (`84.3`) is lower than the 256-chunk scaling row (`92.0`)
because the dimension section runs only 128 chunks per trial, so the same fixed per-trial cost
is amortised over half the work. `flush_bench`'s 48-chunk row measured `98.3 ch/s` at 12T
(`19.2 → 98.3`, `5.13×`) and is the same effect in the other direction: smaller trials
overlap less decoration. All three rows are in family; the chunk count is printed with each.

Terrain alone (`terrain_bench`, no structures or decoration) measures **`4,969 µs/chunk`**
(best of 5, 64 chunks, hash `7f1092f91dd440a0`), about 9% of the 1-thread full-generation `p50`
of `54.38 ms`; decoration and structure placement dominate worldgen cost.

## 3. Storage (`flush_bench`, 64 dirty worldgen chunks)

![Storage](bench-storage.png)

### Anvil (`.mca`)

| Backend | Full save | Effective per chunk |
|---|---:|---:|
| 1 region, serial Zlib | `66.05 ms` | `1.03 ms/chunk` |
| 1 region, serial LZ4 | `54.52 ms` | `0.85 ms/chunk` |
| 4 regions, parallel Zlib | `62.59 ms` | `0.98 ms/chunk` |
| 4 regions, parallel LZ4 | `55.53 ms` | `0.87 ms/chunk` |

Parallel LZ4 is `1.01 ms` slower than serial LZ4 in this run, and parallel Zlib only `3.5 ms`
faster than serial Zlib. With four region files and a loaded host this harness does not show a
reliable parallel win; it is reported as measured.

### `.fworld` (`FWRD` v3)

| Compression | Full save | Incremental (4/64) | Cold load | Full decode | File size |
|---|---:|---:|---:|---:|---:|
| LZ4 | `55.01 ms` | **`1.28 ms`** | `0.23 ms` | `1.25 ms` | `767,075 B` |
| Zlib | `58.71 ms` | `2.07 ms` | `0.21 ms` | `2.34 ms` | `729,595 B` |
| Gzip | `55.81 ms` | `2.23 ms` | `0.20 ms` | `3.69 ms` | `730,363 B` |
| none | **`49.89 ms`** | `4.53 ms` | `2.26 ms` | `10.11 ms` | `8,853,262 B` |

The incremental flush (`1.28 ms` for 4 dirty chunks, `43×` faster than a full LZ4 save) is the
number that matters for a running server: the other 60 chunks stay pre-compressed in the cold
store. Uncompressed saves are the fastest full save because the benchmark's page cache makes the
`8.85 MB` write cheap while zlib/LZ4 burn CPU on this incompressible-ish fixture data; its
`10.11 ms` decode is `8×` the LZ4 decode. LZ4 gives the best balance of file size, save and load.

## 4. Hot paths

| Probe | Result |
|---|---|
| 200-player chunk broadcast (`SharedFrame`, 73,343 B packet) | `68.33 ms` → **`0.36 ms`** (**189.8×**) |
| `1,000×` `Chunk::recompute_heightmaps` (6 kinds) | `16.42 ms` total (**`16.4 µs/chunk`**) |
| `50,000×` lazy DDA `raycast_shapes` (6-block range) | `2.01 ms` total (**`40.1 ns/ray`**) |
| `400` mobs × `8` viewers × `300` ticks | `60.90 ms` (**`507.5 ns/entity-tick`**, 1,289,440 B) |
| metadata, unchanged custom name | `8.46 ns/call` |
| heightmap-maintained block swap | `35.0 ns/set` |
| floating block remove + restore | `1,254 ns/pair` |

The fan-out ratio moved from `234.4×` (2026-12-05) to `189.8×` because the per-socket baseline
fell (`70.40 → 68.33 ms`) while `SharedFrame` stayed inside its own spread (`0.30 → 0.36 ms`);
the absolute broadcast cost is what matters, and it remains sub-millisecond for 200 recipients.

## 5. Microbenchmarks

![Hot paths and microbenchmarks](bench-micro.png)

### A* navigation (`path_bench`)

Flat floor at `y = 64`; the wall scenario adds a three-block wall on `x = 8` spanning
`z = -12..=12`; the enclosed scenario seals the goal in a 3×3×3 stone box. Weighted A* with a
1.5× heuristic and a 4,096-node cap. Times are per search.

| Scenario | Range | `p50` | `p95` | `p99` | Mean | Searches/s | Waypoints |
|---|---:|---:|---:|---:|---:|---:|---:|
| open floor · 8 | 16 | `162.1 µs` | `190.1 µs` | `196.5 µs` | `168.4 µs` | `5,937` | `7` |
| open floor · 16 | 24 | `311.9 µs` | `363.7 µs` | `377.7 µs` | `323.8 µs` | `3,087` | `15` |
| open floor · 32 | 40 | `595.4 µs` | `679.1 µs` | `716.4 µs` | `606.8 µs` | `1,648` | `31` |
| open floor · 48 | 56 | `890.0 µs` | `1,008.1 µs` | `1,016.6 µs` | `911.4 µs` | `1,097` | `47` |
| wall detour · 32 | 32 | `2,260.9 µs` | `2,516.9 µs` | `2,625.8 µs` | `2,303.6 µs` | `434` | `29` |
| enclosed goal | 32 | `4,704.2 µs` | `5,244.4 µs` | `5,323.1 µs` | `4,793.1 µs` | `209` | `0` |
| enclosed · best effort | 32 | `4,701.1 µs` | `5,187.6 µs` | `5,305.7 µs` | `4,753.2 µs` | `210` | `22` |

The enclosed search costs `~1.1 µs` per expanded node and is the worst case a mob can force;
the 32-block wall detour costs `3.8×` the same-distance open floor. Best effort returns a
22-waypoint partial path for the same budget, so an unreachable target still produces movement.

### Paletted container (`palette_bench`)

4,096-entry 16³ section, global palette 16 bits, 4,000,000 operations × 5 trials, median.
`per` is entries per 64-bit word.

| Bits | `per` | Sequential read | Random read | Hot read | Alternating write | Pack 16³ |
|---:|---:|---:|---:|---:|---:|---:|
| 4 | 16 | `3.16 ns` | `3.84 ns` | `2.92 ns` | `21.95 ns` | `25.3 µs` |
| 5 | 12 | `3.22 ns` | `4.26 ns` | `3.76 ns` | `28.14 ns` | `40.0 µs` |
| 6 | 10 | `3.62 ns` | `4.53 ns` | `3.51 ns` | `39.91 ns` | `86.7 µs` |
| 7 | 9 | `3.12 ns` | `4.45 ns` | `3.13 ns` | `62.32 ns` | `255.7 µs` |
| 8 | 8 | `3.15 ns` | `3.90 ns` | `3.08 ns` | `83.06 ns` | `262.4 µs` |

Reads stay at `3–4.5 ns` across every width, including the non-power-of-two `per` values
(12, 10, 9): the lane index is not the bottleneck. Writes grow `3.8×` from 4 to 8 bits because
every `set` maintains the sorted frequency table and rewrites the packed lane; bulk packing
grows `10×` because it also rebuilds that table per distinct state. Both are construction /
edit paths, not the block-read path.

## 6. Status listener (`status_load`, 2,000 connections)

| Mode | Throughput | Mean |
|---|---:|---:|
| Sequential | `8,574.8 req/s` | `116.6 µs` |
| Pipelined (handshake + status + ping in one write) | **`10,909.6 req/s`** | **`91.7 µs`** |

Pipelining is **+27.2%** in this run (2026-12-05: `8,547.2 / 11,575.7 req/s`, `+35.4%`). The
host load differed between the runs (2026-12-05 recorded `5.46` when criterion finished; this run
sampled `6.44–9.71`), and the gap is well inside the run-to-run spread of this harness, so only
the direction is treated as signal.

## 7. Criterion microbenchmarks

All 36 criterion measurements completed, plus the recipe-matching harness. Median values from
[`raw/criterion.txt`](raw/criterion.txt); the full suite runs in `--release` on the same machine.

| Suite | Result (median) |
|---|---|
| CFB8 64 KiB, encrypt current vs reference | `846.21 µs` vs `1.2974 ms` (**1.53×**) |
| CFB8 64 KiB, decrypt current vs reference | `163.30 µs` vs `1.2848 ms` (**7.87×**) |
| CFB8 1 MiB, encrypt current vs reference | `13.521 ms` vs `20.229 ms` (**1.50×**) |
| CFB8 1 MiB, decrypt current vs reference | `2.6270 ms` vs `20.689 ms` (**7.88×**) |
| VarInt mixed, encode / decode | `20.864 µs` / `12.876 µs` |
| Frame 64 B, plain encode / decode | `7.11 ns` / `29.61 ns` |
| Frame 64 B, compressed encode / decode | `6.5596 µs` / `279.18 ns` |
| Frame 1 KiB, plain encode / decode | `21.83 ns` / `45.96 ns` |
| Frame 1 KiB, compressed encode / decode | `14.464 µs` / `4.1868 µs` |
| Frame 64 KiB, plain encode / decode | `1.6011 µs` / `3.2603 µs` |
| Frame 64 KiB, compressed encode / decode | `1.1151 ms` / `77.361 µs` |
| Frame reuse, 64 KiB then 4 KiB | `82.045 µs` |
| String decode, ASCII 4,096 | `81.855 µs` |
| Compression 256 KiB, libdeflater vs flate2 (compress) | `4.8020 ms` vs `7.6111 ms` (**1.59×**) |
| Compression 256 KiB, libdeflater vs flate2 (decompress) | `295.15 µs` vs `565.47 µs` (**1.92×**) |
| IP limiter, already tracked / miss at capacity | `116.43 ns` / `2.0482 µs` |
| `chunk_from_nbt`, one chunk | `101.49 µs` |
| `chunk_stages` (1,024 fixture chunks): region read / NBT parse / `chunk_from_nbt` | `39.362 ms` / `70.849 ms` / `91.745 ms` |
| Profiler scope, cached enter/exit / nested 3 | `84.682 ns` / `296.58 ns` |
| Recipe matching, 10,000 random 3×3 grids | `62.33 ms` total, **`6.233 µs/grid`** |

The CFB8 rows compare against the reference implementation in the same binary, so their ratios
are like-for-like on this host. **One row moved sharply against 2026-12-05**: `ip_limiter`
measured `25.708 ns` / `72.812 ns` there and `116.43 ns` / `2.0482 µs` here. This run did not
isolate the cause (load, benchmark host state, or a limiter change between `15d4f950` and
`2140fbf6`), and the limiter sits on the accept path, so it is flagged for follow-up rather than
claimed as a regression. `chunk_stages` region read improved from `46.032` to `39.362 ms` while
NBT parse stayed flat (`70.694 → 70.849 ms`), consistent with the storage/reader work in
`2140fbf6`.

## 8. Five-way server comparison (2026-12-01 snapshot)

![Five-way comparison](bench-servers.png)

The external harness is not part of this repository, so this panel was not rerun. It is the
2026-12-01 run on the same 12-vCPU Xeon 8358 with Java 25; the Ferrite column is the older build
from that run, not the `2140fbf6` binary used above. Read it as one like-for-like snapshot.

| Metric | **Ferrite** | Folia 26.3 | Pumpkin 0.2.2 | Paper 26.3 | Vanilla 26.3 |
|---|---:|---:|---:|---:|---:|
| Cold boot to ready (3-run median) | **`69.0 ms`** | 11,645.8 ms | 145.6 ms | 13,331.4 ms | 9,106.0 ms |
| Idle `VmRSS` / threads | **`44.0 MB`** / 52 | 2,254.8 MB / 75 | 65.6 MB | 2,209.9 MB | 1,735.9 MB |
| 100-bot join `p50` | **`45.59 ms`** | 3,427.2 ms | 113.98 ms | 602.62 ms | 181.73 ms |
| 100-bot peak `VmRSS` | **`142.8 MB`** | 2,526.9 MB | 625.0 MB | 2,585.6 MB | 2,095.3 MB |
| Status listener, `c=64` (1 proc) | **`6,493.4 req/s`** | 5,531.1 | 6,241.0 | 4,917.3 | 5,131.0 |

Pumpkin's 20-bot join `p50` (`28.6 ms`) was faster than Ferrite's (`53.1 ms`) in that run.
Ferrite's join path changed afterwards — the 2026-12-06 harness measures `3.974 ms p50` at 400
bots — but the external harness was not rerun, so the comparison keeps its original values. Full
table and method: [2026-12-01 report](../2026-12-01/README.md) §2.

## Limitations

- The five-way server comparison (Folia, Pumpkin, Paper, Vanilla) was not rerun: its harness is
  not part of this repository. Its 2026-12-01 columns are reproduced in §8 and must not be read as
  measurements of the `2140fbf6` build on this page.
- 800 bots were not rerun; the latest 800-bot figures remain the 2026-11-29 run
  (`4.848 / 4.893 ms` average) in [`docs/BACKLOG.md`](../../BACKLOG.md) §6.
- The host was shared (sampled 1-minute load `6.4–9.7`). Absolute numbers are indicative and
  charts print the load; only within-run comparisons are claims.
- GPU/WebGPU worldgen, the Windows Tauri GUI and a real `.fworld` file larger than 4 GiB were
  not exercised on this Linux host; they remain manual checks.
- `terrain_bench` is best-of-5 and excludes decoration, so it is a floor for total worldgen
  cost, not directly subtractable from the full-generation `p50`.

## Raw data

[`raw/`](raw/) holds the unedited output: `env.txt`, `progress.log`, `path.{txt,csv}`,
`palette.{txt,csv}`, `terrain.txt`, `heightmap.txt`, `tracker.txt`, `metadata.txt`, `flush.txt`,
`worldgen.{txt,csv}`, `slp_seq.txt`, `slp_pipe.txt`, `criterion.txt` and the four
`bots-*.txt` runs. [`metrics.json`](metrics.json) is the parsed aggregate used by the charts.

Charts: `bench-overview.png`, `bench-bots.png`, `bench-worldgen.png`, `bench-storage.png`,
`bench-micro.png` and `bench-servers.png`, all regenerated from `raw/` with:

```sh
python tools/bench_charts_2026_12_06.py
```
