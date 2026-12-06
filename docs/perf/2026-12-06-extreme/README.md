# Ferrite (MC 26.3) — extreme-load report (2026-12-06)

This is the follow-up to the [2026-12-06 benchmark report](../2026-12-06/README.md):
100 → 1,000 bots, join storms, real server view distances, idle-vs-walking load and a
`/forceload` command storm. Raw logs are committed in [`raw/`](raw/), the machine-readable
aggregate in [`metrics.json`](metrics.json), and the charts are rendered from those files by
[`tools/bench_extreme_2026_12_06.py`](../../../tools/bench_extreme_2026_12_06.py).

Machine: `Intel(R) Xeon(R) Platinum 8358` (12 logical CPUs), 62 GiB RAM, Linux, Rust 1.100.0,
`--release` (`lto = "fat"`, `codegen-units = 1`). **The host is shared.** Sampled 1-minute load
averages were `5.67` at the start and `16.01` at the end of the session (`raw/env.txt`).
The bot process shares the CPU with the in-process server, so CPU, RSS and timer lateness include
the bots themselves. Treat absolute values as indicative; compare rows inside this page.

## What changed in the harness

Two measurement problems had to be fixed before an extreme run meant anything:

1. **The server view distance was hardcoded to 2.** Earlier `bots` runs set `BOTS_VIEW=10`, but
   that only sets the client's reported view. The in-process server used `view_distance: 2`
   (25 chunks) for every run, so the old "view=10" label described the client, not the streamed
   radius. The harness now reads `BOTS_SERVER_VIEW` and prints both `server_view` and `client_view`.
2. **Clients parked at a barrier without reading.** The old join barrier stopped every bot from
   draining its socket until all bots had joined. With a real view radius the 2 MiB outbound budget
   overflowed during the join and the server disconnected clients as slow. Bots now start reading
   and walking immediately; the join phase ends when the last client arrives. A barrier inside a
   read `select!` was also not safe to cancel, which released the old barrier early in one run.

New knobs: `BOTS_SERVER_VIEW`, `BOTS_SEND_QUEUE_BYTES`, `BOTS_WALK_SECS`, `BOTS_STILL`.

## Method

All runs use the fixture world (`vanilla/26.3/fixture-world/world`), 30 s walk, `BOTS_PROBES=0`,
`BOTS_ONLY_FIXTURE=1`, and `max_players = bots + 2`. The join stagger is 5 ms unless stated.
"View" below is the server radius; a radius of `v` streams `(2v+1)²` chunks (view 2 = 25,
view 6 = 169, view 10 = 441, view 16 = 1,089).

| Scenario | Bots | View | Queue | Stagger | Other |
|---|---:|---:|---:|---:|---|
| scaling | 100 / 200 / 400 / 600 / 800 / 1,000 | 2 | 2 MiB | 5 ms | walk |
| join storm | 800 | 2 | 2 MiB | 1 ms | walk |
| idle floor | 800 | 2 | 2 MiB | 1 ms | `BOTS_STILL=1` |
| view curve | 400 | 2 / 6 / 10 | 16 MiB | 5 ms | walk |
| view curve | 800 | 2 / 6 / 10 | 16–32 MiB | 5 ms | walk |
| wide view | 200 | 16 | 32 MiB | 5 ms | walk |
| slow-client policy | 800 | 6 | 2 MiB | 5 ms | walk |
| command storm | 400 | 10 | 16 MiB | 5 ms | `BOTS_FORCELOAD=8` |

High-view runs raise the per-connection budget to 16–32 MiB so they measure tick cost rather than
the default slow-client policy; the 2 MiB row is kept separately.

## 1. Scaling to 1,000 bots (view 2)

![Scaling to 1,000 bots](extreme-scaling.png)

| Bots | Joined / walked | Join phase | Join p50 / p99 | Avg / p99 / max MSPT | RSS | CPU |
|---:|---:|---:|---:|---:|---:|---:|
| 100 | 100 / 100 | `0.50 s` · 200/s | `3.8 / 19.0 ms` | **`2.33`** / `11.10` / `19.83 ms` | `198 MiB` | `46%` |
| 200 | 200 / 200 | `1.00 s` · 200/s | `4.0 / 12.9 ms` | **`2.75`** / `14.28` / `27.10 ms` | `236 MiB` | `148%` |
| 400 | 400 / 400 | `2.00 s` · 200/s | `4.3 / 28.1 ms` | **`4.81`** / `18.05` / `30.95 ms` | `431 MiB` | `398%` |
| 600 | 600 / 600 | `3.10 s` · 194/s | `4.9 / 119.3 ms` | **`7.60`** / `26.57` / `44.77 ms` | `587 MiB` | `664%` |
| 800 | 800 / 800 | `4.56 s` · 176/s | `6.9 / 604.1 ms` | **`9.29`** / `31.75` / `55.03 ms` | `853 MiB` | `689%` |
| 1,000 | 1,000 / 1,000 | `5.96 s` · 168/s | `13.2 / 895.8 ms` | **`9.48`** / `36.53` / `71.15 ms` | `1,046 MiB` | `680%` |

At 25 chunks per player, 1,000 bots still average under 10 ms per tick, with a `36.53 ms` p99 and a
single `71.15 ms` worst tick. The curve flattens between 800 and 1,000, but the 1,000-bot run also
started at a higher host load (`13.85` vs `10.05`), so this is not evidence that the extra 200
clients are free. The join tail grows sharply: `p99` goes `28 → 604 → 896 ms` from 400 to 1,000.

## 2. View distance is the cliff

![View distance and queue policy](extreme-views.png)

| Bots | View | Chunks | Avg / p99 / max MSPT | Join p50 / p99 | RSS | CPU |
|---:|---:|---:|---:|---:|---:|---:|
| 400 | 2 | 25 | **`4.81`** / `18.05` / `30.95 ms` | `4.3 / 28.1 ms` | `431 MiB` | `398%` |
| 400 | 6 | 169 | **`14.21`** / `42.14` / `79.42 ms` | `5.1 / 40.0 ms` | `524 MiB` | `515%` |
| 400 | 10 | 441 | **`38.48`** / `67.00` / `86.85 ms` | `7.2 / 72.3 ms` | `659 MiB` | `677%` |
| 800 | 2 | 25 | **`9.29`** / `31.75` / `55.03 ms` | `6.9 / 604.1 ms` | `853 MiB` | `689%` |
| 800 | 6 | 169 | **`22.15`** / `57.39` / `78.79 ms` | `28.2 / 666.7 ms` | `966 MiB` | `734%` |
| 800 | 10 | 441 | **`58.50`** / `105.55` / `119.01 ms` | `48.7 / 728.3 ms` | `1,088 MiB` | `753%` |
| 200 | 16 | 1,089 | **`27.66`** / `47.98` / `66.60 ms` | `14.7 / 72.7 ms` | `511 MiB` | `362%` |

At 800 bots and view 10 the server misses the 20 TPS budget: `58.50 ms` average, `105.55 ms` p99,
and only **486 tick samples in 30 s (16.2 TPS)**. 400 bots at view 10 average `38.48 ms` with a
`67.00 ms` p99 — under budget on average, but one tick in a hundred is over it. View 16 at 200 bots
(`27.66 ms`) is cheaper than view 10 at 400 because the player count dominates fan-out.

**Slow-client policy.** At 800 bots, view 6 and the default 2 MiB queue, only **208 / 800** clients
finished the walk; the other 592 were disconnected when their outbound budget overflowed. Raising
the budget to 16 MiB kept **800 / 800** at `22.15 ms` average. The 2 MiB run's lower average
(`8.18 ms`) is not a speedup: it is the tick after most clients were gone.

## 3. Join storms

![Join storms](extreme-joins.png)

| Scenario | Bots | Stagger | Join phase | Join/s | Join p50 / p99 | Avg / p99 / max MSPT |
|---|---:|---:|---:|---:|---:|---:|
| steady | 800 | 5 ms | `4.56 s` | 176/s | `6.9 / 604.1 ms` | `9.29` / `31.75` / `55.03 ms` |
| storm | 800 | 1 ms | **`1.34 s`** | **595/s** | `22.4 / 549.0 ms` | `8.37` / `30.07` / `64.07 ms` |
| 1,000 | 1,000 | 5 ms | `5.96 s` | 168/s | `13.2 / 895.8 ms` | `9.48` / `36.53` / `71.15 ms` |
| idle (`STILL=1`) | 800 | 1 ms | `0.91 s` | 884/s | `12.4 / 155.7 ms` | `4.95` / `21.77` / `80.15 ms` |

Compressing the 800-bot arrival from 4.56 s to **1.34 s** (595 joins/s) costs `15.5 ms` at the join
median (`6.9 → 22.4 ms`) but does not move the tick tail (`p99 31.75 → 30.07 ms`); both runs kept
800/800. With the clients idle, the same 800-bot population costs `4.95 ms` average (`89%` CPU)
versus `9.29 ms` walking (`689%` CPU): movement and entity tracking roughly double the tick.

## 4. Command storm (`/forceload`)

During the 400-bot / view-10 walk, eight cycles of `forceload add 256 chunks` plus
`forceload remove all` measured:

| Operation | Cycles | Mean | p99 | Max |
|---|---:|---:|---:|---:|
| `forceload add 256 chunks` (16×16) | 8 | **`5.620 ms`** | `13.112 ms` | `26.009 ms` |
| `forceload remove all` | 8 | `2.438 ms` | `2.252 ms` | `12.399 ms` |

The command round trip averaged `5.620 ms` (`p99 13.112 ms`) inside a run whose baseline was already
`38.48 ms` average; the tick distribution with the storm (`38.13 / 65.13`) is inside the baseline's
spread (`38.48 / 67.00`). This is the latency the console command waits, not an isolated holder cost.

## What this changes

- **The old view label was wrong.** Reports before this one set the client view to 10 but the
  in-process server streamed view 2. The 2026-12-06 numbers remain valid for view 2, and this
  report is the first one that states the server radius explicitly.
- **800 bots is not the ceiling; 800 bots at view 10 is.** The server joins 1,000 clients at
  view 2 and averages `9.48 ms` (`p99 36.53 ms`), but 800 at view 10 need `58.50 ms` average.
- **The 2 MiB queue is a policy limit, not a tick limit.** It protects the tick from slow clients
  by disconnecting them; at 800 clients and view 6 it drops 74% of the population.
- **Join bursts are cheap on the tick, expensive at the tail.** 595 joins/s still leaves the tick
  p99 at ~30 ms; per-client join p99 is ~0.5–0.9 s.

## Limitations

- The host was shared and our own runs pushed the 1-minute load from `5.67` to `16.01`. Absolute
  values move between runs; the within-run comparisons are the claims.
- Bots and server are one process on 12 logical CPUs; client decode and server work compete. A
  separate bot host could change the view-10 envelope in either direction.
- High-view runs use 16–32 MiB per-connection budgets. The default 2 MiB failure is reported
  separately and should not be compared with the 16 MiB row as a tick result.
- Each run is 30 s after the last join; no hour-long soak, GC cycle, or world-size growth is covered.
- View 16 was only run at 200 bots. 1,000 bots at view 10 or 16 was not attempted.
- The external Folia/Paper/Pumpkin comparison was not rerun at these loads; its 2026-12-01
  snapshot remains in the [previous report](../2026-12-06/README.md#8-five-way-server-comparison-2026-12-01-snapshot).

## Raw data

[`raw/`](raw/) holds the unedited output for all 15 scenarios plus the smoke run, `env.txt` and
`manifest.txt`. `fixture-view6-800-queue2.txt` contains the 592 expected client panic traces from
the server closing slow clients. Charts are regenerated with:

```sh
python tools/bench_extreme_2026_12_06.py
```
