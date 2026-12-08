#!/usr/bin/env python3
"""Ferrite benchmark hub.

Serves the static landing site in `site/` and stores benchmark submissions from
`ferrite-bench`. Standard library only, so it runs anywhere Python 3.10+ does.

    python3 tools/bench_hub.py --site site --data .bench-hub/records.json --port 8787

Endpoints
---------
GET  /api/health          service and record counts
GET  /api/benchmarks      ranked records, optional `scenario=` and `limit=`
POST /api/benchmarks      submit one run (JSON)

Records are grouped by world, bot count and view distance; each group is ranked
by average MSPT. The official v1.1.1 runs in `site/data/official.json` are merged
in as read-only rows so a new submission has something to rank against.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import threading
import time
import uuid
from collections import defaultdict, deque
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlparse

MAX_RECORDS = 5_000
MAX_BODY_BYTES = 32 * 1024
MAX_LIMIT = 500
OFFICIAL_CREATED = "2026-12-08T00:00:00Z"
VERSION_RE = re.compile(r"^[0-9A-Za-z.+-]{1,32}$")
RUN_ID_RE = re.compile(r"^[0-9A-Za-z-]{8,64}$")
PROOF_RE = re.compile(r"^[0-9a-f]{64}$")
SCENARIO_RE = re.compile(r"^[a-z]+:\d{1,4}:\d{1,2}:\d{1,2}$")

STATIC_TYPES = {
    ".html": "text/html; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".js": "text/javascript; charset=utf-8",
    ".json": "application/json; charset=utf-8",
    ".svg": "image/svg+xml",
    ".png": "image/png",
    ".jpg": "image/jpeg",
    ".jpeg": "image/jpeg",
    ".webp": "image/webp",
    ".ico": "image/x-icon",
    ".txt": "text/plain; charset=utf-8",
    ".woff2": "font/woff2",
}


def utc_now() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def clean_text(value: object, limit: int) -> str:
    """Printable single-line text, bounded in length."""
    if not isinstance(value, str):
        return ""
    text = "".join(ch for ch in value if ch.isprintable() and ch not in "\r\n\t")
    return text.strip()[:limit]


def number(body: dict, key: str, low: float, high: float, *, digits: int = 3) -> float:
    value = body.get(key)
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise ValueError(f"{key} must be a number")
    value = float(value)
    if not (low <= value <= high):
        raise ValueError(f"{key} must be between {low} and {high}")
    return round(value, digits)


def integer(body: dict, key: str, low: int, high: int) -> int:
    value = body.get(key)
    if isinstance(value, bool) or not isinstance(value, int):
        raise ValueError(f"{key} must be an integer")
    if not (low <= value <= high):
        raise ValueError(f"{key} must be between {low} and {high}")
    return value


def scenario_key(record: dict) -> str:
    return f"{record['world']}:{record['bots']}:{record['serverView']}:{record['clientView']}"


def scenario_label(record: dict) -> str:
    world = "Superflat" if record["world"] == "superflat" else "Fixture"
    return (
        f"{record['bots']:,} {world} · view {record['serverView']}"
        f" (client {record['clientView']})"
    )


def proof_payload(record: dict) -> str:
    """Canonical string shared with the desktop app's SHA-256 receipt.

    This is tamper-evident, not a remote attestation: anyone who can run the
    open-source app can forge a receipt. It does stop casual edits of the local
    history JSON and arbitrary curl submissions from silently entering the
    ranked list; the API reports the integrity level it actually verified.
    """
    return "|".join(
        [
            record["version"],
            record["runId"],
            str(record["bots"]),
            record["world"],
            str(record["serverView"]),
            str(record["clientView"]),
            f"{record['avgMspt']:.3f}",
            f"{record['p99Mspt']:.3f}",
            f"{record['rssMb']:.1f}",
            f"{record['cpuPct']:.1f}",
            f"{record['joinP50']:.3f}",
            f"{record['joinP99']:.3f}",
            f"{record['throughput']:.2f}",
        ]
    )


def validate_submission(body: object) -> dict:
    if not isinstance(body, dict):
        raise ValueError("body must be a JSON object")

    world = body.get("world")
    if world not in ("superflat", "fixture"):
        raise ValueError("world must be 'superflat' or 'fixture'")

    version = clean_text(body.get("version"), 32)
    if not VERSION_RE.fullmatch(version):
        raise ValueError("version is missing or invalid")

    run_id = clean_text(body.get("runId"), 64) or uuid.uuid4().hex
    if not RUN_ID_RE.fullmatch(run_id):
        raise ValueError("runId is invalid")
    proof = clean_text(body.get("proof"), 64)
    if proof and not PROOF_RE.fullmatch(proof):
        raise ValueError("proof must be a lowercase SHA-256 hex digest")

    record = {
        "id": uuid.uuid4().hex,
        "createdAt": utc_now(),
        "official": False,
        "runId": run_id,
        "proof": proof,
        "integrity": "unverified",
        "version": version,
        "bots": integer(body, "bots", 1, 5_000),
        "world": world,
        "serverView": integer(body, "serverView", 2, 32),
        "clientView": integer(body, "clientView", 2, 32),
        "avgMspt": number(body, "avgMspt", 0.001, 60_000.0),
        "p99Mspt": number(body, "p99Mspt", 0.001, 60_000.0),
        "rssMb": number(body, "rssMb", 0.0, 1_000_000.0, digits=1),
        "cpuPct": number(body, "cpuPct", 0.0, 100_000.0, digits=1),
        "joinP50": number(body, "joinP50", 0.0, 60_000.0),
        "joinP99": number(body, "joinP99", 0.0, 60_000.0),
        "throughput": number(body, "throughput", 0.0, 1_000_000.0, digits=2),
        "label": clean_text(body.get("label"), 80),
        "machine": clean_text(body.get("machine"), 80) or "Unknown machine",
        "note": clean_text(body.get("note"), 280),
    }
    if record["p99Mspt"] < record["avgMspt"]:
        raise ValueError("p99Mspt cannot be lower than avgMspt")
    if record["joinP99"] < record["joinP50"]:
        raise ValueError("joinP99 cannot be lower than joinP50")
    if record["bots"] >= 10 and record["rssMb"] < 8.0:
        raise ValueError("rssMb is implausibly low for this bot count")

    if proof:
        expected = hashlib.sha256(proof_payload(record).encode("utf-8")).hexdigest()
        if proof != expected:
            raise ValueError("proof does not match the submitted metrics")
        record["integrity"] = "sha256"

    record["scenario"] = scenario_key(record)
    record["scenarioLabel"] = scenario_label(record)
    return record


class Store:
    def __init__(self, path: Path, official_path: Path | None) -> None:
        self.path = path
        self.lock = threading.Lock()
        self.official = self._load_official(official_path)
        self.records = self._load()
        self.run_ids = {record["runId"] for record in self.records if record.get("runId")}

    def _load_official(self, path: Path | None) -> list[dict]:
        if path is None or not path.exists():
            return []
        try:
            rows = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError) as error:
            print(f"bench-hub: cannot read {path}: {error}", flush=True)
            return []
        official = []
        for row in rows if isinstance(rows, list) else []:
            if not isinstance(row, dict):
                continue
            try:
                record = validate_submission(row)
            except ValueError as error:
                print(f"bench-hub: skipping official row: {error}", flush=True)
                continue
            record.update(
                id=f"official-{clean_text(row.get('id'), 40) or record['id']}",
                createdAt=clean_text(row.get("createdAt"), 32) or OFFICIAL_CREATED,
                official=True,
                integrity="official",
                machine=clean_text(row.get("machine"), 80) or "Ferrite official",
            )
            official.append(record)
        return official

    def _load(self) -> list[dict]:
        if not self.path.exists():
            return []
        try:
            rows = json.loads(self.path.read_text(encoding="utf-8"))
        except (OSError, ValueError) as error:
            print(f"bench-hub: cannot read {self.path}: {error}", flush=True)
            return []
        records = []
        for row in rows if isinstance(rows, list) else []:
            if not isinstance(row, dict):
                continue
            try:
                record = validate_submission(row)
            except ValueError:
                continue
            record["id"] = clean_text(row.get("id"), 40) or record["id"]
            record["createdAt"] = clean_text(row.get("createdAt"), 32) or record["createdAt"]
            records.append(record)
        return records[-MAX_RECORDS:]

    def add(self, record: dict) -> None:
        with self.lock:
            if record.get("runId") in self.run_ids:
                raise ValueError("this runId has already been submitted")
            self.run_ids.add(record["runId"])
            self.records.append(record)
            self.records = self.records[-MAX_RECORDS:]
            self._save_locked()

    def _save_locked(self) -> None:
        self.path.parent.mkdir(parents=True, exist_ok=True)
        temporary = self.path.with_suffix(".tmp")
        temporary.write_text(
            json.dumps(self.records, ensure_ascii=False, indent=1) + "\n",
            encoding="utf-8",
        )
        os.replace(temporary, self.path)

    def snapshot(self) -> list[dict]:
        with self.lock:
            return self.official + list(self.records)


def ranked(records: list[dict]) -> tuple[list[dict], list[dict]]:
    """Rank each scenario by average MSPT, then by p99 as a tie-break."""
    groups: dict[str, list[dict]] = defaultdict(list)
    for record in records:
        groups[record["scenario"]].append(record)

    rows: list[dict] = []
    scenarios: list[dict] = []
    for key, group in groups.items():
        group.sort(key=lambda r: (r["avgMspt"], r["p99Mspt"], r["createdAt"]))
        best = group[0]
        scenarios.append(
            {
                "key": key,
                "label": group[0]["scenarioLabel"],
                "count": len(group),
                "bestAvg": best["avgMspt"],
            }
        )
        for index, record in enumerate(group, 1):
            row = dict(record)
            row["rank"] = index
            row["scenarioCount"] = len(group)
            rows.append(row)

    # Best average first, then scenarios the site can show in a stable order.
    scenarios.sort(key=lambda s: (s["bestAvg"], s["label"]))
    rows.sort(key=lambda r: (r["scenarioLabel"], r["rank"]))
    return rows, scenarios


class RateLimiter:
    def __init__(self, per_minute: int = 30, per_hour: int = 240) -> None:
        self.per_minute = per_minute
        self.per_hour = per_hour
        self.lock = threading.Lock()
        self.hits: dict[str, deque[float]] = {}

    def allow(self, key: str) -> bool:
        now = time.monotonic()
        with self.lock:
            hits = self.hits.setdefault(key, deque())
            while hits and now - hits[0] > 3600:
                hits.popleft()
            minute = sum(1 for stamp in hits if now - stamp <= 60)
            if minute >= self.per_minute or len(hits) >= self.per_hour:
                return False
            hits.append(now)
            if len(self.hits) > 2_000:
                cutoff = now - 3600
                self.hits = {k: v for k, v in self.hits.items() if v and v[-1] >= cutoff}
            return True


class HubHandler(BaseHTTPRequestHandler):
    server_version = "FerriteBenchHub/1.0"
    sys_version = ""

    # Installed by main().
    store: Store
    site_root: Path
    limiter: RateLimiter

    def log_message(self, fmt: str, *args: object) -> None:
        client = self._client_key()
        print(f"{utc_now()} {client} {fmt % args}", flush=True)

    def _client_key(self) -> str:
        """Rate-limit key for the real client, not the local tunnel.

        cloudflared connects from 127.0.0.1, so without this every visitor would
        share one bucket. The server binds loopback, so only the tunnel and local
        tools can reach it; Cloudflare overwrites the header on public requests.
        """
        forwarded = self.headers.get("CF-Connecting-IP", "").strip()
        if forwarded and re.fullmatch(r"[0-9A-Fa-f:.]{2,45}", forwarded):
            return forwarded
        return self.client_address[0]

    def _send(
        self,
        status: int,
        body: bytes,
        content_type: str,
        *,
        cache: str = "no-store",
        extra: dict[str, str] | None = None,
    ) -> None:
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", cache)
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Referrer-Policy", "strict-origin-when-cross-origin")
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
        self.send_header("Access-Control-Allow-Headers", "Content-Type")
        for key, value in (extra or {}).items():
            self.send_header(key, value)
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def _json(self, status: int, payload: object) -> None:
        body = (json.dumps(payload, ensure_ascii=False) + "\n").encode("utf-8")
        self._send(status, body, "application/json; charset=utf-8")

    def _error(self, status: int, message: str) -> None:
        self._json(status, {"error": message})

    def do_OPTIONS(self) -> None:  # noqa: N802 - BaseHTTPRequestHandler API
        self._send(204, b"", "text/plain; charset=utf-8")

    def do_HEAD(self) -> None:  # noqa: N802
        self.do_GET()

    def do_GET(self) -> None:  # noqa: N802
        parsed = urlparse(self.path)
        if parsed.path == "/api/health":
            self._json(
                200,
                {
                    "ok": True,
                    "service": "ferrite-bench-hub",
                    "records": len(self.store.snapshot()),
                    "submitted": len(self.store.records),
                    "official": len(self.store.official),
                    "time": utc_now(),
                },
            )
            return
        if parsed.path == "/api/benchmarks":
            query = parse_qs(parsed.query)
            scenario = query.get("scenario", [""])[0]
            try:
                limit = int(query.get("limit", ["500"])[0])
            except ValueError:
                limit = 500
            limit = max(1, min(limit, MAX_LIMIT))
            rows, scenarios = ranked(self.store.snapshot())
            if scenario:
                rows = [row for row in rows if row["scenario"] == scenario]
            self._json(
                200,
                {
                    "generatedAt": utc_now(),
                    "total": len(rows),
                    "scenarios": scenarios,
                    "records": rows[:limit],
                },
            )
            return
        self._serve_static(parsed.path)

    def do_POST(self) -> None:  # noqa: N802
        parsed = urlparse(self.path)
        if parsed.path != "/api/benchmarks":
            self._error(404, "not found")
            return
        client = self._client_key()
        if not self.limiter.allow(client):
            self._error(429, "too many submissions; try again later")
            return
        try:
            length = int(self.headers.get("Content-Length", "0"))
        except ValueError:
            length = 0
        if length <= 0 or length > MAX_BODY_BYTES:
            self._error(413, f"body must be 1..{MAX_BODY_BYTES} bytes")
            return
        try:
            body = json.loads(self.rfile.read(length))
            record = validate_submission(body)
        except (ValueError, UnicodeDecodeError, json.JSONDecodeError) as error:
            self._error(400, str(error))
            return
        try:
            self.store.add(record)
        except ValueError as error:
            self._error(409, str(error))
            return
        rows, _ = ranked(self.store.snapshot())
        mine = next((row for row in rows if row["id"] == record["id"]), None)
        self._json(
            201,
            {
                "ok": True,
                "id": record["id"],
                "rank": mine["rank"] if mine else None,
                "scenarioCount": mine["scenarioCount"] if mine else None,
                "scenario": record["scenario"],
                "scenarioLabel": record["scenarioLabel"],
                "integrity": record["integrity"],
            },
        )

    def _serve_static(self, path: str) -> None:
        if path in ("", "/"):
            path = "/index.html"
        if ".." in Path(path).parts or path.startswith("//"):
            self._error(404, "not found")
            return
        candidate = (self.site_root / path.lstrip("/")).resolve()
        try:
            candidate.relative_to(self.site_root)
        except ValueError:
            self._error(404, "not found")
            return
        if not candidate.is_file():
            self._error(404, "not found")
            return
        content_type = STATIC_TYPES.get(candidate.suffix.lower(), "application/octet-stream")
        try:
            body = candidate.read_bytes()
        except OSError:
            self._error(404, "not found")
            return
        cache = "public, max-age=300" if candidate.suffix.lower() in (".png", ".svg", ".css", ".js") else "no-cache"
        self._send(200, body, content_type, cache=cache)


def parse_args() -> argparse.Namespace:
    default_root = Path(__file__).resolve().parent.parent
    parser = argparse.ArgumentParser(description="Ferrite landing site and benchmark hub")
    parser.add_argument("--site", type=Path, default=default_root / "site")
    parser.add_argument("--data", type=Path, default=default_root / ".bench-hub/records.json")
    parser.add_argument(
        "--official", type=Path, default=default_root / "site/data/official.json"
    )
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8787)
    return parser.parse_args()


def main() -> None:
    args = parse_args()
    site = args.site.resolve()
    if not (site / "index.html").is_file():
        raise SystemExit(f"bench-hub: {site} does not contain index.html")
    HubHandler.store = Store(args.data, args.official)
    HubHandler.site_root = site
    HubHandler.limiter = RateLimiter()
    server = ThreadingHTTPServer((args.host, args.port), HubHandler)
    server.daemon_threads = True
    print(
        f"bench-hub: serving {site} on http://{args.host}:{args.port} "
        f"({len(HubHandler.store.records)} submissions, "
        f"{len(HubHandler.store.official)} official rows)",
        flush=True,
    )
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()


if __name__ == "__main__":
    main()
