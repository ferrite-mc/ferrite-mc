//! Streaming chunk save: writes the exact bytes of
//! `write_named("", chunk_to_nbt(chunk) + xPos/zPos/block-entity fix-ups + stored light)` without
//! building the intermediate `Tag` tree (no `IndexMap` hashing, no clone of the chunk's source
//! NBT, no 2 KiB light-array copies that the fresh light then overwrites).
//!
//! Key order is part of the output, so it is reproduced with the same `IndexMap` semantics the
//! tree path has: an `insert` of an existing key replaces the value in place, a new key is
//! appended, and `swap_remove("sections")` moves the last root entry into the freed slot.

use crate::chunk_nbt::DATA_VERSION;
use crate::{
    BlockEntity, BlockStateRegistry, Chunk, ChunkNbtError, HeightmapKind, LightData, LightSection,
    PaletteKind, PalettedContainer,
};
use ferrite_nbt::binary::{MAX_ENCODED_BYTES, write_string_into, write_tag_into};
use ferrite_nbt::{Compound, List, Tag};
use std::collections::BTreeMap;

const ID_BYTE: u8 = 1;
const ID_INT: u8 = 3;
const ID_BYTE_ARRAY: u8 = 7;
const ID_STRING: u8 = 8;
const ID_LIST: u8 = 9;
const ID_COMPOUND: u8 = 10;
const ID_LONG_ARRAY: u8 = 12;

fn nbt_err(_: ferrite_nbt::binary::Error) -> ChunkNbtError {
    ChunkNbtError::Invalid("nbt encoding limit")
}

/// A value that replaces or extends a key of a source compound.
#[derive(Clone, Copy)]
enum Ov<'a> {
    Int(i32),
    Byte(i8),
    Blocks(&'a PalettedContainer),
    Biomes(&'a PalettedContainer),
    Light(&'a LightSection),
}

#[derive(Clone, Copy)]
enum RootVal<'a> {
    Source(&'a Tag),
    DataVersion,
    Sections,
    Heightmaps,
    BlockEntities,
    Int(i32),
}

struct SectionPlan<'a> {
    base: Option<&'a Compound>,
    y: i8,
    /// In-range sections carry re-encoded `block_states`/`biomes`.
    states: Option<&'a crate::ChunkSection>,
    sky: Option<&'a LightSection>,
    block: Option<&'a LightSection>,
}

#[derive(Default)]
struct Scratch {
    palette: Vec<(u32, bool)>,
    words: Vec<i64>,
}

#[inline]
fn put_key(out: &mut Vec<u8>, id: u8, name: &str) -> Result<(), ChunkNbtError> {
    out.push(id);
    write_string_into(out, name).map_err(nbt_err)
}

fn put_i32(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_be_bytes());
}

fn put_long_array(out: &mut Vec<u8>, words: impl ExactSizeIterator<Item = i64>) {
    put_i32(out, words.len() as i32);
    out.reserve(words.len() * 8);
    for w in words {
        out.extend_from_slice(&w.to_be_bytes());
    }
}

/// `chunk_to_nbt`'s packed `data` words for the re-pack slow path, into `words`.
fn pack_container_words(
    container: &PalettedContainer,
    kind: PaletteKind,
    bits: usize,
    expected_words: usize,
    words: &mut Vec<i64>,
) -> Result<(), ChunkNbtError> {
    let palette = container.palette();
    let per = 64 / bits;
    words.clear();
    words.resize(expected_words, 0);
    let is_sorted = palette.windows(2).all(|w| w[0] < w[1]);
    let mut word_idx = 0usize;
    let mut lane = 0usize;
    let mut word = 0u64;
    let mut mru_id = u32::MAX;
    let mut mru_idx = 0u64;
    for i in 0..kind.len() {
        let id = container.get(i).unwrap();
        let index = if id == mru_id {
            mru_idx
        } else {
            let pos = if is_sorted && palette.len() > 16 {
                palette.binary_search(&id).ok()
            } else {
                palette.iter().position(|&p| p == id)
            }
            .ok_or(ChunkNbtError::Invalid("missing palette value"))? as u64;
            mru_id = id;
            mru_idx = pos;
            pos
        };
        word |= index << (lane * bits);
        lane += 1;
        if lane == per {
            words[word_idx] = word as i64;
            word_idx += 1;
            word = 0;
            lane = 0;
        }
    }
    if lane > 0 {
        words[word_idx] = word as i64;
    }
    Ok(())
}

/// Payload of a `block_states` / `biomes` compound (the caller wrote id and name).
fn put_container(
    out: &mut Vec<u8>,
    container: &PalettedContainer,
    kind: PaletteKind,
    registry: &impl BlockStateRegistry,
    scratch: &mut Scratch,
) -> Result<(), ChunkNbtError> {
    let palette = container.palette();
    put_key(out, ID_LIST, "palette")?;
    if kind == PaletteKind::Biomes {
        out.push(ID_STRING);
        put_i32(out, palette.len() as i32);
        for &id in palette {
            let name = registry
                .biome_name(id)
                .ok_or_else(|| ChunkNbtError::Unknown(format!("biome {id}")))?;
            write_string_into(out, name).map_err(nbt_err)?;
        }
    } else {
        // A state equal to its block's default is a plain string; any other state is a
        // compound, and then plain entries are wrapped as `{"": name}`.
        scratch.palette.clear();
        let mut any_props = false;
        for &id in palette {
            let state = registry
                .block_state(id)
                .ok_or_else(|| ChunkNbtError::Unknown(format!("block state {id}")))?;
            let plain = state.properties.is_empty()
                || registry.block_id(&state.name, &BTreeMap::new()) == Some(id);
            any_props |= !plain;
            scratch.palette.push((id, plain));
        }
        out.push(if any_props { ID_COMPOUND } else { ID_STRING });
        put_i32(out, palette.len() as i32);
        for &(id, plain) in &scratch.palette {
            let state = registry.block_state(id).unwrap();
            if plain {
                if any_props {
                    put_key(out, ID_STRING, "")?;
                    write_string_into(out, &state.name).map_err(nbt_err)?;
                    out.push(0);
                } else {
                    write_string_into(out, &state.name).map_err(nbt_err)?;
                }
            } else {
                put_key(out, ID_STRING, "id")?;
                write_string_into(out, &state.name).map_err(nbt_err)?;
                put_key(out, ID_COMPOUND, "properties")?;
                for (k, v) in &state.properties {
                    put_key(out, ID_STRING, k)?;
                    write_string_into(out, v).map_err(nbt_err)?;
                }
                out.push(0);
                out.push(0);
            }
        }
    }
    if palette.len() > 1 {
        let bits = ((usize::BITS - (palette.len() - 1).leading_zeros()) as usize)
            .max(if kind == PaletteKind::Blocks { 4 } else { 1 });
        let per = 64 / bits;
        let expected_words = kind.len().div_ceil(per);
        put_key(out, ID_LONG_ARRAY, "data")?;
        if usize::from(container.bits_per_entry()) == bits
            && container.packed_data().len() == expected_words
        {
            put_long_array(out, container.packed_data().iter().map(|&n| n as i64));
        } else {
            pack_container_words(container, kind, bits, expected_words, &mut scratch.words)?;
            put_long_array(out, scratch.words.iter().copied());
        }
    }
    out.push(0);
    Ok(())
}

fn put_light(out: &mut Vec<u8>, light: &LightSection) {
    put_i32(out, 2048);
    match light {
        LightSection::Data(bytes) => out.extend_from_slice(&bytes[..]),
        // `Unknown` is never an override (the stale value is kept instead).
        LightSection::Empty | LightSection::Unknown => out.resize(out.len() + 2048, 0),
    }
}

fn put_override(
    out: &mut Vec<u8>,
    ov: Ov<'_>,
    registry: &impl BlockStateRegistry,
    scratch: &mut Scratch,
) -> Result<u8, ChunkNbtError> {
    Ok(match ov {
        Ov::Int(v) => {
            put_i32(out, v);
            ID_INT
        }
        Ov::Byte(v) => {
            out.push(v as u8);
            ID_BYTE
        }
        Ov::Blocks(c) => {
            put_container(out, c, PaletteKind::Blocks, registry, scratch)?;
            ID_COMPOUND
        }
        Ov::Biomes(c) => {
            put_container(out, c, PaletteKind::Biomes, registry, scratch)?;
            ID_COMPOUND
        }
        Ov::Light(l) => {
            put_light(out, l);
            ID_BYTE_ARRAY
        }
    })
}

/// Writes `base` with the `IndexMap::insert` sequence `ovs` applied: base order, overridden
/// values replaced in place, new keys appended in `ovs` order. `depth` is the nesting of the
/// compound's children as `write_named` counts it.
fn put_overlay(
    out: &mut Vec<u8>,
    base: Option<&Compound>,
    ovs: &[(&str, Ov<'_>)],
    depth: usize,
    registry: &impl BlockStateRegistry,
    scratch: &mut Scratch,
) -> Result<(), ChunkNbtError> {
    if let Some(base) = base {
        for (k, v) in base {
            if let Some(&(_, ov)) = ovs.iter().find(|(name, _)| *name == k.as_str()) {
                let at = out.len();
                out.push(0);
                write_string_into(out, k).map_err(nbt_err)?;
                let id = put_override(out, ov, registry, scratch)?;
                out[at] = id;
            } else {
                put_key(out, v.id(), k)?;
                write_tag_into(out, v, depth).map_err(nbt_err)?;
            }
        }
    }
    for &(name, ov) in ovs {
        if base.is_some_and(|b| b.contains_key(name)) {
            continue;
        }
        let at = out.len();
        out.push(0);
        write_string_into(out, name).map_err(nbt_err)?;
        let id = put_override(out, ov, registry, scratch)?;
        out[at] = id;
    }
    out.push(0);
    Ok(())
}

fn put_heightmaps(out: &mut Vec<u8>, chunk: &Chunk) -> Result<(), ChunkNbtError> {
    let bits = (u32::BITS - chunk.height.leading_zeros()) as usize;
    let per = 64 / bits;
    let word_len = 256usize.div_ceil(per);
    let mut words_buf = [0i64; 64];
    for (name, kind) in [
        ("WORLD_SURFACE_WG", HeightmapKind::WorldSurfaceWg),
        ("WORLD_SURFACE", HeightmapKind::WorldSurface),
        ("OCEAN_FLOOR_WG", HeightmapKind::OceanFloorWg),
        ("OCEAN_FLOOR", HeightmapKind::OceanFloor),
        ("MOTION_BLOCKING", HeightmapKind::MotionBlocking),
        (
            "MOTION_BLOCKING_NO_LEAVES",
            HeightmapKind::MotionBlockingNoLeaves,
        ),
    ] {
        let words = &mut words_buf[..word_len];
        words.fill(0);
        let mut word_idx = 0usize;
        let mut shift = 0usize;
        for &value in chunk.heights(kind) {
            words[word_idx] |= (u64::from(value) << shift) as i64;
            shift += bits;
            if shift + bits > 64 {
                shift = 0;
                word_idx += 1;
            }
        }
        put_key(out, ID_LONG_ARRAY, name)?;
        put_long_array(out, words.iter().copied());
    }
    out.push(0);
    Ok(())
}

/// Sets `key` like `IndexMap::insert`: in place when present, appended otherwise.
fn set_root<'a>(entries: &mut Vec<(&'a str, RootVal<'a>)>, key: &'a str, value: RootVal<'a>) {
    match entries.iter_mut().find(|(k, _)| *k == key) {
        Some(slot) => slot.1 = value,
        None => entries.push((key, value)),
    }
}

/// Serializes `chunk` for column `(x, z)` into `out` (appending), byte-identical to
/// `write_named("", tag)` where `tag = chunk_to_nbt(chunk)` after setting `xPos`/`zPos`, moving
/// every block entity into column `(x, z)` and storing `light` (sections get a `SkyLight` /
/// `BlockLight` array for every light section that is not [`LightSection::Unknown`]; the
/// lowest light section is at section Y `light_base_sec`).
pub fn chunk_to_nbt_bytes(
    chunk: &Chunk,
    registry: &impl BlockStateRegistry,
    (x, z): (i32, i32),
    light: &LightData,
    light_base_sec: i32,
    out: &mut Vec<u8>,
) -> Result<(), ChunkNbtError> {
    let start = out.len();
    let source = chunk.source.as_ref();
    let mut scratch = Scratch::default();

    // Root key order, with the exact IndexMap operations of the tree path.
    let mut root: Vec<(&str, RootVal)> = Vec::with_capacity(16);
    if let Some(source) = source {
        root.extend(source.iter().map(|(k, v)| (k.as_str(), RootVal::Source(v))));
    }
    set_root(&mut root, "DataVersion", RootVal::DataVersion);
    let old_sections: &[Compound] = match source.and_then(|s| s.get("sections")) {
        Some(Tag::List(List::Compound(v))) => v,
        _ => &[],
    };
    if let Some(i) = root.iter().position(|(k, _)| *k == "sections") {
        root.swap_remove(i);
    }
    root.push(("sections", RootVal::Sections));
    set_root(&mut root, "Heightmaps", RootVal::Heightmaps);
    let cx = match source.and_then(|s| s.get("xPos")) {
        Some(Tag::Int(n)) => *n,
        _ => 0,
    };
    set_root(&mut root, "block_entities", RootVal::BlockEntities);
    set_root(&mut root, "xPos", RootVal::Int(x));
    set_root(&mut root, "zPos", RootVal::Int(z));

    // Section plan: in-range sections (reusing their stored non-state fields), then the stored
    // sections outside the dimension, then sections created for light only.
    let min_sec = chunk.min_y.div_euclid(16);
    let max_sec = (chunk.min_y + chunk.height as i32).div_euclid(16);
    let mut in_range_old: Vec<Option<&Compound>> = vec![None; chunk.sections.len()];
    let mut out_of_range_old: Vec<(i8, &Compound)> = Vec::new();
    for sec in old_sections {
        if let Some(Tag::Byte(y)) = sec.get("Y") {
            let yi = i32::from(*y);
            if yi >= min_sec && yi < max_sec {
                let slot = (yi - min_sec) as usize;
                if slot < in_range_old.len() {
                    in_range_old[slot] = Some(sec);
                    continue;
                }
            }
            out_of_range_old.push((*y, sec));
        }
    }
    let mut plan: Vec<SectionPlan> =
        Vec::with_capacity(chunk.sections.len() + out_of_range_old.len() + 2);
    for (i, (section, old)) in chunk.sections.iter().zip(in_range_old).enumerate() {
        let y = min_sec + i as i32;
        let y8 = i8::try_from(y).map_err(|_| ChunkNbtError::Invalid("section y out of range"))?;
        plan.push(SectionPlan {
            base: old,
            y: y8,
            states: Some(section),
            sky: None,
            block: None,
        });
    }
    for (y, sec) in out_of_range_old {
        plan.push(SectionPlan {
            base: Some(sec),
            y,
            states: None,
            sky: None,
            block: None,
        });
    }
    let mut y_to_idx = [usize::MAX; 256];
    for (i, s) in plan.iter().enumerate() {
        y_to_idx[s.y as u8 as usize] = i;
    }
    for (is_sky, values) in [(true, &light.sky), (false, &light.block)] {
        for (idx, value) in values.iter().enumerate() {
            if matches!(value, LightSection::Unknown) {
                continue;
            }
            let y = i8::try_from(idx as i32 + light_base_sec)
                .map_err(|_| ChunkNbtError::Invalid("light section y out of range"))?;
            let slot = &mut y_to_idx[y as u8 as usize];
            if *slot == usize::MAX {
                plan.push(SectionPlan {
                    base: None,
                    y,
                    states: None,
                    sky: None,
                    block: None,
                });
                *slot = plan.len() - 1;
            }
            let target = &mut plan[*slot];
            if is_sky {
                target.sky = Some(value);
            } else {
                target.block = Some(value);
            }
        }
    }

    // Block entities, in the map's key order; a type the registry cannot name is dropped.
    let entities: Vec<(&(u8, i32, u8), &BlockEntity, &str)> = chunk
        .block_entities
        .iter()
        .filter_map(|(key, entity)| {
            let Some(name) = registry.entity_name(entity.type_id) else {
                tracing::warn!(
                    type_id = entity.type_id,
                    "not saving a block entity of an unknown type"
                );
                return None;
            };
            Some((key, entity, name))
        })
        .collect();

    out.reserve(chunk.sections.len() * 5120 + 8192);
    out.push(ID_COMPOUND);
    write_string_into(out, "").map_err(nbt_err)?;
    for &(key, value) in &root {
        match value {
            RootVal::Source(tag) => {
                put_key(out, tag.id(), key)?;
                write_tag_into(out, tag, 1).map_err(nbt_err)?;
            }
            RootVal::DataVersion => {
                put_key(out, ID_INT, key)?;
                put_i32(out, DATA_VERSION);
            }
            RootVal::Int(v) => {
                put_key(out, ID_INT, key)?;
                put_i32(out, v);
            }
            RootVal::Heightmaps => {
                put_key(out, ID_COMPOUND, key)?;
                put_heightmaps(out, chunk)?;
            }
            RootVal::Sections => {
                put_key(out, ID_LIST, key)?;
                out.push(ID_COMPOUND);
                put_i32(out, plan.len() as i32);
                for s in &plan {
                    let mut ovs: [(&str, Ov); 5] = [("", Ov::Int(0)); 5];
                    let mut n = 0;
                    let mut push = |name, ov| {
                        ovs[n] = (name, ov);
                        n += 1;
                    };
                    push("Y", Ov::Byte(s.y));
                    if let Some(section) = s.states {
                        push("block_states", Ov::Blocks(&section.blocks));
                        push("biomes", Ov::Biomes(&section.biomes));
                    }
                    if let Some(l) = s.sky {
                        push("SkyLight", Ov::Light(l));
                    }
                    if let Some(l) = s.block {
                        push("BlockLight", Ov::Light(l));
                    }
                    // Sections that only carry a stored `Y` (out of range) keep it untouched.
                    let ovs = if s.states.is_none() && s.base.is_some() {
                        &ovs[1..n]
                    } else {
                        &ovs[..n]
                    };
                    put_overlay(out, s.base, ovs, 3, registry, &mut scratch)?;
                }
            }
            RootVal::BlockEntities => {
                put_key(out, ID_LIST, key)?;
                out.push(ID_COMPOUND);
                put_i32(out, entities.len() as i32);
                for &(&(lx, y, lz), entity, name) in &entities {
                    // The tree path first writes the source column's coordinates, then the
                    // fix-up re-bases them onto this column.
                    let fix = |chunk_coord: i32, local: u8| {
                        let stored = cx.wrapping_mul(16).wrapping_add(i32::from(local));
                        chunk_coord
                            .wrapping_mul(16)
                            .wrapping_add(stored.rem_euclid(16))
                    };
                    put_block_entity(out, &entity.data, name, [fix(x, lx), y, fix(z, lz)])?;
                }
            }
        }
    }
    out.push(0);
    if out.len() - start > MAX_ENCODED_BYTES {
        return Err(ChunkNbtError::Invalid("nbt encoding limit"));
    }
    Ok(())
}

/// A block-entity compound: the stored data with `id`, `x`, `y`, `z` inserted in that order.
fn put_block_entity(
    out: &mut Vec<u8>,
    data: &Compound,
    name: &str,
    xyz: [i32; 3],
) -> Result<(), ChunkNbtError> {
    let value = |key: &str| -> Option<i32> {
        match key {
            "x" => Some(xyz[0]),
            "y" => Some(xyz[1]),
            "z" => Some(xyz[2]),
            _ => None,
        }
    };
    let put = |out: &mut Vec<u8>, key: &str| -> Result<(), ChunkNbtError> {
        if key == "id" {
            put_key(out, ID_STRING, key)?;
            write_string_into(out, name).map_err(nbt_err)
        } else {
            put_key(out, ID_INT, key)?;
            put_i32(out, value(key).unwrap());
            Ok(())
        }
    };
    for (k, v) in data {
        if matches!(k.as_str(), "id" | "x" | "y" | "z") {
            put(out, k)?;
        } else {
            put_key(out, v.id(), k)?;
            write_tag_into(out, v, 3).map_err(nbt_err)?;
        }
    }
    for key in ["id", "x", "y", "z"] {
        if !data.contains_key(key) {
            put(out, key)?;
        }
    }
    out.push(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BlockFlags, BlockInfo, BlockState, chunk_to_nbt};
    use std::sync::Arc;

    /// 40 states: `air`, then `t{n}` blocks with a default (`p=0`) and a non-default (`p=1`)
    /// state each, so palettes mix plain strings and property compounds.
    struct PropReg(Vec<BlockState>);
    impl PropReg {
        fn new() -> Self {
            let mut v = vec![BlockState {
                name: "minecraft:air".into(),
                properties: BTreeMap::new(),
            }];
            for i in 1..40 {
                let mut properties = BTreeMap::new();
                properties.insert("p".to_owned(), ((i - 1) % 2).to_string());
                if i % 7 == 0 {
                    properties.insert("q".to_owned(), "x\u{e9}".to_owned());
                }
                v.push(BlockState {
                    name: format!("minecraft:t{}", (i - 1) / 2),
                    properties,
                });
            }
            Self(v)
        }
    }
    impl BlockInfo for PropReg {
        fn flags(&self, state: u32) -> BlockFlags {
            BlockFlags {
                air: state == 0,
                ..BlockFlags::default()
            }
        }
    }
    const BIOMES: [&str; 3] = ["minecraft:plains", "minecraft:forest", "minecraft:river"];
    impl BlockStateRegistry for PropReg {
        fn block_id(&self, name: &str, props: &BTreeMap<String, String>) -> Option<u32> {
            self.0
                .iter()
                .position(|s| s.name == name && (props.is_empty() || &s.properties == props))
                .map(|i| i as u32)
        }
        fn block_state(&self, id: u32) -> Option<&BlockState> {
            self.0.get(id as usize)
        }
        fn biome_id(&self, name: &str) -> Option<u32> {
            BIOMES.iter().position(|b| *b == name).map(|i| i as u32)
        }
        fn biome_name(&self, id: u32) -> Option<&str> {
            BIOMES.get(id as usize).copied()
        }
        fn entity_id(&self, name: &str) -> Option<u32> {
            match name {
                "minecraft:chest" => Some(0),
                "minecraft:barrel" => Some(1),
                _ => None,
            }
        }
        fn entity_name(&self, id: u32) -> Option<&str> {
            ["minecraft:chest", "minecraft:barrel"]
                .get(id as usize)
                .copied()
        }
        fn block_bits(&self) -> u8 {
            15
        }
        fn biome_bits(&self) -> u8 {
            6
        }
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u32 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (self.0 >> 33) as u32
        }
        fn below(&mut self, n: u32) -> u32 {
            self.next() % n
        }
    }

    /// The tree path as the server ran it before streaming: `chunk_to_nbt`, column fix-ups,
    /// stored light, `write_named`.
    fn reference(
        chunk: &Chunk,
        reg: &PropReg,
        (x, z): (i32, i32),
        light: &LightData,
        base_sec: i32,
    ) -> Option<Vec<u8>> {
        let mut tag = chunk_to_nbt(chunk, reg).ok()?;
        let Tag::Compound(root) = &mut tag else {
            unreachable!()
        };
        root.insert("xPos".into(), Tag::Int(x));
        root.insert("zPos".into(), Tag::Int(z));
        if let Some(Tag::List(List::Compound(entities))) = root.get_mut("block_entities") {
            for entity in entities {
                for (key, coord) in [("x", x), ("z", z)] {
                    if let Some(Tag::Int(value)) = entity.get_mut(key) {
                        *value = coord * 16 + value.rem_euclid(16);
                    }
                }
            }
        }
        let Some(Tag::List(List::Compound(sections))) = root.get_mut("sections") else {
            return None;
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
                    LightSection::Data(bytes) => bytes.iter().map(|&b| b as i8).collect(),
                };
                let y = i8::try_from(idx as i32 + base_sec).ok()?;
                let slot = &mut y_to_idx[y as u8 as usize];
                let at = if *slot != usize::MAX {
                    *slot
                } else {
                    let mut section = Compound::new();
                    section.insert("Y".into(), Tag::Byte(y));
                    sections.push(section);
                    *slot = sections.len() - 1;
                    *slot
                };
                sections[at].insert(name.into(), Tag::ByteArray(data));
            }
        }
        Some(ferrite_nbt::binary::write_named("", &tag).unwrap())
    }

    fn random_light(rng: &mut Rng, n: usize) -> LightSection {
        match rng.below(3) {
            0 => LightSection::Unknown,
            1 => LightSection::Empty,
            _ => {
                let mut a = [0u8; 2048];
                for (i, b) in a.iter_mut().enumerate() {
                    *b = (i as u32)
                        .wrapping_mul(31)
                        .wrapping_add(n as u32 + rng.below(4)) as u8;
                }
                LightSection::Data(Arc::new(a))
            }
        }
    }

    fn random_source(rng: &mut Rng, min_sec: i32, secs: i32) -> Option<Compound> {
        if rng.below(5) == 0 {
            return None;
        }
        let mut root = Compound::new();
        let mut keys = vec![
            "Status",
            "LastUpdate",
            "InhabitedTime",
            "structures",
            "xPos",
            "zPos",
            "sections",
            "DataVersion",
            "Heightmaps",
            "block_entities",
            "isLightOn",
        ];
        // Random key order.
        for i in (1..keys.len()).rev() {
            keys.swap(i, rng.below(i as u32 + 1) as usize);
        }
        for k in keys {
            if rng.below(4) == 0 && k != "sections" {
                continue;
            }
            let value = match k {
                "Status" => Tag::String("minecraft:full".into()),
                "LastUpdate" | "InhabitedTime" => Tag::Long(i64::from(rng.next())),
                "structures" => {
                    let mut c = Compound::new();
                    c.insert("starts".into(), Tag::Compound(Compound::new()));
                    Tag::Compound(c)
                }
                "xPos" => Tag::Int(rng.below(100) as i32 - 50),
                "zPos" => Tag::Int(rng.below(100) as i32 - 50),
                "DataVersion" => Tag::Int(1),
                "Heightmaps" => Tag::Compound(Compound::new()),
                "block_entities" => Tag::List(List::End),
                "isLightOn" => Tag::Byte(1),
                "sections" => {
                    let mut list = Vec::new();
                    for _ in 0..rng.below(8) {
                        let mut c = Compound::new();
                        let y = match rng.below(4) {
                            0 => min_sec - 2 + rng.below(secs as u32 + 4) as i32,
                            _ => min_sec + rng.below(secs as u32) as i32,
                        };
                        let mut fields = vec!["Y", "SkyLight", "BlockLight", "extra"];
                        for i in (1..fields.len()).rev() {
                            fields.swap(i, rng.below(i as u32 + 1) as usize);
                        }
                        for f in fields {
                            match f {
                                "Y" if rng.below(8) != 0 => {
                                    c.insert("Y".into(), Tag::Byte(y as i8));
                                }
                                "SkyLight" | "BlockLight" if rng.below(3) != 0 => {
                                    c.insert(
                                        f.into(),
                                        Tag::ByteArray(vec![rng.below(255) as i8; 2048]),
                                    );
                                }
                                "extra" if rng.below(2) == 0 => {
                                    c.insert("extra".into(), Tag::IntArray(vec![1, 2, 3]));
                                }
                                _ => {}
                            }
                        }
                        list.push(c);
                    }
                    Tag::List(List::Compound(list))
                }
                _ => unreachable!(),
            };
            root.insert(k.into(), value);
        }
        Some(root)
    }

    fn random_chunk(rng: &mut Rng, reg: &PropReg, sections: u32, min_y: i32) -> Chunk {
        let mut chunk = Chunk::new(min_y, sections * 16, 0, 0, 15, 6).unwrap();
        for sec in 0..sections as usize {
            let kind = rng.below(6);
            let distinct = [1u32, 2, 3, 9, 20, 39][kind as usize];
            let mut biomes = [0u32; 64];
            for b in biomes.iter_mut() {
                *b = if kind > 1 { rng.below(3) } else { 0 };
            }
            let section = &mut chunk.sections_mut()[sec];
            if distinct > 1 {
                for i in 0..4096 {
                    let state = if rng.below(3) == 0 {
                        0
                    } else {
                        rng.below(distinct)
                    };
                    section.set_block(i, state, reg).unwrap();
                }
            }
            section.set_biomes_u32(&biomes).unwrap();
        }
        chunk.recompute_heightmaps(reg);
        for _ in 0..rng.below(5) {
            let mut data = Compound::new();
            for k in ["z", "Items", "id", "x", "y"] {
                if rng.below(2) == 0 {
                    data.insert(
                        k.into(),
                        if k == "Items" {
                            Tag::List(List::End)
                        } else if k == "id" {
                            Tag::String("junk".into())
                        } else {
                            Tag::Int(rng.next() as i32)
                        },
                    );
                }
            }
            chunk.block_entities.insert(
                (
                    rng.below(16) as u8,
                    min_y + rng.below(sections * 16) as i32,
                    rng.below(16) as u8,
                ),
                BlockEntity {
                    type_id: rng.below(3),
                    data,
                },
            );
        }
        let min_sec = min_y.div_euclid(16);
        chunk.source = random_source(rng, min_sec, sections as i32);
        chunk
    }

    // Differential: the streaming save writes the bytes of the old tree path for random chunks,
    // sources (key order, stale/duplicate/out-of-range sections), block entities and light.
    #[test]
    fn streaming_save_is_byte_identical_to_the_tree_path() {
        let reg = PropReg::new();
        let mut rng = Rng(0x5eed);
        let mut compared = 0;
        for case in 0..600 {
            let sections = 1 + rng.below(5);
            let min_y = [-64, 0, -32][rng.below(3) as usize];
            let chunk = random_chunk(&mut rng, &reg, sections, min_y);
            let n = rng.below(sections + 4) as usize;
            let light = LightData {
                sky: (0..n).map(|i| random_light(&mut rng, i)).collect(),
                block: (0..rng.below(sections + 4) as usize)
                    .map(|i| random_light(&mut rng, i + 9))
                    .collect(),
            };
            // Mostly the real base (one guard section below), sometimes an offset or an
            // out-of-range one that must fail identically.
            let base_sec = match rng.below(10) {
                0 => 3,
                1 => 120,
                _ => min_y.div_euclid(16) - 1,
            };
            let pos = (rng.below(200) as i32 - 100, rng.below(200) as i32 - 100);
            let expected = reference(&chunk, &reg, pos, &light, base_sec);
            let mut got = Vec::new();
            let result = chunk_to_nbt_bytes(&chunk, &reg, pos, &light, base_sec, &mut got);
            match expected {
                Some(expected) => {
                    result.unwrap_or_else(|e| panic!("case {case}: {e}"));
                    assert!(got == expected, "case {case}: bytes differ");
                    compared += 1;
                }
                None => assert!(result.is_err(), "case {case}: expected an error"),
            }
        }
        assert!(compared > 400, "too few comparable cases: {compared}");
    }

    #[test]
    fn streaming_save_rejects_an_unknown_palette_entry_like_the_tree_path() {
        let reg = PropReg::new();
        let mut chunk = Chunk::new(0, 16, 0, 0, 15, 6).unwrap();
        // State 39 exists; fake a stale palette id by encoding with a smaller registry.
        chunk.sections_mut()[0].set_block(0, 39, &reg).unwrap();
        struct Small(PropReg);
        impl BlockInfo for Small {
            fn flags(&self, s: u32) -> BlockFlags {
                self.0.flags(s)
            }
        }
        impl BlockStateRegistry for Small {
            fn block_id(&self, n: &str, p: &BTreeMap<String, String>) -> Option<u32> {
                self.0.block_id(n, p)
            }
            fn block_state(&self, id: u32) -> Option<&BlockState> {
                (id < 10).then(|| self.0.block_state(id)).flatten()
            }
            fn biome_id(&self, n: &str) -> Option<u32> {
                self.0.biome_id(n)
            }
            fn biome_name(&self, id: u32) -> Option<&str> {
                self.0.biome_name(id)
            }
            fn entity_id(&self, n: &str) -> Option<u32> {
                self.0.entity_id(n)
            }
            fn entity_name(&self, id: u32) -> Option<&str> {
                self.0.entity_name(id)
            }
            fn block_bits(&self) -> u8 {
                15
            }
            fn biome_bits(&self) -> u8 {
                6
            }
        }
        let small = Small(PropReg::new());
        let light = LightData::default();
        assert!(chunk_to_nbt(&chunk, &small).is_err());
        let mut out = Vec::new();
        assert!(chunk_to_nbt_bytes(&chunk, &small, (0, 0), &light, -1, &mut out).is_err());
    }
}
