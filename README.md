<div align="center">

<img src="docs/assets/ferrite-hero.svg" width="100%" alt="Ferrite — a Minecraft Java 26.3 server written in Rust">

<p>
  <a href="https://github.com/ferrite-mc/ferrite-mc/releases"><img src="https://img.shields.io/badge/release-v1.0.0-e11d48?style=flat-square" alt="v1.0.0"></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/Rust-Edition%202024-3f3f46?style=flat-square&logo=rust&logoColor=white" alt="Rust Edition 2024"></a>
  <a href="https://minecraft.net"><img src="https://img.shields.io/badge/Minecraft-26.3%20%C2%B7%20Proto%20777-3f3f46?style=flat-square" alt="Minecraft 26.3, protocol 777"></a>
  <a href="#workspace-27-crates"><img src="https://img.shields.io/badge/workspace-27%20crates-3f3f46?style=flat-square" alt="27 workspace crates"></a>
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
  <a href="#workspace-27-crates">Crates</a> ·
  <a href="docs/README.md">Docs</a> ·
  <a href="README.ko.md">한국어</a>
</p>

</div>

> [!NOTE]
> **Ferrite** is an unofficial **Minecraft Java 26.3 (protocol 777)** server written from scratch in
> Rust. It partitions the world into independent regions that tick in parallel (Folia-style), while
> reproducing vanilla behavior directly from data extracted out of the official 26.3 server jar.

<div align="center">

| Tick Speed (400 bots) | Worldgen (12 threads) | Vanilla 26.3 Coverage | Footprint (Cold / Idle) |
| :---: | :---: | :---: | :---: |
| **`4.67 ms`** avg MSPT | **`92.2 ch/s`** Overworld | **`90/90`** mobs · **`161/161`** entities | **`69 ms`** cold boot |
| `2.07 ms` superflat · `12.0k/s` SLP | `197.7` Nether · **`1,563`** End | **`52/52`** structures · **`94/94`** commands | **`44 MB`** idle RSS · 1 binary |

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

Measured on **`v1.0.0`** (`bcadb2e5`, 2026-12-06) on a shared 12-vCPU Xeon 8358 (`--release`,
`lto = "fat"`). Raw logs, machine-readable `metrics.json`, and methodology live in the
[**v1.0.0 benchmark report**](docs/perf/v1.0.0/README.md).

<p align="center">
  <img src="docs/perf/v1.0.0/bench-overview.png" alt="Ferrite v1.0.0 benchmark overview: 4.67 ms avg MSPT at 400 bots, 92.2 ch/s worldgen, 12.05k/s status listener, 0.53 ms 200-player fan-out" width="100%">
</p>

- **400 concurrent bots**: fixture world averages **`4.674 ms`** MSPT (`p99 18.351 ms`); superflat averages **`2.072 ms`** (`p99 9.645 ms`, **▼ `-16.8%`** vs `v0.5.0`). All 400/400 clients completed the 30-second walk.
- **Pure-Rust worldgen**: **`92.2 chunks/s`** at 12 threads (`100.2 ch/s` on 48-chunk burst) and **`64.2 chunks/s`** at 4 threads (**▲ `+12.2%`** vs `v0.5.0`) with full Overworld features and 20+ structures, **`197.7 ch/s`** in the Nether, and **`1,562.7 ch/s`** in the End.
- **Storage, fan-out & status listener**: `.fworld` v3 LZ4 incremental flush takes **`1.53 ms`** (`0.24 ms` cold load; Zlib full save **`38.35 ms`**, **▼ `-34.7%`**); `SharedFrame` cuts 200-player chunk fan-out from `86.87 ms` to **`0.53 ms`** (**163.2×**); pipelined SLP reaches **`12,045.9 req/s`** (**▲ `+10.4%`**).

### Version-by-Version Performance (`v0.5.0 → v1.0.0`)

<p align="center">
  <img src="docs/perf/v1.0.0/bench-version-delta.png" alt="Ferrite version progression v0.5.0 to v1.0.0: throughput and latency improvements" width="100%">
</p>

| Metric | `v0.5.0` (`2140fbf6`) | **`v1.0.0`** (`bcadb2e5`) | Change |
|---|---:|---:|---:|
| Overworld worldgen (4T, 256 ch × 5) | `57.2 ch/s` | **`64.2 ch/s`** | **▲ `+12.2%`** |
| Status listener — pipelined / sequential | `10,910 / 8,575 req/s` | **`12,046 / 9,348 req/s`** | **▲ `+10.4%` / `+9.0%`** |
| 400-bot superflat avg / `p99` MSPT | `2.166 / 11.596 ms` | **`2.072 / 9.645 ms`** | **▼ `-4.3%` / `-16.8%`** |
| 800-bot extreme view 2 avg / `p99` MSPT | `9.29 / 31.75 ms` | **`7.71 / 25.35 ms`** | **▼ `-16.9%` / `-20.2%`** |
| 800-bot extreme view 10 avg / `p99` MSPT | `58.50 / 105.55 ms` | **`51.84 / 92.66 ms`** | **▼ `-11.4%` / `-12.2%`** |
| 200-bot extreme view 16 avg MSPT / RSS | `27.66 ms / 511 MiB` | **`25.36 ms / 447 MiB`** | **▼ `-8.3%` / `-12.5%`** |
| 100-bot fixture peak RSS | `233.0 MiB` | **`201.7 MiB`** | **▼ `-13.4%`** |
| `.fworld` v3 Zlib full save (64 ch) | `58.71 ms` | **`38.35 ms`** | **▼ `-34.7%`** |

<p align="center">
  <img src="docs/perf/v1.0.0/bench-bots.png" alt="Ferrite v1.0.0 bot concurrency: average and p99 MSPT plus join latency at 100 and 400 bots" width="100%">
</p>

<p align="center">
  <img src="docs/perf/v1.0.0/bench-worldgen.png" alt="Ferrite v1.0.0 pure-Rust worldgen scaling to 12 threads and per-dimension throughput" width="100%">
</p>

<details>
<summary><b>Full v1.0.0 benchmark tables</b> — bot concurrency, storage, network fan-out, microbenchmarks</summary>

<br>

| Load | World | Join `p50` / `p99` | Avg MSPT | MSPT `p99` | Peak RSS |
|---|---|---:|---:|---:|---:|
| 100 bots | superflat | `3.783 / 10.223 ms` | **`0.732 ms`** | `2.879 ms` | `131.2 MiB` |
| 100 bots | fixture | `3.957 / 9.615 ms` | **`2.117 ms`** | `10.637 ms` | `201.7 MiB` |
| 400 bots | superflat | `4.163 / 30.004 ms` | **`2.072 ms`** | `9.645 ms` | `283.6 MiB` |
| 400 bots | fixture | `4.470 / 35.728 ms` | **`4.674 ms`** | `18.351 ms` | `444.3 MiB` |

| Subsystem / Microbenchmark | `v1.0.0` Result |
|---|---:|
| `.fworld` v3 LZ4 full save / incremental (4 ch) / cold load | `66.53 ms` / **`1.53 ms`** / **`0.24 ms`** |
| `.fworld` v3 Zlib full save / incremental (4 ch) / cold load | **`38.35 ms`** / `2.45 ms` / **`0.18 ms`** |
| Anvil 4-region parallel LZ4 / Zlib (64 ch) | `54.83 ms` / `62.05 ms` |
| 200-player chunk fan-out (`SharedFrame`) | `86.87 ms` → **`0.53 ms`** (**163.2×**) |
| Lazy DDA raycast | **`53.9 ns/ray`** |
| Status listener, sequential / pipelined | `9,347.8` / **`12,045.9 req/s`** |

<sub>Shared host (1-minute load `5.11–7.97`). Full report: [v1.0.0 report](docs/perf/v1.0.0/README.md) · previous baseline: [v0.5.0 report](docs/perf/2026-12-06/README.md).</sub>

</details>

### Extreme load (`v1.0.0`)

Stressed up to **1,000 walking bots**, server view distances `2–16` (`BOTS_SERVER_VIEW`), and a
1 ms-stagger **800-bot join storm**. Full matrix and raw logs:
[**v1.0.0 extreme-load report**](docs/perf/v1.0.0-extreme/README.md).

<p align="center">
  <img src="docs/perf/v1.0.0-extreme/extreme-scaling.png" alt="Ferrite v1.0.0 extreme load: scaling from 100 to 1,000 walking bots at view 2" width="100%">
</p>

<p align="center">
  <img src="docs/perf/v1.0.0-extreme/extreme-views.png" alt="Ferrite v1.0.0 view-distance scaling (view 2 to 16) and send-queue-bytes slow-client protection" width="100%">
</p>

<p align="center">
  <img src="docs/perf/v1.0.0-extreme/extreme-joins.png" alt="Ferrite v1.0.0 join storm and idle baseline at 800 and 1,000 bots" width="100%">
</p>

> [!TIP]
> **Tuning for high view distances:** At `view 6` with 800 bots, the default `2 MiB` per-connection
> `send-queue-bytes` intentionally disconnects slow clients (`185/800` survive). Raising
> `network.send-queue-bytes` to `16–32 MiB` keeps `800/800` connected (`22.19 ms` avg MSPT,
> `p99 51.69 ms` — **▼ `-9.9%`** vs `v0.5.0`).

<details>
<summary><b>Extreme-load run matrix (<code>v1.0.0</code> vs <code>v0.5.0</code>)</b> — 1,000 bots, view 6–16, join storm, idle</summary>

<br>

| Scenario | `v1.0.0` Avg / `p99` MSPT | vs `v0.5.0` Avg | Join `p50` / `p99` | Peak RSS | Outcome |
|---|---:|---:|---:|---:|---|
| 800 bots · view 2 | **`7.71 / 25.35 ms`** | **▼ `-16.9%`** | `9.3 / 840.9 ms` | `917 MiB` | 800/800 walked |
| 1,000 bots · view 2 | `10.63 / 39.19 ms` | ▲ `+12.1%` | `15.2 / 1,032 ms` | `1,052 MiB` | 1,000/1,000 walked |
| 800 bots · view 10 | **`51.84 / 92.66 ms`** | **▼ `-11.4%`** | `45.4 / 1,280 ms` | `1,108 MiB` | 538 ticks/30 s (**17.9 TPS**) |
| 400 bots · view 10 | `38.83 / 71.15 ms` | ▲ `+0.9%` | `9.5 / 114.8 ms` | `653 MiB` | 400/400 walked |
| 200 bots · view 16 | **`25.36 / 43.67 ms`** | **▼ `-8.3%`** | **`6.2 / 24.1 ms`** | **`447 MiB`** | 200/200 walked |
| 800 bots · view 6 · 2 MiB queue | `8.37 / 25.83 ms` | ▲ `+2.4%` | `4.0 / 11.5 ms` | `338 MiB` | **185/800** survived (slow-client drop) |
| 800 bots · view 6 · 16 MiB queue | `22.19 / 51.69 ms` | ▲ `+0.2%` (`p99 -9.9%`) | `23.9 / 908.2 ms` | `942 MiB` | 800/800 walked |
| 800 bots · 1 ms join storm | `8.82 / 30.13 ms` | ▲ `+5.4%` | `25.0 / 524.9 ms` | `815 MiB` | 800/800 walked |
| 800 bots · idle | **`4.49 / 20.71 ms`** | **▼ `-9.3%`** | `13.0 / 193.0 ms` | `561 MiB` | 800/800 joined |

<sub>Bots execute in-process on the same 12 vCPUs, so CPU and RSS include both server and clients. Each run performs a 30-second walk after the final join.</sub>

</details>

### Compared with other server software

<p align="center">
  <img src="docs/perf/v1.0.0/bench-servers.png" alt="Ferrite, Folia, Pumpkin, Paper and Vanilla 26.3 compared on cold boot, idle memory and 100-bot join latency" width="100%">
</p>

| Metric | **Ferrite** | Folia 26.3 | Pumpkin 0.2.2 | Paper 26.3 | Vanilla 26.3 |
|---|---:|---:|---:|---:|---:|
| Cold boot to ready | **`69 ms`** | 11,646 ms | 146 ms | 13,331 ms | 9,106 ms |
| Idle `VmRSS` | **`44 MB`** | 2,255 MB | 66 MB | 2,210 MB | 1,736 MB |
| 100-bot join `p50` | **`45.6 ms`** | 3,427 ms | 114 ms | 603 ms | 182 ms |
| 100-bot peak `VmRSS` | **`143 MB`** | 2,527 MB | 625 MB | 2,586 MB | 2,095 MB |
| Status listener, `c=64` (1 proc) | **`6,493 req/s`** | 5,531 | 6,241 | 4,917 | 5,131 |

> [!NOTE]
> The 5-way comparison is a historical **2026-12-01** snapshot using an external harness not bundled
> in this repository (so the Ferrite column reflects that earlier build, where Pumpkin beat Ferrite
> on 20-bot join `28.6` vs `53.1 ms`). Ferrite's join path was reworked afterwards (`3.97 ms p50` at
> 400 bots above). [Full table & method](docs/perf/2026-12-01/README.md).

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
- **Python 3** + **Java 25** (one-time local extraction of vanilla 26.3 data into `vanilla/`)
- **WebView2** (Windows GUI only; not required for `--headless` or Linux)

### Run from source

```sh
source tools/env.sh                          # Linux / Git Bash  (PowerShell: . .\tools\env.ps1)
python tools/fetch_vanilla.py                # extract 26.3 data locally (first run only)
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

## Workspace (27 Crates)

| Layer | Crates | Responsibility |
|---|---|---|
| **Protocol & Network** | `ferrite-protocol`, `ferrite-net`, `ferrite-text` | 26.3/777 packet codecs, framing, CFB8 encryption, `SharedFrame`, writer offload, rate limits, rich text components |
| **Region Core** | `ferrite-region`, `ferrite-math` | Folia-style regionizer, parallel region schedulers, AABB/vector/raycast math |
| **World & Generation** | `ferrite-world`, `ferrite-worldgen`, `ferrite-light`, `ferrite-nbt`, `ferrite-data` | Chunks, `.fworld`/Anvil IO, SIMD density/biomes/structures, parallel lighting pool, NBT/SNBT, vanilla 26.3 tables |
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
| [`docs/perf/v1.0.0/README.md`](docs/perf/v1.0.0/README.md) · [`v1.0.0-extreme`](docs/perf/v1.0.0-extreme/README.md) | `v1.0.0` benchmark, version progression & 1,000-bot extreme-load reports |
| [`docs/BACKLOG.md`](docs/BACKLOG.md) | Open work and milestone history |

---

## Legal

Ferrite does **not** distribute Mojang code or assets. Vanilla data is extracted locally from the
official server jar into `vanilla/` (gitignored). Minecraft is a trademark of Mojang Studios;
Ferrite is an unofficial project and is not affiliated with Mojang or Microsoft.

Licensed under **GPL-3.0-or-later** ([`LICENSE`](LICENSE)). Third-party attributions are listed in
[`NOTICE.md`](NOTICE.md).
