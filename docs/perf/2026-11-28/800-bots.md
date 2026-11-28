# 800-bot rerun after the 2026-11-27 merges — contended host

Two 800-bot runs were taken on 2026-11-28 after the gameplay merges of 2026-11-27, to close the
"rerun the 800-bot measurement" item in `docs/BACKLOG.md`. **They are not valid for comparison.**
The shared host was heavily oversubscribed: `/proc/loadavg` was `21.54 10.74 4.55` on 12 CPUs at
the end of the runs, so the numbers are recorded as raw evidence only. Do not quote them as a
regression or a speedup without a quiet-host repeat.

- Binary: release `target/release/examples/bots`, `lto = "fat"`, `codegen-units = 1`.
- Source: `14b4af17` plus the uncommitted special-crafting and `raids`/`spawn_mobs` changes (none
  of them run in the 800-bot tick path except two boolean rule reads).
- Host: 12-vCPU Xeon Platinum 8358, 62 GiB RAM, Linux.
- `ulimit -n 65535`.

## Run A — walking + forceload (the 2026-11-21 command)

```sh
BOTS_STAGGER_MS=5 BOTS_FORCELOAD=20 BOTS_VIEW=2 \
  target/release/examples/bots 800
```

Raw: `bots-800-after-11-27.txt`.

| World | avg MSPT | p50 MSPT | p99 MSPT | Join p50 / p99 | Peak RSS | CPU | Bot throughput |
|---|---:|---:|---:|---:|---:|---:|---:|
| superflat | 101.691 ms | 103.679 ms | 168.246 ms | 44.5 / 59.3 ms | 652.8 MiB | 885% | 52.08 MiB/s |
| fixture (Anvil) | 105.826 ms | 104.178 ms | 202.687 ms | 44.4 / 63.7 ms | 976.6 MiB | 888% | 55.80 MiB/s |

Both worlds: `800/800` joined and walked, 35 s elapsed, view distance 2.

## Run B — still bots, view 10 (the 2026-11-23 comparison shape)

```sh
BOTS_STILL=1 BOTS_STAGGER_MS=5 BOTS_SETTLE_SECS=10 BOTS_WALK_SECS=40 BOTS_VIEW=10 \
  target/release/examples/bots 800
```

Raw: `bots-800-still-view10.txt`.

| World | avg MSPT | p50 MSPT | p99 MSPT | Join p50 / p99 | Peak RSS | CPU | Bot throughput |
|---|---:|---:|---:|---:|---:|---:|---:|
| superflat | 105.774 ms | 104.230 ms | 172.763 ms | 44.4 / 61.9 ms | 632.0 MiB | 909% | 58.16 MiB/s |
| fixture (Anvil) | 113.333 ms | 109.054 ms | 194.492 ms | 44.4 / 62.0 ms | 888.5 MiB | 918% | 61.62 MiB/s |

Both worlds: `800/800`, 35 s elapsed, view distance 10.

## What can be said

- Joins and RSS stayed healthy under both conditions: p99 joins under 64 ms, peak RSS under 1 GiB.
- `region-tick/players` dominated both runs (~32 s of ~33 s of region time), and
  `global-tick/entity-tracking` took 5.4–6.1 s over the 30 s walk, the same shape as the 2026-11-11
  baseline.
- The absolute MSPT is 2–7x above the 2026-11-23/11-21 rows. With the host at load 21.5, that
  difference cannot be attributed to the code. A repeat on an idle host (load under 2) is the
  remaining measurement; `docs/BACKLOG.md` records it as such.
