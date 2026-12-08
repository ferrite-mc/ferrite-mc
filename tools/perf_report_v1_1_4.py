#!/usr/bin/env python3
"""Generate docs/perf/v1.1.4/README.md from the measured metrics.json."""

from __future__ import annotations

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "docs" / "perf" / "v1.1.4"
M = json.loads((OUT / "metrics.json").read_text())
BY = {s["id"]: s for s in M["scenarios"]}

META = {
    "v114-sf100": ("100 bots · superflat", "2/10"),
    "v114-sf400": ("400 bots · superflat", "2/10"),
    "v114-fix100": ("100 bots · fixture · view 2", "2/2"),
    "v114-fix400v2": ("400 bots · fixture · view 2", "2/2"),
    "v114-fix400v6": ("400 bots · fixture · view 6", "6/6"),
    "v114-fix800v6": ("800 bots · fixture · view 6", "6/6"),
    "v114-fix400v10": ("400 bots · fixture · view 10", "10/10"),
    "v114-fix800v10": ("800 bots · fixture · view 10", "10/10"),
    "v114-fix200v16": ("200 bots · fixture · view 16", "16/16"),
    "v114-fix1000": ("1,000 bots · fixture · view 2", "2/2"),
    "v114-storm": ("400 bots · 1 ms join storm · view 2", "2/2"),
    "v114-still": ("800 bots · still · view 6", "6/6"),
    "v114-forceload": ("400 bots · forceload ×10 · view 6", "6/6"),
}
ORDER = list(META)

PROSE = {
    "v114-sf100": "100 superflat",
    "v114-sf400": "400 superflat",
    "v114-fix100": "100 fixture v2",
    "v114-fix400v2": "400 fixture v2",
    "v114-fix400v6": "400 fixture v6",
    "v114-fix800v6": "800 fixture v6",
    "v114-fix400v10": "400 fixture v10",
    "v114-fix800v10": "800 fixture v10",
    "v114-fix200v16": "200 fixture v16",
    "v114-fix1000": "1,000 fixture v2",
    "v114-storm": "400 join storm",
    "v114-still": "800 still",
    "v114-forceload": "400 forceload",
}


def n(v: float, digits: int = 2) -> str:
    return f"{v:,.{digits}f}"


def pct(v: float) -> str:
    return f"{v:+.1f}%"


def latency_table() -> str:
    rows = [
        "| Scenario | Bots | View | Join `p50` / `p90` / `p99` / max | Avg MSPT | "
        "MSPT `p50` / `p90` / `p99` / `p99.9` / max | Ticks >50 / >100 ms |",
        "|---|---:|---:|---:|---:|---:|---:|",
    ]
    for sid in ORDER:
        s = BY[sid]
        label, view = META[sid]
        rows.append(
            f"| {label} | {s['bots']} | {view} | "
            f"{n(s['joinP50'])} / {n(s['joinP90'])} / {n(s['joinP99'])} / {n(s['joinMax'])} ms | "
            f"**{n(s['avgMspt'], 3)} ms** | "
            f"{n(s['p50Mspt'], 3)} / {n(s['p90Mspt'], 3)} / {n(s['p99Mspt'], 3)} / "
            f"{n(s['p99_9Mspt'], 3)} / {n(s['maxMspt'])} ms | "
            f"{s['tickOver50Ms']} / {s['tickOver100Ms']} |"
        )
    return "\n".join(rows)


def memory_table() -> str:
    rows = [
        "| Scenario | End / **peak** RSS | RSS growth | CPU | CPU time | CPU / bot | "
        "Received | Per-bot rate | Cache hit | Threads |",
        "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|",
    ]
    for sid in ORDER:
        s = BY[sid]
        label, _ = META[sid]
        rows.append(
            f"| {label} | {n(s['rssMb'], 1)} / **{n(s['rssPeakMb'], 1)}** MiB | "
            f"{n(s['rssGrowthMb'], 1)} MiB | {n(s['cpuPct'], 1)}% | "
            f"{n(s['cpuSeconds'], 1)} s | {n(s['cpuPerBot'], 2)} s | "
            f"{n(s['receivedMiB'])} MiB | {n(s['kibPerSecPerBot'], 1)} KiB/s | "
            f"{n(s['cacheHit'], 1)}% | {s['threads']} |"
        )
    return "\n".join(rows)


def delta_table() -> str:
    rows = [
        "| Scenario | Avg | `p99` | End RSS | Join `p50` | Join `p99` | Received |",
        "|---|---:|---:|---:|---:|---:|---:|",
    ]
    for sid in ORDER:
        s = BY[sid]
        label, _ = META[sid]
        d = s["deltaVs113"]
        rows.append(
            f"| {label} | {pct(d['avgMspt'])} | {pct(d['p99Mspt'])} | "
            f"{pct(d['rssMb'])} | {pct(d['joinP50'])} | {pct(d['joinP99'])} | "
            f"{pct(d['throughput'])} |"
        )
    return "\n".join(rows)


def stages_table() -> str:
    s = BY["v114-fix400v6"]
    total = sum(x["selfMs"] for x in s["stages"])
    rows = [
        "| Scope | Self ms | Calls | µs/call | Share |",
        "|---|---:|---:|---:|---:|",
    ]
    for x in s["stages"]:
        rows.append(
            f"| `{x['scope']}` | {n(x['selfMs'], 1)} | {x['calls']} | "
            f"{n(x['selfMs'] / x['calls'] * 1000, 1)} | {n(x['selfMs'] / total * 100, 1)}% |"
        )
    return "\n".join(rows)


def worldgen_tables() -> tuple[str, str]:
    sc = M["worldgen"]["scaling"]
    scale = [
        "| Threads | Median chunks/s | Min–Max | Speedup | Efficiency | `p50` ms | `p99` ms |",
        "|---:|---:|---:|---:|---:|---:|---:|",
    ]
    for s in sc:
        scale.append(
            f"| {s['threads']} | **{n(s['cps'], 1)}** | {n(s['min'], 1)}–{n(s['max'], 1)} | "
            f"{n(s['speedup'], 2)}× | {n(s['efficiency'], 1)}% | "
            f"{n(s['p50'])} | {n(s['p99'])} |"
        )
    dims = M["worldgen"]["dimensions"]
    dim = [
        "| Dimension | `1T` | `4T` | **`12T`** | `12T` ms/chunk | `12T` `p99` ms |",
        "|---|---:|---:|---:|---:|---:|",
    ]
    for d in dims:
        name = d["dimension"]
        dim.append(
            f"| **{name}** | {n(d['1']['cps'], 1)} ch/s | {n(d['4']['cps'], 1)} ch/s | "
            f"**{n(d['12']['cps'], 1)} ch/s** | {n(d['12']['msPerChunk'], 2)} | "
            f"{n(d['12']['p99'])} |"
        )
    return "\n".join(scale), "\n".join(dim)


def main() -> None:
    prev = json.loads((ROOT / "docs" / "perf" / "v1.1.3" / "metrics.json").read_text())
    prev_by_suffix = {s["id"].removeprefix("v113-"): s for s in prev["scenarios"]}
    a800 = BY["v114-fix800v10"]
    a1000 = BY["v114-fix1000"]
    a400 = BY["v114-fix400v6"]
    a800v6 = BY["v114-fix800v6"]
    sf100 = BY["v114-sf100"]
    load_min, load_max = M["session"]["loadMin"], M["session"]["loadMax"]
    slp, st, hp = M["slp"], M["storage"], M["hotpath"]
    fw = st["fworld"]
    sc12 = next(s for s in M["worldgen"]["scaling"] if s["threads"] == 12)
    sc4 = next(s for s in M["worldgen"]["scaling"] if s["threads"] == 4)
    ow = next(d for d in M["worldgen"]["dimensions"] if d["dimension"] == "Overworld")["12"]
    nether = next(d for d in M["worldgen"]["dimensions"] if d["dimension"] == "Nether")["12"]
    end = next(d for d in M["worldgen"]["dimensions"] if d["dimension"] == "End")["12"]
    scale_tbl, dim_tbl = worldgen_tables()
    total_self = sum(x["selfMs"] for x in BY["v114-fix400v6"]["stages"])

    faster = sorted(
        (s for s in M["scenarios"] if s["deltaVs113"]["avgMspt"] < 0),
        key=lambda s: s["deltaVs113"]["avgMspt"],
    )
    slower = sorted(
        (s for s in M["scenarios"] if s["deltaVs113"]["avgMspt"] >= 0),
        key=lambda s: s["deltaVs113"]["avgMspt"],
        reverse=True,
    )
    p99_faster = sorted(
        (s for s in M["scenarios"] if s["deltaVs113"]["p99Mspt"] < 0),
        key=lambda s: s["deltaVs113"]["p99Mspt"],
    )
    p99_slower = sorted(
        (s for s in M["scenarios"] if s["deltaVs113"]["p99Mspt"] >= 0),
        key=lambda s: s["deltaVs113"]["p99Mspt"],
        reverse=True,
    )

    def brief(rows, key):
        return ", ".join(f"{PROSE[s['id']]} `{pct(s['deltaVs113'][key])}`" for s in rows)

    def p99_abs(rows, old):
        return ", ".join(
            f"{PROSE[s['id']]} (`{old[s['id'].removeprefix('v114-')]['p99Mspt']:.3f} → {s['p99Mspt']:.3f} ms`)"
            for s in rows
        )

    peak_rows = [
        (a800, "800 view 10", 1325.0),
        (a1000, "1,000 view 2", 1248.7),
        (a800v6, "800 view 6", 1294.5),
    ]
    peak_text = ", ".join(
        f"`{label}` `{n(s['rssPeakMb'], 1)} MiB` (was `{old:,.1f}`, "
        f"`{pct((s['rssPeakMb'] / old - 1) * 100)}`)"
        for s, label, old in peak_rows
    )
    peak_all_down = all(s["rssPeakMb"] < old for s, _, old in peak_rows)

    join_rows = [
        (a1000, "1,000-bot", 1284.39),
        (a800, "800 view 10", 1222.49),
        (a800v6, "800 view 6", 998.04),
    ]
    join_all_down = all(s["joinP99"] < old for s, _, old in join_rows)
    join_text = ", ".join(
        f"`{label}` `{old:,.2f} → {n(s['joinP99'], 2)} ms` "
        f"(`{pct(s['deltaVs113']['joinP99'])}`)"
        for s, label, old in join_rows
    )

    progression = [a800, a1000, sf100]
    progression_all_lower = all(
        s["avgMspt"] < prev_by_suffix[s["id"].removeprefix("v114-")]["avgMspt"]
        for s in progression
    )

    doc = f"""# Ferrite v1.1.4 (MC 26.3 / Proto 777) — Release Benchmark

Measured on **`v1.1.4`** (2026-12-08) on the shared 12-vCPU
`Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz`, 62 GiB RAM, Linux, Rust 1.100.0 Edition 2024
`--release` (`lto = "fat"`, `codegen-units = 1`, `mimalloc`).

This is the **full 13-scenario matrix plus worldgen, status-listener and storage reruns**.
Every scenario is a fresh server, a 30-second walk after the last join, and one clean run in this
session. This is the second 1.1.4 pass, taken in a lower-load window after a process cleanup; the
earlier contended matrix is kept at [`raw/full-contended/`](raw/full-contended/). All 13 runs
exited `0`, joined every bot and walked to the deadline. Raw logs:
[`raw/full/`](raw/full/); CSV: [`worldgen.csv`](worldgen.csv); machine-readable values:
[`metrics.json`](metrics.json).

> **Not a matched-load A/B.** The shared host's 1-minute load moved between `{n(load_min)}` and
> `{n(load_max)}` across the session (1.1.3, measured earlier the same day: `5.22–16.64`). Tail
> values, especially join `p99`, are host-sensitive and are published as measured rather than
> smoothed. The 1.1.3 deltas below are context, not a controlled A/B.

<p align="center">
  <img src="bench-overview.png" alt="Ferrite v1.1.4 overview cards: 800 bots view 10 at {n(a800['avgMspt'])} ms, 1,000 bots at {n(a1000['rssPeakMb'], 0)} MiB peak, {n(sc12['cps'], 1)} chunks/s worldgen" width="100%">
</p>

<sub>Figure 1. Release headline numbers. Overview chart rendered from [`metrics.json`](metrics.json).</sub>

## 1. Full bot matrix (13 scenarios)

### Latency

{latency_table()}

<p align="center">
  <img src="latency-tail.png" alt="Average, p99 and p99.9 tick time for all 13 scenarios on a log scale; 800 view 10 averages {n(a800['avgMspt'])} ms with a {n(a800['p99_9Mspt'], 1)} ms p99.9" width="100%">
</p>

<sub>Figure 2. All 13 scenarios on one log scale. The dashed line is the 50 ms tick budget; `p99.9` is the amber triangle.</sub>

`Ticks >50 / >100 ms` counts region-tick samples over the 50 ms budget and the 100 ms stall
threshold; `p99.9` is the 99.9th percentile of the same samples.

### Memory, CPU and network

{memory_table()}

<p align="center">
  <img src="resources.png" alt="Peak RSS from {n(sf100['rssPeakMb'], 0)} to {n(a800['rssPeakMb'], 0)} MiB and process CPU from {n(sf100['cpuPct'], 0)}% to {n(a800['cpuPct'], 0)}% across the 13 scenarios" width="100%">
</p>

<sub>Figure 3. Peak RSS and process CPU for every scenario, sorted by peak memory. CPU is summed across all 12 vCPUs.</sub>

Peak RSS is `VmHWM`; end RSS is the final sample. RSS growth is end minus start and includes the
world cache built during the run, so it is not a leak measurement. CPU is process CPU across all
12 vCPUs (100% = one core). Threads are sampled at the end of the walk.

## 2. Delta vs v1.1.3 (all 13 scenarios)

{delta_table()}

<p align="center">
  <img src="delta-v113.png" alt="Diverging bars of average and p99 tick-time change vs v1.1.3 for all 13 scenarios, with improvements and regressions in both directions" width="100%">
</p>

<sub>Figure 4. Every 1.1.3 delta in one view. Green is faster, red is slower; both directions are kept visible.</sub>

**The tick-time result is mixed.** {len(faster)} scenarios improved their average
({brief(faster[:4], 'avgMspt')}) and {len(slower)} were slower, led by
{brief(slower[:2], 'avgMspt')}. `p99` improved on {len(p99_faster)} rows
({p99_abs(p99_faster[:3], prev_by_suffix)}) and worsened on {len(p99_slower)}, including
{p99_abs(p99_slower[:2], prev_by_suffix)}.

**Peak memory {'fell' if peak_all_down else 'moved'} on the largest runs.** {peak_text}.

**Join tails {'fell on all three crowded fixtures' if join_all_down else 'moved in both directions'}.** {join_text}. Join latency is
dominated by the staggered login burst and the in-process bot CPU, not by tick time; it is
reported separately and no matched-load speedup is claimed.

### Release progression

<p align="center">
  <img src="bench-version-delta.png" alt="Tick time across v0.5.0 through v1.1.4 for 800 bots view 10, 1,000 bots view 2 and 100 bots superflat" width="100%">
</p>

<sub>Figure 5. Nine releases on the same shared host. Each point is the published median; the final point is this rerun.</sub>

800/view 10 has fallen from `58.50 ms` at v0.5.0 to `{n(a800['avgMspt'])} ms` here, with the
largest single drop between v1.0.6 and v1.0.9 (`46.43 → 32.30 ms`). The 1,000-bot line has stayed
in the `8.7–10.6 ms` band across the same releases, and 100-bot superflat remains sub-millisecond.
{'All three 1.1.4 points are at or below 1.1.3 in this rerun.' if progression_all_lower else 'The 1.1.4 points are close to 1.1.3, with both directions present.'} These points were collected on the same shared host but months apart, so treat the
direction as the signal, not the exact spacing between two arbitrary releases.

## 3. Tick-stage breakdown (400 bots · fixture · view 6)

`{a400['stages'][0]['calls']}` region ticks. Self time, sorted; share is of the sum of the 12
retained top-level scopes (`{n(total_self, 1)} ms`).

{stages_table()}

<p align="center">
  <img src="tick-stages.png" alt="Horizontal bars of region-tick self time; entities and track-entities each take about a quarter of scoped self time" width="100%">
</p>

<sub>Figure 6. Tick-stage self time for 400 bots, fixture, view 6. The two entity stages dominate the scoped total.</sub>

Entity ticking/tracking, redstone/gravity and block updates remain dominant. This release does not
change those stages; the prefetch work is in the join/chunk-delivery path.

## 4. Pure-Rust worldgen (`worldgen_bench`, 256 chunks × 5 reps)

{scale_tbl}

12-thread median is **`{n(sc12['cps'], 1)} ch/s`** (`1.1.3`: `80.1`) on a busier window. Dimension
throughput (128 chunks × 3 reps):

{dim_tbl}

<p align="center">
  <img src="bench-worldgen.png" alt="Overworld thread scaling from {n(M['worldgen']['scaling'][0]['cps'], 1)} to {n(sc12['cps'], 1)} chunks/s and per-dimension throughput: Overworld {n(ow['cps'], 1)}, Nether {n(nether['cps'], 1)}, End {n(end['cps'], 1)} chunks/s" width="100%">
</p>

<sub>Figure 7. Overworld scaling with 1–12 threads and 12-thread throughput by dimension (log scale).</sub>

The movement from 1.1.3 (`80.1 / 73.8 / 182.4 / 1,399.7 ch/s`) is within the shared host's
run-to-run spread. No worldgen change was made in 1.1.4 and none is claimed.

## 5. Status listener (`status_load`, 2,000 connections)

| Pipeline | Requests/s | Elapsed | Mean |
|---|---:|---:|---:|
| Pipelined (handshake + status + ping in one write) | **{n(slp['pipelined']['rps'], 1)}** | {n(slp['pipelined']['elapsedS'], 3)} s | {n(slp['pipelined']['meanUs'], 1)} µs |
| Sequential | {n(slp['sequential']['rps'], 1)} | {n(slp['sequential']['elapsedS'], 3)} s | {n(slp['sequential']['meanUs'], 1)} µs |

Pipelined / sequential = **{slp['pipelined']['rps']/slp['sequential']['rps']:.2f}×**. The absolute
values are below 1.1.3's `11,885.1` / `8,916.6` on a busier window; no SLP change was made.

## 6. Storage & hot paths (`flush_bench`, 64 chunks)

| Benchmark | v1.1.4 |
|---|---:|
| Anvil 1-region serial, Zlib / LZ4 | `{n(st['anvilSerialZlibMs'])} / {n(st['anvilSerialLz4Ms'])} ms` |
| Anvil 4-region parallel, Zlib / LZ4 | `{n(st['anvilParallelZlibMs'])} / {n(st['anvilParallelLz4Ms'])} ms` |
| `.fworld` v3 LZ4 | full **`{n(fw['lz4']['fullMs'])} ms`** · incr `{n(fw['lz4']['incrMs'])} ms` · cold `{n(fw['lz4']['coldMs'])} ms` · decode `{n(fw['lz4']['decodeMs'])} ms` · `{n(fw['lz4']['sizeB']/1024, 0)} KiB` |
| `.fworld` v3 Zlib | full **`{n(fw['zlib']['fullMs'])} ms`** · incr `{n(fw['zlib']['incrMs'])} ms` · cold `{n(fw['zlib']['coldMs'])} ms` · decode `{n(fw['zlib']['decodeMs'])} ms` · `{n(fw['zlib']['sizeB']/1024, 0)} KiB` |
| `.fworld` v3 Gzip | full **`{n(fw['gzip']['fullMs'])} ms`** · incr `{n(fw['gzip']['incrMs'])} ms` · cold `{n(fw['gzip']['coldMs'])} ms` · decode `{n(fw['gzip']['decodeMs'])} ms` · `{n(fw['gzip']['sizeB']/1024, 0)} KiB` |
| `.fworld` v3 None | full **`{n(fw['none']['fullMs'])} ms`** · incr `{n(fw['none']['incrMs'])} ms` · cold `{n(fw['none']['coldMs'])} ms` · decode `{n(fw['none']['decodeMs'])} ms` · `{n(fw['none']['sizeB']/1024, 0)} KiB` |
| 200-player chunk fan-out (`SharedFrame`) | `{n(hp['fanout']['zlibMs'])} ms` → **`{n(hp['fanout']['sharedMs'])} ms`** (**{n(hp['fanout']['speedup'], 1)}×**) |
| `1,000×` heightmaps (6 kinds) | `{n(hp['heightmaps']['ms'])} ms` (**{n(hp['heightmaps']['usPerChunk'], 1)} µs/chunk**) |
| `50,000×` lazy DDA raycasts | `{n(hp['raycasts']['ms'])} ms` (**{n(hp['raycasts']['nsPerRay'], 1)} ns/ray**) |

<p align="center">
  <img src="storage.png" alt="Full save times for Anvil and .fworld codecs, plus .fworld incremental, cold-load and decode times" width="100%">
</p>

<sub>Figure 8. Full-save comparison (Anvil vs .fworld) and the .fworld incremental/cold/decode paths. Cold load stays near 0.2 ms.</sub>

Single run per benchmark on a shared host; the movement from 1.1.3 (LZ4 full save `53.34 ms`,
Zlib `50.38 ms`, Gzip `36.24 ms`) is not attributed to a change.

## 7. Cross-server snapshot (100 bots)

| Metric | **Ferrite 1.1.4** | Paper 26.3 | Folia 26.3 | Pumpkin 0.2.2 | Vanilla 26.3 |
|---|---:|---:|---:|---:|---:|
| 100-bot join `p50` | **`{n(sf100['joinP50'])} ms`** | 603 ms | 3,427 ms | 114 ms | 182 ms |
| 100-bot peak `VmRSS` | **`{n(sf100['rssPeakMb'], 1)} MiB`** | 2,586 MiB | 2,527 MiB | 625 MiB | 2,095 MiB |

<p align="center">
  <img src="bench-servers.png" alt="Ferrite 1.1.4 joins in {n(sf100['joinP50'])} ms and peaks at {n(sf100['rssPeakMb'], 1)} MiB, versus Paper, Folia, Pumpkin and Vanilla" width="100%">
</p>

<sub>Figure 9. 100-bot join latency and peak RSS, log scale. Only the Ferrite column is rerun; the other four are the 2026-12-01 snapshot.</sub>

The Ferrite column is this 1.1.4 run. The other four columns are the published **2026-12-01**
external-harness snapshot; that harness is not bundled, so only the Ferrite side was rerun.

## 8. Extreme load

The same matrix viewed by server view distance and login pattern. All runs are 30-second walks
with every bot joined; the full per-scenario numbers are in section 1.

<p align="center">
  <img src="extreme-scaling.png" alt="Average and p99 MSPT from 200 bots at view 16 through 1,000 bots at view 2" width="100%">
</p>

<sub>Figure 10. Bot-count and server-view scaling. Every average stays below the 50 ms budget; the 1,000-bot run peaks at {n(a1000['p99Mspt'], 1)} ms p99.</sub>

<p align="center">
  <img src="extreme-views.png" alt="Tick cost at 400 and 800 bots for view 6 and 10, plus 200 bots at view 16" width="100%">
</p>

<sub>Figure 11. View-distance cost at fixed bot counts.</sub>

<p align="center">
  <img src="extreme-joins.png" alt="Join p50 and p99 for superflat baselines, a 400-bot 1 ms storm, 800 still bots and 1,000 bots at view 2" width="100%">
</p>

<sub>Figure 12. Login latency. The 1 ms storm keeps `p50` at {n(BY['v114-storm']['joinP50'])} ms and `p99` at {n(BY['v114-storm']['joinP99'], 1)} ms; the 1,000-bot burst dominates `p99` at {n(a1000['joinP99'], 0)} ms.</sub>

## 9. Reproduce

```sh
cargo build --release -p ferrite-server --example worldgen_bench --example status_load --example flush_bench
cargo build --release -p ferrite-bench --bin ferrite-bench

# 13-scenario matrix (order used above)
ulimit -n 65535
BOTS_WALK_SECS=30 BOTS_SEND_QUEUE_BYTES=16777216 \\
  BOTS_ONLY_SUPERFLAT=1 BOTS_SERVER_VIEW=2 BOTS_VIEW=10 BOTS_STAGGER_MS=2 target/release/ferrite-bench 100
BOTS_WALK_SECS=30 BOTS_SEND_QUEUE_BYTES=16777216 \\
  BOTS_ONLY_SUPERFLAT=1 BOTS_SERVER_VIEW=2 BOTS_VIEW=10 BOTS_STAGGER_MS=2 target/release/ferrite-bench 400
BOTS_WALK_SECS=30 BOTS_SEND_QUEUE_BYTES=16777216 \\
  BOTS_ONLY_FIXTURE=1 BOTS_SERVER_VIEW=2 BOTS_VIEW=2 BOTS_STAGGER_MS=2 target/release/ferrite-bench 100
# ... fixture 400/v2, 400/v6, 800/v6, 400/v10, 800/v10, 200/v16, 1000/v2, storm, still, forceload
# Exact env per row is in each raw/full/<id>.log header.

SLP_PIPELINE=1 target/release/examples/status_load 2000
target/release/examples/status_load 2000
target/release/examples/worldgen_bench docs/perf/v1.1.4/worldgen.csv
target/release/examples/flush_bench

python3 tools/bench_metrics_v1_1_4.py
python3 tools/bench_charts_v1_1_4.py
```

Common environment: `BOTS_WALK_SECS=30`, `BOTS_SEND_QUEUE_BYTES=16777216`; `ulimit -n 65535`.

## 10. Limits

- Shared host, no CPU pinning, no simultaneous 1.1.3/1.1.4 A/B; load moved `{n(load_min)} → {n(load_max)}`.
- One run per bot scenario. Raw logs and `metrics.json` are committed next to this report.
- The earlier 1.1.4 pass, taken while other host tenants were busier, is archived at
  [`raw/full-contended/`](raw/full-contended/) and is not the source of these values.
- The tick-time result is mixed and is not presented as a speedup. The prefetch change targets the
  join/chunk-delivery path; its effect is not isolated by this matrix.
- Join `p99` is dominated by the staggered login burst, not tick time; it is reported separately.
- The external five-way harness and Pumpkin jar are not bundled; only the Ferrite column was rerun.
- The Windows GUI was compiled but not run on a Windows host in this session.
"""
    (OUT / "README.md").write_text(doc)
    print(f"wrote {OUT / 'README.md'} ({len(doc.splitlines())} lines)")


if __name__ == "__main__":
    main()
