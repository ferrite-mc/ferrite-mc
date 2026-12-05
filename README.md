<div align="center">

# Ferrite `v2.0.0`

**A Pure-Rust Minecraft Java 26.3 Server with Folia-Style Regionized Multithreading**  
<sub>Eliminating the single-threaded tick bottleneck with a parallel native Rust core, worldgen, lighting pool, `.fworld` storage, and plugin host.</sub>

<p>
  <img src="https://img.shields.io/badge/Release-v2.0.0-ef4444?style=flat-square" alt="Release v2.0.0">
  <img src="https://img.shields.io/badge/Rust-Edition%202024-f97316?style=flat-square&logo=rust" alt="Rust Edition 2024">
  <img src="https://img.shields.io/badge/Minecraft-26.3%20(Protocol%20777)-22c55e?style=flat-square" alt="Minecraft 26.3">
  <img src="https://img.shields.io/badge/Worldgen-Pure%20Rust-ea580c?style=flat-square" alt="Pure Rust Worldgen">
  <img src="https://img.shields.io/badge/Storage-.fworld%20FWRD%20v3-f59e0b?style=flat-square" alt=".fworld Storage">
  <img src="https://img.shields.io/badge/License-GPL--3.0--or--later-3b82f6?style=flat-square" alt="GPL-3.0-or-later">
</p>

<p>
  <a href="#-v100-benchmarks-2026-12-02-rerun">Benchmarks</a> ·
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

## ⚡ v1.0.0 Benchmarks (`2026-12-02` rerun)

> Host: shared 12-vCPU Intel Xeon Platinum 8358 (`2.60 GHz`), 62 GiB RAM, Linux, OpenJDK
> `25.0.5.1`, `rustc` Edition 2024 (`release`, `lto = "fat"`, `mimalloc`). Every number below was
> measured on `076d766b` with the harnesses in this repository; the 1-minute load average moved
> between 4.6 and 11.0 during the run, so compare columns inside a run, not across reports.
> Full report: [2026-12-02 benchmark report](docs/perf/2026-12-02/README.md) ·
> raw logs: [`docs/perf/2026-12-02/raw/`](docs/perf/2026-12-02/raw/).
>
> **2.0.0 (`2026-12-05`):** these runtime numbers were not rerun for 2.0.0; they still describe
> the same engine and carry the 1.0.0 commit that produced them. The only 2.0.0 performance change
> with a measured number is the worldgen data parse (**96.6 s → 5.4 s, 17.9×**, debug):
> `parse_placed` and `read_json` are memoised per data root, so the server's 2,726 biome-feature
> entries are parsed once (211 distinct features) instead of once per biome entry. See the
> [2.0.0 release notes](docs/release-notes-v2.0.0.md).

### 1) Bot concurrency (`bots`, 30 s walk)

<p align="center">
  <img src="docs/perf/2026-12-02/bench-bots.png" alt="Ferrite bot concurrency: join p50, average MSPT and peak RSS" width="100%">
</p>

All runs joined and walked to the deadline (100/100, 400/400) with a **98.0–99.9%** cache hit
rate.

| Bots | World | Join `p50` / `p99` | Avg MSPT | MSPT `p99` | Peak RSS |
|---:|---|---:|---:|---:|---:|
| 100 | superflat | 3.540 / 9.923 ms | **0.524 ms** | 0.834 ms | 146.6 MiB |
| 100 | fixture | 3.654 / 7.873 ms | **1.927 ms** | 11.778 ms | 230.3 MiB |
| 400 | superflat | 3.853 / 12.176 ms | **1.974 ms** | 10.464 ms | 265.2 MiB |
| 400 | fixture | 3.905 / 12.689 ms | **4.424 ms** | 14.592 ms | 432.4 MiB |

Join `p50` stays at 3.5–3.9 ms from 100 to 400 bots. The 800-bot run was not repeated; its latest
figures (`4.848 / 4.893 ms`) remain in [the backlog](docs/BACKLOG.md).

### 2) Worldgen (`worldgen_bench`, 256 chunks × 5 reps)

<p align="center">
  <img src="docs/perf/2026-12-02/bench-worldgen.png" alt="Ferrite worldgen thread scaling and 12-thread throughput" width="100%">
</p>

Pure-Rust generation with the full 26.3 feature set and 20 structures: the Overworld goes from
**24.8 to 126.5 chunks/s** between 1 and 12 threads (5.10×), with **241.4 chunks/s** in the
Nether and **1,751.2 chunks/s** in the End at 12 threads. Throughput plateaus at 9–12 threads
(123–127 chunks/s) on this 12-vCPU host.

### 3) Storage and hot paths (`flush_bench`)

| Benchmark | Measured result |
|---|---|
| Anvil serial Zlib / LZ4 (64 chunks) | 62.88 ms / 54.15 ms |
| Anvil 4-region parallel Zlib / LZ4 | 61.44 ms / 58.07 ms |
| `.fworld` v3 LZ4 full / incremental (4/64) / cold load / decode | **54.19 ms** / **1.17 ms** / **0.19 ms** / 1.11 ms |
| 200-player chunk fan-out (`SharedFrame`) | 62.55 ms → **0.33 ms** (**189.1×**) |
| 1,000× chunk heightmaps | **16.7 µs/chunk** |
| 50,000× lazy DDA raycast | **40.4 ns/ray** |

The parallel Anvil LZ4 row is slower than serial in this run (58.07 vs 54.15 ms) while the
2026-12-01 run measured 34.08 ms; the shared host was loaded, so it is reported as measured and
not as a regression.

### 4) Status listener (`status_load`, 2,000 connections)

| Mode | Throughput | Mean |
|---|---:|---:|
| Sequential | 8,435.6 req/s | 118.5 µs |
| Pipelined | **11,668.1 req/s** | **85.7 µs** |

The external five-way comparison (Folia, Pumpkin, Paper, Vanilla) was **not rerun**: its harness
is not in this repository. Those columns stay in the historical
[2026-12-01 report](docs/perf/2026-12-01/README.md), together with the 1.0.0 join/SLP before/after.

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

Geodes and the desert well are exact since: a geode's layers and crystals write through the
world's write radius (chunk borders included), and the well's `volume_match` predicate is ported.
`every_biome_feature_parses` loads every placed feature of every biome, so a type that
`Features::load_biomes` would silently drop fails the suite. All of them now parse: the huge
red/brown mushrooms of dark forests and mushroom fields, the waterlogged lush-caves clay pool,
and the warm-ocean coral trees and claws (including the `cuboid`/`random_chance` placements and
`random_block` providers they use).

A stored oracle is not a stable worldgen target: fresh 26.3 runs of the same seed differ from
each other at the fixture chunk ((1,1) gives 48 / 43 / 41 / 127 cells against Ferrite), because
vanilla's inter-chunk decoration order is not reproducible. The oracle comparison is therefore a
diagnostic, not a deterministic pass/fail bound.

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
    JVM-host fallback for complex plugins). A `.jar` dropped into `plugins/` while the server runs
    is converted and hot-loaded the same way, and a changed jar is reloaded on the next poll.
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
