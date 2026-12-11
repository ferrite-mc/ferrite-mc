//! Prints the FNV-1a hash of the network encoding of overworld chunk grids, one line per
//! `(seed, origin)` configuration. The same table is pinned by the differential test
//! `overworld_multi_seed_checksums_are_stable` in `game/rust_gen.rs`.
use std::path::Path;
use std::sync::Arc;

use ferrite_server::game::{ChunkGenerator, Dimension, RustGenerator};
use ferrite_world::RuntimeRegistry;

/// `(seed, chunk x origin, chunk z origin)`; each covers a 3x3 chunk grid.
const CONFIGS: &[(u64, i32, i32)] = &[
    (1, 0, 0),
    (4242, 600, -300),
    (9001, -2000, 1500),
    (31337, 40, 4000),
    (2024, -770, -90),
    (777, 3000, 3000),
    (0xDEAD_BEEF, -1500, -2500),
    (123_456_789, 250, 250),
];

fn main() {
    let vanilla = Path::new("vanilla/26.3/generated");
    let registry = Arc::new(RuntimeRegistry::load(vanilla).unwrap());
    for &(seed, ox, oz) in CONFIGS {
        let generator = RustGenerator::with_vanilla_data(seed, Arc::clone(&registry), vanilla);
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for cz in oz..oz + 3 {
            for cx in ox..ox + 3 {
                let generated = generator.generate(Dimension::Overworld, cx, cz).unwrap();
                for section in generated.chunk.sections() {
                    for byte in section.encode_network() {
                        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
                    }
                }
                for byte in (generated.chunk.block_entities.len() as u64).to_le_bytes() {
                    hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
                }
            }
        }
        println!("({seed}, {ox}, {oz}) {hash}");
    }
}
