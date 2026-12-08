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
| fixture · view 16 | 200 | **`17.057 / 37.315 / 46.771 ms`** | `12.05 / 60.05 ms` | `514.2 MiB` | +16.3% |
| fixture · view 6 | 400 | **`11.020 / 34.392 / 45.604 ms`** | `5.52 / 41.00 ms` | `673.3 MiB` | +3.6% |
| fixture · view 6 | 800 | **`17.912 / 39.533 / 52.876 ms`** | `19.33 / 586.30 ms` | `1,245.5 MiB` | +9.0% |
| fixture · view 10 | 400 | **`23.212 / 46.510 / 57.700 ms`** | `12.05 / 96.79 ms` | `736.6 MiB` | -0.8% |
| fixture · view 10 | 800 | **`30.633 / 54.501 / 58.693 ms`** | `40.76 / 942.16 ms` | `1,149.8 MiB` | **-5.8%** |
| fixture · view 2 | 1,000 | **`9.213 / 30.225 / 39.581 ms`** | `14.33 / 1,051.67 ms` | `1,385.1 MiB` | +11.3% |
| superflat · view 10 | 400 | **`2.127 / 10.322 / 18.492 ms`** | `4.04 / 36.09 ms` | `343.3 MiB` | **-5.4%** |
| superflat · view 10 | 100 | **`0.597 / 0.915 / 3.328 ms`** | `3.81 / 8.31 ms` | `137.9 MiB` | **-17.0%** |
| join storm | 400 | **`5.015 / 18.150 / 27.137 ms`** | `7.57 / 65.45 ms` | `487.1 MiB` | +9.1% |
| still · view 6 | 800 | **`9.312 / 24.252 / 28.355 ms`** | `6.91 / 54.86 ms` | `847.8 MiB` | +2.1% |

**The tick-time result is mixed and is not claimed as a speedup.** Seven scenarios improved their
average MSPT (`400 fixture v2` `-8.3%`, `400 fixture v6` `-3.6%`, `800 view 10` `-2.0%`,
`400 superflat` `-1.8%`, `1,000 view 2` `-1.7%`, `forceload` `-1.5%`, `100 superflat` `-1.0%`)
and six were slower, led by `800 view 6` (`+10.9%`) and `100 fixture v2` (`+10.2%`). `p99`
improved on four rows (`100 superflat` `1.102 → 0.915 ms`, `800 view 10`
`57.850 → 54.501 ms`, `400 superflat` `10.908 → 10.322 ms`, `400 view 10`
`46.868 → 46.510 ms`) and worsened on nine, including `200 view 16`
(`32.091 → 37.315 ms`) and `1,000 view 2` (`27.166 → 30.225 ms`).

**Peak RSS moved on the largest runs:** `800 view 10` `1,325.0 → 1,149.8 MiB` (`-13.2%`),
`1,000 view 2` `1,248.7 → 1,385.1 MiB` (`+10.9%`) and `800 view 6`
`1,294.5 → 1,245.5 MiB` (`-3.8%`).

**Join tails fell on all three crowded fixtures.** The `1,000`-bot join `p99` fell
`1,284.39 → 1,051.67 ms` (`-18.1%`), `800 view 10` fell
`1,222.49 → 942.16 ms` (`-22.9%`) and `800 view 6` fell
`998.04 → 586.30 ms` (`-41.3%`). Join latency is dominated by the staggered login burst and
the in-process bot CPU, not tick time, so it is reported separately.

The 13 runs all exited `0`, joined every bot and walked to the deadline, at a shared-host
1-minute load of `4.12–17.26` (1.1.3: `5.22–16.64`). This is **not** a matched-load A/B; the
1.1.3 deltas are context, not a controlled comparison. The earlier 1.1.4 pass is archived at
`docs/perf/v1.1.4/raw/full-contended/`. Worldgen reaches `81.8 ch/s` at 12 threads, SLP
`10,937.0 req/s` pipelined (`8,628.6` sequential), and `.fworld` v3 LZ4 full save is
`54.86 ms` with `0.20 ms` cold load. Those microbenchmarks also moved with host load; no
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
