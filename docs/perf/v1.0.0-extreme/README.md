# Ferrite v1.0.0 — Extreme-Load Benchmark Report

Measured on `bcadb2e5` (`v1.0.0`, 2026-12-06) on a shared 12-vCPU Xeon 8358, 62 GiB RAM, Linux (`--release`, `lto = "fat"`).
Raw harness outputs live in [`raw/`](raw/) and parsed metrics in [`metrics.json`](metrics.json). Baseline deltas compare against `v0.5.0` ([`../2026-12-06-extreme/metrics.json`](../2026-12-06-extreme/metrics.json)).

![Extreme scaling](extreme-scaling.png)
![Extreme views](extreme-views.png)
![Extreme joins](extreme-joins.png)

## Full Run Matrix (`v1.0.0` vs `v0.5.0`)

| Scenario | `v1.0.0` Avg / `p99` MSPT | vs `v0.5.0` Avg | Join `p50` / `p99` | Peak RSS | Outcome |
|---|---:|---:|---:|---:|---|
| 100 bots · view 2 | `2.19 / 11.54 ms` | ▼ `-5.9%` | `4.0 / 16.2 ms` | `198 MiB` | 100/100 walked |
| 200 bots · view 2 | `2.70 / 13.72 ms` | ▼ `-1.7%` | `4.0 / 12.1 ms` | `235 MiB` | 200/200 walked |
| 400 bots · view 2 | `4.61 / 16.34 ms` | ▼ `-4.2%` | `4.2 / 33.6 ms` | `397 MiB` | 400/400 walked |
| 600 bots · view 2 | `6.95 / 24.70 ms` | ▼ `-8.6%` | `4.9 / 79.7 ms` | `568 MiB` | 600/600 walked |
| 800 bots · view 2 | **`7.71 / 25.35 ms`** | **▼ `-16.9%`** | `9.3 / 840.9 ms` | `917 MiB` | 800/800 walked |
| 1,000 bots · view 2 | `10.63 / 39.19 ms` | ▲ `+12.1%` | `15.2 / 1,032 ms` | `1,052 MiB` | 1,000/1,000 walked |
| 800 bots · 1 ms join storm | `8.82 / 30.13 ms` | ▲ `+5.4%` | `25.0 / 524.9 ms` | `815 MiB` | 800/800 walked |
| 800 bots · idle (view 2) | **`4.49 / 20.71 ms`** | **▼ `-9.3%`** | `13.0 / 193.0 ms` | `561 MiB` | 800/800 joined |
| 400 bots · view 6 · 16 MiB | `14.54 / 39.57 ms` | ▲ `+2.3%` | `5.7 / 33.9 ms` | `574 MiB` | 400/400 walked |
| 800 bots · view 6 · 16 MiB | `22.19 / 51.69 ms` | ▲ `+0.2%` (`p99 -9.9%`) | `23.9 / 908.2 ms` | `942 MiB` | 800/800 walked |
| 800 bots · view 6 · 2 MiB | `8.37 / 25.83 ms` | ▲ `+2.4%` | `4.0 / 11.5 ms` | `338 MiB` | **185/800** survived (slow-client policy) |
| 400 bots · view 10 · 16 MiB | `38.83 / 71.15 ms` | ▲ `+0.9%` | `9.5 / 114.8 ms` | `653 MiB` | 400/400 walked |
| 800 bots · view 10 · 32 MiB | **`51.84 / 92.66 ms`** | **▼ `-11.4%`** | `45.4 / 1,280 ms` | `1,108 MiB` | 538 ticks/30 s (**17.9 TPS** vs 16.2) |
| 200 bots · view 16 · 32 MiB | **`25.36 / 43.67 ms`** | **▼ `-8.3%`** | **`6.2 / 24.1 ms`** | **`447 MiB`** | 200/200 walked |
| 400 bots · view 10 · forceload×8 | `37.73 / 63.22 ms` | ▼ `-1.0%` | `9.5 / 128.4 ms` | `678 MiB` | 400/400 walked |
