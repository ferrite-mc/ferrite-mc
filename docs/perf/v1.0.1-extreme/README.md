# Ferrite v1.0.1 — Extreme-Load Benchmark Report

Measured on `v1.0.1` (2026-12-06) on a shared 12-vCPU Xeon 8358, 62 GiB RAM, Linux (`--release`, `lto = "fat"`).
Raw harness outputs live in [`raw/`](raw/) and parsed metrics in [`metrics.json`](metrics.json).

![Extreme scaling](extreme-scaling.png)
![Extreme views](extreme-views.png)
![Extreme joins](extreme-joins.png)

## Full Run Matrix (`v0.5.0 → v1.0.0 → v1.0.1`)

| Scenario | `v0.5.0` Avg | `v1.0.0` Avg | **`v1.0.1` Avg / `p99`** | Total (`v0.5.0 → v1.0.1`) | Peak RSS | Outcome |
|---|---:|---:|---:|---:|---:|---|
| 100 bots · view 2 | `2.33 ms` | `2.19 ms` | **`2.08 / 10.58 ms`** | **▼ `-10.4%`** | `195 MiB` | 100/100 walked |
| 200 bots · view 2 | `2.75 ms` | `2.70 ms` | `2.79 / 12.56 ms` | ▲ `+1.5%` (`p99 -12.1%`) | `237 MiB` | 200/200 walked |
| 400 bots · view 2 | `4.81 ms` | `4.61 ms` | **`4.65 / 18.70 ms`** | **▼ `-3.4%`** | `422 MiB` | 400/400 walked |
| 600 bots · view 2 | `7.60 ms` | `6.95 ms` | **`7.31 / 25.76 ms`** | **▼ `-3.9%`** | `576 MiB` | 600/600 walked |
| 800 bots · view 2 | `9.29 ms` | `7.71 ms` | **`8.36 / 31.55 ms`** | **▼ `-9.9%`** | `886 MiB` | 800/800 walked |
| **1,000 bots · view 2** | `9.48 ms` | `10.63 ms` | **`8.96 / 28.50 ms`** | **▼ `-5.5%` (`p99 -22.0%`)** | **`992 MiB`** | 1,000/1,000 walked |
| 800 bots · 1 ms storm | `8.37 ms` | `8.82 ms` | `8.79 / 28.50 ms` | ▲ `+5.0%` (`p99 -5.2%`) | `961 MiB` | 800/800 walked |
| 800 bots · idle (view 2) | `4.95 ms` | `4.49 ms` | **`4.53 / 22.64 ms`** | **▼ `-8.6%`** | `562 MiB` | 800/800 joined |
| 400 bots · view 6 · 16 MiB | `14.21 ms` | `14.54 ms` | **`13.62 / 38.12 ms`** | **▼ `-4.1%` (`p99 -9.6%`)** | `557 MiB` | 400/400 walked |
| **800 bots · view 6 · 16 MiB** | `22.15 ms` | `22.19 ms` | **`18.28 / 45.55 ms`** | **▼ `-17.5%` (`p99 -20.6%`)** | `990 MiB` | 800/800 walked |
| 800 bots · view 6 · 2 MiB | `8.18 ms` | `8.37 ms` | **`6.59 / 21.75 ms`** | **▼ `-19.4%`** | `305 MiB` | **164/800** survived (slow-client policy) |
| **400 bots · view 10 · 16 MiB** | `38.48 ms` | `38.83 ms` | **`35.67 / 67.14 ms`** | **▼ `-7.3%`** | `647 MiB` | 400/400 walked |
| **800 bots · view 10 · 32 MiB** | `58.50 ms` | `51.84 ms` | **`49.81 / 87.81 ms`** | **▼ `-14.8%` (`p99 -16.8%`)** | `1,051 MiB` | 546 ticks/30 s (**18.2 TPS**, avg < 50 ms!) |
| **200 bots · view 16 · 32 MiB** | `27.66 ms` | `25.36 ms` | **`25.57 / 41.89 ms`** | **▼ `-7.6%` (`p99 -12.7%`)** | **`457 MiB`** | 200/200 walked |
| 400 bots · view 10 · forceload | `38.13 ms` | `37.73 ms` | **`38.03 / 63.17 ms`** | **▼ `-0.3%` (`p99 -3.0%`)** | `691 MiB` | 400/400 walked |
