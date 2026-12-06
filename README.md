<div align="center">

<img src="docs/assets/ferrite-hero.svg" width="100%" alt="Ferrite — a Minecraft Java 26.3 server written in Rust">

<p>
  <a href="https://github.com/ferrite-mc/ferrite-mc/releases"><img src="https://img.shields.io/badge/release-v0.5.2-e11d48?style=flat-square" alt="v0.5.2"></a>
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
| **`4.66 ms`** avg MSPT | **`92.0 ch/s`** Overworld | **`90/90`** mobs · **`161/161`** entities | **`69 ms`** cold boot |
| `3.97 ms` join p50 · 400/400 walked | `202.8` Nether · **`1,632`** End | **`52/52`** structures · **`94/94`** commands | **`44 MB`** idle RSS · 1 binary |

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

Measured on `2140fbf6` (2026-12-06) on a shared 12-vCPU Xeon 8358. Every repository harness was
rerun; raw logs, methodology, and host caveats are in the
[**detailed benchmark report**](docs/perf/2026-12-06/README.md).

<p align="center">
  <img src="docs/perf/2026-12-06/bench-overview.png" alt="Ferrite benchmark overview: 4.66 ms average MSPT at 400 bots, 3.97 ms join p50, 92 chunks per second worldgen" width="100%">
</p>

- **400 concurrent bots**: fixture world averages **`4.661 ms`** MSPT (`p99 18.243 ms`, max `30.889 ms`); superflat averages **`2.166 ms`**. Join `p50` is **`3.974 ms`** with 400/400 clients completing a 30-second walk.
- **Pure-Rust worldgen**: **`92.0 chunks/s`** on 12 threads (**5.26×** single-thread) with full Overworld features and 20 structures, **`202.8 chunks/s`** in the Nether, and **`1,632 chunks/s`** in the End.
- **Storage & network fan-out**: `.fworld` v3 incremental flush of 4 dirty chunks takes **`1.28 ms`** (`0.23 ms` cold load); `SharedFrame` zero-copy broadcast cuts 200-player chunk fan-out from `68.33 ms` to **`0.36 ms`** (**189.8×**).

<p align="center">
  <img src="docs/perf/2026-12-06/bench-bots.png" alt="Ferrite bot concurrency: average and p99 MSPT plus join latency at 100 and 400 bots" width="100%">
</p>

<p align="center">
  <img src="docs/perf/2026-12-06/bench-worldgen.png" alt="Pure-Rust worldgen scaling to 12 threads and per-dimension throughput" width="100%">
</p>

<details>
<summary><b>Full benchmark tables</b> — bot concurrency, storage, network fan-out, microbenchmarks</summary>

<br>

| Load | World | Join `p50` / `p99` | Avg MSPT | MSPT `p99` | Peak RSS |
|---|---|---:|---:|---:|---:|
| 100 bots | superflat | `3.627 / 10.369 ms` | **`0.572 ms`** | `0.962 ms` | `146.8 MiB` |
| 100 bots | fixture | `3.520 / 9.695 ms` | **`1.898 ms`** | `10.580 ms` | `233.0 MiB` |
| 400 bots | superflat | `3.887 / 12.861 ms` | **`2.166 ms`** | `11.596 ms` | `288.8 MiB` |
| 400 bots | fixture | `3.974 / 11.986 ms` | **`4.661 ms`** | `18.243 ms` | `446.2 MiB` |

| Subsystem / Microbenchmark | Result |
|---|---:|
| `.fworld` v3 LZ4 full save / incremental (4 chunks) / cold load | `55.01 ms` / **`1.28 ms`** / **`0.23 ms`** |
| Anvil serial Zlib / LZ4 (64 chunks) | `66.05 ms` / `54.52 ms` |
| 200-player chunk fan-out (`SharedFrame`) | `68.33 ms` → **`0.36 ms`** (**189.8×**) |
| Lazy DDA raycast | **`40.1 ns/ray`** |
| Status listener, sequential / pipelined | `8,574.8` / **`10,909.6 req/s`** |

<sub>Shared host (1-minute load `6.4–9.7`); compare rows within the same run. Full tables, A* pathfinding, and palette microbenchmarks: [2026-12-06 report](docs/perf/2026-12-06/README.md).</sub>

</details>

### Extreme load

The same build was stressed up to **1,000 bots**, server view distances `2–16` (`BOTS_SERVER_VIEW`),
and a **595 joins/s** storm. Full methodology and raw logs:
[**extreme-load report**](docs/perf/2026-12-06-extreme/README.md).

<p align="center">
  <img src="docs/perf/2026-12-06-extreme/extreme-scaling.png" alt="Ferrite extreme load: average and p99 MSPT from 100 to 1,000 bots at view 2, with the 1,000-bot run at 9.48 ms average and 36.5 ms p99" width="100%">
</p>

<p align="center">
  <img src="docs/perf/2026-12-06-extreme/extreme-views.png" alt="Ferrite view-distance load: 800 bots at view 10 average 58.5 ms, and the 2 MiB queue drops 592 of 800 clients at view 6" width="100%">
</p>

<p align="center">
  <img src="docs/perf/2026-12-06-extreme/extreme-joins.png" alt="Ferrite join storms: 800 bots joining in 1.34 seconds and 1,000 bots in 5.96 seconds, all walking" width="100%">
</p>

> [!TIP]
> **Tuning for high view distances:** At `view 6` with 800 bots, the default `2 MiB` per-connection
> `send-queue-bytes` intentionally disconnects slow clients (`208/800` survive). Raising
> `network.send-queue-bytes` to `16–32 MiB` keeps `800/800` connected (`22.15 ms` avg MSPT at view 6).

<details>
<summary><b>Extreme-load run matrix</b> — 1,000 bots, view 6–16, join storm, idle</summary>

<br>

| Scenario | Avg / `p99` MSPT | Join `p50` / `p99` | Peak RSS | Outcome |
|---|---:|---:|---:|---|
| 1,000 bots · view 2 | **`9.48 / 36.53 ms`** | `13.2 / 895.8 ms` | `1,046 MiB` | 1,000/1,000 walked |
| 800 bots · view 10 | `58.50 / 105.55 ms` | `48.7 / 728.3 ms` | `1,088 MiB` | 486 ticks/30 s (16.2 TPS) |
| 400 bots · view 10 | `38.48 / 67.00 ms` | `7.2 / 72.3 ms` | `659 MiB` | 400/400 walked |
| 200 bots · view 16 | `27.66 / 47.98 ms` | `14.7 / 72.7 ms` | `511 MiB` | 200/200 walked |
| 800 bots · view 6 · 2 MiB queue | `8.18 / 26.29 ms` | `3.9 / 11.1 ms` | `349 MiB` | **208/800** survived (slow-client drop) |
| 800 bots · view 6 · 16 MiB queue | `22.15 / 57.39 ms` | `28.2 / 666.7 ms` | `966 MiB` | 800/800 walked |
| 800 bots · 1 ms join storm | `8.37 / 30.07 ms` | `22.4 / 549.0 ms` | `867 MiB` | 800/800 walked (595 joins/s) |
| 800 bots · idle | `4.95 / 21.77 ms` | `12.4 / 155.7 ms` | `578 MiB` | 800/800 joined |

<sub>Bots execute in-process on the same 12 vCPUs, so CPU and RSS include both server and clients. Each run performs a 30-second walk after the final join.</sub>

</details>

### Compared with other server software

<p align="center">
  <img src="docs/perf/2026-12-06/bench-servers.png" alt="Ferrite, Folia, Pumpkin, Paper and Vanilla 26.3 compared on cold boot, idle memory and 100-bot join latency" width="100%">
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
| [`docs/perf/2026-12-06/README.md`](docs/perf/2026-12-06/README.md) · [`2026-12-06-extreme`](docs/perf/2026-12-06-extreme/README.md) | Benchmark & 1,000-bot extreme-load reports |
| [`docs/BACKLOG.md`](docs/BACKLOG.md) | Open work and milestone history |

---

## Legal

Ferrite does **not** distribute Mojang code or assets. Vanilla data is extracted locally from the
official server jar into `vanilla/` (gitignored). Minecraft is a trademark of Mojang Studios;
Ferrite is an unofficial project and is not affiliated with Mojang or Microsoft.

Licensed under **GPL-3.0-or-later** ([`LICENSE`](LICENSE)). Third-party attributions are listed in
[`NOTICE.md`](NOTICE.md).
