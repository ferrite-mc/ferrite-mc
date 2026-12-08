# Ferrite 1.1.4

> Chunk-prefetch latency under join storms, plus the full 13-scenario benchmark rerun for
> **Minecraft Java 26.3 (protocol 777)**.

## Performance

- **No shard-lock walk at the prefetch cap.** When the global in-flight limit (1,200 chunks) was
  already full, `prefetch_batch` still walked every remaining coordinate and took a shard write
  lock per miss only to refuse it. A crowded join storm could turn that into a lock convoy inside
  the region tick. The function now returns before the shard passes when the cap is reached.
- **The prefetch watermark advances by accepted work only.** `chunks_tick` used to move the
  watermark to the end of the scanned window even when the source refused the tail, then reset it
  every 20 ticks (one second). It now advances by exactly the prefix the source took, so a refused
  coordinate is retried on the next tick instead of being skipped for up to a second.
- **The readiness scan is always bounded.** With a chunk source present, `chunks_tick` looks at
  the front of the spiral (up to `max(4 × rate, 32)` entries) instead of branching on whether the
  previous prefetch produced a newly ready chunk.
- **Initial join prefetch uses the accepted count** for the first 25 queue entries, matching the
  new watermark semantics.

No tick-stage code, worldgen, protocol or storage format changed in 1.1.4.

Measured on the same 12-vCPU Xeon 8358 host, `--release` with `lto = "fat"`. This release reruns
the **full 13-scenario matrix** plus worldgen, SLP and storage. Raw logs and method:
[`docs/perf/v1.1.4/README.md`](perf/v1.1.4/README.md).

| Scenario | Bots | Avg / `p99` / `p99.9` | Join `p50` / `p99` | Peak RSS | Δ `p99` vs 1.1.3 |
|---|---:|---:|---:|---:|---:|
| fixture · view 16 | 200 | **`17.070 / 34.180 / 44.955 ms`** | `13.12 / 75.09 ms` | `526.2 MiB` | +6.5% |
| fixture · view 6 | 400 | **`11.727 / 34.796 / 39.996 ms`** | `5.53 / 37.72 ms` | `673.2 MiB` | +4.8% |
| fixture · view 6 | 800 | **`16.694 / 33.978 / 40.639 ms`** | `24.97 / 1,426.98 ms` | `1,188.6 MiB` | **-6.3%** |
| fixture · view 10 | 400 | **`23.157 / 46.477 / 70.568 ms`** | `11.77 / 92.53 ms` | `719.6 MiB` | -0.8% |
| fixture · view 10 | 800 | **`32.760 / 61.099 / 67.995 ms`** | `62.42 / 1,096.03 ms` | `1,279.5 MiB` | +5.6% |
| fixture · view 2 | 1,000 | **`9.748 / 29.747 / 41.980 ms`** | `15.58 / 708.76 ms` | `1,223.9 MiB` | +9.5% |
| superflat · view 10 | 400 | **`2.146 / 11.240 / 24.971 ms`** | `4.23 / 51.93 ms` | `358.3 MiB` | +3.0% |
| superflat · view 10 | 100 | **`0.595 / 0.854 / 2.745 ms`** | `3.79 / 9.89 ms` | `139.0 MiB` | **-22.5%** |
| join storm | 400 | **`4.952 / 18.879 / 22.257 ms`** | `6.58 / 79.30 ms` | `496.2 MiB` | +13.5% |
| still · view 6 | 800 | **`9.367 / 26.203 / 36.477 ms`** | `6.63 / 45.03 ms` | `818.0 MiB` | +10.3% |

**The tick-time result is mixed and is not claimed as a speedup.** Five scenarios improved their
average MSPT (`100 superflat` `-1.3%`, `400 superflat` `-0.9%`, `100 fixture v2` `-6.1%`,
`400 fixture v2` `-1.5%`, `forceload` `-0.4%`) and eight were slower, led by `800 still`
(`+6.6%`) and `800 view 10` (`+4.9%`). `p99` improved on five rows, including `100 superflat`
(`1.102 → 0.854 ms`), `800 view 6` (`36.273 → 33.978 ms`) and `forceload`
(`33.379 → 31.004 ms`), and worsened on eight, including `400 join storm`
(`16.632 → 18.879 ms`).

**Peak RSS fell on the largest runs:** `800 view 10` `1,325.0 → 1,279.5 MiB` (`-3.4%`),
`1,000 view 2` `1,248.7 → 1,223.9 MiB` (`-2.0%`) and `800 view 6`
`1,294.5 → 1,188.6 MiB` (`-8.2%`).

**Join tails moved both ways.** The `1,000`-bot join `p99` fell
`1,284.39 → 708.76 ms` (`-44.8%`) and `800 view 10` fell
`1,222.49 → 1,096.03 ms` (`-10.3%`); `800 view 6` rose
`998.04 → 1,426.98 ms` (`+43.0%`). Join latency is dominated by the staggered login burst and
the in-process bot CPU, not tick time, so it is reported separately.

The 13 runs all exited `0`, joined every bot and walked to the deadline, at a shared-host
1-minute load of `4.46–17.69` (1.1.3: `5.22–16.64`). This is **not** a matched-load A/B; the
1.1.3 deltas are context, not a controlled comparison. Worldgen reaches `82.2 ch/s` at 12
threads, SLP `10,413.5 req/s` pipelined (`8,412.5` sequential), and `.fworld` v3 LZ4 full save
is `39.14 ms` with `0.21 ms` cold load. Those microbenchmarks also moved with host load; no
worldgen, SLP or storage change was made and none is claimed.

## Ferrite Bench 1.1.4

- The built-in comparison baselines now use the published 1.1.4 values for the seven standard
  presets (100 superflat, 400 superflat, 400/800 view 6, 400/800 view 10, 1,000 view 2, 200 view 16).
- The landing site and the desktop benchmark app read `1.1.4`; the official leaderboard records
  are the 13 scenarios from this rerun.

## Compatibility

- World, player-data and plugin formats are unchanged from 1.1.3; no migration is required.
- The desktop dashboard is built for Windows; headless Linux continues to use the console and the
  WebView dashboard.
- The 1.1.3 benchmark is archived at [`docs/perf/v1.1.3/README.md`](perf/v1.1.3/README.md) for
  comparison.
