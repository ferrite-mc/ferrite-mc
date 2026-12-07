# Ferrite v1.0.5 — Extreme-Load Benchmark Report

Measured on `v1.0.5` (2026-12-07) on a shared 12-vCPU Xeon 8358, 62 GiB RAM, Linux (`--release`, `lto = "fat"`).
Raw harness outputs live in [`raw/`](raw/) and parsed metrics in [`metrics.json`](metrics.json).

![Extreme scaling](extreme-scaling.png)
![Extreme views](extreme-views.png)
![Extreme joins](extreme-joins.png)

## Full Run Matrix (`v0.5.0 → v1.0.0 → v1.0.4 → v1.0.5`)

| Scenario | `v0.5.0` Avg | `v1.0.0` Avg | `v1.0.4` Avg / `p99` | **`v1.0.5` Avg / `p99`** | Total (`v0.5.0 → v1.0.5`) | Peak RSS | Outcome |
|---|---:|---:|---:|---:|---:|---:|---|
| 100 bots · view 2 | `2.33 ms` | `2.19 ms` | `2.00 / 12.01 ms` | **`2.00 / 12.62 ms`** | **▼ `-14.2%`** | **`188 MiB`** | 100/100 walked |
| 200 bots · view 2 | `2.75 ms` | `2.70 ms` | `2.87 / 13.73 ms` | **`2.73 / 12.63 ms`** | **▼ `-0.7%` (`p99 -11.6%`)** | **`234 MiB`** | 200/200 walked |
| 400 bots · view 2 | `4.81 ms` | `4.61 ms` | `4.43 / 16.46 ms` | **`4.13 / 15.26 ms`** | **▼ `-14.1%`** | `395 MiB` | 400/400 walked |
| 600 bots · view 2 | `7.60 ms` | `6.95 ms` | `6.97 / 23.30 ms` | **`6.28 / 21.67 ms`** | **▼ `-17.4%`** | **`567 MiB`** | 600/600 walked |
| **800 bots · view 2** | `9.29 ms` | `7.71 ms` | `7.88 / 23.87 ms` | **`7.39 / 22.84 ms`** | **▼ `-20.5%` (`p99 -28.1%`)** | **`823 MiB`** | 800/800 walked |
| **1,000 bots · view 2** | `9.48 ms` | `10.63 ms` | `9.31 / 31.64 ms` | **`8.67 / 27.00 ms`** | **▼ `-8.5%` (`p99 -26.1%`)** | **`996 MiB`** | 1,000/1,000 walked |
| **800 bots · 1 ms storm** | `8.37 ms` | `8.82 ms` | `7.66 / 28.13 ms` | **`7.36 / 28.15 ms`** | **▼ `-12.1%`** | **`762 MiB`** | 800/800 walked |
| **800 bots · idle (view 2)** | `4.95 ms` | `4.49 ms` | `3.90 / 19.50 ms` | **`3.43 / 17.79 ms`** | **▼ `-30.7%`** | **`392 MiB`** | 800/800 joined |
| **400 bots · view 6 · 16 MiB** | `14.21 ms` | `14.54 ms` | `11.64 / 33.44 ms` | **`11.35 / 32.28 ms`** | **▼ `-20.1%` (`p99 -23.5%`)** | **`569 MiB`** | 400/400 walked |
| **800 bots · view 6 · 16 MiB** | `22.15 ms` | `22.19 ms` | `18.22 / 45.47 ms` | **`16.87 / 40.60 ms`** | **▼ `-23.8%` (`p99 -29.3%`)** | `1,010 MiB` | 800/800 walked |
| 800 bots · view 6 · 2 MiB | `8.18 ms` | `8.37 ms` | `6.14 / 22.47 ms` | **`6.47 / 21.22 ms`** | **▼ `-20.9%`** | `319 MiB` | **176/800** survived (slow-client policy) |
| **400 bots · view 10 · 16 MiB** | `38.48 ms` | `38.83 ms` | `35.89 / 68.33 ms` | **`35.13 / 63.19 ms`** | **▼ `-8.7%`** | **`671 MiB`** | 400/400 walked |
| **800 bots · view 10 · 16 MiB** | `58.50 ms` | `51.84 ms` | `52.43 / 90.58 ms` | **`47.62 / 79.24 ms`** | **▼ `-18.6%` (`p99 -25.0%`)** | `1,112 MiB` | **800/800 walked (sub-50 ms / 20 TPS!)** |
| **200 bots · view 16 · 16 MiB** | `27.66 ms` | `25.36 ms` | `26.93 / 47.98 ms` | **`25.22 / 46.73 ms`** | **▼ `-8.8%`** | **`521 MiB`** | 200/200 walked |
| **400 bots · view 10 · forceload** | `38.13 ms` | `37.73 ms` | `35.78 / 65.63 ms` | **`35.04 / 62.09 ms`** | **▼ `-8.1%`** | **`694 MiB`** | 400/400 walked |
