//! Cross-platform `wgpu` compute engine v0.4.0:
//! - Overworld / Nether / End corner density grids
//! - In-VRAM vertical skylight & surface heightmap pass
//! - GPU 6D climate parameter noise pass
//! - Ping-Pong double-buffered async overlap (`AsyncBatchHandle`)
//! - Mega-TNT batch explosion raycast (`explode_batch`, threshold >= 16)

use std::sync::Mutex;

use bytemuck::{Pod, Zeroable};
use thiserror::Error;
use wgpu::util::DeviceExt;

const SHADER_WGSL: &str = include_str!("worldgen.wgsl");

#[derive(Debug, Error)]
pub enum GpuWorldgenError {
    #[error("no compatible Vulkan/DX12/Metal GPU adapter found")]
    NoAdapter,
    #[error("failed to request GPU compute device: {0}")]
    RequestDevice(#[from] wgpu::RequestDeviceError),
    #[error("GPU buffer map failed")]
    BufferMap,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BatchParams {
    seed_lo: u32,
    seed_hi: u32,
    min_y: i32,
    cell_w: u32,
    cell_h: u32,
    cells_x: u32,
    cells_y: u32,
    cells_z: u32,
    sea_level: i32,
    chunk_count: u32,
    dimension: u32,
    base_freq: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug)]
pub struct ChunkCoord {
    pub cx: i32,
    pub cz: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug)]
pub struct ExplosionSpec {
    pub ox: f32,
    pub oy: f32,
    pub oz: f32,
    pub power: f32,
}

pub struct GpuBatchOutput {
    pub densities: Vec<f32>,
    pub block_classes: Vec<u32>,
    pub surface_heights: Vec<f32>,
    pub cells_per_chunk: usize,
}

/// Ping-Pong async handle allowing the CPU to finish chunk tile N while the GPU computes tile N+1.
pub struct AsyncBatchHandle {
    read_density: wgpu::Buffer,
    read_class: wgpu::Buffer,
    read_height: wgpu::Buffer,
    cells_per_chunk: usize,
}

/// Reusable VRAM working buffers + bind groups for `submit_batch_async`.
/// Eliminates 6 VRAM buffer allocations and 2 bind-group creations per GPU dispatch.
struct DensityWorkBuffers {
    seed: u64,
    coords_cap: u64,
    out_cap: u64,
    height_cap: u64,
    params_buf: wgpu::Buffer,
    coords_buf: wgpu::Buffer,
    density_buf: wgpu::Buffer,
    class_buf: wgpu::Buffer,
    height_buf: wgpu::Buffer,
    _dummy_exp: wgpu::Buffer,
    bg0: wgpu::BindGroup,
    bg1: wgpu::BindGroup,
}

pub struct GpuWorldgenEngine {
    adapter_name: String,
    backend_name: String,
    device: wgpu::Device,
    queue: wgpu::Queue,
    density_pipeline: wgpu::ComputePipeline,
    skylight_pipeline: wgpu::ComputePipeline,
    climate_pipeline: wgpu::ComputePipeline,
    explode_pipeline: wgpu::ComputePipeline,
    bg0_layout: wgpu::BindGroupLayout,
    bg1_layout: wgpu::BindGroupLayout,
    perm_state: Mutex<(u64, wgpu::Buffer)>,
    work_bufs: Mutex<Option<DensityWorkBuffers>>,
}

impl GpuWorldgenEngine {
    pub fn new(initial_seed: u64) -> Result<Self, GpuWorldgenError> {
        pollster::block_on(Self::new_async(initial_seed))
    }

    async fn new_async(initial_seed: u64) -> Result<Self, GpuWorldgenError> {
        let instance = wgpu::Instance::default();
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .ok_or(GpuWorldgenError::NoAdapter)?;

        let info = adapter.get_info();
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("ferrite-gpu-worldgen-v040"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: wgpu::MemoryHints::Performance,
                },
                None,
            )
            .await?;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ferrite-worldgen-wgsl-v040"),
            source: wgpu::ShaderSource::Wgsl(SHADER_WGSL.into()),
        });

        let make_pipe = |entry: &'static str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: None,
                module: &shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };

        let density_pipeline = make_pipe("main");
        let skylight_pipeline = make_pipe("skylight_heightmap");
        let climate_pipeline = make_pipe("climate_6d");
        let explode_pipeline = make_pipe("explode_batch");

        let bg0_layout = density_pipeline.get_bind_group_layout(0);
        let bg1_layout = skylight_pipeline.get_bind_group_layout(1);
        let perm_buffer = create_perm_buffer(&device, initial_seed);

        Ok(Self {
            adapter_name: info.name,
            backend_name: format!("{:?}", info.backend),
            device,
            queue,
            density_pipeline,
            skylight_pipeline,
            climate_pipeline,
            explode_pipeline,
            bg0_layout,
            bg1_layout,
            perm_state: Mutex::new((initial_seed, perm_buffer)),
            work_bufs: Mutex::new(None),
        })
    }

    pub fn adapter_summary(&self) -> String {
        format!("{} ({})", self.adapter_name, self.backend_name)
    }

    /// Submits a density + in-VRAM skylight/heightmap batch asynchronously (Ping-Pong step 1).
    #[allow(clippy::too_many_arguments)]
    pub fn submit_batch_async(
        &self,
        seed: u64,
        dimension: u32,
        coords: &[ChunkCoord],
        min_y: i32,
        cell_w: u32,
        cell_h: u32,
        cells_y: u32,
        sea_level: i32,
    ) -> Result<AsyncBatchHandle, GpuWorldgenError> {
        let cell_w = cell_w.max(1);
        let cell_h = cell_h.max(1);
        let cells_x = 16 / cell_w + 1;
        let cells_z = 16 / cell_w + 1;
        let xz_count = (cells_x * cells_z) as usize;
        let chunk_count = coords.len() as u32;
        let cells_per_chunk = xz_count * (cells_y as usize);
        let total_cells = coords.len().max(1) * cells_per_chunk;

        let params = BatchParams {
            seed_lo: seed as u32,
            seed_hi: (seed >> 32) as u32,
            min_y,
            cell_w,
            cell_h,
            cells_x,
            cells_y,
            cells_z,
            sea_level,
            chunk_count,
            dimension,
            base_freq: 0.008,
        };
        let coords_bytes_slice: &[u8] = bytemuck::cast_slice(coords);
        let coords_bytes = (coords_bytes_slice.len().max(8)) as u64;
        let out_bytes = (total_cells * std::mem::size_of::<f32>()) as u64;
        let height_bytes = ((coords.len().max(1) * xz_count) * std::mem::size_of::<f32>()) as u64;

        let read_density = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback-densities"),
            size: out_bytes,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let read_class = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback-classes"),
            size: out_bytes,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let read_height = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback-heights"),
            size: height_bytes,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mut work_guard = self.work_bufs.lock().unwrap_or_else(|p| p.into_inner());
        let needs_alloc = match work_guard.as_ref() {
            Some(b) => {
                b.seed != seed
                    || b.coords_cap < coords_bytes
                    || b.out_cap < out_bytes
                    || b.height_cap < height_bytes
            }
            None => true,
        };
        if needs_alloc {
            let coords_cap = coords_bytes.next_power_of_two().max(512);
            let out_cap = out_bytes.next_power_of_two().max(65536);
            let height_cap = height_bytes.next_power_of_two().max(4096);
            let params_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("worldgen-params"),
                size: std::mem::size_of::<BatchParams>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let coords_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("worldgen-coords"),
                size: coords_cap,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let density_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("worldgen-densities"),
                size: out_cap,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            });
            let class_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("worldgen-classes"),
                size: out_cap,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            });
            let height_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("worldgen-heights"),
                size: height_cap,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            });
            let dummy_exp = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("dummy-exp"),
                contents: bytemuck::bytes_of(&ExplosionSpec { ox: 0.0, oy: 0.0, oz: 0.0, power: 0.0 }),
                usage: wgpu::BufferUsages::STORAGE,
            });
            let bg0 = {
                let mut perm_guard = self.perm_state.lock().unwrap_or_else(|p| p.into_inner());
                if perm_guard.0 != seed {
                    *perm_guard = (seed, create_perm_buffer(&self.device, seed));
                }
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("worldgen-bg0"),
                    layout: &self.bg0_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: params_buf.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: perm_guard.1.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 2, resource: coords_buf.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 3, resource: density_buf.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 4, resource: class_buf.as_entire_binding() },
                    ],
                })
            };
            let bg1 = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("worldgen-bg1"),
                layout: &self.bg1_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: height_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: dummy_exp.as_entire_binding() },
                ],
            });
            *work_guard = Some(DensityWorkBuffers {
                seed,
                coords_cap,
                out_cap,
                height_cap,
                params_buf,
                coords_buf,
                density_buf,
                class_buf,
                height_buf,
                _dummy_exp: dummy_exp,
                bg0,
                bg1,
            });
        }
        let bufs = work_guard.as_ref().unwrap();
        self.queue.write_buffer(&bufs.params_buf, 0, bytemuck::bytes_of(&params));
        if !coords_bytes_slice.is_empty() {
            self.queue.write_buffer(&bufs.coords_buf, 0, coords_bytes_slice);
        }

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("worldgen-encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("density-pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.density_pipeline);
            pass.set_bind_group(0, &bufs.bg0, &[]);
            pass.dispatch_workgroups((cells_x * cells_z).div_ceil(8), cells_y.div_ceil(8), chunk_count);
        }
        {
            // Second pass runs directly on VRAM `density_buf` with zero PCIe round-trip!
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("skylight-heightmap-pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.skylight_pipeline);
            pass.set_bind_group(0, &bufs.bg0, &[]);
            pass.set_bind_group(1, &bufs.bg1, &[]);
            pass.dispatch_workgroups((cells_x * cells_z).div_ceil(64), 1, chunk_count);
        }
        encoder.copy_buffer_to_buffer(&bufs.density_buf, 0, &read_density, 0, out_bytes);
        encoder.copy_buffer_to_buffer(&bufs.class_buf, 0, &read_class, 0, out_bytes);
        encoder.copy_buffer_to_buffer(&bufs.height_buf, 0, &read_height, 0, height_bytes);
        self.queue.submit(Some(encoder.finish()));

        Ok(AsyncBatchHandle {
            read_density,
            read_class,
            read_height,
            cells_per_chunk,
        })
    }

    /// Collects results from an in-flight `AsyncBatchHandle` (Ping-Pong step 2).
    pub fn collect_batch(&self, handle: AsyncBatchHandle) -> Result<GpuBatchOutput, GpuWorldgenError> {
        let densities: Vec<f32> = read_back(&self.device, &handle.read_density)?;
        let block_classes: Vec<u32> = read_back(&self.device, &handle.read_class)?;
        let surface_heights: Vec<f32> = read_back(&self.device, &handle.read_height)?;
        Ok(GpuBatchOutput {
            densities,
            block_classes,
            surface_heights,
            cells_per_chunk: handle.cells_per_chunk,
        })
    }

    /// Synchronous convenience wrapper combining `submit_batch_async` + `collect_batch`.
    #[allow(clippy::too_many_arguments)]
    pub fn generate_batch(
        &self,
        seed: u64,
        dimension: u32,
        coords: &[ChunkCoord],
        min_y: i32,
        cell_w: u32,
        cell_h: u32,
        cells_y: u32,
        sea_level: i32,
    ) -> Result<GpuBatchOutput, GpuWorldgenError> {
        if coords.is_empty() {
            return Ok(GpuBatchOutput {
                densities: Vec::new(),
                block_classes: Vec::new(),
                surface_heights: Vec::new(),
                cells_per_chunk: 0,
            });
        }
        let handle = self.submit_batch_async(
            seed, dimension, coords, min_y, cell_w, cell_h, cells_y, sea_level,
        )?;
        self.collect_batch(handle)
    }

    /// Evaluates 6D climate noise `(T, H, C, E, W, D)` on GPU for 16 4x4 columns per chunk.
    pub fn generate_climate_batch(
        &self,
        seed: u64,
        coords: &[ChunkCoord],
    ) -> Result<Vec<f32>, GpuWorldgenError> {
        if coords.is_empty() {
            return Ok(Vec::new());
        }
        let chunk_count = coords.len() as u32;
        let out_floats = coords.len() * 16 * 6;
        let out_bytes = (out_floats * std::mem::size_of::<f32>()) as u64;
        let params = BatchParams {
            seed_lo: seed as u32,
            seed_hi: (seed >> 32) as u32,
            min_y: -64,
            cell_w: 4,
            cell_h: 8,
            cells_x: 5,
            cells_y: 49,
            cells_z: 5,
            sea_level: 63,
            chunk_count,
            dimension: 0,
            base_freq: 0.008,
        };
        let params_buf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("climate-params"),
            contents: bytemuck::bytes_of(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let coords_buf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("climate-coords"),
            contents: bytemuck::cast_slice(coords),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let dummy = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("climate-dummy"),
            size: 16,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let out_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("climate-out"),
            size: out_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let read_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("climate-read"),
            size: out_bytes,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bg0 = {
            let mut perm_guard = self.perm_state.lock().unwrap_or_else(|p| p.into_inner());
            if perm_guard.0 != seed {
                *perm_guard = (seed, create_perm_buffer(&self.device, seed));
            }
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("climate-bg0"),
                layout: &self.bg0_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: params_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: perm_guard.1.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: coords_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: dummy.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 4, resource: dummy.as_entire_binding() },
                ],
            })
        };
        let bg1 = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("climate-bg1"),
            layout: &self.bg1_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: out_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: dummy.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("climate-encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("climate-pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.climate_pipeline);
            pass.set_bind_group(0, &bg0, &[]);
            pass.set_bind_group(1, &bg1, &[]);
            pass.dispatch_workgroups((chunk_count.saturating_mul(16)).div_ceil(64), 1, 1);
        }
        encoder.copy_buffer_to_buffer(&out_buf, 0, &read_buf, 0, out_bytes);
        self.queue.submit(Some(encoder.finish()));
        read_back(&self.device, &read_buf)
    }

    /// Evaluates Mega-TNT batch raycasts (1,352 rays per explosion) on GPU.
    pub fn explode_batch(
        &self,
        seed: u64,
        specs: &[ExplosionSpec],
    ) -> Result<Vec<f32>, GpuWorldgenError> {
        if specs.is_empty() {
            return Ok(Vec::new());
        }
        let exp_count = specs.len() as u32;
        let out_floats = specs.len() * 1352;
        let out_bytes = (out_floats * std::mem::size_of::<f32>()) as u64;
        let params = BatchParams {
            seed_lo: seed as u32,
            seed_hi: (seed >> 32) as u32,
            min_y: 0,
            cell_w: 4,
            cell_h: 8,
            cells_x: 5,
            cells_y: 49,
            cells_z: 5,
            sea_level: 63,
            chunk_count: exp_count,
            dimension: 0,
            base_freq: 0.008,
        };
        let params_buf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("exp-params"),
            contents: bytemuck::bytes_of(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let dummy = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("exp-dummy"),
            size: 16,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let exp_buf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("exp-specs"),
            contents: bytemuck::cast_slice(specs),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let out_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("exp-out"),
            size: out_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let read_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("exp-read"),
            size: out_bytes,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bg0 = {
            let mut perm_guard = self.perm_state.lock().unwrap_or_else(|p| p.into_inner());
            if perm_guard.0 != seed {
                *perm_guard = (seed, create_perm_buffer(&self.device, seed));
            }
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("exp-bg0"),
                layout: &self.bg0_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: params_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: perm_guard.1.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: dummy.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: dummy.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 4, resource: dummy.as_entire_binding() },
                ],
            })
        };
        let bg1 = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("exp-bg1"),
            layout: &self.bg1_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: out_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: exp_buf.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("exp-encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("exp-pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.explode_pipeline);
            pass.set_bind_group(0, &bg0, &[]);
            pass.set_bind_group(1, &bg1, &[]);
            pass.dispatch_workgroups(1352u32.div_ceil(64), 1, exp_count);
        }
        encoder.copy_buffer_to_buffer(&out_buf, 0, &read_buf, 0, out_bytes);
        self.queue.submit(Some(encoder.finish()));
        read_back(&self.device, &read_buf)
    }
}

fn create_perm_buffer(device: &wgpu::Device, seed: u64) -> wgpu::Buffer {
    let perm = build_perm_table(seed);
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("ferrite-perm-table"),
        contents: bytemuck::cast_slice(&perm),
        usage: wgpu::BufferUsages::STORAGE,
    })
}

fn read_back<T: Pod>(device: &wgpu::Device, buf: &wgpu::Buffer) -> Result<Vec<T>, GpuWorldgenError> {
    let slice = buf.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    device.poll(wgpu::Maintain::Wait);
    rx.recv()
        .map_err(|_| GpuWorldgenError::BufferMap)?
        .map_err(|_| GpuWorldgenError::BufferMap)?;
    let data = slice.get_mapped_range();
    let out = bytemuck::cast_slice(&data).to_vec();
    drop(data);
    buf.unmap();
    Ok(out)
}

fn build_perm_table(seed: u64) -> [u32; 256] {
    let mut table = [0u32; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        *slot = i as u32;
    }
    let mut s = seed ^ 0x9E37_79B9_7F4A_7C15;
    for i in (1..256).rev() {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let j = ((s >> 33) as usize) % (i + 1);
        table.swap(i, j);
    }
    table
}
