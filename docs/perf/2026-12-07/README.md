# Locator-bar sharding — A/B report (2026-12-07)

Commit `bd3443d8` (`perf(locator): shard waypoint sync, batch per viewer, and sample mid-size
servers`) shards the locator bar's per-pair `sent` state by receiver, syncs the shards in parallel
below 512 players, batches the sender-ordered frames per receiver (`Outbound::Batch`), and samples
the bar at 10 Hz between 256 and 512 players. At 512+ the shards sync sequentially and packets go
out individually, because the burst already saturates the writers there.

This report records what the change does and does not show. Raw logs are next to this file in
[`raw/`](raw/).

Machine: `Intel(R) Xeon(R) Platinum 8358` (12 logical CPUs), 62 GiB RAM, Linux, Rust 1.100.0
Edition 2024 `--release` (`lto = "fat"`, `codegen-units = 1`).

**The host is shared and was not quiet.** Sampled 1-minute load averages were `5.23` before round
1 and `14.65` after round 2. Old and new binaries were run back-to-back in both orders so the
prefix comparison stays inside one load window; absolute values still move between runs.

## Method

`target/release/ferrite-bench` built at `bd3443d8` was compared against the released
`ferrite-bench-v1.0.9-ubuntu-x86_64` binary (`v1.0.9`, the parent commit). No other variable
changed. All runs share one process with the bot clients, so MSPT, CPU and RSS include them.

```sh
ulimit -n 65535
# 400 bots, round 1: old then new; round 2: new then old
BOTS_ONLY_SUPERFLAT=1 BOTS_WALK_SECS=20 BOTS_PROBES=0 BOTS_STAGGER_MS=1  <binary> 400
# 800 bots, same orders
BOTS_ONLY_SUPERFLAT=1 BOTS_WALK_SECS=20 BOTS_PROBES=0 BOTS_STAGGER_MS=5 \
  BOTS_SEND_QUEUE_BYTES=16777216 <binary> 800
```

`perf record -F 999 -g --call-graph fp` around the same 400-bot command adds the per-thread CPU
share; the sampling overhead makes those tick numbers slightly pessimistic and they are reported
separately.

## 400 bots (superflat, view 2, 20 s walk)

| Run | Binary | Order | Avg MSPT | MSPT `p99` | Peak RSS | CPU |
|---|---|---:|---:|---:|---:|---:|
| `a` | `v1.0.9` | old first | `1.950 ms` | `12.083 ms` | `290.7 MiB` | `416.8%` |
| `a` | `bd3443d8` | old first | `2.099 ms` | **`9.519 ms`** | `332.0 MiB` | `373.9%` |
| `b` | `bd3443d8` | new first | `2.040 ms` | **`9.061 ms`** | `331.5 MiB` | `384.6%` |
| `b` | `v1.0.9` | new first | `1.944 ms` | `11.790 ms` | `272.6 MiB` | `399.4%` |
| `perf` | `v1.0.9` | old first | `2.054 ms` | `9.635 ms` | `284.7 MiB` | `408.1%` |
| `perf` | `bd3443d8` | old first | `1.744 ms` | **`3.744 ms`** | `350.0 MiB` | `410.9%` |

- **The tail is the reproducible part.** `p99` is lower in all three old→new pairs
  (`12.083 → 9.519`, `11.790 → 9.061`, `9.635 → 3.744 ms`). Median of the three runs:
  `11.790 → 9.061 ms` (**▼ `-23%`**), and the distribution log shows the same shift
  (`p90 1.966 ms`, `max 54.727 ms` on the new run).
- **Average is flat to slightly worse.** Medians `1.950 → 2.040 ms` (**+4.6%**), although the
  perf-wrapped pair went the other way (`2.054 → 1.744 ms`) and the host load rose during round 2.
  This report does not claim an average-MSPT win.
- **CPU drops.** Medians `408.1% → 384.6%` (**-5.8%**) and `perf` attributes the difference to the
  locator thread (below).
- **RSS rises about `47 MiB`** in every pair (`284.7 → 332.0` at the median, **+16.6%**). The
  shards run on `std::thread::scope` workers below 512 players, so each sync pays four fresh
  thread stacks and per-thread allocator arenas. A persistent shard pool is the follow-up.

### Where the locator CPU went (`perf`, 400 bots)

Samples attributed by `comm` over the whole run, self + children:

| Thread | `v1.0.9` | `bd3443d8` |
|---|---:|---:|
| `ferrite-locator` | `21.40%` | **`14.19%`** |
| `ferrite-trackin` (tracking workers) | `0.75%` | `2.76%` |
| `ferrite_bench` | remainder | remainder |

The new locator profile is dominated by `waypoints::sync_shard` (`11.24%`), i.e. the pair scan
itself rather than framing or channel traffic. Raw: [`raw/perf-old-400.log`](raw/perf-old-400.log),
[`raw/perf-new-400.log`](raw/perf-new-400.log).

## 800 bots (superflat, view 2, 20 s walk, 16 MiB send queue)

| Run | Binary | Order | Avg MSPT | MSPT `p99` | Peak RSS | CPU |
|---|---|---:|---:|---:|---:|---:|
| `a` | `v1.0.9` | old first | `2.815 ms` | `12.970 ms` | `573.5 MiB` | `644.4%` |
| `a` | `bd3443d8` | old first | `3.116 ms` | `15.480 ms` | `876.4 MiB` | `650.6%` |
| `b` | `bd3443d8` | new first | `2.906 ms` | `12.587 ms` | `879.6 MiB` | `634.2%` |
| `b` | `v1.0.9` | new first | `2.978 ms` | `12.447 ms` | `728.9 MiB` | `653.7%` |

At this size the shards run on the locator thread and packets are sent individually, so the code
path matches `v1.0.9` apart from the sharded maps and `Arc<[u8]>` frames. The averages
(`2.897 → 3.011 ms`) and tails (`12.709 → 14.034 ms`) move in opposite directions in the two
orders, inside the `12.4–15.5 ms` `p99` spread these four runs show. **No 800-bot tick claim is
made.** RSS is consistently higher (`+19%` and `+53%` against the two old runs, whose own spread
is `573.5–728.9 MiB`), which is worth a separate look before the shard pool work.

All runs joined and walked to the deadline (`400/400`, `800/800`).

## What this report does not cover

- The 512+ sequential path is measured only at 800 bots; 1,000-bot and fixture-world runs were
  not repeated.
- The host was busy for the whole session; a quiet-host rerun of the 400-bot average and of the
  800-bot RSS is still needed before quoting these as absolute numbers.
- `waypoints::update_interval` caps 256–512-player servers at 10 Hz; that band was not benchmarked
  (no run in the 256–511 range).
