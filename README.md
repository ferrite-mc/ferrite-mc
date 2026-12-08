<div align="center">

<img src="docs/assets/ferrite-hero.svg" width="100%" alt="Ferrite — a Minecraft Java 26.3 server written in Rust">

<p>
  <a href="https://github.com/yxshadxw/ferrite-mc/releases"><img src="https://img.shields.io/badge/release-v1.1.2-e11d48?style=flat-square" alt="v1.1.2"></a>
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

| 800 bots · view 10 | 1,000 bots · view 2 | Worldgen (12 threads) | Chunk fan-out |
| :---: | :---: | :---: | :---: |
| **`32.34 ms`** avg · **`59.20 ms`** p99 | **`9.38 ms`** avg · **`31.38 ms`** p99 · **`1,106.1 MiB`** peak RSS | **`77.8 ch/s`** Overworld | **`175.7×`** SharedFrame |
| `11.57 ms` @ 400·v6 · **`11.10k/s`** SLP | **`187.5`** Nether · **`1,361`** End | **`52/52`** structures · **`94/94`** commands | `70.83 → 0.40 ms` fan-out |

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

> **v1.1.2 release benchmark:** 800 bots · view 10 at **`32.34 ms`** avg / **`59.20 ms`** p99,
> 1,000 bots · view 2 at **`9.38 ms`** / **`31.38 ms`** p99 with **`1,106.1 MiB`** peak RSS; the
> 400-bot superflat tail fell from `12.57` to **`9.18 ms`** p99. The core seven-scenario rerun ran
> on a shared host (load `4.19–13.79`) and is not a matched-load A/B; repeats use the per-metric
> median — see [`docs/perf/v1.1.2/README.md`](docs/perf/v1.1.2/README.md). Worldgen (`77.8 ch/s`)
> and SLP (`11,098.0 req/s`) were not rerun and keep their v1.1.1 values.

### `v1.1.2` Core Benchmark

Measured on **`v1.1.2`** (2026-12-08) on the same shared 12-vCPU Xeon 8358 (`--release`,
`lto = "fat"`). Raw logs, repeats and method: [**v1.1.2 report**](docs/perf/v1.1.2/README.md).

| Scenario | Avg / `p99` | Join `p50` / `p99` | Peak RSS | Received | Δ `p99` |
|---|---:|---:|---:|---:|---:|
| 100 bots · Superflat | **`0.600 / 0.913 ms`** | `3.79 / 7.91 ms` | **`130.1 MiB`** | **`2.18 MiB/s`** | +7.0% |
| 400 bots · Superflat | **`1.805 / 9.184 ms`** | `4.10 / 31.80 ms` | **`334.4 MiB`** | **`32.79 MiB/s`** | -26.9% |
| 400 bots · Fixture view 6 | **`11.570 / 31.901 ms`** | `5.41 / 43.10 ms` | **`622.8 MiB`** | **`50.40 MiB/s`** | -4.5% |
| 800 bots · Fixture view 6 | **`16.068 / 35.888 ms`** | `18.48 / 826.12 ms` | **`1,049.4 MiB`** | **`80.35 MiB/s`** | -3.4% |
| 400 bots · Fixture view 10 | **`23.608 / 43.776 ms`** | `13.02 / 96.71 ms` | **`702.4 MiB`** | **`72.53 MiB/s`** | -7.5% |
| 800 bots · Fixture view 10 | **`32.342 / 59.203 ms`** | `48.43 / 1328.47 ms` | **`1,184.3 MiB`** | **`76.38 MiB/s`** | -2.2% |
| 1,000 bots · Fixture view 2 | **`9.383 / 31.383 ms`** | `19.00 / 1368.53 ms` | **`1,106.1 MiB`** | **`60.77 MiB/s`** | -10.5% |

`p99` improved in six of seven scenarios. The 100-bot row is `0.9 ms` p99 on a `0.6 ms` average
and is within run-to-run noise. The 1,000-bot walk timer `p99` fell from `226.3` to `194.2 ms`.
Join `p99` was worse on this busier window for the 1,000-bot and 800/view-10 runs, so no join
speedup is claimed. The `v1.1.1` sections below are the historical 13-scenario matrix and remain
the latest numbers for worldgen, storage and SLP.

### vs. Paper, Folia, Pumpkin & Vanilla 26.3

<p align="center">
  <img src="docs/perf/v1.1.1/bench-servers.png" alt="Ferrite 1.1.1 vs Paper 26.3, Folia 26.3, Pumpkin 0.2.2 and Vanilla 26.3: 100-bot join latency and peak memory" width="100%">
</p>

| Metric | **Ferrite 1.1.2** | Paper 26.3 | Folia 26.3 | Pumpkin 0.2.2 | Vanilla 26.3 | **Ferrite vs Paper / Folia** |
|---|---:|---:|---:|---:|---:|---:|
| 100-bot join `p50` | **`3.79 ms`** | 603 ms | 3,427 ms | 114 ms | 182 ms | **159× / 904× faster** |
| 100-bot peak `VmRSS` | **`130.1 MiB`** | 2,586 MiB | 2,527 MiB | 625 MiB | 2,095 MiB | **19.9× / 19.4× less RAM** |

> [!NOTE]
> The Ferrite column is the **2026-12-08 v1.1.2 core rerun**. The other four columns are the published
> **2026-12-01** external-harness snapshot, which is not bundled here; cold-boot and idle-memory
> figures were not part of the 1.1.2 run and are therefore not repeated; the Ferrite join is the
> 1.1.2 `3.79 ms p50` measurement.
> [5-way method & original table](docs/perf/2026-12-01/README.md).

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

### `v1.1.1` Detailed Benchmark

<p align="center">
  <img src="docs/perf/v1.1.1/bench-overview.png" alt="Ferrite v1.1.1 benchmark overview: 800 bots view 10 at 32.39 ms, 1,000 bots at 1,088.8 MiB RAM and 77.8 chunks/s worldgen" width="100%">
</p>

- **High-view runs stay under the 50 ms budget on average**: 800 bots at view 10 measure **`32.39 ms`** / `p99 60.51 ms`, 400 bots at view 10 **`23.50 / 47.31 ms`**, and 200 bots at view 16 **`17.01 / 36.89 ms`**. At view 6, 800 bots run **`17.25 / 37.15 ms`** and 400 bots **`11.76 / 33.41 ms`**.
- **1,000 bots at `9.82 ms` / `p99 35.07 ms`**: 1,000/1,000 walked, peak RSS **`1,088.8 MiB`**, received `65.08 MiB/s`.
- **Low-view latency**: 100 bots on superflat **`0.550 / 0.853 ms`** at `129.8 MiB`, 400 bots **`2.173 / 12.571 ms`** at `338.4 MiB`; 400 fixture view 2 **`4.712 / 16.645 ms`**.
- **Worldgen, storage & SLP**: 12-thread Overworld **`77.8 ch/s`** (`53.1` at 4T), Nether `187.5`, End `1,361.4`; Anvil 4-region parallel LZ4 `82.42 ms`; `.fworld` v3 LZ4 full save **`53.43 ms`** (cold `0.20`, decode `1.19`); `SharedFrame` fan-out **`70.83 → 0.40 ms`** (**`175.7×`**); status listener **`11,098.0 req/s`** pipelined / `8,420.2` sequential.
- **Against v1.1.0, this is not a consistent speedup**: 100-bot superflat fell `6.8%`, but 400-bot superflat rose `18.4%`, 800/view 10 rose `0.6%` average and `6.9%` `p99`, and 1,000-bot `p99` rose `20.0%`. The host load was not matched, so these are measurements, not an A/B win.

### Release Progression (`v0.5.0 → v1.0.0 → v1.0.5 → v1.0.6 → v1.0.9 → v1.1.1`)

Context for the current numbers. Every column is the published median for that release; the last column is the **2026-12-08 v1.1.1 rerun**.

<p align="center">
  <img src="docs/perf/v1.1.1/bench-version-delta.png" alt="Ferrite six-release progression v0.5.0 to v1.1.1: MSPT improvements" width="100%">
</p>

| Metric | `v0.5.0` | `v1.0.0` | `v1.0.5` | `v1.0.6` | `v1.0.9` | **`v1.1.1`** | Total (`v0.5.0 → v1.1.1`) |
|---|---:|---:|---:|---:|---:|---:|---:|
| **800-bot extreme · view 10** avg / `p99` | `58.50 / 105.59 ms` | `51.84 / 97.69 ms` | `47.62 / 79.24 ms` | `46.43 / 81.02 ms` | `32.30 / 61.50 ms` | **`32.389 / 60.508 ms`** | **▼ `-44.6%` / `-42.7%`** |
| **800-bot extreme · view 6** avg / `p99` | `22.15 / 57.39 ms` | `22.19 / 51.69 ms` | `16.87 / 40.60 ms` | `16.31 / 36.54 ms` | `16.34 / 32.79 ms` | **`17.250 / 37.154 ms`** | **▼ `-22.1%` / `-35.3%`** |
| **400-bot extreme · view 10** avg / `p99` | `38.48 / 76.29 ms` | `38.83 / 74.12 ms` | `35.13 / 63.19 ms` | `33.93 / 64.20 ms` | `23.52 / 45.01 ms` | **`23.502 / 47.306 ms`** | **▼ `-38.9%` / `-38.0%`** |
| **400-bot extreme · view 6** avg / `p99` | `14.21 / 42.18 ms` | `14.54 / 45.28 ms` | `11.35 / 32.28 ms` | `11.21 / 32.62 ms` | `11.36 / 31.84 ms` | **`11.760 / 33.412 ms`** | **▼ `-17.2%` / `-20.8%`** |
| **1,000-bot extreme · view 2** avg / RSS | `9.48 ms / 1,073 MiB` | `10.63 ms / 1,039 MiB` | `8.67 ms / 996 MiB` | `8.71 ms / 923 MiB` | `9.04 ms / 1,169 MiB` | **`9.818 ms / 1,088.8 MiB`** | **▲ `+3.6%`** / RSS `+16 MiB` |
| **100-bot superflat** avg / `p99` | `0.69 / 1.72 ms` | `0.66 / 1.65 ms` | `0.63 / 1.29 ms` | `0.51 / 0.76 ms` | `0.602 / 1.147 ms` | **`0.550 / 0.853 ms`** | **▼ `-20.3%` / `-50.4%`** |
| **Anvil 4-region parallel (LZ4)** | `55.60 ms` | `54.82 ms` | `40.83 ms` | `34.12 ms` | `64.99 ms` | **`82.42 ms`** | **▲ `+48.2%`** |

<p align="center">
  <img src="docs/perf/v1.1.1/bench-bots.png" alt="Ferrite v1.1.1 bot concurrency: average and p99 MSPT plus join latency across 100 to 1,000 bots" width="100%">
</p>

<p align="center">
  <img src="docs/perf/v1.1.1/bench-worldgen.png" alt="Ferrite v1.1.1 pure-Rust worldgen scaling to 12 threads and per-dimension throughput" width="100%">
</p>

<details>
<summary><b>Full v1.1.1 benchmark tables</b> — 13-scenario bot matrix, storage, network fan-out, microbenchmarks</summary>

<br>

| Load | World / view | Join `p50` / `p99` | Avg MSPT | MSPT `p99` | Peak RSS |
|---|---|---:|---:|---:|---:|
| 100 bots | superflat / 2 | `3.71 / 5.36 ms` | **`0.550 ms`** | **`0.853 ms`** | **`129.8 MiB`** |
| 400 bots | superflat / 2 | `4.08 / 32.22 ms` | **`2.173 ms`** | **`12.571 ms`** | **`338.4 MiB`** |
| 100 bots | fixture / 2 | `3.92 / 7.48 ms` | **`1.871 ms`** | **`9.280 ms`** | **`203.2 MiB`** |
| 400 bots | fixture / 2 | `4.30 / 31.00 ms` | **`4.712 ms`** | **`16.645 ms`** | **`486.4 MiB`** |
| 400 bots | fixture / 6 | `6.10 / 42.35 ms` | **`11.760 ms`** | **`33.412 ms`** | **`653.8 MiB`** |
| 800 bots | fixture / 6 | `21.95 / 1007.14 ms` | **`17.250 ms`** | **`37.154 ms`** | **`1,022.7 MiB`** |
| 400 bots | fixture / 10 | `9.14 / 76.34 ms` | **`23.502 ms`** | **`47.306 ms`** | **`702.0 MiB`** |
| 800 bots | fixture / 10 | `55.84 / 923.01 ms` | **`32.389 ms`** | **`60.508 ms`** | **`1,176.6 MiB`** |
| 200 bots | fixture / 16 | `11.22 / 54.60 ms` | **`17.013 ms`** | **`36.888 ms`** | **`537.0 MiB`** |
| 1,000 bots | fixture / 2 | `16.88 / 915.62 ms` | **`9.818 ms`** | **`35.068 ms`** | **`1,088.8 MiB`** |
| 400 bots | 1 ms join storm / 2 | `6.18 / 72.06 ms` | **`5.297 ms`** | **`20.792 ms`** | **`489.6 MiB`** |
| 800 bots | still / 6 | `6.95 / 41.25 ms` | **`9.306 ms`** | **`27.184 ms`** | **`624.1 MiB`** |
| 400 bots | forceload ×10 / 6 | `5.76 / 49.48 ms` | **`11.588 ms`** | **`33.436 ms`** | **`669.3 MiB`** |

| Subsystem / Microbenchmark | `v1.1.1` Result |
|---|---:|
| `.fworld` v3 LZ4 full save / incremental (4 ch) / cold load / decode | **`53.43 ms`** / `1.50 ms` / `0.20 ms` / `1.19 ms` |
| `.fworld` v3 Zlib full save / incremental (4 ch) / cold load / decode | `55.78 ms` / `2.08 ms` / `0.20 ms` / `2.37 ms` |
| Anvil 4-region parallel LZ4 / Zlib (64 ch) | **`82.42 ms`** / `78.71 ms` |
| 200-player chunk fan-out (`SharedFrame`) | `70.83 ms` → **`0.40 ms`** (**`175.7×`**) |
| Status listener, sequential / pipelined | `8,420.2` / **`11,098.0 req/s`** |
| `1,000×` heightmaps (6 kinds) / `50,000×` lazy DDA raycasts | `16.07 ms` (16.1 µs/chunk) / `2.12 ms` (42.4 ns/ray) |

<sub>Storage rows are single runs on a shared host; the Anvil parallel LZ4 value is slower than serial in this run and is not called a regression. Full report: [v1.1.1 report](docs/perf/v1.1.1/README.md) · prior releases: [v1.0.9](docs/perf/v1.0.9/README.md) · [v1.0.6](docs/perf/v1.0.6/README.md) · [v1.0.5](docs/perf/v1.0.5/README.md) · [v1.0.0](docs/perf/v1.0.0/README.md) · [v0.5.0](docs/perf/2026-12-06/README.md).</sub>

</details>

### Extreme load (`v1.1.1`)

Stressed up to **1,000 walking bots**, server view distances `2–16` (`BOTS_SERVER_VIEW`), an
**800-bot idle baseline**, and a 400-bot 1 ms-stagger join storm. All clients joined and completed
the 30-second walk. Full matrix and raw logs:
[**v1.1.1 extreme report**](docs/perf/v1.1.1/README.md).

<p align="center">
  <img src="docs/perf/v1.1.1/extreme-scaling.png" alt="Ferrite v1.1.1 extreme load: 200 to 1,000 walking bots at view 2 to 16" width="100%">
</p>

<p align="center">
  <img src="docs/perf/v1.1.1/extreme-views.png" alt="Ferrite v1.1.1 view-distance scaling (view 6 to 16)" width="100%">
</p>

<p align="center">
  <img src="docs/perf/v1.1.1/extreme-joins.png" alt="Ferrite v1.1.1 join storm and idle baseline at 100, 400, 800 and 1,000 bots" width="100%">
</p>

> [!TIP]
> **Tuning for high view distances:** with `network.send-queue-bytes = 16 MiB`, `800 bots · view 10`
> averages **`32.39 ms`** (`p99 60.51 ms`) and `400 bots · view 10` averages **`23.50 ms`**
> (`p99 47.31 ms`). `800 bots · view 6` averages **`17.25 ms`** (`p99 37.15 ms`), and
> `200 bots · view 16` averages **`17.01 ms`**. The 1,000-bot view-2 run averages **`9.82 ms`**.

<details>
<summary><b>v1.1.1 extreme-load run matrix</b> — 1,000 bots, view 6–16, join storm, idle, forceload</summary>

<br>

| Scenario | Avg / `p99` | Join `p50` / `p99` | Peak RSS | Outcome |
|---|---:|---:|---:|---|
| **200 bots · view 16** | **`17.013 / 36.888 ms`** | `11.22 / 54.60 ms` | **`537.0 MiB`** | 200/200 walked |
| **400 bots · view 6** | **`11.760 / 33.412 ms`** | `6.10 / 42.35 ms` | **`653.8 MiB`** | 400/400 walked |
| **800 bots · view 6** | **`17.250 / 37.154 ms`** | `21.95 / 1007.14 ms` | **`1,022.7 MiB`** | 800/800 walked |
| **400 bots · view 10** | **`23.502 / 47.306 ms`** | `9.14 / 76.34 ms` | **`702.0 MiB`** | 400/400 walked |
| **800 bots · view 10** | **`32.389 / 60.508 ms`** | `55.84 / 923.01 ms` | **`1,176.6 MiB`** | 800/800 walked |
| **1,000 bots · view 2** | **`9.818 / 35.068 ms`** | `16.88 / 915.62 ms` | **`1,088.8 MiB`** | 1000/1000 walked |
| **400 bots · 1 ms join storm** | **`5.297 / 20.792 ms`** | `6.18 / 72.06 ms` | **`489.6 MiB`** | 400/400 joined |
| **800 bots · still** | **`9.306 / 27.184 ms`** | `6.95 / 41.25 ms` | **`624.1 MiB`** | 800/800 idle |
| **400 bots · forceload ×10** | **`11.588 / 33.436 ms`** | `5.76 / 49.48 ms` | **`669.3 MiB`** | 400/400 walked |

<sub>Bots execute in-process on the same 12 vCPUs, so CPU and RSS include both server and clients. Each run performs a 30-second walk after the final join. The 800-bot view-10 join `p99` (`923 ms`) and 1,000-bot join `p99` (`916 ms`) are the tail of the staggered login burst, not tick time.</sub>

</details>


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
| **Console** | Full-window ANSI-stripped log viewer batched per animation frame (capped at 2,500 rows), floating telemetry bar (address, protocol, version, live TPS/MSPT), level filters (`ALL`/`WARN+`/`ERROR`), `Ctrl+F` search, quick command chips (`list`, `tps`, `mspt`, `save-all`, difficulty, time, weather, `plugins`, `help`), and `↑`/`↓` command history. |
| **Plugins** | Reads real jar metadata and icons, shows JVM/native runtime and loaded/failed state, hot-enables/disables through the JVM host, edits `config.yml`, and starts a manual Rust conversion with live queued/running/built status. |
| **Players** | Live health, food, XP, gamemode, dimension, position and 41-slot inventory; edits run the same commands as the console, and the panel preserves a field being typed while it refreshes. |
| **World pregen** | Exact chunk origin, chunk count and dimension, with live chunks/s, percent and ETA. Generated columns are flushed to the dimension's Anvil/FWorld storage every 256 chunks. |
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
| [`docs/perf/v1.1.2/README.md`](docs/perf/v1.1.2/README.md) | `v1.1.2` core matrix: seven bot scenarios, medians, delta vs 1.1.1 and tail-latency changes |
| [`docs/perf/v1.1.1/README.md`](docs/perf/v1.1.1/README.md) | `v1.1.1` release matrix: 13 bot scenarios, per-stage tick timing, worldgen, SLP and storage |
| [`docs/perf/v1.1.0/README.md`](docs/perf/v1.1.0/README.md) | `v1.1.0` release matrix: 100–1,000 bots, received throughput, worldgen and SLP (previous) |
| [`docs/perf/v1.0.9/README.md`](docs/perf/v1.0.9/README.md) · [`v1.0.9-extreme`](docs/perf/v1.0.9-extreme/README.md) | `v1.0.9` benchmark, 5-version progression & 1,000-bot extreme-load archive. |
| [`docs/perf/v1.0.6/README.md`](docs/perf/v1.0.6/README.md) · [`v1.0.6-extreme`](docs/perf/v1.0.6-extreme/README.md) | `v1.0.6` benchmark and extreme-load archive. |
| [`docs/perf/2026-12-07/README.md`](docs/perf/2026-12-07/README.md) | Locator-bar sharding A/B (400/800 bots, paired runs, raw logs) |
| [`docs/BACKLOG.md`](docs/BACKLOG.md) | Open work and milestone history |

---

## Legal

Ferrite does **not** distribute Mojang code or assets. Vanilla data is extracted locally from the
official server jar into `vanilla/` (gitignored). Minecraft is a trademark of Mojang Studios;
Ferrite is an unofficial project and is not affiliated with Mojang or Microsoft.

Licensed under **GPL-3.0-or-later** ([`LICENSE`](LICENSE)). Third-party attributions are listed in
[`NOTICE.md`](NOTICE.md).
