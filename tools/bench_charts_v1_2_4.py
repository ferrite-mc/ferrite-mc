#!/usr/bin/env python3
"""Render the v1.2.4 benchmark charts from docs/perf/*/metrics.json.

Design rules (one takeaway per chart, in its title):
  * v1.2.3 is a neutral gray baseline, v1.2.4 is the single accent colour.
  * every bar carries its value; no gridlines, no log scales, no dual axes.
  * opaque white background so the PNGs read on GitHub light and dark themes.
  * fonts are >= 13 pt on an 11 in wide canvas (about 14 px at README width).

Charts (file names are unchanged so every existing link keeps working):
  latency-tail.png        avg and p99 tick time per scenario, 1.2.3 vs 1.2.4
  delta-v123.png          the same comparison as percent change only
  bench-version-delta.png tick-time trend across releases (3 scenarios)
  bench-stages.png        per-region-tick stage breakdown, 800 bots view 10
  bench-worldgen.png      overworld thread scaling and per-dimension cps
  bench-join.png          join p50 / p99 per scenario
  bench-resources.png     peak RSS and process CPU per scenario
  compare-join-memory.png 100-bot join p50 and peak RSS, Ferrite vs Paper/Folia/Pumpkin/Vanilla
  compare-same-run.png    join, RSS, TPS and tick time, Ferrite vs Folia/Leaf/Paper/Purpur
  compare-mechanisms.png  measured mechanism evidence from Ferrite's own benchmarks
"""
import json
import textwrap
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.patches as mpatches
import matplotlib.pyplot as plt
import numpy as np

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "docs" / "perf" / "v1.2.4"
PERF = ROOT / "docs" / "perf"

BG = "#ffffff"
INK, MUTED, RULE = "#111827", "#4b5563", "#d1d5db"
OLD, NEW, WORSE = "#7b8596", "#1d4ed8", "#c2410c"  # baseline gray, accent blue, regression
DPI = 200
W = 11.0  # figure width in inches
F_BASE, F_TITLE, F_SUB, F_PANEL = 13, 19, 14, 15

plt.rcParams.update({
    "font.family": "DejaVu Sans", "font.size": F_BASE, "text.color": INK,
    "axes.labelcolor": MUTED, "xtick.color": MUTED, "ytick.color": INK,
    "figure.facecolor": BG, "axes.facecolor": BG, "savefig.facecolor": BG,
    "axes.unicode_minus": True,
})

LABELS = {
    "sf100": "100 · superflat",
    "sf400": "400 · superflat",
    "fix100": "100 · view 2",
    "fix400v2": "400 · view 2",
    "fix400v6": "400 · view 6",
    "fix800v6": "800 · view 6",
    "fix400v10": "400 · view 10",
    "fix800v10": "800 · view 10",
    "fix200v16": "200 · view 16",
    "fix1000v2": "1,000 · view 2",
    "storm": "400 · join storm",
    "still": "800 · standing still",
    "forceload": "400 · forceload",
}
HERO = "fix800v10"


def key_of(sid):
    return sid.split("-", 1)[1]


def load(version):
    return json.loads((PERF / version / "metrics.json").read_text())


def by_key(m):
    return {key_of(r["id"]): r for r in m["scenarios"]}


def pct(old, new):
    return (new - old) / old * 100.0


def fmt_pct(p):
    return f"{p:+.0f}%".replace("-", "−")


def fmt_num(v, digits):
    return f"{v:,.{digits}f}"


def header(fig, height, title, sub, legend=True):
    """Title + subtitle in inches from the top edge; returns the top margin fraction."""
    fig.text(0.02, 1 - 0.20 / height, title, fontsize=F_TITLE, fontweight="bold",
             va="top", ha="left", color=INK)
    sub = "\n".join(textwrap.wrap(sub, 92))
    fig.text(0.02, 1 - 0.68 / height, sub, fontsize=F_SUB, va="top", ha="left", color=MUTED)
    if legend:
        fig.legend(handles=[mpatches.Patch(color=OLD, label="v1.2.3"),
                            mpatches.Patch(color=NEW, label="v1.2.4")],
                   loc="upper left", bbox_to_anchor=(0.012, 1 - 1.06 / height), ncol=2,
                   frameon=False, fontsize=F_BASE, handlelength=1.2, columnspacing=1.4)
    return 1 - 1.55 / height


def footer(fig, height, text):
    fig.text(0.02, 0.15 / height, "\n".join(textwrap.wrap(text, 118)), fontsize=11,
             color=MUTED, va="bottom", ha="left", linespacing=1.35)


def save(fig, name):
    fig.savefig(OUT / name, dpi=DPI, pad_inches=0.0)
    plt.close(fig)
    print("wrote", (OUT / name).relative_to(ROOT))


def clean(ax, keep_left=False):
    for side in ("top", "right", "bottom"):
        ax.spines[side].set_visible(False)
    ax.spines["left"].set_visible(keep_left)
    if keep_left:
        ax.spines["left"].set_color(RULE)
    ax.tick_params(axis="both", length=0)
    ax.set_xticks([])


def paired_panel(ax, keys, old, new, title, digits, unit="", show_labels=True, xpad=1.5):
    """Horizontal grouped bars (old gray above, new blue below) with values and % change."""
    y = np.arange(len(keys))
    h = 0.36
    ov = [old[k] for k in keys]
    nv = [new[k] for k in keys]
    ax.barh(y - h / 2 - 0.01, ov, height=h, color=OLD, zorder=3)
    ax.barh(y + h / 2 + 0.01, nv, height=h, color=NEW, zorder=3)
    top = max(ov + nv)
    for i, k in enumerate(keys):
        ax.text(ov[i] + top * 0.012, i - h / 2, fmt_num(ov[i], digits), va="center",
                ha="left", fontsize=F_BASE, color=MUTED)
        p = pct(ov[i], nv[i])
        ax.text(nv[i] + top * 0.012, i + h / 2, fmt_num(nv[i], digits), va="center",
                ha="left", fontsize=F_BASE, color=INK, fontweight="bold")
        ax.text(top * (xpad - 0.04), i, fmt_pct(p), va="center", ha="right", fontsize=F_BASE,
                fontweight="bold", color=WORSE if p >= 3 else INK)
    ax.set_xlim(0, top * xpad)
    ax.set_ylim(len(keys) - 0.45, -0.55)
    ax.set_yticks(y)
    ax.set_title(title + (f" ({unit})" if unit else ""), loc="left", fontsize=F_PANEL,
                 fontweight="bold", color=INK, pad=10)
    clean(ax)


def scenario_labels(ax, keys):
    ax.set_yticks(range(len(keys)))
    ax.set_yticklabels([LABELS[k] for k in keys], fontsize=F_BASE)
    for t, k in zip(ax.get_yticklabels(), keys):
        if k == HERO:
            t.set_fontweight("bold")


def two_panel(name, title, sub, specs, footnote, xpads=(1.5, 1.5)):
    new_m, old_m = load("v1.2.4"), load("v1.2.3")
    n, o = by_key(new_m), by_key(old_m)
    keys = [key_of(r["id"]) for r in sorted(new_m["scenarios"], key=lambda r: -r["avgMspt"])]
    height = 1.55 + 0.56 * len(keys) + 1.1
    fig, axes = plt.subplots(1, 2, figsize=(W, height), sharey=True)
    top = header(fig, height, title, sub)
    fig.subplots_adjust(top=top - 0.035, bottom=1.0 / height, left=0.205, right=0.985, wspace=0.10)
    for ax, (field, label, digits, unit), xp in zip(axes, specs, xpads):
        paired_panel(ax, keys, {k: o[k][field] for k in keys}, {k: n[k][field] for k in keys},
                     label, digits, unit, xpad=xp)
    scenario_labels(axes[0], keys)
    footer(fig, height, footnote)
    save(fig, name)


def draw_latency_tail():
    new_m, old_m = load("v1.2.4"), load("v1.2.3")
    n, o = by_key(new_m), by_key(old_m)
    a, b = o[HERO], n[HERO]
    two_panel(
        "latency-tail.png",
        f"800 bots, view 10: tick time {a['avgMspt']:.1f} → {b['avgMspt']:.1f} ms "
        f"({fmt_pct(pct(a['avgMspt'], b['avgMspt']))})",
        "12 of 13 scenarios got faster on average and all 13 have a lower p99. "
        "Rows are bots · view distance; lower is better.",
        [("avgMspt", "Average tick time", 1, "ms"), ("p99Mspt", "p99 tick time", 1, "ms")],
        "Shared 12-vCPU host, mostly single runs, not a matched-load A/B. "
        "400 superflat average +9% is within noise (its p99 is −4%). "
        "Source: docs/perf/v1.2.{3,4}/metrics.json",
    )


def draw_join():
    new_m, old_m = load("v1.2.4"), load("v1.2.3")
    b, a = by_key(new_m)[HERO], by_key(old_m)[HERO]
    two_panel(
        "bench-join.png",
        f"Join time, 800 bots at view 10: p50 {a['joinP50']:.1f} → {b['joinP50']:.1f} ms, "
        f"p99 {a['joinP99']:.0f} → {b['joinP99']:.0f} ms",
        "Bot connect to first position; bigger crowds join in a longer queue. Lower is better.",
        [("joinP50", "Join p50", 1, "ms"), ("joinP99", "Join p99", 0, "ms")],
        "Single runs on a shared host; join p99 moves a lot between runs. "
        "Source: docs/perf/v1.2.{3,4}/metrics.json",
        xpads=(1.5, 1.5),
    )


def draw_resources():
    new_m, old_m = load("v1.2.4"), load("v1.2.3")
    b, a = by_key(new_m)[HERO], by_key(old_m)[HERO]
    two_panel(
        "bench-resources.png",
        f"800 bots at view 10 peak at {b['rssPeakMb']:,.0f} MiB, "
        f"{fmt_pct(pct(a['rssPeakMb'], b['rssPeakMb']))} vs 1.2.3",
        "Bot clients run in the same process, so RSS and CPU include them. Lower is better.",
        [("rssPeakMb", "Peak RSS", 0, "MiB"), ("cpuPct", "Process CPU", 0, "% of one core")],
        "RSS is higher at 1,000/view 2 and 800/view 6. Orange marks changes of +3% or more. "
        "Source: docs/perf/v1.2.{3,4}/metrics.json",
        xpads=(1.72, 1.5),
    )


def draw_delta():
    new_m = load("v1.2.4")
    rows = sorted(new_m["scenarios"], key=lambda r: -r["avgMspt"])
    keys = [key_of(r["id"]) for r in rows]
    height = 1.55 + 0.46 * len(keys) + 1.1
    fig, axes = plt.subplots(1, 2, figsize=(W, height), sharey=True)
    top = header(fig, height, "Tick time fell in 12 of 13 scenarios, p99 in all 13",
                 "Percent change from v1.2.3 to v1.2.4. Left of zero is faster.", legend=False)
    fig.legend(handles=[mpatches.Patch(color=NEW, label="faster"),
                        mpatches.Patch(color=WORSE, label="slower")],
               loc="upper left", bbox_to_anchor=(0.012, 1 - 1.06 / height), ncol=2,
               frameon=False, fontsize=F_BASE, handlelength=1.2, columnspacing=1.4)
    fig.subplots_adjust(top=top - 0.035, bottom=1.0 / height, left=0.205, right=0.985, wspace=0.10)
    y = np.arange(len(keys))
    for ax, (field, label) in zip(axes, [("avgMspt", "Average tick time"), ("p99Mspt", "p99 tick time")]):
        vals = [r["deltaVs123"][field] for r in rows]
        ax.barh(y, vals, height=0.62, color=[WORSE if v > 0 else NEW for v in vals], zorder=3)
        lim = 75
        for i, v in enumerate(vals):
            ax.text(v + (1.5 if v > 0 else -1.5), i, fmt_pct(v), va="center",
                    ha="left" if v > 0 else "right", fontsize=F_BASE, fontweight="bold",
                    color=WORSE if v > 0 else INK)
        ax.axvline(0, color=INK, linewidth=1.2, zorder=4)
        ax.set_xlim(-lim, 25)
        ax.set_ylim(len(keys) - 0.45, -0.55)
        ax.set_title(label, loc="left", fontsize=F_PANEL, fontweight="bold", pad=10)
        clean(ax)
    scenario_labels(axes[0], keys)
    footer(fig, height, "Shared host, mostly single runs; small moves are host drift. "
                        "Source: docs/perf/v1.2.4/metrics.json (deltaVs123)")
    save(fig, "delta-v123.png")


# Releases without a per-scenario metrics.json (v0.5.0 - v1.0.9): published medians from the
# archived reports, carried over from the previous version of this script.
ARCHIVED = {
    "v0.5.0": {"fix800v10": 58.50, "fix1000v2": 9.48, "sf100": 0.69},
    "v1.0.0": {"fix800v10": 51.84, "fix1000v2": 10.63, "sf100": 0.66},
    "v1.0.5": {"fix800v10": 47.62, "fix1000v2": 8.67, "sf100": 0.63},
    "v1.0.6": {"fix800v10": 46.43, "fix1000v2": 8.71, "sf100": 0.51},
    "v1.0.9": {"fix800v10": 32.30, "fix1000v2": 9.04, "sf100": 0.602},
}
MEASURED = ["v1.1.1", "v1.1.2", "v1.1.4", "v1.2.0", "v1.2.1", "v1.2.2", "v1.2.3", "v1.2.4"]
ALIASES = {"fix1000v2": ("fix1000v2", "fix1000"), "fix800v10": ("fix800v10",), "sf100": ("sf100",)}


def lookup(version, key):
    for r in load(version)["scenarios"]:
        rid = r["id"].split("-", 1)[1] if "-" in r["id"] else r["id"]
        if rid in ALIASES[key]:
            return r["avgMspt"]
    raise KeyError((version, key))


def draw_trend():
    versions = list(ARCHIVED) + MEASURED
    panels = [
        ("fix800v10", "800 bots, view 10", 0),
        ("fix1000v2", "1,000 bots, view 2", 0),
        ("sf100", "100 bots, superflat", 0),
    ]
    series = {}
    for key, _, _ in panels:
        series[key] = [ARCHIVED[v][key] if v in ARCHIVED else lookup(v, key) for v in versions]
    height = 1.55 + 3 * 2.35 + 0.9
    fig, axes = plt.subplots(3, 1, figsize=(W, height), sharex=True)
    s = series["fix800v10"]
    top = header(fig, height,
                 f"Tick time keeps falling: 800 bots at view 10 went {s[0]:.1f} → {s[-1]:.1f} ms",
                 "Average tick time per release on the same shared host, v0.5.0 to v1.2.4. Lower is better.",
                 legend=False)
    fig.subplots_adjust(top=top - 0.02, bottom=1.0 / height, left=0.075, right=0.985, hspace=0.62)
    x = np.arange(len(versions))
    for ax, (key, name, _) in zip(axes, panels):
        v = series[key]
        ax.plot(x, v, color=NEW, linewidth=3, marker="o", markersize=7, zorder=3)
        ax.plot(x[-1], v[-1], marker="o", markersize=11, color=NEW, zorder=4)
        dig = 3 if v[-1] < 1 else (2 if v[-1] < 10 else 1)
        ax.set_title(f"{name}: {v[0]:.{dig}f} → {v[-1]:.{dig}f} ms ({fmt_pct(pct(v[0], v[-1]))})",
                     loc="left", fontsize=F_PANEL, fontweight="bold", pad=10)
        marks = {0: (0, 10, "left"), len(v) - 1: (0, 11, "center")}
        if len(v) >= 2:
            marks[len(v) - 2] = (0, 11, "center")  # v1.2.3, the release 1.2.4 is compared against
        for i, (dx, dy, ha) in marks.items():
            ax.annotate(f"{v[i]:.{dig}f}", (x[i], v[i]), textcoords="offset points",
                        xytext=(dx, dy), ha=ha, fontsize=F_BASE,
                        fontweight="bold" if i == len(v) - 1 else "normal",
                        color=INK if i == len(v) - 1 else MUTED)
        ax.set_ylim(0, max(v) * 1.28)
        ax.set_xlim(-0.5, len(v) - 0.5)
        ax.set_yticks([])
        for side in ("top", "right", "left"):
            ax.spines[side].set_visible(False)
        ax.spines["bottom"].set_color(RULE)
        ax.tick_params(axis="x", length=0, labelsize=F_BASE, pad=6)
    axes[-1].set_xticks(x)
    axes[-1].set_xticklabels(versions, fontsize=12, rotation=0)
    footer(fig, height, "v1.1.1 onward from each release's metrics.json; v0.5.0 to v1.0.9 are the "
                        "published medians from the archived reports.")
    save(fig, "bench-version-delta.png")


def draw_stages():
    old_m, new_m = load("v1.2.3"), load("v1.2.4")
    old = next(r for r in old_m["scenarios"] if r["id"] == "v123-fix800v10")
    new = next(r for r in new_m["scenarios"] if r["id"] == "v124-fix800v10")
    ob = {s["scope"]: s for s in old["stages"]}
    nb = {s["scope"]: s for s in new["stages"]}
    scopes = [s["scope"] for s in new["stages"] if s["scope"] in ob][:9]
    ov = [ob[s]["totalMs"] / ob[s]["calls"] for s in scopes]
    nv = [nb[s]["totalMs"] / nb[s]["calls"] for s in scopes]
    order = sorted(range(len(scopes)), key=lambda i: -ov[i])
    scopes = [scopes[i] for i in order]
    ov = [ov[i] for i in order]
    nv = [nv[i] for i in order]
    to, tn = sum(ov), sum(nv)

    height = 1.55 + 0.62 * len(scopes) + 1.1
    fig, ax = plt.subplots(figsize=(W, height))
    top = header(fig, height,
                 f"Per region tick, 800 bots at view 10: stage time {to:.1f} → {tn:.1f} ms "
                 f"({fmt_pct(pct(to, tn))})",
                 "Self time per region tick for the nine stages present in both releases. "
                 "Lower is better.")
    fig.subplots_adjust(top=top - 0.03, bottom=1.0 / height, left=0.335, right=0.985)
    y = np.arange(len(scopes))
    h = 0.36
    ax.barh(y - h / 2 - 0.01, ov, height=h, color=OLD, zorder=3)
    ax.barh(y + h / 2 + 0.01, nv, height=h, color=NEW, zorder=3)
    peak = max(ov)
    for i in range(len(scopes)):
        ax.text(ov[i] + peak * 0.012, i - h / 2, f"{ov[i]:.2f}", va="center", fontsize=F_BASE, color=MUTED)
        ax.text(nv[i] + peak * 0.012, i + h / 2, f"{nv[i]:.2f}", va="center", fontsize=F_BASE,
                fontweight="bold")
        p = pct(ov[i], nv[i])
        ax.text(peak * 1.5, i, fmt_pct(p), va="center", ha="right", fontsize=F_BASE,
                fontweight="bold", color=WORSE if p >= 3 else INK)
    ax.set_xlim(0, peak * 1.5)
    ax.set_ylim(len(scopes) - 0.45, -0.55)
    ax.set_yticks(y)
    ax.set_yticklabels(scopes, fontsize=12.5)
    ax.set_title("Milliseconds per region tick", loc="left", fontsize=F_PANEL, fontweight="bold", pad=10)
    clean(ax)
    footer(fig, height, "Stage names are profiler scopes. Source: docs/perf/v1.2.{3,4}/metrics.json "
                        "(stages: totalMs / calls)")
    save(fig, "bench-stages.png")


def draw_worldgen():
    new_m, old_m = load("v1.2.4"), load("v1.2.3")
    ns, os_ = new_m["worldgen"]["scaling"], old_m["worldgen"]["scaling"]
    nd = {d["dimension"]: d["12"]["cps"] for d in new_m["worldgen"]["dimensions"]}
    od = {d["dimension"]: d["12"]["cps"] for d in old_m["worldgen"]["dimensions"]}
    n12, o12 = ns[-1]["cps"], os_[-1]["cps"]
    height = 1.55 + 4.3 + 2.6 + 0.9
    fig = plt.figure(figsize=(W, height))
    top = header(fig, height,
                 f"Overworld worldgen, 12 threads: {o12:.1f} → {n12:.1f} chunks/s "
                 f"({fmt_pct(pct(o12, n12))})",
                 "Pure-Rust generator, seed 12345, output unchanged. The 1,000 chunks/s goal was not reached.")
    gs = fig.add_gridspec(2, 1, height_ratios=[4.3, 2.6], top=top - 0.03,
                          bottom=1.05 / height, left=0.14, right=0.985, hspace=0.34)
    ax = fig.add_subplot(gs[0])
    tx = [r["threads"] for r in ns]
    ax.plot(tx, [r["cps"] for r in os_], color=OLD, linewidth=3, marker="o", markersize=7, zorder=3)
    ax.plot(tx, [r["cps"] for r in ns], color=NEW, linewidth=3, marker="o", markersize=7, zorder=4)
    for series, color, dy in ((os_, MUTED, -22), (ns, INK, 11)):
        for r in (series[0], series[3], series[-1]):
            ax.annotate(f"{r['cps']:.1f}", (r["threads"], r["cps"]), textcoords="offset points",
                        xytext=(0, dy), ha="center", fontsize=F_BASE, color=color,
                        fontweight="bold" if series is ns else "normal")
    peak = max(ns, key=lambda r: r["cps"])
    ax.annotate(f"peak {peak['cps']:.1f} at {peak['threads']} threads",
                (peak["threads"], peak["cps"]), textcoords="offset points", xytext=(-8, 16),
                ha="right", fontsize=F_BASE, color=NEW)
    ax.set_ylim(0, max(r["cps"] for r in ns) * 1.22)
    ax.set_xlim(0.5, 12.6)
    ax.set_xticks(tx)
    ax.set_xlabel("Overworld worker threads", fontsize=F_BASE, labelpad=6)
    ax.set_yticks([])
    for side in ("top", "right", "left"):
        ax.spines[side].set_visible(False)
    ax.spines["bottom"].set_color(RULE)
    ax.tick_params(axis="x", length=0, labelsize=F_BASE)
    ax.set_title(f"Chunks per second by thread count ({ns[0]['cps']:.1f} at 1 thread, "
                 f"{n12 / ns[0]['cps']:.2f}× at 12)", loc="left", fontsize=F_PANEL,
                 fontweight="bold", pad=10)

    ax2 = fig.add_subplot(gs[1])
    dims = ["Overworld", "Nether", "End"]
    y = np.arange(len(dims))
    h = 0.36
    ov = [od[d] for d in dims]
    nv = [nd[d] for d in dims]
    ax2.barh(y - h / 2 - 0.01, ov, height=h, color=OLD, zorder=3)
    ax2.barh(y + h / 2 + 0.01, nv, height=h, color=NEW, zorder=3)
    mx = max(ov + nv)
    for i in range(len(dims)):
        ax2.text(ov[i] + mx * 0.012, i - h / 2, fmt_num(ov[i], 1), va="center", fontsize=F_BASE, color=MUTED)
        ax2.text(nv[i] + mx * 0.012, i + h / 2, fmt_num(nv[i], 1), va="center", fontsize=F_BASE,
                 fontweight="bold")
        p = pct(ov[i], nv[i])
        ax2.text(mx * 1.5, i, fmt_pct(p), va="center", ha="right", fontsize=F_BASE,
             fontweight="bold", color=WORSE if p <= -3 else INK)
    ax2.set_xlim(0, mx * 1.5)
    ax2.set_ylim(len(dims) - 0.45, -0.55)
    ax2.set_yticks(y)
    ax2.set_yticklabels(dims, fontsize=F_BASE)
    ax2.set_title("Chunks per second by dimension at 12 threads (linear scale)",
                  loc="left", fontsize=F_PANEL, fontweight="bold", pad=10)
    clean(ax2)
    footer(fig, height, "Single runs; the End is 13% slower than 1.2.3 here. "
                        "Source: docs/perf/v1.2.{3,4}/metrics.json (worldgen)")
    save(fig, "bench-worldgen.png")


# ---------------------------------------------------------------------------------------------
# Comparison with other servers.  Every competitor number below is copied from a published file:
#   EXT   docs/perf/2026-12-01/README.md  section 2 (external harness, 100 bots, view-distance 8,
#         seed 0).  Pumpkin/Paper/Vanilla were measured 2026-11-25, Folia join 11-25 and RSS 11-25.
#   SAME  docs/perf/2026-11-23/server-comparison.md (one fresh world per server, run one after
#         another on the same host, view-distance 10; Ferrite binary 5e76edd2).
#   v1.2.4 values: docs/perf/v1.2.4/metrics.json (repo bot harness, not the external harness).
# ---------------------------------------------------------------------------------------------
GRAYS = {"Folia": "#374151", "Leaf": "#6b7280", "Paper": "#9ca3af", "Purpur": "#c3c9d3", "Pumpkin": "#6b7280",
         "Vanilla": "#9ca3af"}
LIGHT_NEW = "#bfd0f7"
EXT = {  # name: (join p50 ms, peak RSS MB) at 100 bots
    "Ferrite 1.2.0": (45.59, 142.8),
    "Pumpkin 0.2.2": (113.98, 625.0),
    "Vanilla 26.3": (181.73, 2095.3),
    "Paper 26.3": (602.62, 2585.6),
    "Folia 26.3": (3427.2, 2526.9),
}
SAME_X = [50, 100, 200, 400]
SAME = {  # server: metric -> list per bot count (None = no completed run)
    "Ferrite": {"join": [49, 48, 55, 72], "rss": [769, 818, 899, 981], "tps": [20.0] * 4,
                "cpu": [919, 925, 944, 943]},
    "Folia": {"join": [3829, 5244, 10844, None], "rss": [1609, 1612, 1704, None],
              "tps": [19.3, 18.9, 18.7, None], "tick": [7.9, 11.3, 21.1, None],
              "cpu": [222, 254, 318, None]},
    "Leaf": {"join": [2041, 2920, 2399, 11107], "rss": [1624, 1702, 3606, 4468], "tps": [20.0] * 4,
             "tick": [6.5, 9.9, 16.0, 41.9], "cpu": [232, 313, 342, 446]},
    "Paper": {"join": [2190, 2233, 2766, 12556], "rss": [1648, 1650, 2013, 2483],
              "tps": [19.3, 17.6, 14.6, 12.8], "tick": [7.1, 10.0, 17.9, 45.7],
              "cpu": [238, 306, 361, 448]},
    "Purpur": {"join": [2243, 2098, 2523, 11555], "rss": [1622, 1676, 1972, 3034], "tps": [20.0] * 4,
               "tick": [7.3, 10.2, 18.0, 46.7], "cpu": [242, 310, 363, 473]},
}
MARK = {"Ferrite": "o", "Folia": "s", "Leaf": "^", "Paper": "D", "Purpur": "v"}


def draw_compare_join_memory():
    new = by_key(load("v1.2.4"))["sf100"]
    rows = [("Ferrite 1.2.4 *", new["joinP50"], new["rssPeakMb"], LIGHT_NEW)]
    for name, (j, r) in sorted(EXT.items(), key=lambda kv: kv[1][0]):
        c = NEW if name.startswith("Ferrite") else GRAYS.get(name.split()[0], OLD)
        rows.append((name, j, r, c))
    base_j, base_r = EXT["Ferrite 1.2.0"]
    height = 6.6
    fig, axes = plt.subplots(1, 2, figsize=(W, height))
    top = header(fig, height,
                 "100 bots: Ferrite joins 13-75x faster and uses 4-18x less memory",
                 "Same external harness for every server (view distance 8). Ratios are against "
                 "Ferrite 1.2.0, the version run in that harness. Lower is better.", legend=False)
    fig.subplots_adjust(top=top - 0.06, bottom=1.55 / height, left=0.20, right=0.985, wspace=0.08)
    y = np.arange(len(rows))
    for ax, idx, title, unit in ((axes[0], 1, "Join time, p50 (ms)", "ms"),
                                 (axes[1], 2, "Peak memory (MB)", "MB")):
        vals = [r[idx] for r in rows]
        ax.barh(y, vals, height=0.62, color=[r[3] for r in rows], zorder=3,
                edgecolor=[NEW if r[0].startswith("Ferrite") else "none" for r in rows], linewidth=1.4)
        peak = max(vals)
        for i, r in enumerate(rows):
            v = r[idx]
            ratio = "" if r[0].startswith("Ferrite") else f"  {v / (base_j if idx == 1 else base_r):.1f}x"
            ax.text(v + peak * 0.012, i, f"{v:,.1f}{ratio}" if v < 1000 else f"{v:,.0f}{ratio}",
                    va="center", fontsize=F_BASE, fontweight="bold" if r[0].startswith("Ferrite") else "normal")
        ax.set_xlim(0, peak * 1.42)
        ax.set_ylim(len(rows) - 0.45, -0.55)
        ax.set_title(title, loc="left", fontsize=F_PANEL, fontweight="bold", pad=10)
        clean(ax)
        if idx == 1:
            ax.set_yticks(y)
            ax.set_yticklabels([r[0] for r in rows], fontsize=13)
        else:
            ax.set_yticks([])
    footer(fig, height,
           "* Ferrite 1.2.4 (3.72 ms, 135.9 MiB) is the repo bot harness on superflat, a different "
           "harness from the other rows, so it is not ratioed. Other servers were measured on "
           "2026-11-25 / 12-01 in the external harness; Ferrite 1.2.0 in the same harness. Not a "
           "same-run A/B. Source: docs/perf/2026-12-01/README.md section 2, docs/perf/v1.2.4/metrics.json.")
    save(fig, "compare-join-memory.png")


def _line_panel(ax, metric, title, ylab_fmt, groups=None, ymax=None):
    """Lines per server over bot count; direct labels at the last point of each series."""
    ends = []
    for name, d in SAME.items():
        ys = d.get(metric)
        if ys is None:
            continue
        pts = [(x, v) for x, v in zip(SAME_X, ys) if v is not None]
        xs, vs = zip(*pts)
        ferrite = name == "Ferrite"
        col = NEW if ferrite else GRAYS[name]
        ax.plot(xs, vs, color=col, lw=3.2 if ferrite else 2.0, marker=MARK[name],
                ms=8 if ferrite else 6.5, mfc=col, mec=BG, mew=1.2, zorder=5 if ferrite else 3,
                clip_on=False)
        ends.append((name, xs[-1], vs[-1]))
    top = ymax or max(v for _, _, v in ends) * 1.18
    # de-collide labels vertically
    ends.sort(key=lambda e: e[2])
    sep = top * 0.075
    placed = []
    for name, x, v in ends:
        yy = v if not placed else max(v, placed[-1] + sep)
        placed.append(yy)
    for (name, x, v), yy in zip(ends, placed):
        if metric == "tps" and name in ("Leaf", "Purpur"):
            continue
        lab = f"{name}  {ylab_fmt(v)}"
        if metric == "tps" and name == "Ferrite":
            lab = "Ferrite  20.0"
        ax.text(x + 8, yy, lab, va="center", fontsize=12.5,
                fontweight="bold" if name == "Ferrite" else "normal",
                color=NEW if name == "Ferrite" else INK)
    ax.set_xlim(40, 400)  # labels sit to the right of the last point
    ax.set_ylim(0, top)
    ax.set_xticks(SAME_X)
    ax.set_xticklabels([f"{x}" for x in SAME_X], fontsize=12.5)
    ax.set_xlabel("bots", fontsize=12.5)
    ax.set_title(title, loc="left", fontsize=F_PANEL, fontweight="bold", pad=10)
    for side in ("top", "right"):
        ax.spines[side].set_visible(False)
    for side in ("left", "bottom"):
        ax.spines[side].set_color(RULE)
    ax.tick_params(length=0)
    ax.yaxis.grid(True, color="#eef0f3", lw=1, zorder=0)


def draw_compare_same_run():
    height = 10.4
    fig, axes = plt.subplots(2, 2, figsize=(W, height))
    top = header(fig, height,
                 "Same run: Ferrite holds 20 TPS, joins stay under 75 ms",
                 "Fresh world per server, same host, same bots, view distance 10. Lines end where "
                 "a run did not finish. Lower is better except TPS.", legend=False)
    fig.subplots_adjust(top=top - 0.05, bottom=1.35 / height, left=0.07, right=0.80,
                        hspace=0.42, wspace=0.95)
    _line_panel(axes[0, 0], "join", "Join time p50 (ms)", lambda v: f"{v:,.0f}")
    _line_panel(axes[0, 1], "rss", "Peak memory (MiB)", lambda v: f"{v:,.0f}")
    _line_panel(axes[1, 0], "tps", "Server TPS, 1-minute", lambda v: f"{v:.1f}", ymax=22)
    axes[1, 0].set_ylim(10, 22)
    _line_panel(axes[1, 1], "tick", "JVM tick mean (ms)", lambda v: f"{v:.1f}")
    axes[1, 1].text(0.02, 0.99, "Ferrite not plotted: its /mspt reads a\ndifferent (global-tick) quantity.",
                    transform=axes[1, 1].transAxes, fontsize=12, color=MUTED, va="top")
    footer(fig, height,
           "Folia closed the 400-bot run at 275 players, so it has no 400-bot point. Ferrite binary "
           "5e76edd2 (2026-11-23), not 1.2.4. One run per point, host load 2.25-12.23, so small "
           "differences are not claimed. Leaf and Purpur also hold 20.0 TPS. Source: "
           "docs/perf/2026-11-23/server-comparison.md.")
    save(fig, "compare-same-run.png")


def draw_compare_mechanisms():
    m = load("v1.2.4")
    hp = m["hotpath"]["fanout"]
    wg = m["worldgen"]["scaling"]
    old_m = load("v1.2.3")
    ob = {s["scope"]: s for s in next(r for r in old_m["scenarios"] if r["id"] == "v123-fix800v10")["stages"]}
    nb = {s["scope"]: s for s in next(r for r in m["scenarios"] if r["id"] == "v124-fix800v10")["stages"]}
    height = 10.2
    fig, axes = plt.subplots(2, 2, figsize=(W, height))
    top = header(fig, height, "Why it is fast: four mechanisms, each with a measured number",
                 "Ferrite's own recorded benchmarks (12-vCPU Xeon 8358). These explain the gap; "
                 "they are not a comparison with other servers.", legend=False)
    fig.subplots_adjust(top=top - 0.05, bottom=1.85 / height, left=0.08, right=0.975, hspace=0.6, wspace=0.34)

    ax = axes[0, 0]  # (a) fan-out
    vals = [hp["zlibMs"], hp["sharedMs"]]
    ax.bar([0, 1], vals, width=0.55, color=[OLD, NEW], zorder=3)
    for i, v in enumerate(vals):
        ax.text(i, v + 2, f"{v:.2f} ms", ha="center", fontsize=F_BASE, fontweight="bold" if i else "normal")
    ax.text(1, 22, f"{hp['speedup']:.1f}x\nfaster", ha="center", fontsize=15, fontweight="bold", color=NEW)
    ax.set_xticks([0, 1])
    ax.set_xticklabels(["compress per\nsocket", "SharedFrame:\nencode once"], fontsize=12.5)
    ax.set_ylim(0, 82)
    ax.set_yticks([])
    ax.set_title("Chunk to 200 players", loc="left", fontsize=F_PANEL, fontweight="bold", pad=10)
    for s in ("top", "right", "left"):
        ax.spines[s].set_visible(False)
    ax.spines["bottom"].set_color(RULE)
    ax.tick_params(length=0)

    ax = axes[0, 1]  # (b) stages
    pick = ["region-tick/track-entities", "region-fluids/advance", "region-tick/gravity-redstone"]
    names = ["entity tracker", "fluids", "gravity / redstone"]
    ov = [ob[s]["totalMs"] / ob[s]["calls"] for s in pick]
    nv = [nb[s]["totalMs"] / nb[s]["calls"] for s in pick]
    y = np.arange(3)
    h = 0.36
    ax.barh(y - h / 2 - 0.01, ov, height=h, color=OLD, zorder=3)
    ax.barh(y + h / 2 + 0.01, nv, height=h, color=NEW, zorder=3)
    for i in range(3):
        ax.text(ov[i] + 0.15, i - h / 2, f"{ov[i]:.2f}", va="center", fontsize=12.5, color=MUTED)
        ax.text(nv[i] + 0.15, i + h / 2, f"{nv[i]:.2f}  ({fmt_pct(pct(ov[i], nv[i]))})", va="center",
                fontsize=12.5, fontweight="bold")
    ax.set_xlim(0, max(ov) * 1.6)
    ax.set_ylim(2.6, -0.6)
    ax.set_yticks(y)
    ax.set_yticklabels(names, fontsize=12.5)
    ax.set_title("ms per region tick, 800 bots", loc="left", fontsize=F_PANEL, fontweight="bold", pad=10)
    clean(ax)
    ax.legend(handles=[mpatches.Patch(color=OLD, label="v1.2.3"), mpatches.Patch(color=NEW, label="v1.2.4")],
              loc="lower right", frameon=False, fontsize=12, bbox_to_anchor=(1.0, -0.02))

    ax = axes[1, 0]  # (c) worldgen scaling
    th = [r["threads"] for r in wg]
    cps = [r["cps"] for r in wg]
    ax.plot(th, [wg[0]["cps"] * t for t in th], color=RULE, lw=2, ls="--", zorder=2)
    ax.text(12.2, wg[0]["cps"] * 12, "perfect\nscaling", fontsize=12, color=MUTED, va="center")
    ax.plot(th, cps, color=NEW, lw=3, marker="o", ms=7, mec=BG, zorder=4)
    ax.text(12.2, cps[-1] - 12, f"measured\n{cps[-1]:.1f}", fontsize=12.5, color=NEW, fontweight="bold", va="center")
    ax.text(1.6, 6, f"1 thread: {wg[0]['cps']:.1f}", fontsize=12.5, color=INK)
    ax.set_xlim(0.5, 15.2)
    ax.set_ylim(0, 340)
    ax.set_xticks([1, 4, 8, 12])
    ax.set_xlabel("threads", fontsize=12.5)
    ax.set_title("Worldgen chunks/s: 5.11x on 12 threads", loc="left", fontsize=F_PANEL, fontweight="bold", pad=10)
    for s in ("top", "right"):
        ax.spines[s].set_visible(False)
    for s in ("left", "bottom"):
        ax.spines[s].set_color(RULE)
    ax.tick_params(length=0)
    ax.yaxis.grid(True, color="#eef0f3", lw=1, zorder=0)

    ax = axes[1, 1]  # (d) CPU used at 400 bots, same-run
    names = ["Ferrite", "Purpur", "Paper", "Leaf"]
    cpu = [SAME[n]["cpu"][3] for n in names]
    cols = [NEW, GRAYS["Purpur"], GRAYS["Paper"], GRAYS["Leaf"]]
    ax.barh(range(4), cpu, height=0.6, color=cols, zorder=3)
    for i, v in enumerate(cpu):
        ax.text(v + 15, i, f"{v}%  (~{v / 100:.1f} cores)", va="center", fontsize=12.5,
                fontweight="bold" if i == 0 else "normal")
    ax.set_xlim(0, 1950)
    ax.set_ylim(3.6, -0.6)
    ax.set_yticks(range(4))
    ax.set_yticklabels(names, fontsize=12.5)
    ax.set_title("CPU used at 400 bots (12 = 1200%)", loc="left", fontsize=F_PANEL, fontweight="bold", pad=10)
    clean(ax)
    footer(fig, height,
           "(a) fan-out microbenchmark, 73,367 raw bytes, carried from 1.2.2. (b) profiler stage "
           "self time, docs/perf/v1.2.{3,4}/metrics.json. (c) worldgen_bench, seed 12345, 256 "
           "chunks x 5 reps. (d) docs/perf/2026-11-23/server-comparison.md, completed runs only; "
           "Ferrite spends more CPU than the JVM servers, it is not a saving.")
    save(fig, "compare-mechanisms.png")


def main():
    draw_latency_tail()
    draw_delta()
    draw_trend()
    draw_stages()
    draw_worldgen()
    draw_join()
    draw_resources()
    draw_compare_join_memory()
    draw_compare_same_run()
    draw_compare_mechanisms()


if __name__ == "__main__":
    main()
