<div align="center">

<img src="docs/assets/ferrite-hero.svg" width="100%" alt="Ferrite — a Minecraft Java 26.3 server written in Rust">

<p>
  <a href="https://github.com/yxshadxw/ferrite-mc/releases"><img src="https://img.shields.io/badge/release-v1.2.2-e11d48?style=flat-square" alt="v1.2.2"></a>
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
| **`30.53 ms`** avg · **`56.44 ms`** p99 | **`9.20 ms`** avg · **`28.27 ms`** p99 · **`1,270.7 MiB`** peak RSS | **`113.4`** ch/s · **`19.4`** at 1T | **`195.2×`** SharedFrame |
| `15.68 ms` @ 800·v6 · **`12.22k/s`** SLP | **`193.0`** Nether · **`1,858`** End | **`52/52`** structures · **`94/94`** commands | `69.34 → 0.36 ms` fan-out |

</div>

---

## Highlights

| Pillar | What Ferrite does differently |
|---|---|
| **Folia-style region multithreading** | Active chunks belong to independent regions that own their entities, fluids, redstone, and block updates. Each region ticks on its own scheduler thread; cross-region movement, fluids, redstone, and portals use a handoff protocol instead of a global tick lock. |
| **Vanilla 26.3 as the executable spec** | Terrain, biomes, 52 structures, loot tables, recipes, item components, and block rules are driven by the official 26.3 data reports. Worldgen is verified block-by-block against a seed-`777` vanilla oracle. |
| **Pure-Rust engine & storage** | Protocol 777 codec, AES/CFB8 encryption, SIMD-batched worldgen with 2D cache pre-warming, ScalableLux-style parallel lighting (`--lighting-pool`), and `.fworld` v4 incremental zstd storage all run natively in one static binary. |
| **Dual-path plugin ecosystem** | Run Paper/Spigot/Folia `.jar` plugins via an embedded JVM host (**100%** non-NMS coverage across 10 core Bukkit/Paper API classes) **or** auto-transpile compatible plugins into dependency-free Rust C-ABI v2 native `cdylib`s with hot-reload. |
| **Operations & desktop UX built in** | Ships a frameless **Tauri 2 Windows app** (live dashboard, console, safe settings, 5 languages), Docker & `systemd` manifests, Velocity/BungeeCord forwarding, RCON (`25575`), Prometheus `/metrics` (`9100`), and `/profile` HTML flamegraphs. |

---

## Performance

> **v1.2.2 release benchmark:** 800 bots · view 10 at **`30.53 ms`** avg / **`56.44 ms`** p99
> (best of four), 800 view 6 at **`15.68 ms`** avg / **`31.57 ms`** p99, and world generation at
> **`113.4 chunks/s`** on 12 threads (`19.4` on one). `.fworld` zstd full save is **`45.68 ms`**
> for 64 chunks and SLP reaches **`12,218.7 req/s`** pipelined. The full 13-scenario matrix ran
> under host load `5.28–15.82`; see
> [`docs/perf/v1.2.2/README.md`](docs/perf/v1.2.2/README.md).

### `v1.2.2` Full Benchmark

Measured on the **`v1.2.2`** release tree (2026-12-09) on the same shared 12-vCPU Xeon 8358
(`--release`, `lto = "fat"`). Raw logs, all 13 scenarios, per-scenario `p99.9`, peak RSS and CPU:
[**v1.2.2 report**](docs/perf/v1.2.2/README.md).

<p align="center">
  <img src="docs/perf/v1.2.2/latency-tail.png" alt="Ferrite v1.2.2 average, p99 and p99.9 tick time for all 13 scenarios on a log scale" width="100%">
</p>

| Scenario | Avg / `p99` / `p99.9` | Join `p50` / `p99` | Peak RSS | CPU | Δ `p99` vs 1.2.1 |
|---|---:|---:|---:|---:|---:|
| 800 bots · Fixture view 10 | **`30.533 / 56.439 / 66.566 ms`** | `35.11 / 808.01 ms` | `1,207.4 MiB` | 681.4% | +4.7% |
| 1,000 bots · Fixture view 2 | **`9.196 / 28.265 / 39.728 ms`** | `16.65 / 674.87 ms` | `1,270.7 MiB` | 644.9% | -3.8% |
| 800 bots · Fixture view 6 | **`15.680 / 31.571 / 43.261 ms`** | `14.31 / 606.06 ms` | `1,131.5 MiB` | 661.9% | **-9.6%** |
| 400 bots · Fixture view 10 | **`22.131 / 44.651 / 54.133 ms`** | `9.49 / 54.58 ms` | `674.6 MiB` | 615.3% | -2.8% |
| 400 bots · Fixture view 6 | **`10.516 / 29.955 / 35.142 ms`** | `5.15 / 42.22 ms` | `609.6 MiB` | 450.0% | +8.1% |
| 200 bots · Fixture view 16 | **`17.426 / 35.623 / 43.524 ms`** | `11.35 / 71.78 ms` | `498.3 MiB` | 303.0% | -6.0% |
| 400 bots · 10 forceloaded chunks | **`11.032 / 30.888 / 36.981 ms`** | `5.49 / 41.89 ms` | `617.9 MiB` | 423.8% | -0.4% |
| 800 bots · standing still | **`9.380 / 24.279 / 28.594 ms`** | `6.16 / 35.78 ms` | `762.3 MiB` | 236.1% | -1.3% |
| 400 bots · 1 ms join storm | **`4.808 / 17.663 / 24.217 ms`** | `5.46 / 69.44 ms` | `442.4 MiB` | 378.0% | +0.8% |
| 400 bots · Fixture view 2 | **`4.614 / 15.688 / 19.524 ms`** | `4.15 / 25.35 ms` | `428.7 MiB` | 341.1% | +5.8% |
| 100 bots · Fixture view 2 | **`1.989 / 10.440 / 15.567 ms`** | `3.83 / 6.07 ms` | `182.1 MiB` | 45.6% | -5.3% |
| 400 bots · Superflat | **`2.078 / 11.102 / 24.430 ms`** | `4.22 / 40.77 ms` | `305.9 MiB` | 342.9% | +12.5% |
| 100 bots · Superflat | **`0.645 / 2.084 / 4.610 ms`** | `3.65 / 6.04 ms` | `130.4 MiB` | 36.3% | +45.0% |

<p align="center">
  <img src="docs/perf/v1.2.2/bench-version-delta.png" alt="Tick time across v0.5.0 through v1.2.2 for 800 bots view 10, 1,000 bots view 2 and 100 bots superflat" width="100%">
</p>

<sub>Release progression on the same shared host: 800/view 10 falls from 58.50 ms at v0.5.0 to 30.53 ms here. Each point is the published median; the full report has the per-scenario charts.</sub>

The 800-view-10 headline is **flat to about 5% slower** than 1.2.1: the best of four samples is
`30.53 / 56.44 ms` against `29.22 / 53.89 ms`, and the other three land at `31.01–31.03 ms` under
load `12.9–17.2` (1.2.1's extra samples were `30.4–30.6 ms` at `16.5–19.6`). This is not a
matched-load A/B. The clearest wins are 800/view 6 (`-7.3%` average, `-9.6%` `p99`) and the
1,000/view 2 join `p99` (`897.98 → 674.87 ms`). Peak RSS falls to `1,207.4 MiB` at 800/view 10
(from `1,418.1`). The 100-bot superflat `p99` (`1.44 → 2.08 ms`) is timer-resolution noise on a
`0.645 ms` average. Most rows are single runs; the full report carries the raw logs and all four
800-view-10 samples.

World generation was rerun with `worldgen_bench`: **`19.4 cps` on one thread, `68.1` on four and
`113.4` on twelve** (1.2.1: `15.5 / 51.8 / 81.7`), with `193.0 cps` in the Nether and `1,858.2`
in the End. Pre-generation measures `118.2 / 106.7 / 113.8 cps` for 512/1,024/2,048 chunks
(`1.86× / 1.49× / 1.41×` over the cached path). `.fworld` v4 zstd saves 64 chunks in `45.68 ms`
with a `1.78 ms` incremental flush, a `0.15 ms` cold load and a `502,795 B` blob.

### vs. Paper, Folia, Pumpkin & Vanilla 26.3

| Metric | **Ferrite 1.2.2** | Paper 26.3 | Folia 26.3 | Pumpkin 0.2.2 | Vanilla 26.3 | **Ferrite vs Paper / Folia** |
|---|---:|---:|---:|---:|---:|---:|
| 100-bot join `p50` | **`3.65 ms`** | 603 ms | 3,427 ms | 114 ms | 182 ms | **165× / 939× faster** |
| 100-bot peak `VmRSS` | **`130.4 MiB`** | 2,586 MiB | 2,527 MiB | 625 MiB | 2,095 MiB | **19.8× / 19.4× less RAM** |

> [!NOTE]
> The Ferrite column is the **2026-12-09 v1.2.2 matrix**. The other four columns are the published
> **2026-12-01** external-harness snapshot, which is not bundled here; cold-boot and idle-memory
> figures were not part of the 1.2.2 run and are therefore not repeated; the Ferrite join is the
> 1.2.2 `3.65 ms p50` measurement.
> [5-way method & original table](docs/perf/2026-12-01/README.md).

### Previous benchmarks

The 1.2.1 13-scenario matrix is archived at
[`docs/perf/v1.2.1/README.md`](docs/perf/v1.2.1/README.md); the 1.1.3 and 1.1.4 matrices are at
[`v1.1.3`](docs/perf/v1.1.3/README.md) and [`v1.1.4`](docs/perf/v1.1.4/README.md). The
[1.2.0 report](docs/perf/v1.2.0/README.md) remains the reference for the earlier microbenchmarks.
So no older row is presented as a current number.

## The Windows App

Ferrite compiles a native **Tauri 2 desktop window** (`1080×720` frameless shell) directly into
`ferrite-server.exe` on Windows. The UI communicates with Rust over 11 IPC commands while the game
loop runs on its own thread and Tokio runtime, so UI repaints or closing the console never stall a
tick. Since 1.1.3 the console scrolls inside the stage instead of pushing the command dock below
the fold, a webview reload recovers the live server phase and uptime, the dashboard chart backing
stores follow height-only resizes, and the benchmark app persists its theme and language, retries
partial uploads without duplicating records, and reaps its child process on Alt+F4.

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
  <img src="docs/assets/ui/ui-plugins-dark.png" alt="Ferrite Windows app plugins: JVM and native cards, hot on/off, Rust conversion status and config.yml editor" width="100%">
</p>
<p align="center">
  <img src="docs/assets/ui/ui-players-dark.png" alt="Ferrite Windows app players: live health, food, XP, gamemode and 41-slot inventory editor" width="100%">
</p>
<p align="center">
  <img src="docs/assets/ui/ui-world-dark.png" alt="Ferrite Windows app world pre-generation: exact chunk origin, count, dimension, rate, percent and ETA" width="100%">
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
  R --> W["ferrite-world<br/>chunks · .fworld v4 / Anvil"]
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
| **Storage & `ferrite-convert`** | Default **`.fworld` (`FWRD` v4)** packs per-chunk zstd records with `xxh32` checksums for atomic incremental flushes (`1.78 ms` / 4 chunks) and rolling snapshots. Full **Anvil (`.mca`)** compatibility plus `ferrite-convert` CLI (`anvil-to-fworld`, `fworld-to-anvil`, `snapshot`, `verify`, `recompress`). |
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
| `storage` / `compression` | `"fworld"` / `"auto"` | `"fworld"` (zstd/LZ4 + xxh32) or `"anvil"` (`.mca`) |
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
| [`docs/perf/v1.2.2/README.md`](docs/perf/v1.2.2/README.md) | `v1.2.2` full matrix: 13 bot scenarios, eight charts, tick stages, join/RSS/CPU, worldgen, pregen, storage, SLP and 1.2.1 deltas |
| [`docs/perf/v1.2.1/README.md`](docs/perf/v1.2.1/README.md) | `v1.2.1` release matrix (archive): 13 bot scenarios, worldgen A/B, p99.9/peak RSS/CPU and 1.2.0 deltas |
| [`docs/perf/v1.2.0/README.md`](docs/perf/v1.2.0/README.md) | `v1.2.0` full matrix: 13 bot scenarios, tick stages, worldgen, SLP, storage, p99.9/peak RSS/CPU/network and deltas |
| [`docs/perf/v1.1.3/README.md`](docs/perf/v1.1.3/README.md) | `v1.1.3` full matrix (archive): 13 bot scenarios, tick stages, worldgen, SLP, storage and deltas |
| [`docs/perf/v1.1.2/README.md`](docs/perf/v1.1.2/README.md) | `v1.1.2` full matrix: 13 bot scenarios, extreme load, worldgen, SLP, storage, p99.9/peak RSS/CPU/network and deltas |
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
