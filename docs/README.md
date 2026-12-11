# Documentation map

Current as of **2026-12-11 (`v1.2.4`)**.

## Start here

| Document | What it covers |
|---|---|
| [`release-notes-v1.2.4.md`](release-notes-v1.2.4.md) | 1.2.4 notes: batched fluid/gravity writes, viewer-major entity tracker, new outbound queue, waypoint pre-encoding, streaming chunk save, faster light engine and worldgen ore shortcuts; loot/crafting/tame/fire/XP parity, `.fworld` restart and RCON/console fixes; the 1,000 cps worldgen goal was not reached. |
| [`release-notes-v1.2.3.md`](release-notes-v1.2.3.md) | 1.2.3 notes: region gamerule snapshots, scheduler timer leader, Fx mailboxes, 32-shard Anvil cache, plugin inbound fast path, reused configure timers, nested translatable and death/boss-bar components, plus the full 13-scenario rerun. |
| [`release-notes-v1.2.2.md`](release-notes-v1.2.2.md) | 1.2.2 notes: `.fworld` v4 zstd storage, direct-to-disk pregen, the worldgen hash/Arc/biome pass and zero-copy broadcast. |
| [`release-notes-v1.1.4.md`](release-notes-v1.1.4.md) | 1.1.4 notes: chunk-prefetch cap fast path, accepted-work watermark and next-tick retry, plus the full 13-scenario rerun. |
| [`release-notes-v1.1.3.md`](release-notes-v1.1.3.md) | 1.1.3 notes: entity-tracking and publish-path tightening, redstone/fluid/inhabited hot-path cuts, app reload recovery and benchmark-app persistence fixes. |
| [`release-notes-v1.1.2.md`](release-notes-v1.1.2.md) | 1.1.2 notes: plugin hot-swap/config/icon panel, live players and inventory edits, persistent dimension-aware pre-generation, full `ferrite.toml`/difficulty controls, lower 1,000-bot p99. |
| [`release-notes-v1.1.1.md`](release-notes-v1.1.1.md) | 1.1.1 notes: portable/Windows registry-path fix, automatic vanilla setup, flat archives, bench progress/stop, integrity checks and the server dashboard. |
| [`release-notes-v1.1.0.md`](release-notes-v1.1.0.md) | 1.1.0 notes: granular bench items, world presets, upload/ranking, landing site, hub, CI fix and the release matrix. |
| [`release-notes-v0.5.0.md`](release-notes-v0.5.0.md) | 0.5.0 pre-release notes: worldgen parity, vanilla gameplay, simulation distance, plugins, performance, limitations and packages. |
| [`release-notes-v1.0.md`](release-notes-v1.0.md) | Historical 1.0.0 notes: warm join, pipelined status replies and the first official packages. |
| [`../README.md`](../README.md) · [`../README.ko.md`](../README.ko.md) | Current README: v1.2.4 full 13-scenario benchmark, worldgen parity, architecture, quick start and crate map. |
| [`BACKLOG.md`](BACKLOG.md) | The single open work queue. |
| [`COMMANDS-STATUS.md`](COMMANDS-STATUS.md) | Command-tree parity and remaining command blockers. |

## Benchmarks & performance

| Document | What it covers |
|---|---|
| [`perf/v1.2.4/README.md`](perf/v1.2.4/README.md) | v1.2.4 full 13-scenario rerun plus worldgen scaling and the terrain hash; charts, tick stages, join/RSS/CPU, raw logs and p99.9/peak RSS/CPU/network detail. Storage, SLP and pregen were not re-measured (carried from 1.2.2/1.2.3). |
| [`perf/v1.2.3/README.md`](perf/v1.2.3/README.md) | v1.2.3 full 13-scenario rerun plus worldgen and the terrain hash; seven charts, tick stages, join/RSS/CPU, raw logs and p99.9/peak RSS/CPU/network detail. Storage, SLP and pregen were not rerun. |
| [`perf/v1.2.2/README.md`](perf/v1.2.2/README.md) | v1.2.2 full 13-scenario rerun plus worldgen, pregen, storage and SLP; eight charts, tick stages, join/RSS/CPU, raw logs and p99.9/peak RSS/CPU/network detail (archive). |
| [`perf/v1.1.4/README.md`](perf/v1.1.4/README.md) | v1.1.4 full 13-scenario rerun plus worldgen, SLP and storage; 12 embedded charts (latency matrix, resources, deltas, tick stages, storage, release progression), raw logs and p99.9/peak RSS/CPU/network detail. |
| [`perf/v1.1.3/README.md`](perf/v1.1.3/README.md) | v1.1.3 full 13-scenario rerun (archive) plus worldgen, SLP and storage; raw logs, charts and p99.9/peak RSS/CPU/network detail. |
| [`perf/v1.1.2/README.md`](perf/v1.1.2/README.md) | v1.1.2 full 13-scenario rerun plus extreme load, worldgen, SLP and storage; raw logs, p99.9/peak RSS/CPU/network detail, delta vs 1.1.1 and charts. |
| [`perf/v1.1.1/README.md`](perf/v1.1.1/README.md) | v1.1.1 release matrix: 13 bot scenarios, per-stage tick timing, worldgen, SLP and storage, with raw logs and `metrics.json`. |
| [`perf/v1.1.0/README.md`](perf/v1.1.0/README.md) | Previous v1.1.0 release matrix: 100–1,000 bots, received throughput, worldgen and SLP. |
| [`perf/v1.0.9/README.md`](perf/v1.0.9/README.md) · [`perf/v1.0.9-extreme/README.md`](perf/v1.0.9-extreme/README.md) | v1.0.9 full rerun: 5-release progression, bots, worldgen, storage, and the 100–1,000-bot extreme matrix with raw logs. |
| [`perf/2026-12-02/README.md`](perf/2026-12-02/README.md) | 1.0.0 benchmark rerun: bots, worldgen scaling, storage, hot paths, status and criterion (commit `076d766b`). |
| [`perf/2026-12-05/README.md`](perf/2026-12-05/README.md) | 0.5.0 full rerun: bots, worldgen, storage, hot paths, status and criterion, plus the memoised worldgen data parse (96.6 s → 5.4 s). |
| [`perf/2026-11-28/800-bots.md`](perf/2026-11-28/800-bots.md) | 800-bot regression repair and per-stage breakdown. |
| [`perf/2026-12-07/README.md`](perf/2026-12-07/README.md) | Locator-bar sharding A/B: paired 400/800-bot superflat runs against `v1.0.9`, with raw logs. |
| [`handoff/2026-12-03-remaining-work.md`](handoff/2026-12-03-remaining-work.md) | Everything still open after 2026-12-03: worldgen oracle gaps, mob/villager approximations, protocol, plugins, perf candidates. |
| [`handoff/2026-12-01-worldgen-complete.md`](handoff/2026-12-01-worldgen-complete.md) | Worldgen oracle parity: Overworld, Nether, End and 52 structures. |
| [`handoff/2026-11-29-current-state.md`](handoff/2026-11-29-current-state.md) | 800-bot baseline, mimalloc and PGO measurements. |
| [`perf/README.md`](perf/README.md) | Performance baseline and measurement history. |

## Gameplay & world

| Document | What it covers |
|---|---|
| [`end-dimension.md`](end-dimension.md) | End fight, gateways, credits and remaining gaps. |
| [`world-interaction-audit.md`](world-interaction-audit.md) | Fluids, gravity, neighbors and crops. |
| [`pistons.md`](pistons.md) | Piston behavior and client-only checks. |
| [`worldgen-host.md`](worldgen-host.md) | Java worldgen host and the deferred Rust worldgen plan. |

## Operations

| Document | What it covers |
|---|---|
| [`CONFIG.md`](CONFIG.md) · [`CONFIG-PAPER.md`](CONFIG-PAPER.md) | Server configuration and Paper-compatible settings. |
| [`windows-console.md`](windows-console.md) | Tauri 2 console and Windows GUI. |
| [`manual-checklist.md`](manual-checklist.md) | Checks that require a real Minecraft 26.3 client. |

## Historical notes

These record earlier branches or one-off sessions and are **not** the current work queue.
Check the source and `BACKLOG.md` before acting on them.

| Document | What it covers |
|---|---|
| [`claude-lanes-2026-11-14.md`](claude-lanes-2026-11-14.md) | Historical two-lane ownership split; its plugin API lane was removed on 2026-11-18. |
| [`perf/2026-12-01/README.md`](perf/2026-12-01/README.md) | Five-way comparison and 1.0.0 join/SLP measurements that the 2026-12-02 rerun did not repeat. |
| [`coordinator/remaining-2026-11-11.md`](coordinator/remaining-2026-11-11.md) | Coordinator remaining-work snapshot. |
| [`coordinator/cleanup-2026-11-11.md`](coordinator/cleanup-2026-11-11.md) | Coordinator cleanup snapshot. |
| [`coordinator/orca-4lane.md`](coordinator/orca-4lane.md) | Four-lane Orca split. |
| [`handoff-runtime-worlds-2026-11-11.md`](handoff-runtime-worlds-2026-11-11.md) | Runtime and world lifecycle handoff. |
| [`handoff/`](handoff/) | Older per-lane briefs and status notes (the 2026-11-29 handover above is the exception). |
| [`OPTIMIZATIONS.md`](OPTIMIZATIONS.md) · [`NET-WRITER-OFFLOAD.md`](NET-WRITER-OFFLOAD.md) | Optimization surveys kept for provenance; current optimization notes live in the [release notes](release-notes-v1.0.md). |
| [`release-notes-v0.1.6.md`](release-notes-v0.1.6.md) · [`release-notes-v0.2.1.md`](release-notes-v0.2.1.md) | Historical release notes. |

## Conventions

- Do not add a new "remaining work" list outside `BACKLOG.md`; link to it instead.
- Mark a handoff or coordinator note historical when a later lane supersedes it.
- Keep real-client-only checks in `manual-checklist.md` and label automated test results separately.
