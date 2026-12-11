//! Surface-pass differential: FNV-1a of the raw block ids (surface rules, carvers and the carved
//! top-material fix-up included) of widely spread overworld chunks for several seeds, plus a census
//! of the surface biomes visited, so a run shows which surface rules the sweep actually covers.
//! The same table is pinned by `overworld_surface_sweep_checksums_are_stable` in
//! `game/rust_gen.rs`. `surface_hash [stride] [count]`.
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use ferrite_server::game::{Dimension, RustGenerator};
use ferrite_world::{BlockStateRegistry, RuntimeRegistry};

const SEEDS: &[u64] = &[1, 2, 3, 4, 5, 6];

/// `(seed, chunk x, chunk z)` where `scan` found badlands (all three kinds), desert, mangrove
/// swamp, frozen ocean, ice spikes, bamboo jungle and peaks; each is swept as a 4x4 chunk block.
pub const TARGETS: &[(u64, i32, i32)] = &[
    (2, -360, -90),
    (2, -400, 0),
    (2, -380, -100),
    (2, 300, -250),
    (3, 290, -160),
    (3, 390, 170),
    (3, -190, -400),
    (5, -300, -330),
    (5, -380, -370),
    (5, -90, -80),
    (6, 10, -340),
    (6, 0, -330),
    (6, 40, -130),
    (1, -250, -160),
    (1, -100, -110),
    (1, -380, -400),
    (4, 0, -380),
    (10, -70, -50),
    (7, 320, -400),
    (8, -310, 20),
    (8, -340, 10),
    (2, 230, -260),
    (4, 290, -300),
    (3, 140, -300),
];

/// `surface_hash scan`: finds `(seed, chunk x, chunk z)` of rare surface biomes for picking sweep
/// centres (biome lookups only, no chunk generation).
fn scan(registry: &Arc<RuntimeRegistry>, vanilla: &Path) {
    let wanted = [
        "minecraft:badlands",
        "minecraft:eroded_badlands",
        "minecraft:wooded_badlands",
        "minecraft:desert",
        "minecraft:mangrove_swamp",
        "minecraft:bamboo_jungle",
        "minecraft:frozen_ocean",
        "minecraft:ice_spikes",
        "minecraft:stony_peaks",
        "minecraft:frozen_peaks",
        "minecraft:grove",
    ];
    for seed in 1..=24u64 {
        let g = RustGenerator::with_vanilla_data(seed, Arc::clone(registry), vanilla);
        let generator = g.generator_for(Dimension::Overworld);
        let mut found: BTreeMap<&str, (i32, i32)> = BTreeMap::new();
        for iz in -40..40 {
            for ix in -40..40 {
                let (bx, bz) = (ix * 160, iz * 160);
                let biome = generator.biome_id_at(bx, 70, bz);
                if let Some(name) = registry.biome_name(biome)
                    && let Some(w) = wanted.iter().find(|w| **w == name)
                {
                    found.entry(w).or_insert((bx >> 4, bz >> 4));
                }
            }
        }
        println!("seed {seed}: {found:?}");
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    if std::env::args().nth(1).as_deref() == Some("scan") {
        let vanilla = Path::new("vanilla/26.3/generated");
        scan(&Arc::new(RuntimeRegistry::load(vanilla).unwrap()), vanilla);
        return;
    }
    let stride: i32 = args.next().and_then(|v| v.parse().ok()).unwrap_or(8);
    let count: i32 = args.next().and_then(|v| v.parse().ok()).unwrap_or(16);
    let vanilla = Path::new("vanilla/26.3/generated");
    let registry = Arc::new(RuntimeRegistry::load(vanilla).unwrap());
    let mut census: BTreeMap<String, u32> = BTreeMap::new();
    for &seed in SEEDS {
        let g = RustGenerator::with_vanilla_data(seed, Arc::clone(&registry), vanilla);
        let generator = g.generator_for(Dimension::Overworld);
        let mut raw = Vec::new();
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for iz in 0..count {
            for ix in 0..count {
                let (cx, cz) = (
                    ix * stride - count * stride / 2,
                    iz * stride - count * stride / 2,
                );
                generator.generate_chunk_into_u16_with(cx, cz, &mut raw, None, true);
                for block in &raw {
                    for byte in block.to_le_bytes() {
                        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
                    }
                }
                let biome = generator.biome_id_at(cx * 16 + 8, 64, cz * 16 + 8);
                let name = registry.biome_name(biome).unwrap_or("?").to_owned();
                *census.entry(name).or_default() += 1;
            }
        }
        println!("seed {seed} {hash}");
    }
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut targeted: BTreeMap<String, u32> = BTreeMap::new();
    let mut raw = Vec::new();
    for &(seed, ox, oz) in TARGETS {
        let g = RustGenerator::with_vanilla_data(seed, Arc::clone(&registry), vanilla);
        let generator = g.generator_for(Dimension::Overworld);
        for cz in oz..oz + 4 {
            for cx in ox..ox + 4 {
                generator.generate_chunk_into_u16_with(cx, cz, &mut raw, None, true);
                for block in &raw {
                    for byte in block.to_le_bytes() {
                        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
                    }
                }
                let biome = generator.biome_id_at(cx * 16 + 8, 64, cz * 16 + 8);
                *targeted
                    .entry(registry.biome_name(biome).unwrap_or("?").to_owned())
                    .or_default() += 1;
            }
        }
    }
    println!("targets {hash}");
    println!("targeted biomes: {targeted:?}");
    for (name, n) in census {
        println!("  {name}: {n}");
    }
}
