<div align="center">

<img src="docs/assets/ferrite-hero.svg" width="100%" alt="Ferrite — a Minecraft Java 26.3 server written in Rust">

<p>
  <a href="https://github.com/yxshadxw/ferrite-mc/releases"><img src="https://img.shields.io/badge/release-v1.2.5-e11d48?style=flat-square" alt="v1.2.5"></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/Rust-Edition%202024-3f3f46?style=flat-square&logo=rust&logoColor=white" alt="Rust Edition 2024"></a>
  <a href="https://minecraft.net"><img src="https://img.shields.io/badge/Minecraft-26.3%20%C2%B7%20Proto%20777-3f3f46?style=flat-square" alt="Minecraft 26.3, protocol 777"></a>
  <a href="#workspace-28-crates"><img src="https://img.shields.io/badge/workspace-28%20crates-3f3f46?style=flat-square" alt="28 workspace crates"></a>
  <a href="crates/ferrite-server/ui"><img src="https://img.shields.io/badge/Windows-Tauri%202-3f3f46?style=flat-square" alt="Windows desktop app"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-3f3f46?style=flat-square" alt="GPL-3.0-or-later"></a>
</p>

<p>
  <a href="#key-results">Key results</a> ·
  <a href="#quick-start--deployment">Quick Start</a> ·
  <a href="#highlights">Highlights</a> ·
  <a href="#performance">Performance</a> ·
  <a href="#why-ferrite-is-faster">Why faster</a> ·
  <a href="#the-windows-app">Windows App</a> ·
  <a href="#architecture">Architecture</a> ·
  <a href="#vanilla-parity">Vanilla Parity</a> ·
  <a href="#workspace-28-crates">Crates</a> ·
  <a href="docs/README.md">Docs</a> ·
  <a href="README.ko.md">한국어</a>
</p>

</div>

> [!NOTE]
> **Ferrite** is an unofficial **Minecraft Java 26.3 (protocol 777)** server written from scratch in Rust.
> It splits the world into independent regions that tick in parallel (Folia-style).
> Vanilla behavior is reproduced from data extracted out of the official 26.3 server jar.

## Key results

Measured on 2026-12-11 on a shared 12-vCPU Xeon 8358. Lower is better except for worldgen.

| Metric | v1.2.4 | vs v1.2.3 |
|---|---:|---:|
| 800 bots · view 10, average tick | **19.72 ms** | −37% (31.38 ms) |
| 800 bots · view 10, p99 tick | **36.25 ms** | −37% (57.20 ms) |
| 1,000 bots · view 2, average / p99 tick | **7.49 / 20.81 ms** | −26% / −27% |
| Worldgen, overworld, 12 threads | **133.4 chunks/s** | +27% (104.7) |
| 100-bot join p50 | **3.72 ms** | +2% (noise) |
| 100-bot peak RSS | **135.9 MiB** | +1% |
| Chunk fan-out, 200 players | **195.2×** faster (`69.34 → 0.36 ms`) | SharedFrame vs per-socket zlib |

The 1,000 chunks/s worldgen goal was **not** reached. The 400-bot superflat average moved +9%, which is within noise on the shared host.
Full matrix and raw logs: [v1.2.4 report](docs/perf/v1.2.4/README.md).

**Against other servers** (details and limits in [Why Ferrite is faster](#why-ferrite-is-faster)):

| | Ferrite | Others | Source |
|---|---:|---:|---|
| 100-bot join p50 | **45.59 ms** (1.2.0) | Paper 602.62 ms, Folia 3,427 ms | same external harness |
| 100-bot peak memory | **142.8 MB** (1.2.0) | Paper 2,586 MB, Folia 2,527 MB | same external harness |
| 400 bots, join p50 / TPS | **72 ms / 20.0** | Paper 12,556 ms / 12.8 | same-run, older build |

Not a same-run A/B for the first two rows; Ferrite uses 2-4x more CPU than the JVM servers in the same-run test.

---

## Quick Start & Deployment

```sh
source tools/env.sh                          # Linux / Git Bash  (PowerShell: . .\tools\env.ps1)
cargo run -p ferrite-fetch                   # extract 26.3 data locally (first run only)
cargo run --release -p ferrite-server -- --headless --storage fworld --lighting-pool
```

On first run, Ferrite creates `eula.txt` and exits. Read the
[Minecraft EULA](https://aka.ms/MinecraftEULA), set `eula=true`, and start again.

**Prerequisites:** Rust stable (Edition 2024); Java 25 JDK (one-time local extraction of vanilla 26.3 data into `vanilla/` via `ferrite-fetch`); WebView2 (Windows GUI only, not required for `--headless` or Linux).

**Docker:** the bundled [`Dockerfile`](Dockerfile) builds `ferrite-server` (with its `fetch` and `convert` subcommands) into a
minimal `debian:bookworm-slim` runtime exposing `:25565` (Minecraft), `:25575` (RCON), and `:9100`
(Prometheus `/metrics`). For bare-metal Linux, a hardened unit file is in [`deploy/ferrite.service`](deploy/ferrite.service).

```sh
docker build -t ferrite-mc .
docker run -d --name ferrite \
  -p 25565:25565 -p 25575:25575 -p 9100:9100 \
  -v ferrite-data:/data \
  ferrite-mc
```

<details>
<summary><b>Verification, PGO build and Windows from source</b></summary>

<br>

```sh
# Verification & PGO release build
cargo test --workspace --release
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
bash tools/pgo-release.sh                    # Windows: pwsh -File tools/pgo-release.ps1
```

```powershell
# From source on Windows (requires WebView2 for GUI; add --headless for plain console)
cargo run --release -p ferrite-server
cargo run --release -p ferrite-server -- --headless --storage fworld --lighting-pool
```

</details>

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

All charts: v1.2.3 in gray, v1.2.4 in blue, same shared host. Source data is in [`docs/perf/v1.2.4/metrics.json`](docs/perf/v1.2.4/metrics.json).

### Tick time per scenario

<p align="center">
  <img src="docs/perf/v1.2.4/latency-tail.png" alt="Average and p99 tick time for all 13 scenarios, v1.2.3 vs v1.2.4: 800 bots at view 10 went from 31.4 to 19.7 ms" width="100%">
</p>

*Tick time fell in 12 of 13 scenarios and p99 fell in all 13; the 400-bot superflat average (+9%) is within noise.*

### Release trend

<p align="center">
  <img src="docs/perf/v1.2.4/bench-version-delta.png" alt="Average tick time across 13 releases for 800 bots at view 10, 1,000 bots at view 2 and 100 bots on superflat" width="100%">
</p>

*800 bots at view 10 is now at its fastest of all 13 releases, on the same host.*

### Where the time goes

<p align="center">
  <img src="docs/perf/v1.2.4/bench-stages.png" alt="Per-region-tick stage time for 800 bots at view 10, v1.2.3 vs v1.2.4" width="100%">
</p>

*Entity tracking, entity ticking, fluids and gravity/redstone account for most of the saving per region tick; the players stage is 5% slower.*

### Worldgen

<p align="center">
  <img src="docs/perf/v1.2.4/bench-worldgen.png" alt="Overworld worldgen thread scaling and per-dimension chunks per second, v1.2.3 vs v1.2.4" width="100%">
</p>

*Overworld throughput is up 27% at 12 threads (5.11× over one thread); the End is 13% slower than 1.2.3 in this run, and the 1,000 chunks/s goal was not reached.*

### Compared with Paper, Folia, Pumpkin and Vanilla

<p align="center">
  <img src="docs/perf/v1.2.4/compare-join-memory.png" alt="100-bot join time p50 and peak memory for Ferrite, Pumpkin, Vanilla, Paper and Folia in the same external harness" width="100%">
</p>

| Server | 100-bot join p50 | 100-bot peak RSS | vs Ferrite 1.2.0, same harness |
|---|---:|---:|---|
| **Ferrite 1.2.4** (repo harness) | **3.72 ms** | **135.9 MiB** | not comparable, see below |
| **Ferrite 1.2.0** (external harness) | **45.59 ms** | **142.8 MB** | baseline |
| Pumpkin 0.2.2 | 114 ms | 625 MB | 2.5x slower, 4.4x more memory |
| Vanilla 26.3 | 182 ms | 2,095 MB | 4.0x slower, 14.7x more memory |
| Paper 26.3 | 603 ms | 2,586 MB | 13.2x slower, 18.1x more memory |
| Folia 26.3 | 3,427 ms | 2,527 MB | 75.2x slower, 17.7x more memory |

The like-for-like ratios are the last column: Ferrite 1.2.0 ran in the same external harness as the
other four. The 1.2.4 row comes from the repo's own bot harness (superflat, a different client and
settings), so earlier README versions that divided the external numbers by 3.72 ms (162x, 920x)
overstated the gap and are replaced by the table above. Details and the full method:
[`docs/perf/2026-12-01/README.md`](docs/perf/2026-12-01/README.md).

**This is not a same-run A/B.** Pumpkin, Paper and Vanilla were measured on 2026-11-25, Folia on
2026-11-25 (join, RSS) and 2026-12-01 (boot, SLP), Ferrite 1.2.0 on 2026-12-02, all with
`online-mode=false`, `view-distance=8` and seed 0 on the same 12-vCPU host, one run each.

<details>
<summary><b>Full release matrix</b> — all 13 bot scenarios</summary>

<br>

| Scenario | Average | p99 | Peak RSS |
|---|---:|---:|---:|
| 800 bots · Fixture view 10 | **19.72 ms** | **36.25 ms** | 1,321 MiB |
| 800 bots · Fixture view 6 | **12.61 ms** | **27.50 ms** | 1,401 MiB |
| 1,000 bots · Fixture view 2 | 7.49 ms | 20.81 ms | 1,445 MiB |
| 400 bots · Fixture view 6 | 8.48 ms | 17.89 ms | 640 MiB |
| 400 bots · Fixture view 10 | 15.53 ms | 29.96 ms | 669 MiB |
| 200 bots · Fixture view 16 | 10.71 ms | 20.80 ms | 496 MiB |
| 400 bots · forceload ×10 | 8.80 ms | 17.76 ms | 638 MiB |
| 800 bots · standing still | 7.37 ms | 26.34 ms | 724 MiB |
| 400 bots · 1 ms join storm | 3.64 ms | 14.61 ms | 481 MiB |
| 400 bots · Fixture view 2 | 3.79 ms | 13.27 ms | 433 MiB |
| 100 bots · Fixture view 2 | 1.40 ms | 4.20 ms | 186 MiB |
| 400 bots · Superflat | 1.98 ms | 10.05 ms | 306 MiB |
| 100 bots · Superflat | 0.53 ms | 0.85 ms | 136 MiB |

</details>

<details>
<summary><b>Microbenchmarks and worldgen notes</b></summary>

<br>

| Workload | Baseline | v1.2.4 |
|---|---:|---:|
| Worldgen, 1 / 12 threads | 15.5 / 81.7 cps | **26.1 / 133.4 cps** |
| Terrain only, 64 chunks | 4.37 ms/chunk | **4.27 ms/chunk**, hash `7f1092f91dd440a0` |
| Pregen, 512 / 1,024 / 2,048 chunks | 63.4 / 71.6 / 80.5 cps | **118.2 / 106.7 / 113.8 cps** (1.2.2) |
| `.fworld` full save, 64 chunks | 56.9 ms (zlib) | **45.7 ms (zstd)** (1.2.2) |
| SLP sequential / pipelined | 8,628.6 / 10,937.0 req/s | **8,881.5 / 12,218.7 req/s** (1.2.2) |

Worldgen scales 5.11× at 12 threads (peak 147.8 cps at 11); the Nether reaches 244.0 cps and the
End 1,668.9 cps at 12 threads on this run. The 1,000 cps stretch goal was **not** reached: output
stays bit-identical to vanilla, the host scales ~5× on 12 threads and one thread needs ~40 ms of
CPU per chunk. Pre-generation, zstd storage and SLP were not re-measured in 1.2.4 and keep the
1.2.2 measurements (pre-generation 1.86× / 1.49× / 1.41× over the cached path; zstd incremental
flush 1.78 ms with a 0.15 ms cold load). Worldgen baselines are 1.2.1 except the pregen cached
path and the 1.2.0 SLP rerun.

</details>

<details>
<summary><b>Run notes and caveats</b></summary>

<br>

- 800 bots view 10 was run twice: 19.72–20.65 ms average and 36.25–41.24 ms p99 (best sample shown). The terrain hash is unchanged.
- Twelve of 13 scenarios improved against 1.2.3 and all 13 have a lower p99 (800/view 10 average −37%). The exception is the 400-bot superflat average, `1.81 → 1.98 ms` (+9%, one tick over 50 ms), which is within noise on the shared host; its p99 is 4% lower.
- Peak RSS is higher at 1,000/view 2 (1,445 vs 1,132 MiB) and 800/view 6 (1,401 vs 1,182 MiB).
- The host load was `4.4–9.9` (1.2.3: `4.5–17.5`), most rows are single runs, and this is not a matched-load A/B.
- Join and RSS/CPU charts for all 13 scenarios are in the [v1.2.4 report](docs/perf/v1.2.4/README.md).

</details>

### Previous benchmarks

The [1.2.3 report](docs/perf/v1.2.3/README.md) is the previous full matrix; [1.2.2](docs/perf/v1.2.2/README.md), [1.2.1](docs/perf/v1.2.1/README.md)
and [1.2.0](docs/perf/v1.2.0/README.md) remain the reference for the earlier microbenchmarks.
1.1.3 and 1.1.4 are archived under [`docs/perf/`](docs/perf/README.md).

---

## Why Ferrite is faster

<p align="center">
  <img src="docs/perf/v1.2.4/compare-same-run.png" alt="Join time, peak memory, TPS and tick time for 50 to 400 bots: Ferrite against Folia, Leaf, Paper and Purpur in one sequential run" width="100%">
</p>

*The only run where every server was started fresh, one after another, on the same host with the same bots
([2026-11-23](docs/perf/2026-11-23/server-comparison.md), Ferrite build `5e76edd2`, not 1.2.4). At 400 bots
Ferrite holds 20.0 TPS with a 72 ms median join; Paper falls to 12.8 TPS with a 12.6 s join; Folia closed the
run at 275 of 400 players.*

### The evidence, reason by reason

| # | Claim | Measured number | Why (where it is in the code) |
|---|---|---|---|
| 1 | Joins stay fast as load grows | 400 bots, same run: **72 ms** vs 11,107-12,556 ms (Leaf / Purpur / Paper), 154-174x. 100 bots, external harness: 45.59 ms vs Paper 602.62 ms (13.2x) | Rust server with no JVM warm-up (the JVM runs were cold-started, so JIT warm-up is inside their numbers), login and registry work prewarmed before accept, status answered in one write (`ferrite-net`). The run does not isolate which part matters most. |
| 2 | Work spreads over all cores | **943%** CPU (about 9.4 of 12 cores) at 400 bots vs 446-473% for Leaf, Paper and Purpur; 800 bots / view 10 uses 669.8% | Regions are independent units with their own entities, fluids and redstone; the scheduler in `ferrite-region` hands the region with the earliest deadline to any free worker, one thread per logical CPU by default. This is a throughput-for-latency trade, not a CPU saving. |
| 3 | The tick stays inside its budget | 400 bots: **20.0 TPS** vs Paper 12.8 (Leaf and Purpur also 20.0). 800 bots / view 10: 19.72 ms average, 36.25 ms p99 | Per-region ticks mean a busy area does not hold a global lock. Paper's drop includes join-storm ticks, so read it with the TPS caveat in the [2026-11-23 report](docs/perf/2026-11-23/server-comparison.md). |
| 4 | Chunks are encoded once, sent to many | 200 players: per-socket zlib **69.34 ms** vs `SharedFrame` **0.36 ms**, **195.2x** | `SharedFrame` in `ferrite-net/src/game.rs` holds the framed bytes behind an `Arc`, so N recipients reuse one compression pass. This is a Ferrite microbenchmark against its own naive path, not against another server. |
| 5 | Per-tick bookkeeping is cache-sized | Entity tracker **8.152 to 4.789 ms** per region tick (-41.3%), fluids -59.3%, gravity/redstone -75.2% (1.2.3 to 1.2.4, 800 bots / view 10) | Viewer-major tracker with a cache, per-viewer packet batches, and a dense `SeenSet` bitset of 128 bytes per observer instead of 64 KiB of per-pair entries (`ferrite-server/src/game/global.rs`). The outbound queue (`Mutex` + `Notify`) never blocks a tick and is capped per client; the 1.2.4 microbenchmark measured packet send at -55%. |
| 6 | Small memory footprint | 400 bots: **981 MiB** vs 2,483-4,468 MiB (2.5-4.6x). 100 bots: 142.8 MB vs Paper 2,585.6 MB (18.1x) | Native binary with `mimalloc` (`ferrite-server/src/main.rs`), lazy registry tables, no JVM heap. The JVM servers ran with `-Xms1G -Xmx4G`, so part of their figure is configured heap, not live data. |
| 7 | Worldgen is pure Rust and parallel | **133.4 chunks/s** on 12 threads (26.1 on one), bit-identical terrain hash `7f1092f91dd440a0` | Chunk generation is plain Rust with no JVM; see the limits below for how far it scales. There are no other-server worldgen numbers in the repo, so no comparison is made. |

<p align="center">
  <img src="docs/perf/v1.2.4/compare-mechanisms.png" alt="Mechanism evidence: SharedFrame fan-out 195.2x, per-region tick stage savings, worldgen thread scaling and CPU used compared with JVM servers" width="100%">
</p>

### Where Ferrite is not better

- **Worldgen is below target.** The 1,000 chunks/s goal was not reached: 133.4 chunks/s overworld on 12 threads,
  and the host scales only 5.11x (42.6% efficiency). One thread still spends about 40 ms of CPU per overworld chunk.
- **More CPU, not less.** Ferrite used 919-944% CPU in the same-run test against 222-473% for the JVM servers.
  Joins are faster and TPS holds, but a host with fewer cores gets less of the advantage.
- **No tick-time win over Leaf or Purpur is claimed.** They also held 20.0 TPS up to 400 bots; the difference there
  is joins and memory. Ferrite's `/mspt` reads a different quantity from the JVM probe, so tick time is shown for the
  JVM servers only.
- **Plugin coverage is partial.** The embedded JVM host covers 100% of non-NMS methods across 10 core Bukkit/Paper
  API classes, not the whole ecosystem, and NMS plugins are out of scope.
- **The desktop app is Windows only.** There is no Linux desktop GUI; Linux runs `--headless`.
- **The comparison is a snapshot, not an A/B.** Competitor numbers are from 2026-11-23 to 2026-12-01 on one shared
  host with load up to 12.2, one run per point, older Ferrite builds (1.2.0 and `5e76edd2`), and the other servers
  were not tuned beyond the settings in the linked reports. They have not been rerun against 1.2.4.
- Sources: [`docs/perf/2026-12-01/README.md`](docs/perf/2026-12-01/README.md),
  [`docs/perf/2026-11-23/server-comparison.md`](docs/perf/2026-11-23/server-comparison.md),
  [`docs/perf/v1.2.4/metrics.json`](docs/perf/v1.2.4/metrics.json).

---

## The Windows App

Ferrite compiles a native **Tauri 2 desktop window** (`1080×720` frameless shell) directly into
`ferrite-server.exe` on Windows. The UI talks to Rust over 11 IPC commands while the game loop runs
on its own thread and Tokio runtime, so UI repaints or closing the console never stall a tick.

<p align="center">
  <img src="docs/assets/ui/ui-console-dark.png" alt="Ferrite Windows app console: live logs, telemetry chips, filters and a command dock" width="100%">
</p>

<sub>Screenshots are rendered from the actual [`crates/ferrite-server/ui`](crates/ferrite-server/ui) frontend with demo data in a headless browser.</sub>

<details>
<summary><b>Surfaces and capabilities</b> — Console, Plugins, Players, Pregen, Dashboard, Settings, Editor, Localization</summary>

<br>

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

Since 1.1.3 the console scrolls inside the stage instead of pushing the command dock below
the fold, a webview reload recovers the live server phase and uptime, the dashboard chart backing
stores follow height-only resizes, and the benchmark app persists its theme and language, retries
partial uploads without duplicating records, and reaps its child process on Alt+F4.

</details>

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

<details>
<summary><b>Core subsystems</b> — regions, storage, networking, lighting, observability</summary>

<br>

| Subsystem | Design highlights |
|---|---|
| **Region multithreading** | Active chunks dynamically merge/split into regions owning their entities, fluids, redstone, and scheduled ticks. Cross-region transfers use async handoff signals (`FluidPlace`, `NeighborUpdate`, `RedstoneChange`, entity teleport/portal) with zero global tick lock. |
| **Storage & `ferrite-server convert`** | Default **`.fworld` (`FWRD` v4)** packs per-chunk zstd records with `xxh32` checksums for atomic incremental flushes (`1.78 ms` / 4 chunks) and rolling snapshots. Full **Anvil (`.mca`)** compatibility plus the `ferrite-server convert` CLI (`anvil-to-fworld`, `fworld-to-anvil`, `snapshot`, `verify`, `recompress`). |
| **Networking & security** | `SharedFrame` encodes and compresses multi-viewer packets once; batches ≥`4 KiB` offload compression + CFB8 encryption to blocking workers. Includes Mojang authentication, signed chat, Velocity/BungeeCord forwarding, per-player spam token buckets, and O(1) per-IP TCP connection rate limiting. |
| **Lighting & worldgen** | `--lighting-pool` executes deterministic full-height lighting across worker-local engines. Pure-Rust worldgen batches `Noise`/`ShiftedNoise`/`ShiftA`/`ShiftB`/`Spline` onto AVX2/SIMD lanes and pre-warms 2D `Cached` density nodes across `5×5` cell corners. |
| **Observability** | Built-in `/tps`, `/mspt`, `/profile` (with interactive HTML flamegraph export), RCON on `:25575`, and a Prometheus `/metrics` endpoint on `:9100`. |

</details>

<details>
<summary><b>Dual-path plugin ecosystem</b> — embedded JVM host or native Rust C-ABI v2</summary>

<br>

| Mode | Crate | How it works | Best for |
|---|---|---|---|
| **Embedded JVM Host** | `ferrite-plugin-host`, `ferrite-jvm` | Runs unmodified Paper/Spigot/Folia `.jar` plugins in-process with **100%** coverage of non-NMS methods across the 10 core Bukkit/Paper API classes. | Complex or third-party `.jar` plugins |
| **Native Rust C-ABI v2** | `ferrite-plugin-convert`, `ferrite-dynamic-plugins` | Transpiles `.jar` bytecode into dependency-free Rust `cdylib`s (19 C-ABI v1/v2 hooks); supports hot-loading and automatic fallback to JVM for large plugins (`auto-convert-native`). | Zero-JVM overhead & hot-path extensions |

</details>

---

## Vanilla Parity

Worldgen is verified block-by-block and biome-by-biome against an official 26.3 server oracle (seed `777`, [worldgen handoff](docs/handoff/2026-12-01-worldgen-complete.md)); structures match **52 / 52**.

<details>
<summary><b>Worldgen oracle verification table</b></summary>

<br>

| Area | Verified against vanilla 26.3 | Match |
|---|---|---:|
| End, 106 chunks | `end_stone`, `obsidian`, `iron_bars`, `bedrock` | **100.0000%** (`821,337 / 821,337`) |
| Nether biomes, 225 chunks | 230,400 biome cells | **100.0000%** |
| Nether blocks, 49 chunks | glowstone, quartz, gold, debris, blackstone | **100.00% recall** |
| Frozen Ocean, 81 chunks | snow, ice, packed/blue ice | **99.67–100%** |
| Overworld surface, 15 chunks | 3,840 non-village columns | **99.974%** (1 column diff) |
| Structures | Jigsaw + all 20 non-Jigsaw structures | **52 / 52** |

<sub>A stored oracle is a diagnostic reference rather than a strict byte equality bound across fresh vanilla runs, because vanilla decoration order varies across chunk load sequences.</sub>

</details>

<details>
<summary><b>Gameplay & Protocol 777 matrix</b> — 90/90 mobs, 161/161 entities, 94/94 commands</summary>

<br>

| Domain | Coverage |
|---|---|
| **Protocol 777 & Items** | Full Play/Configuration/Login/Status codecs, AES/CFB8, signed chat, `PlayPingRequest`/`PlayPongResponse`, `GameRuleValues`/`SetGameRule`, `DamageEvent`, Anvil `CustomName` text components, and 26.3 item component wire encoding (`firework_explosion`, `fireworks`, `pot_decorations`, `block_state`, `suspicious_stew_effects`, etc.). |
| **Mobs & Entities** | **90/90** mobs (including 26.3 `Creaking` + `creaking_heart` lifecycle, `HappyGhast`, `CopperGolem`, `SulfurCube`, `Warden`, `Breeze`, `Armadillo`, `Bogged`, `EnderDragon`, `Wither`), **161/161** entity types, villager trading/gossip/schedules, breeding, leads, vehicles, and Mace/Wind Burst combat. |
| **World Mechanics** | **49/49** block entities, **43/43** enchantments, **40/40** status effects, redstone, pistons, hoppers, brewing, beacons, vaults, fluids, fire, gravity, `SculkPatch` deep-dark spread, and cross-dimension Nether/End portals. |
| **Loot, Recipes & Commands** | Data-driven 26.3 loot tables (extended `location_check`, `set_item`, `set_fireworks`, `set_custom_model_data`, `set_random_dyes`), full crafting/smithing/stonecutting/smelting/brewing, and **94/94** command roots + gamerules ([`COMMANDS-STATUS.md`](docs/COMMANDS-STATUS.md)). |

</details>

---

## Workspace (28 Crates)

<details>
<summary><b>Crate map by layer</b></summary>

<br>

| Layer | Crates | Responsibility |
|---|---|---|
| **Protocol & Network** | `ferrite-protocol`, `ferrite-net`, `ferrite-text` | 26.3/777 packet codecs, framing, CFB8 encryption, `SharedFrame`, writer offload, rate limits, rich text components |
| **Region Core** | `ferrite-region`, `ferrite-math` | Folia-style regionizer, parallel region schedulers, AABB/vector/raycast math |
| **World & Generation** | `ferrite-world`, `ferrite-worldgen`, `ferrite-light`, `ferrite-nbt`, `ferrite-data`, `ferrite-fetch` | Chunks, `.fworld`/Anvil IO, SIMD density/biomes/structures, parallel lighting pool, NBT/SNBT, vanilla 26.3 tables & pure-Rust fetcher |
| **Gameplay** | `ferrite-entity`, `ferrite-fluid`, `ferrite-inventory`, `ferrite-item`, `ferrite-recipe`, `ferrite-loot` | Mobs & AI, fluids, container menus, item components & wire codecs, crafting recipes, loot tables |
| **Commands & Ops** | `ferrite-command`, `ferrite-admin`, `ferrite-profiler`, `ferrite-config`, `ferrite-console` | Brigadier dispatcher, gamerules, bans/ops/whitelist, `/tps`/`/mspt`/flamegraphs, TOML config, console |
| **Plugins** | `ferrite-plugin-host`, `ferrite-jvm`, `ferrite-dynamic-plugins`, `ferrite-plugin-convert`, `ferrite-plugin-meta` | Embedded JVM Paper/Spigot host, JNI bridge, C-ABI v2 native loader, `.jar` bytecode transpiler, plugin metadata |
| **Server Binary** | `ferrite-server` | CLI & Windows Tauri 2 desktop app, world loop wiring, RCON, Prometheus `/metrics`, `fetch` / `convert` / `plugin-convert` subcommands |

</details>

---

## Status & Documentation

| State | Details |
|---|---|
| ✅ **Verified (Automated)** | Protocol 26.3/777, encryption, signed chat, Velocity/Bungee, region multithreading, `.fworld`/Anvil IO, parallel lighting, all-dimension pure-Rust worldgen (52/52 structures), 90/90 mobs, 161/161 entities, 49/49 block entities, 43/43 enchantments, 40/40 status effects, redstone/pistons/hoppers/brewing/beacons, Nether & End boss fights, 94/94 command roots, non-NMS Paper/Bukkit API coverage, Ubuntu/Windows PGO releases. |
| ⛔ **Manual Checks Pending** | Live Minecraft 26.3 client visual/UI verification ([`docs/manual-checklist.md`](docs/manual-checklist.md)) and Windows Tauri 2 window check on a physical desktop. |

<details>
<summary><b>Documentation and benchmark archive index</b></summary>

<br>

| Document | Topic |
|---|---|
| [`docs/README.md`](docs/README.md) | Documentation index |
| [`docs/CONFIG.md`](docs/CONFIG.md) · [`docs/CONFIG-PAPER.md`](docs/CONFIG-PAPER.md) | `ferrite.toml` & Paper/Bukkit configuration reference |
| [`docs/COMMANDS-STATUS.md`](docs/COMMANDS-STATUS.md) | Full 94-root command coverage tracker |
| [`docs/OPTIMIZATIONS.md`](docs/OPTIMIZATIONS.md) | Performance engineering & hot-path optimization log |
| [`docs/perf/v1.2.4/README.md`](docs/perf/v1.2.4/README.md) | `v1.2.4` full matrix: 13 bot scenarios, tick stages, join/RSS/CPU, worldgen scaling, terrain hash and the 1.2.3 deltas (storage/SLP/pregen carried) |
| [`docs/perf/v1.2.3/README.md`](docs/perf/v1.2.3/README.md) | `v1.2.3` full matrix: 13 bot scenarios, seven charts, tick stages, join/RSS/CPU, worldgen, terrain hash and the 1.2.2 deltas (archive) |
| [`docs/perf/v1.2.2/README.md`](docs/perf/v1.2.2/README.md) | `v1.2.2` full matrix: 13 bot scenarios, eight charts, tick stages, join/RSS/CPU, worldgen, pregen, storage and SLP (archive) |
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

</details>

---

## Legal

Ferrite does **not** distribute Mojang code or assets. Vanilla data is extracted locally from the
official server jar into `vanilla/` (gitignored). Minecraft is a trademark of Mojang Studios;
Ferrite is an unofficial project and is not affiliated with Mojang or Microsoft.

Licensed under **GPL-3.0-or-later** ([`LICENSE`](LICENSE)). Third-party attributions are listed in
[`NOTICE.md`](NOTICE.md).
