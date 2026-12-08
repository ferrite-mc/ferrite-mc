<div align="center">

<img src="docs/assets/ferrite-hero.svg" width="100%" alt="Ferrite — a Minecraft Java 26.3 server written in Rust">

<p>
  <a href="https://github.com/yxshadxw/ferrite-mc/releases"><img src="https://img.shields.io/badge/release-v1.1.1-e11d48?style=flat-square" alt="v1.1.1"></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/Rust-Edition%202024-3f3f46?style=flat-square&logo=rust&logoColor=white" alt="Rust Edition 2024"></a>
  <a href="https://minecraft.net"><img src="https://img.shields.io/badge/Minecraft-26.3%20%C2%B7%20Proto%20777-3f3f46?style=flat-square" alt="Minecraft 26.3, protocol 777"></a>
  <a href="#workspace-28-crates"><img src="https://img.shields.io/badge/workspace-28%20crates-3f3f46?style=flat-square" alt="28 workspace crates"></a>
  <a href="crates/ferrite-server/ui"><img src="https://img.shields.io/badge/Windows-Tauri%202-3f3f46?style=flat-square" alt="Windows desktop app"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-3f3f46?style=flat-square" alt="GPL-3.0-or-later"></a>
</p>

<p>
  <a href="#highlights">Highlights</a> ·
  <a href="#performance">Performance</a> ·
  <a href="#the-windows-app">Windows App</a> ·
  <a href="#architecture">Architecture</a> ·
  <a href="#vanilla-parity">Vanilla Parity</a> ·
  <a href="#quick-start--deployment">Quick Start</a> ·
  <a href="#workspace-28-crates">Crates</a> ·
  <a href="docs/README.md">Docs</a> ·
  <a href="README.ko.md">한국어</a>
</p>

</div>

> [!NOTE]
> **Ferrite** is an unofficial **Minecraft Java 26.3 (protocol 777)** server written from scratch in
> Rust. It partitions the world into independent regions that tick in parallel (Folia-style), while
> reproducing vanilla behavior directly from data extracted out of the official 26.3 server jar.

<div align="center">

| Tick Speed (400 / 800 bots) | Worldgen (12 threads) | Vanilla 26.3 Coverage | Footprint vs Paper / Folia |
| :---: | :---: | :---: | :---: |
| **`4.60 ms`** (400) · **`7.88 ms`** (800) | **`77.8 ch/s`** Overworld | **`90/90`** mobs · **`161/161`** entities | **`69 ms`** boot (**193×** faster) |
| `11.76 ms` @ 400·v6 · **`11.10k/s`** SLP | **`187.5`** Nether · **`1,361`** End | **`52/52`** structures · **`94/94`** commands | **`44 MB`** idle (**50×** less RAM) |

</div>

---

## Highlights

| Pillar | What Ferrite does differently |
|---|---|
| **Folia-style region multithreading** | Active chunks belong to independent regions that own their entities, fluids, redstone, and block updates. Each region ticks on its own scheduler thread; cross-region movement, fluids, redstone, and portals use a handoff protocol instead of a global tick lock. |
| **Vanilla 26.3 as the executable spec** | Terrain, biomes, 52 structures, loot tables, recipes, item components, and block rules are driven by the official 26.3 data reports. Worldgen is verified block-by-block against a seed-`777` vanilla oracle. |
| **Pure-Rust engine & storage** | Protocol 777 codec, AES/CFB8 encryption, SIMD-batched worldgen with 2D cache pre-warming, ScalableLux-style parallel lighting (`--lighting-pool`), and `.fworld` v3 incremental LZ4 storage all run natively in one static binary. |
| **Dual-path plugin ecosystem** | Run Paper/Spigot/Folia `.jar` plugins via an embedded JVM host (**100%** non-NMS coverage across 10 core Bukkit/Paper API classes) **or** auto-transpile compatible plugins into dependency-free Rust C-ABI v2 native `cdylib`s with hot-reload. |
| **Operations & desktop UX built in** | Ships a frameless **Tauri 2 Windows app** (live dashboard, console, safe settings, 5 languages), Docker & `systemd` manifests, Velocity/BungeeCord forwarding, RCON (`25575`), Prometheus `/metrics` (`9100`), and `/profile` HTML flamegraphs. |

---

## Performance

> **v1.1.1 release benchmark:** 800 bots · view 10 at **`32.39 ms`** avg / **`60.51 ms`** p99,
> 1,000 bots · view 2 at **`9.82 ms`** / **`35.07 ms`** with **`1,088.8 MiB`** peak RSS, and
> **`65.08 MiB/s`** received throughput. Worldgen **`77.8 ch/s`** at 12 threads; SLP
> **`11,098.0 req/s`** pipelined. The host was shared (load `4.4–16.9`) and this was not a
> matched-load A/B, so the 13-scenario matrix is reported as measurements — see
> [`docs/perf/v1.1.1/README.md`](docs/perf/v1.1.1/README.md).

### vs. Paper, Folia, Pumpkin & Vanilla 26.3

<p align="center">
  <img src="docs/perf/v1.0.9/bench-servers.png" alt="Ferrite vs Paper 26.3, Folia 26.3, Pumpkin 0.2.2 and Vanilla 26.3: cold boot, idle memory, 100-bot join latency and 100-bot peak memory" width="100%">
</p>

| Metric | **Ferrite** | Paper 26.3 | Folia 26.3 | Pumpkin 0.2.2 | Vanilla 26.3 | **Ferrite vs Paper / Folia** |
|---|---:|---:|---:|---:|---:|---:|
| Cold boot to ready | **`69 ms`** | 13,331 ms | 11,646 ms | 146 ms | 9,106 ms | **193× / 169× faster** |
| Idle `VmRSS` | **`44 MB`** | 2,210 MB | 2,255 MB | 66 MB | 1,736 MB | **50× / 51× less RAM** |
| 100-bot join `p50` | **`45.6 ms`** | 603 ms | 3,427 ms | 114 ms | 182 ms | **13× / 75× faster** |
| 100-bot peak `VmRSS` | **`143 MB`** | 2,586 MB | 2,527 MB | 625 MB | 2,095 MB | **18× / 18× less RAM** |
| Status listener, `c=64` (1 proc) | **`6,493 req/s`** | 4,917 | 5,531 | 6,241 | 5,131 | **+32% / +17%** |

> [!NOTE]
> The 5-way server comparison is a **2026-12-01** snapshot using an external harness not bundled in
> this repository (so the Ferrite column reflects that earlier build, where Pumpkin beat Ferrite on
> 20-bot join `28.6` vs `53.1 ms`). Ferrite's join path and hot loops were optimized further; the
> `v1.1.1` runs below measure `3.71 ms p50` at 100 bots and `4.08 ms p50` at 400 superflat bots.
> [Full 5-way table & method](docs/perf/2026-12-01/README.md).

### `v1.1.1` Benchmark Overview

Measured on **`v1.1.1`** (2026-12-08) on the same shared 12-vCPU Xeon 8358
(`--release`, `lto = "fat"`). Raw logs, all 13 scenarios and the method live in the
[**v1.1.1 benchmark report**](docs/perf/v1.1.1/README.md).

| Scenario | Avg / `p99` | Peak RSS | Received |
|---|---:|---:|---:|
| 100 bots · Superflat | **`0.550 / 0.853 ms`** | **`129.8 MiB`** | **`2.18 MiB/s`** |
| 400 bots · Superflat | **`2.173 / 12.571 ms`** | **`338.4 MiB`** | **`32.80 MiB/s`** |
| 400 bots · Fixture view 6 | **`11.760 / 33.412 ms`** | **`653.8 MiB`** | **`50.68 MiB/s`** |
| 800 bots · Fixture view 6 | **`17.250 / 37.154 ms`** | **`1,022.7 MiB`** | **`78.25 MiB/s`** |
| 800 bots · Fixture view 10 | **`32.389 / 60.508 ms`** | **`1,176.6 MiB`** | **`75.05 MiB/s`** |
| 1,000 bots · Fixture view 2 | **`9.818 / 35.068 ms`** | **`1,088.8 MiB`** | **`65.08 MiB/s`** |

Worldgen measured **`77.8 ch/s`** at 12 threads (`53.1` at 4T), with the Nether at
`187.5 ch/s` and the End at `1,361.4 ch/s`; the status listener measured **`11,098.0 req/s`**
pipelined (`8,420.2` sequential). The host was shared (load `4.4 → 16.9`) and this
was not a matched-load A/B. The 100-bot superflat average fell `6.8%`, while the
400-bot superflat average rose `18.4%` and the 1,000-bot `p99` rose `20.0%`; the
patch's noise batching and cache changes did not produce a consistent matrix-level
speedup, so these are reported as measurements rather than as a claimed improvement.

### Previous release: `v1.0.9` Benchmark Overview

Kept for comparison. Measured on **`v1.0.9`** (2026-12-07) on the same host
(`--release`, `lto = "fat"`). Raw logs, machine-readable `metrics.json`, and the
method live in the [**v1.0.9 benchmark report**](docs/perf/v1.0.9/README.md).

<p align="center">
  <img src="docs/perf/v1.0.9/bench-overview.png" alt="Ferrite v1.0.9 benchmark overview: 800 bots view 10 at 32.30 ms, 800 bots view 6 p99 32.79 ms, 1,000 bots at 1,169 MiB RAM and 85.9 chunks/s worldgen" width="100%">
</p>

- **High-view streaming is about 30% cheaper**: 800 bots at view 10 fell from `46.43` to **`32.30 ms`** (`p99 61.50 ms`, **▼ `-30.4%` / `-24.1%`**), 400 bots at view 10 to **`23.52 ms`** (**▼ `-30.7%`**), and 200 bots at view 16 to **`17.25 ms`** (**▼ `-31.6%`**). The v1.0.9 streamer inspects a bounded window of the spiral queue instead of all ~1,200 prefetched chunks per viewer per tick; view 2/6 runs stayed flat (`16.34 ms` at 800/view 6).
- **400-bot tail improves**: superflat `p99 10.34 → 9.45 ms` (▼ `-8.6%`), fixture `18.82 → 15.60 ms` (▼ `-17.1%`), at `+5.3%` / `+8.7%` average and `+42` / `+97 MiB` RSS.
- **1,000 bots at `9.04 ms` / `p99 27.93 ms`**: 1,000/1,000 walked. Peak RSS is **`1,169 MiB`**, `+246 MiB` over v1.0.6 because the locator keeps four receiver-sharded pair maps.
- **600 bots regressed**: `5.66 → 6.83 ms` (`p99 19.86 → 25.39 ms`); a repeat measured `6.95 / 24.69 ms`. Reported as measured, not hidden.
- **Worldgen & storage**: 12-thread Overworld **`85.9 ch/s`** (repeat `81.1`), Nether `191.6`, End `1,433.9`; Anvil 4-region parallel LZ4 **`64.99 ms`** (the v1.0.6 `34.12` did not reproduce; two runs measured `64.98`/`65.00`); `.fworld` v3 LZ4 full save **`55.60 ms`**; `SharedFrame` **`190–199×`** (`0.35–0.36 ms`).

### Version-by-Version Performance (`v0.5.0 → v1.0.0 → v1.0.5 → v1.0.6 → v1.0.9`, historical)

<p align="center">
  <img src="docs/perf/v1.0.9/bench-version-delta.png" alt="Ferrite five-release progression v0.5.0 to v1.0.9: MSPT and throughput improvements" width="100%">
</p>

| Metric | `v0.5.0` | `v1.0.0` | `v1.0.5` | `v1.0.6` | **`v1.0.9`** | Total (`v0.5.0 → v1.0.9`) |
|---|---:|---:|---:|---:|---:|---:|
| **800-bot extreme · view 10** avg / `p99` | `58.50 / 105.59 ms` | `51.84 / 97.69 ms` | `47.62 / 79.24 ms` | `46.43 / 81.02 ms` | **`32.30 / 61.50 ms`** | **▼ `-44.8%` / `-41.8%`** |
| **800-bot extreme · view 6** avg / `p99` | `22.15 / 57.39 ms` | `22.19 / 51.69 ms` | `16.87 / 40.60 ms` | `16.31 / 36.54 ms` | **`16.34 / 32.79 ms`** | **▼ `-26.2%` / `-42.9%`** |
| **400-bot extreme · view 10** avg / `p99` | `38.48 / 76.29 ms` | `38.83 / 74.12 ms` | `35.13 / 63.19 ms` | `33.93 / 64.20 ms` | **`23.52 / 45.01 ms`** | **▼ `-38.9%` / `-41.0%`** |
| **400-bot extreme · view 6** avg / `p99` | `14.21 / 42.18 ms` | `14.54 / 45.28 ms` | `11.35 / 32.28 ms` | `11.21 / 32.62 ms` | **`11.36 / 31.84 ms`** | **▼ `-20.1%` / `-24.5%`** |
| **600-bot extreme · view 2** avg / `p99` | `7.60 / 26.82 ms` | `6.95 / 24.49 ms` | `6.28 / 21.67 ms` | `5.66 / 19.86 ms` | **`6.83 / 25.39 ms`** | **▼ `-10.1%` / `-5.3%`** |
| **1,000-bot extreme · view 2** avg / RSS | `9.48 ms / 1,073 MiB` | `10.63 ms / 1,039 MiB` | `8.67 ms / 996 MiB` | `8.71 ms / 923 MiB` | **`9.04 ms / 1,169 MiB`** | **▼ `-4.7%`** / RSS `+96 MiB` |
| **100-bot superflat** avg / `p99` | `0.69 / 1.72 ms` | `0.66 / 1.65 ms` | `0.63 / 1.29 ms` | `0.51 / 0.76 ms` | **`0.602 / 1.147 ms`** | **▼ `-12.8%` / `-33.3%`** |
| **Anvil 4-region parallel (LZ4)** | `55.60 ms` | `54.82 ms` | `40.83 ms` | `34.12 ms` | **`64.99 ms`** | **▲ `+16.9%`** |

<p align="center">
  <img src="docs/perf/v1.0.9/bench-bots.png" alt="Ferrite v1.0.9 bot concurrency: average and p99 MSPT plus join latency at 100 and 400 bots" width="100%">
</p>

<p align="center">
  <img src="docs/perf/v1.0.9/bench-worldgen.png" alt="Ferrite v1.0.9 pure-Rust worldgen scaling to 12 threads and per-dimension throughput" width="100%">
</p>

<details>
<summary><b>Full v1.0.9 benchmark tables</b> — bot concurrency, storage, network fan-out, microbenchmarks</summary>

<br>

| Load | World | Join `p50` / `p99` | Avg MSPT | MSPT `p99` | Peak RSS |
|---|---|---:|---:|---:|---:|
| 100 bots | superflat | `3.69 / 6.70 ms` | **`0.602 ms`** | **`1.147 ms`** | **`132.4 MiB`** |
| 100 bots | fixture | `3.92 / 6.89 ms` | **`1.873 ms`** | **`9.834 ms`** | **`207.8 MiB`** |
| 400 bots | superflat | `3.96 / 53.87 ms` | **`2.064 ms`** | **`9.446 ms`** | **`330.3 MiB`** |
| 400 bots | fixture | `4.22 / 50.56 ms` | **`4.924 ms`** | **`15.597 ms`** | **`514.5 MiB`** |

| Subsystem / Microbenchmark | `v1.0.9` Result |
|---|---:|
| `.fworld` v3 LZ4 full save / incremental (4 ch) / cold load | **`55.60 ms`** / `1.32 ms` / `0.20 ms` |
| `.fworld` v3 Zlib full save / incremental (4 ch) / cold load | `47.42 ms` / `2.31 ms` / **`0.24 ms`** |
| Anvil 4-region parallel LZ4 / Zlib (64 ch) | **`64.99 ms`** / `62.93 ms` |
| 200-player chunk fan-out (`SharedFrame`) | `68.67–69.73 ms` → **`0.35–0.36 ms`** (**`190–199×`**) |
| Status listener, sequential / pipelined | `7,930.2` / `10,917.8 req/s` |

<sub>Storage rows are two-run medians; the two raw runs differ by up to 50% on `.fworld` Zlib. Full report: [v1.0.9 report](docs/perf/v1.0.9/README.md) · prior releases: [v1.0.6](docs/perf/v1.0.6/README.md) · [v1.0.5](docs/perf/v1.0.5/README.md) · [v1.0.4](docs/perf/v1.0.4/README.md) · [v1.0.1](docs/perf/v1.0.1/README.md) · [v1.0.0](docs/perf/v1.0.0/README.md) · [v0.5.0](docs/perf/2026-12-06/README.md).</sub>

</details>

### Extreme load (`v1.0.9`, historical)

Stressed up to **1,000 walking bots**, server view distances `2–16` (`BOTS_SERVER_VIEW`), and a
1 ms-stagger **800-bot join storm**. Full 15-scenario matrix and raw logs:
[**v1.0.9 extreme-load report**](docs/perf/v1.0.9-extreme/README.md).

<p align="center">
  <img src="docs/perf/v1.0.9-extreme/extreme-scaling.png" alt="Ferrite v1.0.9 extreme load: scaling from 100 to 1,000 walking bots at view 2" width="100%">
</p>

<p align="center">
  <img src="docs/perf/v1.0.9-extreme/extreme-views.png" alt="Ferrite v1.0.9 view-distance scaling (view 2 to 16) and send-queue-bytes slow-client protection" width="100%">
</p>

<p align="center">
  <img src="docs/perf/v1.0.9-extreme/extreme-joins.png" alt="Ferrite v1.0.9 join storm and idle baseline at 800 and 1,000 bots" width="100%">
</p>

> [!TIP]
> **Tuning for high view distances:** At `view 6` with 800 bots, raising `network.send-queue-bytes`
> to `16–32 MiB` keeps `800/800` connected at **`16.34 ms`** average MSPT (`p99 32.79 ms`), and
> `800 bots · view 10` runs at **`32.30 ms`** (sub-50 ms / 20 TPS). At `view 10` with 400 bots the
> tick is **`23.52 ms`**; the default 2 MiB budget at 800/view 6 keeps `p99` low but deliberately
> disconnects slow clients (163/800 survived).

<details>
<summary><b>Extreme-load run matrix (<code>v0.5.0 → v1.0.0 → v1.0.5 → v1.0.6 → v1.0.9</code>)</b> — 1,000 bots, view 6–16, join storm, idle</summary>

<br>

| Scenario | `v0.5.0` Avg | `v1.0.0` Avg | `v1.0.5` Avg / `p99` | `v1.0.6` Avg / `p99` | **`v1.0.9` Avg / `p99`** | Total (`v0.5.0 → v1.0.9`) | Peak RSS | Outcome |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| **600 bots · view 2** | `7.60 ms` | `6.95 ms` | `6.28 / 21.67 ms` | `5.66 / 19.86 ms` | **`6.83 / 25.39 ms`** | **▼ `-10.1%`** | **`612 MiB`** | 600/600 walked |
| **800 bots · view 2** | `9.29 ms` | `7.71 ms` | `7.39 / 22.84 ms` | `7.67 / 26.78 ms` | **`7.44 / 25.10 ms`** | **▼ `-19.8%`** | **`1055 MiB`** | 800/800 walked |
| **1,000 bots · view 2** | `9.48 ms` | `10.63 ms` | `8.67 / 27.00 ms` | `8.71 / 28.78 ms` | **`9.04 / 27.93 ms`** | **▼ `-4.6%`** | **`1169 MiB`** | 1000/1000 walked |
| **800 bots · view 10** | `58.50 ms` | `51.84 ms` | `47.62 / 79.24 ms` | `46.43 / 81.02 ms` | **`32.30 / 61.50 ms`** | **▼ `-44.8%`** | **`1165 MiB`** | 800/800 walked |
| **400 bots · view 10** | `38.48 ms` | `38.83 ms` | `35.13 / 63.19 ms` | `33.93 / 64.20 ms` | **`23.52 / 45.01 ms`** | **▼ `-38.9%`** | **`717 MiB`** | 400/400 walked |
| **200 bots · view 16** | `27.66 ms` | `25.36 ms` | `25.22 / 46.73 ms` | `25.23 / 44.70 ms` | **`17.25 / 37.68 ms`** | **▼ `-37.6%`** | **`534 MiB`** | 200/200 walked |
| **400 bots · view 6 · 16 MiB** | `14.21 ms` | `14.54 ms` | `11.35 / 32.28 ms` | `11.21 / 32.62 ms` | **`11.36 / 31.84 ms`** | **▼ `-20.0%`** | **`630 MiB`** | 400/400 walked |
| **800 bots · view 6 · 16 MiB** | `22.15 ms` | `22.19 ms` | `16.87 / 40.60 ms` | `16.31 / 36.54 ms` | **`16.34 / 32.79 ms`** | **▼ `-26.2%`** | **`1003 MiB`** | 800/800 walked |
| **800 bots · 1 ms join storm** | `8.37 ms` | `8.82 ms` | `7.36 / 28.15 ms` | `7.65 / 26.95 ms` | **`8.28 / 28.29 ms`** | **▼ `-1.1%`** | **`851 MiB`** | 800/800 walked |
| **800 bots · idle** | `4.95 ms` | `4.49 ms` | `3.43 / 17.79 ms` | `3.68 / 18.70 ms` | **`3.94 / 17.32 ms`** | **▼ `-20.4%`** | **`433 MiB`** | 800/800 walked |

<sub>Bots execute in-process on the same 12 vCPUs, so CPU and RSS include both server and clients. Each run performs a 30-second walk after the final join.</sub>

</details>

### Locator bar at scale (`2026-12-07`)

The locator bar's `O(players²)` sync left the coordinator's critical path in `bd3443d8`: per-pair
state is sharded by receiver and synced in parallel below 512 players, frames are batched per
viewer, and 256–512-player servers sample the bar at 10 Hz. In paired 400-bot superflat runs the
tick `p99` fell from `11.79` to `9.06 ms` and the locator's share of CPU from `21.4%` to `14.2%`;
average MSPT stayed flat and RSS grew about `47 MiB`, with a persistent shard pool as the
follow-up. 800 bots stayed inside the run-to-run spread. Method, raw logs and caveats:
[**2026-12-07 locator A/B report**](docs/perf/2026-12-07/README.md).

---

## The Windows App

Ferrite compiles a native **Tauri 2 desktop window** (`1080×720` frameless shell) directly into
`ferrite-server.exe` on Windows. The UI communicates with Rust over 11 IPC commands while the game
loop runs on its own thread and Tokio runtime, so UI repaints or closing the console never stall a
tick.

<p align="center">
  <img src="docs/assets/ui/ui-console-dark.png" alt="Ferrite Windows app console: live logs, telemetry chips, filters and a command dock" width="100%">
</p>

<sub>Screenshots are rendered from the actual [`crates/ferrite-server/ui`](crates/ferrite-server/ui) frontend with demo data in a headless browser.</sub>

| Surface | Capabilities |
|---|---|
| **Console** | Full-window ANSI-stripped log viewer batched per animation frame (capped at 2,500 rows), floating telemetry bar (address, protocol, version, live TPS/MSPT), level filters (`ALL`/`WARN+`/`ERROR`), `Ctrl+F` search, quick command chips (`list`, `tps`, `save-all`, `plugins`, `help`), and `↑`/`↓` command history. |
| **Live Dashboard** | 1 Hz Rust metrics feed driving 6 KPI cards (5 s TPS, avg MSPT, p95/p99 MSPT, connections, RX/TX, worldgen rate) and 4 rolling 120-second canvas charts with cumulative counters. |
| **Race-Free Settings** | Bento grid for `.fworld`/Anvil storage, compression, worker threads, `--lighting-pool`, `--gpu-accel`, network pipeline knobs, and one-click **Snapshot backup** into `backups/` (retains ≥6). Runtime-unsafe controls lock while running; saves validate and keep `ferrite.toml.bak`. |
| **Advanced Editor** | Raw `ferrite.toml` editor (`Ctrl+S` to save, `Tab` = 2 spaces) validated against the real Rust `Config` parser before replacing the file. |
| **Localization & Shell** | Live switching across **5 languages** (Korean, English, Japanese, Chinese, Spanish) for UI and server logs (`set_log_language`), persisted dark/light glass themes, first-run EULA helper, and graceful shutdown with a 30 s watchdog. |

<details>
<summary><b>More screenshots & keyboard shortcuts</b> — Dashboard, Settings, TOML Editor, Light Theme</summary>

<br>

<p align="center">
  <img src="docs/assets/ui/ui-dashboard-dark.png" alt="Ferrite live dashboard: TPS, MSPT, network and worldgen charts with cumulative counters" width="100%">
</p>
<p align="center">
  <img src="docs/assets/ui/ui-settings-dark.png" alt="Ferrite Windows settings: storage, threading, network pipeline and snapshot controls" width="100%">
</p>
<p align="center">
  <img src="docs/assets/ui/ui-config-dark.png" alt="Ferrite advanced ferrite.toml editor with validation and status badge" width="100%">
</p>
<p align="center">
  <img src="docs/assets/ui/ui-console-light.png" alt="Ferrite console in the light theme" width="100%">
</p>

| Shortcut | Action |
|---|---|
| `Ctrl+F` | Focus log search |
| `Ctrl+L` | Clear console buffer |
| `Ctrl+S` | Validate & save `ferrite.toml` in Advanced tab |
| `↑` / `↓` | Navigate command history |
| `Esc` | Clear search and return focus to command input |
| `Tab` | Insert two spaces in the TOML editor |

</details>

```powershell
# From source on Windows (requires WebView2 for GUI; add --headless for plain console)
cargo run --release -p ferrite-server
cargo run --release -p ferrite-server -- --headless --storage fworld --lighting-pool
```

---

## Architecture

```mermaid
flowchart LR
  C["Minecraft 26.3 Client<br/>Protocol 777"] --> N["ferrite-net<br/>framing · CFB8 · SharedFrame · rate limits"]
  N --> R["ferrite-region<br/>Folia-style regionizer + parallel schedulers"]

  R --> E["ferrite-entity<br/>90 mobs · AI · pathfinding"]
  R --> W["ferrite-world<br/>chunks · .fworld v3 / Anvil"]
  R --> L["ferrite-light<br/>ScalableLux-style pool"]
  R --> G["ferrite-worldgen<br/>SIMD density · 52 structures"]

  W --> D[("World Data<br/>.fworld / .mca")]
  P["Paper / Spigot / Folia .jar"] --> H["ferrite-plugin-host<br/>JVM Host + C-ABI v2 Native"]
  H --> R
  R --> O["Observability<br/>/tps · /mspt · /profile · :9100 /metrics"]
```

### Core Subsystems

| Subsystem | Design highlights |
|---|---|
| **Region multithreading** | Active chunks dynamically merge/split into regions owning their entities, fluids, redstone, and scheduled ticks. Cross-region transfers use async handoff signals (`FluidPlace`, `NeighborUpdate`, `RedstoneChange`, entity teleport/portal) with zero global tick lock. |
| **Storage & `ferrite-convert`** | Default **`.fworld` (`FWRD` v3)** packs per-chunk LZ4 records with `xxh32` checksums for atomic incremental flushes (`1.28 ms` / 4 chunks) and rolling snapshots. Full **Anvil (`.mca`)** compatibility plus `ferrite-convert` CLI (`anvil-to-fworld`, `fworld-to-anvil`, `snapshot`, `verify`, `recompress`). |
| **Networking & security** | `SharedFrame` encodes and compresses multi-viewer packets once; batches ≥`4 KiB` offload compression + CFB8 encryption to blocking workers. Includes Mojang authentication, signed chat, Velocity/BungeeCord forwarding, per-player spam token buckets, and O(1) per-IP TCP connection rate limiting. |
| **Lighting & worldgen** | `--lighting-pool` executes deterministic full-height lighting across worker-local engines. Pure-Rust worldgen batches `Noise`/`ShiftedNoise`/`ShiftA`/`ShiftB`/`Spline` onto AVX2/SIMD lanes and pre-warms 2D `Cached` density nodes across `5×5` cell corners. |
| **Observability** | Built-in `/tps`, `/mspt`, `/profile` (with interactive HTML flamegraph export), RCON on `:25575`, and a Prometheus `/metrics` endpoint on `:9100`. |

### Dual-Path Plugin Ecosystem

| Mode | Crate | How it works | Best for |
|---|---|---|---|
| **Embedded JVM Host** | `ferrite-plugin-host`, `ferrite-jvm` | Runs unmodified Paper/Spigot/Folia `.jar` plugins in-process with **100%** coverage of non-NMS methods across the 10 core Bukkit/Paper API classes. | Complex or third-party `.jar` plugins |
| **Native Rust C-ABI v2** | `ferrite-plugin-convert`, `ferrite-dynamic-plugins` | Transpiles `.jar` bytecode into dependency-free Rust `cdylib`s (19 C-ABI v1/v2 hooks); supports hot-loading and automatic fallback to JVM for large plugins (`auto-convert-native`). | Zero-JVM overhead & hot-path extensions |

---

## Vanilla Parity

### Worldgen Oracle Verification (Seed `777`, Vanilla 26.3)

Verified block-by-block and biome-by-biome against an official 26.3 server oracle
([worldgen handoff](docs/handoff/2026-12-01-worldgen-complete.md)):

| Area | Verified against vanilla 26.3 | Match |
|---|---|---:|
| End, 106 chunks | `end_stone`, `obsidian`, `iron_bars`, `bedrock` | **100.0000%** (`821,337 / 821,337`) |
| Nether biomes, 225 chunks | 230,400 biome cells | **100.0000%** |
| Nether blocks, 49 chunks | glowstone, quartz, gold, debris, blackstone | **100.00% recall** |
| Frozen Ocean, 81 chunks | snow, ice, packed/blue ice | **99.67–100%** |
| Overworld surface, 15 chunks | 3,840 non-village columns | **99.974%** (1 column diff) |
| Structures | Jigsaw + all 20 non-Jigsaw structures | **52 / 52** |

<sub>A stored oracle is a diagnostic reference rather than a strict byte equality bound across fresh vanilla runs, because vanilla decoration order varies across chunk load sequences.</sub>

### Gameplay & Protocol 777 Matrix

| Domain | Coverage |
|---|---|
| **Protocol 777 & Items** | Full Play/Configuration/Login/Status codecs, AES/CFB8, signed chat, `PlayPingRequest`/`PlayPongResponse`, `GameRuleValues`/`SetGameRule`, `DamageEvent`, Anvil `CustomName` text components, and 26.3 item component wire encoding (`firework_explosion`, `fireworks`, `pot_decorations`, `block_state`, `suspicious_stew_effects`, etc.). |
| **Mobs & Entities** | **90/90** mobs (including 26.3 `Creaking` + `creaking_heart` lifecycle, `HappyGhast`, `CopperGolem`, `SulfurCube`, `Warden`, `Breeze`, `Armadillo`, `Bogged`, `EnderDragon`, `Wither`), **161/161** entity types, villager trading/gossip/schedules, breeding, leads, vehicles, and Mace/Wind Burst combat. |
| **World Mechanics** | **49/49** block entities, **43/43** enchantments, **40/40** status effects, redstone, pistons, hoppers, brewing, beacons, vaults, fluids, fire, gravity, `SculkPatch` deep-dark spread, and cross-dimension Nether/End portals. |
| **Loot, Recipes & Commands** | Data-driven 26.3 loot tables (extended `location_check`, `set_item`, `set_fireworks`, `set_custom_model_data`, `set_random_dyes`), full crafting/smithing/stonecutting/smelting/brewing, and **94/94** command roots + gamerules ([`COMMANDS-STATUS.md`](docs/COMMANDS-STATUS.md)). |

---

## Quick Start & Deployment

### Prerequisites

- **Rust stable** (Edition 2024)
- **Java 25 JDK** (one-time local extraction of vanilla 26.3 data into `vanilla/` via `ferrite-fetch`)
- **WebView2** (Windows GUI only; not required for `--headless` or Linux)

### Run from source

```sh
source tools/env.sh                          # Linux / Git Bash  (PowerShell: . .\tools\env.ps1)
cargo run -p ferrite-fetch                   # extract 26.3 data locally (first run only)
cargo run --release -p ferrite-server -- --headless --storage fworld --lighting-pool
```

On first run, Ferrite creates `eula.txt` and exits. Read the
[Minecraft EULA](https://aka.ms/MinecraftEULA), set `eula=true`, and start again.

```sh
# Verification & PGO release build
cargo test --workspace --release
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
bash tools/pgo-release.sh                    # Windows: pwsh -File tools/pgo-release.ps1
```

### Docker & `systemd`

The bundled [`Dockerfile`](Dockerfile) builds both `ferrite-server` and `ferrite-convert` into a
minimal `debian:bookworm-slim` runtime exposing `:25565` (Minecraft), `:25575` (RCON), and `:9100`
(Prometheus `/metrics`):

```sh
docker build -t ferrite-mc .
docker run -d --name ferrite \
  -p 25565:25565 -p 25575:25575 -p 9100:9100 \
  -v ferrite-data:/data \
  ferrite-mc
```

For bare-metal Linux servers, a hardened unit file is provided in
[`deploy/ferrite.service`](deploy/ferrite.service).

<details>
<summary><b>Key <code>ferrite.toml</code> options</b> — full reference in <a href="docs/CONFIG.md">docs/CONFIG.md</a></summary>

<br>

Copy [`ferrite.toml.example`](ferrite.toml.example) to `ferrite.toml` in your working directory (every key is optional):

| Key | Default | Description |
|---|---|---|
| `bind-address` | `"0.0.0.0:25565"` | Game listen address |
| `online-mode` / `enforce-secure-profile` | `true` / `true` | Mojang authentication and signed chat enforcement |
| `storage` / `compression` | `"fworld"` / `"auto"` | `"fworld"` (LZ4 + xxh32) or `"anvil"` (`.mca`) |
| `generator` | `"rust"` | `"rust"` (pure-Rust 26.3 worldgen) or `"superflat"` |
| `threads` / `lighting-pool` | `0` / `false` | Worker threads (`0` = auto) and parallel lighting pool |
| `forwarding` | `"none"` | `"none"`, `"velocity"`, or `"bungee"` proxy forwarding |
| `network.send-queue-bytes` | `2097152` | Per-connection send queue budget (`16–32 MiB` for high-view stress) |
| `network.writer-offload-bytes` | `4096` | Offload compression/encryption for batches ≥ threshold |
| `plugins.enabled` / `plugins.auto-convert-native` | `false` / `false` | Embedded JVM host and automatic `.jar` → Rust C-ABI v2 transpilation |

</details>

---

## Workspace (28 Crates)

| Layer | Crates | Responsibility |
|---|---|---|
| **Protocol & Network** | `ferrite-protocol`, `ferrite-net`, `ferrite-text` | 26.3/777 packet codecs, framing, CFB8 encryption, `SharedFrame`, writer offload, rate limits, rich text components |
| **Region Core** | `ferrite-region`, `ferrite-math` | Folia-style regionizer, parallel region schedulers, AABB/vector/raycast math |
| **World & Generation** | `ferrite-world`, `ferrite-worldgen`, `ferrite-light`, `ferrite-nbt`, `ferrite-data`, `ferrite-fetch` | Chunks, `.fworld`/Anvil IO, SIMD density/biomes/structures, parallel lighting pool, NBT/SNBT, vanilla 26.3 tables & pure-Rust fetcher |
| **Gameplay** | `ferrite-entity`, `ferrite-fluid`, `ferrite-inventory`, `ferrite-item`, `ferrite-recipe`, `ferrite-loot` | Mobs & AI, fluids, container menus, item components & wire codecs, crafting recipes, loot tables |
| **Commands & Ops** | `ferrite-command`, `ferrite-admin`, `ferrite-profiler`, `ferrite-config`, `ferrite-console` | Brigadier dispatcher, gamerules, bans/ops/whitelist, `/tps`/`/mspt`/flamegraphs, TOML config, console |
| **Plugins** | `ferrite-plugin-host`, `ferrite-jvm`, `ferrite-dynamic-plugins`, `ferrite-plugin-convert`, `ferrite-plugin-meta` | Embedded JVM Paper/Spigot host, JNI bridge, C-ABI v2 native loader, `.jar` bytecode transpiler, plugin metadata |
| **Server Binary** | `ferrite-server` | CLI & Windows Tauri 2 desktop app, world loop wiring, RCON, Prometheus `/metrics`, `ferrite-convert` |

---

## Status & Documentation

| State | Details |
|---|---|
| ✅ **Verified (Automated)** | Protocol 26.3/777, encryption, signed chat, Velocity/Bungee, region multithreading, `.fworld`/Anvil IO, parallel lighting, all-dimension pure-Rust worldgen (52/52 structures), 90/90 mobs, 161/161 entities, 49/49 block entities, 43/43 enchantments, 40/40 status effects, redstone/pistons/hoppers/brewing/beacons, Nether & End boss fights, 94/94 command roots, non-NMS Paper/Bukkit API coverage, Ubuntu/Windows PGO releases. |
| ⛔ **Manual Checks Pending** | Live Minecraft 26.3 client visual/UI verification ([`docs/manual-checklist.md`](docs/manual-checklist.md)) and Windows Tauri 2 window check on a physical desktop. |

| Document | Topic |
|---|---|
| [`docs/README.md`](docs/README.md) | Documentation index |
| [`docs/CONFIG.md`](docs/CONFIG.md) · [`docs/CONFIG-PAPER.md`](docs/CONFIG-PAPER.md) | `ferrite.toml` & Paper/Bukkit configuration reference |
| [`docs/COMMANDS-STATUS.md`](docs/COMMANDS-STATUS.md) | Full 94-root command coverage tracker |
| [`docs/OPTIMIZATIONS.md`](docs/OPTIMIZATIONS.md) | Performance engineering & hot-path optimization log |
| [`docs/perf/v1.1.1/README.md`](docs/perf/v1.1.1/README.md) | `v1.1.1` release matrix: 13 bot scenarios, per-stage tick timing, worldgen, SLP and storage |
| [`docs/perf/v1.1.0/README.md`](docs/perf/v1.1.0/README.md) | `v1.1.0` release matrix: 100–1,000 bots, received throughput, worldgen and SLP (previous) |
| [`docs/perf/v1.0.9/README.md`](docs/perf/v1.0.9/README.md) · [`v1.0.9-extreme`](docs/perf/v1.0.9-extreme/README.md) | `v1.0.9` benchmark, 5-version progression & 1,000-bot extreme-load reports (historical) |
| [`docs/perf/v1.0.6/README.md`](docs/perf/v1.0.6/README.md) · [`v1.0.6-extreme`](docs/perf/v1.0.6-extreme/README.md) | `v1.0.6` benchmark and extreme-load report (historical) |
| [`docs/perf/2026-12-07/README.md`](docs/perf/2026-12-07/README.md) | Locator-bar sharding A/B (400/800 bots, paired runs, raw logs) |
| [`docs/BACKLOG.md`](docs/BACKLOG.md) | Open work and milestone history |

---

## Legal

Ferrite does **not** distribute Mojang code or assets. Vanilla data is extracted locally from the
official server jar into `vanilla/` (gitignored). Minecraft is a trademark of Mojang Studios;
Ferrite is an unofficial project and is not affiliated with Mojang or Microsoft.

Licensed under **GPL-3.0-or-later** ([`LICENSE`](LICENSE)). Third-party attributions are listed in
[`NOTICE.md`](NOTICE.md).
