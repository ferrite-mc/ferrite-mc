#!/usr/bin/env python3
"""Render the v1.2.3 benchmark charts from docs/perf/v1.2.3/metrics.json.

Eight charts: the 13-scenario latency tail, the 1.2.1 -> 1.2.2 delta, the
release progression, the per-stage breakdown, peak RSS/CPU, join latency,
worldgen scaling/dimensions, and the storage/SLP/pregen/fan-out micro panel.
"""
import json
import re
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.patches as mpatches
import matplotlib.pyplot as plt
import numpy as np

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "docs" / "perf" / "v1.2.3"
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
    "v123-sf100": "100 · superflat",
    "v123-sf400": "400 · superflat",
    "v123-fix100": "100 · fixture v2",
    "v123-fix400v2": "400 · fixture v2",
    "v123-fix400v6": "400 · fixture v6",
    "v123-fix800v6": "800 · fixture v6",
    "v123-fix400v10": "400 · fixture v10",
    "v123-fix800v10": "800 · fixture v10",
    "v123-fix200v16": "200 · fixture v16",
    "v123-fix1000v2": "1,000 · fixture v2",
    "v123-storm": "400 · 1 ms join storm",
    "v123-still": "800 · still v6",
    "v123-forceload": "400 · forceload ×10 v6",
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
    header(fig, "FULL MATRIX  ·  v1.2.3",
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
    footer(fig, "Ferrite v1.2.3 · docs/perf/v1.2.3/metrics.json")
    save(fig, "latency-tail.png")


def draw_delta(m):
    rows = m["scenarios"]
    fig, ax = plt.subplots(figsize=(12.4, 5.6))
    fig.subplots_adjust(top=0.79, bottom=0.14, left=0.24, right=0.96)
    header(fig, "v1.2.3 vs v1.2.2  ·  ALL 13 SCENARIOS",
           "Percent change in average and p99 tick time",
           "Higher is worse. Shared-host runs, not a matched-load A/B; small deltas are host drift.")
    y = list(range(len(rows)))
    h = 0.34
    avg = [r["deltaVs122"]["avgMspt"] for r in rows]
    p99 = [r["deltaVs122"]["p99Mspt"] for r in rows]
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
    ax.set_xlabel("Change vs v1.2.2 (%)")
    ax.legend(handles=[
        mpatches.Patch(color=ACCENT, label="Avg, slower"),
        mpatches.Patch(color="#fda4af", label="p99, slower"),
        mpatches.Patch(color=EMERALD, label="Avg, faster"),
        mpatches.Patch(color="#6ee7b7", label="p99, faster"),
    ], frameon=False, loc="upper right", fontsize=6.8, ncol=2)
    style_ax(ax, "x")
    footer(fig, "Ferrite v1.2.3 · docs/perf/v1.2.3/metrics.json · deltaVs122")
    save(fig, "delta-v122.png")


def draw_progression(m):
    by = {r["id"]: r for r in m["scenarios"]}
    versions = ["v0.5.0", "v1.0.0", "v1.0.5", "v1.0.6", "v1.0.9", "v1.1.1",
                "v1.1.2", "v1.1.4", "v1.2.0", "v1.2.1", "v1.2.2", "v1.2.3"]
    series = {
        "800 · view 10 (ms)": [58.50, 51.84, 47.62, 46.43, 32.30, 32.389, 32.963,
                               31.244, 30.250, 29.218, by["v123-fix800v10"]["avgMspt"], by["v123-fix800v10"]["avgMspt"]],
        "1,000 · view 2 (ms)": [9.48, 10.63, 8.67, 8.71, 9.04, 9.818, 9.655,
                                9.376, 8.896, 9.318, by["v123-fix1000v2"]["avgMspt"], by["v123-fix1000v2"]["avgMspt"]],
        "100 · superflat (ms)": [0.69, 0.66, 0.63, 0.51, 0.602, 0.550, 0.586,
                                 0.603, 0.618, 0.620, by["v123-sf100"]["avgMspt"], by["v123-sf100"]["avgMspt"]],
    }
    fig, ax = plt.subplots(figsize=(12.4, 4.2))
    fig.subplots_adjust(top=0.77, bottom=0.18, left=0.08, right=0.98)
    header(fig, "RELEASE PROGRESSION  ·  v0.5.0 → v1.2.3", "Twelve releases on the same shared host",
           "Each point is the published median; 1.2.3 is today's run.")
    x = list(range(len(versions)))
    colors = [ACCENT, INDIGO, EMERALD]
    for (label, vals), color in zip(series.items(), colors):
        ax.plot(x, vals, marker="o", markersize=4.8, linewidth=2.0, color=color, label=label, zorder=3)
        ax.annotate(f"{vals[-1]:.3f}".rstrip("0").rstrip("."), (x[-1], vals[-1]),
                    textcoords="offset points", xytext=(7, 5), fontsize=7.0, fontweight="bold", color=color)
    ax.set_xticks(x)
    ax.set_xticklabels(versions, fontsize=7.4)
    ax.set_ylabel("MSPT (ms)")
    ax.set_title("Tick time across releases (lower is better)", loc="left", fontsize=9.2,
                 fontweight="bold", color=INK, pad=10)
    ax.legend(frameon=False, loc="upper right", fontsize=7.4)
    style_ax(ax)
    footer(fig, "Ferrite v1.2.3 · docs/perf/v1.2.3/metrics.json · earlier medians from the archived reports")
    save(fig, "bench-version-delta.png")


def draw_stages(m):
    prev = json.loads((ROOT / "docs" / "perf" / "v1.2.2" / "metrics.json").read_text())
    old = next(r for r in prev["scenarios"] if r["id"] == "v122-fix800v10")
    new = next(r for r in m["scenarios"] if r["id"] == "v123-fix800v10")
    old_by = {s["scope"]: s for s in old["stages"]}
    new_by = {s["scope"]: s for s in new["stages"]}
    scopes = [s["scope"] for s in new["stages"] if s["scope"] in old_by][:9]
    old_ms = [old_by[s]["totalMs"] / old_by[s]["calls"] for s in scopes]
    new_ms = [new_by[s]["totalMs"] / new_by[s]["calls"] for s in scopes]

    fig, ax = plt.subplots(figsize=(12.4, 5.4))
    fig.subplots_adjust(top=0.79, bottom=0.16, left=0.30, right=0.96)
    header(fig, "800 BOTS · FIXTURE VIEW 10  ·  PER-REGION-TICK",
           "Where the tick time goes, normalised per region tick",
           "Self time per region tick. The same 13-scope profiler tree in both releases.")
    y = np.arange(len(scopes))
    h = 0.36
    ax.barh(y - h / 2, old_ms, height=h, color=FAINT, label="v1.2.2", zorder=3)
    ax.barh(y + h / 2, new_ms, height=h, color=ACCENT, label="v1.2.3", zorder=3)
    for i, (a, b) in enumerate(zip(old_ms, new_ms)):
        ax.text(max(a, b) + 0.15, i, f"{b:.2f} ms", va="center", fontsize=6.6, color=MUTED)
    ax.set_yticks(y)
    ax.set_yticklabels(scopes, fontsize=7.2, fontweight="bold", color=SLATE)
    ax.invert_yaxis()
    ax.set_xlabel("Milliseconds per region tick")
    ax.legend(frameon=False, loc="lower right", fontsize=7.2)
    style_ax(ax, "x")
    footer(fig, "Ferrite v1.2.3 · docs/perf/v1.2.3/metrics.json · stages[] (totalMs / calls)")
    save(fig, "bench-stages.png")


def draw_resources(m):
    rows = sorted(m["scenarios"], key=lambda r: r["avgMspt"])
    labels = [SHORT[r["id"]] for r in rows]
    y = np.arange(len(rows))
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(12.4, 5.4), sharey=True)
    fig.subplots_adjust(top=0.79, bottom=0.14, left=0.22, right=0.97, wspace=0.08)
    header(fig, "RESOURCE COST  ·  ALL 13 SCENARIOS",
           "Peak RSS and process CPU by scenario",
           "Bot clients run in the same process, so both figures include them.")
    ax1.barh(y, [r["rssPeakMb"] for r in rows], color=INDIGO, height=0.62, zorder=3)
    for i, r in enumerate(rows):
        ax1.text(r["rssPeakMb"] + 18, i, f"{r['rssPeakMb']:,.0f}", va="center", fontsize=6.5, color=MUTED)
    ax1.set_yticks(y)
    ax1.set_yticklabels(labels, fontsize=7.2, fontweight="bold", color=SLATE)
    ax1.set_xlabel("Peak RSS (MiB)")
    ax1.set_xlim(0, max(r["rssPeakMb"] for r in rows) * 1.18)
    ax2.barh(y, [r["cpuPct"] for r in rows], color=EMERALD, height=0.62, zorder=3)
    for i, r in enumerate(rows):
        ax2.text(r["cpuPct"] + 12, i, f"{r['cpuPct']:,.0f}%", va="center", fontsize=6.5, color=MUTED)
    ax2.set_xlabel("Process CPU (% of one core)")
    ax2.set_xlim(0, max(r["cpuPct"] for r in rows) * 1.18)
    style_ax(ax1, "x")
    style_ax(ax2, "x")
    footer(fig, "Ferrite v1.2.3 · docs/perf/v1.2.3/metrics.json · rssPeakMb / cpuPct")
    save(fig, "bench-resources.png")


def draw_join(m):
    rows = sorted(m["scenarios"], key=lambda r: r["joinP99"])
    fig, ax = plt.subplots(figsize=(12.4, 5.4))
    fig.subplots_adjust(top=0.79, bottom=0.14, left=0.24, right=0.96)
    header(fig, "JOIN LATENCY  ·  ALL 13 SCENARIOS",
           "Bot join time p50 and p99",
           "Connect to first position, log scale. The 1 ms storm is the worst case by design.")
    y = np.arange(len(rows))
    h = 0.36
    ax.barh(y - h / 2, [r["joinP50"] for r in rows], height=h, color=INDIGO, label="p50", zorder=3)
    ax.barh(y + h / 2, [r["joinP99"] for r in rows], height=h, color=AMBER, label="p99", zorder=3)
    for i, r in enumerate(rows):
        ax.text(r["joinP99"] * 1.08, i + h / 2, f"{r['joinP99']:,.0f} ms", va="center", fontsize=6.4, color=MUTED)
    ax.set_xscale("log")
    ax.set_xlim(1, max(r["joinP99"] for r in rows) * 2.2)
    ax.set_yticks(y)
    ax.set_yticklabels([SHORT[r["id"]] for r in rows], fontsize=7.2, fontweight="bold", color=SLATE)
    ax.set_xlabel("Join time (ms, log scale)")
    ax.legend(frameon=False, loc="lower right", fontsize=7.2)
    style_ax(ax, "x")
    footer(fig, "Ferrite v1.2.3 · docs/perf/v1.2.3/metrics.json · joinP50 / joinP99")
    save(fig, "bench-join.png")


def draw_worldgen(m):
    wg = m["worldgen"]
    scaling = wg["scaling"]
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(12.4, 4.6), gridspec_kw={"width_ratios": [1.55, 1]})
    fig.subplots_adjust(top=0.76, bottom=0.16, left=0.07, right=0.97, wspace=0.22)
    header(fig, "WORLDGEN  ·  PURE RUST  ·  SEED 12345",
           "Thread scaling and per-dimension throughput",
           "Full RustGenerator::generate (terrain, structures, decoration); no lighting or serialization.")
    x = [r["threads"] for r in scaling]
    cps = [r["cps"] for r in scaling]
    ax1.plot(x, cps, marker="o", markersize=4.6, linewidth=2.0, color=ACCENT, zorder=3)
    ax1.fill_between(x, [r["min"] for r in scaling], [r["max"] for r in scaling],
                     color=ACCENT_SOFT, zorder=1, label="min–max")
    for r in (scaling[0], scaling[-1]):
        ax1.annotate(f"{r['cps']:.1f} cps", (r["threads"], r["cps"]),
                     textcoords="offset points", xytext=(6, 8), fontsize=7.0,
                     fontweight="bold", color=ACCENT)
    ax1.set_xlabel("Overworld worker threads")
    ax1.set_ylabel("Chunks per second")
    ax1.set_xticks(x)
    ax1.set_title("256 chunks × 5 reps, median", loc="left", fontsize=9.0,
                  fontweight="bold", color=INK, pad=8)
    ax1.legend(frameon=False, loc="upper left", fontsize=7.0)
    style_ax(ax1)

    dims = wg["dimensions"]
    names = [d["dimension"] for d in dims]
    vals = [d["12"]["cps"] for d in dims]
    colors = [ACCENT, AMBER, INDIGO]
    bars = ax2.bar(names, vals, color=colors, width=0.58, zorder=3)
    for bar, value in zip(bars, vals):
        ax2.text(bar.get_x() + bar.get_width() / 2, value * 1.03, f"{value:,.0f}",
                 ha="center", va="bottom", fontsize=7.2, fontweight="bold", color=SLATE)
    ax2.set_ylabel("Chunks per second")
    ax2.set_title("12 threads by dimension", loc="left", fontsize=9.0,
                  fontweight="bold", color=INK, pad=8)
    ax2.set_ylim(0, max(vals) * 1.16)
    style_ax(ax2)
    footer(fig, "Ferrite v1.2.3 · docs/perf/v1.2.3/worldgen-122-full.csv")
    save(fig, "bench-worldgen.png")


def draw_micro(m):
    st = m["storage"]
    fw = st["fworld"]
    pregen = {}
    text = (OUT / "pregen-122-full.txt").read_text()
    for chunks in (512, 1024, 2048):
        section = text.split(f"=== pregen {chunks} ===")[1]
        old = re.search(r"old: \d+ chunks in [\d.]+s = ([\d.]+) chunks/s", section)
        new = re.search(r"new: \d+ chunks in [\d.]+s = ([\d.]+) chunks/s", section)
        pregen[chunks] = (float(old.group(1)), float(new.group(1)))

    fig, axes = plt.subplots(2, 2, figsize=(12.4, 7.0))
    fig.subplots_adjust(top=0.78, bottom=0.10, left=0.08, right=0.97, hspace=0.58, wspace=0.24)
    header(fig, "MICROBENCHMARKS  ·  v1.2.3",
           "Storage, status listener, pre-generation and fan-out",
           "Separate runs from the bot matrix; each panel is a single measurement on the same host.")

    ax = axes[0][0]
    modes = [("Anvil zlib", st["anvilSerialZlibMs"], FAINT),
             ("fworld zstd", fw["zstd"]["fullMs"], ACCENT),
             ("fworld lz4", fw["lz4"]["fullMs"], INDIGO),
             ("fworld zlib", fw["zlib"]["fullMs"], EMERALD),
             ("fworld gzip", fw["gzip"]["fullMs"], AMBER),
             ("fworld none", fw["none"]["fullMs"], MUTED)]
    ax.bar([x[0] for x in modes], [x[1] for x in modes], color=[x[2] for x in modes], width=0.62, zorder=3)
    for i, (_, value, _) in enumerate(modes):
        ax.text(i, value + 1.2, f"{value:.1f}", ha="center", fontsize=6.8, color=SLATE)
    ax.set_ylabel("Full save (ms)")
    ax.set_title("64-chunk full save by storage mode", loc="left", fontsize=9.0,
                 fontweight="bold", color=INK, pad=8)
    ax.tick_params(axis="x", labelsize=6.8)
    ax.set_ylim(0, max(x[1] for x in modes) * 1.16)
    style_ax(ax)

    ax = axes[0][1]
    slp = m["slp"]
    names = ["sequential", "pipelined"]
    vals = [slp["sequential"]["rps"], slp["pipelined"]["rps"]]
    bars = ax.bar(names, vals, color=[INDIGO, ACCENT], width=0.5, zorder=3)
    for bar, value in zip(bars, vals):
        ax.text(bar.get_x() + bar.get_width() / 2, value * 1.02, f"{value:,.0f}/s",
                ha="center", va="bottom", fontsize=7.2, fontweight="bold", color=SLATE)
    ax.set_ylabel("Status pings per second")
    ax.set_title("Server-list ping throughput (2,000 pings)", loc="left", fontsize=9.0,
                 fontweight="bold", color=INK, pad=8)
    ax.set_ylim(0, max(vals) * 1.18)
    style_ax(ax)

    ax = axes[1][0]
    x = np.arange(len(pregen))
    w = 0.36
    ax.bar(x - w / 2, [pregen[c][0] for c in pregen], width=w, color=FAINT, label="old path", zorder=3)
    ax.bar(x + w / 2, [pregen[c][1] for c in pregen], width=w, color=EMERALD, label="direct save", zorder=3)
    for i, c in enumerate(pregen):
        ax.text(i + w / 2, pregen[c][1] + 2.5, f"{pregen[c][1]:.0f}", ha="center", fontsize=6.8, color=SLATE)
    ax.set_xticks(x)
    ax.set_xticklabels([f"{c:,} chunks" for c in pregen], fontsize=7.0)
    ax.set_ylabel("Chunks per second")
    ax.set_title("Pre-generation: cached path (gray) vs direct save (green)", loc="left",
                 fontsize=9.0, fontweight="bold", color=INK, pad=8)
    ax.set_ylim(0, max(v for pair in pregen.values() for v in pair) * 1.18)
    style_ax(ax)

    ax = axes[1][1]
    fan = m["hotpath"]["fanout"]
    vals = [fan["zlibMs"], fan["sharedMs"]]
    bars = ax.bar(["per-socket zlib", "SharedFrame"], vals, color=[FAINT, ACCENT], width=0.5, zorder=3)
    ax.set_yscale("log")
    for bar, value in zip(bars, vals):
        ax.text(bar.get_x() + bar.get_width() / 2, value * 1.15, f"{value:.2f} ms",
                ha="center", va="bottom", fontsize=7.2, fontweight="bold", color=SLATE)
    ax.set_ylabel("Encode time (ms, log)")
    ax.set_title(f"200-player chunk fan-out · {fan['speedup']:.1f}×", loc="left", fontsize=9.0,
                 fontweight="bold", color=INK, pad=8)
    ax.set_ylim(min(vals) * 0.5, max(vals) * 3.0)
    style_ax(ax)
    footer(fig, "Ferrite v1.2.3 · docs/perf/v1.2.3/{flush-122.log, slp-122.log, pregen-122-full.txt}")
    save(fig, "bench-micro.png")


def main():
    m = json.loads((OUT / "metrics.json").read_text())
    draw_latency_tail(m)
    draw_delta(m)
    draw_progression(m)
    draw_stages(m)
    draw_resources(m)
    draw_join(m)
    draw_worldgen(m)


if __name__ == "__main__":
    main()
