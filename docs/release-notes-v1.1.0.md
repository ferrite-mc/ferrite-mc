# Ferrite 1.1.0

Ferrite is a Minecraft Java 26.3 (protocol 777) server written in Rust with Folia-style region
multithreading. `1.1.0` is a tooling release: the server tick path, protocol and `.fworld` v3
format are unchanged, while the benchmark app, a new landing site and a public benchmark hub
ship alongside it.

## Ferrite Bench 1.1.0

- **13 granular benchmark items.** Superflat and Fixture worlds at 100–1,000 bots, view 2/6/10/16,
  join-storm, still and forceload patterns. Select any number and run them back-to-back; each run
  still executes in its own child process.
- **World presets.** Four built-ins plus up to 12 saved presets, stored locally, with apply and
  delete.
- **Upload and ranking.** Completed runs upload to `https://ferrite.yxshadxw.dev`, where they are
  ranked against the official v1.1.0 results for the same world/bot/view scenario. The history
  table shows the returned rank per run, and the new ranking panel can filter by scenario.
- **Updated official baselines** to the v1.1.0 measurements below.

## Landing site and benchmark hub

`https://ferrite.yxshadxw.dev` now serves the project introduction, the v1.1.0 performance tables
and the live leaderboard. The site is a static bundle served by `tools/bench_hub.py`; the same
process exposes `GET /api/benchmarks`, `POST /api/benchmarks` and `GET /api/health`, stores
submissions in `.bench-hub/records.json` (gitignored), validates and rate-limits them, and merges
the read-only official rows from `site/data/official.json`.

## Fixes

- **Windows CI flake.** `ride::tests::a_teleported_vehicle_carries_its_rider_without_orphaning_it`
  asserted the whole global ride plan was empty, but other modules' tests mount through the same
  table. The assertion now scopes to the ride under test, matching the rest of the module.
- **Benchmark allocator parity.** `worldgen_bench` and `status_load` now use mimalloc like the
  shipped server and bot harness. Existing v1.0.9 worldgen/SLP numbers were measured with the
  system allocator and understated production.

## Performance (v1.1.0, shared Xeon 8358 12 vCPU)

| Scenario | Avg / `p99` | Peak RSS | Received |
|---|---:|---:|---:|
| 100 bots · Superflat | `0.590 / 0.858 ms` | `136.5 MiB` | — |
| 400 bots · Superflat | `1.835 / 11.265 ms` | `339.2 MiB` | `32.79 MiB/s` |
| 400 bots · Fixture view 6 | `11.40 / 32.31 ms` | `616.2 MiB` | `50.28 MiB/s` |
| 800 bots · Fixture view 6 | `17.14 / 36.94 ms` | `989.7 MiB` | `76.89 MiB/s` |
| 800 bots · Fixture view 10 | `32.19 / 56.60 ms` | `1,072.8 MiB` | `78.11 MiB/s` |
| 1,000 bots · Fixture view 2 | `9.67 / 29.23 ms` | `1,113.9 MiB` | `64.46 MiB/s` |

Overworld worldgen measured `82.0 ch/s` at 12 threads (`51.0` at 4T); the status listener
measured `11,818.3 req/s` pipelined (`8,407.4` sequential). The host was shared (load 5.0 → 19.5),
and `1.1.0` contains no server hot-path changes, so these are reported as measurements rather
than as a speedup. Full method and raw logs: `docs/perf/v1.1.0/README.md`.

## Upgrade notes

- No protocol or world-format migration is required.
- The benchmark app's history is backward compatible; older entries can be uploaded, and the app
  falls back to the entry's world label when per-world metrics are absent.
- `ferrite-bench` now needs network access only when you press upload or open the ranking panel;
  running benchmarks stays offline.
