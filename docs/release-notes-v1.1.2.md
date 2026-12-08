# Ferrite 1.1.2

> Desktop dashboard, live player controls, persistent pre-generation and a lower-latency
> 1,000-bot tail for **Minecraft Java 26.3 (protocol 777)**.

## Desktop dashboard

- **Plugin tab.** Reads the real `plugins/` directory and each jar's `plugin.yml`/`paper-plugin.yml`:
  name, version, authors, description, icon (`icon.png` from the jar or the plugin data folder),
  runtime (`JVM` / `Rust native`), loaded state, failures and `config.yml` contents. Jars can be
  hot-disabled and hot-enabled through the running JVM host; a jar without a data folder still gets
  an editable `plugins/<name>/config.yml`, created on first save. Manual `Rust 변환` starts
  `ferrite-plugin-convert` on a background thread and the card polls its queued/running/built/
  fallback state.
- **Player tab.** The region tick publishes health, max health, food, saturation, XP, gamemode,
  dimension, position and the 41-slot inventory at 2 Hz per region. Health/food/XP/gamemode,
  individual inventory slots and item counts can be changed from the panel; these run the normal
  server commands (`data merge entity`, `item replace entity`, `gamemode`, `xp`) so validations and
  events still apply. The list refreshes once a second without replacing a field being edited.
- **World tab.** Pre-generation takes an exact chunk origin, a chunk count and a dimension, shows
  generation rate and percent live, and now **persists** every generated chunk. `/pregen from <x> <z>
  <count> [dimension]` exposes the same job in game; `/pregen <radius>` keeps working.
- **Settings.** The GUI edits the values in `ferrite.toml` (validated against the real `Config`
  before writing), exposes difficulty (level.dat + live `/difficulty`), and adds quick command
  buttons for `mspt`, `save-all`, difficulty, time and weather. The full TOML editor remains
  available under advanced settings.
- **Live performance.** The dashboard keeps TPS/MSPT/RSS/CPU/threads, per-stage tick self time and
  pre-generation progress in one 1 Hz event.

## Server fixes

- **Pre-generation actually writes chunks.** The old job called `ChunkGenerator::generate` and
  discarded the result, so `/pregen` produced no region files. It now loads through the
  dimension's `AnvilChunkSource`, flushes generated columns every 256 chunks, and selects the
  nether/end source instead of always labelling an overworld job.
- **Saved health and XP survive relog.** Join used to send `20 HP`, full hunger and `0 XP` even when
  the player data held something else; the join packets now carry the sanitized saved vitals.
- **Player panel freshness.** Each region has its own 500 ms publish window instead of one global
  window that let a busy region starve every other region for seconds. The 41-slot inventory is only
  built on ticks that publish, not on every region tick.
- **Frozen Ocean worldgen** was checked block-for-block against the 26.3 `IcebergFeature` source.
  The remaining difference is 21 blocks across 5 of 81 oracle chunks, all at cross-chunk cutout
  boundaries; the ignored `frozen_ocean_matches_the_26_3_server` diagnostic keeps it reproducible.
- **GUI robustness.** Plugin conversion state now matches cards by canonical path, native cards
  report whether the library is actually loaded, and the player detail panel preserves the focused
  inventory field during the 1 Hz refresh.

## Performance

- Tracking workers now leave two cores free for region ticks, networking and tokio timers (the
  1.1.1 walk timer tail reached `226 ms` with every core busy).
- Live-player snapshots are gated per region before the inventory walk and published at 2 Hz.

Measured on the same 12-vCPU Xeon 8358 host as 1.1.1, `--release` with `lto = "fat"`. Full raw
logs and method: [`docs/perf/v1.1.2/README.md`](perf/v1.1.2/README.md).

| Scenario | Bots | Avg / `p99` | Join `p50` / `p99` | Peak RSS | Received | Δ `p99` |
|---|---:|---:|---:|---:|---:|---:|
| superflat · view 10 | 100 | **`0.600 / 0.913 ms`** | `3.79 / 7.91 ms` | `130.1 MiB` | `2.18 MiB/s` | +7.0% |
| superflat · view 10 | 400 | **`1.805 / 9.184 ms`** | `4.10 / 31.80 ms` | `334.4 MiB` | `32.79 MiB/s` | -26.9% |
| fixture · view 6 | 400 | **`11.570 / 31.901 ms`** | `5.41 / 43.10 ms` | `622.8 MiB` | `50.40 MiB/s` | -4.5% |
| fixture · view 6 | 800 | **`16.068 / 35.888 ms`** | `18.48 / 826.12 ms` | `1,049.4 MiB` | `80.35 MiB/s` | -3.4% |
| fixture · view 10 | 400 | **`23.608 / 43.776 ms`** | `13.02 / 96.71 ms` | `702.4 MiB` | `72.53 MiB/s` | -7.5% |
| fixture · view 10 | 800 | **`32.342 / 59.203 ms`** | `48.43 / 1328.47 ms` | `1,184.3 MiB` | `76.38 MiB/s` | -2.2% |
| fixture · view 2 | 1,000 | **`9.383 / 31.383 ms`** | `19.00 / 1368.53 ms` | `1,106.1 MiB` | `60.77 MiB/s` | -10.5% |

`p99` improved in six of seven scenarios; the 100-bot run is within noise (`0.9 ms` p99 on a
`0.6 ms` average). The 1,000-bot walk timer `p99` fell from `226.3 ms` to `194.2 ms`. Join `p99`
was worse on this busier window for 800 view 10 and 1,000 bots, so no join-speed claim is made.
The host load moved `4.19–13.79`; repeats use the median, and the full caveats are in the report.

## Ferrite Bench 1.1.2

- Comparison cards now cover average/p99 MSPT, join p50/p99, peak RSS, CPU, throughput and the new
  tick p50/p90/p99.9, received MiB and per-bot KiB.
- Start/stop is driven by `bench-started` plus a 12 s watchdog, so a child that never reports
  progress can no longer leave the window at “워커 프로세스를 시작하는 중”.
- Scenario presets (`fix800v2`, `sf1000`, `storm800`) are available in the desktop app.

## Compatibility

- World, player-data and plugin formats are unchanged from 1.1.1; no migration is required.
- The desktop dashboard is built for Windows; headless Linux continues to use the console and the
  WebView dashboard.
