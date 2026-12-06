# Ferrite v1.0.4 — Extreme-Load Benchmark Report

Measured on `v1.0.4` (2026-12-06) on a shared 12-vCPU Xeon 8358, 62 GiB RAM, Linux (`--release`, `lto = "fat"`).
Raw harness outputs live in [`raw/`](raw/) and parsed metrics in [`metrics.json`](metrics.json).

![Extreme scaling](extreme-scaling.png)
![Extreme views](extreme-views.png)
![Extreme joins](extreme-joins.png)

## Full Run Matrix (`v0.5.0 → v1.0.0 → v1.0.1 → v1.0.4`)

| Scenario | `v0.5.0` Avg | `v1.0.0` Avg | `v1.0.1` Avg | **`v1.0.4` Avg / `p99`** | Total (`v0.5.0 → v1.0.4`) | Peak RSS | Outcome |
|---|---:|---:|---:|---:|---:|---:|---|
| 100 bots · view 2 | `2.33 ms` | `2.19 ms` | `2.08 ms` | **`2.00 / 12.01 ms`** | **▼ `-14.2%`** | `199 MiB` | 100/100 walked |
| 200 bots · view 2 | `2.75 ms` | `2.70 ms` | `2.79 ms` | `2.87 / 13.73 ms` | ▲ `+4.4%` (`p99 -3.9%`) | `243 MiB` | 200/200 walked |
| 400 bots · view 2 | `4.81 ms` | `4.61 ms` | `4.65 ms` | **`4.43 / 16.46 ms`** | **▼ `-7.9%`** | **`390 MiB`** | 400/400 walked |
| 600 bots · view 2 | `7.60 ms` | `6.95 ms` | `7.31 ms` | **`6.97 / 23.30 ms`** | **▼ `-8.3%`** | `617 MiB` | 600/600 walked |
| **800 bots · view 2** | `9.29 ms` | `7.71 ms` | `8.36 ms` | **`7.88 / 23.87 ms`** | **▼ `-15.2%` (`p99 -24.8%`)** | `890 MiB` | 800/800 walked |
| **1,000 bots · view 2** | `9.48 ms` | `10.63 ms` | `8.96 ms` | **`9.31 / 31.64 ms`** | **▼ `-1.8%` (`p99 -13.4%`)** | `1,027 MiB` | 1,000/1,000 walked |
| **800 bots · 1 ms storm** | `8.37 ms` | `8.82 ms` | `8.79 ms` | **`7.66 / 28.13 ms`** | **▼ `-8.5%`** | `826 MiB` | 800/800 walked |
| **800 bots · idle (view 2)** | `4.95 ms` | `4.49 ms` | `4.53 ms` | **`3.90 / 19.50 ms`** | **▼ `-21.2%`** | **`490 MiB`** | 800/800 joined |
| **400 bots · view 6 · 16 MiB** | `14.21 ms` | `14.54 ms` | `13.62 ms` | **`11.64 / 33.44 ms`** | **▼ `-18.1%` (`p99 -20.7%`)** | `584 MiB` | 400/400 walked |
| **800 bots · view 6 · 16 MiB** | `22.15 ms` | `22.19 ms` | `18.28 ms` | **`18.22 / 45.47 ms`** | **▼ `-17.7%` (`p99 -20.8%`)** | `1,013 MiB` | 800/800 walked |
| 800 bots · view 6 · 2 MiB | `8.18 ms` | `8.37 ms` | `6.59 ms` | **`6.14 / 22.47 ms`** | **▼ `-24.9%`** | `291 MiB` | **152/800** survived (slow-client policy) |
| **400 bots · view 10 · 16 MiB** | `38.48 ms` | `38.83 ms` | `35.67 ms` | **`35.89 / 68.33 ms`** | **▼ `-6.7%`** | `686 MiB` | 400/400 walked |
| 800 bots · view 10 · 32 MiB | `58.50 ms` | `51.84 ms` | `49.81 ms` | **`52.43 / 90.58 ms`** | **▼ `-10.4%` (`p99 -14.2%`)** | `1,017 MiB` | 800/800 walked (534 ticks/30 s) |
| 200 bots · view 16 · 32 MiB | `27.66 ms` | `25.36 ms` | `25.57 ms` | **`26.93 / 47.98 ms`** | **▼ `-2.6%`** | `528 MiB` | 200/200 walked |
| **400 bots · view 10 · forceload** | `38.13 ms` | `37.73 ms` | `38.03 ms` | **`35.78 / 65.63 ms`** | **▼ `-6.2%`** | `698 MiB` | 400/400 walked |
