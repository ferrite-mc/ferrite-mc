# Ferrite v1.0.9 — Extreme-Load Benchmark Report

Measured on `v1.0.9` (2026-12-07/08) on a shared 12-vCPU Xeon 8358, 62 GiB RAM, Linux
(`--release`, `lto = "fat"`, `codegen-units = 1`). Raw harness outputs live in [`raw/`](raw/) and
the parsed aggregate in [`metrics.json`](metrics.json).

This is a full rerun of the v1.0.6 matrix: 100–1,000 walking bots at server view 2, view 6/10/16
runs with a 16 MiB send queue, the default 2 MiB slow-client policy, a 1 ms join storm, an idle
baseline, and `/forceload` cycles. Bots execute in-process on the same 12 vCPUs, so CPU and RSS
include the clients.

**The host was shared.** The 1-minute load was `4.54` before the bot matrix, `8.7–17.5` during the
extreme runs (the in-process bots themselves contribute most of that), and `10.9` when the
microbenchmarks finished. Per-run load is recorded in [`raw/`](raw/) and the whole matrix ran in
one session, so the v1.0.9 rows are comparable with each other; cross-release rows were measured in
earlier sessions and are affected by the same host variance.

## Full Run Matrix (`v0.5.0 → v1.0.0 → v1.0.5 → v1.0.6 → v1.0.9`)

| Scenario | `v0.5.0` Avg | `v1.0.0` Avg | `v1.0.5` Avg / `p99` | `v1.0.6` Avg / `p99` | **`v1.0.9` Avg / `p99`** | `v1.0.6 → v1.0.9` | Peak RSS | Outcome |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| **100 bots · view 2** | `2.33 ms` | `2.19 ms` | `2.00 / 12.62 ms` | `1.97 / 9.62 ms` | **`1.85 / 10.58 ms`** | `-6.1% / +10.0%` | **`209 MiB`** | 100/100 walked |
| **200 bots · view 2** | `2.75 ms` | `2.70 ms` | `2.73 / 12.63 ms` | `2.36 / 12.69 ms` | **`2.48 / 12.20 ms`** | `+5.1% / -3.9%` | **`253 MiB`** | 200/200 walked |
| **400 bots · view 2** | `4.81 ms` | `4.61 ms` | `4.13 / 15.26 ms` | `4.37 / 15.34 ms` | **`4.19 / 14.63 ms`** | `-4.1% / -4.6%` | **`483 MiB`** | 400/400 walked |
| **600 bots · view 2** | `7.60 ms` | `6.95 ms` | `6.28 / 21.67 ms` | `5.66 / 19.86 ms` | **`6.83 / 25.39 ms`** | `+20.7% / +27.9%` | **`612 MiB`** | 600/600 walked |
| **800 bots · view 2** | `9.29 ms` | `7.71 ms` | `7.39 / 22.84 ms` | `7.67 / 26.78 ms` | **`7.44 / 25.10 ms`** | `-3.0% / -6.3%` | **`1,055 MiB`** | 800/800 walked |
| **1,000 bots · view 2** | `9.48 ms` | `10.63 ms` | `8.67 / 27.00 ms` | `8.71 / 28.78 ms` | **`9.04 / 27.93 ms`** | `+3.8% / -2.9%` | **`1,169 MiB`** | **1,000/1,000 walked** |
| **800 bots · 1 ms storm** | `8.37 ms` | `8.82 ms` | `7.36 / 28.15 ms` | `7.65 / 26.95 ms` | **`8.28 / 28.29 ms`** | `+8.3% / +5.0%` | **`851 MiB`** | 800/800 walked |
| **800 bots · idle (view 2)** | `4.95 ms` | `4.49 ms` | `3.43 / 17.79 ms` | `3.68 / 18.70 ms` | **`3.94 / 17.32 ms`** | `+7.1% / -7.4%` | **`433 MiB`** | 800/800 joined |
| **400 bots · view 6 · 16 MiB** | `14.21 ms` | `14.54 ms` | `11.35 / 32.28 ms` | `11.21 / 32.62 ms` | **`11.36 / 31.84 ms`** | `+1.4% / -2.4%` | **`630 MiB`** | 400/400 walked |
| **800 bots · view 6 · 16 MiB** | `22.15 ms` | `22.19 ms` | `16.87 / 40.60 ms` | `16.31 / 36.54 ms` | **`16.34 / 32.79 ms`** | `+0.2% / -10.3%` | **`1,003 MiB`** | 800/800 walked |
| **800 bots · view 6 · 2 MiB** | `8.18 ms` | `8.37 ms` | `6.47 / 21.22 ms` | `5.87 / 21.25 ms` | **`5.98 / 12.31 ms`** | `+1.8% / -42.1%` | **`315 MiB`** | **163/800 survived** (slow-client policy) |
| **400 bots · view 10 · 16 MiB** | `38.48 ms` | `38.83 ms` | `35.13 / 63.19 ms` | `33.93 / 64.20 ms` | **`23.52 / 45.01 ms`** | **`-30.7% / -29.9%`** | **`717 MiB`** | 400/400 walked |
| **800 bots · view 10 · 16 MiB** | `58.50 ms` | `51.84 ms` | `47.62 / 79.24 ms` | `46.43 / 81.02 ms` | **`32.30 / 61.50 ms`** | **`-30.4% / -24.1%`** | **`1,165 MiB`** | **800/800 walked (sub-50 ms)** |
| **200 bots · view 16 · 16 MiB** | `27.66 ms` | `25.36 ms` | `25.22 / 46.73 ms` | `25.23 / 44.70 ms` | **`17.25 / 37.68 ms`** | **`-31.6% / -15.7%`** | **`534 MiB`** | 200/200 walked |
| **400 bots · view 10 · forceload** | `38.13 ms` | `37.73 ms` | `35.04 / 62.09 ms` | `34.63 / 60.17 ms` | **`23.90 / 48.54 ms`** | **`-31.0% / -19.3%`** | **`708 MiB`** | 400/400 walked |

All runs used `BOTS_WALK_SECS=30`; the 16 MiB rows raised `network.send-queue-bytes` so the run
measured tick cost rather than the slow-client policy. The 2 MiB row keeps the default budget and
reports how many clients survive the view-6 burst.

## What moved and what did not

- **High view distances improved by about 30%.** `800 bots · view 10` fell from `46.43` to
  `32.30 ms` and `200 bots · view 16` from `25.23` to `17.25 ms`; `400 bots · view 10` and the
  `/forceload` variant moved by the same amount. This matches the v1.0.9 `chunks_tick` change:
  the streamer now inspects a bounded window of the spiral queue instead of looking up all
  ~1,200 prefetched chunks for every viewer every tick. View 2/6 runs have far less prefetched
  work and stayed flat, which is the expected shape for that fix.
- **600 bots is a reproducible regression.** `5.66 → 6.83 ms` (`p99 19.86 → 25.39 ms`) in the
  matrix, and a back-to-back repeat measured `6.95 / 24.69 ms`. This is not explained by the
  high-view change and is reported rather than claimed away.
- **Memory is higher from 400 bots up.** Peak RSS rose `+112 MiB` at 400, `+264 MiB` at 800 and
  `+246 MiB` at 1,000 against v1.0.6. The locator now keeps four receiver-sharded pair maps and
  allocates an `Arc<[u8]>` frame per changed pair; the 2026-12-07 A/B already measured the same
  direction (`+47 MiB` at 400). RSS at 600 (`612` vs `557 MiB`) and at view 10 (`1,165` vs
  `1,077 MiB`) moved much less. A persistent shard pool and a smaller per-pair entry are the
  follow-ups; this report does not claim the increase is bounded or free.
- **Small runs pay a fixed cost.** 100 bots at view 2 average `1.85 ms` (better than v1.0.6),
  but the plain 100-bot superflat run in the companion report pays about `+0.07–0.09 ms` per tick
  because the four scoped locator workers are spawned every tick below 512 players. Absolute
  cost is small; it is visible at `0.5 ms` ticks.
- **The 2 MiB slow-client policy is doing its job.** It dropped 637 of 800 view-6 clients while
  keeping `p99` at `12.31 ms`; the 16 MiB run kept all 800 at `16.34 ms` average. The survival
  count is not a target — it is what the default budget is designed to protect.

## Method

```sh
ulimit -n 65535
BOTS_ONLY_FIXTURE=1 BOTS_VIEW=<v> BOTS_SERVER_VIEW=<v> BOTS_WALK_SECS=30 \
  BOTS_STAGGER_MS=5 BOTS_SEND_QUEUE_BYTES=16777216 \
  ./target/release/ferrite-bench <bots>
```

The storm row uses `BOTS_STAGGER_MS=1`, the idle row adds `BOTS_STILL=1`, the 2 MiB row omits
`BOTS_SEND_QUEUE_BYTES`, and the forceload row adds `BOTS_FORCELOAD=10`. Every run reports its
`workload:` line in [`raw/`](raw/), including join counts, send-queue size, elapsed time and the
1-minute load sampled after the run.

## Limitations

- One run per scenario except the 600-bot repeat; the host is shared and was loaded throughout.
  Absolute MSPT moves between sessions, so only within-session and directionally consistent
  comparisons are treated as signal.
- The 256–511-player band where the locator samples at 10 Hz was not benchmarked.
- The 800-bot view-6 2 MiB row is a policy test, not a capacity target.
- Windows, the Tauri UI and a real GPU were not exercised on this Linux host.

Raw logs: [`raw/`](raw/) · parsed metrics: [`metrics.json`](metrics.json).
