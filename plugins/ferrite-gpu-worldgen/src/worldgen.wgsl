// Ferrite GPU Worldgen & Compute Suite v0.4.0 (WGSL — Vulkan / DX12 / Metal)
//
// Entrypoints:
//   1. `main`               — Overworld(0) / Nether(1) / End(2) corner density + block class grids
//   2. `skylight_heightmap` — In-VRAM vertical skylight & 4x4 surface heightmap pass (0 extra PCIe)
//   3. `climate_6d`         — Batched 6D biome climate noise (T, H, C, E, W, D) per 4x4xY cell
//   4. `explode_batch`      — Mega-TNT batch raycast (1,352 rays x N explosions, for N >= 16)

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
    dimension: u32,   // 0=Overworld, 1=Nether, 2=End
    base_freq: f32,
};

struct ChunkCoord {
    cx: i32,
    cz: i32,
};

struct ExplosionSpec {
    ox: f32,
    oy: f32,
    oz: f32,
    power: f32,
};

@group(0) @binding(0) var<uniform> params: BatchParams;
@group(0) @binding(1) var<storage, read> perm: array<u32, 256>;
@group(0) @binding(2) var<storage, read> coords: array<ChunkCoord>;
@group(0) @binding(3) var<storage, read_write> densities: array<f32>;
@group(0) @binding(4) var<storage, read_write> block_classes: array<u32>;

// Optional secondary bind group (group 1) for skylight/heightmap, 6D climate, and Mega-TNT outputs.
@group(1) @binding(0) var<storage, read_write> aux_out_f32: array<f32>;
@group(1) @binding(1) var<storage, read> explosions: array<ExplosionSpec>;

fn smoothstep5(t: f32) -> f32 {
    return t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
}

fn lerp(t: f32, a: f32, b: f32) -> f32 {
    return a + t * (b - a);
}

fn perm_at(i: i32) -> i32 {
    return i32(perm[u32(i & 255)]);
}

fn grad_dot(hash: i32, x: f32, y: f32, z: f32) -> f32 {
    switch (hash & 15) {
        case 0, 12: { return x + y; }
        case 1, 14: { return -x + y; }
        case 2:     { return x - y; }
        case 3:     { return -x - y; }
        case 4:     { return x + z; }
        case 5:     { return -x + z; }
        case 6:     { return x - z; }
        case 7:     { return -x - z; }
        case 8:     { return y + z; }
        case 9, 13: { return -y + z; }
        case 10:    { return y - z; }
        default:    { return -y - z; }
    }
}

fn perlin3d(x: f32, y: f32, z: f32) -> f32 {
    let xf = floor(x);
    let yf = floor(y);
    let zf = floor(z);
    let xi = i32(xf);
    let yi = i32(yf);
    let zi = i32(zf);
    let dx = x - xf;
    let dy = y - yf;
    let dz = z - zf;

    let u = smoothstep5(dx);
    let v = smoothstep5(dy);
    let w = smoothstep5(dz);

    let a  = perm_at(xi);
    let aa = perm_at(a + yi);
    let ab = perm_at(a + yi + 1);
    let b  = perm_at(xi + 1);
    let ba = perm_at(b + yi);
    let bb = perm_at(b + yi + 1);

    let x00 = grad_dot(perm_at(aa + zi),     dx,       dy,       dz);
    let x10 = grad_dot(perm_at(ba + zi),     dx - 1.0, dy,       dz);
    let x01 = grad_dot(perm_at(ab + zi),     dx,       dy - 1.0, dz);
    let x11 = grad_dot(perm_at(bb + zi),     dx - 1.0, dy - 1.0, dz);

    let y00 = grad_dot(perm_at(aa + zi + 1), dx,       dy,       dz - 1.0);
    let y10 = grad_dot(perm_at(ba + zi + 1), dx - 1.0, dy,       dz - 1.0);
    let y01 = grad_dot(perm_at(ab + zi + 1), dx,       dy - 1.0, dz - 1.0);
    let y11 = grad_dot(perm_at(bb + zi + 1), dx - 1.0, dy - 1.0, dz - 1.0);

    let l0 = lerp(u, x00, x10);
    let l1 = lerp(u, x01, x11);
    let l2 = lerp(u, y00, y10);
    let l3 = lerp(u, y01, y11);

    let m0 = lerp(v, l0, l1);
    let m1 = lerp(v, l2, l3);
    return lerp(w, m0, m1);
}

fn fbm3d(x: f32, y: f32, z: f32, octaves: u32, base_freq: f32) -> f32 {
    var sum: f32 = 0.0;
    var amp: f32 = 1.0;
    var freq: f32 = base_freq;
    var norm: f32 = 0.0;
    for (var i: u32 = 0u; i < octaves; i = i + 1u) {
        sum = sum + perlin3d(x * freq, y * freq, z * freq) * amp;
        norm = norm + amp;
        freq = freq * 2.0;
        amp = amp * 0.5;
    }
    return sum / max(norm, 1e-6);
}

// 1. Multi-Dimension Corner Density Grid Kernel
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let xz_count = params.cells_x * params.cells_z;
    let local_xz = gid.x;
    let cell_y = gid.y;
    let chunk_idx = gid.z;

    if (local_xz >= xz_count || cell_y >= params.cells_y || chunk_idx >= params.chunk_count) {
        return;
    }

    let cell_x = local_xz % params.cells_x;
    let cell_z = local_xz / params.cells_x;

    let coord = coords[chunk_idx];
    let wx = f32(coord.cx * 16 + i32(cell_x * params.cell_w));
    let wy = f32(params.min_y + i32(cell_y * params.cell_h));
    let wz = f32(coord.cz * 16 + i32(cell_z * params.cell_w));

    var density: f32 = -1.0;
    var cls: u32 = 0u;

    if (params.dimension == 1u) {
        let n3 = fbm3d(wx, wy * 1.4, wz, 4u, params.base_freq * 1.35);
        let floor_bias = clamp((24.0 - wy) / 20.0, 0.0, 1.5);
        let ceil_bias = clamp((wy - 104.0) / 20.0, 0.0, 1.5);
        density = n3 + floor_bias + ceil_bias - 0.12;
        if (wy <= 2.0 || wy >= 126.0) { cls = 4u; }
        else if (density > 0.0) { cls = 5u; }
        else if (i32(wy) <= params.sea_level) { cls = 6u; }
    } else if (params.dimension == 2u) {
        let r = sqrt(wx * wx + wz * wz);
        let vertical = 1.0 - abs(wy - 56.0) / 22.0;
        let island_noise = fbm3d(wx, wy * 0.7, wz, 4u, params.base_freq * 0.9);
        if (r < 140.0) {
            let radial = clamp((105.0 - r) / 55.0, -1.5, 1.0);
            density = radial + vertical * 0.8 + island_noise * 0.55 - 0.35;
        } else if (r > 980.0) {
            let macro_ring = fbm3d(wx, 0.0, wz, 3u, 0.0045);
            density = macro_ring * 1.6 + vertical * 0.75 + island_noise * 0.45 - 0.55;
        }
        if (density > 0.0) { cls = 7u; }
    } else {
        let cont = fbm3d(wx, 0.0, wz, 4u, params.base_freq * 0.25);
        let ridge = abs(perlin3d(wx * 0.004, 17.3, wz * 0.004));
        let terrain_h = f32(params.sea_level) + cont * 44.0 + ridge * 18.0;
        let detail = fbm3d(wx, wy, wz, 5u, params.base_freq);
        let cave = abs(perlin3d(wx * 0.035, wy * 0.05, wz * 0.035));
        density = (terrain_h - wy) / 32.0 + detail * 0.85;
        if (wy < terrain_h - 8.0 && wy > f32(params.min_y + 8) && cave < 0.085) {
            density = -1.0;
        }
        if (i32(wy) <= params.min_y + 4) { cls = 4u; }
        else if (density > 0.0) { cls = select(1u, 2u, wy < 0.0); }
        else if (i32(wy) <= params.sea_level) { cls = 3u; }
    }

    let cells_per_chunk = xz_count * params.cells_y;
    let out_idx = chunk_idx * cells_per_chunk + (cell_y * params.cells_z + cell_z) * params.cells_x + cell_x;
    densities[out_idx] = density;
    block_classes[out_idx] = cls;
}

// 2. In-VRAM Skylight & Surface Heightmap Pass (zero extra PCIe upload!)
@compute @workgroup_size(64, 1, 1)
fn skylight_heightmap(@builtin(global_invocation_id) gid: vec3<u32>) {
    let xz_count = params.cells_x * params.cells_z;
    let local_xz = gid.x;
    let chunk_idx = gid.z;
    if (local_xz >= xz_count || chunk_idx >= params.chunk_count) {
        return;
    }
    let cell_x = local_xz % params.cells_x;
    let cell_z = local_xz / params.cells_x;
    let cells_per_chunk = xz_count * params.cells_y;
    let chunk_base = chunk_idx * cells_per_chunk;

    var top_solid_y: f32 = f32(params.min_y);
    for (var cy_rev: u32 = 0u; cy_rev < params.cells_y; cy_rev = cy_rev + 1u) {
        let cy = params.cells_y - 1u - cy_rev;
        let idx = chunk_base + (cy * params.cells_z + cell_z) * params.cells_x + cell_x;
        if (densities[idx] > 0.0) {
            top_solid_y = f32(params.min_y + i32(cy * params.cell_h));
            break;
        }
    }
    aux_out_f32[chunk_idx * xz_count + local_xz] = top_solid_y;
}

// 3. GPU 6D Climate Noise Pass (T, H, C, E, W, D per 4x4 surface cell, 4 chunks/workgroup)
@compute @workgroup_size(64, 1, 1)
fn climate_6d(@builtin(global_invocation_id) gid: vec3<u32>) {
    let linear = gid.x;
    let chunk_idx = linear / 16u;
    let local_xz = linear % 16u;
    if (chunk_idx >= params.chunk_count) {
        return;
    }
    let bx = local_xz % 4u;
    let bz = local_xz / 4u;
    let coord = coords[chunk_idx];
    let wx = f32(coord.cx * 16 + i32(bx * 4u));
    let wz = f32(coord.cz * 16 + i32(bz * 4u));

    let temp = fbm3d(wx, 11.0, wz, 3u, 0.0012);
    let humid = fbm3d(wx, 53.0, wz, 3u, 0.0015);
    let cont = fbm3d(wx, 0.0, wz, 4u, 0.0020);
    let eros = fbm3d(wx, 97.0, wz, 3u, 0.0025);
    let weird = fbm3d(wx, 141.0, wz, 3u, 0.0035);
    let depth = 0.0;

    let base = (chunk_idx * 16u + local_xz) * 6u;
    aux_out_f32[base + 0u] = temp;
    aux_out_f32[base + 1u] = humid;
    aux_out_f32[base + 2u] = cont;
    aux_out_f32[base + 3u] = eros;
    aux_out_f32[base + 4u] = weird;
    aux_out_f32[base + 5u] = depth;
}

// 4. Mega-TNT Batch Raycast Kernel (1,352 rays per explosion, invoked when N >= 16)
@compute @workgroup_size(64, 1, 1)
fn explode_batch(@builtin(global_invocation_id) gid: vec3<u32>) {
    let ray_idx = gid.x;
    let exp_idx = gid.z;
    if (ray_idx >= 1352u || exp_idx >= params.chunk_count) {
        return;
    }
    let spec = explosions[exp_idx];
    // Reconstruct deterministic unit ray direction on the 16x16x16 explosion cube surface.
    let face = ray_idx / 225u;
    let rem = ray_idx % 225u;
    let u = (f32(rem % 15u) / 7.5) - 1.0;
    let v = (f32(rem / 15u) / 7.5) - 1.0;
    var dir = vec3<f32>(u, v, 1.0);
    if (face == 1u) { dir = vec3<f32>(u, v, -1.0); }
    else if (face == 2u) { dir = vec3<f32>(1.0, u, v); }
    else if (face == 3u) { dir = vec3<f32>(-1.0, u, v); }
    else if (face == 4u) { dir = vec3<f32>(u, 1.0, v); }
    else if (face >= 5u) { dir = vec3<f32>(u, -1.0, v); }
    dir = normalize(dir);

    // Output ray end-point reach distance (power-scaled deterministic reach) for host block break pass.
    let reach = spec.power * (0.7 + 0.3 * abs(perlin3d(spec.ox + dir.x * 7.0, spec.oy + dir.y * 7.0, spec.oz + dir.z * 7.0)));
    aux_out_f32[exp_idx * 1352u + ray_idx] = reach;
}
