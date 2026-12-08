#!/usr/bin/env python3
"""Render the v1.1.4 benchmark charts from docs/perf/v1.1.4/metrics.json.

Keeps the v1.1.3 chart layout (`bench-overview`, `bench-bots`, `bench-worldgen`)
and replaces the data with the 13-scenario 1.1.4 rerun.
"""
import json
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.patches as mpatches
import matplotlib.pyplot as plt

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "docs" / "perf" / "v1.1.4"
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

def style_ax(ax, grid_axis="y"):
    for side in ("top", "right"):
        ax.spines[side].set_visible(False)
    for side in ("left", "bottom"):
        ax.spines[side].set_color(BORDER); ax.spines[side].set_linewidth(0.9)
    ax.tick_params(which="both", length=0, labelsize=7.5, colors=MUTED, pad=5)
    if grid_axis:
        ax.grid(axis=grid_axis, color=GRID, linewidth=0.9, zorder=0); ax.set_axisbelow(True)

def header(fig, kicker, title, sub):
    fig.text(0.015, 0.965, kicker, fontsize=7.2, fontweight="bold", color=ACCENT)
    fig.text(0.015, 0.905, title, fontsize=15.5, fontweight="bold", color=INK)
    fig.text(0.015, 0.858, sub, fontsize=8.0, color=MUTED)

def footer(fig, text):
    fig.text(0.015, 0.012, text, fontsize=6.5, color=FAINT)

def save(fig, name):
    fig.savefig(OUT / name, dpi=DPI, bbox_inches="tight", pad_inches=0.25)
    plt.close(fig); print("wrote", (OUT / name).relative_to(ROOT))

def draw_overview(m):
    by = {r["id"]: r for r in m["scenarios"]}
    fig = plt.figure(figsize=(12.4, 4.8))
    fig.text(0.015, 0.945, "FERRITE v1.1.4  ·  MINECRAFT JAVA 26.3 (PROTOCOL 777)", fontsize=7.6, fontweight="bold", color=ACCENT)
    fig.text(0.015, 0.862, "Measured again at 1.1.4.", fontsize=24, fontweight="bold", color=INK)
    fig.text(0.015, 0.800, "Shared 12-vCPU Xeon 8358 (--release, fat LTO). 13 runs; every bot joined and walked to the deadline.", fontsize=8.3, color=MUTED)
    cards = [
        ("800-BOT VIEW 10", f"{by['v114-fix800v10']['avgMspt']:.2f} ms", f"p99 {by['v114-fix800v10']['p99Mspt']:.1f} ms · 800/800 walked"),
        ("1,000-BOT VIEW 2", f"{by['v114-fix1000']['avgMspt']:.2f} ms", f"p99 {by['v114-fix1000']['p99Mspt']:.1f} ms · {by['v114-fix1000']['rssPeakMb']:.0f} MiB peak"),
        ("400-BOT VIEW 6", f"{by['v114-fix400v6']['avgMspt']:.2f} ms", f"p99 {by['v114-fix400v6']['p99Mspt']:.1f} ms · 400/400 walked"),
        ("WORLDGEN & SLP", f"{m['worldgen']['scaling'][11]['cps']:.1f} ch/s", f"4T {m['worldgen']['scaling'][3]['cps']:.1f} · SLP {m['slp']['pipelined']['rps']/1000:.1f}k/s"),
    ]
    ax = fig.add_axes([0.015, 0.09, 0.97, 0.65]); ax.set_xlim(0, 4); ax.set_ylim(0, 1); ax.axis("off")
    for i, (label, big, sub) in enumerate(cards):
        x0 = i + 0.03
        ax.add_patch(mpatches.FancyBboxPatch((x0, 0.06), 0.94, 0.88, boxstyle="round,pad=0.02,rounding_size=0.04", facecolor=CARD, edgecolor=BORDER, linewidth=1.0))
        ax.add_patch(mpatches.FancyBboxPatch((x0 + 0.02, 0.91), 0.90, 0.03, boxstyle="round,pad=0.0,rounding_size=0.015", facecolor=ACCENT if i == 0 else SLATE, edgecolor="none"))
        ax.text(x0 + 0.055, 0.79, label, fontsize=7.0, fontweight="bold", color=MUTED)
        ax.text(x0 + 0.055, 0.50, big, fontsize=20.5, fontweight="bold", color=INK)
        ax.text(x0 + 0.055, 0.34, sub, fontsize=7.2, color=MUTED)
        ax.text(x0 + 0.055, 0.15, " 1.1.4 RERUN ", fontsize=7.0, fontweight="bold", color=EMERALD, bbox=dict(boxstyle="round,pad=0.32,rounding_size=0.25", facecolor=EMERALD_SOFT, edgecolor="none"))
        ax.text(x0 + 0.55, 0.15, f"shared host, load {m['session']['loadMin']:.1f}–{m['session']['loadMax']:.1f}", fontsize=6.6, color=FAINT, va="center")
    footer(fig, "Ferrite v1.1.4 · 12-vCPU Xeon 8358 · docs/perf/v1.1.4/metrics.json")
    save(fig, "bench-overview.png")

def draw_bots(m):
    rows = [r for r in m["scenarios"] if r["id"] in ("v114-sf100", "v114-sf400", "v114-fix400v6", "v114-fix800v6", "v114-fix800v10", "v114-fix1000", "v114-storm", "v114-still")]
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(12.4, 4.5), gridspec_kw={"wspace": 0.22})
    fig.subplots_adjust(top=0.77, bottom=0.18, left=0.07, right=0.98)
    header(fig, "BOT CONCURRENCY  ·  v1.1.4", "Tick latency and join speed across 8 loads", "30-second walk per run; all bots joined and walked to deadline.")
    short = {
        "v114-sf100": "100\nsuperflat", "v114-sf400": "400\nsuperflat",
        "v114-fix400v6": "400\nfixture v6", "v114-fix800v6": "800\nfixture v6",
        "v114-fix800v10": "800\nfixture v10", "v114-fix1000": "1,000\nfixture v2",
        "v114-storm": "400\njoin storm", "v114-still": "800\nstill v6",
    }
    labels = [short[r["id"]] for r in rows]
    x = list(range(len(rows))); w = 0.34
    ax1.bar([i - w/2 for i in x], [r["avgMspt"] for r in rows], width=w, color=ACCENT, label="Avg MSPT", zorder=3)
    ax1.bar([i + w/2 for i in x], [r["p99Mspt"] for r in rows], width=w, color=SLATE, alpha=0.85, label="p99 MSPT", zorder=3)
    ax1.axhline(50.0, color=AMBER, linestyle="--", linewidth=1.0, zorder=2)
    ax1.text(len(rows)-0.4, 51.2, "50 ms tick budget (20 TPS)", ha="right", fontsize=6.8, color=AMBER, fontweight="bold")
    for i, r in enumerate(rows):
        ax1.text(i - w/2, r["avgMspt"] + 0.8, f"{r['avgMspt']:.2f}", ha="center", fontsize=6.8, fontweight="bold", color=INK)
        ax1.text(i + w/2, r["p99Mspt"] + 0.8, f"{r['p99Mspt']:.1f}", ha="center", fontsize=6.8, color=SLATE)
    ax1.set_xticks(x); ax1.set_xticklabels(labels, fontsize=7.0)
    ax1.set_ylabel("Milliseconds per tick (ms)"); ax1.set_ylim(0, 58)
    ax1.set_title("Tick time (avg & p99 MSPT)", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
    ax1.legend(frameon=False, loc="upper left", fontsize=7.3); style_ax(ax1)
    ax2.bar([i - w/2 for i in x], [r["joinP50"] for r in rows], width=w, color=INDIGO, label="Join p50", zorder=3)
    ax2.bar([i + w/2 for i in x], [r["joinP99"] for r in rows], width=w, color="#94a3b8", label="Join p99", zorder=3)
    for i, r in enumerate(rows):
        ax2.text(i - w/2, r["joinP50"] + 4, f"{r['joinP50']:.2f}", ha="center", fontsize=6.8, fontweight="bold", color=INK)
        ax2.text(i + w/2, r["joinP99"] + 4, f"{r['joinP99']:.0f}", ha="center", fontsize=6.8, color=MUTED)
    ax2.set_xticks(x); ax2.set_xticklabels(labels, fontsize=7.0)
    ax2.set_ylabel("Join latency (ms)"); ax2.set_ylim(0, max(r["joinP99"] for r in rows) * 1.25)
    ax2.set_title("Client login-to-spawn latency", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
    ax2.legend(frameon=False, loc="upper left", fontsize=7.3); style_ax(ax2)
    footer(fig, "Ferrite v1.1.4 · docs/perf/v1.1.4/raw/*.log")
    save(fig, "bench-bots.png")

def draw_worldgen(m):
    sc = m["worldgen"]["scaling"]; dims = m["worldgen"]["dimensions"]
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(12.4, 4.4), gridspec_kw={"width_ratios": [1.45, 1.0], "wspace": 0.24})
    fig.subplots_adjust(top=0.77, bottom=0.17, left=0.07, right=0.98)
    header(fig, "PURE-RUST WORLDGEN  ·  v1.1.4", "Overworld scaling and dimension throughput", "Full RustGenerator (terrain, 20+ structures, jigsaw, decoration).")
    ths = [s["threads"] for s in sc]; med = [s["cps"] for s in sc]; lo = [s["min"] for s in sc]; hi = [s["max"] for s in sc]
    ax1.fill_between(ths, lo, hi, color=ACCENT, alpha=0.12, zorder=2, label="1.1.4 min–max")
    ax1.plot(ths, med, color=ACCENT, linewidth=2.3, marker="o", markersize=4.8, label="1.1.4 median", zorder=4)
    for s in sc:
        if s["threads"] in (1, 4, 8, 12):
            ax1.annotate(f"{s['cps']:.1f}", (s["threads"], s["cps"]), textcoords="offset points", xytext=(0, 8), ha="center", fontsize=7.2, fontweight="bold", color=INK)
    ax1.set_xticks(ths); ax1.set_xlabel("Worker threads"); ax1.set_ylabel("Chunks / second"); ax1.set_ylim(0, max(hi) * 1.18)
    ax1.set_title("Overworld thread scaling (256 ch × 5 reps)", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
    ax1.legend(frameon=False, loc="upper left", fontsize=7.3); style_ax(ax1)
    order = ["Overworld", "Nether", "End"]; vals = [next(d for d in dims if d["dimension"] == name)["12"]["cps"] for name in order]
    y = list(range(3)); ax2.barh(y, vals, height=0.52, color=[ACCENT, INDIGO, EMERALD], zorder=3)
    ax2.set_yticks(y); ax2.set_yticklabels(["Overworld", "Nether", "The End"], fontsize=8.0, fontweight="bold", color=SLATE)
    ax2.invert_yaxis(); ax2.set_xscale("log"); ax2.set_xlim(10, max(vals) * 3.5)
    ax2.set_xlabel("Chunks / second (log scale, 12 threads)"); ax2.set_title("Per-dimension throughput (128 ch × 3)", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
    for i, v in enumerate(vals): ax2.text(v * 1.14, i, f"{v:,.1f} ch/s", va="center", fontsize=7.6, fontweight="bold", color=INK)
    style_ax(ax2, "x")
    footer(fig, "Ferrite v1.1.4 · seed 12345 · docs/perf/v1.1.4/worldgen.csv")
    save(fig, "bench-worldgen.png")

SHORT = {
    "v114-sf100": "100 · superflat",
    "v114-sf400": "400 · superflat",
    "v114-fix100": "100 · fixture v2",
    "v114-fix400v2": "400 · fixture v2",
    "v114-fix400v6": "400 · fixture v6",
    "v114-fix800v6": "800 · fixture v6",
    "v114-fix400v10": "400 · fixture v10",
    "v114-fix800v10": "800 · fixture v10",
    "v114-fix200v16": "200 · fixture v16",
    "v114-fix1000": "1,000 · fixture v2",
    "v114-storm": "400 · 1 ms join storm",
    "v114-still": "800 · still v6",
    "v114-forceload": "400 · forceload ×10 v6",
}

def draw_latency_tail(m):
    rows = sorted(m["scenarios"], key=lambda r: r["avgMspt"])
    fig, ax = plt.subplots(figsize=(12.4, 5.8))
    fig.subplots_adjust(top=0.79, bottom=0.20, left=0.23, right=0.96)
    header(fig, "FULL MATRIX  ·  v1.1.4", "Average, p99 and p99.9 tick time for all 13 scenarios", "Log scale. Higher is worse; the 50 ms / 20 TPS budget is marked.")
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
    ax.set_xscale("log"); ax.set_xlim(0.4, 140)
    ax.set_yticks(y); ax.set_yticklabels([SHORT[r["id"]] for r in rows], fontsize=7.4, fontweight="bold", color=SLATE)
    ax.set_xlabel("Milliseconds per tick (log scale)")
    ax.legend(frameon=False, loc="upper center", bbox_to_anchor=(0.5, -0.12), fontsize=7.2, ncol=3)
    style_ax(ax, "x")
    footer(fig, "Ferrite v1.1.4 · docs/perf/v1.1.4/metrics.json")
    save(fig, "latency-tail.png")

def draw_resources(m):
    rows = sorted(m["scenarios"], key=lambda r: r["rssPeakMb"])
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(12.4, 5.4), gridspec_kw={"wspace": 0.34})
    fig.subplots_adjust(top=0.80, bottom=0.13, left=0.24, right=0.97)
    header(fig, "FOOTPRINT  ·  v1.1.4", "Peak RSS and process CPU by scenario", "Peak is VmHWM after the 30 s walk; CPU 100% = one core, process-wide.")
    y = list(range(len(rows)))
    ax1.barh(y, [r["rssPeakMb"] for r in rows], height=0.58, color=ACCENT, zorder=3)
    ax2.barh(y, [r["cpuPct"] for r in rows], height=0.58, color=INDIGO, zorder=3)
    for i, r in enumerate(rows):
        ax1.text(r["rssPeakMb"] + 25, i, f"{r['rssPeakMb']:,.0f}", va="center", fontsize=6.7, color=INK)
        ax2.text(r["cpuPct"] + 15, i, f"{r['cpuPct']:,.0f}%", va="center", fontsize=6.7, color=INK)
    for ax, title, xmax, xlabel in ((ax1, "Peak RSS (MiB)", max(r["rssPeakMb"] for r in rows) * 1.16, "MiB"), (ax2, "Process CPU (all 12 vCPUs)", max(r["cpuPct"] for r in rows) * 1.16, "% (100 = one core)")):
        ax.set_yticks(y); ax.set_yticklabels([SHORT[r["id"]] for r in rows], fontsize=7.1)
        ax.set_xlim(0, xmax); ax.set_xlabel(xlabel)
        ax.set_title(title, loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
        style_ax(ax, "x")
    footer(fig, "Ferrite v1.1.4 · docs/perf/v1.1.4/metrics.json")
    save(fig, "resources.png")

def draw_delta(m):
    rows = m["scenarios"]
    fig, ax = plt.subplots(figsize=(12.4, 5.6))
    fig.subplots_adjust(top=0.79, bottom=0.14, left=0.24, right=0.96)
    header(fig, "v1.1.4 vs v1.1.3  ·  ALL 13 SCENARIOS", "Percent change in average and p99 tick time", "Higher is worse. Shared-host runs, not a matched-load A/B; small superflat deltas are load noise.")
    y = list(range(len(rows))); h = 0.34
    avg = [r["deltaVs113"]["avgMspt"] for r in rows]
    p99 = [r["deltaVs113"]["p99Mspt"] for r in rows]
    ax.barh([i - h/2 for i in y], avg, height=h, color=[EMERALD if v <= 0 else ACCENT for v in avg], zorder=3)
    ax.barh([i + h/2 for i in y], p99, height=h, color=["#6ee7b7" if v <= 0 else "#fda4af" for v in p99], zorder=3)
    lim = max(max(abs(v) for v in avg), max(abs(v) for v in p99)) * 1.22
    for i, (a, p) in enumerate(zip(avg, p99)):
        ax.text(a + (1.0 if a >= 0 else -1.0), i - h/2, f"{a:+.1f}%", va="center", ha="left" if a >= 0 else "right", fontsize=6.5, color=INK)
        ax.text(p + (1.0 if p >= 0 else -1.0), i + h/2, f"{p:+.1f}%", va="center", ha="left" if p >= 0 else "right", fontsize=6.5, color=MUTED)
    ax.axvline(0, color=SLATE, linewidth=0.9, zorder=2)
    ax.set_yticks(y); ax.set_yticklabels([SHORT[r["id"]] for r in rows], fontsize=7.4, fontweight="bold", color=SLATE)
    ax.set_xlim(-lim, lim); ax.set_xlabel("Change vs v1.1.3 (%)")
    ax.legend(handles=[mpatches.Patch(color=ACCENT, label="Avg, slower"), mpatches.Patch(color="#fda4af", label="p99, slower"), mpatches.Patch(color=EMERALD, label="Avg, faster"), mpatches.Patch(color="#6ee7b7", label="p99, faster")], frameon=False, loc="upper right", fontsize=6.8, ncol=2)
    style_ax(ax, "x")
    footer(fig, "Ferrite v1.1.4 · docs/perf/v1.1.4/metrics.json · deltaVs113")
    save(fig, "delta-v113.png")

def draw_stages(m):
    r = next(x for x in m["scenarios"] if x["id"] == "v114-fix400v6")
    rows = sorted(r["stages"], key=lambda s: s["selfMs"])
    total = sum(s["selfMs"] for s in rows)
    fig, ax = plt.subplots(figsize=(12.4, 4.9))
    fig.subplots_adjust(top=0.78, bottom=0.14, left=0.28, right=0.93)
    header(fig, "TICK STAGES  ·  400 BOTS · FIXTURE · VIEW 6", "Where the region tick spends its self time", f"{r['stages'][0]['calls']} region ticks; the 12 largest top-level scopes, sorted by self time.")
    y = list(range(len(rows)))
    ax.barh(y, [s["selfMs"] for s in rows], height=0.6, color=[ACCENT if s["scope"] in ("region-tick/entities", "region-tick/track-entities") else SLATE for s in rows], zorder=3)
    for i, s in enumerate(rows):
        ax.text(s["selfMs"] + total * 0.006, i, f"{s['selfMs']:,.0f} ms · {s['selfMs']/total*100:.1f}%", va="center", fontsize=6.8, color=INK)
    ax.set_yticks(y); ax.set_yticklabels([s["scope"] for s in rows], fontsize=7.0, fontfamily="monospace")
    ax.set_xlim(0, max(s["selfMs"] for s in rows) * 1.22); ax.set_xlabel("Self time across 701 ticks (ms)")
    style_ax(ax, "x")
    footer(fig, "Ferrite v1.1.4 · docs/perf/v1.1.4/metrics.json · v114-fix400v6")
    save(fig, "tick-stages.png")

def draw_storage(m):
    st = m["storage"]; fw = st["fworld"]
    labels = ["Anvil serial\nZlib", "Anvil serial\nLZ4", "Anvil parallel\nZlib", "Anvil parallel\nLZ4", "fworld LZ4", "fworld Zlib", "fworld Gzip", "fworld None"]
    vals = [st["anvilSerialZlibMs"], st["anvilSerialLz4Ms"], st["anvilParallelZlibMs"], st["anvilParallelLz4Ms"], fw["lz4"]["fullMs"], fw["zlib"]["fullMs"], fw["gzip"]["fullMs"], fw["none"]["fullMs"]]
    colors = [SLATE] * 4 + [ACCENT] * 4
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(12.4, 4.6), gridspec_kw={"width_ratios": [1.45, 1.0], "wspace": 0.28})
    fig.subplots_adjust(top=0.78, bottom=0.20, left=0.07, right=0.98)
    header(fig, "STORAGE  ·  64 CHUNKS  ·  v1.1.4", "Full save and incremental .fworld paths", "Single run per benchmark on the shared host; Anvil is the external baseline.")
    x = list(range(len(vals)))
    ax1.bar(x, vals, width=0.64, color=colors, zorder=3)
    for i, v in enumerate(vals): ax1.text(i, v + 1.4, f"{v:.1f}", ha="center", fontsize=6.8, fontweight="bold", color=INK)
    ax1.set_xticks(x); ax1.set_xticklabels(labels, fontsize=6.5); ax1.set_ylabel("Milliseconds")
    ax1.set_ylim(0, max(vals) * 1.18); ax1.set_title("Full save (64 chunks)", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
    style_ax(ax1)
    codecs = ["lz4", "zlib", "gzip", "none"]; metric_labels = ["Incremental", "Cold load", "Decode"]
    xs = list(range(len(codecs))); w = 0.25
    for k, (metric, color) in enumerate(zip(("incrMs", "coldMs", "decodeMs"), (INDIGO, EMERALD, AMBER))):
        ax2.bar([i + (k - 1) * w for i in xs], [fw[c][metric] for c in codecs], width=w, color=color, label=metric_labels[k], zorder=3)
    for i, c in enumerate(codecs):
        for k, metric in enumerate(("incrMs", "coldMs", "decodeMs")):
            v = fw[c][metric]; ax2.text(i + (k - 1) * w, v + 0.22, f"{v:.2f}", ha="center", fontsize=5.9, color=MUTED)
    ax2.set_xticks(xs); ax2.set_xticklabels([c.upper() for c in codecs], fontsize=7.4)
    ax2.set_ylabel("Milliseconds"); ax2.set_ylim(0, max(fw[c]["decodeMs"] for c in codecs) * 1.22)
    ax2.set_title(".fworld incremental paths", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
    ax2.legend(frameon=False, loc="upper left", fontsize=6.8, ncol=3); style_ax(ax2)
    footer(fig, "Ferrite v1.1.4 · docs/perf/v1.1.4/flush.log · metrics.json")
    save(fig, "storage.png")

def main():
    m = json.loads((OUT / "metrics.json").read_text())
    draw_overview(m)
    draw_servers(m)
    draw_bots(m)
    draw_latency_tail(m)
    draw_resources(m)
    draw_delta(m)
    draw_stages(m)
    draw_storage(m)
    draw_worldgen(m)
    draw_extreme(m)
    draw_progression(m)

def draw_extreme(m):
    by = {r["id"]: r for r in m["scenarios"]}
    ids = ["v114-fix200v16", "v114-fix400v6", "v114-fix800v6", "v114-fix400v10", "v114-fix800v10", "v114-fix1000"]
    rows = [by[i] for i in ids]
    fig, ax = plt.subplots(figsize=(12.4, 4.3))
    fig.subplots_adjust(top=0.77, bottom=0.18, left=0.08, right=0.98)
    header(fig, "EXTREME LOAD  ·  v1.1.4", "View-distance scaling from 200 to 1,000 bots", "30-second walk; all clients joined and completed the run.")
    x = list(range(len(rows))); w = 0.34
    ax.bar([i-w/2 for i in x], [r["avgMspt"] for r in rows], width=w, color=ACCENT, label="Avg MSPT", zorder=3)
    ax.bar([i+w/2 for i in x], [r["p99Mspt"] for r in rows], width=w, color=SLATE, alpha=0.84, label="p99 MSPT", zorder=3)
    ax.axhline(50, color=AMBER, linestyle="--", linewidth=1.0, zorder=2)
    for i, r in enumerate(rows):
        ax.text(i-w/2, r["avgMspt"]+1.2, f"{r['avgMspt']:.1f}", ha="center", fontsize=7.0, fontweight="bold", color=INK)
        ax.text(i+w/2, r["p99Mspt"]+1.2, f"{r['p99Mspt']:.1f}", ha="center", fontsize=7.0, color=SLATE)
    ax.set_xticks(x); ax.set_xticklabels(["200\nv16", "400\nv6", "800\nv6", "400\nv10", "800\nv10", "1,000\nv2"], fontsize=7.4)
    ax.set_ylabel("MSPT (ms)"); ax.set_ylim(0, max(r["p99Mspt"] for r in rows)*1.18)
    ax.set_title("Server view distance / bot-count scaling", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
    ax.legend(frameon=False, loc="upper left", fontsize=7.3); style_ax(ax)
    footer(fig, "Ferrite v1.1.4 · docs/perf/v1.1.4/raw/")
    save(fig, "extreme-scaling.png")

    fig, ax = plt.subplots(figsize=(12.4, 3.9))
    fig.subplots_adjust(top=0.77, bottom=0.18, left=0.08, right=0.98)
    header(fig, "EXTREME LOAD  ·  VIEW DISTANCE", "400 vs 800 bots at view 6 and 10, and 200 bots at view 16", "All runs walk for 30 seconds after the final join.")
    v = [("400 · v6", by["v114-fix400v6"]), ("800 · v6", by["v114-fix800v6"]), ("400 · v10", by["v114-fix400v10"]), ("800 · v10", by["v114-fix800v10"]), ("200 · v16", by["v114-fix200v16"])]
    x = list(range(len(v))); w = 0.36
    ax.bar([i-w/2 for i in x], [r["avgMspt"] for _, r in v], width=w, color=ACCENT, label="Avg MSPT", zorder=3)
    ax.bar([i+w/2 for i in x], [r["p99Mspt"] for _, r in v], width=w, color=SLATE, alpha=0.84, label="p99 MSPT", zorder=3)
    for i, (_, r) in enumerate(v):
        ax.text(i-w/2, r["avgMspt"]+1.0, f"{r['avgMspt']:.1f}", ha="center", fontsize=7.2, fontweight="bold", color=INK)
        ax.text(i+w/2, r["p99Mspt"]+1.0, f"{r['p99Mspt']:.1f}", ha="center", fontsize=7.2, color=SLATE)
    ax.set_xticks(x); ax.set_xticklabels([k for k, _ in v], fontsize=8.0)
    ax.set_ylabel("MSPT (ms)"); ax.set_ylim(0, max(r["p99Mspt"] for _, r in v)*1.18)
    ax.set_title("Tick cost by server view distance", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
    ax.legend(frameon=False, loc="upper left", fontsize=7.3); style_ax(ax)
    footer(fig, "Ferrite v1.1.4 · docs/perf/v1.1.4/raw/")
    save(fig, "extreme-views.png")

    fig, ax = plt.subplots(figsize=(12.4, 3.9))
    fig.subplots_adjust(top=0.77, bottom=0.18, left=0.17, right=0.96)
    header(fig, "EXTREME LOAD  ·  JOIN STORMS & IDLE", "Login storm resilience and steady baselines", "400 bots at a 1 ms stagger, 1,000 bots at the default stagger, and idle/steady walks.")
    j = [("100 · superflat", by["v114-sf100"]), ("400 · superflat", by["v114-sf400"]), ("400 · 1 ms storm", by["v114-storm"]), ("800 · still", by["v114-still"]), ("1,000 · view 2", by["v114-fix1000"])]
    y = list(range(len(j))); h = 0.34
    ax.barh([i-h/2 for i in y], [r["joinP50"] for _, r in j], height=h, color=INDIGO, label="Join p50", zorder=3)
    ax.barh([i+h/2 for i in y], [r["joinP99"] for _, r in j], height=h, color="#94a3b8", label="Join p99", zorder=3)
    ax.set_yticks(y); ax.set_yticklabels([k for k, _ in j], fontsize=7.8, fontweight="bold", color=SLATE); ax.invert_yaxis()
    max_v = max(r["joinP99"] for _, r in j); ax.set_xlim(0, max_v*1.16)
    for i, (_, r) in enumerate(j):
        ax.text(r["joinP50"]+max_v*0.012, i-h/2, f"{r['joinP50']:.2f} ms", va="center", fontsize=7.0, fontweight="bold", color=INK)
        ax.text(r["joinP99"]+max_v*0.012, i+h/2, f"{r['joinP99']:.1f} ms", va="center", fontsize=7.0, color=MUTED)
    ax.set_xlabel("Join latency (ms)"); ax.legend(frameon=False, loc="upper right", fontsize=7.4); style_ax(ax, "x")
    footer(fig, "Ferrite v1.1.4 · docs/perf/v1.1.4/raw/")
    save(fig, "extreme-joins.png")

def draw_progression(m):
    # Fixed historical series from the published v1.0.9 report, plus the 1.1.1–1.1.4 reruns.
    by = {r["id"]: r for r in m["scenarios"]}
    versions = ["v0.5.0", "v1.0.0", "v1.0.5", "v1.0.6", "v1.0.9", "v1.1.1", "v1.1.2", "v1.1.3", "v1.1.4"]
    series = {
        "800 · view 10 (ms)": [58.50, 51.84, 47.62, 46.43, 32.30, 32.389, 32.963, 31.244, by["v114-fix800v10"]["avgMspt"]],
        "1,000 · view 2 (ms)": [9.48, 10.63, 8.67, 8.71, 9.04, 9.818, 9.655, 9.376, by["v114-fix1000"]["avgMspt"]],
        "100 · superflat (ms)": [0.69, 0.66, 0.63, 0.51, 0.602, 0.550, 0.586, 0.603, by["v114-sf100"]["avgMspt"]],
    }
    fig, ax = plt.subplots(figsize=(12.4, 4.2))
    fig.subplots_adjust(top=0.77, bottom=0.18, left=0.08, right=0.98)
    header(fig, "RELEASE PROGRESSION  ·  v0.5.0 → v1.1.4", "Nine releases on the same shared host", "Each point is the published median; 1.1.4 is today's rerun.")
    x = list(range(len(versions)))
    colors = [ACCENT, INDIGO, EMERALD]
    for (label, vals), color in zip(series.items(), colors):
        ax.plot(x, vals, marker="o", markersize=4.8, linewidth=2.0, color=color, label=label, zorder=3)
        ax.annotate(f"{vals[-1]:.3f}".rstrip("0").rstrip("."), (x[-1], vals[-1]), textcoords="offset points", xytext=(7, 5), fontsize=7.0, fontweight="bold", color=color)
    ax.set_xticks(x); ax.set_xticklabels(versions, fontsize=8.0); ax.set_ylabel("MSPT (ms)")
    ax.set_title("Tick time across releases (lower is better)", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10)
    ax.legend(frameon=False, loc="upper right", fontsize=7.4); style_ax(ax)
    footer(fig, "Ferrite v1.1.4 · docs/perf/v1.1.4/metrics.json · earlier medians from the archived v0.5.0–v1.1.3 reports")
    save(fig, "bench-version-delta.png")

def draw_servers(m):
    by = {r["id"]: r for r in m["scenarios"]}
    servers = [
        ("Ferrite 1.1.4", by["v114-sf100"]["joinP50"], by["v114-sf100"]["rssPeakMb"], ACCENT),
        ("Pumpkin 0.2.2", 113.98, 625.0, SLATE),
        ("Vanilla 26.3", 181.73, 2095.3, FAINT),
        ("Paper 26.3", 602.62, 2585.6, INDIGO),
        ("Folia 26.3", 3427.2, 2526.9, EMERALD),
    ]
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(12.4, 4.2), gridspec_kw={"wspace": 0.28})
    fig.subplots_adjust(top=0.76, bottom=0.20, left=0.08, right=0.98)
    header(fig, "CROSS-SERVER  ·  100 BOTS", "Join latency and peak memory", "Ferrite column is the 1.1.4 rerun; other servers are the published 2026-12-01 external-harness snapshot.")
    y = list(range(len(servers)))
    ax1.barh(y, [s[1] for s in servers], height=0.55, color=[s[3] for s in servers], zorder=3)
    ax1.set_yticks(y); ax1.set_yticklabels([s[0] for s in servers], fontsize=7.8, fontweight="bold", color=SLATE)
    ax1.invert_yaxis(); ax1.set_xscale("log"); ax1.set_xlim(2, 6000)
    ax1.set_xlabel("100-bot join p50 (ms, log scale)")
    for i, s in enumerate(servers): ax1.text(s[1] * 1.10, i, f"{s[1]:,.2f} ms", va="center", fontsize=7.4, fontweight="bold", color=INK)
    ax1.set_title("Login-to-spawn latency", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10); style_ax(ax1, "x")
    ax2.barh(y, [s[2] for s in servers], height=0.55, color=[s[3] for s in servers], zorder=3)
    ax2.set_yticks(y); ax2.set_yticklabels([s[0] for s in servers], fontsize=7.8, fontweight="bold", color=SLATE)
    ax2.invert_yaxis(); ax2.set_xscale("log"); ax2.set_xlim(80, 5000)
    ax2.set_xlabel("100-bot peak RSS (MiB, log scale)")
    for i, s in enumerate(servers): ax2.text(s[2] * 1.06, i, f"{s[2]:,.1f} MiB", va="center", fontsize=7.4, fontweight="bold", color=INK)
    ax2.set_title("Peak memory with 100 clients", loc="left", fontsize=9.2, fontweight="bold", color=INK, pad=10); style_ax(ax2, "x")
    footer(fig, "Ferrite v1.1.4 · other servers: docs/perf/2026-12-01/README.md")
    save(fig, "bench-servers.png")

if __name__ == "__main__":
    main()
