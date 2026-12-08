# Ferrite 1.1.1

> Portable & Windows launch hotfix for **Minecraft Java 26.3 (protocol 777)**.

## Fixes

- **Fixed `loading vanilla registry` path error (`os error 3`) on portable & Windows builds**:
  - Previously, `ferrite-server`, `ferrite-net`, and multiple runtime game modules resolved `vanilla/26.3/generated` from the compile-time `CARGO_MANIFEST_DIR` path baked in on the GitHub Actions runner (`D:\a\ferrite-mc\...`), ignoring `./vanilla/26.3/generated`, `<exe_dir>/vanilla/26.3/generated`, and `FERRITE_VANILLA_ROOT`.
  - Added unified runtime resolution in [`ferrite-protocol`](../crates/ferrite-protocol/src/lib.rs) (`FERRITE_VANILLA_ROOT` -> runtime override -> CWD & executable ancestors -> manifest fallback) and updated `ferrite-net` plus all server runtime data loaders (`game/`, `main.rs`) to use it.
- **Added automatic first-launch Vanilla 26.3 data bootstrapper (`vanilla_setup`)**:
  - When `vanilla/26.3/generated` is missing on first launch (after accepting `eula.txt`), `ferrite-server` now locates an installed Java 25+ JDK (checking `FERRITE_JAVA25`, `JAVA_HOME`, `PATH`, and standard Windows/Linux JDK install paths), downloads the official Minecraft `26.3` `server.jar` from Mojang (SHA-1 verified), runs Mojang's `--reports --server` data generator and embedded extractors (`CREATE_NO_WINDOW` on Windows), and extracts templates/resources into `./vanilla/26.3/generated/`.
  - When Java 25 is not installed, reports a clear actionable Korean/English error instead of an OS path error.
- **Included `tools/fetch_vanilla.py` and `tools/extractor/*.java` in release archives**:
  - Updated `.github/workflows/release.yml` so both `Ferrite-v1.1.1-ubuntu-x86_64.tar.gz` and `Ferrite-v1.1.1-windows-x86_64.zip` bundle `tools/` and updated `START-HERE.txt`.

## Optimization patch (1.1.1)

- **4-wide AVX2 batch noise (`ferrite-worldgen`).** `NormalNoise::get_batch_xz` now evaluates four
  same-Z columns through `PerlinNoise::get_value_2d_4x` on the 2D (`y == 0`) path. The scalar
  `get_value`, legacy f32 Nether path and 3D path are unchanged; the new `batch_noise` regression
  test checks the batch result against the scalar result with `to_bits()` equality.
- **Sharded structure/template caches (`ferrite-server`).** The global `Mutex<HashMap>` caches for
  `PIECES_CACHE` and `TEMPLATE_CACHE` were replaced with a 16-way `ShardedOnceCache` (per-key
  `OnceLock`, 128 entries per shard, 2,048 total). This removes the whole-cache `clear()` cliff and
  the cross-region lock contention during structure generation.
- **Stronghold lock removal (`ferrite-server`).** `stronghold_cells()` no longer takes a global
  `Mutex<HashMap<seed, Arc<OnceLock>>>` on every call; the generator owns its
  `RustGenerator::stronghold` `OnceLock`, so ring lookups stay per-generator and lock-free after
  the first build.

## Ferrite Bench 1.1.1

- **Live progress.** The child harness emits `PROGRESS phase=join|walk joined=…/… elapsed_s=…
  walk_elapsed_s=…` once per second when `BOTS_PROGRESS=1` (the desktop app sets it). The app shows
  a two-stage bar: bot joins, then the measured walk, with elapsed/remaining time. CLI output is
  unchanged when the variable is absent.
- **Stop actually stops.** `stop_bench` now sets a stop flag, emits `bench-stopping`, and terminates
  the whole Windows process tree with `taskkill /T /F` before `kill()` fallback. A start/stop lock
  closes the spawn-vs-stop race, and a per-run generation prevents a stale wait thread from
  clearing the next run's state.
- **Responsive UI under load.** Log lines are batched to one DOM update per 90 ms instead of
  rewriting the 5,000-line viewport for every line, which was the main GUI-side slowdown at high
  bot counts.
- **Stop is reflected immediately.** The UI enters `stopping`, disables Stop/Run, and returns to
  idle when the command resolves or after a 6 s watchdog; stopped partial runs are not added to
  history or uploaded.
- **Record integrity.** Uploads carry a per-world `runId` and a SHA-256 receipt over the canonical
  metric fields. The hub rejects a mismatched receipt, impossible `p99 < avg` / `joinP99 < joinP50`
  values, implausibly low RSS for the bot count, and duplicate `runId`s. This is tamper-evident
  against casual history edits and direct curl submissions; it is not remote attestation and is
  labelled by the integrity level the hub actually verified.
- **Official v1.1.1 baselines** replace the old v1.1.0 comparison values after the fresh matrix
  below.

## Server desktop dashboard

- The 1 Hz `server-dashboard` event now carries process RSS, CPU %, thread count, uptime and the
  ten slowest live tick scopes by self time, in addition to TPS 5 s/1 m/5 m, MSPT
  avg/p50/p95/p99/max, connections, bytes, accepted/dropped and chunk generation.
- The dashboard adds TPS 1 m/5 m, p50/max, RSS, CPU/threads and uptime KPI cards plus a live
  "tick stage self time" panel (name, bar, ms, calls), making a tick spike attributable to a
  subsystem without opening `/profile`.

## Packaging

- **No nested archives on Windows.** The Windows packaging step deletes `package/` before staging,
  refuses to compress any `.zip`/`.tar`/`.tar.gz`/`.tgz` inside it, and opens the finished ZIP to
  verify no nested archive entry survived. Unix packaging performs the same staging cleanup and
  checks both the staging tree and the finished tarball.
- The Windows ZIP now contains only the flat portable files (server, fetcher, converters, benchmark
  harness, extractor, license/notice and the two readmes).

## Benchmarks

Measured on `v1.1.1` (2026-12-08) on the shared 12-vCPU Xeon 8358, `--release` with `lto = "fat"`.
All 13 scenarios are in the [v1.1.1 report](perf/v1.1.1/README.md); the six published rows:

| Scenario | Avg / `p99` | Join `p50` / `p99` | Peak RSS | Received |
|---|---:|---:|---:|---:|
| 100 bots · superflat | **`0.550 / 0.853 ms`** | `3.71 / 5.36 ms` | `129.8 MiB` | `2.18 MiB/s` |
| 400 bots · superflat | **`2.173 / 12.571 ms`** | `4.08 / 32.22 ms` | `338.4 MiB` | `32.80 MiB/s` |
| 400 bots · fixture view 6 | **`11.760 / 33.412 ms`** | `6.10 / 42.35 ms` | `653.8 MiB` | `50.68 MiB/s` |
| 800 bots · fixture view 6 | **`17.250 / 37.154 ms`** | `21.95 / 1007.14 ms` | `1,022.7 MiB` | `78.25 MiB/s` |
| 800 bots · fixture view 10 | **`32.389 / 60.508 ms`** | `55.84 / 923.01 ms` | `1,176.6 MiB` | `75.05 MiB/s` |
| 1,000 bots · fixture view 2 | **`9.818 / 35.068 ms`** | `16.88 / 915.62 ms` | `1,088.8 MiB` | `65.08 MiB/s` |

Worldgen measured `77.8 ch/s` at 12 threads, SLP `11,098.0 req/s` pipelined and
`.fworld` v3 LZ4 full save `53.43 ms` / cold load `0.20 ms`. The host load moved
`4.4 → 16.9` across the session and this is not a matched-load A/B: the 100-bot
superflat average fell `6.8%`, the 400-bot superflat average rose `18.4%`, and the
1,000-bot `p99` rose `20.0%`. These are published as measurements, not as a
matrix-level speedup. Full method, raw logs and per-stage breakdown:
[`docs/perf/v1.1.1/README.md`](perf/v1.1.1/README.md).
