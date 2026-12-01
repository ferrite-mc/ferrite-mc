<div align="center">

# Ferrite `v1.0.0`

**A Pure-Rust Minecraft Java 26.3 Server with Folia-Style Regionized Multithreading**  
<sub>Eliminating the single-threaded tick bottleneck with a parallel native Rust core, worldgen, lighting pool, `.fworld` storage, and plugin host.</sub>

<p>
  <img src="https://img.shields.io/badge/Release-v1.0.0-ef4444?style=flat-square" alt="Release v1.0.0">
  <img src="https://img.shields.io/badge/Rust-Edition%202024-f97316?style=flat-square&logo=rust" alt="Rust Edition 2024">
  <img src="https://img.shields.io/badge/Minecraft-26.3%20(Protocol%20777)-22c55e?style=flat-square" alt="Minecraft 26.3">
  <img src="https://img.shields.io/badge/Worldgen-Pure%20Rust-ea580c?style=flat-square" alt="Pure Rust Worldgen">
  <img src="https://img.shields.io/badge/Storage-.fworld%20FWRD%20v3-f59e0b?style=flat-square" alt=".fworld Storage">
  <img src="https://img.shields.io/badge/License-GPL--3.0--or--later-3b82f6?style=flat-square" alt="GPL-3.0-or-later">
</p>

<p>
  <a href="#-v100-final-benchmarks">Benchmarks</a> ·
  <a href="#-vanilla-263-worldgen-oracle-parity">Worldgen Parity</a> ·
  <a href="#-core-architecture--features">Features</a> ·
  <a href="#-quick-start">Quick Start</a> ·
  <a href="#-implementation-status">Status</a> ·
  <a href="#-crates">Crates</a> ·
  <a href="docs/README.md">Docs</a> ·
  <a href="README.ko.md">한국어</a>
</p>

</div>

---

## ⚡ v1.0.0 Final Benchmarks

> Host: 12-vCPU Intel Xeon Platinum 8358 (`2.60GHz`), 62 GiB RAM, Linux, OpenJDK `25.0.5.1`, `rustc` Edition 2024 (`release`, `lto = "fat"`, `mimalloc`).

### 1) `v1.0.0` E2E Concurrency (`bots`, `view=10`, 30 s walk, `2026-12-01`)

| Workload / Bots | Joined / Walked | Avg MSPT (`p50` / `p99`) | RSS | Cache Hit | Throughput |
|---|---:|---:|---:|---:|---:|
| **`superflat` 400 Bots** | **400 / 400** | **`1.912 ms`** *(1.910 / 2.580 ms)* | **335.6 MiB** | **99.9%** | `32.52 MiB/s` |
| **`fixture` 400 Bots** | **400 / 400** | **`4.434 ms`** *(3.966 / 11.599 ms)* | **602.4 MiB** | **99.8%** | `36.45 MiB/s` |

- **800-bot scale (`2026-11-29`, `view=10`, `mimalloc`)**: `superflat` **`4.848 ms`** / `fixture` **`4.893 ms`** avg (800/800 joined). PGO release builds cut mean MSPT by an additional **`-12.4% ~ -13.1%`** ([details](docs/handoff/2026-11-29-current-state.md)).

### 2) `v1.0.0` Pure-Rust Worldgen & Engine Hotpaths (`2026-12-01`)

| Area | Workload | Measured Result |
|---|---|---|
| **Overworld Worldgen** *(full features + 20 structures)* | `1T → 4T → 12T` (256 chunks × 5) | `23.4/s → 86.1/s (91.8% eff.) →` **`125.0 chunks/s`** *(5.33×)* |
| **Nether Worldgen** *(full features)* | `1T → 4T → 12T` (128 chunks × 3) | `52.9/s → 154.5/s →` **`235.8 chunks/s`** *(4.24 ms/chunk)* |
| **End Worldgen** *(100% vanilla exact)* | `1T → 4T → 12T` (128 chunks × 3) | `369.5/s → 1,168.0/s →` **`1,518.0 chunks/s`** *(0.66 ms/chunk)* |
| **`.fworld` (`FWRD` v3 LZ4)** | 64-chunk full / incr / cold load | **`4.80 ms`** *(2.30× vs serial Anvil)* · incr **`1.50 ms`** · load **`0.18 ms`** |
| **Network Fan-out (`SharedFrame`)** | 200-player chunk broadcast (62 KiB) | `69.91 ms →` **`0.42 ms`** (**168.4× speedup**) |
| **Heightmap / Raycast** | 1,000 chunks / 50,000 DDA rays | **`20.5 µs/chunk`** · **`38.0 ns/ray`** |

### 3) 5-Way Server Comparison (`seed=0` Wild World, `view=8`, `2026-12-01`)

<p align="center">
  <img src="docs/perf/2026-12-01/detailed-comparison.svg" alt="Ferrite v1.0.0 vs Pumpkin, Folia, Paper, Vanilla 26.3 — Detailed Benchmark" width="100%">
</p>

| Metric | Ferrite `v1.0.0` (Rust) | Pumpkin 0.2.2 (Rust) | Folia 26.3 (Java) | Paper 26.3 (Java) | Vanilla 26.3 (Java) |
|---|---:|---:|---:|---:|---:|
| **Cold Boot Ready** | **`670.3 ms`** | `145.6 ms` | `12,758.2 ms` | `13,331.4 ms` | `9,106.0 ms` |
| **SLP `c=64` (2,000 reqs)** | **`6,376.7/s`** | `6,241.0/s` | `4,614.5/s` | `4,917.3/s` | `5,131.0/s` |
| **100-Bot Play Enter (`p50` / `p99`)** | **`45.53 / 61.85 ms`** | `113.98 / 219.90 ms` | `3,427.23 / 6,571.28 ms` | `602.62 / 2,526.74 ms` | `181.73 / 730.64 ms` |
| **100-Bot Peak `VmRSS`** | **`257.04 MB`** | `624.95 MB` | `2,526.85 MB` | `2,585.61 MB` | `2,095.33 MB` |

<sub>Detailed reports: [2026-12-01 v1.0.0 Comprehensive Benchmark](docs/perf/2026-12-01/README.md) · [2026-11-28 800-Bot Analysis](docs/perf/2026-11-28/800-bots.md) · [2026-11-25 Baseline](docs/perf/2026-11-25/README.md) · [2026-11-21 Lighting Pool](docs/perf/2026-11-21/lighting-bench.md)</sub>

---

## 🌍 Vanilla 26.3 Worldgen Oracle Parity (`2026-12-01`)

Block-by-block and biome-by-biome verification against a real seed-`777` vanilla `26.3` server oracle ([full report](docs/handoff/2026-12-01-worldgen-complete.md)).

| Dimension / Area | Verified Target | Vanilla | Ferrite | Exact Match |
|---|---|---:|---:|---:|
| **End (106 chunks)** | `end_stone`, `obsidian`, `iron_bars`, `bedrock` | 821,337 | 821,337 | **100.0000% (0 diffs)** |
| **Nether Biomes (225 chunks)** | 230,400 biome cells | 230,400 | 230,400 | **100.0000% (0 diffs)** |
| **Nether Blocks (49 chunks)** | `glowstone`, `quartz`, `gold`, `debris`, `blackstone` | 15,446 | 15,456 | **100.00% recall** |
| **Frozen Ocean (81 chunks)** | `snow`, `snow_block`, `ice`, `blue_ice`, `packed_ice` | 18,392 | 18,360 | **99.67% – 100.00%** |
| **Overworld Surface (15 chunks)** | 3,840 non-village columns | 3,840 | 3,840 | **99.974% (1 col diff)** |
| **Structures** | Jigsaw + all **20 non-Jigsaw** (15 NBT + 5 procedural) | — | **52/52** | **Complete** |

---

## ✨ Core Architecture & Features

- **🔀 Folia-Style Regionized Multithreading (`ferrite-region`)**  
  Splits active world areas into independent regions ticked in parallel with explicit ownership transfer across region splits, merges, entities, redstone, and portals.
- **💡 ScalableLux-Style Lighting Worker Pool (`ferrite-light`)**  
  `--lighting-pool` scales **5.23× on 8 workers** across full-height jobs with **0 mismatches** across `201,326,592` fixture block/kind checks.
- **💾 `.fworld` (`FWRD` v3) & Anvil Storage (`ferrite-world`)**  
  Default `.fworld` backend with per-chunk compressed records, parallel NBT encode/decode, and `xxh32` checksums, plus standard Anvil (`.mca`) and the `ferrite-convert` CLI (`anvil-to-fworld`, `fworld-to-anvil`, `snapshot`, `verify`, `recompress`).
- **🧩 Plugin Ecosystem: Paper/Spigot/Folia + C-ABI v2 Native (`ferrite-plugin-host`, `ferrite-dynamic-plugins`, `ferrite-plugin-convert`)**  
  - **Paper/Spigot/Folia `.jar` host**: **100% coverage** of non-NMS methods across all 10 core Bukkit/Paper API classes (`Player`, `World`, `Server`, `ItemMeta`, `Block`, `PlayerInventory`, `PluginManager`, `ConsoleCommandSender`, `PersistentDataContainer`, etc.).
  - **C-ABI v2 Native & Bytecode Converter**: `ferrite-plugin-convert auto-build` recognizes the full non-NMS Paper/Spigot/Bukkit API surface, handles up to 64 classes per `.jar`, resolves nested `config.yml` keys, routes multi-command `onCommand` handlers, and auto-transpiles **19 C-ABI v1/v2 hooks** (`onEnable`/`onDisable`, movement, damage, fire spread, tick, teleport, logging, block updates, etc.) into dependency-free Rust `cdylib`s (with automatic JVM-host fallback for complex plugins).
- **🎮 100% Vanilla 26.3 Registry Coverage (`ferrite-entity`, `ferrite-command`)**  
  **90/90** living mobs, **161/161** entities, **49/49** block entities, **43/43** enchantments, **40/40** status effects, **52/52** structures, and **94/94** vanilla command roots (`91/94` exact tree parity, [Command Status](docs/COMMANDS-STATUS.md)). `tools/wirecheck` passes `ok=200 bad=0` across all 90 mobs.

---

## 🚀 Quick Start

Requires **Rust stable**, **Python 3**, and **Java 25** (for the one-time local `vanilla/` data extraction). The Windows GUI also requires Microsoft Edge WebView2 Runtime.

```sh
source tools/env.sh                        # Linux / Git Bash (PowerShell: . .\tools\env.ps1)
python tools/fetch_vanilla.py              # extract vanilla 26.3 data locally (first run only)
cargo run --release -p ferrite-server -- --headless --storage fworld --lighting-pool
```

On first run, Ferrite writes `eula.txt` and exits. Read the [Minecraft EULA](https://aka.ms/MinecraftEULA), set `eula=true` if you agree, and start again. Launching `ferrite-server.exe` without `--headless` on Windows opens the **Tauri 2 GUI** ([Console & GUI Docs](docs/windows-console.md) · [Config Guide](docs/CONFIG.md)).

### Build · PGO · Verification

```sh
cargo test --workspace --release
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check

# PGO-optimized server build (Ubuntu / Windows)
bash tools/pgo-release.sh
# pwsh -File tools/pgo-release.ps1
```

---

## 📊 Implementation Status

| Area | Details |
|---|---|
| ✅ **Complete (bot, oracle & test verified)** | Protocol 26.3 (777), encryption, signed chat, Velocity/Bungee, region multithreading, `.fworld`/Anvil IO, parallel lighting pool, pure-Rust all-dimension worldgen (**52/52 structures**), **90/90 mobs · 161/161 entities · 49/49 block entities · 43/43 enchantments · 40/40 status effects**, redstone/pistons/hoppers/brewing/beacons, Nether & End dragon fight/gateways, all 94 command roots, 100% non-NMS core Paper/Bukkit API coverage, Ubuntu & Windows PGO release pipeline |
| ⛔ **Manual checks pending** | **Real Minecraft 26.3 client visual/UI verification** ([`docs/manual-checklist.md`](docs/manual-checklist.md)) and Windows Tauri GUI check |

All open work and history are tracked in [`docs/BACKLOG.md`](docs/BACKLOG.md).

---

## 📦 Crates

| Crate | Responsibility |
|---|---|
| `ferrite-protocol`, `ferrite-net` | Packet codecs (26.3/777), framing, encryption, compression/offload, rate limits |
| `ferrite-region` | Folia-style regionizer and region schedulers |
| `ferrite-world`, `ferrite-light`, `ferrite-worldgen`, `ferrite-nbt` | Chunks, `.fworld`/Anvil IO, ScalableLux lighting pool, pure-Rust worldgen, NBT |
| `ferrite-entity`, `ferrite-fluid`, `ferrite-inventory`, `ferrite-item`, `ferrite-recipe`, `ferrite-loot` | Entities/mobs, fluids, menus, items, recipes, loot |
| `ferrite-command`, `ferrite-admin`, `ferrite-profiler` | Command dispatcher, game rules/permissions, `/tps`, `/mspt`, `/profile` |
| `ferrite-plugin-host`, `ferrite-dynamic-plugins`, `ferrite-plugin-convert` | Paper/Spigot JVM host (`java/`), C-ABI v2 native loader, `.jar` bytecode converter |
| `ferrite-data`, `ferrite-text`, `ferrite-math`, `ferrite-config`, `ferrite-console` | Vanilla data tables, text components, math, config, console |
| `ferrite-server` | Binary: CLI/Tauri GUI, config, world loop wiring |

---

## ⚖️ Legal Notice & License

- This repository **does not distribute Mojang code or assets.** Vanilla data is extracted locally from the official server jar into `vanilla/` (gitignored). Minecraft is a trademark of Mojang Studios; Ferrite is unofficial and not affiliated with Mojang or Microsoft.
- **License**: **GPL-3.0-or-later** ([`LICENSE`](LICENSE)). Attributions are listed in [`NOTICE.md`](NOTICE.md).
