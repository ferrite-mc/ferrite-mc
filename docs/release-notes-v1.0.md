# Ferrite 1.0.0

> Official **1.0.0** release. Targets **Minecraft Java 26.3 (protocol 777)** with Folia-style
> regionized multithreading in pure Rust.

## Highlights

- **Pure-Rust parallel worldgen (`ferrite-worldgen`)**: Overworld, Nether, and End terrain,
  biomes, caves, and structures without a JVM host process. The seed-777 oracle comparison
  reaches **100.0000%** on End blocks, Nether biomes, and Nether ore recall, **99.974%** on
  Overworld surface columns, and **52/52** vanilla structures (Jigsaw + 20 non-Jigsaw).
- **Vanilla 26.3 gameplay completeness**: **90/90** living mobs, **161/161** entities,
  **49/49** block entities, **43/43** enchantments, **40/40** status effects, and **94/94**
  command roots (`91/94` exact tree parity). Redstone, hoppers, pistons, brewing, beacons,
  Nether/End portals, the dragon fight, and gateways are implemented and tested.
- **`.fworld` (`FWRD` v3) and Anvil storage (`ferrite-world`, `ferrite-server`)**: Per-chunk
  compressed cold store with streaming load (`0.19 ms` cold load), parallel NBT + LZ4 flush
  (`51.72 ms` for 64 chunks; `1.17 ms` incremental), `xxh32` integrity checks, and
  `Arc<Chunk>` copy-on-write across chunk caches, relighting, and flush snapshots. The
  `ferrite-convert` CLI supports Anvil ↔ `.fworld`, `snapshot`, `verify`, and `recompress`.
- **ScalableLux-style lighting pool (`ferrite-light`)**: Optional `--lighting-pool` worker pool
  with reusable per-worker engines and deterministic chunk ordering (**5.23×** on 8 workers,
  **0 mismatches** across 201,326,592 fixture block/kind checks).
- **Plugin ecosystem**: The Paper/Spigot/Folia `.jar` host covers **100% of non-NMS methods**
  across the core Bukkit/Paper API classes, alongside C-ABI v2 native plugins and the
  `.jar`-to-Rust bytecode converter (`ferrite-plugin-convert`).
- **Network and tick-loop optimizations**: Pre-compressed `Outbound::SharedFrame` chunk fan-out
  (**192.5×** on a 200-player 62 KiB broadcast), typed inbound decode without a per-packet body
  copy, batch `writev` for unencrypted pre-framed packets, writer compression/encryption
  offload, pooled `TrackScratch`, dense slot tracking, and lock-free hot paths.
- **Fast join pipeline**: Lazy `RuntimeRegistry` tables, cached configuration bundle, batched
  `PlayerInfo`, and pre-compressed permission-cached command frames.
- **Warm join and pipelined status replies**: registry directories and the 883 tag files load
  in parallel before `serve` accepts, and a vanilla `status_request` + `ping_request` pair is
  answered in one write. Repo-harness 20-bot join `p50` **44.26 → 4.27 ms**; pipelined SLP
  `c=1` **9,887 → 11,858 req/s** (2026-12-02).

## Verified benchmarks

Measured on a 12-vCPU Intel Xeon Platinum 8358 (`2.60 GHz`, 62 GiB RAM, Linux, OpenJDK
`25.0.5.1`) with `rustc` Edition 2024, `lto = "fat"`, `codegen-units = 1`, `mimalloc`:

![Ferrite vs Folia, Pumpkin, Paper and Vanilla 26.3](perf/2026-12-01/bench-servers.png)
![Bot concurrency](perf/2026-12-01/bench-bots.png)
![Worldgen scaling](perf/2026-12-01/bench-worldgen.png)
![Engine and storage hot paths](perf/2026-12-01/bench-hotpaths.png)
![Join and status pipeline fixes](perf/2026-12-01/bench-fixes.png)

| Metric | Result |
|---|---:|
| Cold boot ready (3-run median) | **69.0 ms** |
| Idle `VmRSS` | **44.0 MB** |
| 100-bot play-enter `p50` / `p99` | **45.59 / 60.82 ms** |
| 20-bot join `p50`, before → after (repo harness) | 44.26 → **4.27 ms** |
| 400-bot `superflat` / `fixture` avg MSPT | **1.460 / 3.882 ms** |
| 800-bot `superflat` / `fixture` avg MSPT (2026-11-29) | **4.848 / 4.893 ms** |
| SLP `c=32` (4 processes) | **14,854.8 req/s** |
| Overworld worldgen, 12 threads | **123.3 chunks/s** |
| Nether worldgen, 12 threads | **234.3 chunks/s** |
| End worldgen, 12 threads | **1,695.6 chunks/s** |
| 200-player chunk fan-out (`SharedFrame`) | **0.32 ms** |

The full benchmark report is [`docs/perf/2026-12-01/README.md`](perf/2026-12-01/README.md);
the 800-bot analysis is [`docs/perf/2026-11-28/800-bots.md`](perf/2026-11-28/800-bots.md).

## Version metadata

- Workspace version: **1.0.0** (`Cargo.toml`, `Cargo.lock`).
- GUI version indicator and release workflow default tag: **v1.0.0**.
- Release notes for later numbered milestones are retained as historical documents.

## Known limitations

- Real Minecraft 26.3 client visual/UI verification remains manual
  ([`docs/manual-checklist.md`](manual-checklist.md)). Automated verification uses protocol
  bots, `wirecheck`, and the worldgen oracle.
- Portable archives do not bundle Mojang data. Generate `vanilla/26.3/generated/` locally with
  Java 25 and `tools/fetch_vanilla.py`.
- Mojang code and assets are not distributed with Ferrite. Minecraft is a trademark of Mojang
  Studios; Ferrite is unofficial and not affiliated with Mojang or Microsoft.

## Release packages

- `Ferrite-v1.0.0-ubuntu-x86_64.tar.gz`
- `Ferrite-v1.0.0-windows-x86_64.zip`
- `ferrite-convert-v1.0.0-ubuntu-x86_64` / `ferrite-convert-v1.0.0-windows-x86_64.exe`

The portable packages contain the server and converter binaries, `LICENSE`, `NOTICE.md`, and
`START-HERE.txt`. Vanilla-generated data is prepared locally from the official server jar.

## License

Ferrite is licensed under **GPL-3.0-or-later**. See [`LICENSE`](../LICENSE) and
[`NOTICE.md`](../NOTICE.md).
