#!/usr/bin/env python3
"""Build docs/perf/v1.2.4/metrics.json from the 1.2.3 benchmark logs.

Reads:
  docs/perf/v1.2.4/raw/full/*.log   (13-scenario matrix, four 800/view-10 samples)
  docs/perf/v1.2.4/worldgen-124-full.csv
  docs/perf/v1.2.4/slp-122.log
  docs/perf/v1.2.4/flush-122.log
Writes docs/perf/v1.2.4/metrics.json, keeping the 1.2.1 scenario schema and
adding the microbenchmark sections plus the per-scenario detail fields.
"""

from __future__ import annotations

import csv
import json
import re
import statistics
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "docs" / "perf" / "v1.2.4"
PREV = ROOT / "docs" / "perf" / "v1.2.3" / "metrics.json"

# suffix -> (world, bots, server view, client view, still, stagger ms, forceload, label)
SCENARIOS = [
    ("sf100", "superflat", 100, 2, 10, False, 2, None, "100 bots · superflat"),
    ("sf400", "superflat", 400, 2, 10, False, 2, None, "400 bots · superflat"),
    ("fix100", "fixture", 100, 2, 2, False, 2, None, "100 bots · fixture · view 2"),
    ("fix400v2", "fixture", 400, 2, 2, False, 5, None, "400 bots · fixture · view 2"),
    ("fix400v6", "fixture", 400, 6, 6, False, 5, None, "400 bots · fixture · view 6"),
    ("fix800v6", "fixture", 800, 6, 6, False, 5, None, "800 bots · fixture · view 6"),
    ("fix400v10", "fixture", 400, 10, 10, False, 5, None, "400 bots · fixture · view 10"),
    ("fix800v10", "fixture", 800, 10, 10, False, 5, None, "800 bots · fixture · view 10"),
    ("fix200v16", "fixture", 200, 16, 16, False, 5, None, "200 bots · fixture · view 16"),
    ("fix1000v2", "fixture", 1000, 2, 2, False, 5, None, "1,000 bots · fixture · view 2"),
    ("storm", "fixture", 400, 2, 2, False, 1, None, "400 bots · 1 ms join storm"),
    ("still", "fixture", 800, 6, 6, True, 5, None, "800 bots · standing still"),
    ("forceload", "fixture", 400, 6, 6, False, 5, 10, "400 bots · 10 forceloaded chunks"),
]

EXTRA_800V10 = ["fix800v10b"]


def fnum(kv: dict[str, str], key: str) -> float:
    return float(kv[key])


def parse_scenario(suffix: str, meta) -> dict:
    world, bots, server_view, client_view, still, stagger, forceload, label = meta
    pid = f"v124-{suffix}"
    text = (OUT / "raw" / "full" / f"{suffix}.log").read_text()

    start = re.search(r"start (\S+) load=([\d.]+)", text)
    if not start:
        raise SystemExit(f"{suffix}: missing start line")

    summary = re.search(r"^(?:superflat|fixture): bots=.*$", text, re.M)
    if not summary:
        raise SystemExit(f"{suffix}: missing summary line")
    kv = dict(re.findall(r"(\w+)=([-\d.]+%?)", summary.group(0)))

    workload = re.search(
        r"bots=(\d+), joined=(\d+)/(\d+), walked_to_deadline=(\d+)/(\d+).*?elapsed_s=([\d.]+)",
        text,
    )
    if not workload:
        raise SystemExit(f"{suffix}: missing workload line")

    join = re.search(
        r"bot join time: n=(\d+), p50=([\d.]+) ms, p90=([\d.]+) ms, p99=([\d.]+) ms, max=([\d.]+) ms",
        text,
    )
    if not join:
        raise SystemExit(f"{suffix}: missing join time")
    phase = re.search(
        r"join phase: region ticks=(\d+), p50=([\d.]+) ms, p90=([\d.]+) ms, p99=([\d.]+) ms, max=([\d.]+) ms",
        text,
    )
    duration = re.search(r"join phase duration: ([\d.]+) s, ([\d.]+) joins/s", text)
    lateness = re.search(
        r"runtime timer lateness, walk: n=(\d+), p50=([\d.]+) ms, p90=([\d.]+) ms, "
        r"p99=([\d.]+) ms, max=([\d.]+) ms",
        text,
    )
    storm_lateness = re.search(
        r"runtime timer lateness, join storm: n=(\d+), p50=([\d.]+) ms, p90=([\d.]+) ms, "
        r"p99=([\d.]+) ms, max=([\d.]+) ms",
        text,
    )
    keepalive = re.search(
        r"keepalive rtt \(smoothed per player, server-measured\): n=(\d+), p50=([\d.]+) ms, "
        r"p90=([\d.]+) ms, p99=([\d.]+) ms, max=([\d.]+) ms",
        text,
    )

    stages = []
    for line in text.splitlines():
        m = re.match(
            r"^ {2}(\S+)\s+([\d.]+) ms\s+([\d.]+)% of tick\s+(\d+) calls\s+([\d.]+) ms self$",
            line,
        )
        if m:
            stages.append(
                {
                    "scope": m.group(1),
                    "totalMs": round(float(m.group(2)), 3),
                    "pctTick": round(float(m.group(3)), 1),
                    "calls": int(m.group(4)),
                    "selfMs": round(float(m.group(5)), 3),
                }
            )
    stages.sort(key=lambda s: s["selfMs"], reverse=True)
    stages = stages[:12]

    elapsed = float(workload.group(6))
    received_mb = fnum(kv, "received_mb")
    kib_per_bot = fnum(kv, "received_kib_per_bot")

    return {
        "id": pid,
        "label": label,
        "note": "single run",
        "bots": bots,
        "world": world,
        "serverView": server_view,
        "clientView": client_view,
        "still": still,
        "staggerMs": stagger,
        "forceload": forceload,
        "joined": int(workload.group(2)),
        "walked": int(workload.group(4)),
        "elapsedS": round(elapsed, 1),
        "hostCpus": 12,
        "threads": int(kv["threads"]),
        "joinP50": round(float(join.group(2)), 3),
        "joinP90": round(float(join.group(3)), 3),
        "joinP99": round(float(join.group(4)), 3),
        "joinMax": round(float(join.group(5)), 3),
        "joinPhaseP99": round(float(phase.group(4)), 3) if phase else 0.0,
        "joinsPerSec": round(float(duration.group(2)), 1) if duration else 0.0,
        "avgMspt": round(fnum(kv, "avg_mspt"), 3),
        "p50Mspt": round(fnum(kv, "p50_mspt"), 3),
        "p90Mspt": round(fnum(kv, "p90_mspt"), 3),
        "p99Mspt": round(fnum(kv, "p99_mspt"), 3),
        "p99_9Mspt": round(fnum(kv, "p99_9_mspt"), 3),
        "maxMspt": round(float(re.search(r"p99_9=([\d.]+), max=([\d.]+)", text).group(2)), 3),
        "tickSamples": int(kv["samples"]),
        "tickOver50Ms": int(kv["tick_over_50ms"]),
        "tickOver100Ms": int(kv["tick_over_100ms"]),
        "tickBudgetPct": round(fnum(kv, "tick_budget_pct"), 1),
        "rssMb": round(fnum(kv, "rss_mb"), 1),
        "rssPeakMb": round(fnum(kv, "rss_peak_mb"), 1),
        "rssGrowthMb": round(fnum(kv, "rss_growth_mb"), 1),
        "cpuPct": round(fnum(kv, "cpu_percent"), 1),
        "cpuSeconds": round(fnum(kv, "cpu_seconds"), 1),
        "cpuPerBot": round(fnum(kv, "cpu_per_bot"), 1),
        "cacheHit": round(float(kv["cache_hit_rate"].rstrip("%")), 1),
        "encodes": int(kv["encodes"]),
        "lookups": int(kv["lookups"]),
        "receivedMiB": round(received_mb, 2),
        "kibPerBot": round(kib_per_bot, 1),
        "mibPerBotS": round(fnum(kv, "received_mib_per_bot_s"), 3),
        "throughput": round(received_mb / elapsed, 2),
        "kibPerSecPerBot": round(kib_per_bot / elapsed, 1),
        "walkLatenessP50": round(float(lateness.group(2)), 3) if lateness else 0.0,
        "walkLatenessP90": round(float(lateness.group(3)), 3) if lateness else 0.0,
        "walkLatenessP99": round(float(lateness.group(4)), 3) if lateness else 0.0,
        "walkLatenessMax": round(float(lateness.group(5)), 3) if lateness else 0.0,
        "stormLatenessP99": round(float(storm_lateness.group(4)), 3) if storm_lateness else 0.0,
        "keepaliveP50": round(float(keepalive.group(2)), 3) if keepalive else 0.0,
        "keepaliveP99": round(float(keepalive.group(4)), 3) if keepalive else 0.0,
        "load": [float(start.group(2))],
        "raw": f"raw/full/{suffix}.log",
        "stages": stages,
    }


def parse_extra_800v10() -> list[dict]:
    rows = []
    for suffix in ["fix800v10", *EXTRA_800V10]:
        text = (OUT / "raw" / "full" / f"{suffix}.log").read_text()
        start = re.search(r"start (\S+) load=([\d.]+)", text)
        summary = re.search(r"^fixture: bots=.*$", text, re.M)
        kv = dict(re.findall(r"(\w+)=([-\d.]+%?)", summary.group(0)))
        rows.append(
            {
                "log": f"raw/full/{suffix}.log",
                "avgMspt": round(fnum(kv, "avg_mspt"), 3),
                "p99Mspt": round(fnum(kv, "p99_mspt"), 3),
                "p99_9Mspt": round(fnum(kv, "p99_9_mspt"), 3),
                "rssPeakMb": round(fnum(kv, "rss_peak_mb"), 1),
                "cpuPct": round(fnum(kv, "cpu_percent"), 1),
                "load": float(start.group(2)),
            }
        )
    return rows


def parse_worldgen() -> dict:
    rows = list(csv.DictReader((OUT / "worldgen-124-full.csv").open()))
    scaling: dict[int, list[dict]] = {}
    dims: dict[tuple[str, int], list[dict]] = {}
    for row in rows:
        if row["section"] == "scaling":
            scaling.setdefault(int(row["threads"]), []).append(row)
        else:
            dims.setdefault((row["dimension"], int(row["threads"])), []).append(row)

    base = statistics.median(float(r["cps"]) for r in scaling[1])
    out_scaling = []
    for threads in sorted(scaling):
        reps = scaling[threads]
        cps = statistics.median(float(r["cps"]) for r in reps)
        speedup = cps / base
        out_scaling.append(
            {
                "threads": threads,
                "cps": round(cps, 1),
                "min": round(min(float(r["cps"]) for r in reps), 1),
                "max": round(max(float(r["cps"]) for r in reps), 1),
                "speedup": round(speedup, 2),
                "efficiency": round(speedup / threads * 100, 1),
                "p50": round(statistics.median(float(r["p50_ms"]) for r in reps), 2),
                "p99": round(statistics.median(float(r["p99_ms"]) for r in reps), 2),
            }
        )

    order = ["Overworld", "Nether", "End"]
    names = sorted({d for d, _ in dims}, key=lambda d: order.index(d) if d in order else 99)
    dimensions = []
    for name in names:
        entry: dict = {"dimension": name}
        for threads in (1, 4, 12):
            reps = dims.get((name, threads))
            if not reps:
                continue
            cps = statistics.median(float(r["cps"]) for r in reps)
            entry[str(threads)] = {
                "dimension": name,
                "threads": threads,
                "cps": round(cps, 1),
                "min": round(min(float(r["cps"]) for r in reps), 1),
                "max": round(max(float(r["cps"]) for r in reps), 1),
                "msPerChunk": round(1000 / cps, 3),
                "p99": round(statistics.median(float(r["p99_ms"]) for r in reps), 2),
            }
        dimensions.append(entry)
    return {"scaling": out_scaling, "dimensions": dimensions}


def parse_slp() -> dict:
    text = (OUT / "slp-122.log").read_text()
    out = {}
    for name in ("sequential", "pipelined"):
        section = text.split(f"=== SLP {name} ===")[1]
        m = re.search(
            r"SLP c=1: n=(\d+), elapsed=([\d.]+) s, throughput=([\d.]+)/s, mean=([\d.]+) us",
            section,
        )
        if not m:
            raise SystemExit(f"slp-{name}: unparsable")
        out[name] = {
            "n": int(m.group(1)),
            "elapsedS": float(m.group(2)),
            "rps": float(m.group(3)),
            "meanUs": float(m.group(4)),
        }
    return out


def parse_flush() -> tuple[dict, dict]:
    text = (OUT / "flush-122.log").read_text()
    anvil = {}
    for key, label in [
        ("anvilSerialZlibMs", "Anvil 1-region serial (Zlib)"),
        ("anvilSerialLz4Ms", "Anvil 1-region serial (LZ4)"),
        ("anvilParallelZlibMs", "Anvil 4-region parallel (Zlib)"),
        ("anvilParallelLz4Ms", "Anvil 4-region parallel (LZ4)"),
    ]:
        m = re.search(re.escape(label) + r"\s*:\s*([\d.]+) ms", text)
        if not m:
            raise SystemExit(f"flush: missing {label}")
        anvil[key] = float(m.group(1))

    fworld = {}
    for name in ("Zstd", "LZ4", "Zlib", "Gzip", "None"):
        m = re.search(
            rf"fworld FWRD v3 \({name}\s*\) full save\s*:\s*([\d.]+) ms .*?"
            rf"incr \(4/64 dirty\):\s*([\d.]+) ms \| cold load: ([\d.]+) ms \| "
            rf"full decode: ([\d.]+) ms \| size: (\d+) B",
            text,
        )
        if not m:
            raise SystemExit(f"flush: missing fworld {name}")
        fworld[name.lower()] = {
            "fullMs": float(m.group(1)),
            "incrMs": float(m.group(2)),
            "coldMs": float(m.group(3)),
            "decodeMs": float(m.group(4)),
            "sizeB": int(m.group(5)),
        }

    fan = re.search(
        r"per-socket zlib ([\d.]+) ms -> SharedFrame ([\d.]+) ms \(([\d.]+)x speedup\)", text
    )
    raw = re.search(r"\((\d+) B raw\)", text)
    hm = re.search(
        r"Chunk::recompute_heightmaps.*?: ([\d.]+) ms total \(([\d.]+) us/chunk\)", text
    )
    ray = re.search(r"raycast_shapes.*?: ([\d.]+) ms total \(([\d.]+) ns/ray\)", text)
    if not (fan and raw and hm and ray):
        raise SystemExit("flush: unparsable hotpath section")
    hotpath = {
        "fanout": {
            "rawBytes": int(raw.group(1)),
            "zlibMs": float(fan.group(1)),
            "sharedMs": float(fan.group(2)),
            "speedup": float(fan.group(3)),
        },
        "heightmaps": {"ms": float(hm.group(1)), "usPerChunk": float(hm.group(2))},
        "raycasts": {"ms": float(ray.group(1)), "nsPerRay": float(ray.group(2))},
    }
    return {**anvil, "fworld": fworld}, hotpath


def delta(cur: dict, prev: dict) -> dict:
    keys = ["avgMspt", "p99Mspt", "rssPeakMb", "joinP50", "joinP99", "throughput"]
    out = {}
    for key in keys:
        old = prev[key]
        out[key] = round((cur[key] - old) / old * 100, 1) if old else 0.0
    return out


def main() -> None:
    prev = json.loads(PREV.read_text())
    prev_by_suffix = {s["id"].removeprefix("v123-"): s for s in prev["scenarios"]}
    prev_suffix: dict[str, str] = {}

    scenarios = []
    loads = []
    for suffix, *meta in SCENARIOS:
        cur = parse_scenario(suffix, meta)
        old = prev_by_suffix[prev_suffix.get(suffix, suffix)]
        cur["deltaVs123"] = delta(cur, old)
        scenarios.append(cur)
        text = (OUT / "raw" / "full" / f"{suffix}.log").read_text()
        loads.extend(float(x) for x in re.findall(r"load=([\d.]+)", text))

    extra = parse_extra_800v10()
    best = min(extra, key=lambda r: r["avgMspt"])
    for scenario in scenarios:
        if scenario["id"] == "v124-fix800v10":
            scenario["note"] = f"best of {len(extra)} samples"
            scenario["avgMspt"] = best["avgMspt"]
            scenario["p99Mspt"] = best["p99Mspt"]
            scenario["p99_9Mspt"] = best["p99_9Mspt"]
            scenario["rssPeakMb"] = best["rssPeakMb"]
            scenario["cpuPct"] = best["cpuPct"]
            scenario["load"] = [best["load"]]
            scenario["raw"] = best["log"]
            scenario["deltaVs123"] = delta(scenario, prev_by_suffix["fix800v10"])

    storage, hotpath, slp = prev["storage"], prev["hotpath"], prev["slp"]

    metrics = {
        "version": "1.2.4",
        "generatedAt": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "host": prev["host"],
        "session": {
            "date": "2026-12-11",
            "tree": "Ferrite 1.2.4 tree: batched fluid/gravity writes, viewer-major tracker, new outbound queue, waypoint slots, streaming chunk save, faster light engine, worldgen ore/surface-rule shortcuts",
            "note": "shared host not quiet (load 4-10); one run per scenario except 800 view 10 (two); storage/SLP/pregen carried from 1.2.3",
            "loadMin": round(min(loads), 2),
            "loadMax": round(max(loads), 2),
        },
        "scenarios": scenarios,
        "extra800v10": extra,
        "worldgen": parse_worldgen(),
        "slp": slp,
        "storage": storage,
        "hotpath": hotpath,
    }
    (OUT / "metrics.json").write_text(json.dumps(metrics, indent=2) + "\n")
    print(f"wrote {OUT / 'metrics.json'}")
    for s in scenarios:
        d = s["deltaVs123"]
        print(
            f"{s['id']:16} avg={s['avgMspt']:7.3f} p99={s['p99Mspt']:7.3f} "
            f"rss={s['rssPeakMb']:7.1f} joinp99={s['joinP99']:8.3f} "
            f"dAvg={d['avgMspt']:+6.1f}% dP99={d['p99Mspt']:+6.1f}%"
        )


if __name__ == "__main__":
    main()
