# Ferrite 1.1.3

> Hot-path tightening for crowded regions, a more resilient desktop app, and the full
> 13-scenario benchmark rerun for **Minecraft Java 26.3 (protocol 777)**.

## Performance

- **Entity tracking at crowd scale.** Static observers now scan only moved players inside their
  3×3 cell neighbourhood instead of every mover, the viewer index is built lazily instead of
  paying one hash insert per viewer per region tick, and the visible-chunk bitset picks the cheaper
  of viewer-scan and loaded-chunk-scan per tick. At 1,000 bots this removes the O(players) distance
  check that grew with the crowd.
- **Remote viewer chunk sets are shared copy-on-write.** `track_entities` used to deep-copy a
  remote player's loaded-chunk `HashSet` for every tick it observed that player. The tracker now
  holds an `Arc<FxSet>` and only clones on an actual join/leave/respawn/resize.
- **Command entity publish path.** The six published-entity maps (`entries`, `origins`, `slots`,
  `nbt`, `snapshots`, `equipment`) are one `BTreeMap<Uuid, Published>`, and the region reuses its
  UUID set and payload buffer across ticks instead of allocating a new snapshot each tick. Same
  process, release build, 1,024 entities/tick: `1,572 → 1,496 µs` (**-4.9%**). `BTreeMap`
  iteration order is unchanged, so `/data get entity` and selector output keep their order.
- **Redstone plate probes.** A probe pass deduplicates every distinct feet position instead of only
  consecutive duplicates, and a stationary player is skipped unless a chunk loaded or their feet
  block changed.
- **Smaller tick-path cuts.** Fluid scheduling uses the entry API, a fluid block update in a chunk
  with no viewers is no longer encoded, inhabited time is aggregated once per chunk in regions with
  32+ players, and the shared session/view cache is only written when a value actually changes.
- **Tracker passenger lists** are only cleared when the previous pass published one, removing a
  full entity walk on the common no-vehicles tick.

Measured on the same 12-vCPU Xeon 8358 host, `--release` with `lto = "fat"`. This release reruns
the **full 13-scenario matrix** plus worldgen, SLP and storage. Raw logs and method:
[`docs/perf/v1.1.3/README.md`](perf/v1.1.3/README.md).

| Scenario | Bots | Avg / `p99` / `p99.9` | Join `p50` / `p99` | Peak RSS | Δ `p99` vs 1.1.2 |
|---|---:|---:|---:|---:|---:|
| fixture · view 16 | 200 | **`16.874 / 32.091 / 52.281 ms`** | `11.68 / 67.08 ms` | `520.3 MiB` | -12.5% |
| fixture · view 6 | 400 | **`11.434 / 33.208 / 38.030 ms`** | `5.48 / 40.50 ms` | `664.5 MiB` | +1.3% |
| fixture · view 6 | 800 | **`16.154 / 36.273 / 50.984 ms`** | `20.11 / 998.04 ms` | `1,294.5 MiB` | +1.7% |
| fixture · view 10 | 400 | **`23.027 / 46.868 / 62.343 ms`** | `11.12 / 94.00 ms` | `734.0 MiB` | +2.5% |
| fixture · view 10 | 800 | **`31.244 / 57.850 / 72.625 ms`** | `68.80 / 1,222.49 ms` | `1,325.0 MiB` | **-6.6%** |
| fixture · view 2 | 1,000 | **`9.376 / 27.166 / 52.915 ms`** | `19.83 / 1,284.39 ms` | `1,248.7 MiB` | **-18.8%** |
| superflat · view 10 | 400 | **`2.166 / 10.908 / 17.979 ms`** | `3.88 / 34.26 ms` | `330.6 MiB` | +44.6% |
| superflat · view 10 | 100 | **`0.603 / 1.102 / 2.324 ms`** | `3.69 / 5.74 ms` | `139.9 MiB` | +28.3% |
| join storm | 400 | **`4.878 / 16.632 / 22.143 ms`** | `6.74 / 63.79 ms` | `473.8 MiB` | -12.6% |
| still · view 6 | 800 | **`8.784 / 23.764 / 26.858 ms`** | `6.43 / 43.18 ms` | `840.3 MiB` | -7.1% |

`p99` improved at 800/view 10 (`61.94 → 57.85 ms`), 1,000/view 2 (`33.47 → 27.17 ms`), 800 still
(`25.57 → 23.76 ms`) and 200/view 16 (`36.66 → 32.09 ms`). The small superflat runs moved up
(`400`: `7.54 → 10.91 ms`) on a busier window and are **not** claimed as an improvement. `p99.9`
was worse on several rows while the host's 1-minute load peaked at `16.64`. All 13 runs joined
every bot and walked to the deadline. These are single shared-host runs at load `5.22–16.64`, not
a matched-load A/B; the 1.1.3 report publishes every scenario, including the regressions.
Worldgen reaches `80.1 ch/s` at 12 threads, SLP `11,885.1 req/s` pipelined (`8,916.6` sequential),
`.fworld` v3 LZ4 full save is `53.34 ms` and cold load `0.21 ms`.

## Desktop app

- **The console stays inside the stage.** `view-console` was positioned relative, so it grew with
  the log content and pushed the floating command dock below the window once enough lines arrived.
  It is absolute again: logs scroll behind the glass bars and the dock stays pinned.
- **Reload no longer lies about the server.** A webview reload calls `dashboard_snapshot` and
  restores the running phase and uptime instead of showing a stopped server with an enabled Start
  button.
- **Stop cannot hang the UI.** When the manager thread is already gone, `stop_server` now clears
  the active/stopping flags instead of waiting forever for a `server-stopped` event.
- **Dashboard charts follow height-only resizes** and reset their series on start/stop.
- **Non-finite metrics are ignored** by the chart and history renderers instead of drawing `NaN`.
- **Ferrite Bench remembers its theme and language.** Both are stored in `localStorage` and applied
  before the first paint.
- **Uploads are safe to retry.** Successful world uploads are kept when a later world fails, an
  already-uploaded world is not submitted twice, and `uploadAll` skips only the worlds still
  pending. History rows with missing or non-numeric values render as `—` instead of throwing.
- **Bench child cleanup on every close path.** Alt+F4 and the taskbar close now stop the benchmark
  child process, not only the custom title-bar button. A failed start also clears the queue state
  so the next run is not stuck.

The README preview screenshots were re-rendered from the current `crates/ferrite-server/ui`
frontend.

## Ferrite Bench 1.1.3

- The built-in comparison baselines now use the published 1.1.3 values for the seven standard
  presets (100 superflat, 400 superflat, 400/800 view 6, 400/800 view 10, 1,000 view 2, 200 view 16).
- The ranking panel and version chip read `1.1.3`.

## Compatibility

- World, player-data and plugin formats are unchanged from 1.1.2; no migration is required.
- The desktop dashboard is built for Windows; headless Linux continues to use the console and the
  WebView dashboard.
- The 1.1.2 benchmark is archived at [`docs/perf/v1.1.2/README.md`](perf/v1.1.2/README.md) for
  comparison.
