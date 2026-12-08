# Ferrite v1.1.2 (MC 26.3 / Proto 777) — Release Benchmark

Measured on **`v1.1.2`** (2026-12-08) on the same shared 12-vCPU
`Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz`, 62 GiB RAM, Linux, Rust 1.100.0 Edition 2024
`--release` (`lto = "fat"`, `codegen-units = 1`, `mimalloc`). This is the **core seven-scenario
rerun**, not the full 13-scenario matrix: the desktop/plugin/player work does not change the
worldgen, storage or status-listener paths, so those 1.1.1 measurements were not repeated.

Raw logs and machine-readable values: [`raw/`](raw/), [`metrics.json`](metrics.json).

> **Not a matched-load A/B.** The shared host's 1-minute load moved between `4.19` and `13.79`
> across this session (1.1.1: `4.44–16.93`). The five scenarios with repeats (`sf100`, `sf400`,
> `fix400v6`, `fix800v10`, `fix1000`) use the **median of their runs**; the others are single runs.
> All seven runs joined every bot and walked to the deadline. Tail values, especially join `p99`,
> are host-sensitive and are published as measured rather than smoothed.

## 1. Core bot matrix (30 s walk)

| Scenario | Bots | View | Join `p50` / `p99` | Avg MSPT | `p99` MSPT | Max MSPT | Peak RSS | CPU | Received | Δ avg | Δ `p99` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 100 bots · superflat | 100 | 2/10 | 3.79 / 7.91 ms | **0.600 ms** | 0.913 ms | 9.22 ms | 130.1 MiB | 38.7% | 2.18 MiB/s | +9.1% | +7.0% |
| 400 bots · superflat | 400 | 2/10 | 4.10 / 31.80 ms | **1.805 ms** | 9.184 ms | 37.24 ms | 334.4 MiB | 370.4% | 32.79 MiB/s | -16.9% | -26.9% |
| 400 bots · fixture · v6 | 400 | 6/6 | 5.41 / 43.10 ms | **11.570 ms** | 31.901 ms | 55.29 ms | 622.8 MiB | 453.4% | 50.40 MiB/s | -1.6% | -4.5% |
| 800 bots · fixture · v6 | 800 | 6/6 | 18.48 / 826.12 ms | **16.068 ms** | 35.888 ms | 54.14 ms | 1,049.4 MiB | 705.0% | 80.35 MiB/s | -6.9% | -3.4% |
| 400 bots · fixture · v10 | 400 | 10/10 | 13.02 / 96.71 ms | **23.608 ms** | 43.776 ms | 56.64 ms | 702.4 MiB | 660.9% | 72.53 MiB/s | +0.5% | -7.5% |
| 800 bots · fixture · v10 | 800 | 10/10 | 48.43 / 1328.47 ms | **32.342 ms** | 59.203 ms | 65.42 ms | 1,184.3 MiB | 704.5% | 76.38 MiB/s | -0.1% | -2.2% |
| 1,000 bots · fixture · v2 | 1,000 | 2/2 | 19.00 / 1368.53 ms | **9.383 ms** | 31.383 ms | 69.45 ms | 1,106.1 MiB | 674.3% | 60.77 MiB/s | -4.4% | -10.5% |

`p99` improved in six of seven scenarios. The largest tick-tail gains are the 1,000-bot run
(`35.068 → 31.383 ms`, **-10.5%**) and 400-bot superflat (`12.571 → 9.184 ms`, **-26.9%**).
The 100-bot superflat is `0.9 ms` p99 on a `0.6 ms` average, so its `+7%` is six samples and
within run-to-run noise; it is not claimed as a regression or a speedup.

The 1,000-bot walk timer lateness `p99` fell from **226.3 ms** (1.1.1) to **194.2 ms** (median of
two 1.1.2 runs), and the join-phase region tick `p99` was `17.7 ms` (1.1.1: `19.6 ms`).
Join `p99` at 800 view 10 and 1,000 bots rose on this busier window; the 800 view 10 median
(`1,328 ms`) is above 1.1.1's `923 ms`, while the 800 view 6 run improved to `826 ms`. No join
speedup is claimed.

## 2. Delta vs v1.1.1

| Scenario | v1.1.1 avg / `p99` | **v1.1.2 avg / `p99`** | Avg | `p99` | Peak RSS |
|---|---:|---:|---:|---:|---:|
| 100 bots · superflat | `0.550 / 0.853 ms` | **`0.600 / 0.913 ms`** | +9.1% | +7.0% | +0.2% |
| 400 bots · superflat | `2.173 / 12.571 ms` | **`1.805 / 9.184 ms`** | -16.9% | -26.9% | -1.2% |
| 400 bots · fixture · v6 | `11.760 / 33.412 ms` | **`11.570 / 31.901 ms`** | -1.6% | -4.5% | -4.7% |
| 800 bots · fixture · v6 | `17.250 / 37.154 ms` | **`16.068 / 35.888 ms`** | -6.9% | -3.4% | +2.6% |
| 400 bots · fixture · v10 | `23.502 / 47.306 ms` | **`23.608 / 43.776 ms`** | +0.5% | -7.5% | +0.1% |
| 800 bots · fixture · v10 | `32.389 / 60.508 ms` | **`32.342 / 59.203 ms`** | -0.1% | -2.2% | +0.7% |
| 1,000 bots · fixture · v2 | `9.818 / 35.068 ms` | **`9.383 / 31.383 ms`** | -4.4% | -10.5% | +1.6% |

## 3. What changed

- **Tracking workers leave two cores free** for region ticks, networking and tokio timers instead
  of taking every core at 1,000 bots. This targets the `p99`/timer tail, not average throughput.
- **Live-player snapshots are gated per region before the 41-slot inventory walk**, so a region
  builds that snapshot at 2 Hz instead of 20 Hz and a busy region no longer starves the others.
- The remaining stage costs are unchanged and still dominated by entity ticking, entity tracking
  and redstone/gravity; see the 1.1.1 report for the full subsystem breakdown.

### 400 bots · fixture · view 6 (701 ticks, self time)

| Scope | Self ms | Calls | µs/call |
|---|---:|---:|---:|
| `region-tick/entities` | 2187.3 | 701 | 3120.3 |
| `region-tick/track-entities` | 2010.3 | 701 | 2867.8 |
| `global-tick/entity-tracking` | 1232.4 | 701 | 1758.1 |
| `region-tick/gravity-redstone` | 957.0 | 701 | 1365.1 |
| `region-tick/players` | 909.4 | 701 | 1297.3 |
| `region-tick/buttons-and-block-updates` | 541.9 | 701 | 773.0 |
| `region-tick/finish` | 442.6 | 701 | 631.4 |
| `region-random` | 526.9 | 701 | 751.7 |

## 4. Reproduce

```sh
cargo build --release -p ferrite-bench --bin ferrite-bench
ulimit -n 65535

BOTS_ONLY_SUPERFLAT=1 BOTS_SERVER_VIEW=2 BOTS_VIEW=10 BOTS_STAGGER_MS=2 \
  BOTS_WALK_SECS=30 BOTS_SEND_QUEUE_BYTES=16777216 target/release/ferrite-bench 100
BOTS_ONLY_SUPERFLAT=1 BOTS_SERVER_VIEW=2 BOTS_VIEW=10 BOTS_STAGGER_MS=2 \
  BOTS_WALK_SECS=30 BOTS_SEND_QUEUE_BYTES=16777216 target/release/ferrite-bench 400
BOTS_ONLY_FIXTURE=1 BOTS_SERVER_VIEW=6 BOTS_VIEW=6 BOTS_STAGGER_MS=5 \
  BOTS_WALK_SECS=30 BOTS_SEND_QUEUE_BYTES=16777216 target/release/ferrite-bench 400
BOTS_ONLY_FIXTURE=1 BOTS_SERVER_VIEW=6 BOTS_VIEW=6 BOTS_STAGGER_MS=5 \
  BOTS_WALK_SECS=30 BOTS_SEND_QUEUE_BYTES=16777216 target/release/ferrite-bench 800
BOTS_ONLY_FIXTURE=1 BOTS_SERVER_VIEW=10 BOTS_VIEW=10 BOTS_STAGGER_MS=5 \
  BOTS_WALK_SECS=30 BOTS_SEND_QUEUE_BYTES=16777216 target/release/ferrite-bench 400
BOTS_ONLY_FIXTURE=1 BOTS_SERVER_VIEW=10 BOTS_VIEW=10 BOTS_STAGGER_MS=5 \
  BOTS_WALK_SECS=30 BOTS_SEND_QUEUE_BYTES=16777216 target/release/ferrite-bench 800
BOTS_ONLY_FIXTURE=1 BOTS_SERVER_VIEW=2 BOTS_VIEW=2 BOTS_STAGGER_MS=5 \
  BOTS_WALK_SECS=30 BOTS_SEND_QUEUE_BYTES=16777216 target/release/ferrite-bench 1000
```

## 5. Limits

- Shared host, no CPU pinning, no simultaneous v1.1.1/v1.1.2 A/B; load moved `4.19 → 13.79`.
- Five scenarios have one run; their deltas include run-to-run noise.
- Worldgen, SLP and storage microbenchmarks were not rerun for 1.1.2. The 1.1.1 values remain the
  latest published numbers for those subsystems: [`../v1.1.1/README.md`](../v1.1.1/README.md).
- The desktop dashboard was compiled for Windows GNU but not run on a Windows host in this session.
