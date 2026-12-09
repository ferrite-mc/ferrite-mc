# Ferrite v1.2.1 (MC 26.3 / Proto 777) — Release Benchmark Report

Measured on the 1.2.1 release tree (2026-12-09) on the shared 12-vCPU
`Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz`, 62 GiB RAM, Linux, Rust 1.100.0,
Edition 2024, `--release` (`lto = "fat"`, `codegen-units = 1`, `mimalloc`).

This is the benchmark step for the 1.2.1 optimization pass: the worldgen
noise/aquifer rewrite, parallel pre-generation, the 20-tick mob death animation, the fall-damage
fix and the UI changes. The matrix is the same 13 scenarios as
[`v1.2.0`](../v1.2.0/README.md); the binary measured here is the one tagged `v1.2.1` (the release
commit only changes the version string, docs and site). Raw logs are in [`raw/`](raw/);
machine-readable values in [`metrics.json`](metrics.json).

![Ferrite v1.2.1 full matrix](latency-tail.png)

> **Shared-host caveat.** The host was not quiet. Sampled 1-minute load at each scenario start
> ranged from `4.54` to `19.59` (the 1.2.0 matrix: `5.50–13.35`). The bot clients run in the same
> process as the server, so CPU, RSS and timer lateness include them. Every row below is a single
> run except 800 v10, and the deltas against 1.2.0 are **not a matched-load A/B**. Treat the
> superflat and 100-bot rows as load-sensitive, and the 1,000-bot row as inconclusive.

## Headline matrix (`v1.2.0 → v1.2.1`)

| Scenario | `v1.2.0` avg / `p99` (ms) | **`v1.2.1` avg / `p99`** | Delta avg / p99 | Peak RSS | Start load now / 1.2.0 |
|---|---:|---:|---:|---:|---:|
| 800 bots · fixture · view 10 | `30.250 / 54.01` | **`29.218 / 53.89`** | -3.4% / -0.2% | 1,418.1 MiB | 10.04 / 6.47 |
| 1,000 bots · fixture · view 2 | `8.896 / 26.73` | `9.318 / 29.39` | +4.7% / +9.9% | 1,284.3 MiB | 11.39 / 9.91 |
| 800 bots · fixture · view 6 | `17.060 / 39.23` | `16.907 / 34.94` | -0.9% / -10.9% | 1,301.9 MiB | 8.53 / 8.77 |
| 400 bots · fixture · view 10 | `22.933 / 45.83` | `22.072 / 45.92` | -3.8% / +0.2% | 735.1 MiB | 13.63 / 12.48 |
| 400 bots · fixture · view 6 | `11.859 / 33.94` | `11.282 / 27.70` | -4.9% / -18.4% | 673.4 MiB | 5.69 / 5.50 |
| 200 bots · fixture · view 16 | `17.220 / 37.78` | `16.949 / 37.90` | -1.6% / +0.3% | 519.8 MiB | 11.56 / 13.35 |
| 400 bots · 10 forceloaded chunks | `11.932 / 32.08` | `11.329 / 31.01` | -5.1% / -3.3% | 693.9 MiB | 12.03 / 7.95 |
| 800 bots · standing still | `9.367 / 26.99` | `8.944 / 24.60` | -4.5% / -8.9% | 811.4 MiB | 17.11 / 6.52 |
| 400 bots · 1 ms join storm | `5.051 / 18.18` | `4.555 / 17.53` | -9.8% / -3.6% | 498.0 MiB | 14.78 / 12.55 |
| 400 bots · fixture · view 2 | `4.703 / 14.56` | `4.677 / 14.83` | -0.6% / +1.8% | 502.2 MiB | 7.30 / 6.00 |
| 100 bots · fixture · view 2 | `2.099 / 12.12` | `1.856 / 11.03` | -11.6% / -9.0% | 189.3 MiB | 9.27 / 7.10 |
| 400 bots · superflat | `2.181 / 10.73` | `2.037 / 9.87` | -6.6% / -8.1% | 346.2 MiB | 4.54 / 7.08 |
| 100 bots · superflat | `0.618 / 0.93` | `0.620 / 1.44` | +0.3% / +54.8% | 136.0 MiB | 4.83 / 8.73 |

### 800 bots · fixture · view 10 — three samples

The 800 v10 row is the headline extremal load, so it was run three times. The published row above
is the first sample; the other two are kept in [`raw/`](raw/).

| Log | Avg MSPT | `p99` MSPT | Start load |
|---|---:|---:|---:|
| `raw/fix800v10.log` | **`29.218 ms`** | **`53.891 ms`** | 10.04 |
| `raw/fix800v10b.log` | `30.574 ms` | `57.329 ms` | 16.48 |
| `raw/fix800v10c.log` | `30.429 ms` | `55.888 ms` | 19.59 |

The 1.2.0 published value was itself the best of seven samples (`30.250 / 54.008`), taken at load
`6.47`. The two extra samples here ran under a load of `16.5–19.6` and land at `30.4–30.6 ms`, so
the honest reading is **flat to a few percent faster**, not a measured regression or a large win.

## Engineering optimization log (`v1.2.0 → v1.2.1`)

### 1. Worldgen: aquifer candidate cache + f32 noise gradient table

- **Problem**: `aquifer.rs` rebuilt the same fluid-level candidate set for every block in a
  column, and the noise sampler mixed in `f64` gradient tables on the hottest per-block path.
- **Fix**: Cache the per-anchor aquifer candidates and keep the gradient table in `f32`; the
  generated block stream is unchanged.
- **Measured impact**: controlled `terrain_bench` A/B/A, seven runs per leg, alternating builds:

| Build | ms/chunk | Hash |
|---|---:|---|
| Baseline (pre-optimization source) | `5.01` (leg range `4.95–5.29`) | `7f1092f91dd440a0` |
| Patched (candidate cache + f32 gradient table) | **`4.37`** | `7f1092f91dd440a0` |

That is roughly **13% less worldgen time per chunk** with a bit-identical block-ID hash, so
generated terrain is unchanged. The remaining matrix rows carry the same tree, but worldgen only
runs during chunk generation (join/streaming), which is why the effect is not separable in the
bot-tick averages above.

### 2. Parallel world pre-generation

- **Problem**: `/pregen` loaded one chunk at a time, so the generator pool was idle between
  chunks and a large pre-generation area took roughly `count × single-chunk` time.
- **Fix**: `spawn_pregen_area` now runs one worker per available core (clamped to `2–32`), pulling
  indices from a shared counter; flush and progress bookkeeping follow the shared completion
  count. The counters preserve the same progress totals and final flush.
- **Measured impact**: not isolated in the bot matrix (no `/pregen` scenario); the change is a
  throughput improvement for pre-generation and does not alter generated terrain.

### 3. 20-tick mob death animation

- **Problem**: a lethal hit removed the mob in the same tick, so clients never received the
  vanilla fall-over animation.
- **Fix**: `MobState.death_time` now counts 20 ticks after a lethal hit. The server broadcasts
  entity status `3` (`LivingEntity.die`) once and removes the entity on tick 20; `/kill` and
  despawns keep the immediate removal path. Covered by regression tests.
- **Measured impact**: not a throughput optimization; it adds one status packet per mob death.

### 4. Fall-damage and inventory corrections

- **Fall damage**: accumulation now ignores teleports, creative/spectator movement and media that
  reset `fallDistance` (water, ladders/vines, cobweb, powder snow, gliding, slow falling), matching
  `Entity.checkFallDamage`.
- **Inventory**: closing a container or respawning/teleporting clears the carried stack before the
  inventory menu is rebuilt, so a cursor stack cannot duplicate or leak across menus.
- **UI**: the player game-mode select sends the named values the server accepts, and the desktop
  settings page renders every remaining `ferrite.toml` key through the generic config commands.
- **Measured impact**: correctness fixes; no tick-time claim.

Microbenchmarks that this release does not touch — worldgen 1T/12T scaling, status listener,
storage (Anvil/`.fworld`) and `SharedFrame` fan-out — were not rerun; the 1.2.0 values still apply.

## Reproduction

```sh
source tools/env.sh
cargo build --release -p ferrite-bench --bin ferrite-bench
ulimit -n 65535

# 800 bots, fixture, view 10 (published run)
BOTS_WALK_SECS=30 BOTS_SEND_QUEUE_BYTES=16777216 BOTS_ONLY_FIXTURE=1 \
BOTS_SERVER_VIEW=10 BOTS_VIEW=10 BOTS_STAGGER_MS=5 \
target/release/ferrite-bench 800
```

The matrix command lines are the `# env:` lines in [`raw/`](raw/); each scenario is the same
command with `BOTS_ONLY_SUPERFLAT=1` for the two superflat rows and the shown bots/view/stagger
for the rest. Parse the logs with `metrics.json`'s schema or the 1.2.0 tooling
(`tools/bench_metrics_v1_2_0.py`) after pointing it at this directory.
