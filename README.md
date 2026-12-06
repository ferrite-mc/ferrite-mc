<div align="center">

<img src="docs/assets/ferrite-hero.svg" width="100%" alt="Ferrite — a Minecraft server written in Rust">

<p>
  <a href="https://github.com/ferrite-mc/ferrite-mc/releases"><img src="https://img.shields.io/badge/release-v0.5.0%20pre--release-e11d48?style=flat-square" alt="v0.5.0 pre-release"></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/Rust-2024-3f3f46?style=flat-square&logo=rust&logoColor=white" alt="Rust 2024"></a>
  <a href="https://minecraft.net"><img src="https://img.shields.io/badge/Minecraft-26.3%20%C2%B7%20777-3f3f46?style=flat-square" alt="Minecraft 26.3, protocol 777"></a>
  <a href="crates/ferrite-server/ui"><img src="https://img.shields.io/badge/Windows-Tauri%202-3f3f46?style=flat-square" alt="Windows desktop app"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-3f3f46?style=flat-square" alt="GPL-3.0-or-later"></a>
</p>

<p>
  <a href="#performance">Performance</a> ·
  <a href="#the-windows-app">Windows app</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#vanilla-parity">Vanilla parity</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#crates">Crates</a> ·
  <a href="docs/README.md">Docs</a> ·
  <a href="README.ko.md">한국어</a>
</p>

<p><sub><b>90/90</b> mobs · <b>161/161</b> entities · <b>52/52</b> structures · <b>94/94</b> command roots</sub></p>

</div>

> Ferrite is an unofficial Minecraft Java **26.3 (protocol 777)** server written from scratch in
> Rust. It splits the world into independent regions and ticks them in parallel, Folia-style, while
> reproducing vanilla behavior from data extracted out of the official server jar.

## Why Ferrite

| | |
|---|---|
| **Regions, not one world loop** | Active chunks belong to regions that own their entities and block updates. Each region ticks on its own scheduler thread, and cross-region movement, redstone and portals use a handoff protocol instead of a global tick lock. |
| **Vanilla is the spec** | Terrain, biomes, structures, loot, recipes and block behavior come from the 26.3 data reports. Worldgen is checked block-by-block against a vanilla oracle. |
| **Native end to end** | Protocol codec, encryption, chunk storage, lighting, entity AI and the Paper/Spigot plugin host all run in-process. One static binary, no JVM required. |

## Performance

Measured on `2140fbf6` (2026-12-06) on a shared 12-vCPU Xeon 8358. Every repository harness was
rerun; raw logs, method and limitations are in the
[**detailed benchmark report**](docs/perf/2026-12-06/README.md).

<p align="center">
  <img src="docs/perf/2026-12-06/bench-overview.png" alt="Ferrite benchmark overview: 4.66 ms average MSPT at 400 bots, 3.97 ms join p50, 92 chunks per second worldgen" width="100%">
</p>

At 400 bots the fixture world averages **4.661 ms** per tick (`p99 18.243 ms`, worst 30.889 ms) and
the superflat world **2.166 ms**. Join `p50` is **3.974 ms** and all 400/400 clients joined and
walked to the 30-second deadline.

<p align="center">
  <img src="docs/perf/2026-12-06/bench-bots.png" alt="Ferrite bot concurrency: average and p99 MSPT plus join latency at 100 and 400 bots" width="100%">
</p>

<p align="center">
  <img src="docs/perf/2026-12-06/bench-worldgen.png" alt="Pure-Rust worldgen scaling to 12 threads and per-dimension throughput" width="100%">
</p>

Worldgen is pure Rust: **92.0 chunks/s** at 12 threads (**5.26×** one thread) with the full
Overworld feature set and 20 structures, **202.8 chunks/s** in the Nether and **1,632 chunks/s** in
the End. A `.fworld` v3 incremental flush of 4 dirty chunks takes **1.28 ms**, and a `SharedFrame`
broadcast cuts a 200-player chunk fan-out from **68.33 ms to 0.36 ms** (**189.8×**).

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

The host was shared (sampled 1-minute load `6.4–9.7`), so only rows inside this run are compared.
Full tables, A* and palette microbenchmarks: [2026-12-06 report](docs/perf/2026-12-06/README.md).

</details>

### Extreme load

The same build was pushed to **1,000 bots**, view distances 2–16 and a **595 joins/s** storm. The
server view is now set explicitly with `BOTS_SERVER_VIEW`: earlier runs recorded the client's
`view=10` while the in-process server streamed view 2.

<p align="center">
  <img src="docs/perf/2026-12-06-extreme/extreme-scaling.png" alt="Ferrite extreme load: average and p99 MSPT from 100 to 1,000 bots at view 2, with the 1,000-bot run at 9.48 ms average and 36.5 ms p99" width="100%">
</p>

<p align="center">
  <img src="docs/perf/2026-12-06-extreme/extreme-views.png" alt="Ferrite view-distance load: 800 bots at view 10 average 58.5 ms, and the 2 MiB queue drops 592 of 800 clients at view 6" width="100%">
</p>

<p align="center">
  <img src="docs/perf/2026-12-06-extreme/extreme-joins.png" alt="Ferrite join storms: 800 bots joining in 1.34 seconds and 1,000 bots in 5.96 seconds, all walking" width="100%">
</p>

At view 2 the 1,000-bot run averages **`9.48 ms`** (`p99 36.5 ms`); at view 10, 800 bots fall to
**16.2 TPS**; at view 6, the default 2 MiB queue disconnects **592 of 800**.

<details>
<summary><b>Extreme-load details</b> — per-run table, queue policy, join storm, method</summary>

<br>

- **1,000 bots · view 2** — 1,000/1,000 joined and walked; **`9.479 ms`** average, `p99 36.527 ms`
  (`max 71.155 ms`), peak `1,046 MiB`.
- **800 bots · view 10** — **`58.497 ms`** average, `p99 105.554 ms`, **16.2 TPS**: the 50 ms budget
  is exceeded.
- **800 bots · view 6 · 2 MiB queue** — only **208/800** finished; 16 MiB kept 800/800 at `22.154 ms`.
  The default drops clients as slow; its lower tick is not a speedup.
- **800 bots in 1.34 s** — 595 joins/s, join `p50 22.364 ms`, `p99 548.962 ms`; every client walked.

| Run | Avg / p99 MSPT | Join `p50` / `p99` | Peak RSS | Result |
|---|---:|---:|---:|---|
| 1,000 bots · view 2 | `9.48 / 36.53 ms` | `13.2 / 895.8 ms` | `1,046 MiB` | 1,000/1,000 walked |
| 800 · view 10 | `58.50 / 105.55 ms` | `48.7 / 728.3 ms` | `1,088 MiB` | 486 ticks/30 s (16.2 TPS) |
| 400 · view 10 | `38.48 / 67.00 ms` | `7.2 / 72.3 ms` | `659 MiB` | 400/400 walked |
| 200 · view 16 | `27.66 / 47.98 ms` | `14.7 / 72.7 ms` | `511 MiB` | 200/200 walked |
| 800 · view 6 · 2 MiB | `8.18 / 26.29 ms` | `3.9 / 11.1 ms` | `349 MiB` | **208/800** survived |
| 800 · view 6 · 16 MiB | `22.15 / 57.39 ms` | `28.2 / 666.7 ms` | `966 MiB` | 800/800 walked |
| 800 · 1 ms join storm | `8.37 / 30.07 ms` | `22.4 / 549.0 ms` | `867 MiB` | 800/800 walked |
| 800 · idle | `4.95 / 21.77 ms` | `12.4 / 155.7 ms` | `578 MiB` | 800/800 joined |

The bots run in the server process on the same 12 vCPUs, so CPU and RSS include the clients. The
host was shared; the sampled 1-minute load moved from `5.67` to `16.01`. High-view rows raise the
per-connection queue to 16–32 MiB so they measure tick cost rather than the slow-client policy; the
2 MiB row is that policy's result. Each run is a 30 s walk after the last join. Full method,
`/forceload` numbers and raw logs: [extreme-load report](docs/perf/2026-12-06-extreme/README.md).

</details>

### Compared with other server software

<p align="center">
  <img src="docs/perf/2026-12-06/bench-servers.png" alt="Ferrite, Folia, Pumpkin, Paper and Vanilla 26.3 compared on cold boot, idle memory and 100-bot join latency" width="100%">
</p>

The five-way run is from **2026-12-01** and was **not** rerun for the numbers above: the external
server jars and harness are not bundled in this repository. The Ferrite column is the older build
measured in that same harness, so the panel is one like-for-like snapshot, not a claim about the
current build.

| Metric | **Ferrite** | Folia 26.3 | Pumpkin 0.2.2 | Paper 26.3 | Vanilla 26.3 |
|---|---:|---:|---:|---:|---:|
| Cold boot to ready | **`69 ms`** | 11,646 ms | 146 ms | 13,331 ms | 9,106 ms |
| Idle `VmRSS` | **`44 MB`** | 2,255 MB | 66 MB | 2,210 MB | 1,736 MB |
| 100-bot join `p50` | **`45.6 ms`** | 3,427 ms | 114 ms | 603 ms | 182 ms |
| 100-bot peak `VmRSS` | **`143 MB`** | 2,527 MB | 625 MB | 2,586 MB | 2,095 MB |
| Status listener, `c=64` (1 proc) | **`6,493 req/s`** | 5,531 | 6,241 | 4,917 | 5,131 |

Pumpkin beat Ferrite on the 20-bot join in that run (`28.6` vs `53.1 ms`). Ferrite's join path was
reworked afterwards — the run above measures `3.97 ms p50` at 400 bots on the repository harness —
but because the external harness is not reproducible here, the comparison keeps its original
values. [Full table and method](docs/perf/2026-12-01/README.md).

## The Windows app

Ferrite ships a **Tauri 2 desktop window** on Windows: a 1080×720 frameless application shell around
the server, not a terminal in a browser. The webview talks to Rust through 11 IPC commands, and the game loop
runs on its own thread with its own Tokio runtime, so a slow repaint or a closed console never
blocks a tick.

<p align="center">
  <img src="docs/assets/ui/ui-console-dark.png" alt="Ferrite Windows app console: live logs, telemetry chips, filters and a command dock" width="100%">
</p>

<sub>Screens are rendered from the actual [`crates/ferrite-server/ui`](crates/ferrite-server/ui)
frontend in a headless browser with demo data, not captured on a Windows desktop.</sub>

### Console

The log surface is the whole window. A floating toolbar keeps the address, protocol, version and
live TPS/MSPT within reach, with search (`Ctrl+F`), level filters (`ALL` / `WARN+` / `ERROR`),
autoscroll, copy-visible and clear (`Ctrl+L`). The bottom dock offers one-click `list`, `tps`,
`save-all`, `plugins` and `help`, a command line with `↑`/`↓` history, and a line counter. Incoming
lines are ANSI-stripped, batched into animation frames, and capped at 2,500 rows so a noisy mod
cannot grow the window without bound.

### Live dashboard

<p align="center">
  <img src="docs/assets/ui/ui-dashboard-dark.png" alt="Ferrite live dashboard: TPS, MSPT, network and worldgen charts with cumulative counters" width="100%">
</p>

A 1 Hz snapshot from the Rust metrics module drives six KPI cards — TPS over 5 s, MSPT average,
MSPT p95/p99, connections, network RX/TX and worldgen rate — plus four canvas charts with 120
seconds of history: TPS against the 20 tick target, MSPT average/p95/p99, network throughput and
chunks per second with per-chunk generation time. A footer keeps the cumulative totals (chunks,
average/last/max generation time, bytes in/out, accepted and dropped connections) in view.

### Settings that cannot race the server

<p align="center">
  <img src="docs/assets/ui/ui-settings-dark.png" alt="Ferrite Windows settings: storage, threading, network pipeline and snapshot controls" width="100%">
</p>

Settings are a bento grid for storage (`.fworld` or Anvil), compression, worker threads
(`0` = hardware parallelism), the parallel lighting pool, compression threshold and level,
incompressible-packet fallback, writer offload, batch linger and max connections. Runtime controls
are locked while the server runs, and **Save settings** validates the result before writing
`ferrite.toml` and keeping `ferrite.toml.bak`. **Snapshot backup** writes a timestamped `.fworld`
into `backups/` immediately, retaining at least six snapshots.

### Advanced editor

<p align="center">
  <img src="docs/assets/ui/ui-config-dark.png" alt="Ferrite advanced ferrite.toml editor with validation and status badge" width="100%">
</p>

The **Advanced** tab edits the raw `ferrite.toml`: seed, view distance, max players, MOTD, online
mode, RCON, forwarding and every other key. `Ctrl+S` saves, `Tab` inserts two spaces, and the file
is parsed as the real `Config` before it replaces the old one, with the same `.bak` copy.

### Light theme and the rest of the shell

<p align="center">
  <img src="docs/assets/ui/ui-console-light.png" alt="Ferrite console in the light theme" width="100%">
</p>

- **Five languages.** Korean, English, Japanese, Chinese and Spanish for both the interface and
  server logs; switching applies live through `set_log_language` without a restart.
- **Dark and light.** A neutral glass theme in both directions, persisted per user.
- **Frameless window.** Custom minimize / maximize / close buttons, a draggable title bar and
  double-click maximize.
- **Safe close.** Closing while the server is running asks for confirmation, saves the world and
  exits; a 30-second watchdog prevents a wedged server from leaving an invisible window behind.
- **First-run EULA.** Ferrite writes `eula.txt` and exits on first start; the window explains the
  step and waits for `eula=true`.

| Shortcut | Action |
|---|---|
| `Ctrl+F` | Focus the log search |
| `Ctrl+L` | Clear the console |
| `Ctrl+S` | Save `ferrite.toml` in the advanced editor |
| `↑` / `↓` | Walk command history |
| `Esc` | Clear the search and return to the command line |
| `Tab` | Insert two spaces in the TOML editor |

**Running it.** The Windows release is a portable ZIP containing `ferrite-server.exe` (the Tauri
window is compiled in), the converters and the tools. WebView2 must be installed. Starting
`ferrite-server.exe` without `--headless` opens the window; `--headless` keeps the server on a
plain console, which is also the only mode on Linux.

```powershell
# from source, on Windows
cargo run --release -p ferrite-server
cargo run --release -p ferrite-server -- --headless --storage fworld --lighting-pool
```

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
The Windows app additionally needs the WebView2 runtime.

```sh
source tools/env.sh                          # Linux / Git Bash  (PowerShell: . .\tools\env.ps1)
python tools/fetch_vanilla.py                # extract 26.3 data locally (first run only)
cargo run --release -p ferrite-server -- --headless --storage fworld --lighting-pool
```

On first start Ferrite writes `eula.txt` and exits. Read the
[Minecraft EULA](https://aka.ms/MinecraftEULA), set `eula=true` if you agree, and start again.
Without `--headless` on Windows, `ferrite-server.exe` opens the Tauri window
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
| ⛔ **Manual checks pending** | Real Minecraft 26.3 client visual/UI verification ([checklist](docs/manual-checklist.md)) and the Windows Tauri window on a physical desktop |

Open work and history live in [`docs/BACKLOG.md`](docs/BACKLOG.md). Command coverage is tracked
in [`docs/COMMANDS-STATUS.md`](docs/COMMANDS-STATUS.md).

## Legal

Ferrite does **not** distribute Mojang code or assets. Vanilla data is extracted locally from the
official server jar into `vanilla/` (gitignored). Minecraft is a trademark of Mojang Studios;
Ferrite is unofficial and not affiliated with Mojang or Microsoft.

Licensed under **GPL-3.0-or-later** ([`LICENSE`](LICENSE)); attributions are in
[`NOTICE.md`](NOTICE.md).
