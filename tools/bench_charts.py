#!/usr/bin/env python3
"""Render the benchmark charts from the values recorded in docs/.

Every number here is copied from `docs/perf/2026-12-02/README.md`. The five-way
comparison and the 1.0.0 join/SLP charts are historical and stay in
`docs/perf/2026-12-01/`; they are only regenerated with `--all`. Re-run after
updating the report:

    python tools/bench_charts.py
"""

import sys

from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib import ticker

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "docs" / "perf" / "2026-12-05"
HISTORICAL = ROOT / "docs" / "perf" / "2026-12-01"

INK = "#0f172a"
MUTED = "#64748b"
GRID = "#e2e8f0"
FER = "#dc2626"
ORANGE = "#ea580c"
BLUE = "#2563eb"
TEAL = "#0d9488"
GRAY = "#cbd5e1"

DPI = 200

plt.rcParams.update(
    {
        "font.family": "DejaVu Sans",
        "font.size": 8.5,
        "text.color": INK,
        "axes.labelcolor": MUTED,
        "axes.edgecolor": GRID,
        "xtick.color": MUTED,
        "ytick.color": MUTED,
        "figure.facecolor": "white",
        "axes.facecolor": "white",
        "savefig.facecolor": "white",
    }
)


def frame(ax, title, axis="x"):
    """Left-aligned title, no top/right spines, light grid on the value axis."""
    ax.set_title(title, loc="left", fontsize=10.5, fontweight="bold", color=INK, pad=12)
    for side in ("top", "right"):
        ax.spines[side].set_visible(False)
    ax.spines["left"].set_color(GRID)
    ax.spines["bottom"].set_color(GRID)
    ax.grid(axis=axis, color=GRID, linewidth=0.8)
    ax.set_axisbelow(True)


def log_num(value, _=None):
    """Log ticks stay readable below 1 ("0.1", "0.01") and use thousands separators above."""
    if value < 1:
        return f"{value:g}"
    return f"{value:,.0f}"


def log_x(ax, values):
    ax.set_xscale("log")
    ax.set_xlim(min(values) * 0.55, max(values) * 4.0)
    ax.xaxis.set_major_formatter(ticker.FuncFormatter(log_num))
    ax.xaxis.set_minor_formatter(ticker.NullFormatter())
    ax.minorticks_off()


def log_y(ax, values):
    ax.set_yscale("log")
    ax.set_ylim(min(values) * 0.55, max(values) * 2.4)
    ax.yaxis.set_major_formatter(ticker.FuncFormatter(log_num))
    ax.yaxis.set_minor_formatter(ticker.NullFormatter())
    ax.minorticks_off()


def hbars(ax, names, values, colors, fmt, log=False, show_names=True):
    y = list(range(len(names)))
    ax.barh(y, values, color=colors, height=0.62)
    ax.set_yticks(y, names if show_names else [""] * len(names))
    ax.invert_yaxis()
    if log:
        log_x(ax, values)
    else:
        ax.set_xlim(0, max(values) * 1.22)
    for yi, v in zip(y, values):
        ax.text(
            v * 1.14 if log else v * 1.015,
            yi,
            fmt(v),
            va="center",
            ha="left",
            fontsize=8,
            color=INK,
            fontweight="bold",
        )


def save(fig, name, out=OUT):
    path = out / name
    fig.savefig(path, dpi=DPI, bbox_inches="tight")
    plt.close(fig)
    print(f"wrote {path.relative_to(ROOT)}")


def bots():
    fig, axes = plt.subplots(1, 3, figsize=(13, 3.9), gridspec_kw={"width_ratios": [1.35, 1, 1]})
    fig.subplots_adjust(left=0.17, right=0.985, top=0.82, bottom=0.12, wspace=0.62)

    mspt = [
        ("100 · superflat", 0.574),
        ("100 · fixture", 1.988),
        ("400 · superflat", 1.871),
        ("400 · fixture", 4.911),
    ]
    join = [
        ("100 · superflat", 3.507),
        ("100 · fixture", 3.626),
        ("400 · superflat", 3.872),
        ("400 · fixture", 3.951),
    ]
    rss = [
        ("100 · superflat", 142.9),
        ("100 · fixture", 222.6),
        ("400 · superflat", 312.8),
        ("400 · fixture", 443.3),
    ]

    hbars(axes[0], [n for n, _ in mspt], [v for _, v in mspt], FER, lambda v: f"{v:.3f} ms")
    frame(axes[0], "Average MSPT — lower is better")

    hbars(axes[1], [n for n, _ in join], [v for _, v in join], ORANGE, lambda v: f"{v:.1f} ms", show_names=False)
    frame(axes[1], "Join p50 (ms)")

    hbars(axes[2], [n for n, _ in rss], [v for _, v in rss], TEAL, lambda v: f"{v:,.1f} MiB", show_names=False)
    frame(axes[2], "Peak RSS (MiB)")

    fig.text(
        0.01,
        0.005,
        "Ferrite v0.5.0 pre-release @ 15d4f950 · `bots` 30 s walk, 2026-12-05 rerun · 100/100 "
        "and 400/400 joined and walked to the deadline · cache hit 98.0–99.9% · shared host, "
        "1-min load 7.7–15.4",
        fontsize=7.5,
        color=MUTED,
    )
    save(fig, "bench-bots.png")


def worldgen():
    fig, axes = plt.subplots(1, 2, figsize=(12, 3.9), gridspec_kw={"width_ratios": [1.55, 1]})
    fig.subplots_adjust(left=0.09, right=0.96, top=0.82, bottom=0.16, wspace=0.3)

    series = [
        ("Overworld", [1, 2, 4, 8, 12], [17.1, 32.7, 56.9, 80.3, 87.4], ORANGE, "o"),
        ("Nether", [1, 4, 12], [42.8, 132.9, 202.6], BLUE, "s"),
        ("The End", [1, 4, 12], [348.3, 999.6, 1_657.1], TEAL, "D"),
    ]
    all_values = [v for _, _, vs, _, _ in series for v in vs]
    for label, xs, ys, color, marker in series:
        axes[0].plot(xs, ys, color=color, marker=marker, markersize=4.5, linewidth=1.8, label=label)
        axes[0].annotate(
            f"{ys[-1]:,.0f}",
            (xs[-1], ys[-1]),
            textcoords="offset points",
            xytext=(6, 2),
            fontsize=8,
            color=color,
            fontweight="bold",
        )
    axes[0].set_xticks([1, 2, 4, 8, 12])
    axes[0].set_xticklabels(["1", "2", "4", "8", "12"])
    log_y(axes[0], all_values)
    axes[0].set_xlabel("Threads")
    frame(axes[0], "Worldgen throughput — chunks/s (log)", axis="y")
    axes[0].legend(frameon=False, loc="lower right", fontsize=8)

    labels = ["Overworld", "Nether", "The End"]
    values = [82.6, 202.6, 1_657.1]
    hbars(axes[1], labels, values, [ORANGE, BLUE, TEAL], lambda v: f"{v:,.1f} chunks/s", log=True)
    frame(axes[1], "At 12 threads — chunks/s (log)")

    fig.text(
        0.01,
        0.005,
        "Ferrite v0.5.0 pre-release @ 15d4f950 · `worldgen_bench`, full 26.3 features + 20 structures, "
        "seed 12345, 2026-12-05 rerun · 256 chunks × 5 reps · shared host (1-min load 4.7–15.4)",
        fontsize=7.5,
        color=MUTED,
    )
    save(fig, "bench-worldgen.png")


def servers():
    servers = ["Ferrite (Rust)", "Folia 26.3", "Pumpkin 0.2.2", "Paper 26.3", "Vanilla 26.3"]
    colors = [FER, GRAY, GRAY, GRAY, GRAY]

    panels = [
        ("Cold boot ready (ms, log)", [69.0, 11_645.8, 145.6, 13_331.4, 9_106.0], True, lambda v: f"{v:,.1f}"),
        ("Idle VmRSS (MB, log)", [44.0, 2_254.8, 65.6, 2_209.9, 1_735.9], True, lambda v: f"{v:,.1f}"),
        ("SLP c=1 (req/s)", [3_384.4, 1_425.3, 3_492.1, 976.5, 1_139.6], False, lambda v: f"{v:,.0f}"),
        ("SLP c=64, 4 procs (req/s)", [16_069.5, 13_098.6, 6_241.0, 4_917.3, 5_131.0], False, lambda v: f"{v:,.0f}"),
        ("100-bot join p50 (ms, log)", [45.59, 3_427.23, 113.98, 602.62, 181.73], True, lambda v: f"{v:,.2f}"),
        ("100-bot peak VmRSS (MB, log)", [142.8, 2_526.85, 624.95, 2_585.61, 2_095.33], True, lambda v: f"{v:,.1f}"),
    ]

    fig, axes = plt.subplots(2, 3, figsize=(13, 6.4))
    fig.subplots_adjust(left=0.17, right=0.985, top=0.9, bottom=0.12, hspace=0.62, wspace=0.2)

    for i, (ax, (title, values, log, fmt)) in enumerate(zip(axes.flat, panels)):
        hbars(ax, servers, values, colors, fmt, log=log, show_names=i % 3 == 0)
        frame(ax, title)

    fig.text(
        0.01,
        0.005,
        "Ferrite v1.0.0 · seed=0 Wild world, view=8, 2026-12-02 · Folia 12-01, Pumpkin / Paper / Vanilla 11-25 · "
        "red = Ferrite, gray = Java servers",
        fontsize=7.5,
        color=MUTED,
    )
    save(fig, "bench-servers.png", HISTORICAL)


def hotpaths():
    fig, axes = plt.subplots(1, 3, figsize=(13.5, 4.1), gridspec_kw={"width_ratios": [1.35, 0.8, 0.8]})
    fig.subplots_adjust(left=0.17, right=0.985, top=0.8, bottom=0.18, wspace=0.85)

    fworld = [
        ("Full flush · 64 chunks", 54.01),
        ("Incremental · 4/64", 1.26),
        ("Full decode", 1.06),
        ("Cold load", 0.19),
    ]
    hbars(axes[0], [n for n, _ in fworld], [v for _, v in fworld], FER, lambda v: f"{v:.2f} ms", log=True)
    frame(axes[0], ".fworld latency (ms, log)")

    fanout = [("Before · per socket", 70.40), ("After · SharedFrame", 0.30)]
    hbars(axes[1], [n for n, _ in fanout], [v for _, v in fanout], [GRAY, FER], lambda v: f"{v:.2f} ms", log=True)
    frame(axes[1], "Chunk fan-out (ms, log)")

    units = [("Heightmap", 16.4), ("Lazy DDA ray", 0.0406)]
    hbars(
        axes[2],
        [n for n, _ in units],
        [v for _, v in units],
        TEAL,
        lambda v: f"{v:.1f} µs" if v >= 1 else f"{v * 1000:.1f} ns",
        log=True,
    )
    frame(axes[2], "Per unit (log)")

    fig.text(
        0.01,
        0.005,
        "Ferrite v0.5.0 pre-release @ 15d4f950 · `flush_bench`, `SharedFrame` 200-player broadcast "
        "(70.40 ms → 0.30 ms, 234.4×) and chunk heightmap / raycast, 2026-12-05 rerun",
        fontsize=7.5,
        color=MUTED,
    )
    save(fig, "bench-hotpaths.png")


def fixes():
    fig, axes = plt.subplots(1, 2, figsize=(10.5, 3.5), gridspec_kw={"width_ratios": [1, 1]})
    fig.subplots_adjust(left=0.19, right=0.97, top=0.8, bottom=0.17, wspace=0.55)

    join = [("Before", 44.26), ("Ferrite 1.0.0", 4.27)]
    hbars(
        axes[0],
        [n for n, _ in join],
        [v for _, v in join],
        [GRAY, FER],
        lambda v: f"{v:.2f} ms",
        log=True,
    )
    axes[0].axvline(28.62, color=ORANGE, linestyle="--", linewidth=1.2)
    axes[0].text(
        28.62 * 1.06,
        1.62,
        "Pumpkin 28.62",
        color=ORANGE,
        fontsize=7.5,
        fontweight="bold",
    )
    frame(axes[0], "20-bot join `p50` — lower is better (log)")

    slp = [("Before", 9_887.1), ("Ferrite 1.0.0", 11_857.7)]
    hbars(
        axes[1],
        [n for n, _ in slp],
        [v for _, v in slp],
        [GRAY, FER],
        lambda v: f"{v:,.0f}/s",
    )
    axes[1].text(
        0.99,
        0.06,
        "+19.9%",
        transform=axes[1].transAxes,
        ha="right",
        color=FER,
        fontsize=9,
        fontweight="bold",
    )
    frame(axes[1], "Pipelined SLP `c=1` — higher is better")

    fig.text(
        0.01,
        0.005,
        "Ferrite v1.0.0 · repo harness, 2026-12-02 · 20 bots superflat, 2 ms stagger · "
        "2,000 status connections; join `p99` 45.11 → 21.13 ms · Pumpkin reference from the "
        "five-way table (different harness)",
        fontsize=7.2,
        color=MUTED,
    )
    save(fig, "bench-fixes.png", HISTORICAL)


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    bots()
    worldgen()
    hotpaths()
    if "--all" in sys.argv:
        HISTORICAL.mkdir(parents=True, exist_ok=True)
        servers()
        fixes()
