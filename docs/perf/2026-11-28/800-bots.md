# 800-bot detailed rerun and the survival-tick regression (2026-11-28)

This pass replaced the earlier contended-only note. It covers 100/200/400/800 bots on a
quiet host, two 800-bot workload shapes, and the A/B bisect that found a **17x per-player
`survival_tick` regression** introduced after 2026-11-25. The regression is fixed in this
branch; both the pre-fix and post-fix numbers are kept below.

## Result

| 800 bots, `view=10`, still | avg | p50 | p90 | p99 | max | join p50 / p99 | RSS | CPU |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| superflat, before fix | 105.628 ms | 103.797 | 131.517 | 174.037 | 198.221 | 44.6 / 61.5 ms | 628.7 MiB | 900.3% |
| superflat, after fix | **6.012 ms** | **5.443** | **6.861** | **20.399** | **36.865** | 44.7 / 61.9 ms | 625.8 MiB | 826.0% |
| fixture, before fix | 106.812 ms | 104.432 | 141.252 | 199.401 | 219.302 | 44.5 / 59.1 ms | 890.3 MiB | 895.2% |
| fixture, after fix | **6.448 ms** | **4.506** | **9.791** | **28.555** | **78.391** | 44.5 / 63.1 ms | 907.2 MiB | 839.3% |

The fix is a **17.5x** reduction on superflat and **16.6x** on fixture at 800 bots. The
400-bot point went from 45.710 / 45.350 ms (superflat / fixture) to **3.225 / 2.981 ms**.

## What was measured

- Ferrite release `examples/bots`, `lto = "fat"`, `codegen-units = 1`. The before-fix runs use
  `4125bc25`; the after-fix runs use the same tree plus the empty-armor fast path and the
  `block_drops` hoist described below.
- Host: 12-vCPU Xeon Platinum 8358, 62 GiB RAM, Linux. `/proc/loadavg` at each run start is
  in the raw files; the quiet runs started between `0.54` and `3.25` (one 100-bot run started
  at `5.46` while the previous run's load average was still decaying).
- `ulimit -n 65535`.
- Still shape: `BOTS_STILL=1 BOTS_SETTLE_SECS=10 BOTS_WALK_SECS=30 BOTS_VIEW=10
  BOTS_STAGGER_MS=5`. Walk shape: `BOTS_STAGGER_MS=5 BOTS_FORCELOAD=20 BOTS_VIEW=2`.
- Server and bot clients share one process, so RSS and CPU include the 800 bot clients. This
  is the same harness shape as the 2026-11-25 E2E table, not the external-bot cross-server
  comparison.

## Regression bisect

The same 400-bot still/view10 command was run against three historical commits in a separate
worktree on the same quiet host:

| Commit | superflat avg / p99 | fixture avg / p99 | RSS (SF / fixture) | CPU |
|---|---:|---:|---:|---:|
| `5e76edd2` (2026-11-23) | 2.558 / 8.682 ms | 2.642 / 16.838 ms | 292 / 487 MiB | 557% |
| `a6eaf3f2` (2026-11-25) | 2.645 / 10.010 ms | 2.387 / 13.752 ms | 315 / 510 MiB | 555-565% |
| `ff791dd4` (2026-11-27) | **44.845 / 58.082 ms** | **43.961 / 57.679 ms** | 323 / 513 MiB | 590-597% |
| fixed HEAD | **3.225 / 8.686 ms** | **2.981 / 12.525 ms** | 329 / 509 MiB | 552-554% |

`ff791dd4` is the first bad commit: `feat(parity): wire remaining 26.3 interactions and
expand Paper API`. Its parent `a6eaf3f2` is clean, so the regression is in that commit's
player survival work, not in the later 2026-11-28 merges.

### Profile

Adding scopes inside `survival_tick` on `ff791dd4` (400 bots, 249,353 calls in the 30 s
sample) split the ~103 us per player:

| Scope | total | per call |
|---|---:|---:|
| `survival/armor` | 8,557 ms | 34.3 us |
| `survival/attributes` | 8,497 ms | 34.1 us |
| `survival-tick` self | 8,598 ms | 34.5 us |
| `survival/environment` | 15 ms | 0.06 us |
| `survival/freeze` | 11 ms | 0.05 us |
| `survival/turtle` | 40 ms | 0.18 us |

`armor` scanned all four worn slots for Respiration, Frost Walker and leather armour;
`attributes` ran `refresh_attributes`, which scanned the same slots again for Depth Strider
and Swift Sneak. Both ran **every tick for every player even when all four slots were empty**,
which is the normal state for a new player and for all bots. `PlayerInventory::revision`
already identifies slot changes, so the values only need recomputing when the inventory
changes; the implemented fast path skips the enchantment scans while every worn slot is
empty. The same pass hoisted the per-player `GameRules` lock in `drop_broken_blocks` to one
read per region tick (`block-drops` had measured 2.37 us/player, about 2.1% of the region tick).

The remaining ~34 us self time is inside the unchanged parts of `survival_tick`; it is not
further decomposed here and is the next place to look if the 400-bot average needs to return
to the 2026-11-23 2.6 ms rather than the current 3.0-3.2 ms.

## 800 bots, walk / view 2 / forceload 20

| World | When | avg | p50 | p90 | p99 | max | RSS | CPU | forceload add mean / p99 |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| superflat | before | 100.337 | 103.641 | 125.379 | 163.964 | 202.055 | 658 MiB | 890% | 185 / 357 ms |
| superflat | before | 104.038 | 104.213 | 137.419 | 196.766 | 206.623 | 629 MiB | 898% | 127 / 323 ms |
| superflat | after | **7.149** | 6.269 | 8.442 | 26.552 | 46.655 | 668 MiB | 827% | 199 / 381 ms |
| superflat | after | **6.588** | 5.808 | 7.793 | 25.232 | 48.911 | 651 MiB | 835% | 198 / 409 ms |
| fixture | before | 105.785 | 104.819 | 136.965 | 209.088 | 223.796 | 966 MiB | 896% | 145 / 335 ms |
| fixture | before | 107.929 | 104.488 | 148.786 | 207.576 | 212.299 | 960 MiB | 904% | 133 / 275 ms |
| fixture | after | **5.921** | 4.473 | 9.630 | 24.619 | 79.157 | 948 MiB | 823% | 188 / 417 ms |
| fixture | after | **6.264** | 4.648 | 9.634 | 27.965 | 54.776 | 940 MiB | 837% | 155 / 297 ms |

All 800/800 joined and walked. After the fix, `forceload add`/`remove` latency is unchanged
within its wide run-to-run spread; the regression was not in the holder path.

## Scaling, still / view 10

One quiet run per point after the fix, and the pre-fix runs that exposed the blow-up:

| Bots | World | Before avg / p99 | After avg / p99 | After RSS | After CPU |
|---:|---|---:|---:|---:|---:|
| 100 | superflat | 9.212 / 11.763 ms | **1.077 / 1.703 ms** | 167 MiB | 51% |
| 100 | fixture | 9.541 / 17.170 ms | **1.266 / 8.577 ms** | 282 MiB | 49% |
| 200 | superflat | 18.257 / 23.754 ms | **1.688 / 2.477 ms** | 202 MiB | 157% |
| 200 | fixture | 18.513 / 27.734 ms | **1.744 / 9.177 ms** | 370 MiB | 151% |
| 400 | superflat | 45.710 / 57.396 ms | **3.225 / 8.686 ms** | 329 MiB | 552% |
| 400 | fixture | 45.350 / 59.033 ms | **2.981 / 12.525 ms** | 509 MiB | 554% |
| 800 | superflat | 105.628 / 174.037 ms | **6.012 / 20.399 ms** | 626 MiB | 826% |
| 800 | fixture | 106.812 / 199.401 ms | **6.448 / 28.555 ms** | 907 MiB | 839% |

Joins stayed at p50 ~44 ms / p99 51-63 ms at every point. Throughput was 2.2 MiB/s at 100
bots and 57-61 MiB/s at 800; bot clients process the same stream, so it is not server-only
network throughput.

## Comparison with the 2026-11-25 E2E table

The 2026-11-25 table reports 400-bot still/view10 at **2.816 / 2.399 ms** (superflat /
fixture) versus the fixed **3.225 / 2.981 ms**. The p99 is slightly better now (8.686 / 12.525
versus 9.483 / 14.556 ms), while the average is 0.4-0.6 ms higher; one observation per point
on a shared host cannot resolve that difference. The important comparison is the 45 ms
pre-fix value for the identical workload, and the clean A/B at `5e76edd2` / `a6eaf3f2`.

The JVM servers were not rerun: the Folia/Leaf/Paper/Purpur jars and their Java 25 world
setup are not in this repository. The 2026-11-23 and 2026-11-25 reports remain the
cross-server references; these numbers are Ferrite-only.

## Limits

- One observation for the post-fix 100/200/400/800 still points; two for the 800 walk shape;
  the pre-fix 800 still shape has three runs (one with a contaminated start load is retained in
  the raw file only). Host load at run start was `0.54-3.25` for the clean runs (one 100-bot run
  started at `5.46` while the previous run's average was still decaying), but the runs themselves
  drive ~8-9 CPUs.
- The bots run in the server process, so CPU and RSS include 800 clients.
- `perf` sampling during the regression showed the server-side region thread waiting or
  sampling little; the scoped timing above is the useful breakdown, not a CPU flame graph.
- The empty-armor fast path fixes the measured regression; the ~34 us of unaccounted
  `survival_tick` self time and a revision-based cache for armoured players remain open.
- The fix is not a substitute for a quiet-host 5-way rerun with the missing competitor
  artifacts.

## Raw data

- `quiet-100/200/400/800-still-view10.txt`, `quiet-800-walk-view2-forceload.txt` — pre-fix,
  quiet host (400 has two runs; its aborted first attempt was removed).
- `old-5e76edd2-400-still-view10.txt`, `bisect-a6eaf3f2-400-still-view10.txt`,
  `bisect-ff791dd4-400-still-view10.txt` — bisect A/B.
- `bisect-ff791dd4-scopes3-400.txt` — the scope breakdown above.
- `fixed-100/200/400/800-still-view10.txt`, `fixed-800-walk-view2-forceload.txt` — post-fix.
- The earlier contended 2026-11-28 runs remain in `bots-800-after-11-27.txt` and
  `bots-800-still-view10.txt`.
