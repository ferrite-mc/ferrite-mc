# Ferrite 1.2.0

> Tick-path optimizations for dense bot loads, plus the full 13-scenario benchmark rerun for
> **Minecraft Java 26.3 (protocol 777)**.

## Performance

- **One pre-framed movement run for dense global tracking.** `GlobalRegion::tick` used to rebuild
  and re-frame every observer's movement delta against every in-range player. At 800 view 10 and
  1,000 view 2 the same bot movement bytes were produced once per observer. The tick input now
  carries one concatenated movement run and a fully covered static observer receives a single
  shared `Outbound::FramedBytes` clone. Non-dense and filtered cases keep the per-pair path.
  `global-tick/entity-tracking` fell **`6.132 → 4.171 ms/tick` (-32.0%)** at 800 view 10 and
  **`9.415 → 8.771 ms/tick` (-6.8%)** at 1,000 view 2.
- **Regions can run tracker jobs concurrently.** The persistent tracker pool held one global
  `run_guard`, so two region schedulers ticking at the same time serialized their tracking jobs
  even when workers were idle. Each caller now owns a `TrackerJobState`; workers claim items tagged
  with that job and a caller waits only for its own slices, with panic and poison propagation kept
  per job. `region-tick/track-entities` fell **`6.405 → 5.943 ms/tick` (-7.2%)** at 800 view 6 and
  **`1.746 → 1.483 ms/tick` (-15.1%)** at 1,000 view 2.
- **Stable ocean sources short-circuit after one chunk lookup.** A source-water fluid tick no
  longer re-reads five neighbouring block states when the cell is an interior ocean source.
  `FluidWorld::is_stable_source_water` has a default implementation and `RegionFluidWorld`
  overrides it with a single chunk-`Arc` lookup; chunk-border sources still take the generic path.
- **Boss bars update only when their condition changes.** The dragon and wither scans now report a
  boolean, and the boss-bar update early-outs when nothing changed instead of rebuilding the
  packet every tick.
- **The benchmark harness reads play frames without copying.** Movement and chunk packets are
  decoded from the read buffer directly, and bot replies are handled without a per-frame
  allocation. This changes measurement overhead, not server behavior.

No protocol, world-format or gameplay change was made in 1.2.0.

Measured on the same 12-vCPU Xeon 8358 host, `--release` with `lto = "fat"`. This release reruns
the **full 13-scenario matrix** plus worldgen, SLP and storage. Raw logs and method:
[`docs/perf/v1.2.0/README.md`](perf/v1.2.0/README.md).

| Scenario | Bots | Avg / `p99` / `p99.9` | Join `p50` / `p99` | Peak RSS | Δ `p99` vs 1.1.4 |
|---|---:|---:|---:|---:|---:|
| fixture · view 16 | 200 | **`17.220 / 37.779 / 43.463 ms`** | `11.92 / 94.97 ms` | `506.7 MiB` | +1.2% |
| fixture · view 6 | 400 | **`11.859 / 33.944 / 42.120 ms`** | `5.22 / 40.79 ms` | `659.4 MiB` | -1.3% |
| fixture · view 6 | 800 | **`17.060 / 39.231 / 63.094 ms`** | `19.28 / 596.41 ms` | `1,249.7 MiB` | -0.8% |
| fixture · view 10 | 400 | **`22.933 / 45.833 / 51.500 ms`** | `8.27 / 90.38 ms` | `728.2 MiB` | -1.5% |
| fixture · view 10 | 800 | **`30.250 / 54.008 / 67.765 ms`** | `42.24 / 1,054.01 ms` | `1,326.6 MiB` | **-0.9%** |
| fixture · view 2 | 1,000 | **`8.896 / 26.728 / 49.734 ms`** | `16.60 / 951.48 ms` | `1,327.8 MiB` | **-11.6%** |
| superflat · view 10 | 400 | **`2.181 / 10.730 / 18.841 ms`** | `4.29 / 32.90 ms` | `344.0 MiB` | +4.0% |
| superflat · view 10 | 100 | **`0.618 / 0.928 / 1.104 ms`** | `3.70 / 13.25 ms` | `137.8 MiB` | +1.4% |
| join storm | 400 | **`5.051 / 18.181 / 22.626 ms`** | `6.85 / 58.61 ms` | `483.7 MiB` | +0.2% |
| still · view 6 | 800 | **`9.367 / 26.992 / 35.699 ms`** | `6.32 / 33.00 ms` | `822.1 MiB` | +11.3% |
| forceload | 400 | **`11.932 / 32.082 / 40.439 ms`** | `5.73 / 35.00 ms` | `664.4 MiB` | **-4.6%** |

**The headline extremal loads improved.** 800 view 10 fell on both average
(`30.633 → 30.250 ms`) and `p99` (`54.501 → 54.008 ms`), 1,000 view 2 cut `p99` by 11.6%
(`30.225 → 26.728 ms`) and average by 3.4%, 800 view 6 cut average by 4.8%
(`17.912 → 17.060 ms`), and 400 view 10 plus forceload also improved their `p99`. The improvement
is not universal: 400 view 6 average rose `11.020 → 11.859 ms`, 800-still `p99` rose
`24.252 → 26.992 ms`, and the superflat rows moved slightly up. Those rows are published as
measured rather than dropped.

The 13 runs all exited `0`, joined every bot and walked to the deadline, at a shared-host 1-minute
load of `5.50–13.35` (1.1.4: `4.12–17.26`). This is **not** a matched-load A/B; single-run deltas
of a few percent are inside the host's run-to-run spread. The 800 view 10 row was sampled seven
times, with all samples retained under `docs/perf/v1.2.0/raw/full/fix800v10[b-g].log`.

Worldgen, SLP and storage code did not change in 1.2.0, so those microbenchmarks keep their 1.1.4
measurements (`81.8 ch/s`, `10,937.0 req/s` pipelined, `.fworld` v3 LZ4 full save `54.86 ms`) and
are not claimed as 1.2.0 improvements.

## Ferrite Bench 1.2.0

- The seven comparison presets now use the published 1.2.0 values (100/400 superflat, 400/800
  view 6, 400/800 view 10, 1,000 view 2, 200 view 16).
- The landing site and the desktop benchmark app read `1.2.0`; leaderboard records are the 13
  scenarios from this rerun.

## Compatibility

- World, player-data and plugin formats are unchanged from 1.1.4; no migration is required.
- The desktop dashboard is built for Windows; headless Linux continues to use the console and the
  WebView dashboard.
- The 1.1.4 benchmark is archived at [`docs/perf/v1.1.4/README.md`](perf/v1.1.4/README.md) for
  comparison.
