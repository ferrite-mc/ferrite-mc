use crate::{
    BlockEntity, BlockStateRegistry, Chunk, ChunkError, ChunkSection, HeightmapKind, LightData,
    LightSection, PaletteKind, PalettedContainer,
};
use ferrite_nbt::{Compound, List, Tag};
use std::collections::BTreeMap;
use std::sync::Arc;
/// Data version from the 26.3 version.json world_version.
pub const DATA_VERSION: i32 = 5023;
#[derive(Debug, thiserror::Error)]
pub enum ChunkNbtError {
    #[error("invalid chunk NBT: {0}")]
    Invalid(&'static str),
    #[error("unknown registry entry: {0}")]
    Unknown(String),
    #[error(transparent)]
    Chunk(#[from] ChunkError),
    #[error(transparent)]
    Palette(#[from] crate::PaletteError),
}
fn compound(tag: &Tag) -> Result<&Compound, ChunkNbtError> {
    if let Tag::Compound(c) = tag {
        Ok(c)
    } else {
        Err(ChunkNbtError::Invalid("expected compound"))
    }
}
fn string(tag: &Tag) -> Result<&str, ChunkNbtError> {
    if let Tag::String(s) = tag {
        Ok(s)
    } else {
        Err(ChunkNbtError::Invalid("expected string"))
    }
}
fn ints(c: &Compound, name: &str) -> Result<i32, ChunkNbtError> {
    if let Some(Tag::Int(v)) = c.get(name) {
        Ok(*v)
    } else {
        Err(ChunkNbtError::Invalid("expected integer"))
    }
}
fn state_id_from_tag<'a>(
    tag: &'a Tag,
    registry: &impl BlockStateRegistry,
    props: &mut Vec<(&'a str, &'a str)>,
) -> Result<u32, ChunkNbtError> {
    props.clear();
    let name = match tag {
        Tag::String(s) => s.as_str(),
        Tag::Compound(c) => {
            let name = string(
                c.get("id")
                    .ok_or(ChunkNbtError::Invalid("missing state id"))?,
            )?;
            if let Some(p) = c.get("properties") {
                for (k, v) in compound(p)? {
                    props.push((k.as_str(), string(v)?));
                }
            }
            name
        }
        _ => return Err(ChunkNbtError::Invalid("invalid state")),
    };
    registry
        .block_id_slices(name, props)
        .ok_or_else(|| ChunkNbtError::Unknown(name.to_owned()))
}
fn decode_container(
    c: &Compound,
    kind: PaletteKind,
    registry: &impl BlockStateRegistry,
) -> Result<PalettedContainer, ChunkNbtError> {
    let palette_tag = c
        .get("palette")
        .ok_or(ChunkNbtError::Invalid("missing palette"))?;
    let ids: Vec<u32> = match palette_tag {
        Tag::List(List::String(v)) => {
            if v.is_empty() || v.len() > kind.len() {
                return Err(ChunkNbtError::Invalid("palette size"));
            }
            v.iter()
                .map(|name| {
                    if kind == PaletteKind::Blocks {
                        registry
                            .block_id_slices(name, &[])
                            .ok_or_else(|| ChunkNbtError::Unknown(name.clone()))
                    } else {
                        registry
                            .biome_id(name)
                            .ok_or_else(|| ChunkNbtError::Unknown(name.clone()))
                    }
                })
                .collect::<Result<_, _>>()?
        }
        Tag::List(List::Compound(v)) => {
            if v.is_empty() || v.len() > kind.len() {
                return Err(ChunkNbtError::Invalid("palette size"));
            }
            let mut props: Vec<(&str, &str)> = Vec::new();
            let mut out = Vec::with_capacity(v.len());
            for entry in v {
                if let Some(inner) = entry.get("") {
                    if kind == PaletteKind::Blocks {
                        out.push(state_id_from_tag(inner, registry, &mut props)?);
                    } else {
                        let name = string(inner)?;
                        out.push(
                            registry
                                .biome_id(name)
                                .ok_or_else(|| ChunkNbtError::Unknown(name.to_owned()))?,
                        );
                    }
                } else if kind == PaletteKind::Blocks {
                    let name = string(
                        entry
                            .get("id")
                            .ok_or(ChunkNbtError::Invalid("missing state id"))?,
                    )?;
                    props.clear();
                    if let Some(p) = entry.get("properties") {
                        for (k, v) in compound(p)? {
                            props.push((k.as_str(), string(v)?));
                        }
                    }
                    out.push(
                        registry
                            .block_id_slices(name, &props)
                            .ok_or_else(|| ChunkNbtError::Unknown(name.to_owned()))?,
                    );
                } else {
                    return Err(ChunkNbtError::Invalid("expected string"));
                }
            }
            out
        }
        _ => return Err(ChunkNbtError::Invalid("invalid palette")),
    };
    let global_bits = if kind == PaletteKind::Blocks {
        registry.block_bits()
    } else {
        registry.biome_bits()
    };
    // A registry is caller-supplied; reject an unusable width before shifting by it
    // below (`1u64 << 64` and wider would overflow).
    if global_bits <= kind.max_bits() || global_bits > 32 {
        return Err(ChunkNbtError::Palette(crate::PaletteError::InvalidBits));
    }
    if ids.len() == 1 {
        return Ok(PalettedContainer::new(kind, ids[0], global_bits)?);
    }
    let bits = ((usize::BITS - (ids.len() - 1).leading_zeros()) as usize)
        .max(if kind == PaletteKind::Blocks { 4 } else { 1 });
    let per = 64 / bits;
    let words = match c.get("data") {
        Some(Tag::LongArray(v)) => v,
        _ => return Err(ChunkNbtError::Invalid("missing palette data")),
    };
    if words.len() != kind.len().div_ceil(per) {
        return Err(ChunkNbtError::Invalid("palette data length"));
    }
    let max_val = 1u64 << global_bits;
    if ids.iter().any(|&id| u64::from(id) >= max_val) {
        return Err(ChunkNbtError::Palette(crate::PaletteError::Value));
    }

    let mask = (1u64 << bits) - 1;
    let max_indirect = usize::from(kind.max_bits());
    if bits <= max_indirect {
        let unique_ids = {
            let mut sorted = ids.clone();
            sorted.sort_unstable();
            sorted.windows(2).all(|w| w[0] != w[1])
        };
        if unique_ids {
            let mut freq = vec![0u16; ids.len()];
            let mut rem = kind.len();
            for &word in words {
                let mut w = word as u64;
                let n = rem.min(per);
                for _ in 0..n {
                    let idx = (w & mask) as usize;
                    let Some(slot) = freq.get_mut(idx) else {
                        return Err(ChunkNbtError::Invalid("palette index"));
                    };
                    *slot += 1;
                    w >>= bits;
                }
                rem -= n;
            }
            let mut counts: Vec<(u32, u16)> = ids
                .iter()
                .copied()
                .zip(freq)
                .filter(|&(_, c)| c > 0)
                .collect();
            counts.sort_unstable_by_key(|&(k, _)| k);
            if counts.len() == 1 {
                return Ok(PalettedContainer::new(kind, counts[0].0, global_bits)?);
            }
            let expected_bits = ((usize::BITS - (counts.len() - 1).leading_zeros()) as usize)
                .max(if kind == PaletteKind::Blocks { 4 } else { 1 });
            if expected_bits == bits {
                let data: Vec<u64> = words.iter().map(|&w| w as u64).collect();
                return Ok(PalettedContainer::from_nbt_parts(
                    kind,
                    global_bits,
                    bits as u8,
                    ids,
                    counts,
                    data,
                ));
            }
        }
    }

    let mut values = Vec::with_capacity(kind.len());
    let mut rem = kind.len();
    for &word in words {
        let mut w = word as u64;
        let n = rem.min(per);
        for _ in 0..n {
            let idx = (w & mask) as usize;
            let id = *ids
                .get(idx)
                .ok_or(ChunkNbtError::Invalid("palette index"))?;
            values.push(id);
            w >>= bits;
        }
        rem -= n;
    }
    Ok(PalettedContainer::from_values_u32(
        kind,
        &values,
        global_bits,
    )?)
}

fn strip_source_nbt(root: &Compound, min_sec: i32, max_sec: i32) -> Option<Compound> {
    let mut out = Compound::new();
    for (k, v) in root {
        match k.as_str() {
            "DataVersion" | "Heightmaps" | "block_entities" => continue,
            "sections" => {
                if let Tag::List(List::Compound(sections)) = v {
                    let mut kept = Vec::new();
                    for sec in sections {
                        let sy = match sec.get("Y") {
                            Some(Tag::Byte(b)) => i32::from(*b),
                            _ => {
                                kept.push(sec.clone());
                                continue;
                            }
                        };
                        if sy < min_sec || sy >= max_sec {
                            kept.push(sec.clone());
                        } else if sec
                            .keys()
                            .any(|sk| !matches!(sk.as_str(), "Y" | "block_states" | "biomes"))
                        {
                            let mut slim = Compound::new();
                            for (sk, sv) in sec {
                                if !matches!(sk.as_str(), "block_states" | "biomes") {
                                    slim.insert(sk.clone(), sv.clone());
                                }
                            }
                            kept.push(slim);
                        }
                    }
                    if !kept.is_empty() {
                        out.insert(k.clone(), Tag::List(List::Compound(kept)));
                    }
                }
            }
            _ => {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    if out.is_empty() { None } else { Some(out) }
}
pub fn chunk_from_nbt(
    tag: &Tag,
    min_y: i32,
    height: u32,
    registry: &impl BlockStateRegistry,
) -> Result<Chunk, ChunkNbtError> {
    let root = compound(tag)?;
    if ints(root, "DataVersion")? != DATA_VERSION {
        return Err(ChunkNbtError::Invalid("unsupported data version"));
    }
    let air = registry
        .block_id("minecraft:air", &BTreeMap::new())
        .ok_or(ChunkNbtError::Invalid("missing air"))?;
    let biome = registry
        .biome_id("minecraft:plains")
        .ok_or(ChunkNbtError::Invalid("missing plains"))?;
    let mut chunk = Chunk::new(
        min_y,
        height,
        air,
        biome,
        registry.block_bits(),
        registry.biome_bits(),
    )?;
    let sections = match root.get("sections") {
        Some(Tag::List(List::Compound(v))) => v,
        _ => return Err(ChunkNbtError::Invalid("missing sections")),
    };
    for section in sections {
        let sy = match section.get("Y") {
            Some(Tag::Byte(v)) => i32::from(*v),
            _ => return Err(ChunkNbtError::Invalid("section Y")),
        };
        let idx = sy - min_y.div_euclid(16);
        if idx < 0 || idx >= chunk.sections.len() as i32 {
            continue;
        }
        let blocks = decode_container(
            compound(
                section
                    .get("block_states")
                    .ok_or(ChunkNbtError::Invalid("missing block states"))?,
            )?,
            PaletteKind::Blocks,
            registry,
        )?;
        let biomes = decode_container(
            compound(
                section
                    .get("biomes")
                    .ok_or(ChunkNbtError::Invalid("missing biomes"))?,
            )?,
            PaletteKind::Biomes,
            registry,
        )?;
        let (mut count, mut fluid_count, mut random_blocks, mut random_fluids) =
            (0u16, 0u16, 0u16, 0u16);
        for (state, occurrences) in blocks.value_counts() {
            let occurrences = occurrences as u16;
            let flags = registry.flags(state);
            if !flags.air {
                count += occurrences;
            }
            if flags.fluid {
                fluid_count += occurrences;
            }
            if registry.randomly_ticking(state) {
                random_blocks += occurrences;
            }
            if registry.fluid_randomly_ticking(state) {
                random_fluids += occurrences;
            }
        }
        chunk.sections[idx as usize] = ChunkSection {
            blocks,
            biomes,
            block_count: count,
            fluid_count,
            random_blocks,
            random_fluids,
        };
    }
    if let Some(Tag::List(List::Compound(entities))) = root.get("block_entities") {
        for entity in entities {
            // A broken block entity must not take the whole chunk down with it: skip it and keep
            // loading the rest, like vanilla's erroring block-entity codec.
            let (Some(Tag::Int(x)), Some(Tag::Int(y)), Some(Tag::Int(z))) =
                (entity.get("x"), entity.get("y"), entity.get("z"))
            else {
                tracing::warn!("skipping a block entity without integer x/y/z coordinates");
                continue;
            };
            let name = match entity.get("id") {
                Some(Tag::String(name)) => name,
                _ => {
                    tracing::warn!(x, y, z, "skipping a block entity without an id");
                    continue;
                }
            };
            let Some(type_id) = registry.entity_id(name) else {
                tracing::warn!(id = %name, "skipping a block entity of an unknown type");
                continue;
            };
            chunk.block_entities.insert(
                (x.rem_euclid(16) as u8, *y, z.rem_euclid(16) as u8),
                BlockEntity {
                    type_id,
                    data: entity.clone(),
                },
            );
        }
    }
    let min_sec = min_y.div_euclid(16);
    let max_sec = (min_y + height as i32).div_euclid(16);
    chunk.source = strip_source_nbt(root, min_sec, max_sec);
    chunk.recompute_heightmaps(registry);
    Ok(chunk)
}

/// Reads the big-endian long array of a packed container and counts how often each palette index
/// occurs in its first `len` entries (the padding bits of the last word are ignored).
///
/// Returns the words in native order plus one counter per palette entry, or `None` when an entry
/// refers past the end of the palette. Four interleaved histograms break the store-to-load
/// dependency of consecutive equal indices (long runs of one block are the common case), and the
/// width is a const generic so the per-word lane loop unrolls completely.
fn histogram_palette_indices(
    raw: &[u8],
    bits: usize,
    len: usize,
    palette_len: usize,
) -> Option<(Vec<u64>, Vec<u16>)> {
    #[inline(always)]
    fn flush_run<const BITS: usize>(hist: &mut [u16; 4 * 256], word: u64, repeat: u16) {
        if repeat == 0 {
            return;
        }
        let per = 64 / BITS;
        let stride = 1usize << BITS;
        let mask = (stride - 1) as u64;
        for lane in 0..per {
            let idx = ((word >> (lane * BITS)) & mask) as usize;
            hist[(lane & 3) * stride + idx] += repeat;
        }
    }
    fn run<const BITS: usize>(
        raw: &[u8],
        len: usize,
        palette_len: usize,
    ) -> Option<(Vec<u64>, Vec<u16>)> {
        let per = 64 / BITS;
        let stride = 1usize << BITS;
        let mask = (stride - 1) as u64;
        let mut hist = [0u16; 4 * 256];
        let words = raw.as_chunks::<8>().0;
        let mut data = Vec::with_capacity(words.len());
        let full = (len / per).min(words.len());
        // Consecutive identical words (a run of one block fills whole words) are counted once and
        // added `repeat` times, so the lane loop runs per run instead of per word.
        let mut run_word = 0u64;
        let mut repeat = 0u16;
        for chunk in &words[..full] {
            let w = u64::from_be_bytes(*chunk);
            data.push(w);
            if repeat != 0 && w == run_word {
                repeat += 1;
                continue;
            }
            flush_run::<BITS>(&mut hist, run_word, repeat);
            run_word = w;
            repeat = 1;
        }
        flush_run::<BITS>(&mut hist, run_word, repeat);
        for chunk in &words[full..] {
            let w = u64::from_be_bytes(*chunk);
            data.push(w);
            for lane in 0..len - full * per {
                let idx = ((w >> (lane * BITS)) & mask) as usize;
                hist[(lane & 3) * stride + idx] += 1;
            }
        }
        let mut freq = vec![0u16; palette_len];
        for idx in 0..stride {
            let total =
                hist[idx] + hist[stride + idx] + hist[2 * stride + idx] + hist[3 * stride + idx];
            if idx < palette_len {
                freq[idx] = total;
            } else if total != 0 {
                return None;
            }
        }
        Some((data, freq))
    }
    match bits {
        1 => run::<1>(raw, len, palette_len),
        2 => run::<2>(raw, len, palette_len),
        3 => run::<3>(raw, len, palette_len),
        4 => run::<4>(raw, len, palette_len),
        5 => run::<5>(raw, len, palette_len),
        6 => run::<6>(raw, len, palette_len),
        7 => run::<7>(raw, len, palette_len),
        8 => run::<8>(raw, len, palette_len),
        _ => None,
    }
}

fn decode_container_ref(
    c: ferrite_nbt::binary::CompoundRef<'_>,
    kind: PaletteKind,
    registry: &impl BlockStateRegistry,
) -> Result<PalettedContainer, ChunkNbtError> {
    use ferrite_nbt::binary::TagRef;

    let palette_tag = c
        .get("palette")
        .ok_or(ChunkNbtError::Invalid("missing palette"))?;
    let mut ids: Vec<u32> = Vec::new();
    match palette_tag {
        TagRef::List {
            elem_id: 8, len, ..
        } => {
            if len == 0 || len > kind.len() {
                return Err(ChunkNbtError::Invalid("palette size"));
            }
            ids.reserve(len);
            for item in palette_tag
                .list_iter()
                .ok_or(ChunkNbtError::Invalid("invalid palette"))?
            {
                let name = item
                    .as_str()
                    .ok_or(ChunkNbtError::Invalid("expected string"))?;
                let resolved = if kind == PaletteKind::Blocks {
                    registry
                        .block_id_slices(name, &[])
                        .ok_or_else(|| ChunkNbtError::Unknown(name.to_owned()))?
                } else {
                    registry
                        .biome_id(name)
                        .ok_or_else(|| ChunkNbtError::Unknown(name.to_owned()))?
                };
                ids.push(resolved);
            }
        }
        TagRef::List {
            elem_id: 10, len, ..
        } => {
            if len == 0 || len > kind.len() {
                return Err(ChunkNbtError::Invalid("palette size"));
            }
            ids.reserve(len);
            let mut prop_buf: Vec<(String, String)> = Vec::new();
            for item in palette_tag
                .list_iter()
                .ok_or(ChunkNbtError::Invalid("invalid palette"))?
            {
                let TagRef::Compound(entry) = item else {
                    return Err(ChunkNbtError::Invalid("expected compound"));
                };
                if let Some(inner) = entry.get("") {
                    match inner {
                        TagRef::String(name) => {
                            let resolved = if kind == PaletteKind::Blocks {
                                registry
                                    .block_id_slices(name.as_ref(), &[])
                                    .ok_or_else(|| ChunkNbtError::Unknown(name.into_owned()))?
                            } else {
                                registry
                                    .biome_id(name.as_ref())
                                    .ok_or_else(|| ChunkNbtError::Unknown(name.into_owned()))?
                            };
                            ids.push(resolved);
                        }
                        TagRef::Compound(state) if kind == PaletteKind::Blocks => {
                            let name_tag = state
                                .get("Name")
                                .ok_or(ChunkNbtError::Invalid("missing state id"))?;
                            let name = name_tag
                                .as_str()
                                .ok_or(ChunkNbtError::Invalid("expected string"))?;
                            prop_buf.clear();
                            if let Some(TagRef::Compound(p)) = state.get("Properties") {
                                for (k, v) in p.iter() {
                                    let val = v
                                        .as_str()
                                        .ok_or(ChunkNbtError::Invalid("expected string"))?;
                                    prop_buf.push((k.into_owned(), val.to_owned()));
                                }
                            }
                            let prop_slices: Vec<(&str, &str)> = prop_buf
                                .iter()
                                .map(|(k, v)| (k.as_str(), v.as_str()))
                                .collect();
                            ids.push(
                                registry
                                    .block_id_slices(name, &prop_slices)
                                    .ok_or_else(|| ChunkNbtError::Unknown(name.to_owned()))?,
                            );
                        }
                        _ => return Err(ChunkNbtError::Invalid("expected string")),
                    }
                } else if kind == PaletteKind::Blocks {
                    let name_tag = entry
                        .get("id")
                        .ok_or(ChunkNbtError::Invalid("missing state id"))?;
                    let name = name_tag
                        .as_str()
                        .ok_or(ChunkNbtError::Invalid("expected string"))?;
                    prop_buf.clear();
                    if let Some(TagRef::Compound(p)) = entry.get("properties") {
                        for (k, v) in p.iter() {
                            let val = v
                                .as_str()
                                .ok_or(ChunkNbtError::Invalid("expected string"))?;
                            prop_buf.push((k.into_owned(), val.to_owned()));
                        }
                    }
                    let prop_slices: Vec<(&str, &str)> = prop_buf
                        .iter()
                        .map(|(k, v)| (k.as_str(), v.as_str()))
                        .collect();
                    ids.push(
                        registry
                            .block_id_slices(name, &prop_slices)
                            .ok_or_else(|| ChunkNbtError::Unknown(name.to_owned()))?,
                    );
                } else {
                    return Err(ChunkNbtError::Invalid("expected string"));
                }
            }
        }
        _ => return Err(ChunkNbtError::Invalid("invalid palette")),
    }
    let global_bits = if kind == PaletteKind::Blocks {
        registry.block_bits()
    } else {
        registry.biome_bits()
    };
    if global_bits <= kind.max_bits() || global_bits > 32 {
        return Err(ChunkNbtError::Palette(crate::PaletteError::InvalidBits));
    }
    if ids.len() == 1 {
        return Ok(PalettedContainer::new(kind, ids[0], global_bits)?);
    }
    let bits = ((usize::BITS - (ids.len() - 1).leading_zeros()) as usize)
        .max(if kind == PaletteKind::Blocks { 4 } else { 1 });
    let per = 64 / bits;
    let Some(TagRef::LongArray(raw_words)) = c.get("data") else {
        return Err(ChunkNbtError::Invalid("missing palette data"));
    };
    let expected_words = kind.len().div_ceil(per);
    if raw_words.len() / 8 != expected_words {
        return Err(ChunkNbtError::Invalid("palette data length"));
    }
    let long_words = || {
        raw_words
            .as_chunks::<8>()
            .0
            .iter()
            .map(|c| i64::from_be_bytes(*c))
    };
    let max_val = 1u64 << global_bits;
    if ids.iter().any(|&id| u64::from(id) >= max_val) {
        return Err(ChunkNbtError::Palette(crate::PaletteError::Value));
    }

    let mask = (1u64 << bits) - 1;
    let max_indirect = usize::from(kind.max_bits());
    if bits <= max_indirect {
        let unique_ids = {
            let mut sorted = ids.clone();
            sorted.sort_unstable();
            sorted.windows(2).all(|w| w[0] != w[1])
        };
        if unique_ids {
            let (data_words, freq) =
                histogram_palette_indices(raw_words, bits, kind.len(), ids.len())
                    .ok_or(ChunkNbtError::Invalid("palette index"))?;
            let mut counts: Vec<(u32, u16)> = ids
                .iter()
                .copied()
                .zip(freq)
                .filter(|&(_, c)| c > 0)
                .collect();
            counts.sort_unstable_by_key(|&(k, _)| k);
            if counts.len() == 1 {
                return Ok(PalettedContainer::new(kind, counts[0].0, global_bits)?);
            }
            let expected_bits = ((usize::BITS - (counts.len() - 1).leading_zeros()) as usize)
                .max(if kind == PaletteKind::Blocks { 4 } else { 1 });
            if expected_bits == bits {
                return Ok(PalettedContainer::from_nbt_parts(
                    kind,
                    global_bits,
                    bits as u8,
                    ids,
                    counts,
                    data_words,
                ));
            }
        }
    }

    let mut values = Vec::with_capacity(kind.len());
    let mut rem = kind.len();
    for word in long_words() {
        let mut w = word as u64;
        let n = rem.min(per);
        for _ in 0..n {
            let idx = (w & mask) as usize;
            let id = *ids
                .get(idx)
                .ok_or(ChunkNbtError::Invalid("palette index"))?;
            values.push(id);
            w >>= bits;
        }
        rem -= n;
    }
    Ok(PalettedContainer::from_values_u32(
        kind,
        &values,
        global_bits,
    )?)
}

fn strip_source_nbt_ref(
    root: ferrite_nbt::binary::CompoundRef<'_>,
    min_sec: i32,
    max_sec: i32,
) -> Option<Compound> {
    use ferrite_nbt::binary::TagRef;

    let mut out = Compound::new();
    for (k, v) in root.iter() {
        match k.as_ref() {
            "DataVersion" | "Heightmaps" | "block_entities" => {}
            "sections" => {
                if let TagRef::List { elem_id: 10, .. } = v
                    && let Some(secs) = v.list_iter()
                {
                    let mut kept = Vec::new();
                    for item in secs {
                        let TagRef::Compound(s) = item else {
                            continue;
                        };
                        let in_range = matches!(
                            s.get("Y"),
                            Some(TagRef::Byte(y))
                                if i32::from(y) >= min_sec && i32::from(y) < max_sec
                        );
                        if !in_range {
                            if let Ok(owned) = s.to_owned() {
                                kept.push(owned);
                            }
                            continue;
                        }
                        let mut stripped = Compound::new();
                        for (sk, sv) in s.iter() {
                            if !matches!(sk.as_ref(), "block_states" | "biomes")
                                && let Ok(owned_val) = sv.to_owned()
                            {
                                stripped.insert(sk.into_owned(), owned_val);
                            }
                        }
                        if stripped.len() > 1 || !stripped.contains_key("Y") {
                            kept.push(stripped);
                        }
                    }
                    if !kept.is_empty() {
                        out.insert(k.into_owned(), Tag::List(List::Compound(kept)));
                    }
                }
            }
            _ => {
                if let Ok(owned) = v.to_owned() {
                    out.insert(k.into_owned(), owned);
                }
            }
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

/// Zero-copy NBT chunk reader decoding serialized uncompressed NBT directly from `bytes` without
/// materializing full owned `Tag` trees for every section palette and long array.
pub fn chunk_from_nbt_bytes(
    bytes: &[u8],
    min_y: i32,
    height: u32,
    registry: &impl BlockStateRegistry,
) -> Result<Chunk, ChunkNbtError> {
    decode_chunk_bytes(bytes, min_y, height, registry, None)
}

/// [`chunk_from_nbt_bytes`] plus the stored `SkyLight`/`BlockLight` arrays, read in the same walk
/// over every section instead of a second one.
///
/// `light_sections` is the dimension's light section count (`sections + 2`); light index `i` maps
/// to section `Y = min_y / 16 - 1 + i`. Light that is absent stays [`LightSection::Unknown`]. A
/// light array that is not exactly 2048 bytes is an error, reported only after the chunk itself
/// decoded (so a chunk error wins, as with two separate passes).
pub fn chunk_and_light_from_nbt_bytes(
    bytes: &[u8],
    min_y: i32,
    height: u32,
    light_sections: usize,
    registry: &impl BlockStateRegistry,
) -> Result<(Chunk, LightData), ChunkNbtError> {
    let mut light = LightData {
        sky: vec![LightSection::Unknown; light_sections],
        block: vec![LightSection::Unknown; light_sections],
    };
    let chunk = decode_chunk_bytes(bytes, min_y, height, registry, Some(&mut light))?;
    Ok((chunk, light))
}

fn decode_chunk_bytes(
    bytes: &[u8],
    min_y: i32,
    height: u32,
    registry: &impl BlockStateRegistry,
    mut light: Option<&mut LightData>,
) -> Result<Chunk, ChunkNbtError> {
    use ferrite_nbt::binary::TagRef;

    let mut light_error: Option<&'static str> = None;

    let (_, root_tag) = ferrite_nbt::binary::read_named_ref(bytes)
        .map_err(|_| ChunkNbtError::Invalid("malformed NBT"))?;
    let TagRef::Compound(root) = root_tag else {
        return Err(ChunkNbtError::Invalid("expected compound"));
    };
    match root.get("DataVersion") {
        Some(TagRef::Int(v)) if v == DATA_VERSION => {}
        _ => return Err(ChunkNbtError::Invalid("unsupported data version")),
    }
    let air = registry
        .block_id("minecraft:air", &BTreeMap::new())
        .ok_or(ChunkNbtError::Invalid("missing air"))?;
    let biome = registry
        .biome_id("minecraft:plains")
        .ok_or(ChunkNbtError::Invalid("missing plains"))?;
    let mut chunk = Chunk::new(
        min_y,
        height,
        air,
        biome,
        registry.block_bits(),
        registry.biome_bits(),
    )?;
    let Some(secs_tag @ TagRef::List { elem_id: 10, .. }) = root.get("sections") else {
        return Err(ChunkNbtError::Invalid("missing sections"));
    };
    for sec_item in secs_tag
        .list_iter()
        .ok_or(ChunkNbtError::Invalid("missing sections"))?
    {
        let TagRef::Compound(section) = sec_item else {
            return Err(ChunkNbtError::Invalid("expected compound"));
        };
        // One walk over the section's fields (first occurrence of a key wins, like `get`).
        let (mut y_tag, mut bs_tag, mut bio_tag, mut sky_tag, mut block_tag) =
            (None, None, None, None, None);
        for (key, value) in section.iter() {
            let slot = match key.as_ref() {
                "Y" => &mut y_tag,
                "block_states" => &mut bs_tag,
                "biomes" => &mut bio_tag,
                "SkyLight" if light.is_some() => &mut sky_tag,
                "BlockLight" if light.is_some() => &mut block_tag,
                _ => continue,
            };
            if slot.is_none() {
                *slot = Some(value);
            }
            if y_tag.is_some()
                && bs_tag.is_some()
                && bio_tag.is_some()
                && (light.is_none() || (sky_tag.is_some() && block_tag.is_some()))
            {
                break;
            }
        }
        let sy = match y_tag {
            Some(TagRef::Byte(v)) => i32::from(v),
            _ => return Err(ChunkNbtError::Invalid("section Y")),
        };
        if let Some(light) = light.as_deref_mut() {
            let light_idx = sy - min_y.div_euclid(16) + 1;
            if (0..light.sky.len() as i32).contains(&light_idx) {
                for (name, tag, target) in [
                    ("SkyLight", sky_tag, &mut light.sky),
                    ("BlockLight", block_tag, &mut light.block),
                ] {
                    if let Some(TagRef::ByteArray(light_bytes)) = tag {
                        match <&[u8; 2048]>::try_from(light_bytes) {
                            Ok(arr) => {
                                target[light_idx as usize] = LightSection::Data(Arc::new(*arr));
                            }
                            Err(_) => {
                                light_error.get_or_insert(if name == "SkyLight" {
                                    "invalid SkyLight length"
                                } else {
                                    "invalid BlockLight length"
                                });
                            }
                        }
                    }
                }
            }
        }
        let idx = sy - min_y.div_euclid(16);
        if idx < 0 || idx >= chunk.sections.len() as i32 {
            continue;
        }
        let Some(TagRef::Compound(bs)) = bs_tag else {
            return Err(ChunkNbtError::Invalid("missing block states"));
        };
        let blocks = decode_container_ref(bs, PaletteKind::Blocks, registry)?;
        let Some(TagRef::Compound(bio)) = bio_tag else {
            return Err(ChunkNbtError::Invalid("missing biomes"));
        };
        let biomes = decode_container_ref(bio, PaletteKind::Biomes, registry)?;
        let (mut count, mut fluid_count, mut random_blocks, mut random_fluids) =
            (0u16, 0u16, 0u16, 0u16);
        for (state, occurrences) in blocks.value_counts() {
            let occurrences = occurrences as u16;
            let flags = registry.flags(state);
            if !flags.air {
                count += occurrences;
            }
            if flags.fluid {
                fluid_count += occurrences;
            }
            if registry.randomly_ticking(state) {
                random_blocks += occurrences;
            }
            if registry.fluid_randomly_ticking(state) {
                random_fluids += occurrences;
            }
        }
        chunk.sections[idx as usize] = ChunkSection {
            blocks,
            biomes,
            block_count: count,
            fluid_count,
            random_blocks,
            random_fluids,
        };
    }
    if let Some(entities_tag @ TagRef::List { elem_id: 10, .. }) = root.get("block_entities")
        && let Some(entities) = entities_tag.list_iter()
    {
        for entity_item in entities {
            let TagRef::Compound(entity_ref) = entity_item else {
                continue;
            };
            let (Some(TagRef::Int(x)), Some(TagRef::Int(y)), Some(TagRef::Int(z))) = (
                entity_ref.get("x"),
                entity_ref.get("y"),
                entity_ref.get("z"),
            ) else {
                continue;
            };
            let Some(name) = entity_ref
                .get("id")
                .and_then(|t| t.as_str().map(str::to_owned))
            else {
                continue;
            };
            let Some(type_id) = registry.entity_id(&name) else {
                continue;
            };
            let Ok(owned) = entity_ref.to_owned() else {
                continue;
            };
            chunk.block_entities.insert(
                (x.rem_euclid(16) as u8, y, z.rem_euclid(16) as u8),
                BlockEntity {
                    type_id,
                    data: owned,
                },
            );
        }
    }
    let min_sec = min_y.div_euclid(16);
    let max_sec = (min_y + height as i32).div_euclid(16);
    chunk.source = strip_source_nbt_ref(root, min_sec, max_sec);
    chunk.recompute_heightmaps(registry);
    if let Some(message) = light_error {
        return Err(ChunkNbtError::Invalid(message));
    }
    Ok(chunk)
}
fn state_tag(id: u32, registry: &impl BlockStateRegistry) -> Result<Tag, ChunkNbtError> {
    let state = registry
        .block_state(id)
        .ok_or_else(|| ChunkNbtError::Unknown(format!("block state {id}")))?;
    if state.properties.is_empty() || registry.block_id(&state.name, &BTreeMap::new()) == Some(id) {
        return Ok(Tag::String(state.name.clone()));
    }
    let mut p = Compound::new();
    for (k, v) in &state.properties {
        p.insert(k.clone(), Tag::String(v.clone()));
    }
    let mut c = Compound::new();
    c.insert("id".into(), Tag::String(state.name.clone()));
    c.insert("properties".into(), Tag::Compound(p));
    Ok(Tag::Compound(c))
}
fn encode_container(
    container: &PalettedContainer,
    kind: PaletteKind,
    registry: &impl BlockStateRegistry,
) -> Result<Compound, ChunkNbtError> {
    let palette = container.palette();
    let mut out = Compound::new();
    if kind == PaletteKind::Biomes {
        let mut names = Vec::with_capacity(palette.len());
        for &id in palette {
            let name = registry
                .biome_name(id)
                .ok_or_else(|| ChunkNbtError::Unknown(format!("biome {id}")))?;
            names.push(name.to_owned());
        }
        out.insert("palette".into(), Tag::List(List::String(names)));
    } else {
        let tags: Vec<Tag> = palette
            .iter()
            .map(|&id| state_tag(id, registry))
            .collect::<Result<_, _>>()?;
        if tags.iter().all(|t| matches!(t, Tag::String(_))) {
            out.insert(
                "palette".into(),
                Tag::List(List::String(
                    tags.into_iter()
                        .map(|t| {
                            if let Tag::String(s) = t {
                                s
                            } else {
                                unreachable!()
                            }
                        })
                        .collect(),
                )),
            );
        } else {
            out.insert(
                "palette".into(),
                Tag::List(List::Compound(
                    tags.into_iter()
                        .map(|t| {
                            if let Tag::Compound(c) = t {
                                c
                            } else {
                                let mut c = Compound::new();
                                c.insert(String::new(), t);
                                c
                            }
                        })
                        .collect(),
                )),
            );
        }
    }
    if palette.len() > 1 {
        let bits = ((usize::BITS - (palette.len() - 1).leading_zeros()) as usize)
            .max(if kind == PaletteKind::Blocks { 4 } else { 1 });
        let per = 64 / bits;
        let expected_words = kind.len().div_ceil(per);
        // Fast path: when the container already uses an indirect palette of this exact bit width
        // and its packed word array matches the target length, copy the packed u64 words directly
        // instead of re-querying all 4,096 blocks.
        if usize::from(container.bits_per_entry()) == bits
            && container.packed_data().len() == expected_words
        {
            out.insert(
                "data".into(),
                Tag::LongArray(container.packed_data().iter().map(|&n| n as i64).collect()),
            );
        } else {
            let mut words = vec![0i64; expected_words];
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
                    .ok_or(ChunkNbtError::Invalid("missing palette value"))?
                        as u64;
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
            out.insert("data".into(), Tag::LongArray(words));
        }
    }
    Ok(out)
}
pub fn chunk_to_nbt(
    chunk: &Chunk,
    registry: &impl BlockStateRegistry,
) -> Result<Tag, ChunkNbtError> {
    let mut root = chunk.source.clone().unwrap_or_default();
    root.insert("DataVersion".into(), Tag::Int(DATA_VERSION));
    let old_sections = match root.swap_remove("sections") {
        Some(Tag::List(List::Compound(v))) => v,
        _ => Vec::new(),
    };
    let min_sec = chunk.min_y.div_euclid(16);
    let max_sec = (chunk.min_y + chunk.height as i32).div_euclid(16);
    let mut in_range_old: Vec<Option<Compound>> = vec![None; chunk.sections.len()];
    let mut out_of_range_old = Vec::new();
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
            out_of_range_old.push(sec);
        }
    }
    let mut sections = Vec::with_capacity(chunk.sections.len() + out_of_range_old.len());
    for (i, (section, old_sec)) in chunk.sections.iter().zip(in_range_old).enumerate() {
        let y = min_sec + i as i32;
        let y8 = i8::try_from(y).map_err(|_| ChunkNbtError::Invalid("section y out of range"))?;
        let mut c = old_sec.unwrap_or_default();
        c.insert("Y".into(), Tag::Byte(y8));
        c.insert(
            "block_states".into(),
            Tag::Compound(encode_container(
                &section.blocks,
                PaletteKind::Blocks,
                registry,
            )?),
        );
        c.insert(
            "biomes".into(),
            Tag::Compound(encode_container(
                &section.biomes,
                PaletteKind::Biomes,
                registry,
            )?),
        );
        sections.push(c);
    }
    sections.extend(out_of_range_old);
    root.insert("sections".into(), Tag::List(List::Compound(sections)));
    let mut heights = Compound::new();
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
        heights.insert(name.into(), Tag::LongArray(words.to_vec()));
    }
    root.insert("Heightmaps".into(), Tag::Compound(heights));
    let cx = match root.get("xPos") {
        Some(Tag::Int(n)) => *n,
        _ => 0,
    };
    let cz = match root.get("zPos") {
        Some(Tag::Int(n)) => *n,
        _ => 0,
    };
    let entities = chunk
        .block_entities
        .iter()
        .filter_map(|(&(x, y, z), entity)| {
            // Vanilla's block-entity codec drops a type it cannot write instead of failing the
            // whole chunk; the rest of the chunk must still be saved.
            let Some(name) = registry.entity_name(entity.type_id) else {
                tracing::warn!(
                    type_id = entity.type_id,
                    "not saving a block entity of an unknown type"
                );
                return None;
            };
            let mut c = entity.data.clone();
            c.insert("id".into(), Tag::String(name.into()));
            c.insert("x".into(), Tag::Int(cx * 16 + i32::from(x)));
            c.insert("y".into(), Tag::Int(y));
            c.insert("z".into(), Tag::Int(cz * 16 + i32::from(z)));
            Some(c)
        })
        .collect::<Vec<_>>();
    root.insert("block_entities".into(), Tag::List(List::Compound(entities)));
    Ok(Tag::Compound(root))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BlockFlags, PaletteError};

    /// A registry that reports an unencodable global state width.
    struct WideRegistry;
    impl crate::BlockInfo for WideRegistry {
        fn flags(&self, _state: u32) -> BlockFlags {
            BlockFlags::default()
        }
    }
    impl BlockStateRegistry for WideRegistry {
        fn block_id(&self, name: &str, _: &BTreeMap<String, String>) -> Option<u32> {
            Some(u32::from(name != "minecraft:air"))
        }
        fn block_state(&self, _id: u32) -> Option<&crate::BlockState> {
            None
        }
        fn biome_id(&self, _name: &str) -> Option<u32> {
            Some(0)
        }
        fn biome_name(&self, _id: u32) -> Option<&str> {
            None
        }
        fn entity_id(&self, _name: &str) -> Option<u32> {
            None
        }
        fn entity_name(&self, _id: u32) -> Option<&str> {
            None
        }
        fn block_bits(&self) -> u8 {
            64
        }
        fn biome_bits(&self) -> u8 {
            6
        }
    }

    // Regression: a registry that reports 64 or more global bits made the decoder
    // evaluate `1u64 << global_bits`, which overflows instead of rejecting the data.
    #[test]
    fn out_of_range_global_bits_are_rejected_without_overflowing() {
        let mut section = Compound::new();
        section.insert(
            "palette".into(),
            Tag::List(List::String(vec![
                "minecraft:air".into(),
                "minecraft:stone".into(),
            ])),
        );
        section.insert("data".into(), Tag::LongArray(vec![0i64; 256]));
        let error = decode_container(&section, PaletteKind::Blocks, &WideRegistry)
            .expect_err("64 global bits cannot be decoded");
        assert!(matches!(
            error,
            ChunkNbtError::Palette(PaletteError::InvalidBits)
        ));
    }

    struct TinyReg([crate::BlockState; 2]);
    impl TinyReg {
        fn new() -> Self {
            Self([
                crate::BlockState {
                    name: "minecraft:air".into(),
                    properties: BTreeMap::new(),
                },
                crate::BlockState {
                    name: "minecraft:stone".into(),
                    properties: BTreeMap::new(),
                },
            ])
        }
    }
    impl crate::BlockInfo for TinyReg {
        fn flags(&self, state: u32) -> BlockFlags {
            BlockFlags {
                air: state == 0,
                ..BlockFlags::default()
            }
        }
    }
    impl BlockStateRegistry for TinyReg {
        fn block_id(&self, name: &str, _: &BTreeMap<String, String>) -> Option<u32> {
            self.0
                .iter()
                .position(|s| s.name == name)
                .and_then(|i| u32::try_from(i).ok())
        }
        fn block_state(&self, id: u32) -> Option<&crate::BlockState> {
            self.0.get(id as usize)
        }
        fn biome_id(&self, name: &str) -> Option<u32> {
            (name == "minecraft:plains").then_some(0)
        }
        fn biome_name(&self, id: u32) -> Option<&str> {
            (id == 0).then_some("minecraft:plains")
        }
        fn entity_id(&self, _name: &str) -> Option<u32> {
            None
        }
        fn entity_name(&self, _id: u32) -> Option<&str> {
            None
        }
        fn block_bits(&self) -> u8 {
            15
        }
        fn biome_bits(&self) -> u8 {
            6
        }
    }

    #[test]
    fn chunk_from_nbt_bytes_matches_owned_tag_loader() {
        let reg = TinyReg::new();
        let mut orig = Chunk::new(0, 16, 0, 0, 15, 6).unwrap();
        orig.set_block(1, 2, 3, 1, &reg).unwrap();
        let tag = chunk_to_nbt(&orig, &reg).unwrap();
        let owned = chunk_from_nbt(&tag, 0, 16, &reg).unwrap();
        let bytes = ferrite_nbt::binary::write_named("", &tag).unwrap();
        let zerocopy = chunk_from_nbt_bytes(&bytes, 0, 16, &reg).unwrap();
        assert_eq!(zerocopy.block(1, 2, 3), owned.block(1, 2, 3));
        assert_eq!(zerocopy.block(0, 0, 0), owned.block(0, 0, 0));
    }
    /// The unrolled histogram must match a naive per-entry count for every width, section length
    /// (including a partial last word) and palette size, and must reject out-of-palette indices.
    #[test]
    fn palette_histogram_matches_naive_count_and_rejects_bad_indices() {
        let mut rng = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng
        };
        for bits in 1..=8usize {
            let per = 64 / bits;
            for len in [64usize, 4096, 63, 100] {
                let words = len.div_ceil(per);
                for palette_len in [2usize, 1usize << bits] {
                    let mut entries = Vec::new();
                    let mut raw = Vec::new();
                    let mut rem = len;
                    for word_index in 0..words {
                        // Alternate groups of five words repeat one pattern (zero padding, as vanilla
                        // writes it), forming runs of equal words next to random ones.
                        let rem_words_is_run = (word_index / 5) % 2 == 0;
                        let mut w = if rem_words_is_run { 0 } else { next() }; // else random padding bits
                        let n = rem.min(per);
                        for lane in 0..n {
                            let v = if rem_words_is_run {
                                (lane % palette_len) as u64
                            } else if lane % 7 < 3 {
                                0
                            } else {
                                next() % palette_len as u64
                            };
                            w &= !(((1u64 << bits) - 1) << (lane * bits));
                            w |= v << (lane * bits);
                            entries.push(v as usize);
                        }
                        rem -= n;
                        raw.extend_from_slice(&w.to_be_bytes());
                    }
                    let mut naive = vec![0u16; palette_len];
                    for &e in &entries {
                        naive[e] += 1;
                    }
                    let (data, freq) =
                        histogram_palette_indices(&raw, bits, len, palette_len).unwrap();
                    assert_eq!(freq, naive, "bits {bits} len {len} palette {palette_len}");
                    assert_eq!(data.len(), words);
                    assert_eq!(data[0], u64::from_be_bytes(raw[..8].try_into().unwrap()));
                    if palette_len > 2 {
                        // One index past the palette is an error ...
                        let mut bad = raw.clone();
                        let mut w = u64::from_be_bytes(bad[..8].try_into().unwrap());
                        w &= !((1u64 << bits) - 1);
                        w |= (palette_len as u64).min((1u64 << bits) - 1);
                        bad[..8].copy_from_slice(&w.to_be_bytes());
                        if (w & ((1u64 << bits) - 1)) as usize >= palette_len {
                            assert!(
                                histogram_palette_indices(&bad, bits, len, palette_len).is_none()
                            );
                        }
                    }
                }
            }
        }
    }
    /// Builds chunk NBT bytes whose sections carry `SkyLight`/`BlockLight` in varied key orders,
    /// with sections below, inside and above the chunk's Y range.
    fn lit_chunk_bytes(reg: &TinyReg, bad_light: Option<(&str, usize)>) -> Vec<u8> {
        let mut orig = Chunk::new(0, 48, 0, 0, 15, 6).unwrap();
        orig.set_block(1, 2, 3, 1, reg).unwrap();
        orig.set_block(4, 20, 5, 1, reg).unwrap();
        let mut tag = chunk_to_nbt(&orig, reg).unwrap();
        let Tag::Compound(root) = &mut tag else {
            unreachable!()
        };
        let Some(Tag::List(List::Compound(sections))) = root.get_mut("sections") else {
            panic!("sections")
        };
        // Extra sections: one below (Y = -1) and one above (Y = 3) the chunk range.
        for y in [-1i8, 3] {
            let mut extra = sections[0].clone();
            extra.insert("Y".into(), Tag::Byte(y));
            sections.push(extra);
        }
        for (i, section) in sections.iter_mut().enumerate() {
            let sky = vec![(i as i8).wrapping_mul(7).wrapping_add(1); 2048];
            let block = vec![(i as i8).wrapping_mul(13).wrapping_add(2); 2048];
            // Alternate which light arrays exist and where they sit among the other keys.
            let mut rebuilt = Compound::new();
            if i % 2 == 0 {
                rebuilt.insert("SkyLight".into(), Tag::ByteArray(sky.clone()));
            }
            for (k, v) in section.iter() {
                rebuilt.insert(k.clone(), v.clone());
            }
            if i % 3 != 2 {
                rebuilt.insert("BlockLight".into(), Tag::ByteArray(block));
            }
            if i % 2 == 1 {
                rebuilt.insert("SkyLight".into(), Tag::ByteArray(sky));
            }
            if let Some((name, at)) = bad_light
                && at == i
            {
                rebuilt.insert(name.into(), Tag::ByteArray(vec![1; 2047]));
            }
            *section = rebuilt;
        }
        ferrite_nbt::binary::write_named("", &tag).unwrap()
    }

    /// The old two-walk reader (`chunk_from_nbt_bytes` + a separate light walk), kept as the
    /// reference the fused reader must match.
    fn two_pass_reference(
        bytes: &[u8],
        light_sections: usize,
        reg: &TinyReg,
    ) -> Result<(Chunk, LightData), String> {
        use ferrite_nbt::binary::{TagRef, read_named_ref};
        let chunk = chunk_from_nbt_bytes(bytes, 0, 48, reg).map_err(|e| e.to_string())?;
        let mut light = LightData {
            sky: vec![LightSection::Unknown; light_sections],
            block: vec![LightSection::Unknown; light_sections],
        };
        if let Ok((_, TagRef::Compound(root))) = read_named_ref(bytes)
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
                let idx = i32::from(y) + 1;
                if !(0..light.sky.len() as i32).contains(&idx) {
                    continue;
                }
                for (name, target) in [
                    ("SkyLight", &mut light.sky),
                    ("BlockLight", &mut light.block),
                ] {
                    if let Some(TagRef::ByteArray(light_bytes)) = section.get(name) {
                        let arr: &[u8; 2048] = light_bytes
                            .try_into()
                            .map_err(|_| format!("invalid {name} length"))?;
                        target[idx as usize] = LightSection::Data(Arc::new(*arr));
                    }
                }
            }
        }
        Ok((chunk, light))
    }

    #[test]
    fn fused_light_reader_matches_the_two_pass_reader() {
        let reg = TinyReg::new();
        let bytes = lit_chunk_bytes(&reg, None);
        let (chunk, light) = chunk_and_light_from_nbt_bytes(&bytes, 0, 48, 5, &reg).unwrap();
        let (ref_chunk, ref_light) = two_pass_reference(&bytes, 5, &reg).unwrap();
        assert_eq!(light.sky, ref_light.sky);
        assert_eq!(light.block, ref_light.block);
        assert!(light.sky.iter().any(|s| matches!(s, LightSection::Data(_))));
        assert!(
            light
                .block
                .iter()
                .any(|s| matches!(s, LightSection::Unknown))
        );
        // Sections below/above the chunk range still deliver light inside the light range.
        assert!(matches!(light.sky[0], LightSection::Data(_)));
        assert_eq!(chunk.sections().len(), ref_chunk.sections().len());
        for (a, b) in chunk.sections().iter().zip(ref_chunk.sections()) {
            assert_eq!(a.blocks().packed_data(), b.blocks().packed_data());
            assert_eq!(a.blocks().palette(), b.blocks().palette());
            assert_eq!(a.block_count(), b.block_count());
        }
        assert_eq!(chunk.source, ref_chunk.source);
        assert_eq!(
            crate::encode_chunk_packet(0, 0, &chunk, &light).unwrap(),
            crate::encode_chunk_packet(0, 0, &ref_chunk, &ref_light).unwrap()
        );
        // The chunk-only entry point is unchanged.
        let plain = chunk_from_nbt_bytes(&bytes, 0, 48, &reg).unwrap();
        assert_eq!(plain.source, chunk.source);
    }

    #[test]
    fn fused_light_reader_reports_bad_light_like_the_two_pass_reader() {
        let reg = TinyReg::new();
        for (name, at) in [("SkyLight", 0usize), ("BlockLight", 1), ("SkyLight", 4)] {
            let bytes = lit_chunk_bytes(&reg, Some((name, at)));
            let fused = chunk_and_light_from_nbt_bytes(&bytes, 0, 48, 5, &reg)
                .map(|_| ())
                .expect_err("2047-byte light must be rejected");
            let reference = two_pass_reference(&bytes, 5, &reg)
                .map(|_| ())
                .expect_err("reference rejects too");
            assert!(
                fused.to_string().ends_with(&reference),
                "{fused} vs {reference}"
            );
        }
        // A broken chunk is reported before broken light, as with two passes.
        let mut bytes = lit_chunk_bytes(&reg, Some(("SkyLight", 0)));
        let needle = b"minecraft:stone";
        let at = bytes
            .windows(needle.len())
            .position(|w| w == needle)
            .unwrap();
        bytes[at + needle.len() - 1] = b'x';
        let fused = chunk_and_light_from_nbt_bytes(&bytes, 0, 48, 5, &reg).unwrap_err();
        assert!(matches!(fused, ChunkNbtError::Unknown(_)), "{fused}");
    }
}
