#!/usr/bin/env python3
"""Render the v1.2.1 benchmark charts from docs/perf/v1.2.1/metrics.json.

Only the matrix was rerun for 1.2.1, so this keeps the 1.2.0 chart language and
draws the full latency matrix, the 1.2.0 -> 1.2.1 delta, and the release trend.
"""
import json
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.patches as mpatches
import matplotlib.pyplot as plt

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "docs" / "perf" / "v1.2.1"
BG, CARD, BORDER, GRID = "#ffffff", "#f8fafc", "#e2e8f0", "#f1f5f9"
INK, SLATE, MUTED, FAINT = "#0f172a", "#334155", "#64748b", "#94a3b8"
ACCENT, ACCENT_SOFT = "#e11d48", "#ffe4e6"
EMERALD, EMERALD_SOFT, INDIGO, AMBER = "#059669", "#d1fae5", "#4f46e5", "#d97706"
DPI = 220

plt.rcParams.update({
    "font.family": "DejaVu Sans", "font.size": 8.5, "text.color": INK,
    "axes.labelcolor": MUTED, "xtick.color": MUTED, "ytick.color": MUTED,
    "figure.facecolor": BG, "axes.facecolor": "none", "savefig.facecolor": BG,
})

SHORT = {
    "v121-sf100": "100 · superflat",
    "v121-sf400": "400 · superflat",
    "v121-fix100": "100 · fixture v2",
    "v121-fix400v2": "400 · fixture v2",
    "v121-fix400v6": "400 · fixture v6",
    "v121-fix800v6": "800 · fixture v6",
    "v121-fix400v10": "400 · fixture v10",
    "v121-fix800v10": "800 · fixture v10",
    "v121-fix200v16": "200 · fixture v16",
    "v121-fix1000": "1,000 · fixture v2",
    "v121-storm": "400 · 1 ms join storm",
    "v121-still": "800 · still v6",
    "v121-forceload": "400 · forceload ×10 v6",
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


def header(fig, kicker, title, sub):
    fig.text(0.015, 0.965, kicker, fontsize=7.2, fontweight="bold", color=ACCENT)
    fig.text(0.015, 0.905, title, fontsize=15.5, fontweight="bold", color=INK)
    fig.text(0.015, 0.858, sub, fontsize=8.0, color=MUTED)


def footer(fig, text):
    fig.text(0.015, 0.012, text, fontsize=6.5, color=FAINT)


def save(fig, name):
    fig.savefig(OUT / name, dpi=DPI, bbox_inches="tight", pad_inches=0.25)
    plt.close(fig)
    print("wrote", (OUT / name).relative_to(ROOT))


def draw_latency_tail(m):
    rows = sorted(m["scenarios"], key=lambda r: r["avgMspt"])
    fig, ax = plt.subplots(figsize=(12.4, 5.8))
    fig.subplots_adjust(top=0.79, bottom=0.20, left=0.23, right=0.96)
    header(fig, "FULL MATRIX  ·  v1.2.1",
           "Average, p99 and p99.9 tick time for all 13 scenarios",
           "Log scale. Higher is worse; the 50 ms / 20 TPS budget is marked.")
    y = list(range(len(rows)))
    for i, r in enumerate(rows):
        ax.plot([r["avgMspt"], r["p99_9Mspt"]], [i, i], color=BORDER, linewidth=1.4, zorder=1)
    ax.scatter([r["avgMspt"] for r in rows], y, s=34, color=ACCENT, label="Avg", zorder=4)
    ax.scatter([r["p99Mspt"] for r in rows], y, s=34, color=SLATE, marker="s", label="p99", zorder=4)
    ax.scatter([r["p99_9Mspt"] for r in rows], y, s=34, color=AMBER, marker="^", label="p99.9", zorder=4)
    for i, r in enumerate(rows):
        ax.text(r["p99_9Mspt"] * 1.10, i, f"{r['p99_9Mspt']:.1f}", va="center", fontsize=6.6, color=MUTED)
    ax.axvline(50, color=AMBER, linestyle="--", linewidth=1.0, zorder=2)
    ax.text(51.5, len(rows) - 0.55, "50 ms budget", fontsize=6.6, color=AMBER, fontweight="bold")
    ax.set_xscale("log")
    ax.set_xlim(0.4, 140)
    ax.set_yticks(y)
    ax.set_yticklabels([SHORT[r["id"]] for r in rows], fontsize=7.4, fontweight="bold", color=SLATE)
    ax.set_xlabel("Milliseconds per tick (log scale)")
    ax.legend(frameon=False, loc="upper center", bbox_to_anchor=(0.5, -0.12), fontsize=7.2, ncol=3)
    style_ax(ax, "x")
    footer(fig, "Ferrite v1.2.1 · docs/perf/v1.2.1/metrics.json")
    save(fig, "latency-tail.png")


def draw_delta(m):
    rows = m["scenarios"]
    fig, ax = plt.subplots(figsize=(12.4, 5.6))
    fig.subplots_adjust(top=0.79, bottom=0.14, left=0.24, right=0.96)
    header(fig, "v1.2.1 vs v1.2.0  ·  ALL 13 SCENARIOS",
           "Percent change in average and p99 tick time",
           "Higher is worse. Shared-host runs, not a matched-load A/B; small superflat deltas are load noise.")
    y = list(range(len(rows)))
    h = 0.34
    avg = [r["deltaVs120"]["avgMspt"] for r in rows]
    p99 = [r["deltaVs120"]["p99Mspt"] for r in rows]
    ax.barh([i - h / 2 for i in y], avg, height=h, color=[EMERALD if v <= 0 else ACCENT for v in avg], zorder=3)
    ax.barh([i + h / 2 for i in y], p99, height=h, color=["#6ee7b7" if v <= 0 else "#fda4af" for v in p99], zorder=3)
    lim = max(max(abs(v) for v in avg), max(abs(v) for v in p99)) * 1.22
    for i, (a, p) in enumerate(zip(avg, p99)):
        ax.text(a + (1.0 if a >= 0 else -1.0), i - h / 2, f"{a:+.1f}%", va="center",
                ha="left" if a >= 0 else "right", fontsize=6.5, color=INK)
        ax.text(p + (1.0 if p >= 0 else -1.0), i + h / 2, f"{p:+.1f}%", va="center",
                ha="left" if p >= 0 else "right", fontsize=6.5, color=MUTED)
    ax.axvline(0, color=SLATE, linewidth=0.9, zorder=2)
    ax.set_yticks(y)
    ax.set_yticklabels([SHORT[r["id"]] for r in rows], fontsize=7.4, fontweight="bold", color=SLATE)
    ax.set_xlim(-lim, lim)
    ax.set_xlabel("Change vs v1.2.0 (%)")
    ax.legend(handles=[
        mpatches.Patch(color=ACCENT, label="Avg, slower"),
        mpatches.Patch(color="#fda4af", label="p99, slower"),
        mpatches.Patch(color=EMERALD, label="Avg, faster"),
        mpatches.Patch(color="#6ee7b7", label="p99, faster"),
    ], frameon=False, loc="upper right", fontsize=6.8, ncol=2)
    style_ax(ax, "x")
    footer(fig, "Ferrite v1.2.1 · docs/perf/v1.2.1/metrics.json · deltaVs120")
    save(fig, "delta-v120.png")


def draw_progression(m):
    # Fixed historical series from the published v1.0.9 report, plus the 1.1.1-1.2.1 reruns.
    by = {r["id"]: r for r in m["scenarios"]}
    versions = ["v0.5.0", "v1.0.0", "v1.0.5", "v1.0.6", "v1.0.9", "v1.1.1", "v1.1.2", "v1.1.4", "v1.2.0", "v1.2.1"]
    series = {
        "800 · view 10 (ms)": [58.50, 51.84, 47.62, 46.43, 32.30, 32.389, 32.963, 31.244, 30.250, by["v121-fix800v10"]["avgMspt"]],
        "1,000 · view 2 (ms)": [9.48, 10.63, 8.67, 8.71, 9.04, 9.818, 9.655, 9.376, 8.896, by["v121-fix1000"]["avgMspt"]],
        "100 · superflat (ms)": [0.69, 0.66, 0.63, 0.51, 0.602, 0.550, 0.586, 0.603, 0.618, by["v121-sf100"]["avgMspt"]],
    }
    fig, ax = plt.subplots(figsize=(12.4, 4.2))
    fig.subplots_adjust(top=0.77, bottom=0.18, left=0.08, right=0.98)
    header(fig, "RELEASE PROGRESSION  ·  v0.5.0 → v1.2.1", "Ten releases on the same shared host",
           "Each point is the published median; 1.2.1 is today's run.")
    x = list(range(len(versions)))
    colors = [ACCENT, INDIGO, EMERALD]
    for (label, vals), color in zip(series.items(), colors):
        ax.plot(x, vals, marker="o", markersize=4.8, linewidth=2.0, color=color, label=label, zorder=3)
        ax.annotate(f"{vals[-1]:.3f}".rstrip("0").rstrip("."), (x[-1], vals[-1]),
                    textcoords="offset points", xytext=(7, 5), fontsize=7.0, fontweight="bold", color=color)
    ax.set_xticks(x)
    ax.set_xticklabels(versions, fontsize=7.6)
    ax.set_ylabel("MSPT (ms)")
    ax.set_title("Tick time across releases (lower is better)", loc="left", fontsize=9.2,
                 fontweight="bold", color=INK, pad=10)
    ax.legend(frameon=False, loc="upper right", fontsize=7.4)
    style_ax(ax)
    footer(fig, "Ferrite v1.2.1 · docs/perf/v1.2.1/metrics.json · earlier medians from the archived v0.5.0-v1.2.0 reports")
    save(fig, "bench-version-delta.png")


def main():
    m = json.loads((OUT / "metrics.json").read_text())
    draw_latency_tail(m)
    draw_delta(m)
    draw_progression(m)


if __name__ == "__main__":
    main()
