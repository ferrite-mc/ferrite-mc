//! Cost per chunk of the world-data paths (build, network encode, Anvil save/load, `.fworld`).
//!
//! Uses a synthetic terrain-like chunk (24 sections, bedrock/deepslate/stone/dirt/grass/water,
//! ores, a few chests) because the fixture world is not always present. Needs
//! `vanilla/26.3/generated` for the block registry.
//!
//! `cargo run --release -p ferrite-world --example world_paths_bench -- [stage] [iters]`
//! where `stage` is one of `all` (default), `build`, `heights`, `encode`, `column`, `to_nbt`, `write_nbt`,
//! `from_nbt`, `compress`, `fworld`. A single stage plus a large `iters` is what `perf stat` pins.

use ferrite_nbt::{Compound, Tag, binary};
use ferrite_world::{
    BlobCompression, BlockEntity, BlockStateRegistry, Chunk, Fworld, LightData, LightSection,
    RegionCompression, RegionFile, RuntimeRegistry, chunk_and_light_from_nbt_bytes,
    chunk_from_nbt_bytes, chunk_to_nbt, chunk_to_nbt_bytes, encode_chunk_packet_into,
};
use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::Instant;

struct Fixture {
    registry: RuntimeRegistry,
    chunk: Chunk,
    light: LightData,
    states: Vec<[u16; 4096]>,
    nbt_bytes: Vec<u8>,
}

fn id(reg: &RuntimeRegistry, name: &str) -> u16 {
    reg.block_id(name, &BTreeMap::new()).unwrap() as u16
}

fn fixture(seed: u32) -> Fixture {
    let registry = RuntimeRegistry::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated"),
    )
    .unwrap();
    let air = id(&registry, "minecraft:air");
    let stone = id(&registry, "minecraft:stone");
    let deep = id(&registry, "minecraft:deepslate");
    let bedrock = id(&registry, "minecraft:bedrock");
    let dirt = id(&registry, "minecraft:dirt");
    let grass = id(&registry, "minecraft:grass_block");
    let water = id(&registry, "minecraft:water");
    let coal = id(&registry, "minecraft:coal_ore");
    let iron = id(&registry, "minecraft:iron_ore");
    let diamond = id(&registry, "minecraft:deepslate_diamond_ore");
    let plains = registry.biome_id("minecraft:plains").unwrap();
    let forest = registry.biome_id("minecraft:forest").unwrap();
    let river = registry.biome_id("minecraft:river").unwrap();
    let mut chunk = Chunk::new(
        -64,
        384,
        u32::from(air),
        plains,
        registry.block_bits(),
        registry.biome_bits(),
    )
    .unwrap();
    let mut rng = seed;
    let mut next = move || {
        rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
        rng >> 8
    };
    let mut surface = [[0i32; 16]; 16];
    for (x, row) in surface.iter_mut().enumerate() {
        for (z, h) in row.iter_mut().enumerate() {
            *h = 66 + ((x as i32 * 3 + z as i32 * 5) % 9) - 4;
        }
    }
    let mut all_states = Vec::new();
    for sec in 0..24usize {
        let mut states = [air; 4096];
        for (i, s) in states.iter_mut().enumerate() {
            let (x, z, ly) = (i & 15, (i >> 4) & 15, i >> 8);
            let y = -64 + (sec * 16 + ly) as i32;
            let h = surface[x][z];
            *s = if y == -64 || (y < -64 + 5 && y > -64 + (next() % 5) as i32) {
                bedrock
            } else if y > h {
                if y <= 62 { water } else { air }
            } else if y == h {
                grass
            } else if y >= h - 3 {
                dirt
            } else {
                let r = next() % 1000;
                let base = if y < 0 { deep } else { stone };
                if r < 6 {
                    coal
                } else if r < 9 {
                    iron
                } else if r < 10 && y < -40 {
                    diamond
                } else {
                    base
                }
            };
        }
        let section = &mut chunk.sections_mut()[sec];
        section.set_blocks_u16(&states, &registry).unwrap();
        let mut biomes = [plains; 64];
        for (i, b) in biomes.iter_mut().enumerate() {
            *b = match (i % 4, i / 16) {
                (0, 0) => forest,
                (3, 3) => river,
                _ => plains,
            };
        }
        section.set_biomes_u32(&biomes).unwrap();
        all_states.push(states);
    }
    chunk.recompute_heightmaps(&registry);
    let chest = registry.entity_id("minecraft:chest").unwrap_or(0);
    for i in 0..3u8 {
        let mut data = Compound::new();
        data.insert("id".into(), Tag::String("minecraft:chest".into()));
        data.insert("x".into(), Tag::Int(i32::from(i)));
        data.insert("y".into(), Tag::Int(70));
        data.insert("z".into(), Tag::Int(2));
        chunk.block_entities.insert(
            (i, 70, 2),
            BlockEntity {
                type_id: chest,
                data,
            },
        );
    }
    let mut sky = Vec::new();
    let mut block = Vec::new();
    for i in 0..26 {
        // Sections at/above the surface carry full sky light, underground sections none.
        sky.push(if i >= 8 {
            LightSection::full_sky()
        } else {
            LightSection::Empty
        });
        block.push(LightSection::Empty);
    }
    let light = LightData { sky, block };
    let mut tag = chunk_to_nbt(&chunk, &registry).unwrap();
    // Vanilla saves both light arrays with every lit section.
    if let Tag::Compound(root) = &mut tag
        && let Some(Tag::List(ferrite_nbt::List::Compound(sections))) = root.get_mut("sections")
    {
        for section in sections {
            section.insert("SkyLight".into(), Tag::ByteArray(vec![-1; 2048]));
            section.insert("BlockLight".into(), Tag::ByteArray(vec![0x11; 2048]));
        }
    }
    let nbt_bytes = binary::write_named("", &tag).unwrap();
    Fixture {
        registry,
        chunk,
        light,
        states: all_states,
        nbt_bytes,
    }
}

fn time(name: &str, iters: usize, mut f: impl FnMut()) {
    for _ in 0..(iters / 10).max(1) {
        f();
    }
    let mut samples = Vec::new();
    for _ in 0..7 {
        let t = Instant::now();
        for _ in 0..iters {
            f();
        }
        samples.push(t.elapsed().as_secs_f64() * 1e6 / iters as f64);
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "{name:<28} median {:>9.2} us/chunk   min {:>9.2}",
        samples[3], samples[0]
    );
}

/// The former server-side `column_from_nbt_bytes`: chunk decode plus a separate light walk.
fn column_two_walks(bytes: &[u8], registry: &RuntimeRegistry) -> (Chunk, LightData) {
    use ferrite_nbt::binary::TagRef;
    let chunk = chunk_from_nbt_bytes(bytes, -64, 384, registry).unwrap();
    let mut light = LightData {
        sky: vec![LightSection::Unknown; 26],
        block: vec![LightSection::Unknown; 26],
    };
    if let Ok((_, TagRef::Compound(root))) = binary::read_named_ref(bytes)
        && let Some(secs @ TagRef::List { elem_id: 10, .. }) = root.get("sections")
        && let Some(iter) = secs.list_iter()
    {
        for item in iter {
            let TagRef::Compound(section) = item else {
                continue;
            };
            let Some(TagRef::Byte(y)) = section.get("Y") else {
                continue;
            };
            let idx = i32::from(y) + 4 + 1;
            if !(0..26).contains(&idx) {
                continue;
            }
            for (name, target) in [
                ("SkyLight", &mut light.sky),
                ("BlockLight", &mut light.block),
            ] {
                if let Some(TagRef::ByteArray(b)) = section.get(name) {
                    let arr: &[u8; 2048] = b.try_into().unwrap();
                    target[idx as usize] = LightSection::Data(std::sync::Arc::new(*arr));
                }
            }
        }
    }
    (chunk, light)
}

/// The save path before streaming: `chunk_to_nbt`, stored light, `write_named`.
fn save_tree(chunk: &Chunk, registry: &RuntimeRegistry, light: &LightData) -> Vec<u8> {
    let mut tag = chunk_to_nbt(chunk, registry).unwrap();
    let Tag::Compound(root) = &mut tag else {
        unreachable!()
    };
    root.insert("xPos".into(), Tag::Int(0));
    root.insert("zPos".into(), Tag::Int(0));
    let Some(Tag::List(ferrite_nbt::List::Compound(sections))) = root.get_mut("sections") else {
        unreachable!()
    };
    let mut y_to_idx = [usize::MAX; 256];
    for (i, s) in sections.iter().enumerate() {
        if let Some(Tag::Byte(y)) = s.get("Y") {
            y_to_idx[*y as u8 as usize] = i;
        }
    }
    for (name, values) in [("SkyLight", &light.sky), ("BlockLight", &light.block)] {
        for (idx, value) in values.iter().enumerate() {
            let data = match value {
                LightSection::Unknown => continue,
                LightSection::Empty => vec![0i8; 2048],
                LightSection::Data(b) => b.iter().map(|&b| b as i8).collect(),
            };
            let y = (idx as i32 - 5) as i8;
            let slot = &mut y_to_idx[y as u8 as usize];
            if *slot == usize::MAX {
                let mut c = Compound::new();
                c.insert("Y".into(), Tag::Byte(y));
                sections.push(c);
                *slot = sections.len() - 1;
            }
            sections[*slot].insert(name.into(), Tag::ByteArray(data));
        }
    }
    binary::write_named("", &tag).unwrap()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let stage = args.next().unwrap_or_else(|| "all".into());
    let iters: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(200);
    let want = |s: &str| stage == "all" || stage == s;
    let fx = fixture(7);
    println!(
        "fixture: {} nbt bytes, {} sections",
        fx.nbt_bytes.len(),
        fx.chunk.sections().len()
    );
    if want("build") {
        let mut chunk = fx.chunk.clone();
        time("build_sections(24)", iters, || {
            for (sec, states) in chunk.sections_mut().iter_mut().zip(&fx.states) {
                sec.set_blocks_u16(black_box(states), &fx.registry).unwrap();
            }
        });
    }
    if want("pack_wide") {
        // Sections with 20 to 140 block states (mesa bands, caves with ores, villages): layered
        // runs plus a few percent of scattered blocks, packing to 5..8 bits.
        let mut rng = 99u32;
        let mut sections: Vec<[u16; 4096]> = Vec::new();
        for distinct in [20u32, 40, 70, 140] {
            let mut states = [0u16; 4096];
            for (i, s) in states.iter_mut().enumerate() {
                rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
                let layer = (i >> 8) as u32;
                *s = if (rng >> 24) < 8 {
                    ((rng >> 8) % distinct) as u16
                } else {
                    (layer % distinct) as u16
                };
            }
            sections.push(states);
        }
        time("from_states_u16 (4 wide sections)", iters, || {
            for states in &sections {
                black_box(
                    ferrite_world::PalettedContainer::from_states_u16(
                        ferrite_world::PaletteKind::Blocks,
                        black_box(states),
                        15,
                    )
                    .unwrap(),
                );
            }
        });
    }
    if want("heights") {
        let mut chunk = fx.chunk.clone();
        time("recompute_heightmaps", iters, || {
            chunk.recompute_heightmaps(&fx.registry);
        });
    }
    let mut packet = Vec::with_capacity(65536);
    if want("encode") {
        time("encode_chunk_packet", iters, || {
            packet.clear();
            encode_chunk_packet_into(0, 0, &fx.chunk, &fx.light, &mut packet).unwrap();
            black_box(&packet);
        });
        println!("  packet bytes: {}", packet.len());
    }
    if want("column") || want("column_new") {
        time("column load (fused light)", iters, || {
            black_box(
                chunk_and_light_from_nbt_bytes(&fx.nbt_bytes, -64, 384, 26, &fx.registry).unwrap(),
            );
        });
    }
    if want("column") || want("column_old") {
        time("column load (two walks)", iters, || {
            black_box(column_two_walks(&fx.nbt_bytes, &fx.registry));
        });
    }
    if want("to_nbt") {
        time("chunk_to_nbt", iters, || {
            black_box(chunk_to_nbt(&fx.chunk, &fx.registry).unwrap());
        });
    }
    if want("save_old") || want("save_new") {
        // A chunk read back from disk keeps its stale light in `source`, as a server save does.
        let loaded = chunk_from_nbt_bytes(&fx.nbt_bytes, -64, 384, &fx.registry).unwrap();
        let mut out = Vec::new();
        if want("save_old") {
            time("save column (tree path)", iters, || {
                black_box(save_tree(&loaded, &fx.registry, &fx.light));
            });
        }
        if want("save_new") {
            time("save column (streaming)", iters, || {
                out.clear();
                chunk_to_nbt_bytes(&loaded, &fx.registry, (0, 0), &fx.light, -5, &mut out).unwrap();
                black_box(&out);
            });
        }
        assert!(out.is_empty() || out == save_tree(&loaded, &fx.registry, &fx.light));
    }
    if want("write_nbt") {
        let tag = chunk_to_nbt(&fx.chunk, &fx.registry).unwrap();
        time("nbt write_named", iters, || {
            black_box(binary::write_named("", &tag).unwrap());
        });
    }
    if want("from_nbt") {
        time("chunk_from_nbt_bytes", iters, || {
            black_box(chunk_from_nbt_bytes(&fx.nbt_bytes, -64, 384, &fx.registry).unwrap());
        });
    }
    if want("compress") {
        for (name, c) in [
            ("zlib", RegionCompression::Zlib),
            ("lz4", RegionCompression::Lz4),
        ] {
            time(&format!("region compress {name}"), iters, || {
                black_box(RegionFile::compress_chunk(&fx.nbt_bytes, c).unwrap());
            });
        }
    }
    if want("fworld") {
        let mut world = Fworld::new([0, 64, 0]);
        for x in 0..32 {
            for z in 0..32 {
                // Slightly different payloads so compressors cannot share anything but format.
                let mut b = fx.nbt_bytes.clone();
                let n = b.len();
                b[n - 1] ^= (x ^ z) as u8;
                world.chunks.insert((x, z), b);
            }
        }
        for c in [BlobCompression::Zstd, BlobCompression::Lz4] {
            let mut blob = Vec::new();
            time(
                &format!("fworld encode {c:?} /1024"),
                iters.div_ceil(40),
                || {
                    blob = world.encode_to_bytes(c).unwrap();
                },
            );
            time(
                &format!("fworld decode {c:?} /1024"),
                iters.div_ceil(40),
                || {
                    black_box(Fworld::decode_from_bytes(&blob).unwrap());
                },
            );
            println!("  blob bytes: {}", blob.len());
        }
    }
}
