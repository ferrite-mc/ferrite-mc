//! Exact C-ABI v1 plugin vtable matching `ferrite-dynamic-plugins` (`FERRITE_NATIVE_ABI_VERSION = 1`).
//! v0.4.0 adds GPU 6D climate, in-VRAM skylight/heightmap, Ping-Pong async overlap, and Mega-TNT batch raycasts.

use std::slice;
use std::sync::OnceLock;
use std::time::Instant;

use crate::gpu::{ChunkCoord, ExplosionSpec, GpuWorldgenEngine};

pub const FERRITE_NATIVE_ABI_VERSION: u32 = 1;

static PLUGIN_NAME: &[u8] = b"ferrite-gpu-worldgen";
static PLUGIN_VERSION: &[u8] = b"0.4.0";

static ENGINE: OnceLock<Result<GpuWorldgenEngine, String>> = OnceLock::new();

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FerritePluginVTable {
    pub abi_version: u32,
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub version_ptr: *const u8,
    pub version_len: usize,
    pub on_enable: Option<extern "C" fn()>,
    pub on_disable: Option<extern "C" fn()>,
    pub on_player_join:
        Option<extern "C" fn(uuid_ptr: *const u8, name_ptr: *const u8, name_len: usize)>,
    pub on_player_quit:
        Option<extern "C" fn(uuid_ptr: *const u8, name_ptr: *const u8, name_len: usize)>,
    pub on_chat:
        Option<extern "C" fn(uuid_ptr: *const u8, msg_ptr: *const u8, msg_len: usize) -> u8>,
    pub on_block_break: Option<extern "C" fn(uuid_ptr: *const u8, x: i32, y: i32, z: i32) -> u8>,
    pub on_block_place: Option<extern "C" fn(uuid_ptr: *const u8, x: i32, y: i32, z: i32) -> u8>,
    pub on_command: Option<
        extern "C" fn(
            uuid_ptr: *const u8,
            line_ptr: *const u8,
            line_len: usize,
            out_buf: *mut u8,
            out_cap: usize,
        ) -> isize,
    >,
}

unsafe impl Send for FerritePluginVTable {}
unsafe impl Sync for FerritePluginVTable {}

fn get_engine() -> &'static Result<GpuWorldgenEngine, String> {
    ENGINE.get_or_init(|| GpuWorldgenEngine::new(0).map_err(|e| e.to_string()))
}

extern "C" fn on_enable() {
    let _ = get_engine();
}

extern "C" fn on_disable() {}

extern "C" fn on_command(
    _uuid_ptr: *const u8,
    line_ptr: *const u8,
    line_len: usize,
    out_buf: *mut u8,
    out_cap: usize,
) -> isize {
    if line_ptr.is_null() || line_len == 0 || out_buf.is_null() || out_cap == 0 {
        return -1;
    }
    let line = unsafe { std::str::from_utf8(slice::from_raw_parts(line_ptr, line_len)) }
        .unwrap_or("")
        .trim();
    let trimmed = line.strip_prefix('/').unwrap_or(line);
    if !trimmed.starts_with("gpuworldgen") {
        return -1;
    }

    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    let reply = match parts.get(1).copied() {
        Some("bench") => {
            let count = parts
                .get(2)
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(256)
                .clamp(1, 4096);
            let (dim_id, dim_name, min_y, cw, ch, cy, sea) = match parts.get(3).copied() {
                Some("nether") => (1u32, "nether", 0, 4, 8, 17, 32),
                Some("end") => (2u32, "end", 0, 8, 4, 33, 0),
                _ => (0u32, "overworld", -64, 4, 8, 49, 63),
            };
            match get_engine() {
                Ok(engine) => {
                    let side = (count as f64).sqrt().ceil() as i32;
                    let coords: Vec<ChunkCoord> = (0..count)
                        .map(|i| ChunkCoord {
                            cx: (i as i32) % side,
                            cz: (i as i32) / side,
                        })
                        .collect();
                    let t0 = Instant::now();
                    match engine.generate_batch(424242, dim_id, &coords, min_y, cw, ch, cy, sea) {
                        Ok(out) => {
                            let ms = t0.elapsed().as_secs_f64() * 1000.0;
                            let cps = (count as f64) / (ms / 1000.0);
                            format!(
                                "[ferrite-gpu-worldgen] {} | {} {} chunks ({} corners + {} heights) in {:.2} ms ({:.0} chunks/s)",
                                engine.adapter_summary(),
                                dim_name,
                                count,
                                out.densities.len(),
                                out.surface_heights.len(),
                                ms,
                                cps
                            )
                        }
                        Err(e) => format!("[ferrite-gpu-worldgen] bench failed: {e}"),
                    }
                }
                Err(e) => format!("[ferrite-gpu-worldgen] GPU unavailable (CPU fallback active): {e}"),
            }
        }
        Some("bench-tnt") => {
            let count = parts
                .get(2)
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(64)
                .clamp(1, 1024);
            match get_engine() {
                Ok(engine) => {
                    let specs: Vec<ExplosionSpec> = (0..count)
                        .map(|i| ExplosionSpec {
                            ox: (i as f32) * 3.0,
                            oy: 64.0,
                            oz: 0.0,
                            power: 4.0,
                        })
                        .collect();
                    let t0 = Instant::now();
                    match engine.explode_batch(424242, &specs) {
                        Ok(rays) => {
                            let ms = t0.elapsed().as_secs_f64() * 1000.0;
                            format!(
                                "[ferrite-gpu-worldgen] {} | {} Mega-TNT explosions ({} rays) in {:.2} ms",
                                engine.adapter_summary(),
                                count,
                                rays.len(),
                                ms
                            )
                        }
                        Err(e) => format!("[ferrite-gpu-worldgen] bench-tnt failed: {e}"),
                    }
                }
                Err(e) => format!("[ferrite-gpu-worldgen] GPU unavailable: {e}"),
            }
        }
        _ => match get_engine() {
            Ok(engine) => format!(
                "[ferrite-gpu-worldgen] v0.4.0 active on {} (Overworld/Nether/End + Skylight + 6D Climate + Mega-TNT) | Usage: /gpuworldgen bench [chunks] [dim] | bench-tnt [N]",
                engine.adapter_summary()
            ),
            Err(e) => format!("[ferrite-gpu-worldgen] CPU fallback mode ({e})"),
        },
    };

    let bytes = reply.as_bytes();
    let n = bytes.len().min(out_cap);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, n);
    }
    n as isize
}

static VTABLE: FerritePluginVTable = FerritePluginVTable {
    abi_version: FERRITE_NATIVE_ABI_VERSION,
    name_ptr: PLUGIN_NAME.as_ptr(),
    name_len: PLUGIN_NAME.len(),
    version_ptr: PLUGIN_VERSION.as_ptr(),
    version_len: PLUGIN_VERSION.len(),
    on_enable: Some(on_enable),
    on_disable: Some(on_disable),
    on_player_join: None,
    on_player_quit: None,
    on_chat: None,
    on_block_break: None,
    on_block_place: None,
    on_command: Some(on_command),
};

#[unsafe(no_mangle)]
pub extern "C" fn ferrite_plugin_entry() -> *const FerritePluginVTable {
    &VTABLE
}

/// # Safety
///
/// `coords_ptr` must point to `chunk_count` valid [`ChunkCoord`] values, and `out_densities` /
/// `out_classes` must each be valid for writes of `chunk_count * cell_w * cell_h * cells_y`
/// `f32` / `u32` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ferrite_gpu_generate_density_batch(
    seed: u64,
    dimension: u32,
    coords_ptr: *const ChunkCoord,
    chunk_count: usize,
    min_y: i32,
    cell_w: u32,
    cell_h: u32,
    cells_y: u32,
    sea_level: i32,
    out_densities: *mut f32,
    out_classes: *mut u32,
) -> i32 {
    if coords_ptr.is_null()
        || out_densities.is_null()
        || out_classes.is_null()
        || chunk_count == 0
        || cell_w == 0
        || cell_h == 0
        || cells_y == 0
    {
        return -1;
    }
    let Ok(engine) = get_engine() else {
        return -1;
    };
    let coords = unsafe { slice::from_raw_parts(coords_ptr, chunk_count) };
    let Ok(out) = engine.generate_batch(
        seed, dimension, coords, min_y, cell_w, cell_h, cells_y, sea_level,
    ) else {
        return -1;
    };
    let n = out.densities.len();
    unsafe {
        std::ptr::copy_nonoverlapping(out.densities.as_ptr(), out_densities, n);
        std::ptr::copy_nonoverlapping(out.block_classes.as_ptr(), out_classes, n);
    }
    0
}

/// Optional C-ABI hook for GPU 6D climate noise (`chunk_count * 16 * 6` floats).
///
/// # Safety
///
/// `coords_ptr` must point to `chunk_count` valid [`ChunkCoord`] values, and `out_climate` must
/// be valid for writes of `chunk_count * 16 * 6` `f32` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ferrite_gpu_generate_climate_batch(
    seed: u64,
    coords_ptr: *const ChunkCoord,
    chunk_count: usize,
    out_climate: *mut f32,
) -> i32 {
    if coords_ptr.is_null() || out_climate.is_null() || chunk_count == 0 {
        return -1;
    }
    let Ok(engine) = get_engine() else {
        return -1;
    };
    let coords = unsafe { slice::from_raw_parts(coords_ptr, chunk_count) };
    let Ok(out) = engine.generate_climate_batch(seed, coords) else {
        return -1;
    };
    unsafe {
        std::ptr::copy_nonoverlapping(out.as_ptr(), out_climate, out.len());
    }
    0
}

/// Optional C-ABI hook for Mega-TNT batch explosion raycasts (`explosion_count * 1352` floats).
///
/// # Safety
///
/// `specs_ptr` must point to `explosion_count` valid [`ExplosionSpec`] values, and `out_reaches`
/// must be valid for writes of `explosion_count * 1352` `f32` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ferrite_gpu_explode_batch(
    seed: u64,
    specs_ptr: *const ExplosionSpec,
    explosion_count: usize,
    out_reaches: *mut f32,
) -> i32 {
    if specs_ptr.is_null() || out_reaches.is_null() || explosion_count == 0 {
        return -1;
    }
    let Ok(engine) = get_engine() else {
        return -1;
    };
    let specs = unsafe { slice::from_raw_parts(specs_ptr, explosion_count) };
    let Ok(out) = engine.explode_batch(seed, specs) else {
        return -1;
    };
    unsafe {
        std::ptr::copy_nonoverlapping(out.as_ptr(), out_reaches, out.len());
    }
    0
}
