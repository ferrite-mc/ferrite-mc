//! Steady-state full-chunk relight with a view that serves precomputed section properties (as the
//! server's chunk views do), so the loop measures the engine and not the example's terrain
//! function. `cargo run -p ferrite-light --release --example relight_loop -- [iterations]`;
//! pin it with `taskset` and read `perf stat -e instructions`.
use ferrite_light::{LightBlockView, LightEngine, LightProperties};
use std::{hint::black_box, time::Instant};

struct Terrain {
    stone: u16,
    sections: Vec<Box<[LightProperties; 4096]>>,
}

impl Terrain {
    fn state_at(&self, x: i32, y: i32, z: i32) -> u16 {
        let ground = 60 + (x.wrapping_mul(13) ^ z.wrapping_mul(7)).rem_euclid(7);
        if y < ground && !(y > 0 && y < 28 && (x * x + z * z + y * y).rem_euclid(47) < 6) {
            self.stone
        } else {
            0
        }
    }
}

impl LightBlockView for Terrain {
    fn state(&self, x: i32, y: i32, z: i32) -> u16 {
        self.state_at(x, y, z)
    }
    fn is_chunk_loaded(&self, x: i32, z: i32) -> bool {
        (x, z) == (0, 0)
    }
    fn fill_section_properties(
        &self,
        chunk_x: i32,
        chunk_z: i32,
        section_index: usize,
        _base_y: i32,
        out: &mut [LightProperties; 4096],
    ) {
        match self.sections.get(section_index) {
            Some(section) if (chunk_x, chunk_z) == (0, 0) => out.copy_from_slice(&section[..]),
            _ => out.fill(LightProperties::OPAQUE),
        }
    }
}

fn main() {
    let iterations: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(300);
    let mut terrain = Terrain {
        stone: ferrite_data::blocks::default_state("stone").unwrap(),
        sections: Vec::new(),
    };
    // Section 0 is the guard section below the world; chunk sections start at index 1.
    for index in 0..26usize {
        let mut props = Box::new([LightProperties::AIR; 4096]);
        for (i, slot) in props.iter_mut().enumerate() {
            let (x, z, ly) = ((i & 15) as i32, ((i >> 4) & 15) as i32, (i >> 8) as i32);
            let y = -64 + (index as i32 - 1) * 16 + ly;
            *slot = ferrite_light::vanilla_properties(terrain.state_at(x, y, z));
        }
        terrain.sections.push(props);
    }
    let start = Instant::now();
    // The server and the light pool reuse one engine per worker (`recenter`), so the 12 MiB block
    // table is allocated once, not per chunk.
    let mut light = LightEngine::new(0, 0, -4, 19, true);
    for _ in 0..iterations {
        light.recenter(0, 0);
        light.relight(&terrain);
        black_box(&light);
    }
    println!(
        "full relight: {:.1} us per chunk",
        start.elapsed().as_secs_f64() * 1e6 / iterations as f64
    );
}
