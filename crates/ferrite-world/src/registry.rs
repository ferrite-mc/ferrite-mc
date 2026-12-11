use crate::{BlockFlags, BlockInfo};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BlockState {
    pub name: String,
    pub properties: BTreeMap<String, String>,
}
pub trait BlockStateRegistry: BlockInfo {
    fn block_id(&self, name: &str, properties: &BTreeMap<String, String>) -> Option<u32>;
    /// Allocation-free lookup by borrowed `(key, value)` property pairs (not required to be
    /// pre-sorted). Defaults to building a `BTreeMap` for test mocks; [`RuntimeRegistry`]
    /// overrides this with a zero-allocation lookup.
    fn block_id_slices(&self, name: &str, properties: &[(&str, &str)]) -> Option<u32> {
        let map: BTreeMap<String, String> = properties
            .iter()
            .map(|&(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        self.block_id(name, &map)
    }
    fn block_state(&self, id: u32) -> Option<&BlockState>;
    fn biome_id(&self, name: &str) -> Option<u32>;
    fn biome_name(&self, id: u32) -> Option<&str>;
    fn entity_id(&self, name: &str) -> Option<u32>;
    fn entity_name(&self, id: u32) -> Option<&str>;
    /// Global palette width for block states: `9..=32`. Decoders reject other widths.
    fn block_bits(&self) -> u8;
    /// Global palette width for biomes: `4..=32`. Decoders reject other widths.
    fn biome_bits(&self) -> u8;
}
#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("invalid registry data: {0}")]
    Invalid(&'static str),
}
/// Hasher for the registry's name-keyed tables. The std default (SipHash) costs more than the
/// lookup it guards; every key here is a registry name (`minecraft:...`), the tables are filled
/// once from trusted generated data, and callers only supply lookup keys, so flooding the table is
/// not possible. Eight bytes are mixed per step instead of one.
#[derive(Default)]
pub(crate) struct NameHasher(u64);

impl NameHasher {
    const K: u64 = 0x517c_c1b7_2722_0a95;
    #[inline(always)]
    fn mix(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(Self::K);
    }
}

impl std::hash::Hasher for NameHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let (words, tail) = bytes.as_chunks::<8>();
        for word in words {
            self.mix(u64::from_le_bytes(*word));
        }
        if !tail.is_empty() {
            let mut last = [0u8; 8];
            last[..tail.len()].copy_from_slice(tail);
            // Folding the length in keeps "ab" and "ab\0" apart.
            self.mix(u64::from_le_bytes(last) ^ ((tail.len() as u64) << 56));
        }
    }
    #[inline]
    fn write_u8(&mut self, value: u8) {
        self.mix(u64::from(value));
    }
    #[inline]
    fn write_u32(&mut self, value: u32) {
        self.mix(u64::from(value));
    }
    #[inline]
    fn finish(&self) -> u64 {
        self.0.rotate_left(26)
    }
}

type NameMap<V> = HashMap<String, V, std::hash::BuildHasherDefault<NameHasher>>;
type LookupByName = NameMap<Vec<(Box<[(String, String)]>, u32)>>;

#[derive(Debug)]
struct BlockTables {
    states: Vec<Option<Arc<BlockState>>>,
    lookup: OnceLock<LookupByName>,
    defaults: NameMap<u32>,
}

impl BlockTables {
    fn load(blocks_path: &Path) -> Result<Self, RegistryError> {
        #[derive(serde::Deserialize)]
        struct RawBlock {
            states: Vec<RawState>,
        }
        #[derive(serde::Deserialize)]
        struct RawState {
            id: u32,
            #[serde(default)]
            properties: BTreeMap<String, String>,
            #[serde(default)]
            default: bool,
        }

        let raw_blocks = std::fs::read(blocks_path)?;
        let blocks: HashMap<String, RawBlock> = serde_json::from_slice(&raw_blocks)?;
        drop(raw_blocks);
        let mut states: Vec<Option<Arc<BlockState>>> = Vec::with_capacity(30_000);
        let mut defaults = NameMap::with_capacity_and_hasher(blocks.len(), Default::default());
        for (name, block) in blocks {
            for state in block.states {
                let id = state.id;
                let entry = Arc::new(BlockState {
                    name: name.clone(),
                    properties: state.properties,
                });
                if states.len() <= id as usize {
                    states.resize(id as usize + 1, None);
                }
                if states[id as usize].replace(entry).is_some() {
                    return Err(RegistryError::Invalid("duplicate state"));
                }
                if state.default {
                    defaults.insert(name.clone(), id);
                }
            }
        }
        states.shrink_to_fit();
        defaults.shrink_to_fit();
        Ok(Self {
            states,
            lookup: OnceLock::new(),
            defaults,
        })
    }

    fn lookup_table(&self) -> &LookupByName {
        self.lookup.get_or_init(|| {
            let mut map: LookupByName =
                NameMap::with_capacity_and_hasher(self.defaults.len(), Default::default());
            for (id, entry) in self.states.iter().enumerate() {
                if let Some(state) = entry {
                    // `BTreeMap` iterates in sorted key order, so `pairs` is pre-sorted by key.
                    let pairs: Box<[(String, String)]> = state
                        .properties
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect();
                    map.entry(state.name.clone())
                        .or_default()
                        .push((pairs, id as u32));
                }
            }
            for list in map.values_mut() {
                list.shrink_to_fit();
            }
            map.shrink_to_fit();
            map
        })
    }
}

#[derive(Debug)]
struct RuntimeRegistryInner {
    blocks_path: PathBuf,
    blocks: OnceLock<BlockTables>,
    biomes: Vec<String>,
    biome_ids: NameMap<u32>,
    entities: NameMap<u32>,
    entity_names: HashMap<u32, String>,
}

impl RuntimeRegistryInner {
    fn block_tables(&self) -> &BlockTables {
        self.blocks.get_or_init(|| {
            BlockTables::load(&self.blocks_path).expect("validated reports/blocks.json must load")
        })
    }
}

/// Shared, cheaply cloneable (`Arc`-backed) runtime block/biome/entity registry.
#[derive(Debug, Clone)]
pub struct RuntimeRegistry(Arc<RuntimeRegistryInner>);
impl RuntimeRegistry {
    pub fn load(base: impl AsRef<Path>) -> Result<Self, RegistryError> {
        #[derive(serde::Deserialize)]
        struct RawRegistries {
            #[serde(rename = "minecraft:block_entity_type")]
            block_entity_type: RawRegistrySection,
        }
        #[derive(serde::Deserialize)]
        struct RawRegistrySection {
            entries: HashMap<String, RawRegistryEntry>,
        }
        #[derive(serde::Deserialize)]
        struct RawRegistryEntry {
            protocol_id: u32,
        }

        let base = base.as_ref();
        let blocks_path = base.join("reports/blocks.json");
        // Validate path existence up front while deferring the ~13 MiB JSON parse and ~30k
        // BlockState allocations until the first chunk/block-state lookup.
        std::fs::metadata(&blocks_path)?;
        let mut biomes: Vec<String> =
            std::fs::read_dir(base.join("data/minecraft/worldgen/biome"))?
                .map(|e| {
                    let e = e?;
                    Ok(format!(
                        "minecraft:{}",
                        e.path()
                            .file_stem()
                            .ok_or(RegistryError::Invalid("biome filename"))?
                            .to_string_lossy()
                    ))
                })
                .collect::<Result<_, RegistryError>>()?;
        biomes.sort();
        let biome_ids = biomes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.clone(), i as u32))
            .collect();
        let raw_registries = std::fs::read(base.join("reports/registries.json"))?;
        let registries: RawRegistries = serde_json::from_slice(&raw_registries)?;
        drop(raw_registries);
        let mut entities = NameMap::with_capacity_and_hasher(
            registries.block_entity_type.entries.len(),
            Default::default(),
        );
        let mut entity_names = HashMap::with_capacity(registries.block_entity_type.entries.len());
        for (name, entry) in registries.block_entity_type.entries {
            entity_names.insert(entry.protocol_id, name.clone());
            entities.insert(name, entry.protocol_id);
        }
        Ok(Self(Arc::new(RuntimeRegistryInner {
            blocks_path,
            blocks: OnceLock::new(),
            biomes,
            biome_ids,
            entities,
            entity_names,
        })))
    }
}
impl BlockStateRegistry for RuntimeRegistry {
    fn block_id(&self, name: &str, properties: &BTreeMap<String, String>) -> Option<u32> {
        let tables = self.0.block_tables();
        if properties.is_empty() {
            return tables.defaults.get(name).copied();
        }
        let candidates = tables.lookup_table().get(name)?;
        candidates.iter().find_map(|(pairs, id)| {
            (pairs.len() == properties.len()
                && pairs
                    .iter()
                    .zip(properties.iter())
                    .all(|((ek, ev), (k, v))| ek == k && ev == v))
            .then_some(*id)
        })
    }
    fn block_id_slices(&self, name: &str, properties: &[(&str, &str)]) -> Option<u32> {
        let tables = self.0.block_tables();
        if properties.is_empty() {
            return tables.defaults.get(name).copied();
        }
        let candidates = tables.lookup_table().get(name)?;
        candidates.iter().find_map(|(pairs, id)| {
            if pairs.len() != properties.len() {
                return None;
            }
            // Fast path: properties in `pairs` are sorted by key; check linear match first,
            // falling back to order-independent membership when input isn't sorted.
            let matched = pairs
                .iter()
                .zip(properties.iter())
                .all(|((ek, ev), &(k, v))| ek == k && ev == v)
                || properties
                    .iter()
                    .all(|&(k, v)| pairs.iter().any(|(ek, ev)| ek == k && ev == v));
            matched.then_some(*id)
        })
    }
    fn block_state(&self, id: u32) -> Option<&BlockState> {
        self.0.block_tables().states.get(id as usize)?.as_deref()
    }
    fn biome_id(&self, name: &str) -> Option<u32> {
        self.0.biome_ids.get(name).copied()
    }
    fn biome_name(&self, id: u32) -> Option<&str> {
        self.0.biomes.get(id as usize).map(String::as_str)
    }
    fn entity_id(&self, name: &str) -> Option<u32> {
        self.0.entities.get(name).copied()
    }
    fn entity_name(&self, id: u32) -> Option<&str> {
        self.0.entity_names.get(&id).map(String::as_str)
    }
    fn block_bits(&self) -> u8 {
        let len = self
            .0
            .blocks
            .get()
            .map_or(ferrite_data::block_props::STATE_COUNT, |t| t.states.len());
        ((usize::BITS - len.saturating_sub(1).leading_zeros()) as u8).max(9)
    }
    fn biome_bits(&self) -> u8 {
        ((usize::BITS - self.0.biomes.len().saturating_sub(1).leading_zeros()) as u8).max(4)
    }
}
impl RuntimeRegistry {
    #[inline]
    fn has_block_state(&self, id: u16) -> bool {
        if usize::from(id) >= ferrite_data::block_props::STATE_COUNT {
            return false;
        }
        match self.0.blocks.get() {
            Some(tables) => tables
                .states
                .get(usize::from(id))
                .is_some_and(Option::is_some),
            None => true,
        }
    }
}
/// Vanilla state properties, indexed by the global state ID.
impl BlockInfo for RuntimeRegistry {
    fn randomly_ticking(&self, id: u32) -> bool {
        u16::try_from(id)
            .ok()
            .filter(|&id| self.has_block_state(id))
            .is_some_and(|id| ferrite_data::block_props::get(id).randomly_ticking)
    }
    fn fluid_randomly_ticking(&self, id: u32) -> bool {
        // The 26.3 server jar overrides Fluid.isRandomlyTicking only in LavaFluid.
        use ferrite_data::block_props::FluidKind;
        u16::try_from(id)
            .ok()
            .filter(|&id| self.has_block_state(id))
            .is_some_and(|id| {
                matches!(
                    ferrite_data::block_props::get(id).fluid,
                    Some((FluidKind::Lava | FluidKind::FlowingLava, _, _))
                )
            })
    }
    fn flags(&self, id: u32) -> BlockFlags {
        let Ok(id) = u16::try_from(id) else {
            return BlockFlags::default();
        };
        if !self.has_block_state(id) {
            return BlockFlags::default();
        }
        let props = ferrite_data::block_props::get(id);
        BlockFlags {
            air: props.is_air,
            fluid: props.fluid.is_some(),
            motion_blocking: props.heightmaps & ferrite_data::block_props::OCEAN_FLOOR != 0,
            leaves: props.heightmaps & ferrite_data::block_props::MOTION_BLOCKING != 0
                && props.heightmaps & ferrite_data::block_props::MOTION_BLOCKING_NO_LEAVES == 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_vanilla_heightmap_predicate_is_representable() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = RuntimeRegistry::load(path).unwrap();
        for id in 0..ferrite_data::block_props::STATE_COUNT as u32 {
            let p = ferrite_data::block_props::get(id as u16);
            let f = registry.flags(id);
            let mask = u8::from(!f.air)
                | (u8::from(f.motion_blocking) << 1)
                | (u8::from(f.motion_blocking || f.fluid) << 2)
                | (u8::from((f.motion_blocking || f.fluid) && !f.leaves) << 3);
            assert_eq!(mask, p.heightmaps, "state {id}");
            assert_eq!(f.fluid, p.fluid.is_some(), "state {id}");
        }
    }
    #[test]
    fn name_hasher_separates_close_names() {
        use std::hash::{BuildHasher, BuildHasherDefault};
        let build = BuildHasherDefault::<NameHasher>::default();
        let names = [
            "",
            "a",
            "ab",
            "ab\0",
            "abcdefgh",
            "abcdefgh\0",
            "abcdefghi",
            "minecraft:stone",
            "minecraft:stone_",
            "minecraft:stones",
            "minecraft:dirt",
            "minecraft:grass_block",
            "minecraft:deepslate",
            "minecraft:deepslate_coal_ore",
        ];
        let mut seen = std::collections::HashSet::new();
        for name in names {
            assert!(
                seen.insert(build.hash_one(name)),
                "hash collision for {name:?}"
            );
        }
        let mut map: NameMap<usize> = NameMap::default();
        for (i, name) in names.iter().enumerate() {
            map.insert((*name).to_owned(), i);
        }
        for (i, name) in names.iter().enumerate() {
            assert_eq!(map.get(*name), Some(&i));
        }
        assert_eq!(map.get("minecraft:missing"), None);
    }

    /// Every vanilla state, default block and biome resolves back to itself through the
    /// name-hashed lookup tables.
    #[test]
    fn name_lookups_round_trip_every_vanilla_state_and_biome() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        if !path.exists() {
            eprintln!("SKIP: {} absent", path.display());
            return;
        }
        let registry = RuntimeRegistry::load(path).unwrap();
        let mut states = 0usize;
        for id in 0..ferrite_data::block_props::STATE_COUNT as u32 {
            let Some(state) = registry.block_state(id) else {
                continue;
            };
            assert_eq!(
                registry.block_id(&state.name, &state.properties),
                Some(id),
                "{}",
                state.name
            );
            let pairs: Vec<(&str, &str)> = state
                .properties
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            assert_eq!(registry.block_id_slices(&state.name, &pairs), Some(id));
            states += 1;
        }
        assert!(states > 1000);
        assert!(
            registry
                .block_id("minecraft:air", &BTreeMap::new())
                .is_some()
        );
        assert_eq!(
            registry.block_id("minecraft:not_a_block", &BTreeMap::new()),
            None
        );
        let mut biome = 0;
        while let Some(name) = registry.biome_name(biome) {
            assert_eq!(registry.biome_id(name), Some(biome));
            biome += 1;
        }
        assert!(biome > 10);
        assert!(registry.entity_id("minecraft:chest").is_some());
    }
}
