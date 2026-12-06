<div align="center">

<img src="docs/assets/ferrite-hero.svg" width="100%" alt="Ferrite — a pure-Rust Minecraft 26.3 server with Folia-style region threading">

<p>
  <a href="https://github.com/ferrite-mc/ferrite-mc/releases"><img src="https://img.shields.io/badge/release-v0.5.0%20pre--release-e11d48?style=flat-square" alt="v0.5.0 pre-release"></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/Rust-2024%20edition-f97316?style=flat-square&logo=rust&logoColor=white" alt="Rust 2024"></a>
  <a href="https://minecraft.net"><img src="https://img.shields.io/badge/Minecraft-26.3%20%C2%B7%20protocol%20777-22c55e?style=flat-square" alt="Minecraft 26.3, protocol 777"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-3b82f6?style=flat-square" alt="GPL-3.0-or-later"></a>
  <a href="docs/README.md"><img src="https://img.shields.io/badge/docs-read-64748b?style=flat-square" alt="Documentation"></a>
</p>

<p>
  <a href="#performance">Performance</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#vanilla-parity">Vanilla parity</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#crates">Crates</a> ·
  <a href="docs/README.md">Docs</a> ·
  <a href="README.ko.md">한국어</a>
</p>

<p><sub><b>90/90</b> mobs · <b>161/161</b> entities · <b>52/52</b> structures · <b>94/94</b> command roots</sub></p>

</div>

> Ferrite is an unofficial, from-scratch Minecraft Java **26.3 (protocol 777)** server written in
> Rust. It splits the world into independent regions and ticks them in parallel, Folia-style, while
> reproducing vanilla behavior from data extracted out of the official server jar.

## Why Ferrite

| | |
|---|---|
| **Parallel by default** | The world is partitioned into regions with explicit ownership. Region splits, merges, entity movement, redstone and portals cross boundaries through a handoff protocol instead of one global tick lock. |
| **Vanilla is the spec** | Terrain, biomes, structures, loot, recipes and block behavior are driven by the 26.3 data reports, not hand-tuned approximations. Block-by-block oracle comparisons back the worldgen. |
| **Native end to end** | Protocol codec, encryption, chunk storage, lighting, entity AI, command tree and the Paper/Spigot plugin host are all in-process Rust. One static binary, no JVM required. |

## Performance

Measured on `2140fbf6` (2026-12-06) on a shared 12-vCPU Xeon 8358. Every harness in the report
was rerun; raw logs and the full method are in the
[**detailed benchmark report**](docs/perf/2026-12-06/README.md).

<p align="center">
  <img src="docs/perf/2026-12-06/bench-overview.png" alt="Ferrite benchmark overview: MSPT across bot loads, join latency, worldgen and incremental flush" width="100%">
</p>

<p align="center">
  <img src="docs/perf/2026-12-06/bench-bots.png" alt="Ferrite bot concurrency: average and p99 MSPT, join latency, peak RSS and CPU at 100 and 400 bots" width="100%">
</p>

At 400 bots the fixture world averages **4.661 ms** per tick (`p99 18.243 ms`), the superflat world
**2.166 ms**, and join `p50` stays at **3.974 ms**. All 400/400 clients joined and walked to the
30 s deadline.

<p align="center">
  <img src="docs/perf/2026-12-06/bench-worldgen.png" alt="Pure-Rust worldgen scaling to 12 threads and per-dimension throughput" width="100%">
</p>

Worldgen is pure Rust: **92.0 chunks/s** at 12 threads (**5.26×** over one thread) for the full
Overworld feature set and 20 structures, **202.8 chunks/s** in the Nether, **1,632 chunks/s** in
the End. Storage keeps the running server cheap: a `.fworld` v3 incremental flush of 4 dirty
chunks takes **1.28 ms**, and a SharedFrame broadcast cuts a 200-player chunk fan-out from
**68.33 ms to 0.36 ms**. The host was loaded (sampled 1-minute load 6.4–9.7), so compare rows inside
the same run; the report prints the load with every table.

<details>
<summary><b>All benchmark tables</b> — bots, storage, microbenchmarks, status listener</summary>

<br>

| Load | World | Join `p50` / `p99` | Avg MSPT | MSPT `p99` | Peak RSS |
|---|---|---:|---:|---:|---:|
| 100 | superflat | `3.627 / 10.369 ms` | **`0.572 ms`** | `0.962 ms` | `146.8 MiB` |
| 100 | fixture | `3.520 / 9.695 ms` | **`1.898 ms`** | `10.580 ms` | `233.0 MiB` |
| 400 | superflat | `3.887 / 12.861 ms` | **`2.166 ms`** | `11.596 ms` | `288.8 MiB` |
| 400 | fixture | `3.974 / 11.986 ms` | **`4.661 ms`** | `18.243 ms` | `446.2 MiB` |

| Storage path | Result |
|---|---:|
| `.fworld` v3 LZ4 full save / incremental / cold load | `55.01 ms` / **`1.28 ms`** / `0.23 ms` |
| Anvil serial Zlib / LZ4 (64 chunks) | `66.05 ms` / `54.52 ms` |
| 200-player chunk fan-out (`SharedFrame`) | `68.33 ms` → **`0.36 ms`** (**189.8×**) |
| Lazy DDA raycast | **`40.1 ns/ray`** |
| Status listener, sequential / pipelined | `8,574.8` / **`10,909.6 req/s`** |

Full tables and charts: [2026-12-06 benchmark report](docs/perf/2026-12-06/README.md).

</details>

## How it works

```mermaid
flowchart LR
  C["Minecraft 26.3 client<br/>protocol 777"] --> N["ferrite-net<br/>framing · encryption · login"]
  N --> R["ferrite-region<br/>regionizer + parallel schedulers"]

  R --> E["ferrite-entity<br/>mobs · AI · pathfinding"]
  R --> W["ferrite-world<br/>chunks · .fworld / Anvil"]
  R --> L["ferrite-light<br/>ScalableLux-style worker pool"]
  R --> G["ferrite-worldgen<br/>pure-Rust terrain + structures"]

  W --> D[("world data")]
  P["Paper / Spigot / Folia .jar"] --> H["ferrite-plugin-host<br/>JVM host + C-ABI v2"]
  H --> R
```

- **Regions, not one world loop.** Active chunks are grouped into regions that own their entities
  and block updates. Each region ticks on a scheduler thread; a tick never waits for a region that
  is already busy.
- **Deterministic lighting.** `--lighting-pool` runs full-height lighting jobs in a fixed chunk
  order across worker-local engines, then validates the result against the fixture world.
- **Storage built for incremental play.** `.fworld` (`FWRD` v3) stores one compressed record per
  chunk with `xxh32` checksums, so saving 4 dirty chunks rewrites 4 records. Standard Anvil
  (`.mca`) and a `ferrite-convert` CLI (`anvil-to-fworld`, `fworld-to-anvil`, `snapshot`, `verify`,
  `recompress`) are included.
- **A real plugin path.** Paper/Spigot/Folia plugins run in an embedded JVM host with **100%**
  coverage of non-NMS methods across the 10 core Bukkit/Paper API classes. A bytecode converter
  can also transpile 19 C-ABI v1/v2 hooks into dependency-free Rust `cdylib`s; dropped `.jar`s are
  converted and hot-loaded while the server runs.

## Vanilla parity

Verified block-by-block and biome-by-biome against a real seed-`777` vanilla 26.3 oracle. Full
method and caveats: [worldgen handoff](docs/handoff/2026-12-01-worldgen-complete.md).

| Area | Verified against vanilla | Result |
|---|---|---:|
| End, 106 chunks | `end_stone`, `obsidian`, `iron_bars`, `bedrock` | **100.0000%** (821,337 / 821,337) |
| Nether biomes, 225 chunks | 230,400 biome cells | **100.0000%** |
| Nether blocks, 49 chunks | glowstone, quartz, gold, debris, blackstone | **100.00% recall** |
| Frozen Ocean, 81 chunks | snow, ice, packed/blue ice | **99.67–100%** |
| Overworld surface, 15 chunks | 3,840 non-village columns | **99.974%** (1 column) |
| Structures | Jigsaw + all 20 non-Jigsaw | **52/52** |

A stored oracle is a diagnostic, not a deterministic pass/fail bound: fresh vanilla runs of the
same seed differ from each other at the fixture chunk because decoration order is not
reproducible across chunks.

## Quick start

Requires **Rust stable**, **Python 3**, and **Java 25** for the one-time vanilla data extraction.
The Windows GUI additionally needs the WebView2 runtime.

```sh
source tools/env.sh                          # Linux / Git Bash  (PowerShell: . .\tools\env.ps1)
python tools/fetch_vanilla.py                # extract 26.3 data locally (first run only)
cargo run --release -p ferrite-server -- --headless --storage fworld --lighting-pool
```

On first start Ferrite writes `eula.txt` and exits. Read the
[Minecraft EULA](https://aka.ms/MinecraftEULA), set `eula=true` if you agree, and start again.
Without `--headless` on Windows, `ferrite-server.exe` opens the **Tauri 2 GUI**
([config guide](docs/CONFIG.md)).

```sh
cargo test --workspace --release
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
bash tools/pgo-release.sh                    # PGO build (pwsh -File tools/pgo-release.ps1)
```

## Crates

| Crate | Responsibility |
|---|---|
| `ferrite-protocol`, `ferrite-net` | Packet codecs (26.3/777), framing, encryption, compression offload, rate limits |
| `ferrite-region` | Folia-style regionizer and region schedulers |
| `ferrite-world`, `ferrite-light`, `ferrite-worldgen`, `ferrite-nbt` | Chunks, `.fworld`/Anvil IO, lighting pool, pure-Rust worldgen, NBT |
| `ferrite-entity`, `ferrite-fluid`, `ferrite-inventory`, `ferrite-item`, `ferrite-recipe`, `ferrite-loot` | Entities and AI, fluids, menus, items, recipes, loot |
| `ferrite-command`, `ferrite-admin`, `ferrite-profiler` | Command dispatcher, game rules and permissions, `/tps`, `/mspt`, `/profile` |
| `ferrite-plugin-host`, `ferrite-dynamic-plugins`, `ferrite-plugin-convert` | Paper/Spigot JVM host, C-ABI v2 native loader, `.jar` converter |
| `ferrite-data`, `ferrite-text`, `ferrite-math`, `ferrite-config`, `ferrite-console` | Vanilla data tables, text components, math, config, console |
| `ferrite-server` | Binary: CLI/Tauri GUI, config, world loop wiring |

## Status

| | |
|---|---|
| ✅ **Verified** | Protocol 26.3/777, encryption, signed chat, Velocity/Bungee, region multithreading, `.fworld`/Anvil IO, parallel lighting, all-dimension pure-Rust worldgen (52/52 structures), 90/90 mobs, 161/161 entities, 49/49 block entities, 43/43 enchantments, 40/40 status effects, redstone/pistons/hoppers/brewing/beacons, Nether and End fights, 94 command roots, non-NMS Paper/Bukkit API coverage, Ubuntu/Windows PGO releases |
| ⛔ **Manual checks pending** | Real Minecraft 26.3 client visual/UI verification ([checklist](docs/manual-checklist.md)) and the Windows Tauri GUI |

Open work and history live in [`docs/BACKLOG.md`](docs/BACKLOG.md). Command coverage is tracked
in [`docs/COMMANDS-STATUS.md`](docs/COMMANDS-STATUS.md).

## Legal

Ferrite does **not** distribute Mojang code or assets. Vanilla data is extracted locally from the
official server jar into `vanilla/` (gitignored). Minecraft is a trademark of Mojang Studios;
Ferrite is unofficial and not affiliated with Mojang or Microsoft.

Licensed under **GPL-3.0-or-later** ([`LICENSE`](LICENSE)); attributions are in
[`NOTICE.md`](NOTICE.md).
