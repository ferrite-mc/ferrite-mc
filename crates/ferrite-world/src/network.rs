use crate::{Chunk, HeightmapKind, put_varint};
use ferrite_nbt::binary;
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LightSection {
    Unknown,
    Empty,
    Data(Arc<[u8; 2048]>),
}

impl LightSection {
    /// Returns a shared all-`0xff` sky-light section without heap allocation per chunk.
    #[inline]
    pub fn full_sky() -> Self {
        static FULL: OnceLock<Arc<[u8; 2048]>> = OnceLock::new();
        Self::Data(Arc::clone(FULL.get_or_init(|| Arc::new([0xff; 2048]))))
    }
}
#[derive(Debug, Clone, Default)]
pub struct LightData {
    pub sky: Vec<LightSection>,
    pub block: Vec<LightSection>,
}
#[derive(Debug, thiserror::Error)]
pub enum NetworkError {
    #[error("light section count does not match dimension")]
    LightCount,
    #[error("block entity Y out of range")]
    EntityY,
    #[error(transparent)]
    Nbt(#[from] binary::Error),
}
/// `minecraft:end_portal` as (block state, block entity type). The client draws the portal
/// through its block entity, which nothing stores for portals the server placed or generated.
fn end_portal_ids() -> Option<(u32, u32)> {
    static IDS: OnceLock<Option<(u32, u32)>> = OnceLock::new();
    *IDS.get_or_init(|| {
        let state = ferrite_data::blocks::default_state("minecraft:end_portal")?;
        let kind =
            ferrite_data::registries::id("minecraft:block_entity_type", "minecraft:end_portal")?;
        Some((u32::from(state), u32::try_from(kind).ok()?))
    })
}

/// Portal blocks without a stored block entity, as (packed xz, y).
fn bare_end_portals(chunk: &Chunk, state: u32) -> Vec<(u8, u8, i32)> {
    let mut bare = Vec::new();
    for (section, base) in chunk.sections().iter().zip((chunk.min_y()..).step_by(16)) {
        let blocks = section.blocks();
        if !blocks.has_count(state) {
            continue;
        }
        for index in 0..4096 {
            if blocks.get(index) != Some(state) {
                continue;
            }
            let (x, z) = ((index & 15) as u8, ((index >> 4) & 15) as u8);
            let y = base + (index >> 8) as i32;
            if !chunk.block_entities.contains_key(&(x, y, z)) {
                bare.push((x, z, y));
            }
        }
    }
    bare
}

fn encode_varint_buf(buf: &mut [u8; 5], mut value: u32) -> usize {
    let mut i = 0;
    loop {
        if value & !0x7f == 0 {
            buf[i] = value as u8;
            return i + 1;
        }
        buf[i] = ((value & 0x7f) | 0x80) as u8;
        value >>= 7;
        i += 1;
    }
}
/// Encode the complete packet body, including coordinates and light masks.
pub fn encode_chunk_packet(
    x: i32,
    z: i32,
    chunk: &Chunk,
    light: &LightData,
) -> Result<Vec<u8>, NetworkError> {
    let mut out = Vec::with_capacity(8192);
    encode_chunk_packet_into(x, z, chunk, light, &mut out)?;
    Ok(out)
}
/// Append the complete packet body straight into `out` without intermediate section/NBT copies.
pub fn encode_chunk_packet_into(
    x: i32,
    z: i32,
    chunk: &Chunk,
    light: &LightData,
    out: &mut Vec<u8>,
) -> Result<(), NetworkError> {
    let count = chunk.sections().len() + 2;
    if light.sky.len() != count || light.block.len() != count {
        return Err(NetworkError::LightCount);
    }
    out.extend_from_slice(&x.to_be_bytes());
    out.extend_from_slice(&z.to_be_bytes());
    put_varint(out, HeightmapKind::ALL.len() as u32);
    let bits = (u32::BITS - chunk.height_blocks().leading_zeros()) as usize;
    let per = 64 / bits;
    let word_len = 256usize.div_ceil(per);
    let mut words_buf = [0u64; 64];
    let words = &mut words_buf[..word_len];
    for kind in HeightmapKind::ALL {
        put_varint(out, kind as u32);
        words.fill(0);
        let mut word_idx = 0usize;
        let mut shift = 0usize;
        for &value in chunk.heights(kind) {
            words[word_idx] |= u64::from(value) << shift;
            shift += bits;
            if shift + bits > 64 {
                shift = 0;
                word_idx += 1;
            }
        }
        put_varint(out, word_len as u32);
        crate::write_be_u64_slice(out, words);
    }
    let len_pos = out.len();
    out.extend_from_slice(&[0, 0, 0]);
    let sections_start = out.len();
    for section in chunk.sections() {
        section.encode_network_into(out);
    }
    let sections_len = out.len() - sections_start;
    let mut len_buf = [0u8; 5];
    let len_bytes = encode_varint_buf(&mut len_buf, sections_len as u32);
    if len_bytes == 3 {
        out[len_pos..sections_start].copy_from_slice(&len_buf[..3]);
    } else if len_bytes < 3 {
        let shift = 3 - len_bytes;
        out.copy_within(sections_start.., len_pos + len_bytes);
        out.truncate(out.len() - shift);
        out[len_pos..len_pos + len_bytes].copy_from_slice(&len_buf[..len_bytes]);
    } else {
        let extra = len_bytes - 3;
        let old_end = out.len();
        out.resize(old_end + extra, 0);
        out.copy_within(sections_start..old_end, sections_start + extra);
        out[len_pos..len_pos + len_bytes].copy_from_slice(&len_buf[..len_bytes]);
    }
    let portal = end_portal_ids();
    let bare = portal.map_or_else(Vec::new, |(state, _)| bare_end_portals(chunk, state));
    put_varint(out, (chunk.block_entities.len() + bare.len()) as u32);
    for (&(x, y, z), entity) in &chunk.block_entities {
        if x >= 16 || z >= 16 {
            return Err(NetworkError::EntityY);
        }
        out.push((x << 4) | z);
        out.extend_from_slice(
            &i16::try_from(y)
                .map_err(|_| NetworkError::EntityY)?
                .to_be_bytes(),
        );
        put_varint(out, entity.type_id);
        binary::write_network_compound_into_skipping(out, &entity.data, &["x", "y", "z"])?;
    }
    if let Some((_, kind)) = portal {
        for (x, z, y) in bare {
            out.push((x << 4) | z);
            out.extend_from_slice(
                &i16::try_from(y)
                    .map_err(|_| NetworkError::EntityY)?
                    .to_be_bytes(),
            );
            put_varint(out, kind);
            binary::write_network_compound_into_skipping(out, &Default::default(), &[])?;
        }
    }
    write_mask(out, &light.sky, false);
    write_mask(out, &light.block, false);
    write_mask(out, &light.sky, true);
    write_mask(out, &light.block, true);
    write_arrays(out, &light.sky);
    write_arrays(out, &light.block);
    Ok(())
}
fn write_mask(out: &mut Vec<u8>, sections: &[LightSection], empty: bool) {
    let word_count = sections.len().div_ceil(64);
    let mut stack = [0u64; 4];
    let mut heap = Vec::new();
    let words: &mut [u64] = if word_count <= stack.len() {
        &mut stack[..word_count]
    } else {
        heap.resize(word_count, 0);
        &mut heap
    };
    for (i, section) in sections.iter().enumerate() {
        if if empty {
            matches!(section, LightSection::Empty)
        } else {
            matches!(section, LightSection::Data(_))
        } {
            words[i / 64] |= 1u64 << (i % 64);
        }
    }
    // 26.3 reads a light mask (`java.util.BitSet`) as a VarInt-prefixed byte array of
    // `BitSet.toByteArray()`: little-endian bytes without trailing zero bytes.
    let mut trimmed_len = words.len() * 8;
    while trimmed_len > 0 {
        let word = words[(trimmed_len - 1) / 8];
        let byte = ((word >> (((trimmed_len - 1) % 8) * 8)) & 0xff) as u8;
        if byte != 0 {
            break;
        }
        trimmed_len -= 1;
    }
    put_varint(out, trimmed_len as u32);
    for (idx, &word) in words.iter().enumerate() {
        let start = idx * 8;
        if start >= trimmed_len {
            break;
        }
        let take = (trimmed_len - start).min(8);
        out.extend_from_slice(&word.to_le_bytes()[..take]);
    }
}
fn write_arrays(out: &mut Vec<u8>, sections: &[LightSection]) {
    put_varint(
        out,
        sections
            .iter()
            .filter(|s| matches!(s, LightSection::Data(_)))
            .count() as u32,
    );
    for section in sections {
        if let LightSection::Data(data) = section {
            put_varint(out, 2048);
            out.extend_from_slice(&data[..]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::{BlockFlags, BlockInfo};

    struct Solid;
    impl BlockInfo for Solid {
        fn flags(&self, state: u32) -> BlockFlags {
            BlockFlags {
                air: state == 0,
                ..BlockFlags::default()
            }
        }
    }

    #[test]
    fn end_portals_are_sent_with_a_block_entity() {
        let (state, kind) = end_portal_ids().expect("vanilla ids");
        let mut chunk = Chunk::new(0, 32, 0, 0, 15, 6).unwrap();
        let light = LightData {
            sky: vec![LightSection::Empty; 4],
            block: vec![LightSection::Empty; 4],
        };
        chunk.set_block(3, 20, 5, state, &Solid).unwrap();
        assert_eq!(bare_end_portals(&chunk, state), vec![(3, 5, 20)]);

        // The entry follows the section data: count 1, xz, y, type.
        let mut entry = vec![1, (3 << 4) | 5, 0, 20];
        put_varint(&mut entry, kind);
        let packet = encode_chunk_packet(0, 0, &chunk, &light).unwrap();
        assert!(packet.windows(entry.len()).any(|window| window == entry));
    }
}
