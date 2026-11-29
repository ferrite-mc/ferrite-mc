//! `ferrite-gpu-worldgen`: Cross-platform GPU compute worldgen & chunkgen extension plugin
//! for Ferrite (`wgpu` — Vulkan, DirectX 12, Metal).

pub mod abi;
pub mod gpu;

pub use gpu::{ChunkCoord, GpuBatchOutput, GpuWorldgenEngine, GpuWorldgenError};
