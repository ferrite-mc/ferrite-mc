//! Seam for producing chunks that do not exist on disk yet.
//!
//! The server only knows this trait. The world generator itself is not part of this repository:
//! it is meant to be supplied by a separate component (planned: the official vanilla generator
//! running in the embedded JVM, from the server jar the user downloads). Without one, missing
//! chunks come from the built-in flat test world.
use ferrite_world::{Chunk, LightData};

/// Blocks a placement changed: world position and block state id.
pub type PlacedBlocks = Vec<([i32; 3], u16)>;

/// What a placement changed: the blocks, and the block entities (chest contents, signs, ...)
/// that came with them, keyed by world position.
#[derive(Debug, Default, Clone)]
pub struct Placed {
    pub blocks: PlacedBlocks,
    pub entities: Vec<([i32; 3], ferrite_nbt::Compound)>,
}

impl std::ops::Deref for Placed {
    type Target = PlacedBlocks;
    fn deref(&self) -> &PlacedBlocks {
        &self.blocks
    }
}

/// A generated column plus the light data the wire encoder needs.
pub struct Generated {
    pub chunk: Chunk,
    pub light: LightData,
}

/// Snapshot of Ferrite's live blocks around a growing sapling, so the worldgen host evaluates
/// the configured feature against Ferrite's terrain and obstructions instead of stale host chunks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeContext {
    /// Minimum inclusive world coordinate `[x, y, z]` of the sampled box.
    pub min: [i32; 3],
    /// Dimensions `[dx, dy, dz]` of the box; `blocks` is indexed `(y * size[2] + z) * size[0] + x`.
    pub size: [usize; 3],
    /// Block state ids in the box, with the growing sapling cell(s) cleared to air/water.
    pub blocks: Vec<u32>,
}

/// Generates columns, spawn heights and biome lookups for newly requested chunks.
///
/// Implementations run on blocking threads, never on a region tick.
/// A structure start: its registry id and inclusive bounds `[minX, minY, minZ, maxX, maxY, maxZ]`.
pub type StructureStart = (String, [i32; 6]);

/// Search radius, in blocks, of `/locate structure` and eyes of ender.
pub(super) const STRUCTURE_SEARCH_BLOCKS: i32 = 6_400;

pub trait ChunkGenerator: Send + Sync {
    /// Generates the full column at chunk coordinates `(x, z)` for `dimension`.
    fn generate(&self, dimension: super::Dimension, x: i32, z: i32) -> anyhow::Result<Generated>;

    /// The entities (saved NBT with `Pos`) that structure templates place in chunk `(x, z)`, once,
    /// after the chunk was generated. Generators without structures answer none.
    fn take_structure_entities(
        &self,
        _dimension: super::Dimension,
        _x: i32,
        _z: i32,
    ) -> Vec<ferrite_nbt::Compound> {
        Vec::new()
    }

    /// The first free block above `dimension`'s generated surface at block `(x, z)`.
    fn spawn_height(&self, dimension: super::Dimension, x: i32, z: i32) -> anyhow::Result<i32>;

    /// The nearest block position whose biome is `target` (`id` or `#tag`), within `radius` blocks.
    fn locate_biome(
        &self,
        dimension: super::Dimension,
        target: &str,
        x: i32,
        z: i32,
        radius: i32,
    ) -> anyhow::Result<Option<(i32, i32, i32)>>;

    /// The biome id at a block position.
    fn biome_at(
        &self,
        _dimension: super::Dimension,
        _x: i32,
        _y: i32,
        _z: i32,
    ) -> anyhow::Result<String> {
        anyhow::bail!("this generator has no biome source")
    }

    /// The worldgen host's `data/minecraft` directory, when it can run data-driven features
    /// (bone-meal flowers and their biome feature lists).
    fn worldgen_data(&self) -> Option<std::path::PathBuf> {
        None
    }

    /// The nearest structure of `target` (`id` or `#tag`) around block `(x, z)`, within
    /// `radius` blocks.
    fn locate_structure(
        &self,
        _dimension: super::Dimension,
        _target: &str,
        _x: i32,
        _z: i32,
        _radius: i32,
    ) -> anyhow::Result<Option<(i32, i32, i32)>> {
        anyhow::bail!("this generator has no structures")
    }

    /// Runs the vanilla `/place feature|jigsaw|structure` described by `argument`
    /// (`kind;...;x;y;z`) and returns the blocks it changed as `(position, state id)`.
    fn place(&self, _dimension: super::Dimension, _argument: &str) -> anyhow::Result<Placed> {
        anyhow::bail!("this generator cannot place features or structures")
    }

    /// Places a tree configured feature for a growing sapling at `pos`, optionally using `context`
    /// as the local block environment. Defaults to `place` with `feature;<id>;x;y;z`.
    fn place_tree(
        &self,
        dimension: super::Dimension,
        feature: &str,
        pos: [i32; 3],
        _context: Option<&TreeContext>,
    ) -> anyhow::Result<Placed> {
        self.place(
            dimension,
            &format!("feature;{feature};{};{};{}", pos[0], pos[1], pos[2]),
        )
    }

    /// The nearest point of interest of type `target` (`id` or `#tag`) within `radius` blocks.
    fn locate_poi(
        &self,
        _dimension: super::Dimension,
        _target: &str,
        _x: i32,
        _y: i32,
        _z: i32,
        _radius: i32,
    ) -> anyhow::Result<Option<(i32, i32, i32)>> {
        anyhow::bail!("this generator has no points of interest")
    }

    /// The structures that start in a chunk: `(id, [minX, minY, minZ, maxX, maxY, maxZ])`.
    fn structure_starts(
        &self,
        _dimension: super::Dimension,
        _chunk_x: i32,
        _chunk_z: i32,
    ) -> anyhow::Result<Vec<StructureStart>> {
        anyhow::bail!("this generator has no structures")
    }

    /// The pieces of structure `id` that start in a chunk, as inclusive bounds
    /// `[minX, minY, minZ, maxX, maxY, maxZ]`.
    fn structure_pieces(
        &self,
        _dimension: super::Dimension,
        _id: &str,
        _chunk_x: i32,
        _chunk_z: i32,
    ) -> anyhow::Result<Vec<[i32; 6]>> {
        anyhow::bail!("this generator has no structure pieces")
    }

    /// Whether a piece of structure `id` covers the block.
    fn structure_at(
        &self,
        _dimension: super::Dimension,
        _id: &str,
        _x: i32,
        _y: i32,
        _z: i32,
    ) -> anyhow::Result<bool> {
        anyhow::bail!("this generator has no structures")
    }
}
