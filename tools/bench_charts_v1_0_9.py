#!/usr/bin/env python3
"""Render modern v1.0.9 benchmark charts + v0.5.0 -> v1.0.0 -> v1.0.5 -> v1.0.6 -> v1.0.9
progression and a prominent 4-panel Paper/Folia/Pumpkin/Vanilla comparison chart.

Usage:
    python3 tools/bench_charts_v1_0_9.py
"""

import csv
import json
import re
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.patches as mpatches
import matplotlib.pyplot as plt

ROOT = Path(__file__).resolve().parent.parent
V109 = ROOT / "docs" / "perf" / "v1.0.9"
V109_RAW = V109 / "raw"
V109_EXT = ROOT / "docs" / "perf" / "v1.0.9-extreme"
V109_EXT_RAW = V109_EXT / "raw"

V050_METRICS = ROOT / "docs" / "perf" / "2026-12-06" / "metrics.json"
V050_EXT_METRICS = ROOT / "docs" / "perf" / "2026-12-06-extreme" / "metrics.json"
V100_METRICS = ROOT / "docs" / "perf" / "v1.0.0" / "metrics.json"
V100_EXT_METRICS = ROOT / "docs" / "perf" / "v1.0.0-extreme" / "metrics.json"
V105_METRICS = ROOT / "docs" / "perf" / "v1.0.5" / "metrics.json"
V105_EXT_METRICS = ROOT / "docs" / "perf" / "v1.0.5-extreme" / "metrics.json"
V106_METRICS = ROOT / "docs" / "perf" / "v1.0.6" / "metrics.json"
V106_EXT_METRICS = ROOT / "docs" / "perf" / "v1.0.6-extreme" / "metrics.json"

BG = "#ffffff"
CARD = "#f8fafc"
BORDER = "#e2e8f0"
GRID = "#f1f5f9"
INK = "#0f172a"
SLATE = "#334155"
MUTED = "#64748b"
FAINT = "#94a3b8"
ACCENT = "#e11d48"
ACCENT_SOFT = "#ffe4e6"
EMERALD = "#059669"
EMERALD_SOFT = "#d1fae5"
INDIGO = "#4f46e5"
AMBER = "#d97706"
AMBER_SOFT = "#fef3c7"
DPI = 220

plt.rcParams.update(
    {
        "font.family": "DejaVu Sans",
        "font.size": 8.5,
        "text.color": INK,
        "axes.labelcolor": MUTED,
        "xtick.color": MUTED,
        "ytick.color": MUTED,
        "figure.facecolor": BG,
        "axes.facecolor": "none",
        "savefig.facecolor": BG,
    }
)

# Historical 5-way server comparison snapshot (2026-12-01 external harness)
COMPARISON = {
    "Ferrite": {"boot": 69.0, "rss": 44.0, "join100": 45.59, "rss100": 142.8},
    "Pumpkin": {"boot": 145.6, "rss": 65.6, "join100": 113.98, "rss100": 625.0},
    "Vanilla": {"boot": 9106.0, "rss": 1735.9, "join100": 181.73, "rss100": 2095.3},
    "Paper": {"boot": 13331.4, "rss": 2209.9, "join100": 602.62, "rss100": 2585.6},
    "Folia": {"boot": 11645.8, "rss": 2254.8, "join100": 3427.2, "rss100": 2526.9},
}

EXTREME_SCENARIOS = {
    "view2-100": "fixture-view2-100.txt",
    "view2-200": "fixture-view2-200.txt",
    "view2-400": "fixture-view2-400.txt",
    "view2-600": "fixture-view2-600.txt",
    "view2-800": "fixture-view2-800.txt",
    "view2-1000": "fixture-view2-1000.txt",
    "view2-800-storm1": "fixture-view2-800-storm1.txt",
    "view2-800-still": "fixture-view2-800-still.txt",
    "view6-400": "fixture-view6-400.txt",
    "view6-800": "fixture-view6-800.txt",
    "view6-800-queue2": "fixture-view6-800-queue2.txt",
    "view10-400": "fixture-view10-400.txt",
    "view10-800": "fixture-view10-800.txt",
    "view16-200": "fixture-view16-200.txt",
    "view10-400-forceload": "fixture-view10-400-forceload.txt",
}


def style_ax(ax, grid_axis="y"):
    for side in ("top", "right"):
        ax.spines[side].set_visible(False)
    for side in ("left", "bottom"):
        ax.spines[side].set_color(BORDER)
        ax.spines[side].set_linewidth(0.9)
    ax.tick_params(which="both", length=0, labelsize=7.5, colors=MUTED, pad=5)
    if grid_axis:
        ax.grid(axis=grid_axis, color=GRID, linewidth=0.9, zorder=0)
        ax.set_axisbelow(True)


def add_header(fig, kicker, heading, subtitle):
    fig.text(0.015, 0.965, kicker, fontsize=7.2, fontweight="bold", color=ACCENT)
    fig.text(0.015, 0.905, heading, fontsize=15.5, fontweight="bold", color=INK)
    fig.text(0.015, 0.858, subtitle, fontsize=8.0, color=MUTED)


def add_footer(fig, text):
    fig.text(0.015, 0.012, text, fontsize=6.5, color=FAINT)


def save_fig(fig, path):
    path.parent.mkdir(parents=True, exist_ok=True)
    fig.savefig(path, dpi=DPI, bbox_inches="tight", pad_inches=0.25)
    plt.close(fig)
    print(f"wrote {path.relative_to(ROOT)}")


def pct_delta(old, new):
    return 0.0 if old == 0 else (new - old) / old * 100.0


def fmt_delta(pct, lower_is_better=True):
    good = (pct <= 0) if lower_is_better else (pct >= 0)
    arrow = "▼" if pct < 0 else "▲"
    sign = "+" if pct > 0 else ""
    return f"{arrow} {sign}{pct:.1f}%", good


def parse_bots():
    runs = []
    for path, bots, world in [
        ("bots-100-superflat.txt", 100, "superflat"),
        ("bots-100-fixture.txt", 100, "fixture"),
        ("bots-400-superflat.txt", 400, "superflat"),
        ("bots-400-fixture.txt", 400, "fixture"),
    ]:
        text = (V109_RAW / path).read_text()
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
    text = (V109_RAW / "flush.txt").read_text()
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
    ray = re.search(
        r"50,000x Lazy DDA raycast_shapes.*?: ([\d.]+) ms total \(([\d.]+) ns/ray\)", text
    )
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
        text = (V109_RAW / key).read_text()
        m = re.search(r"throughput=([\d.,]+)/s", text)
        out[name] = float(m.group(1).replace(",", "")) if m else None
    return out


def parse_worldgen():
    wtxt = (V109_RAW / "worldgen.txt").read_text()
    scaling = {}
    in_scale = False
    for line in wtxt.splitlines():
        if "Overworld thread scaling" in line:
            in_scale = True
            continue
        if "Dimension throughput" in line:
            in_scale = False
            continue
        if in_scale:
            m = re.match(r"\s*(\d+)\s+([\d.]+)\s+([\d.]+)[–-]([\d.]+)\s+[\d.]+x\s+[\d.]+%\s+[\d.]+\s+([\d.]+)", line)
            if m:
                scaling[int(m.group(1))] = {
                    "cps": float(m.group(2)),
                    "min": float(m.group(3)),
                    "max": float(m.group(4)),
                    "p99": float(m.group(5)),
                }
    dims = {}
    for m in re.finditer(r"^\s*(Overworld|Nether|End)\s+(\d+)\s+([\d.]+)\s+[\d.]+[–-][\d.]+\s+[\d.]+\s+([\d.]+)", wtxt, re.M):
        dims.setdefault(m.group(1), {})[int(m.group(2))] = {
            "cps": float(m.group(3)),
            "p99": float(m.group(4)),
        }
    return scaling, dims


def parse_extreme_run(path):
    text = path.read_text()
    work = re.search(
        r"workload: bots=(\d+), joined=(\d+)/(\d+), walked_to_deadline=(\d+)/(\d+),"
        r".*?stagger_ms=(\d+), server_view=(\d+), client_view=(\d+), still=(true|false),"
        r" send_queue_mb=([\d.]+), elapsed_s=([\d.]+)",
        text,
    )
    join = re.search(
        r"bot join time: n=\d+, p50=([\d.]+) ms, p90=([\d.]+) ms, p99=([\d.]+) ms, max=([\d.]+) ms",
        text,
    )
    summary = re.search(
        r"avg_mspt=([\d.]+), p99_mspt=([\d.]+), rss_mb=([\d.]+), cpu_percent=([\d.]+),"
        r" samples=(\d+), cache_hit_rate=([\d.]+)%",
        text,
    )
    mspt_dist = re.search(r"mspt distribution: n=\d+, p50=([\d.]+), p90=([\d.]+), p99=([\d.]+), max=([\d.]+)", text)
    return {
        "bots": int(work.group(1)),
        "joined": int(work.group(2)),
        "walked": int(work.group(4)),
        "stagger_ms": int(work.group(6)),
        "server_view": int(work.group(7)),
        "still": work.group(9) == "true",
        "send_queue_mb": float(work.group(10)),
        "elapsed_s": float(work.group(11)),
        "join_p50": float(join.group(1)),
        "join_p90": float(join.group(2)),
        "join_p99": float(join.group(3)),
        "join_max": float(join.group(4)),
        "mspt": float(summary.group(1)),
        "mspt_p99": float(summary.group(2)),
        "mspt_max": float(mspt_dist.group(4)),
        "rss": float(summary.group(3)),
        "cpu": float(summary.group(4)),
        "samples": int(summary.group(5)),
        "cache": float(summary.group(6)),
    }


def draw_servers_4panel():
    fig, axes = plt.subplots(2, 2, figsize=(12.4, 6.2), gridspec_kw={"wspace": 0.30, "hspace": 0.45})
    fig.subplots_adjust(top=0.80, bottom=0.09, left=0.10, right=0.96)
    add_header(
        fig,
        "HEAD-TO-HEAD SERVER COMPARISON  ·  PAPER · FOLIA · PUMPKIN · VANILLA 26.3",
        "Ferrite vs Bukkit / Paper / Folia / Pumpkin / Vanilla",
        "Like-for-like 2026-12-01 external harness snapshot (lower is better on every panel). Green pills show Ferrite vs Paper/Folia.",
    )

    names = ["Ferrite", "Pumpkin", "Vanilla", "Paper", "Folia"]
    specs = [
        ("Cold boot to ready (ms)", "boot", lambda v: f"{v:,.0f} ms", "193× faster vs Paper"),
        ("Idle memory (VmRSS MB)", "rss", lambda v: f"{v:,.0f} MB", "50× less RAM vs Paper"),
        ("100-bot join p50 (ms)", "join100", lambda v: f"{v:,.1f} ms", "75× faster vs Folia"),
        ("100-bot peak memory (VmRSS MB)", "rss100", lambda v: f"{v:,.0f} MB", "18× less RAM vs Paper"),
    ]
    for ax, (heading, key, fmt, pill) in zip(axes.flat, specs):
        vals = [COMPARISON[n][key] for n in names]
        cols = [ACCENT if n == "Ferrite" else "#cbd5e1" for n in names]
        y = list(range(len(names)))
        ax.barh(y, vals, height=0.56, color=cols, zorder=3)
        ax.set_yticks(y)
        ax.set_yticklabels(names, fontsize=8.0, fontweight="bold", color=SLATE)
        ax.invert_yaxis()
        ax.set_xscale("log")
        ax.set_xlim(10, max(vals) * 4.5)
        ax.set_title(heading, loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=12)
        ax.text(
            1.0,
            1.07,
            f" {pill} ",
            transform=ax.transAxes,
            ha="right",
            va="bottom",
            fontsize=6.9,
            fontweight="bold",
            color=EMERALD,
            bbox=dict(boxstyle="round,pad=0.25", facecolor=EMERALD_SOFT, edgecolor="none"),
        )
        for i, v in enumerate(vals):
            ax.text(
                v * 1.15,
                i,
                fmt(v),
                va="center",
                fontsize=7.4,
                fontweight="bold" if i == 0 else "normal",
                color=ACCENT if i == 0 else MUTED,
            )
        style_ax(ax, "x")

    add_footer(fig, "Source: docs/perf/2026-12-01/README.md · Like-for-like external harness snapshot (Ferrite join path was further improved in v1.0+)")
    save_fig(fig, V109 / "bench-servers.png")


def draw_overview(bots, flush, scaling, status, ext, v050, v050_ext):
    fig = plt.figure(figsize=(12.4, 4.8))
    fig.text(0.015, 0.945, "FERRITE v1.0.9  ·  MINECRAFT JAVA 26.3 (PROTOCOL 777)", fontsize=7.6,
             fontweight="bold", color=ACCENT)
    fig.text(0.015, 0.862, "Faster at scale.", fontsize=24, fontweight="bold", color=INK)
    fig.text(
        0.015,
        0.800,
        "Measured on 12-vCPU Xeon 8358 (--release, fat LTO). Badges show cumulative delta vs v0.5.0 baseline.",
        fontsize=8.3,
        color=MUTED,
    )

    fx400 = next(r for r in bots if r["bots"] == 400 and r["world"] == "fixture")
    v800 = ext["view2-800"]
    v800_old = v050_ext["runs"]["view2-800"]
    v800v10 = ext["view10-800"]
    v800v10_old = v050_ext["runs"]["view10-800"]

    cards = [
        (
            "400-BOT FIXTURE MSPT",
            f"{fx400['mspt']:.2f} ms",
            f"p99 {fx400['mspt_p99']:.1f} ms  ·  400/400 walked",
            fmt_delta(pct_delta(v050["bots"][3]["mspt"], fx400["mspt"]), True),
            "vs v0.5.0",
        ),
        (
            "800-BOT EXTREME (V2)",
            f"{v800['mspt']:.2f} ms",
            f"p99 {v800['mspt_p99']:.1f} ms  ·  800/800 walked",
            fmt_delta(pct_delta(v800_old["avg_mspt"], v800["mspt"]), True),
            "vs v0.5.0",
        ),
        (
            "800-BOT EXTREME (V10)",
            f"{v800v10['mspt']:.1f} ms",
            f"p99 {v800v10['mspt_p99']:.1f} ms  ·  {v800v10['samples']/30.0:.1f} TPS",
            fmt_delta(pct_delta(v800v10_old["avg_mspt"], v800v10["mspt"]), True),
            "vs v0.5.0",
        ),
        (
            "WORLDGEN & SLP",
            f"{scaling[12]['cps']:.1f} ch/s",
            f"4T {scaling[4]['cps']:.1f} ch/s  ·  SLP {status['pipelined']/1000:.1f}k/s",
            fmt_delta(pct_delta(v050["worldgen_scaling"]["4"]["cps"], scaling[4]["cps"]), False),
            "4T Overworld",
        ),
    ]

    ax = fig.add_axes([0.015, 0.09, 0.97, 0.65])
    ax.set_xlim(0, 4)
    ax.set_ylim(0, 1)
    ax.axis("off")

    for i, (label, big, sub, (badge, good), badge_note) in enumerate(cards):
        x0 = i + 0.03
        w = 0.94
        rect = mpatches.FancyBboxPatch(
            (x0, 0.06), w, 0.88,
            boxstyle="round,pad=0.02,rounding_size=0.04",
            facecolor=CARD, edgecolor=BORDER, linewidth=1.0,
        )
        ax.add_patch(rect)
        bar = mpatches.FancyBboxPatch(
            (x0 + 0.02, 0.91), w - 0.04, 0.03,
            boxstyle="round,pad=0.0,rounding_size=0.015",
            facecolor=ACCENT if i == 0 else SLATE, edgecolor="none",
        )
        ax.add_patch(bar)
        ax.text(x0 + 0.055, 0.79, label, fontsize=7.0, fontweight="bold", color=MUTED)
        ax.text(x0 + 0.055, 0.50, big, fontsize=20.5, fontweight="bold", color=INK)
        ax.text(x0 + 0.055, 0.34, sub, fontsize=7.2, color=MUTED)
        pill_bg = EMERALD_SOFT if good else AMBER_SOFT
        pill_fg = EMERALD if good else AMBER
        ax.text(
            x0 + 0.055, 0.15, f" {badge} ",
            fontsize=7.0, fontweight="bold", color=pill_fg,
            bbox=dict(boxstyle="round,pad=0.32,rounding_size=0.25", facecolor=pill_bg, edgecolor="none"),
        )
        ax.text(x0 + 0.48, 0.15, badge_note, fontsize=6.6, color=FAINT, va="center")

    add_footer(fig, "Ferrite v1.0.9 · 12-vCPU Xeon 8358 · docs/perf/v1.0.9/raw/")
    save_fig(fig, V109 / "bench-overview.png")


def draw_version_progression(bots, scaling, dims, status, ext, v050, v050_ext, v100, v100_ext, v105, v105_ext, v106, v106_ext):
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(13.2, 5.8), gridspec_kw={"wspace": 0.36})
    fig.subplots_adjust(top=0.79, bottom=0.14, left=0.18, right=0.96)
    add_header(
        fig,
        "VERSION PROGRESSION  ·  v0.5.0 → v1.0.0 → v1.0.5 → v1.0.6 → v1.0.9",
        "Five releases of tick-latency improvement",
        "Same 12-vCPU Xeon 8358 host. Green pills show total v0.5.0 → v1.0.9 change; the throughput panel is this session's measurement.",
    )

    h = 0.16
    l_items = [
        ("400-bot view 6\navg MSPT (ms)", v050_ext["runs"]["view6-400"]["avg_mspt"], v100_ext["runs"]["view6-400"]["mspt"], v105_ext["runs"]["view6-400"]["mspt"], v106_ext["runs"]["view6-400"]["mspt"], ext["view6-400"]["mspt"]),
        ("800-bot view 6\navg MSPT (ms)", v050_ext["runs"]["view6-800"]["avg_mspt"], v100_ext["runs"]["view6-800"]["mspt"], v105_ext["runs"]["view6-800"]["mspt"], v106_ext["runs"]["view6-800"]["mspt"], ext["view6-800"]["mspt"]),
        ("800-bot view 2\navg MSPT (ms)", v050_ext["runs"]["view2-800"]["avg_mspt"], v100_ext["runs"]["view2-800"]["mspt"], v105_ext["runs"]["view2-800"]["mspt"], v106_ext["runs"]["view2-800"]["mspt"], ext["view2-800"]["mspt"]),
        ("800-bot idle\navg MSPT (ms)", v050_ext["runs"]["view2-800-still"]["avg_mspt"], v100_ext["runs"]["view2-800-still"]["mspt"], v105_ext["runs"]["view2-800-still"]["mspt"], v106_ext["runs"]["view2-800-still"]["mspt"], ext["view2-800-still"]["mspt"]),
    ]
    y = list(range(len(l_items)))
    series = [
        ("v0.5.0", 2 * h, "#cbd5e1", 1),
        ("v1.0.0", 1 * h, "#94a3b8", 2),
        ("v1.0.5", 0, "#fb7185", 3),
        ("v1.0.6", -1 * h, "#fbbf24", 4),
        ("v1.0.9", -2 * h, ACCENT, 5),
    ]
    for label, off, color, idx in series:
        ax1.barh([i + off for i in y], [x[idx] for x in l_items], height=h, color=color, label=label, zorder=3)
    ax1.set_yticks(y)
    ax1.set_yticklabels([x[0] for x in l_items], fontsize=7.6, color=SLATE)
    ax1.invert_yaxis()
    ax1.set_title("Tick Latency — MSPT  (lower is better)", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
    style_ax(ax1, "x")
    max1 = max(max(x[1:]) for x in l_items)
    ax1.set_xlim(0, max1 * 1.44)
    for i, item in enumerate(l_items):
        badge, good = fmt_delta(pct_delta(item[1], item[5]), lower_is_better=True)
        ax1.text(item[5] + max1 * 0.015, i - 2 * h, f"{item[5]:.2f}", va="center", fontsize=7.2, fontweight="bold", color=INK)
        ax1.text(
            max(item[1:]) + max1 * 0.12, i - 2 * h, f" {badge} ",
            va="center", fontsize=6.8, fontweight="bold",
            color=EMERALD if good else AMBER,
            bbox=dict(boxstyle="round,pad=0.22", facecolor=EMERALD_SOFT if good else AMBER_SOFT, edgecolor="none"),
        )
    ax1.legend(frameon=False, loc="lower right", fontsize=6.6, ncols=2)

    t_items = [
        ("Overworld 4T\nworldgen (ch/s)", v050["worldgen_scaling"]["4"]["cps"], v100["worldgen_scaling"]["4"]["cps"], v105["worldgen_scaling"]["4"]["cps"], v106["worldgen_scaling"]["4"]["cps"], scaling[4]["cps"]),
        ("Overworld 12T\nworldgen (ch/s)", v050["worldgen_scaling"]["12"]["cps"], v100["worldgen_scaling"]["12"]["cps"], v105["worldgen_scaling"]["12"]["cps"], v106["worldgen_scaling"]["12"]["cps"], scaling[12]["cps"]),
        ("Nether 12T\nworldgen (ch/s)", v050["worldgen_dimensions"]["Nether"]["12"]["cps"], v100["worldgen_dimensions"]["Nether"]["12"]["cps"], v105["worldgen_dimensions"]["Nether"]["12"]["cps"], v106["worldgen_dimensions"]["Nether"]["12"]["cps"], dims["Nether"][12]["cps"]),
        ("SLP Pipelined\n(k req/s)", v050["status"]["pipelined"] / 1000.0, v100["status"]["pipelined"] / 1000.0, v105["status"]["pipelined"] / 1000.0, v106["status"]["pipelined"] / 1000.0, status["pipelined"] / 1000.0),
    ]
    y2 = list(range(len(t_items)))
    for label, off, color, idx in series:
        ax2.barh([i + off for i in y2], [x[idx] for x in t_items], height=h, color=color, label=label, zorder=3)
    ax2.set_yticks(y2)
    ax2.set_yticklabels([x[0] for x in t_items], fontsize=7.6, color=SLATE)
    ax2.invert_yaxis()
    ax2.set_title("Throughput  (higher is better)", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
    style_ax(ax2, "x")
    max2 = max(max(x[1:]) for x in t_items)
    ax2.set_xlim(0, max2 * 1.44)
    for i, item in enumerate(t_items):
        badge, good = fmt_delta(pct_delta(item[1], item[5]), lower_is_better=False)
        ax2.text(item[5] + max2 * 0.015, i - 2 * h, f"{item[5]:.1f}", va="center", fontsize=7.2, fontweight="bold", color=INK)
        ax2.text(
            max(item[1:]) + max2 * 0.13, i - 2 * h, f" {badge} ",
            va="center", fontsize=6.8, fontweight="bold",
            color=EMERALD if good else AMBER,
            bbox=dict(boxstyle="round,pad=0.22", facecolor=EMERALD_SOFT if good else AMBER_SOFT, edgecolor="none"),
        )
    ax2.legend(frameon=False, loc="lower right", fontsize=6.6, ncols=2)

    add_footer(fig, "v0.5.0 (2140fbf6) · v1.0.0 (bcadb2e5) · v1.0.5 (b4a9e0b1) · v1.0.6 (445a3525) · v1.0.9 (bd3443d8) · Shared 12-vCPU Xeon 8358")
    save_fig(fig, V109 / "bench-version-delta.png")


def draw_bots(bots):
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(12.4, 4.3), gridspec_kw={"wspace": 0.22})
    fig.subplots_adjust(top=0.77, bottom=0.16, left=0.07, right=0.98)
    add_header(
        fig,
        "BOT CONCURRENCY  ·  v1.0.9",
        "Tick latency and join speed at 100 & 400 bots",
        "30-second walk per run, server view 2 (client view 10). All 100/100 and 400/400 clients walked to deadline.",
    )
    labels = [f"{r['bots']} bots\n{r['world']}" for r in bots]
    x = list(range(len(bots)))
    w = 0.34
    ax1.bar([i - w / 2 for i in x], [r["mspt"] for r in bots], width=w, color=ACCENT, label="Avg MSPT", zorder=3)
    ax1.bar([i + w / 2 for i in x], [r["mspt_p99"] for r in bots], width=w, color=SLATE, alpha=0.85, label="p99 MSPT", zorder=3)
    ax1.axhline(50.0, color=AMBER, linestyle="--", linewidth=1.0, zorder=2)
    ax1.text(3.45, 51.2, "50 ms tick budget (20 TPS)", ha="right", fontsize=6.8, color=AMBER, fontweight="bold")
    for i, r in enumerate(bots):
        ax1.text(i - w / 2, r["mspt"] + 0.9, f"{r['mspt']:.2f}", ha="center", fontsize=7.0, fontweight="bold", color=INK)
        ax1.text(i + w / 2, r["mspt_p99"] + 0.9, f"{r['mspt_p99']:.1f}", ha="center", fontsize=7.0, color=SLATE)
    ax1.set_xticks(x)
    ax1.set_xticklabels(labels, fontsize=7.5)
    ax1.set_ylabel("Milliseconds per tick (ms)")
    ax1.set_ylim(0, 56)
    ax1.set_title("Tick time (avg & p99 MSPT)", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
    ax1.legend(frameon=False, loc="upper left", fontsize=7.3)
    style_ax(ax1)

    ax2.bar([i - w / 2 for i in x], [r["join_p50"] for r in bots], width=w, color=INDIGO, label="Join p50", zorder=3)
    ax2.bar([i + w / 2 for i in x], [r["join_p99"] for r in bots], width=w, color="#94a3b8", label="Join p99", zorder=3)
    for i, r in enumerate(bots):
        ax2.text(i - w / 2, r["join_p50"] + 0.6, f"{r['join_p50']:.2f}", ha="center", fontsize=7.0, fontweight="bold", color=INK)
        ax2.text(i + w / 2, r["join_p99"] + 0.6, f"{r['join_p99']:.1f}", ha="center", fontsize=7.0, color=MUTED)
    ax2.set_xticks(x)
    ax2.set_xticklabels(labels, fontsize=7.5)
    ax2.set_ylabel("Join latency (ms)")
    ax2.set_ylim(0, max(r["join_p99"] for r in bots) * 1.25)
    ax2.set_title("Client login-to-spawn latency", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
    ax2.legend(frameon=False, loc="upper left", fontsize=7.3)
    style_ax(ax2)

    add_footer(fig, "Ferrite v1.0.9 · docs/perf/v1.0.9/raw/bots-*.txt")
    save_fig(fig, V109 / "bench-bots.png")


def draw_worldgen(scaling, dims, v050):
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(12.4, 4.4), gridspec_kw={"width_ratios": [1.45, 1.0], "wspace": 0.24})
    fig.subplots_adjust(top=0.77, bottom=0.15, left=0.07, right=0.98)
    add_header(
        fig,
        "PURE-RUST WORLDGEN  ·  v1.0.9",
        "SIMD-batched Overworld scaling and dimension throughput",
        "Full RustGenerator (terrain, 20+ structures, jigsaw, decoration). Dashed line shows v0.5.0 baseline.",
    )
    ths = sorted(scaling)
    med = [scaling[t]["cps"] for t in ths]
    lo = [scaling[t]["min"] for t in ths]
    hi = [scaling[t]["max"] for t in ths]
    base_med = [v050["worldgen_scaling"][str(t)]["cps"] for t in ths]
    ax1.fill_between(ths, lo, hi, color=ACCENT, alpha=0.12, zorder=2, label="v1.0.9 min–max")
    ax1.plot(ths, base_med, linestyle="--", color=FAINT, linewidth=1.3, label="v0.5.0 median", zorder=3)
    ax1.plot(ths, med, color=ACCENT, linewidth=2.3, marker="o", markersize=4.8, label="v1.0.9 median", zorder=4)
    for t in (1, 4, 8, 12):
        ax1.annotate(f"{scaling[t]['cps']:.1f}", (t, scaling[t]["cps"]), textcoords="offset points", xytext=(0, 8), ha="center", fontsize=7.2, fontweight="bold", color=INK)
    ax1.set_xticks(ths)
    ax1.set_xlabel("Worker threads")
    ax1.set_ylabel("Chunks / second")
    ax1.set_ylim(0, max(hi) * 1.18)
    ax1.set_title("Overworld thread scaling (256 ch × 5 reps)", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
    ax1.legend(frameon=False, loc="upper left", fontsize=7.3)
    style_ax(ax1)

    dim_order = ["Overworld", "Nether", "End"]
    vals12 = [dims[d][12]["cps"] for d in dim_order]
    y = list(range(len(dim_order)))
    ax2.barh(y, vals12, height=0.52, color=[ACCENT, INDIGO, EMERALD], zorder=3)
    ax2.set_yticks(y)
    ax2.set_yticklabels(["Overworld", "Nether", "The End"], fontsize=8.0, fontweight="bold", color=SLATE)
    ax2.invert_yaxis()
    ax2.set_xscale("log")
    ax2.set_xlim(10, max(vals12) * 3.5)
    ax2.set_xlabel("Chunks / second (log scale, 12 threads)")
    ax2.set_title("Per-dimension throughput (128 ch × 3)", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
    for i, v in enumerate(vals12):
        ax2.text(v * 1.14, i, f"{v:,.1f} ch/s", va="center", fontsize=7.6, fontweight="bold", color=INK)
    style_ax(ax2, "x")

    add_footer(fig, "Ferrite v1.0.9 · seed 12345 · docs/perf/v1.0.9/raw/worldgen.csv")
    save_fig(fig, V109 / "bench-worldgen.png")


def draw_extreme(ext, v050_ext):
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(12.4, 4.3), gridspec_kw={"wspace": 0.24})
    fig.subplots_adjust(top=0.77, bottom=0.15, left=0.07, right=0.98)
    add_header(
        fig,
        "EXTREME LOAD  ·  v1.0.9  ·  100 → 1,000 BOTS",
        "Linear scaling to 1,000 walking bots at view 2",
        "Fixture world, 30 s walk. Dashed line shows v0.5.0 avg MSPT; amber line marks 50 ms (20 TPS) budget.",
    )
    ns = [100, 200, 400, 600, 800, 1000]
    avg = [ext[f"view2-{n}"]["mspt"] for n in ns]
    p99 = [ext[f"view2-{n}"]["mspt_p99"] for n in ns]
    rss = [ext[f"view2-{n}"]["rss"] for n in ns]
    b_avg = [v050_ext["runs"][f"view2-{n}"]["avg_mspt"] for n in ns]

    ax1.plot(ns, b_avg, linestyle="--", color=FAINT, linewidth=1.2, label="v0.5.0 avg MSPT", zorder=2)
    ax1.plot(ns, avg, color=ACCENT, linewidth=2.3, marker="o", markersize=4.8, label="v1.0.9 avg MSPT", zorder=4)
    ax1.plot(ns, p99, color=SLATE, linewidth=1.7, marker="s", markersize=4.0, label="v1.0.9 p99 MSPT", zorder=3)
    ax1.axhline(50.0, color=AMBER, linestyle="--", linewidth=1.0, zorder=1)
    ax1.text(1000, 51.3, "50 ms budget (20 TPS)", ha="right", fontsize=6.8, color=AMBER, fontweight="bold")
    for n, a, p in zip(ns, avg, p99):
        if n in (100, 400, 800, 1000):
            ax1.annotate(f"{a:.2f}", (n, a), textcoords="offset points", xytext=(0, -13), ha="center", fontsize=7.0, fontweight="bold", color=ACCENT)
            ax1.annotate(f"{p:.1f}", (n, p), textcoords="offset points", xytext=(0, 7), ha="center", fontsize=6.9, color=SLATE)
    ax1.set_xticks(ns)
    ax1.set_xlabel("Concurrent walking bots")
    ax1.set_ylabel("MSPT (ms)")
    ax1.set_ylim(0, max(max(p99) * 1.18, 56))
    ax1.set_title("Tick latency (view 2)", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
    ax1.legend(frameon=False, loc="upper left", fontsize=7.2)
    style_ax(ax1)

    ax2.fill_between(ns, 0, rss, color=INDIGO, alpha=0.10, zorder=2)
    ax2.plot(ns, rss, color=INDIGO, linewidth=2.2, marker="o", markersize=4.8, zorder=4)
    for n, r in zip(ns, rss):
        if n in (100, 400, 800, 1000):
            ax2.annotate(f"{r:.0f} MiB", (n, r), textcoords="offset points", xytext=(0, 8), ha="center", fontsize=7.1, fontweight="bold", color=INK)
    ax2.set_xticks(ns)
    ax2.set_xlabel("Concurrent walking bots")
    ax2.set_ylabel("Peak RSS (MiB, server + bots)")
    ax2.set_ylim(0, max(rss) * 1.18)
    ax2.set_title("Total process memory (in-process bots)", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
    style_ax(ax2)

    add_footer(fig, "Ferrite v1.0.9 · docs/perf/v1.0.9-extreme/raw/")
    save_fig(fig, V109_EXT / "extreme-scaling.png")

    # Views & queue
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(12.4, 4.3), gridspec_kw={"wspace": 0.26})
    fig.subplots_adjust(top=0.77, bottom=0.18, left=0.07, right=0.98)
    add_header(
        fig,
        "EXTREME LOAD  ·  VIEW DISTANCE & QUEUE POLICY",
        "High view-distance cost (view 2–16) and slow-client protection",
        "High-view runs raise send-queue-bytes to 16–32 MiB to measure tick cost; 2 MiB row shows default slow-client policy.",
    )
    v_runs = [
        ("400 · v2", ext["view2-400"]),
        ("400 · v6", ext["view6-400"]),
        ("400 · v10", ext["view10-400"]),
        ("200 · v16", ext["view16-200"]),
        ("800 · v6", ext["view6-800"]),
        ("800 · v10", ext["view10-800"]),
    ]
    x = list(range(len(v_runs)))
    w = 0.36
    ax1.bar([i - w / 2 for i in x], [r["mspt"] for _, r in v_runs], width=w, color=ACCENT, label="Avg MSPT", zorder=3)
    ax1.bar([i + w / 2 for i in x], [r["mspt_p99"] for _, r in v_runs], width=w, color=SLATE, alpha=0.82, label="p99 MSPT", zorder=3)
    ax1.axhline(50.0, color=AMBER, linestyle="--", linewidth=1.0, zorder=2)
    for i, (_, r) in enumerate(v_runs):
        ax1.text(i - w / 2, r["mspt"] + 1.5, f"{r['mspt']:.1f}", ha="center", fontsize=6.7, fontweight="bold", color=INK)
    ax1.set_xticks(x)
    ax1.set_xticklabels([k for k, _ in v_runs], fontsize=7.3)
    ax1.set_ylabel("MSPT (ms)")
    ax1.set_ylim(0, max(r["mspt_p99"] for _, r in v_runs) * 1.18)
    ax1.set_title("Server view distance scaling", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
    ax1.legend(frameon=False, loc="upper left", fontsize=7.2)
    style_ax(ax1)

    q2 = ext["view6-800-queue2"]
    q16 = ext["view6-800"]
    cats = ["2 MiB queue\n(default policy)", "16 MiB queue\n(high-view tuned)"]
    survived = [q2["walked"], q16["walked"]]
    dropped = [800 - q2["walked"], 800 - q16["walked"]]
    ax2.bar(cats, survived, width=0.48, color=EMERALD, label="Walked to deadline", zorder=3)
    ax2.bar(cats, dropped, width=0.48, bottom=survived, color=ACCENT_SOFT, edgecolor=ACCENT, linewidth=0.9, label="Disconnected (slow-client)", zorder=3)
    for i, (s, d) in enumerate(zip(survived, dropped)):
        ax2.text(i, s / 2, f"{s}/800", ha="center", va="center", fontsize=8.5, fontweight="bold", color="white")
        if d > 0:
            ax2.text(i, s + d / 2, f"{d} dropped", ha="center", va="center", fontsize=7.6, fontweight="bold", color=ACCENT)
    ax2.set_ylabel("Clients (out of 800 at view 6)")
    ax2.set_ylim(0, 920)
    ax2.set_title("800 bots @ view 6: send-queue-bytes impact", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
    ax2.legend(frameon=False, loc="upper right", fontsize=7.2)
    style_ax(ax2)

    add_footer(fig, "Ferrite v1.0.9 · docs/perf/v1.0.9-extreme/raw/")
    save_fig(fig, V109_EXT / "extreme-views.png")

    # Join storms
    fig, ax = plt.subplots(figsize=(12.4, 3.8))
    fig.subplots_adjust(top=0.75, bottom=0.18, left=0.18, right=0.95)
    add_header(
        fig,
        "EXTREME LOAD  ·  JOIN STORMS & IDLE BASELINE",
        "Login storm resilience (800 bots @ 1 ms stagger) vs steady walk & idle",
        "All clients joined and completed the 30-second run without disconnects.",
    )
    j_runs = [
        ("800 bots · idle (view 2)", ext["view2-800-still"]),
        ("800 bots · 5 ms stagger", ext["view2-800"]),
        ("800 bots · 1 ms join storm", ext["view2-800-storm1"]),
        ("1,000 bots · 5 ms stagger", ext["view2-1000"]),
    ]
    y = list(range(len(j_runs)))
    h = 0.34
    ax.barh([i - h / 2 for i in y], [r["mspt"] for _, r in j_runs], height=h, color=ACCENT, label="Avg MSPT (ms)", zorder=3)
    ax.barh([i + h / 2 for i in y], [r["join_p50"] for _, r in j_runs], height=h, color=INDIGO, label="Join p50 (ms)", zorder=3)
    ax.set_yticks(y)
    ax.set_yticklabels([k for k, _ in j_runs], fontsize=7.8, fontweight="bold", color=SLATE)
    ax.invert_yaxis()
    ax.set_xlabel("Milliseconds (ms)")
    max_v = max(max(r["mspt"], r["join_p50"]) for _, r in j_runs)
    ax.set_xlim(0, max_v * 1.30)
    for i, (_, r) in enumerate(j_runs):
        ax.text(r["mspt"] + max_v * 0.015, i - h / 2, f"{r['mspt']:.2f} ms (p99 {r['mspt_p99']:.1f})", va="center", fontsize=7.1, fontweight="bold", color=INK)
        ax.text(r["join_p50"] + max_v * 0.015, i + h / 2, f"{r['join_p50']:.1f} ms (p99 {r['join_p99']:.0f})", va="center", fontsize=7.0, color=MUTED)
    ax.legend(frameon=False, loc="lower right", fontsize=7.4)
    style_ax(ax, "x")
    add_footer(fig, "Ferrite v1.0.9 · docs/perf/v1.0.9-extreme/raw/")
    save_fig(fig, V109_EXT / "extreme-joins.png")


def main():
    v050 = json.loads(V050_METRICS.read_text())
    v050_ext = json.loads(V050_EXT_METRICS.read_text())
    v100 = json.loads(V100_METRICS.read_text())
    v100_ext = json.loads(V100_EXT_METRICS.read_text())
    v105 = json.loads(V105_METRICS.read_text())
    v105_ext = json.loads(V105_EXT_METRICS.read_text())
    v106 = json.loads(V106_METRICS.read_text())
    v106_ext = json.loads(V106_EXT_METRICS.read_text())

    bots = parse_bots()
    flush = parse_flush()
    status = parse_status()
    scaling, dims = parse_worldgen()
    ext = {k: parse_extreme_run(V109_EXT_RAW / fname) for k, fname in EXTREME_SCENARIOS.items()}

    (V109 / "metrics.json").write_text(
        json.dumps(
            {
                "version": "1.0.9",
                "bots": bots,
                "flush": flush,
                "status": status,
                "worldgen_scaling": {str(k): v for k, v in scaling.items()},
                "worldgen_dimensions": {d: {str(k): v for k, v in m.items()} for d, m in dims.items()},
            },
            indent=2,
        )
        + "\n"
    )
    (V109_EXT / "metrics.json").write_text(
        json.dumps({"version": "1.0.9", "runs": ext}, indent=2) + "\n"
    )

    draw_servers_4panel()
    draw_overview(bots, flush, scaling, status, ext, v050, v050_ext)
    draw_version_progression(bots, scaling, dims, status, ext, v050, v050_ext, v100, v100_ext, v105, v105_ext, v106, v106_ext)
    draw_bots(bots)
    draw_worldgen(scaling, dims, v050)
    draw_extreme(ext, v050_ext)


if __name__ == "__main__":
    main()
