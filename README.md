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

> Host: 12-vCPU Intel Xeon Platinum 8358 (`2.60 GHz`), 62 GiB RAM, Linux, OpenJDK `25.0.5.1`,
> `rustc` Edition 2024 (`release`, `lto = "fat"`, `mimalloc`). Every number below is measured.
> Full reports: [comprehensive benchmark](docs/perf/2026-12-01/README.md) ·
> [800-bot analysis](docs/perf/2026-11-28/800-bots.md).

### 1) Bot concurrency (`bots`, 30 s walk, `2026-12-02`)

<p align="center">
  <img src="docs/perf/2026-12-01/bench-bots.png" alt="Ferrite bot concurrency: join p50, average MSPT and peak RSS" width="100%">
</p>

All runs joined and walked to the deadline (100/100, 400/400, 800/800) with a **97.4–99.9%**
cache hit rate.

| Bots | World | Join `p50` | Avg MSPT | Peak RSS |
|---:|---|---:|---:|---:|
| 100 | superflat | 56.3 ms | **0.551 ms** | 154.0 MiB |
| 100 | fixture | 48.8 ms | **1.828 ms** | 270.6 MiB |
| 400 | superflat | 65.1 ms | **1.460 ms** | 307.6 MiB |
| 400 | fixture | 59.3 ms | **3.882 ms** | 571.2 MiB |
| 800 | superflat | — | **4.848 ms** | — |
| 800 | fixture | — | **4.893 ms** | — |

### 2) Worldgen (`2026-12-02`)

<p align="center">
  <img src="docs/perf/2026-12-01/bench-worldgen.png" alt="Ferrite worldgen thread scaling and 12-thread throughput" width="100%">
</p>

Pure-Rust generation with the full 26.3 feature set and 20 structures: the Overworld goes from
**23.7 to 123.3 chunks/s** between 1 and 12 threads (5.21×), with **234.3 chunks/s** in the
Nether and **1,695.6 chunks/s** in the End at 12 threads.

### 3) Five-way server comparison (`seed=0` Wild world, `view=8`, `2026-12-02`)

<p align="center">
  <img src="docs/perf/2026-12-01/bench-servers.png" alt="Ferrite vs Folia, Pumpkin, Paper and Vanilla 26.3: boot, memory, join and SLP throughput" width="100%">
</p>

Ferrite is the red bar in every panel: cold boot **69.0 ms**, idle **44.0 MB**, 100-bot join
`p50` **45.59 ms**, SLP `c=64` **16,069.5 req/s**, and 100-bot peak RSS **142.8 MB**.

<sub>Measured on the v1.0.0 release tree; the detailed 2026-12-02 report keeps its original
v1.2.0 label. Storage and hot-path measurements live in the
[release notes](docs/release-notes-v1.0.md). Detailed reports:
[2026-12-02 comprehensive benchmark](docs/perf/2026-12-01/README.md) ·
[2026-11-28 800-bot analysis](docs/perf/2026-11-28/800-bots.md) ·
[2026-11-25 baseline](docs/perf/2026-11-25/README.md) ·
[2026-11-21 lighting pool](docs/perf/2026-11-21/lighting-bench.md)</sub>

### 4) 1.0.0 join & status pipeline fixes (`2026-12-02`)

<p align="center">
  <img src="docs/perf/2026-12-01/bench-fixes.png" alt="Ferrite 20-bot join p50 before and after, and pipelined SLP throughput" width="100%">
</p>

The repo harness measures 20-bot join `p50` at **4.27 ms**, down from **44.26 ms**, with
`p99` at 21.13 ms (from 45.11 ms). Pipelined SLP `c=1` reaches **11,857.7 req/s**, up from
**9,887.1** (**+19.9%**). Pumpkin's 20-bot join `p50` is 28.62 ms in the five-way table;
the harnesses differ, so treat it as a reference point rather than a controlled A/B.
Methodology and optimization notes are in the [release notes](docs/release-notes-v1.0.md).

---

## 🌍 Vanilla 26.3 Worldgen Oracle Parity (`2026-12-01`)

Block-by-block and biome-by-biome verification against a real seed-`777` vanilla `26.3` server
oracle ([full report](docs/handoff/2026-12-01-worldgen-complete.md)).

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
  Splits active world areas into independent regions ticked in parallel, with explicit ownership
  transfer across region splits, merges, entities, redstone, and portals.
- **💡 ScalableLux-Style Lighting Worker Pool (`ferrite-light`)**  
  `--lighting-pool` runs full-height lighting jobs across worker-local engines in a deterministic
  chunk order and validates the results against the fixture world.
- **💾 `.fworld` (`FWRD` v3) & Anvil Storage (`ferrite-world`)**  
  Default `.fworld` backend with per-chunk compressed records, parallel NBT encode/decode, and
  `xxh32` checksums, plus standard Anvil (`.mca`) and the `ferrite-convert` CLI
  (`anvil-to-fworld`, `fworld-to-anvil`, `snapshot`, `verify`, `recompress`).
- **🧩 Plugin Ecosystem: Paper/Spigot/Folia + C-ABI v2 Native (`ferrite-plugin-host`, `ferrite-dynamic-plugins`, `ferrite-plugin-convert`)**  
  - **Paper/Spigot/Folia `.jar` host**: **100% coverage** of non-NMS methods across all 10 core
    Bukkit/Paper API classes (`Player`, `World`, `Server`, `ItemMeta`, `Block`, `PlayerInventory`,
    `PluginManager`, `ConsoleCommandSender`, `PersistentDataContainer`, etc.).
  - **C-ABI v2 native & bytecode converter**: `ferrite-plugin-convert auto-build` recognizes the
    full non-NMS Paper/Spigot/Bukkit API surface, handles up to 64 classes per `.jar`, resolves
    nested `config.yml` keys, routes multi-command `onCommand` handlers, and auto-transpiles
    **19 C-ABI v1/v2 hooks** (`onEnable`/`onDisable`, movement, damage, fire spread, tick,
    teleport, logging, block updates, etc.) into dependency-free Rust `cdylib`s (with automatic
    JVM-host fallback for complex plugins).
- **🎮 100% Vanilla 26.3 Registry Coverage (`ferrite-entity`, `ferrite-command`)**  
  **90/90** living mobs, **161/161** entities, **49/49** block entities, **43/43** enchantments,
  **40/40** status effects, **52/52** structures, and **94/94** vanilla command roots
  (`91/94` exact tree parity, [Command Status](docs/COMMANDS-STATUS.md)).
  `tools/wirecheck` passes `ok=200 bad=0` across all 90 mobs.

---

## 🚀 Quick Start

Requires **Rust stable**, **Python 3**, and **Java 25** (for the one-time local `vanilla/` data
extraction). The Windows GUI also requires Microsoft Edge WebView2 Runtime.

```sh
source tools/env.sh                        # Linux / Git Bash (PowerShell: . .\tools\env.ps1)
python tools/fetch_vanilla.py              # extract vanilla 26.3 data locally (first run only)
cargo run --release -p ferrite-server -- --headless --storage fworld --lighting-pool
```

On first run, Ferrite writes `eula.txt` and exits. Read the
[Minecraft EULA](https://aka.ms/MinecraftEULA), set `eula=true` if you agree, and start again.
Launching `ferrite-server.exe` without `--headless` on Windows opens the **Tauri 2 GUI**
([Console & GUI Docs](docs/windows-console.md) · [Config Guide](docs/CONFIG.md)).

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
| `ferrite-plugin-host`, `ferrite-dynamic-plugins`, `ferrite-plugin-convert` | Paper/Spigot JVM host (`java/`), C-ABI v2 native plugin loader, `.jar` bytecode converter |
| `ferrite-data`, `ferrite-text`, `ferrite-math`, `ferrite-config`, `ferrite-console` | Vanilla data tables, text components, math, config, console |
| `ferrite-server` | Binary: CLI/Tauri GUI, config, world loop wiring |

---

## ⚖️ Legal Notice & License

- This repository **does not distribute Mojang code or assets.** Vanilla data is extracted locally
  from the official server jar into `vanilla/` (gitignored). Minecraft is a trademark of Mojang
  Studios; Ferrite is unofficial and not affiliated with Mojang or Microsoft.
- **License**: **GPL-3.0-or-later** ([`LICENSE`](LICENSE)). Attributions are listed in
  [`NOTICE.md`](NOTICE.md).
