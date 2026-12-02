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

### 1) `v1.0.0` E2E Concurrency (`bots`, 30 s walk, `2026-12-02`)

| Workload / Bots | Joined / Walked | Join `p50` / `p99` | Avg MSPT (`p50` / `p99`) | RSS | Cache Hit | Throughput |
|---|---:|---:|---:|---:|---:|---:|
| **`superflat` 100 Bots** | **100 / 100** | **56.3 / 62.2 ms** | **`0.551 ms`** *(0.517 / 0.890 ms)* | **154.0 MiB** | **98.6%** | `2.18 MiB/s` |
| **`fixture` 100 Bots** | **100 / 100** | **48.8 / 51.8 ms** | **`1.828 ms`** *(1.314 / 10.208 ms)* | **270.6 MiB** | **97.4%** | `3.47 MiB/s` |
| **`superflat` 400 Bots** | **400 / 400** | **65.1 / 1,106.0 ms** | **`1.460 ms`** *(1.423 / 2.118 ms)* | **307.6 MiB** | **99.8%** | `32.54 MiB/s` |
| **`fixture` 400 Bots** | **400 / 400** | **59.3 / 1,084.6 ms** | **`3.882 ms`** *(3.314 / 12.619 ms)* | **571.2 MiB** | **99.9%** | `36.46 MiB/s` |

- **800-bot scale (`2026-11-29`, `view=10`, `mimalloc`)**: `superflat` **`4.848 ms`** / `fixture` **`4.893 ms`** avg (800/800 joined). PGO release builds cut mean MSPT by an additional **`-12.4% ~ -13.1%`** ([details](docs/handoff/2026-11-29-current-state.md)).

### 2) Pure-Rust Worldgen & Engine Hotpaths (`2026-12-02`)

| Area | Workload | Measured Result |
|---|---|---|
| **Overworld Worldgen** *(full features + 20 structures)* | `1T → 4T → 12T` (256 chunks × 5) | `23.7/s → 81.7/s (86.3% eff.) →` **`123.3 chunks/s`** *(5.21×)* |
| **Nether Worldgen** *(full features)* | `1T → 4T → 12T` (128 chunks × 3) | `51.0/s → 143.9/s →` **`234.3 chunks/s`** *(4.27 ms/chunk)* |
| **End Worldgen** *(100% vanilla exact)* | `1T → 4T → 12T` (128 chunks × 3) | `301.3/s → 1,070.4/s →` **`1,695.6 chunks/s`** *(0.59 ms/chunk)* |
| **`.fworld` (`FWRD` v3 LZ4)** | 64 Rust-worldgen chunks (full / incr / load) | **`51.72 ms`** *(1.12× vs Anvil Zlib)* · incr **`1.17 ms`** · cold load **`0.19 ms`** |
| **Network Fan-out (`SharedFrame`)** | 200-player chunk broadcast (62 KiB) | `62.21 ms →` **`0.32 ms`** (**192.5× speedup**) |
| **Heightmap / Raycast** | 1,000 chunks / 50,000 DDA rays | **`17.6 µs/chunk`** · **`37.2 ns/ray`** |

### 3) 5-Way Server Comparison (`seed=0` Wild World, `view=8`, `2026-12-02`)

<p align="center">
  <img src="docs/perf/2026-12-01/detailed-comparison.png" alt="Ferrite vs Pumpkin, Folia, Paper, Vanilla 26.3 — Detailed Benchmark" width="100%">
</p>

| Metric | **Ferrite (Rust)** | **Folia 26.3** *(12-01)* | Pumpkin 0.2.2 *(11-25)* | Paper 26.3 *(11-25)* | Vanilla 26.3 *(11-25)* |
|---|---:|---:|---:|---:|---:|
| **Cold Boot Ready (3-run median)** | **`69.0 ms`** | `11,645.8 ms` | `145.6 ms` | `13,331.4 ms` | `9,106.0 ms` |
| **Idle `VmRSS`** | **`44.0 MB`** | `2,254.8 MB` | `65.6 MB` | `2,209.9 MB` | `1,735.9 MB` |
| **SLP `c=1` (1p)** | **`3,384.4/s`** *(p50 `0.204 ms`)* | `1,425.3/s` *(p50 `0.592 ms`)* | `3,492.1/s` | `976.5/s` | `1,139.6/s` |
| **SLP `c=32` (4p)** | **`14,854.8/s`** *(p50 `1.367 ms`)* | `8,643.2/s` *(p50 `2.574 ms`)* | — | — | — |
| **SLP `c=64` (4p / 1p)** | **`16,069.5/s`** *(1p `6,493/s`)* | `13,098.6/s` *(1p `5,531/s`)* | `6,241.0/s` | `4,917.3/s` | `5,131.0/s` |
| **100-Bot Play Enter (`p50` / `p99`)** | **`45.59 / 60.82 ms`** | `3,427.23 / 6,571.28 ms` | `113.98 / 219.90 ms` | `602.62 / 2,526.74 ms` | `181.73 / 730.64 ms` |
| **100-Bot Peak `VmRSS`** | **`142.8 MB`** | `2,526.85 MB` | `624.95 MB` | `2,585.61 MB` | `2,095.33 MB` |

<sub>Measured on the v1.0.0 release tree; the detailed 2026-12-02 report retains its original v1.2.0 label. Detailed reports: [2026-12-02 Comprehensive Benchmark](docs/perf/2026-12-01/README.md) · [2026-11-28 800-Bot Analysis](docs/perf/2026-11-28/800-bots.md) · [2026-11-25 Baseline](docs/perf/2026-11-25/README.md) · [2026-11-21 Lighting Pool](docs/perf/2026-11-21/lighting-bench.md)</sub>

---

## 🏆 Why Ferrite? (Strengths vs Pumpkin & Bukkit/Paper/Folia)

| Comparison | Ferrite Advantage |
|---|---|
| **vs Pumpkin (Rust)** | • **2.1× Faster Cold Boot**: **`69.0 ms`** vs `145.6 ms` (lazy `RuntimeRegistry` + parallel worldgen)<br>• **33% Lower Idle RAM & 4.4× Lower 100-Player RAM**: **`44.0 MB`** idle vs `65.6 MB`; **`142.8 MB`** @ 100 bots vs `625.0 MB` (`129.8 MB` @ 20 bots vs `225.3 MB`, `132.8 MB` @ 50 bots vs `405.2 MB`)<br>• **2.5× Faster 100-Player Join**: **`45.59 ms`** p50 vs `113.98 ms` (`p99 60.8 ms` vs `219.9 ms`)<br>• **Full Plugin Ecosystem**: Runs **Bukkit/Spigot/Paper/Folia `.jar` plugins** (100% non-NMS core API coverage) **plus** zero-JNI C-ABI v2 native plugins & bytecode auto-converter<br>• **Vanilla 26.3 Parity + Folia Regions**: **52/52** vanilla structures, **90/90** living mobs, **94/94** command roots, ScalableLux `--lighting-pool`, and Folia-style regionized multithreading |
| **vs Bukkit / Paper / Folia (Java)** | • **168×–193× Faster Boot**: **`69.0 ms`** vs `11.6–13.3 s`<br>• **17.7×–51.2× Lower Memory**: **`44.0 MB`** idle / **`142.8 MB`** @ 100 players vs `2.2–2.6 GB` (no JVM heap bloat or GC pauses)<br>• **13×–75× Faster 100-Player Join**: **`45.59 ms`** vs `602.6 ms` (Paper) / `3,427.2 ms` (Folia)<br>• **Drop-in Storage & Plugin Compatibility**: `.fworld` v3 storage (`1.17 ms` incremental flush, `0.19 ms` cold load) + `100%` non-NMS Paper/Bukkit API support + **39** wired Bukkit/Paper events |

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
