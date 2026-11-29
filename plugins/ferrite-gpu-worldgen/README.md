# ferrite-gpu-worldgen (v0.4.0)

Cross-platform GPU-accelerated Worldgen & Chunkgen dynamic native plugin for **Ferrite-MC** (`wgpu` compute shaders on **Vulkan / DirectX 12 / Metal**), now supporting **Overworld, Nether, and End**!

## Features (v0.4.0)

1. **Multi-Dimension WGSL Compute Shaders**:
   - **Overworld (`0`)**: 2D continentalness + ridge + 3D detail + spaghetti caves (`5×49×5 = 1,225` corners/chunk).
   - **Nether (`1`)**: Bedrock ceiling/floor gradient + 3D cavernous netherrack + lava sea (`5×17×5 = 425` corners/chunk).
   - **End (`2`)**: Main island + outer island rings + 3D overhang shaping (`3×33×3 = 297` corners/chunk).
2. **Automatic 8×8 Tile GPU Batching + `/pregen`**:
   - Normal exploration automatically dispatches aligned 8×8 tiles (64 chunks per GPU pass).
   - `/pregen <radius> [overworld|nether|end]` batches up to 256 chunks per GPU dispatch and reports chunks/s.
3. **Explicit AVX2 Runtime Fallback**:
   - When this GPU plugin is unloaded or no GPU adapter is present, Ferrite automatically runs pure-Rust CPU worldgen with runtime-dispatched **x86-64 AVX2** SIMD (`is_x86_feature_detected!("avx2")`) + scalar fallback.
4. **Live Telemetry**:
   - Prometheus `/metrics` & live JSON `/metrics.json` report `ferrite_gpu_worldgen_active`, `ferrite_gpu_worldgen_chunks_total`, `ferrite_gpu_worldgen_dispatches_total`, and `ferrite_cpu_avx2_active`.

## Build & Install

```bash
# 1. Apply the host patch to ferrite-mc-main
#    - On clean ferrite-mc-main 3.zip: git apply ferrite-mc-all-in-one.patch
#    - On top of previous GPU patch:   git apply ferrite-mc-wave3-all.patch
cargo test --workspace

# 2. Build the GPU plugin
cd ferrite-gpu-worldgen
cargo build --release

# 3. Copy compiled library into Ferrite's native plugins folder:
# Windows: target/release/ferrite_gpu_worldgen.dll -> plugins/native/
# Linux:   target/release/libferrite_gpu_worldgen.so -> plugins/native/
# macOS:   target/release/libferrite_gpu_worldgen.dylib -> plugins/native/
```

## In-Game Commands

- `/gpuworldgen` — Shows active GPU adapter & backend (Vulkan / DX12 / Metal).
- `/gpuworldgen bench [chunks] [overworld|nether|end]` — Runs a GPU corner-grid benchmark.
- `/pregen <radius> [overworld|nether|end]` — Pregenerates a `(2r+1)²` chunk square using GPU batching.

## New in v0.4.0
- **In-VRAM Skylight & Surface Heightmap Pass** (`skylight_heightmap`)
- **GPU 6D Climate Noise** (`ferrite_gpu_generate_climate_batch`)
- **Ping-Pong Double-Buffered Async Overlap** (`submit_batch_async` / `collect_batch`)
- **Mega-TNT Batch Raycast Offload** (`ferrite_gpu_explode_batch` + `/gpuworldgen bench-tnt [N]`, auto-enabled for >= 16 simultaneous explosions)
