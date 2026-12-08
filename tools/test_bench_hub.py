#!/usr/bin/env python3
"""Regression tests for the benchmark hub's public HTTP surface."""

from __future__ import annotations

import json
import tempfile
import threading
import unittest
from http.server import ThreadingHTTPServer
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import Request, urlopen

import bench_hub

PAYLOAD = {
    "version": "1.1.0",
    "bots": 100,
    "world": "superflat",
    "serverView": 2,
    "clientView": 10,
    "avgMspt": 0.5,
    "p99Mspt": 1.0,
    "rssMb": 100.0,
    "cpuPct": 10.0,
    "joinP50": 1.0,
    "joinP99": 2.0,
    "throughput": 1.0,
    "label": "test",
    "machine": "test",
    "note": "test",
}


class HubTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temporary = tempfile.TemporaryDirectory()
        root = Path(self.temporary.name)
        site = root / "site"
        site.mkdir()
        (site / "index.html").write_text("ok", encoding="utf-8")
        official = root / "official.json"
        official.write_text("[]", encoding="utf-8")

        bench_hub.HubHandler.store = bench_hub.Store(root / "records.json", official)
        bench_hub.HubHandler.site_root = site
        bench_hub.HubHandler.limiter = bench_hub.RateLimiter(per_minute=2, per_hour=100)
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), bench_hub.HubHandler)
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()
        self.base = f"http://127.0.0.1:{self.server.server_port}"

    def tearDown(self) -> None:
        self.server.shutdown()
        self.server.server_close()
        self.temporary.cleanup()

    def post(self, client_ip: str) -> int:
        request = Request(
            f"{self.base}/api/benchmarks",
            data=json.dumps(PAYLOAD).encode("utf-8"),
            headers={"content-type": "application/json", "CF-Connecting-IP": client_ip},
            method="POST",
        )
        with urlopen(request) as response:
            return response.status

    def test_forwarded_client_ips_have_independent_buckets(self) -> None:
        # The tunnel connects from 127.0.0.1, so using the socket address would
        # put every visitor in one bucket and reject the second client below.
        self.assertEqual(self.post("203.0.113.9"), 201)
        self.assertEqual(self.post("203.0.113.9"), 201)
        self.assertEqual(self.post("203.0.113.10"), 201)

        with self.assertRaises(HTTPError) as caught:
            self.post("203.0.113.9")
        self.assertEqual(caught.exception.code, 429)
        caught.exception.close()


if __name__ == "__main__":
    unittest.main()
