# Worldgen snapshot-sharing experiment

This was a development measurement on branch `perf/tracker-hotpath`; the change shipped in the
1.2.2 release tree (PR #30). It is not a release benchmark and the host load was not sampled, so
treat small timing differences as noise.

## Change

The Overworld exact-ore feature host needs the same raw terrain snapshot as the chunk's own feature
pass. Previously, `terrain_only` was copied from the raw block buffer and then cloned again for the
host's `Terrain`. `Terrain::blocks` now uses `Arc<[u16]>`, so the host and the current chunk share
the snapshot. On a 384-block chunk this removes one 192 KiB block-buffer copy and its allocation per
generated chunk. Paths that modify a terrain snapshot still make their own `Vec` copy.

## Before and after

Command for both runs:

```sh
cargo run --release -p ferrite-server --example worldgen_bench -- <csv-path>
```

The benchmark uses seed `12345`, 256 Overworld chunks × 5 repetitions for thread scaling, then 128
chunks × 3 repetitions per dimension. It measures full `RustGenerator::generate` (terrain,
structures and decoration), without lighting or serialization.

| Overworld workers | Before | After | Result |
|---:|---:|---:|---|
| 1 | 19.7 chunks/s (14.5–20.8) | 19.7 (14.9–20.2) | no change |
| 4 | 66.9 (60.8–68.0) | 68.5 (60.4–70.3) | ranges overlap |
| 11 | 106.7 (106.4–108.8) | 107.5 (105.5–108.8) | ranges overlap |
| 12 | 106.1 (104.9–109.0) | 108.5 (106.6–109.4) | ranges overlap |

The 12-worker point estimate is 2.3% higher, but the ranges overlap and p99 chunk time moved from
255.30 ms to 276.93 ms. **A reliable throughput improvement was not established.** The measured
benefit is the removed full-buffer copy and temporary allocation; no block-hash parity comparison
was run in this experiment.

Two follow-up ideas were measured and discarded: row-major height scans did not improve full
worldgen throughput, and reusing the already-computed surface heights had no consistent benefit.
Neither is present in the final change.

Raw CSV files were kept in `/tmp/ferrite-worldgen-before.csv` and
`/tmp/ferrite-worldgen-after.csv` on the measurement host.
