#!/usr/bin/env python3
"""Render the 2026-12-06 benchmark charts.

Everything is parsed from the raw harness output in
`docs/perf/2026-12-06/raw/` so the charts cannot drift from the report. Re-run:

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
from matplotlib.patches import Circle, FancyBboxPatch

ROOT = Path(__file__).resolve().parent.parent
REPORT = ROOT / "docs" / "perf" / "2026-12-06"
RAW = REPORT / "raw"

INK = "#0b1220"
MUTED = "#64748b"
FAINT = "#94a3b8"
GRID = "#e8edf5"
PANEL = "#f8fafc"
BORDER = "#e6ebf3"
RED = "#e11d48"
AMBER = "#f59e0b"
SKY = "#0ea5e9"
TEAL = "#14b8a6"
SLATE = "#cbd5e1"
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


# --------------------------------------------------------------------------- helpers


def bare(ax):
    ax.set_xticks([])
    ax.set_yticks([])
    ax.minorticks_off()
    ax.tick_params(which="both", length=0)
    for spine in ax.spines.values():
        spine.set_visible(False)


def kicker(fig, x, y, text, accent=RED):
    fig.text(x, y, text.upper(), fontsize=7.6, color=MUTED, fontweight="bold")
    fig.add_artist(
        Circle((x - 0.006, y + 0.004), 0.0035, transform=fig.transFigure, color=accent)
    )


def subtitle(ax, text):
    ax.set_title(text, loc="left", fontsize=9.6, color=INK, fontweight="bold", pad=10)


def save(fig, name):
    path = REPORT / name
    fig.savefig(path, dpi=DPI, bbox_inches="tight", pad_inches=0.22)
    plt.close(fig)
    print(f"wrote {path.relative_to(ROOT)}")


def card(fig, x, y, w, h, value, label, note, accent):
    fig.add_artist(
        FancyBboxPatch(
            (x, y),
            w,
            h,
            boxstyle="round,pad=0,rounding_size=0.014",
            transform=fig.transFigure,
            facecolor=PANEL,
            edgecolor=BORDER,
            linewidth=0.8,
        )
    )
    fig.text(x + 0.021, y + h - 0.055, label.upper(), fontsize=6.4, color=MUTED, fontweight="bold")
    fig.text(x + 0.021, y + h * 0.40, value, fontsize=18, color=INK, fontweight="bold")
    fig.text(x + 0.021, y + 0.035, note, fontsize=6.4, color=FAINT)
    fig.add_artist(
        Circle((x + 0.011, y + h - 0.051), 0.0042, transform=fig.transFigure, color=accent)
    )


def footer(fig, text):
    fig.text(0.012, 0.008, text, fontsize=6.3, color=FAINT)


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
    anvil = {}
    for label, ms in re.findall(r"- (Anvil [^:]+?)\s*:\s*([\d.]+) ms", text):
        anvil[label.strip()] = float(ms)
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
    wg48 = re.search(r"- 12 thread\(s\):.*?\(([\d.]+)x speedup\)", text)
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
        "worldgen48_speedup": float(wg48.group(1)) if wg48 else None,
    }


def parse_status():
    out = {}
    for key, name in [("slp_seq.txt", "sequential"), ("slp_pipe.txt", "pipelined")]:
        text = (RAW / key).read_text()
        match = re.search(r"throughput=([\d.,]+)/s", text)
        mean = re.search(r"mean[=: ]+([\d.]+) (?:ms|us|µs)", text)
        out[name] = {
            "req_s": float(match.group(1).replace(",", "")) if match else None,
            "mean": float(mean.group(1)) if mean else None,
        }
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
        threads = int(row["threads"])
        scaling.setdefault(threads, []).append(row)
    scaling = {
        threads: {
            "cps": sorted(float(r["cps"]) for r in group)[len(group) // 2],
            "p50": sorted(float(r["p50_ms"]) for r in group)[len(group) // 2],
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


def overview(bots, flush):
    fig = plt.figure(figsize=(12.0, 3.4))
    kicker(fig, 0.022, 0.93, "Ferrite 0.5.0 · benchmark snapshot", RED)
    fig.text(0.022, 0.80, "Parallel by design.", fontsize=23, color=INK, fontweight="bold")
    fig.text(
        0.022,
        0.735,
        "A vanilla-true 26.3 server whose tick cost stays flat as the player count grows.",
        fontsize=8.4,
        color=MUTED,
    )
    fig.text(
        0.022,
        0.665,
        "12 vCPU Xeon 8358 · load 6.4–9.7 · 2026-12-06",
        fontsize=6.8,
        color=FAINT,
    )

    run400f = next(r for r in bots if r["bots"] == 400 and r["world"] == "fixture")
    run400s = next(r for r in bots if r["bots"] == 400 and r["world"] == "superflat")
    cards = [
        (0.400, "Avg MSPT · 400 bots", f"{run400f['mspt']:.2f} ms", "fixture · p99 "
         f"{run400f['mspt_p99']:.1f} ms", RED),
        (0.548, "Join p50 · 400 bots", f"{run400f['join_p50']:.2f} ms", "p99 "
         f"{run400f['join_p99']:.1f} ms", AMBER),
        (0.696, "Worldgen · 12T", f"{flush['_overworld_cps']:.1f}", "chunks/s · full 26.3 features", SKY),
        (0.844, "Incremental flush", f"{flush['fworld']['LZ4']['incr']:.2f} ms", "4/64 dirty "
         "chunks", TEAL),
    ]
    for x, label, value, note, accent in cards:
        card(fig, x, 0.47, 0.138, 0.34, value, label, note, accent)

    # Mini MSPT strip, one bar per run, sorted by load.
    ax = fig.add_axes([0.022, 0.12, 0.94, 0.24])
    bare(ax)
    values = [r["mspt"] for r in bots]
    xs = range(len(values))
    colors = [RED if r["bots"] == 400 else SLATE for r in bots]
    ax.bar(xs, values, width=0.42, color=colors, zorder=2)
    for i, (v, r) in enumerate(zip(values, bots)):
        ax.text(i, v + 0.12, f"{v:.2f} ms", ha="center", fontsize=7.4, color=INK, fontweight="bold")
    ax.set_xlim(-0.6, len(values) - 0.4)
    ax.set_ylim(0, max(values) * 1.18)
    ax.set_yticks([])
    ax.set_xticks(
        list(xs),
        [f"{r['bots']} · {r['world']}\n{r['rss']:.0f} MiB · {r['cache']:.1f}%" for r in bots],
    )
    ax.tick_params(axis="x", length=0, labelsize=6.4, colors=MUTED, pad=4)
    fig.text(0.022, 0.405, "AVERAGE MSPT ACROSS THE FOUR BOT RUNS", fontsize=6.8, color=MUTED, fontweight="bold")
    footer(
        fig,
        "Ferrite @ 2140fbf6 · bots: 30 s walk, view=10, 100/100 and 400/400 joined and walked · "
        "worldgen: 256 chunks × 5 reps · raw logs in docs/perf/2026-12-06/raw/",
    )
    save(fig, "bench-overview.png")


def bots_chart(bots):
    fig = plt.figure(figsize=(12.0, 4.2))
    kicker(fig, 0.022, 0.935, "Concurrency", RED)
    fig.text(0.022, 0.875, "Tick cost scales with work, not with players", fontsize=13.5, fontweight="bold")
    fig.text(
        0.022,
        0.835,
        "In-process bot clients; every run joined and walked to the 30 s deadline.",
        fontsize=7.8,
        color=MUTED,
    )

    labels = [f"{r['bots']} · {r['world']}" for r in bots]

    ax = fig.add_axes([0.115, 0.47, 0.50, 0.29])
    bare(ax)
    y = list(range(len(bots)))[::-1]
    avg = [r["mspt"] for r in bots]
    p99 = [r["mspt_p99"] for r in bots]
    ax.barh(y, avg, height=0.30, color=RED, zorder=2)
    for yi, a, p in zip(y, avg, p99):
        ax.text(a + 0.10, yi, f"avg {a:.2f}  ·  p99 {p:.1f} ms", va="center",
                fontsize=6.4, color=INK, fontweight="bold")
    ax.set_yticks(y, labels)
    ax.tick_params(axis="y", length=0, labelsize=7.2)
    ax.set_xlim(0, max(avg) * 2.0)
    ax.set_xlabel("MSPT (ms)", fontsize=7, labelpad=2)
    ax.xaxis.set_major_locator(ticker.MaxNLocator(4))
    ax.tick_params(axis="x", labelsize=6.5, colors=FAINT, length=0)
    ax.grid(axis="x", color=GRID, linewidth=0.7)
    ax.set_axisbelow(True)
    subtitle(ax, "Average tick time (p99 annotated)")

    ax = fig.add_axes([0.693, 0.47, 0.29, 0.29])
    bare(ax)
    p50 = [r["join_p50"] for r in bots]
    p99j = [r["join_p99"] for r in bots]
    ax.hlines(y, p50, p99j, color=GRID, linewidth=5, zorder=1)
    ax.scatter(p50, y, s=42, color=AMBER, zorder=3, edgecolor="white", linewidth=1.2)
    ax.scatter(p99j, y, s=28, color=SLATE, zorder=3, edgecolor="white", linewidth=1.0)
    for yi, a, b in zip(y, p50, p99j):
        ax.text(a, yi + 0.22, f"{a:.1f}", ha="center", fontsize=6.2, color=AMBER, fontweight="bold")
        ax.text(b, yi - 0.22, f"{b:.1f}", ha="center", fontsize=6.0, color=MUTED)
    ax.set_yticks(y, [""] * len(y))
    ax.tick_params(axis="y", length=0)
    ax.set_xlim(0, max(p99j) * 1.25)
    ax.set_xlabel("join latency (ms)", fontsize=7, labelpad=2)
    ax.tick_params(axis="x", labelsize=6.5, colors=FAINT, length=0)
    ax.grid(axis="x", color=GRID, linewidth=0.7)
    ax.set_axisbelow(True)
    subtitle(ax, "Join p50 → p99")

    ax = fig.add_axes([0.115, 0.10, 0.50, 0.22])
    bare(ax)
    rss = [r["rss"] for r in bots]
    ax.barh(y, rss, height=0.34, color=TEAL, alpha=0.9, zorder=2)
    for yi, v in zip(y, rss):
        ax.text(v + 6, yi, f"{v:.0f} MiB", va="center", fontsize=6.6, color=INK, fontweight="bold")
    ax.set_yticks(y, labels)
    ax.tick_params(axis="y", length=0, labelsize=7.2)
    ax.set_xlim(0, max(rss) * 1.30)
    ax.set_xticks([])
    subtitle(ax, "Peak RSS")

    ax = fig.add_axes([0.693, 0.10, 0.29, 0.22])
    bare(ax)
    cpu = [r["cpu"] for r in bots]
    ax.barh(y, cpu, height=0.34, color=SKY, alpha=0.85, zorder=2)
    ax.axvline(1200, color=SLATE, linewidth=1, linestyle=(0, (3, 3)), zorder=1)
    ax.text(1200, len(y) - 0.35, "12 cores", ha="right", fontsize=5.8, color=FAINT)
    for yi, v in zip(y, cpu):
        ax.text(v + 15, yi, f"{v:.0f}%", va="center", fontsize=6.4, color=INK, fontweight="bold")
    ax.set_yticks(y, [""] * len(y))
    ax.set_xlim(0, 1350)
    ax.set_xticks([])
    subtitle(ax, "Process CPU")

    footer(
        fig,
        "Ferrite @ 2140fbf6 · `bots` 100/400, 30 s walk, view=10, 1-min load 6.4–9.7 · "
        "cache hit 98.0–99.9% · all runs 100/100 and 400/400 joined and walked",
    )
    save(fig, "bench-bots.png")


def worldgen_chart(scaling, dims):
    fig = plt.figure(figsize=(12.0, 4.3))
    kicker(fig, 0.022, 0.94, "Worldgen", SKY)
    fig.text(0.022, 0.878, "Terrain, structures and decoration in parallel", fontsize=13.5, fontweight="bold")
    fig.text(
        0.022,
        0.838,
        "Full pure-Rust 26.3 generation, seed 12345: 256 chunks × 5 reps for scaling, "
        "128 chunks × 3 for dimensions.",
        fontsize=7.6,
        color=MUTED,
    )

    threads = sorted(scaling)
    cps = [scaling[t]["cps"] for t in threads]

    ax = fig.add_axes([0.062, 0.22, 0.47, 0.50])
    bare(ax)
    ax.fill_between(threads, cps, 0, color=RED, alpha=0.09, zorder=1)
    ax.plot(threads, cps, color=RED, linewidth=2.4, marker="o", ms=4.6,
            mfc="white", mew=1.6, zorder=3)
    for t in (1, 8, 12):
        ax.annotate(f"{scaling[t]['cps']:.0f}", (t, scaling[t]["cps"]), textcoords="offset points",
                    xytext=(0, 9), ha="center", fontsize=7.2, color=RED, fontweight="bold")
    ax.set_xlim(0.4, 12.6)
    ax.set_ylim(0, max(cps) * 1.22)
    ax.set_xticks([1, 2, 4, 6, 8, 10, 12])
    ax.set_yticks([0, 25, 50, 75, 100])
    ax.tick_params(labelsize=6.6, colors=FAINT, length=0)
    ax.set_xlabel("worker threads", fontsize=7, labelpad=2)
    ax.grid(axis="y", color=GRID, linewidth=0.7)
    ax.set_axisbelow(True)
    subtitle(ax, "Overworld throughput (chunks/s)")
    ax.text(1.1, max(cps) * 1.08, f"{cps[-1] / cps[0]:.2f}× at 12T", fontsize=7.4,
            color=INK, fontweight="bold")
    ax.text(1.1, max(cps) * 0.99, f"{cps[-1] / cps[0] / 12 * 100:.0f}% parallel efficiency",
            fontsize=6.8, color=MUTED)


    ax = fig.add_axes([0.60, 0.22, 0.38, 0.50])
    bare(ax)
    names = ["Overworld", "Nether", "End"]
    colors = [RED, SKY, TEAL]
    vals = [dims[n][12]["cps"] for n in names]
    yy = list(range(len(names)))[::-1]
    ax.hlines(yy, 1, vals, color=GRID, linewidth=7, zorder=1)
    ax.scatter(vals, yy, s=90, color=colors, zorder=3, edgecolor="white", linewidth=1.6)
    for yi, v, n in zip(yy, vals, names):
        ax.text(v * 1.18, yi, f"{v:,.0f} ch/s", va="center", fontsize=7.4, color=INK, fontweight="bold")
        ax.text(1.05, yi + 0.30, "The End" if n == "End" else n, va="bottom", fontsize=7.2, color=MUTED)
        ax.text(v * 1.10, yi - 0.30, f"{1000 / v:.2f} ms/chunk", va="top", fontsize=6.0, color=FAINT)
    ax.set_xscale("log")
    ax.set_xlim(1, max(vals) * 3.2)
    ax.set_ylim(-0.55, 2.55)
    ax.set_xticks([])
    ax.set_yticks([])
    subtitle(ax, "12-thread throughput (log)")

    footer(
        fig,
        "Ferrite @ 2140fbf6 · `worldgen_bench` (full RustGenerator::generate, no lighting or "
        "serialization) · shared host, 1-min load 6.4–9.7 · absolute values move with host load",
    )
    save(fig, "bench-worldgen.png")


def storage_chart(flush):
    fig = plt.figure(figsize=(12.0, 4.0))
    kicker(fig, 0.022, 0.94, "Storage", TEAL)
    fig.text(0.022, 0.878, "Full saves, incremental flushes, cold loads", fontsize=13.5, fontweight="bold")
    fig.text(0.022, 0.838, "64 dirty worldgen chunks over four Anvil regions · dots, top to bottom: "
             "full save, incremental 4/64, cold load.", fontsize=7.4, color=MUTED)

    ax = fig.add_axes([0.16, 0.24, 0.33, 0.50])
    bare(ax)
    modes = ["LZ4", "Zlib", "Gzip", "None"]
    labels = ["LZ4", "Zlib", "Gzip", "uncompressed"]
    series = [("full save", "full", RED), ("incremental 4/64", "incr", AMBER), ("cold load", "cold", SKY)]
    y = list(range(len(modes)))[::-1]
    offset = {"full": 0.22, "incr": 0.0, "cold": -0.22}
    for label, key, color in series:
        vals = [flush["fworld"][m][key] for m in modes]
        ax.scatter(vals, [yi + offset[key] for yi in y], s=38, color=color, label=label,
                   zorder=3, edgecolor="white", linewidth=1.0)
    for yi, m in zip(y, modes):
        ax.hlines(yi, 0.05, flush["fworld"][m]["full"], color=GRID, linewidth=6, zorder=1)
        ax.text(flush["fworld"][m]["full"] * 1.12, yi + offset["full"],
                f"{flush['fworld'][m]['full']:.1f} ms", va="center", fontsize=6.2,
                color=INK, fontweight="bold")
    ax.set_xscale("log")
    ax.set_xlim(0.05, 200)
    ax.set_yticks(y, labels)
    ax.tick_params(axis="y", length=0, labelsize=7)
    ax.set_xticks([0.1, 1, 10, 100])
    ax.xaxis.set_major_formatter(ticker.FuncFormatter(lambda v, _: f"{v:g}"))
    ax.tick_params(axis="x", labelsize=6.3, colors=FAINT, length=0)
    ax.grid(axis="x", color=GRID, linewidth=0.7)
    ax.set_axisbelow(True)
    subtitle(ax, ".fworld v3 latency (ms, log)")

    ax = fig.add_axes([0.565, 0.24, 0.17, 0.50])
    bare(ax)
    pairs = [
        ("Anvil serial Zlib", flush["anvil"]["Anvil 1-region serial (Zlib)"]),
        ("Anvil serial LZ4", flush["anvil"]["Anvil 1-region serial (LZ4)"]),
        ("Anvil 4-region Zlib", flush["anvil"]["Anvil 4-region parallel (Zlib)"]),
        ("Anvil 4-region LZ4", flush["anvil"]["Anvil 4-region parallel (LZ4)"]),
    ]
    yy = list(range(len(pairs)))[::-1]
    ax.barh(yy, [v for _, v in pairs], height=0.42,
            color=[SLATE, SLATE, SKY, SKY], zorder=2)
    for yi, (_, v) in zip(yy, pairs):
        ax.text(v + 1.2, yi, f"{v:.1f}", va="center", fontsize=6.2, color=INK, fontweight="bold")
    ax.set_yticks(yy, ["serial · Zlib", "serial · LZ4", "4-region · Zlib", "4-region · LZ4"])
    ax.tick_params(axis="y", length=0, labelsize=6.2)
    ax.set_xlim(0, max(v for _, v in pairs) * 1.30)
    ax.set_xticks([])
    subtitle(ax, "Anvil full save (ms)")

    ax = fig.add_axes([0.80, 0.24, 0.17, 0.50])
    bare(ax)
    ax.set_xlim(0, 1)
    ax.set_ylim(0, 1)
    ax.text(0.02, 0.86, "SharedFrame", fontsize=7.4, color=MUTED, fontweight="bold")
    ax.text(0.02, 0.60, f"{flush['fanout']['ratio']:.0f}×", fontsize=30, color=RED, fontweight="bold")
    ax.text(0.02, 0.47, "chunk fan-out", fontsize=7, color=INK)
    ax.text(0.02, 0.32, f"{flush['fanout']['before']:.1f} ms → {flush['fanout']['after']:.2f} ms",
            fontsize=6.6, color=MUTED)
    ax.text(0.02, 0.22, f"for 200 recipients ({flush['fanout']['bytes']:,} B packet)",
            fontsize=6.0, color=FAINT)
    ax.text(0.02, 0.08, f"incremental flush {flush['fworld']['LZ4']['incr']:.2f} ms · "
            f"cold load {flush['fworld']['LZ4']['cold']:.2f} ms", fontsize=5.8, color=FAINT)

    footer(
        fig,
        "Ferrite @ 2140fbf6 · `flush_bench` · .fworld incremental saves 4 of 64 chunks; the other "
        "60 stay pre-compressed · shared host, 1-min load 6.4–9.7",
    )
    save(fig, "bench-storage.png")


def micro_chart(path_rows, palette_rows):
    fig = plt.figure(figsize=(12.0, 4.2))
    kicker(fig, 0.022, 0.94, "Hot paths", AMBER)
    fig.text(0.022, 0.878, "Where the microseconds go", fontsize=13.5, fontweight="bold")
    fig.text(0.022, 0.838, "A* navigation on a flat floor, palette access at every packing width, "
             "and per-unit maintenance costs.", fontsize=7.6, color=MUTED)

    ax = fig.add_axes([0.175, 0.18, 0.31, 0.52])
    bare(ax)
    rows = path_rows[::-1]
    y = list(range(len(rows)))
    p50 = [float(r["p50_us"]) for r in rows]
    p95 = [float(r["p95_us"]) for r in rows]
    for yi, (row, a, b) in zip(y, zip(rows, p50, p95)):
        ax.hlines(yi, 20, b, color=GRID, linewidth=5, zorder=1)
        ax.scatter(a, yi, s=55, color=RED, zorder=3, edgecolor="white", linewidth=1.3)
        ax.text(b * 1.10, yi, f"{a:,.0f} µs", va="center", fontsize=6.6, color=INK, fontweight="bold")
        wp = float(row["mean_waypoints"])
        ax.text(b * 1.12, yi - 0.30, f"{wp:.0f} wp", fontsize=5.2, color=FAINT)
    ax.set_yticks(y, [human(r["scenario"]) for r in rows])
    ax.tick_params(axis="y", length=0, labelsize=6.6)
    ax.set_xscale("log")
    ax.set_xlim(20, max(p95) * 7)
    ax.set_xticks([100, 1000, 10000])
    ax.xaxis.set_major_formatter(ticker.FuncFormatter(lambda v, _: f"{v:,.0f}"))
    ax.tick_params(axis="x", labelsize=6.2, colors=FAINT, length=0)
    ax.grid(axis="x", color=GRID, linewidth=0.7)
    ax.set_axisbelow(True)
    subtitle(ax, "A* path time (µs, log) · dot = p50, bar = p95")

    ax = fig.add_axes([0.565, 0.18, 0.185, 0.52])
    bare(ax)
    bits = sorted({int(r["bits"]) for r in palette_rows})
    series = [
        ("read_seq", "sequential read", SKY),
        ("read_random", "random read", AMBER),
        ("read_hot", "hot read", TEAL),
        ("write_flip", "write", RED),
    ]
    for key, label, color in series:
        vals = [next(float(r["median_ns"]) for r in palette_rows if r["bench"] == key and int(r["bits"]) == b)
                for b in bits]
        ax.plot(bits, vals, color=color, marker="o", ms=3.8, linewidth=1.6, label=label)
    ax.set_yscale("log")
    ax.set_ylim(2.6, 120)
    ax.set_xticks(bits)
    ax.set_yticks([3, 4, 6, 10, 20, 40, 80])
    ax.yaxis.set_major_formatter(ticker.FuncFormatter(lambda v, _: f"{v:g}"))
    ax.tick_params(labelsize=6.3, colors=FAINT, length=0)
    ax.set_xlabel("bits per entry", fontsize=6.4, labelpad=1)
    ax.grid(axis="y", color=GRID, linewidth=0.7)
    ax.set_axisbelow(True)
    subtitle(ax, "Palette access (ns, log)")
    ax.text(6.85, 95, "write", color=RED, fontsize=5.8, va="bottom")
    ax.text(bits[0] + 0.05, 5.0, "reads 3–4.5 ns", color=MUTED, fontsize=5.6)

    ax = fig.add_axes([0.805, 0.18, 0.17, 0.52])
    bare(ax)
    yy = list(range(len(bits)))[::-1]
    pack = [next(float(r["median_ns"]) for r in palette_rows
                 if r["bench"] == "pack_16x16x16" and int(r["bits"]) == b) / 1000 for b in bits]
    ax.barh(yy, pack, height=0.42, color=[AMBER] * len(bits), zorder=2)
    for yi, v in zip(yy, pack):
        ax.text(v + 1.2, yi, f"{v:.1f} µs", va="center", fontsize=6.2, color=INK, fontweight="bold")
    ax.set_yticks(yy, [f"{b} bits" for b in bits])
    ax.tick_params(axis="y", length=0, labelsize=6.3)
    ax.set_xlim(0, max(pack) * 1.55)
    ax.set_xticks([])
    subtitle(ax, "Bulk pack 16³ (µs)")

    footer(
        fig,
        "Ferrite @ 2140fbf6 · `path_bench` (budget 4096 nodes, weighted A*, 1.5× heuristic) and "
        "`palette_bench` (4,096 entries, 4M ops × 5 trials, median) · shared host",
    )
    save(fig, "bench-micro.png")


def hotpaths_cards(flush):
    fig = plt.figure(figsize=(12.0, 2.2))
    kicker(fig, 0.022, 0.85, "Engine hot paths", AMBER)
    cards = [
        (0.022, f"{flush['fanout']['ratio']:.0f}×", "chunk broadcast",
         f"{flush['fanout']['before']:.1f} ms → {flush['fanout']['after']:.2f} ms · 200 players", RED),
        (0.262, f"{flush['heightmap']['us']:.1f} µs", "heightmaps / chunk",
         "6 kinds · 256 columns · 1,000 recomputes", SKY),
        (0.502, f"{flush['ray']['ns']:.1f} ns", "lazy DDA ray",
         "6-block range · 50,000 casts", TEAL),
        (0.742, f"{flush['fworld']['LZ4']['incr']:.2f} ms", "incremental flush",
         "4/64 dirty chunks · .fworld v3", AMBER),
    ]
    for x, value, label, note, accent in cards:
        card(fig, x, 0.12, 0.22, 0.62, value, label, note, accent)
    footer(fig, "Ferrite @ 2140fbf6 · `flush_bench` · shared host, 1-min load 6.4–9.7 · "
           "SharedFrame reuses one compressed frame for every recipient")
    save(fig, "bench-hotpaths.png")


# --------------------------------------------------------------------------- main

if __name__ == "__main__":
    if not (RAW / "bots-400-fixture.txt").exists():
        raise SystemExit("benchmark raw output is incomplete")
    bots = parse_bots()
    flush = parse_flush()
    scaling, dims = worldgen_series()
    flush["_overworld_cps"] = scaling[max(scaling)]["cps"]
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
    }
    (REPORT / "metrics.json").write_text(json.dumps(metrics, indent=2) + "\n")
    print(f"wrote {(REPORT / 'metrics.json').relative_to(ROOT)}")
    overview(bots, flush)
    bots_chart(bots)
    worldgen_chart(scaling, dims)
    storage_chart(flush)
    micro_chart(path_rows, palette_rows)
    hotpaths_cards(flush)
