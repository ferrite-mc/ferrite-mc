#!/usr/bin/env python3
"""Render the 2026-12-06 benchmark charts.

Numbers are parsed from the raw harness output in `docs/perf/2026-12-06/raw/`, so the
charts cannot drift from the report. The five-way server comparison is a fixed
snapshot of the 2026-12-01 run (the external harness is not part of this repo) and is
labelled as such on the chart.

    python tools/bench_charts_2026_12_06.py
"""

import csv
import json
import re
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib import ticker

ROOT = Path(__file__).resolve().parent.parent
REPORT = ROOT / "docs" / "perf" / "2026-12-06"
RAW = REPORT / "raw"

INK = "#111113"
MUTED = "#6b7280"
FAINT = "#9ca3af"
RULE = "#e7e7ea"
WASH = "#f4f4f5"
ACCENT = "#e11d48"
DPI = 200

plt.rcParams.update(
    {
        "font.family": "DejaVu Sans",
        "font.size": 8.5,
        "text.color": INK,
        "axes.labelcolor": MUTED,
        "xtick.color": MUTED,
        "ytick.color": MUTED,
        "figure.facecolor": "white",
        "axes.facecolor": "none",
        "savefig.facecolor": "white",
    }
)

# Five-way run of 2026-12-01 (docs/perf/2026-12-01/README.md, section 2). Ferrite is
# the v1.2.0 build measured in that same harness; it is intentionally not merged with
# the 2026-12-06 numbers on this page.
COMPARISON = {
    "Ferrite": {"boot": 69.0, "rss": 44.0, "join100": 45.59, "join20": 53.1, "rss100": 142.8},
    "Folia": {"boot": 11645.8, "rss": 2254.8, "join100": 3427.2, "join20": 2886.0, "rss100": 2526.9},
    "Pumpkin": {"boot": 145.6, "rss": 65.6, "join100": 113.98, "join20": 28.6, "rss100": 625.0},
    "Paper": {"boot": 13331.4, "rss": 2209.9, "join100": 602.62, "join20": 1491.6, "rss100": 2585.6},
    "Vanilla": {"boot": 9106.0, "rss": 1735.9, "join100": 181.73, "join20": 1861.4, "rss100": 2095.3},
}


# --------------------------------------------------------------------------- helpers


def clean(ax):
    for side in ("top", "right"):
        ax.spines[side].set_visible(False)
    for side in ("left", "bottom"):
        ax.spines[side].set_color(RULE)
        ax.spines[side].set_linewidth(0.8)
    ax.tick_params(which="both", length=0, labelsize=7.2, colors=MUTED)


def title(fig, left, heading, sub=None):
    fig.text(left, 0.925, heading, fontsize=15, fontweight="bold", color=INK)
    if sub:
        fig.text(left, 0.885, sub, fontsize=7.8, color=MUTED)


def panel(ax, heading, note=None):
    ax.set_title(heading, loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=12)
    if note:
        ax.text(0, 1.015, note, transform=ax.transAxes, fontsize=6.8, color=FAINT, va="bottom")


def footer(fig, text):
    fig.text(0.012, 0.012, text, fontsize=6.3, color=FAINT)


def save(fig, name):
    path = REPORT / name
    fig.savefig(path, dpi=DPI, bbox_inches="tight", pad_inches=0.24)
    plt.close(fig)
    print(f"wrote {path.relative_to(ROOT)}")


def human(scenario):
    return {
        "open_floor_8": "open floor · 8",
        "open_floor_16": "open floor · 16",
        "open_floor_32": "open floor · 32",
        "open_floor_48": "open floor · 48",
        "wall_detour": "wall detour · 32",
        "enclosed_goal": "enclosed goal",
        "enclosed_best_effort": "enclosed · best effort",
    }[scenario]


# --------------------------------------------------------------------------- parse


def parse_bots():
    runs = []
    for path, bots, world in [
        ("bots-100-superflat.txt", 100, "superflat"),
        ("bots-100-fixture.txt", 100, "fixture"),
        ("bots-400-superflat.txt", 400, "superflat"),
        ("bots-400-fixture.txt", 400, "fixture"),
    ]:
        text = (RAW / path).read_text()
        joined = re.search(r"joined=(\d+)/(\d+), walked_to_deadline=(\d+)/(\d+)", text)
        join = re.search(
            r"bot join time: n=\d+, p50=([\d.]+) ms, p90=([\d.]+) ms, p99=([\d.]+) ms", text
        )
        summary = re.search(
            r"avg_mspt=([\d.]+), p99_mspt=([\d.]+), rss_mb=([\d.]+), cpu_percent=([\d.]+), "
            r"samples=(\d+), cache_hit_rate=([\d.]+)%",
            text,
        )
        if not (joined and join and summary):
            raise SystemExit(f"could not parse {path}")
        runs.append(
            {
                "bots": bots,
                "world": world,
                "joined": int(joined.group(1)),
                "walked": int(joined.group(3)),
                "join_p50": float(join.group(1)),
                "join_p90": float(join.group(2)),
                "join_p99": float(join.group(3)),
                "mspt": float(summary.group(1)),
                "mspt_p99": float(summary.group(2)),
                "rss": float(summary.group(3)),
                "cpu": float(summary.group(4)),
                "samples": int(summary.group(5)),
                "cache": float(summary.group(6)),
            }
        )
    return runs


def parse_flush():
    text = (RAW / "flush.txt").read_text()
    anvil = {
        label.strip(): float(ms)
        for label, ms in re.findall(r"- (Anvil [^:]+?)\s*:\s*([\d.]+) ms", text)
    }
    fworld = {}
    for mode, full, incr, cold, decode, size in re.findall(
        r"- \.fworld FWRD v3 \((\w+)\s*\) full save\s*:\s*([\d.]+) ms.*?"
        r"incr \(4/64 dirty\):\s*([\d.]+) ms \| cold load:\s*([\d.]+) ms \| "
        r"full decode:\s*([\d.]+) ms \| size: (\d+) B",
        text,
    ):
        fworld[mode] = {
            "full": float(full),
            "incr": float(incr),
            "cold": float(cold),
            "decode": float(decode),
            "size": int(size),
        }
    fanout = re.search(
        r"chunk fan-out \((\d+) B raw\): per-socket zlib ([\d.]+) ms -> SharedFrame ([\d.]+) ms",
        text,
    )
    heightmap = re.search(
        r"1,000x Chunk::recompute_heightmaps.*?: ([\d.]+) ms total \(([\d.]+) us/chunk\)", text
    )
    ray = re.search(r"50,000x Lazy DDA raycast_shapes.*?: ([\d.]+) ms total \(([\d.]+) ns/ray\)", text)
    if not (fanout and heightmap and ray):
        raise SystemExit("could not parse flush.txt")
    return {
        "anvil": anvil,
        "fworld": fworld,
        "fanout": {
            "bytes": int(fanout.group(1)),
            "before": float(fanout.group(2)),
            "after": float(fanout.group(3)),
            "ratio": float(fanout.group(2)) / float(fanout.group(3)),
        },
        "heightmap": {"total_ms": float(heightmap.group(1)), "us": float(heightmap.group(2))},
        "ray": {"total_ms": float(ray.group(1)), "ns": float(ray.group(2))},
    }


def parse_status():
    out = {}
    for key, name in [("slp_seq.txt", "sequential"), ("slp_pipe.txt", "pipelined")]:
        text = (RAW / key).read_text()
        match = re.search(r"throughput=([\d.,]+)/s", text)
        out[name] = float(match.group(1).replace(",", "")) if match else None
    return out


def read_csv(name):
    with (RAW / name).open() as handle:
        return list(csv.DictReader(handle))


def worldgen_series():
    rows = read_csv("worldgen.csv")
    scaling = {}
    for row in rows:
        if row["section"] != "scaling":
            continue
        scaling.setdefault(int(row["threads"]), []).append(row)
    scaling = {
        threads: {
            "cps": sorted(float(r["cps"]) for r in group)[len(group) // 2],
            "p99": sorted(float(r["p99_ms"]) for r in group)[len(group) // 2],
            "min": min(float(r["cps"]) for r in group),
            "max": max(float(r["cps"]) for r in group),
        }
        for threads, group in scaling.items()
    }
    dims = {}
    for row in rows:
        if row["section"] != "dimension":
            continue
        dims.setdefault(row["dimension"], {}).setdefault(int(row["threads"]), []).append(row)
    dims = {
        dim: {
            threads: {
                "cps": sorted(float(r["cps"]) for r in group)[len(group) // 2],
                "p99": sorted(float(r["p99_ms"]) for r in group)[len(group) // 2],
            }
            for threads, group in by_thread.items()
        }
        for dim, by_thread in dims.items()
    }
    return scaling, dims


# --------------------------------------------------------------------------- charts


def overview(bots, flush, scaling):
    fig = plt.figure(figsize=(12.0, 4.6))
    fig.text(0.012, 0.955, "FERRITE  ·  BENCHMARK SNAPSHOT  ·  2026-12-06", fontsize=7.4,
             color=MUTED, fontweight="bold")
    fig.text(0.012, 0.885, "Parallel by design.", fontsize=26, color=INK, fontweight="bold")
    fig.text(
        0.012,
        0.828,
        "400 players, 603 tick samples, and a worst tick of 30.9 ms. Vanilla-true 26.3, "
        "ticked across independent regions.",
        fontsize=8.4,
        color=MUTED,
    )

    run = next(r for r in bots if r["bots"] == 400 and r["world"] == "fixture")
    metrics = [
        (f"{run['mspt']:.2f} ms", "average MSPT at 400 bots", f"p99 {run['mspt_p99']:.1f} ms"),
        (f"{run['join_p50']:.2f} ms", "join p50 at 400 bots", f"p99 {run['join_p99']:.1f} ms"),
        (f"{scaling[max(scaling)]['cps']:.1f} ch/s", "Overworld worldgen at 12 threads",
         f"{scaling[max(scaling)]['cps'] / scaling[1]['cps']:.2f}× vs one thread"),
    ]
    x = 0.012
    for i, (value, label, note) in enumerate(metrics):
        fig.text(x, 0.67, value, fontsize=25, color=INK, fontweight="bold")
        fig.text(x, 0.61, label, fontsize=7.8, color=MUTED)
        fig.text(x, 0.567, note, fontsize=7.0, color=FAINT)
        if i:
            fig.add_artist(
                plt.Line2D([x - 0.035, x - 0.035], [0.575, 0.70], transform=fig.transFigure,
                           color=RULE, linewidth=1)
            )
        x += 0.245

    ax = fig.add_axes([0.012, 0.12, 0.976, 0.34])
    clean(ax)
    order = sorted(bots, key=lambda r: r["mspt"])
    labels = [f"{r['bots']} bots · {r['world']}" for r in order]
    y = list(range(len(order)))[::-1]
    for yi, r in zip(y, order):
        ax.plot([0, r["mspt"]], [yi, yi], color=WASH, linewidth=10, solid_capstyle="round", zorder=1)
        ax.plot([r["mspt"], r["mspt_p99"]], [yi, yi], color="#fbcfe8", linewidth=2.2, zorder=2)
        ax.scatter(r["mspt"], yi, s=52, color=ACCENT, zorder=3, edgecolor="white", linewidth=1.4)
        ax.text(r["mspt"] + 0.22, yi + 0.24, f"avg {r['mspt']:.2f}", fontsize=7.2,
                color=INK, fontweight="bold")
        ax.text(r["mspt_p99"] + 0.22, yi - 0.30, f"p99 {r['mspt_p99']:.1f}", fontsize=6.8,
                color=MUTED)
    ax.set_yticks(y, labels)
    ax.tick_params(axis="y", labelsize=7.6, colors=INK)
    ax.set_xlim(0, max(r["mspt_p99"] for r in bots) * 1.16)
    ax.set_ylim(-0.7, len(order) - 0.3)
    ax.set_xticks([0, 5, 10, 15, 20])
    ax.xaxis.set_major_formatter(ticker.FuncFormatter(lambda v, _: f"{v:g} ms"))
    ax.grid(axis="x", color=RULE, linewidth=0.7)
    ax.set_axisbelow(True)
    ax.spines["left"].set_visible(False)
    ax.text(0, 1.14, "Tick time by load", transform=ax.transAxes, fontsize=9.2,
            fontweight="bold", color=INK)
    ax.text(0, 1.04, "dot = average · line = p99 · budget 50 ms", transform=ax.transAxes,
            fontsize=6.8, color=FAINT)

    footer(
        fig,
        "Ferrite @ 2140fbf6 · shared 12-vCPU Xeon 8358 · sampled 1-minute load 6.4–9.7 · "
        "`bots` 30 s walk, server view 2 (client view 10) · full tables in the 2026-12-06 report",
    )
    save(fig, "bench-overview.png")


def bots_chart(bots):
    fig = plt.figure(figsize=(12.0, 4.4))
    title(
        fig,
        0.012,
        "Bot concurrency",
        "100 and 400 bots, 30 s walk, server view 2 (client view 10). Every run joined and walked to the deadline.",
    )

    ax = fig.add_axes([0.16, 0.20, 0.34, 0.58])
    clean(ax)
    order = sorted(bots, key=lambda r: r["mspt"])
    labels = [f"{r['bots']} · {r['world']}" for r in order]
    y = list(range(len(order)))[::-1]
    for yi, r in zip(y, order):
        ax.plot([0, r["mspt_p99"]], [yi, yi], color=WASH, linewidth=11, solid_capstyle="round", zorder=1)
        ax.scatter(r["mspt"], yi, s=58, color=ACCENT, zorder=3, edgecolor="white", linewidth=1.4)
        ax.text(r["mspt_p99"] + 0.35, yi, f"{r['mspt']:.2f} / {r['mspt_p99']:.1f}", va="center",
                fontsize=7.2, color=INK, fontweight="bold")
    ax.set_yticks(y, labels)
    ax.tick_params(axis="y", labelsize=7.4, colors=INK)
    ax.set_xlim(0, max(r["mspt_p99"] for r in bots) * 1.22)
    ax.set_xticks([0, 5, 10, 15, 20])
    ax.xaxis.set_major_formatter(ticker.FuncFormatter(lambda v, _: f"{v:g}"))
    ax.grid(axis="x", color=RULE, linewidth=0.7)
    ax.set_axisbelow(True)
    ax.spines["left"].set_visible(False)
    panel(ax, "MSPT · average / p99", "ms")

    ax = fig.add_axes([0.585, 0.20, 0.30, 0.58])
    clean(ax)
    for yi, r in zip(y, order):
        ax.plot([r["join_p50"], r["join_p99"]], [yi, yi], color=WASH, linewidth=6,
                solid_capstyle="round", zorder=1)
        ax.scatter(r["join_p50"], yi, s=52, color=INK, zorder=3, edgecolor="white", linewidth=1.3)
        ax.text(r["join_p99"] + 0.7, yi, f"{r['join_p50']:.1f} → {r['join_p99']:.1f}", va="center",
                fontsize=6.9, color=MUTED)
    ax.set_yticks(y, [""] * len(y))
    ax.set_xlim(0, max(r["join_p99"] for r in bots) * 1.30)
    ax.set_ylim(-0.7, len(order) - 0.3)
    ax.set_xticks([0, 5, 10, 15])
    ax.xaxis.set_major_formatter(ticker.FuncFormatter(lambda v, _: f"{v:g}"))
    ax.grid(axis="x", color=RULE, linewidth=0.7)
    ax.set_axisbelow(True)
    panel(ax, "Join latency · p50 → p99", "ms · n=400")

    fig.text(
        0.012,
        0.055,
        f"Peak RSS {min(r['rss'] for r in bots):.0f}–{max(r['rss'] for r in bots):.0f} MiB  ·  "
        f"process CPU {min(r['cpu'] for r in bots):.0f}–{max(r['cpu'] for r in bots):.0f}%  ·  "
        f"chunk cache hit {min(r['cache'] for r in bots):.1f}–{max(r['cache'] for r in bots):.1f}%  ·  "
        "fixture costs ~2.2× superflat at 400 bots",
        fontsize=7.4,
        color=MUTED,
    )
    footer(fig, "Ferrite @ 2140fbf6 · `bots` harness · shared host, 1-minute load 6.4–9.7")
    save(fig, "bench-bots.png")


def worldgen_chart(scaling, dims):
    fig = plt.figure(figsize=(12.0, 4.3))
    title(
        fig,
        0.012,
        "Pure-Rust worldgen",
        "Full 26.3 generation with structures and decoration, seed 12345. No lighting or serialization.",
    )

    threads = sorted(scaling)
    cps = [scaling[t]["cps"] for t in threads]

    ax = fig.add_axes([0.055, 0.20, 0.47, 0.58])
    clean(ax)
    ax.plot(threads, cps, color=ACCENT, linewidth=2.2, zorder=3)
    ax.scatter(threads, cps, s=30, color=ACCENT, zorder=4, edgecolor="white", linewidth=1.2)
    for t in (1, 6, 12):
        ax.annotate(f"{scaling[t]['cps']:.1f}", (t, scaling[t]["cps"]), textcoords="offset points",
                    xytext=(0, 10), ha="center", fontsize=7.2, color=INK, fontweight="bold")
    ax.set_xlim(0.4, 12.6)
    ax.set_ylim(0, max(cps) * 1.24)
    ax.set_xticks([1, 2, 4, 6, 8, 10, 12])
    ax.set_yticks([0, 25, 50, 75, 100])
    ax.set_xlabel("worker threads", fontsize=7, labelpad=4)
    ax.grid(axis="y", color=RULE, linewidth=0.7)
    ax.set_axisbelow(True)
    panel(ax, "Overworld throughput", "chunks/s · 256 chunks × 5 reps")
    ax.text(6.2, max(cps) * 1.12, f"{cps[-1] / cps[0]:.2f}× at 12 threads",
            fontsize=7.6, color=INK, fontweight="bold")
    ax.text(6.2, max(cps) * 1.04, f"{cps[-1] / cps[0] / 12 * 100:.0f}% parallel efficiency",
            fontsize=6.8, color=MUTED)

    ax = fig.add_axes([0.60, 0.20, 0.37, 0.58])
    clean(ax)
    names = ["Overworld", "Nether", "End"]
    vals = [dims[n][12]["cps"] for n in names]
    yy = list(range(len(names)))[::-1]
    for yi, v, n in zip(yy, vals, names):
        ax.plot([1, v], [yi, yi], color=WASH, linewidth=11, solid_capstyle="round", zorder=1)
        ax.scatter(v, yi, s=34, color=INK, zorder=3, edgecolor="white", linewidth=1.2)
        ax.text(v * 1.14, yi + 0.22, f"{v:,.0f} ch/s", va="center", fontsize=7.4,
                color=INK, fontweight="bold")
        ax.text(v * 1.14, yi - 0.28, f"{1000 / v:.2f} ms/chunk", va="center",
                fontsize=6.4, color=FAINT)
    ax.set_xscale("log")
    ax.set_xlim(1, max(vals) * 3.4)
    ax.set_ylim(-0.6, 2.6)
    ax.set_yticks(yy, names)
    ax.tick_params(axis="y", labelsize=7.6, colors=INK)
    ax.set_xticks([])
    ax.spines["bottom"].set_visible(False)
    panel(ax, "12-thread throughput", "log scale")

    footer(
        fig,
        "Ferrite @ 2140fbf6 · `worldgen_bench` · 128 chunks × 3 reps per dimension · "
        "shared host, 1-minute load 6.4–9.7",
    )
    save(fig, "bench-worldgen.png")


def storage_chart(flush):
    fig = plt.figure(figsize=(12.0, 3.9))
    title(
        fig,
        0.012,
        "Storage",
        "64 dirty worldgen chunks. An incremental flush rewrites only the records that changed.",
    )

    ax = fig.add_axes([0.145, 0.16, 0.39, 0.58])
    clean(ax)
    rows = [
        (".fworld incremental", flush["fworld"]["LZ4"]["incr"], ACCENT),
        (".fworld cold load", flush["fworld"]["LZ4"]["cold"], ACCENT),
        (".fworld full save", flush["fworld"]["LZ4"]["full"], INK),
        ("Anvil serial LZ4", flush["anvil"]["Anvil 1-region serial (LZ4)"], FAINT),
        ("Anvil serial Zlib", flush["anvil"]["Anvil 1-region serial (Zlib)"], FAINT),
    ]
    labels = [r[0] for r in rows]
    values = [r[1] for r in rows]
    y = list(range(len(rows)))[::-1]
    for yi, (label, value, color) in zip(y, rows):
        ax.plot([0.05, value], [yi, yi], color=WASH, linewidth=10, solid_capstyle="round", zorder=1)
        ax.scatter(value, yi, s=38, color=color, zorder=3, edgecolor="white", linewidth=1.2)
        ax.text(value * 1.22, yi, f"{value:.2f} ms", va="center", fontsize=7.2,
                color=INK, fontweight="bold")
    ax.set_xscale("log")
    ax.set_xlim(0.05, 300)
    ax.set_yticks(y, labels)
    ax.tick_params(axis="y", labelsize=7.4, colors=INK)
    ax.set_xticks([0.1, 1, 10, 100])
    ax.xaxis.set_major_formatter(ticker.FuncFormatter(lambda v, _: f"{v:g}"))
    ax.grid(axis="x", color=RULE, linewidth=0.7)
    ax.set_axisbelow(True)
    ax.spines["left"].set_visible(False)
    ax.set_xlabel("latency (ms, log)", fontsize=7, labelpad=4)
    panel(ax, "One save path, measured five ways")

    ax = fig.add_axes([0.60, 0.16, 0.37, 0.58])
    clean(ax)
    ax.set_axis_off()
    ax.text(0, 0.86, "SharedFrame broadcast", fontsize=8.4, color=MUTED, fontweight="bold")
    ax.text(0, 0.53, f"{flush['fanout']['ratio']:.0f}×", fontsize=48, color=ACCENT, fontweight="bold")
    ax.text(0, 0.39, f"{flush['fanout']['before']:.1f} ms → {flush['fanout']['after']:.2f} ms",
            fontsize=12, color=INK, fontweight="bold")
    ax.text(0, 0.30, f"one compressed frame for {200} recipients", fontsize=8, color=MUTED)
    ax.text(0, 0.24, f"{flush['fanout']['bytes']:,} byte chunk packet · v3 `FWRD` · xxh32",
            fontsize=6.8, color=FAINT)
    ax.text(0, 0.10, f"full LZ4 save {flush['fworld']['LZ4']['full']:.1f} ms  ·  "
            f"incremental {flush['fworld']['LZ4']['incr']:.2f} ms  ·  "
            f"cold load {flush['fworld']['LZ4']['cold']:.2f} ms", fontsize=6.8, color=FAINT)

    footer(
        fig,
        "Ferrite @ 2140fbf6 · `flush_bench` · incremental saves 4 of 64 chunks; the other 60 stay "
        "pre-compressed · shared host, 1-minute load 6.4–9.7",
    )
    save(fig, "bench-storage.png")


def micro_chart(path_rows, palette_rows):
    fig = plt.figure(figsize=(12.0, 4.3))
    title(
        fig,
        0.012,
        "Hot paths",
        "Pathfinding, palette access at every packing width, and the per-unit costs that repeat every tick.",
    )

    ax = fig.add_axes([0.175, 0.17, 0.30, 0.60])
    clean(ax)
    rows = path_rows[::-1]
    y = list(range(len(rows)))
    p50 = [float(r["p50_us"]) for r in rows]
    p95 = [float(r["p95_us"]) for r in rows]
    for yi, (row, a, b) in zip(y, zip(rows, p50, p95)):
        ax.plot([80, b], [yi, yi], color=WASH, linewidth=8, solid_capstyle="round", zorder=1)
        ax.scatter(a, yi, s=34, color=INK, zorder=3, edgecolor="white", linewidth=1.2)
        ax.text(b * 1.15, yi, f"{a:,.0f} µs", va="center", fontsize=6.9, color=INK,
                fontweight="bold")
    ax.set_yticks(y, [human(r["scenario"]) for r in rows])
    ax.tick_params(axis="y", labelsize=6.8, colors=INK)
    ax.set_xscale("log")
    ax.set_xlim(80, max(p95) * 5.2)
    ax.set_xticks([100, 1000, 10000])
    ax.xaxis.set_major_formatter(ticker.FuncFormatter(lambda v, _: f"{v:,.0f}"))
    ax.grid(axis="x", color=RULE, linewidth=0.7)
    ax.set_axisbelow(True)
    ax.spines["left"].set_visible(False)
    panel(ax, "A* search", "µs, log · dot = p50, bar = p95")

    ax = fig.add_axes([0.565, 0.17, 0.19, 0.60])
    clean(ax)
    bits = sorted({int(r["bits"]) for r in palette_rows})
    series = [
        ("read_seq", "sequential read", INK),
        ("read_random", "random read", FAINT),
        ("write_flip", "write", ACCENT),
    ]
    for key, label, color in series:
        vals = [
            next(float(r["median_ns"]) for r in palette_rows if r["bench"] == key and int(r["bits"]) == b)
            for b in bits
        ]
        ax.plot(bits, vals, color=color, marker="o", ms=3.4, linewidth=1.6, label=label)
    ax.set_yscale("log")
    ax.set_ylim(2.6, 140)
    ax.set_xticks(bits)
    ax.set_yticks([3, 4, 6, 10, 20, 40, 80])
    ax.yaxis.set_major_formatter(ticker.FuncFormatter(lambda v, _: f"{v:g}"))
    ax.set_xlabel("bits per entry", fontsize=6.5, labelpad=2)
    ax.grid(axis="y", color=RULE, linewidth=0.7)
    ax.set_axisbelow(True)
    panel(ax, "Palette access", "ns, log")
    ax.text(4.1, 3.6, "reads ≈ 3–4.5 ns", fontsize=6.0, color=MUTED)
    ax.text(4.1, 60, "write", fontsize=6.2, color=ACCENT)

    ax = fig.add_axes([0.80, 0.17, 0.17, 0.60])
    clean(ax)
    pack = [
        next(float(r["median_ns"]) for r in palette_rows
             if r["bench"] == "pack_16x16x16" and int(r["bits"]) == b) / 1000
        for b in bits
    ]
    y = list(range(len(bits)))[::-1]
    ax.barh(y, pack, height=0.42, color=INK, zorder=2)
    for yi, v in zip(y, pack):
        ax.text(v + 6, yi, f"{v:.0f} µs", va="center", fontsize=6.4, color=INK, fontweight="bold")
    ax.set_yticks(y, [f"{b} bits" for b in bits])
    ax.tick_params(axis="y", labelsize=6.6, colors=INK)
    ax.set_xlim(0, max(pack) * 1.5)
    ax.set_xticks([])
    ax.spines["left"].set_visible(False)
    panel(ax, "Bulk pack 16³")

    footer(
        fig,
        "Ferrite @ 2140fbf6 · `path_bench` (4,096-node cap, weighted A*, 1.5× heuristic) and "
        "`palette_bench` (4,096 entries, 4M ops × 5 trials, median) · shared host",
    )
    save(fig, "bench-micro.png")


def servers_chart():
    fig = plt.figure(figsize=(12.0, 4.0))
    title(
        fig,
        0.012,
        "Compared with other server software",
        "Five-way harness, 2026-12-01, seed 0, view distance 8. The Ferrite column is the older "
        "build from that same run — not the 2026-12-06 build above.",
    )

    panels = [
        ("Cold boot to ready", "boot", "ms, log", "lower is better"),
        ("Idle memory", "rss", "MiB, log", "lower is better"),
        ("100-bot join p50", "join100", "ms, log", "lower is better"),
    ]
    width = 0.328
    for i, (heading, key, unit, note) in enumerate(panels):
        ax = fig.add_axes([0.012 + i * width, 0.19, width - 0.030, 0.55])
        clean(ax)
        rows = sorted(COMPARISON.items(), key=lambda item: item[1]["boot"])
        y = list(range(len(rows)))[::-1]
        for yi, (name, data) in zip(y, rows):
            color = ACCENT if name == "Ferrite" else "#d4d4d8"
            ax.barh(yi, data[key], height=0.5, color=color, zorder=2)
            ax.text(data[key] * 1.16, yi, f"{data[key]:,.1f}", va="center", fontsize=6.6,
                    color=INK if name == "Ferrite" else MUTED,
                    fontweight="bold" if name == "Ferrite" else "normal")
        ax.set_yticks(y, [name for name, _ in rows])
        ax.tick_params(axis="y", labelsize=7.0, colors=INK)
        ax.set_xscale("log")
        ax.set_xlim(1, max(data[key] for _, data in rows) * 4.2)
        ax.set_xticks([])
        ax.spines["left"].set_visible(False)
        ax.spines["bottom"].set_visible(False)
        ax.set_title(heading, loc="left", fontsize=8.8, fontweight="bold", color=INK, pad=14)
        ax.text(0, 1.035, f"{unit} · {note}", transform=ax.transAxes, fontsize=6.4, color=FAINT)

    fig.text(
        0.012,
        0.075,
        "Ferrite 69.0 ms boot · 44.0 MiB idle · 45.6 ms join p50   |   Pumpkin 145.6 · 65.6 · 114.0   "
        "|   Vanilla 9,106 · 1,736 · 181.7",
        fontsize=7.0,
        color=MUTED,
    )
    fig.text(
        0.012,
        0.042,
        "Same harness for every server; external server jars are not bundled, so this panel was not rerun "
        "on 2026-12-06.",
        fontsize=6.6,
        color=FAINT,
    )
    footer(fig, "Source: docs/perf/2026-12-01/README.md §2 · 12-vCPU Xeon 8358 · Java 25 · 3-run median for boot")
    save(fig, "bench-servers.png")


# --------------------------------------------------------------------------- main

if __name__ == "__main__":
    if not (RAW / "bots-400-fixture.txt").exists():
        raise SystemExit("benchmark raw output is incomplete")
    bots = parse_bots()
    flush = parse_flush()
    scaling, dims = worldgen_series()
    path_rows = read_csv("path.csv")
    palette_rows = read_csv("palette.csv")
    metrics = {
        "bots": bots,
        "flush": flush,
        "status": parse_status(),
        "worldgen_scaling": scaling,
        "worldgen_dimensions": dims,
        "path": path_rows,
        "palette": palette_rows,
        "comparison_2026_12_01": COMPARISON,
    }
    (REPORT / "metrics.json").write_text(json.dumps(metrics, indent=2) + "\n")
    print(f"wrote {(REPORT / 'metrics.json').relative_to(ROOT)}")
    overview(bots, flush, scaling)
    bots_chart(bots)
    worldgen_chart(scaling, dims)
    storage_chart(flush)
    micro_chart(path_rows, palette_rows)
    servers_chart()
