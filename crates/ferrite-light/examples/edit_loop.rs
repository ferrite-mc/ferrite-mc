//! Edit-stream stage: single block break/place in an already-lit chunk (the common server case).
//! `edit_loop [edits]` relights once, then alternates breaking and placing blocks on a
//! deterministic walk over the surface, a torch, and a cave wall. Pin it with `taskset` and read
//! `perf stat -e instructions:u`; run with `0` edits for the setup cost and subtract.
use ferrite_light::{LightBlockView, LightEngine};
use std::hint::black_box;

struct Terrain {
    stone: u16,
    torch: u16,
    /// Edit overlay for `x, z` in `0..16`, `y` in `0..128`; `u16::MAX` means unedited.
    edits: Vec<u16>,
}

impl Terrain {
    fn slot(x: i32, y: i32, z: i32) -> usize {
        ((y * 16 + z) * 16 + x) as usize
    }
    fn base(&self, x: i32, y: i32, z: i32) -> u16 {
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
        if (0..16).contains(&x) && (0..16).contains(&z) && (0..128).contains(&y) {
            let e = self.edits[Self::slot(x, y, z)];
            if e != u16::MAX {
                return e;
            }
        }
        self.base(x, y, z)
    }
}

fn main() {
    let edits: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(2000);
    let mut world = Terrain {
        stone: ferrite_data::blocks::default_state("stone").unwrap(),
        torch: ferrite_data::blocks::default_state("torch").unwrap(),
        edits: vec![u16::MAX; 16 * 16 * 128],
    };
    let mut light = LightEngine::new(0, 0, -4, 19, true);
    light.relight(&world);
    for i in 0..edits {
        let x = (i * 5 % 16) as i32;
        let z = (i * 7 % 16) as i32;
        let ground = 60 + (x.wrapping_mul(13) ^ z.wrapping_mul(7)).rem_euclid(7);
        // 0: break surface block, 1: place it back, 2: torch above ground, 3: remove torch,
        // 4: break a block deep in the stone (cave/underground).
        let (y, state) = match i % 6 {
            0 => (ground - 1, 0),
            1 => (ground - 1, world.stone),
            2 => (ground, world.torch),
            3 => (ground, 0),
            4 => (20 + (i % 30) as i32, 0),
            _ => (20 + ((i - 1) % 30) as i32, world.stone),
        };
        world.edits[Terrain::slot(x, y, z)] = state;
        light.block_changed(&world, x, y, z);
        black_box(&light);
    }
}
