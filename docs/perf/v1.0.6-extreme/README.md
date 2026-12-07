# Ferrite v1.0.6 — Extreme-Load Benchmark Report

Measured on `v1.0.6` (2026-12-07) on a shared 12-vCPU Xeon 8358, 62 GiB RAM, Linux (`--release`, `lto = "fat"`).
Raw harness outputs live in [`raw/`](raw/) and parsed metrics in [`metrics.json`](metrics.json).

![Extreme scaling](extreme-scaling.png)
![Extreme views](extreme-views.png)
![Extreme joins](extreme-joins.png)

## Full Run Matrix (`v0.5.0 → v1.0.0 → v1.0.5 → v1.0.6`)

| Scenario | `v0.5.0` Avg | `v1.0.0` Avg | `v1.0.5` Avg / `p99` | **`v1.0.6` Avg / `p99`** | Total (`v0.5.0 → v1.0.6`) | Peak RSS | Outcome |
|---|---:|---:|---:|---:|---:|---:|---|
| 100 bots · view 2 | `2.33 ms` | `2.19 ms` | `2.00 / 12.62 ms` | **`1.97 / 9.62 ms`** | **▼ `-15.5%`** | `200 MiB` | 100/100 walked |
| 200 bots · view 2 | `2.75 ms` | `2.70 ms` | `2.73 / 12.63 ms` | **`2.36 / 12.69 ms`** | **▼ `-14.2%`** | **`231 MiB`** | 200/200 walked |
| 400 bots · view 2 | `4.81 ms` | `4.61 ms` | `4.13 / 15.26 ms` | **`4.37 / 15.34 ms`** | **▼ `-9.1%`** | **`371 MiB`** | 400/400 walked |
| **600 bots · view 2** | `7.60 ms` | `6.95 ms` | `6.28 / 21.67 ms` | **`5.66 / 19.86 ms`** | **▼ `-25.5%` (`p99 -26.0%`)** | **`557 MiB`** | 600/600 walked |
| **800 bots · view 2** | `9.29 ms` | `7.71 ms` | `7.39 / 22.84 ms` | **`7.67 / 26.78 ms`** | **▼ `-17.4%`** | **`791 MiB`** | 800/800 walked |
| **1,000 bots · view 2** | `9.48 ms` | `10.63 ms` | `8.67 / 27.00 ms` | **`8.71 / 28.78 ms`** | **▼ `-8.1%` (`p99 -21.2%`)** | **`923 MiB`** | **1,000/1,000 walked (923 MiB!)** |
| **800 bots · 1 ms storm** | `8.37 ms` | `8.82 ms` | `7.36 / 28.15 ms` | **`7.65 / 26.95 ms`** | **▼ `-8.6%`** | `858 MiB` | 800/800 walked |
| **800 bots · idle (view 2)** | `4.95 ms` | `4.49 ms` | `3.43 / 17.79 ms` | **`3.68 / 18.70 ms`** | **▼ `-25.7%`** | **`423 MiB`** | 800/800 joined |
| **400 bots · view 6 · 16 MiB** | `14.21 ms` | `14.54 ms` | `11.35 / 32.28 ms` | **`11.21 / 32.62 ms`** | **▼ `-21.1%` (`p99 -22.7%`)** | **`559 MiB`** | 400/400 walked |
| **800 bots · view 6 · 16 MiB** | `22.15 ms` | `22.19 ms` | `16.87 / 40.60 ms` | **`16.31 / 36.54 ms`** | **▼ `-26.4%` (`p99 -36.3%`)** | `1,015 MiB` | 800/800 walked |
| 800 bots · view 6 · 2 MiB | `8.18 ms` | `8.37 ms` | `6.47 / 21.22 ms` | **`5.87 / 21.25 ms`** | **▼ `-28.2%`** | **`276 MiB`** | **126/800** survived (slow-client policy) |
| **400 bots · view 10 · 16 MiB** | `38.48 ms` | `38.83 ms` | `35.13 / 63.19 ms` | **`33.93 / 64.20 ms`** | **▼ `-11.8%`** | `703 MiB` | 400/400 walked |
| **800 bots · view 10 · 16 MiB** | `58.50 ms` | `51.84 ms` | `47.62 / 79.24 ms` | **`46.43 / 81.02 ms`** | **▼ `-20.6%` (`p99 -23.3%`)** | **`1,077 MiB`** | **800/800 walked (sub-50 ms / 20 TPS!)** |
| **200 bots · view 16 · 16 MiB** | `27.66 ms` | `25.36 ms` | `25.22 / 46.73 ms` | **`25.23 / 44.70 ms`** | **▼ `-8.8%`** | `546 MiB` | 200/200 walked |
| **400 bots · view 10 · forceload** | `38.13 ms` | `37.73 ms` | `35.04 / 62.09 ms` | **`34.63 / 60.17 ms`** | **▼ `-9.2%`** | `708 MiB` | 400/400 walked |
