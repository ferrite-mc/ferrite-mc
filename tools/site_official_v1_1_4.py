#!/usr/bin/env python3
"""Regenerate site/data/official.json from docs/perf/v1.1.4/metrics.json."""

from __future__ import annotations

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
METRICS = ROOT / "docs" / "perf" / "v1.1.4" / "metrics.json"
OUT = ROOT / "site" / "data" / "official.json"

LABELS = {
    "sf100": "100 superflat",
    "sf400": "400 superflat",
    "fix100": "100 fixture v2",
    "fix400v2": "400 fixture v2",
    "fix400v6": "400 fixture v6",
    "fix800v6": "800 fixture v6",
    "fix400v10": "400 fixture v10",
    "fix800v10": "800 fixture v10",
    "fix200v16": "200 fixture v16",
    "fix1000": "1,000 fixture v2",
    "storm": "400 1 ms join storm v2",
    "still": "800 still v6",
    "forceload": "400 forceload ×10 v6",
}


def main() -> None:
    m = json.loads(METRICS.read_text())
    rows = []
    for s in m["scenarios"]:
        suffix = s["id"].removeprefix("v114-")
        rows.append(
            {
                "id": s["id"],
                "createdAt": m["generatedAt"],
                "version": "1.1.4",
                "bots": s["bots"],
                "world": s["world"],
                "serverView": s["serverView"],
                "clientView": s["clientView"],
                "avgMspt": s["avgMspt"],
                "p99Mspt": s["p99Mspt"],
                "p99_9Mspt": s["p99_9Mspt"],
                "rssMb": s["rssMb"],
                "rssPeakMb": s["rssPeakMb"],
                "cpuPct": s["cpuPct"],
                "joinP50": s["joinP50"],
                "joinP99": s["joinP99"],
                "throughput": s["throughput"],
                "label": LABELS[suffix],
                "machine": "Official · Xeon 8358 12T",
                "note": "v1.1.4 full 13-scenario rerun; single run.",
                "integrity": "official",
            }
        )
    OUT.write_text(json.dumps(rows, indent=2, ensure_ascii=False) + "\n")
    print(f"wrote {OUT} ({len(rows)} records)")


if __name__ == "__main__":
    main()
