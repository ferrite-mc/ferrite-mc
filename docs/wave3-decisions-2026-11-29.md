# Wave 3 patch: what was applied and what was not

Applied: `/pregen` (commit 5ede6bca), WRITEV-ZERO-COPY (2d4336f1), EXPLICIT-AVX2-SUPPORT
(`ferrite_worldgen::noise::simd_capability_summary`, logged at startup).

Not applied, with reasons:

- **ARC-CACHED-RECIPE-SNAPSHOT**: the coordinator only builds a snapshot when the online
  membership or recipe revision changed (`last_rec_state`), so every submitted snapshot is already
  a fresh clone; sharing it through `Arc` would save nothing.
- **SO-REUSEPORT**: `SO_REUSEPORT` lets a second process bind the same port silently; a Minecraft
  server wants the bind to fail instead. Intentionally skipped.
- **DENSITY-RPN-VM**: a bytecode evaluator for density functions. The tree evaluator is what the
  bit-exact vanilla parity work (f32 splines, interpolation, aquifer) is verified against; a second
  evaluator would need its own parity proof and no profile shows tree dispatch as the bottleneck.
- **DENSE-SLOT-VISIBILITY**, **LIGHT-PENDING-BITMASK**: micro-optimisations with no measured
  benefit in the existing benches (`docs/bench-2026-11-29.md`); not applied without a profile.
- **METRICS-GPU-AVX2**, **GPU-WORLDGEN-***: telemetry for a GUI and the optional GPU plugin ABI;
  the GPU plugin crate is not part of this repository.

> 2026-12-05: the GPU worldgen plugin, its host bridge (`game::gpu_worldgen`), the `gpu-accel` setting and
> `--gpu-accel` flags, the GUI switch and the C-ABI symbols in `ferrite-dynamic-plugins` were removed. Old
> config files that still carry `gpu-accel` keep loading (the top-level table ignores unknown keys).
