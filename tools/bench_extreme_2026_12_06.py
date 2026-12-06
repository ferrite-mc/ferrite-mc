#!/usr/bin/env python3
"""Render the 2026-12-06 extreme-load charts.

Parses the raw `bots` harness output in `docs/perf/2026-12-06-extreme/raw/`.
The server view distance is the radius the server streams; `client_view` is what
the bot reports and does not widen it.

    python tools/bench_extreme_2026_12_06.py
"""

import json
import re
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib import ticker

ROOT = Path(__file__).resolve().parent.parent
REPORT = ROOT / "docs" / "perf" / "2026-12-06-extreme"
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

SCENARIOS = {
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


def clean(ax):
    for side in ("top", "right"):
        ax.spines[side].set_visible(False)
    for side in ("left", "bottom"):
        ax.spines[side].set_color(RULE)
        ax.spines[side].set_linewidth(0.8)
    ax.tick_params(which="both", length=0, labelsize=7.2, colors=MUTED)


def title(fig, heading, sub):
    fig.text(0.012, 0.94, heading, fontsize=16, fontweight="bold", color=INK)
    fig.text(0.012, 0.895, sub, fontsize=7.9, color=MUTED)


def footer(fig, text):
    fig.text(0.012, 0.012, text, fontsize=6.3, color=FAINT)


def save(fig, name):
    path = REPORT / name
    fig.savefig(path, dpi=DPI, bbox_inches="tight", pad_inches=0.24)
    plt.close(fig)
    print(f"wrote {path.relative_to(ROOT)}")


def numbers(pattern, text, count=2):
    match = re.search(pattern, text)
    if not match:
        raise SystemExit(f"could not parse /{pattern}/")
    return [float(match.group(i + 1)) for i in range(count)]


def parse_run(path):
    text = path.read_text()
    work = re.search(
        r"workload: bots=(\d+), joined=(\d+)/(\d+), walked_to_deadline=(\d+)/(\d+), "
        r"host_cpus=(\d+), process_threads=(\d+), walk_s=(\d+), stagger_ms=(\d+), "
        r"server_view=(\d+), client_view=(\d+), still=(\w+), send_queue_mb=([\d.]+), "
        r"elapsed_s=([\d.]+)",
        text,
    )
    if not work:
        raise SystemExit(f"could not parse workload in {path.name}")
    join = numbers(
        r"join phase: region ticks=(\d+), p50=([\d.]+) ms, p90=([\d.]+) ms, "
        r"p99=([\d.]+) ms, max=([\d.]+) ms",
        text,
        5,
    )
    duration = numbers(r"join phase duration: ([\d.]+) s, ([\d.]+) joins/s", text)
    join_lat = numbers(
        r"bot join time: n=\d+, p50=([\d.]+) ms, p90=([\d.]+) ms, p99=([\d.]+) ms, "
        r"max=([\d.]+) ms",
        text,
        4,
    )
    mspt = numbers(
        r"mspt distribution: n=(\d+), p50=([\d.]+), p90=([\d.]+), p99=([\d.]+), max=([\d.]+)",
        text,
        5,
    )
    summary = numbers(
        r"avg_mspt=([\d.]+), p99_mspt=([\d.]+), rss_mb=([\d.]+), cpu_percent=([\d.]+), "
        r"samples=(\d+), cache_hit_rate=([\d.]+)%, encodes=(\d+), lookups=(\d+)",
        text,
        8,
    )
    forceload = re.findall(
        r"forceload (add 256 chunks|remove all): cycles=(\d+), mean=([\d.]+) ms, "
        r"p99=([\d.]+) ms, max=([\d.]+) ms",
        text,
    )
    return {
        "bots": int(work.group(1)),
        "joined": int(work.group(2)),
        "walked": int(work.group(4)),
        "walk_s": int(work.group(8)),
        "stagger_ms": int(work.group(9)),
        "server_view": int(work.group(10)),
        "client_view": int(work.group(11)),
        "still": work.group(12) == "true",
        "send_queue_mb": float(work.group(13)),
        "elapsed_s": float(work.group(14)),
        "join_phase": {
            "ticks": int(join[0]),
            "p50": join[1],
            "p90": join[2],
            "p99": join[3],
            "max": join[4],
        },
        "join_duration_s": duration[0],
        "join_rate": duration[1],
        "join_latency": {"p50": join_lat[0], "p90": join_lat[1], "p99": join_lat[2], "max": join_lat[3]},
        "mspt": {"n": int(mspt[0]), "p50": mspt[1], "p90": mspt[2], "p99": mspt[3], "max": mspt[4]},
        "avg_mspt": summary[0],
        "p99_mspt": summary[1],
        "rss_mb": summary[2],
        "cpu_percent": summary[3],
        "samples": int(summary[4]),
        "cache_hit_rate": summary[5],
        "encodes": int(summary[6]),
        "lookups": int(summary[7]),
        "forceload": [
            {"op": op, "cycles": int(cycles), "mean": float(mean), "p99": float(p99), "max": float(max_ms)}
            for op, cycles, mean, p99, max_ms in forceload
        ],
    }


# --------------------------------------------------------------------------- charts


def scaling_chart(runs):
    fig = plt.figure(figsize=(12.0, 4.1))
    title(
        fig,
        "1,000 bots, still under 10 ms average",
        "Fixture world, server view 2, 30 s walk, 5 ms join stagger. Client view 10 does not widen "
        "the server radius. Shared 12-vCPU host, sampled load 5.7–16.0.",
    )

    order = [
        runs["view2-100"],
        runs["view2-200"],
        runs["view2-400"],
        runs["view2-600"],
        runs["view2-800"],
        runs["view2-1000"],
    ]
    x = [r["bots"] for r in order]
    avg = [r["avg_mspt"] for r in order]
    p99 = [r["p99_mspt"] for r in order]

    ax = fig.add_axes([0.065, 0.18, 0.90, 0.60])
    clean(ax)
    ax.axhline(50, color=ACCENT, linewidth=1.0, linestyle=(0, (4, 4)), alpha=0.45, zorder=1)
    ax.text(1000, 51.5, "20 TPS budget · 50 ms", ha="right", fontsize=6.8, color=ACCENT)
    ax.plot(x, p99, color=FAINT, linewidth=1.4, linestyle=(0, (3, 3)), marker="o", ms=3.6,
            mfc="white", mew=1.2, zorder=3, label="p99")
    ax.plot(x, avg, color=ACCENT, linewidth=2.2, marker="o", ms=5.0, mfc="white", mew=1.6,
            zorder=4, label="average")
    for r in order:
        if r["bots"] in (100, 400, 800, 1000):
            ax.annotate(f"{r['avg_mspt']:.2f}", (r["bots"], r["avg_mspt"]), textcoords="offset points",
                        xytext=(0, 11), ha="center", fontsize=7.4, color=INK, fontweight="bold")
            ax.annotate(f"{r['p99_mspt']:.1f}", (r["bots"], r["p99_mspt"]), textcoords="offset points",
                        xytext=(0, -14), ha="center", fontsize=6.6, color=MUTED)
    ax.set_xscale("log")
    ax.set_xlim(85, 1150)
    ax.set_ylim(0, 60)
    ax.set_xticks(x, [f"{v:,}" for v in x])
    ax.xaxis.set_minor_formatter(ticker.NullFormatter())
    ax.set_yticks([0, 10, 20, 30, 40, 50, 60])
    ax.yaxis.set_major_formatter(ticker.FuncFormatter(lambda v, _: f"{v:g}"))
    ax.set_xlabel("bots", fontsize=7.2, labelpad=4)
    ax.set_ylabel("MSPT (ms)", fontsize=7.2, labelpad=4)
    ax.grid(axis="y", color=RULE, linewidth=0.7)
    ax.set_axisbelow(True)
    ax.legend(loc="upper left", frameon=False, fontsize=7, handlelength=1.8)
    ax.text(0.995, 0.93, "1,000/1,000 joined · peak RSS 1,046 MiB · 680% CPU",
            transform=ax.transAxes, ha="right", fontsize=7.2, color=MUTED)

    footer(
        fig,
        "Ferrite @ working tree · `bots` harness, in-process server · 30 s walk after the last join · "
        "cache hit 95.5–99.5% · raw logs in the extreme-load report",
    )
    save(fig, "extreme-scaling.png")


def views_chart(runs):
    fig = plt.figure(figsize=(12.0, 4.3))
    title(
        fig,
        "View distance is the cliff",
        "The server streams its own view radius, not the client's. 50 ms is the 20 TPS budget; "
        "bars run average → p99.",
    )

    keys = [
        "view2-400", "view6-400", "view10-400", "view16-200",
        "view2-800", "view6-800", "view10-800",
    ]
    labels = [
        "400 bots · view 2", "400 bots · view 6", "400 bots · view 10", "200 bots · view 16",
        "800 bots · view 2", "800 bots · view 6", "800 bots · view 10",
    ]
    rows = [runs[k] for k in keys]
    y = list(range(len(rows)))[::-1]

    ax = fig.add_axes([0.175, 0.19, 0.47, 0.60])
    clean(ax)
    ax.axvline(50, color=ACCENT, linewidth=1.0, linestyle=(0, (4, 4)), alpha=0.45, zorder=1)
    for yi, r in zip(y, rows):
        ax.plot([0, r["p99_mspt"]], [yi, yi], color=WASH, linewidth=9, solid_capstyle="round", zorder=1)
        ax.scatter(r["avg_mspt"], yi, s=48, color=ACCENT, zorder=3, edgecolor="white", linewidth=1.3)
        ax.text(r["p99_mspt"] + 2.2, yi, f"{r['avg_mspt']:.1f} / {r['p99_mspt']:.1f}",
                va="center", fontsize=6.8, color=INK, fontweight="bold")
    ax.set_yticks(y, labels)
    ax.tick_params(axis="y", labelsize=7.2, colors=INK)
    ax.set_xlim(0, 135)
    ax.set_ylim(-0.7, len(rows) - 0.3)
    ax.set_xticks([0, 25, 50, 75, 100, 125])
    ax.set_xlabel("MSPT (ms) · dot = average, bar = p99", fontsize=7.0, labelpad=4)
    ax.grid(axis="x", color=RULE, linewidth=0.7)
    ax.set_axisbelow(True)
    ax.spines["left"].set_visible(False)
    ax.text(51, len(rows) - 0.62, "budget", fontsize=6.4, color=ACCENT)

    ax = fig.add_axes([0.70, 0.19, 0.27, 0.60])
    clean(ax)
    queues = [runs["view6-800-queue2"], runs["view6-800"]]
    names = ["2 MiB queue", "16 MiB queue"]
    yy = [1, 0]
    for yi, r, name in zip(yy, queues, names):
        color = ACCENT if r["walked"] == r["bots"] else FAINT
        ax.barh(yi, r["walked"], height=0.42, color=color, zorder=2)
        ax.text(r["walked"] + 18, yi,
                f"{r['walked']:,} / {r['bots']:,} survived · {r['avg_mspt']:.2f} ms avg",
                va="center", fontsize=6.9, color=INK, fontweight="bold")
    ax.set_yticks(yy, [""] * len(yy))
    ax.set_ylim(-0.6, 1.55)
    ax.set_xlim(0, 1200)
    ax.set_xticks([0, 400, 800])
    ax.set_xlabel("clients that finished the walk", fontsize=7.0, labelpad=4)
    ax.grid(axis="x", color=RULE, linewidth=0.7)
    ax.set_axisbelow(True)
    ax.spines["left"].set_visible(False)
    ax.text(0, 1.14, "800 bots · view 6 · outbound budget", transform=ax.transAxes,
            fontsize=8.8, fontweight="bold", color=INK)
    ax.text(0, 1.05, "the 2 MiB default drops 592 clients; the tick looks cheaper because they left",
            transform=ax.transAxes, fontsize=6.3, color=FAINT)

    footer(
        fig,
        "Ferrite @ working tree · high-view runs raise the queue to 16–32 MiB to measure tick cost, "
        "not the slow-client policy · shared host, load 5.7–16.0",
    )
    save(fig, "extreme-views.png")


def joins_chart(runs):
    fig = plt.figure(figsize=(12.0, 3.9))
    title(
        fig,
        "Join storms",
        "800–1,000 clients arriving in 1–6 seconds, fixture world, server view 2. Every client joined "
        "and walked.",
    )

    order = [runs["view2-800"], runs["view2-800-storm1"], runs["view2-1000"]]
    names = ["800 bots · 5 ms", "800 bots · 1 ms", "1,000 bots · 5 ms"]

    ax = fig.add_axes([0.075, 0.20, 0.42, 0.58])
    clean(ax)
    yy = list(range(len(order)))[::-1]
    colors = [FAINT, ACCENT, FAINT]
    ax.barh(yy, [r["join_duration_s"] for r in order], height=0.42, color=colors, zorder=2)
    for yi, r in zip(yy, order):
        ax.text(r["join_duration_s"] + 0.08, yi,
                f"{r['join_duration_s']:.2f} s · {r['join_rate']:.0f} joins/s",
                va="center", fontsize=7.0, color=INK, fontweight="bold")
    ax.set_yticks(yy, names)
    ax.tick_params(axis="y", labelsize=7.2, colors=INK)
    ax.set_xlim(0, 8.6)
    ax.set_xticks([0, 2, 4, 6, 8])
    ax.set_xlabel("time until the last client joined (s)", fontsize=7.0, labelpad=4)
    ax.grid(axis="x", color=RULE, linewidth=0.7)
    ax.set_axisbelow(True)
    ax.spines["left"].set_visible(False)
    ax.set_title("Storm duration", loc="left", fontsize=8.8, fontweight="bold", color=INK, pad=14)

    ax = fig.add_axes([0.575, 0.20, 0.39, 0.58])
    clean(ax)
    for yi, r, name in zip(yy, order, names):
        lat = r["join_latency"]
        ax.plot([lat["p50"], lat["p99"]], [yi, yi], color=WASH, linewidth=7,
                solid_capstyle="round", zorder=1)
        ax.scatter(lat["p50"], yi, s=44, color=INK, zorder=3, edgecolor="white", linewidth=1.2)
        ax.text(lat["p99"] * 1.22, yi, f"p50 {lat['p50']:.1f} · p99 {lat['p99']:.0f}",
                va="center", fontsize=6.7, color=MUTED)
    ax.set_yticks(yy, [""] * len(yy))
    ax.set_xscale("log")
    ax.set_xlim(3, 3000)
    ax.set_ylim(-0.7, 2.7)
    ax.set_xticks([10, 100, 1000])
    ax.xaxis.set_major_formatter(ticker.FuncFormatter(lambda v, _: f"{v:g}"))
    ax.set_xlabel("per-client join latency (ms, log)", fontsize=7.0, labelpad=4)
    ax.grid(axis="x", color=RULE, linewidth=0.7)
    ax.set_axisbelow(True)
    ax.spines["left"].set_visible(False)
    ax.set_title("Join latency", loc="left", fontsize=8.8, fontweight="bold", color=INK, pad=14)

    footer(
        fig,
        "Ferrite @ working tree · `bots` harness · join phase ends when the last client arrives; "
        "clients read and start walking immediately · shared host, load 5.7–16.0",
    )
    save(fig, "extreme-joins.png")


def main():
    runs = {name: parse_run(RAW / file) for name, file in SCENARIOS.items()}
    metrics = {
        "note": "Server view is the streamed radius; client_view is the reported setting and does not widen it.",
        "runs": runs,
    }
    (REPORT / "metrics.json").write_text(json.dumps(metrics, indent=2) + "\n")
    print(f"wrote {(REPORT / 'metrics.json').relative_to(ROOT)}")
    scaling_chart(runs)
    views_chart(runs)
    joins_chart(runs)


if __name__ == "__main__":
    main()
