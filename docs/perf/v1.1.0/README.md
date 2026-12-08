# Ferrite v1.1.0 (MC 26.3 / Proto 777) — Release Benchmark

Measured on `v1.1.0` (2026-12-08) on the shared 12-vCPU `Intel(R) Xeon(R) Platinum 8358 CPU @
2.60GHz`, 62 GiB RAM, Linux, Rust 1.100.0 Edition 2024 `--release` (`lto = "fat"`).
Raw logs and the worldgen CSV live in [`raw/`](raw/).

**The host was shared.** The 1-minute load was `5.03` before the matrix, `11.4` after the
microbenchmarks, and `19.51` after the 1,000-bot run (the in-process bots themselves are most of
that). Absolute values move between sessions; the v1.0.9 column below is the previous release's
report, not a simultaneous A/B.

## What v1.1.0 changes

- **No server tick-path changes.** The release is the benchmark app/site/hub work plus one CI fix.
  Any movement in this matrix is run-to-run variance, not a claimed optimization.
- **Benchmark harness parity.** `worldgen_bench` and `status_load` now set `mimalloc` as their
  global allocator, exactly like `ferrite-server` and the bot harness. Earlier worldgen/SLP
  numbers were measured with the system allocator, so they understated what ships.

## Matrix vs v1.0.9

| Scenario | v1.0.9 avg / `p99` | **v1.1.0 avg / `p99`** | v1.1.0 peak RSS |
|---|---:|---:|---:|
| 100 bots · Superflat | `0.602 / 1.147 ms` | **`0.590 / 0.858 ms`** | `136.5 MiB` |
| 400 bots · Superflat | `2.064 / 9.446 ms` | **`1.835 / 11.265 ms`** | `339.2 MiB` |
| 400 bots · Fixture view 6 | `11.36 / 31.85 ms` | **`11.40 / 32.31 ms`** | `616.2 MiB` |
| 800 bots · Fixture view 6 | `16.34 / 32.79 ms` | **`17.14 / 36.94 ms`** | `989.7 MiB` |
| 800 bots · Fixture view 10 | `32.30 / 61.50 ms` | **`32.19 / 56.60 ms`** | `1,072.8 MiB` |
| 1,000 bots · Fixture view 2 | `9.04 / 27.93 ms` | **`9.67 / 29.23 ms`** | `1,113.9 MiB` |

All six runs joined every bot and walked to the deadline. The 800/view-10 average is flat while
its `p99` improved by `4.9 ms`; the 800/view-6 average rose `4.9%` with the host already at load
`~12`, and the 1,000-bot average rose `7.0%` while peak RSS fell `55 MiB`. Nothing here is
attributed to a code change.

## Throughput

| Scenario | v1.0.9 received | **v1.1.0 received** | Delta |
|---|---:|---:|---:|
| 800 bots · view 10 | `77.78 MiB/s` | **`78.11 MiB/s`** | `+0.4%` |
| 800 bots · view 6 | `75.54 MiB/s` | **`76.89 MiB/s`** | `+1.8%` |
| 1,000 bots · view 2 | `57.03 MiB/s` | **`64.46 MiB/s`** | **`+13.0%`** |
| 400 bots · Fixture view 6 | `50.62 MiB/s` | **`50.28 MiB/s`** | `-0.7%` |
| 400 bots · Superflat | `32.79 MiB/s` | **`32.79 MiB/s`** | `0.0%` |

The 1,000-bot throughput gain (+13%) is the largest movement in this report. With no server
send-path change between the tags and a shared host at a different load, it is reported as a
measurement, not as a regression fix.

## Pure-Rust worldgen and status listener

| Metric | v1.0.9 | **v1.1.0** |
|---|---:|---:|
| Overworld 1T / 4T / 12T | `15.1 / 50.2 / 85.9 ch/s` | **`15.3 / 51.0 / 82.0 ch/s`** |
| Overworld dimension, 12T | `77.8 ch/s` | **`74.7 ch/s`** |
| Nether dimension, 12T | `191.6 ch/s` | **`190.5 ch/s`** |
| End dimension, 12T | `1,433.9 ch/s` | **`1,439.5 ch/s`** |
| SLP sequential / pipelined | `7,930.2 / 10,917.8 req/s` | **`8,407.4 / 11,818.3 req/s`** |

Worldgen at 12T measured `82.0 ch/s` (range `81.1–82.4`), inside the v1.0.9 run's
`85.9`/`81.1` spread. The SLP numbers are `6%`/`8%` higher, consistent with a quieter moment on
the shared host. The report keeps both readings and does not claim a worldgen speedup: the only
change on that path is the allocator used by the benchmark binary.

## Reproduce

```sh
cargo build --release -p ferrite-server --example worldgen_bench --example status_load
cargo build --release -p ferrite-bench --bin ferrite-bench

target/release/examples/worldgen_bench docs/perf/v1.1.0/raw/worldgen.csv
SLP_PIPELINE=1 target/release/examples/status_load 2000
BOTS_ONLY_FIXTURE=1 BOTS_WALK_SECS=30 BOTS_SERVER_VIEW=10 BOTS_VIEW=10 \
  BOTS_STAGGER_MS=5 BOTS_SEND_QUEUE_BYTES=16777216 target/release/ferrite-bench 800
```

Raw logs: [`raw/`](raw/). Previous release: [`../v1.0.9/README.md`](../v1.0.9/README.md).
