use super::fx::{FxMap, FxSet};
use super::{Dimension, generator::ChunkGenerator};
use ferrite_command::gamerule::GameRules;
use ferrite_nbt::{List, Tag, binary};
use ferrite_world::{
    BlobCompression, BlockStateRegistry, Chunk, FworldColdStore, LightData, LightSection,
    RegionCompression, RegionFile, RuntimeRegistry, chunk_and_light_from_nbt_bytes,
    encode_chunk_packet_into,
};
use std::path::Path;

#[cfg(test)]
use ferrite_world::encode_chunk_packet;

#[cfg(test)]
pub fn read_chunk(
    world: &Path,
    registry: &RuntimeRegistry,
    x: i32,
    z: i32,
) -> anyhow::Result<Option<Vec<u8>>> {
    Ok(read_column(world, registry, Dimension::Overworld, x, z)?
        .map(|(chunk, light)| encode_chunk_packet(x, z, &chunk, &light))
        .transpose()?)
}
fn read_column(
    world: &Path,
    registry: &RuntimeRegistry,
    dimension: Dimension,
    x: i32,
    z: i32,
) -> anyhow::Result<Option<(Chunk, LightData)>> {
    let rx = x.div_euclid(32);
    let rz = z.div_euclid(32);
    let dir = world.join(dimension.region_dir());
    if !dir.exists() {
        return Ok(None);
    }
    let region = RegionFile::open(dir.join(format!("r.{rx}.{rz}.mca")), rx, rz)?;
    let Some(data) = region.read_chunk(x, z)? else {
        return Ok(None);
    };
    column_from_nbt_bytes(&data, dimension, registry).map(Some)
}

/// One ready or failed chunk frame returned by [`ChunkSource::get_frames_batch`].
pub type BatchFrameEntry = (usize, i32, i32, Result<Arc<SharedFrame>, String>);

/// Builds a column and its stored light from raw uncompressed Anvil chunk NBT bytes via the
/// zero-copy NBT reader.
pub(super) fn column_from_nbt_bytes(
    bytes: &[u8],
    dimension: Dimension,
    registry: &RuntimeRegistry,
) -> anyhow::Result<(Chunk, LightData)> {
    let (chunk, light) = chunk_and_light_from_nbt_bytes(
        bytes,
        dimension.min_y(),
        dimension.height() as u32,
        dimension.light_sections(),
        registry,
    )?;
    Ok((chunk, light))
}

use ferrite_net::game::{SharedFrame, shared_frame_arc};
use ferrite_protocol::{Encode, FrameEncoder, Packet, VarInt, packets::play::ChunkData};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock, RwLock,
        atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicUsize, Ordering},
    },
};

const CACHE_SHARDS: usize = 32;
const CACHE_LIMIT: usize = 4096;
const SHARD_CACHE_LIMIT: usize = CACHE_LIMIT / CACHE_SHARDS;
/// Region files written concurrently by [`AnvilChunkSource::flush_all`].
const FLUSH_PARALLELISM: usize = 8;
/// Entries dropped by one eviction pass once a cache shard is full.
const EVICT_BATCH: usize = (CACHE_LIMIT / 8) / CACHE_SHARDS;
const PENDING_LIMIT: usize = 1200;
/// Emit the cache hit rate to the debug log every this many lookups.
const CACHE_LOG_INTERVAL: u64 = 4096;

#[inline]
fn shard_index(x: i32, z: i32) -> usize {
    (x.wrapping_mul(31) ^ z) as usize & (CACHE_SHARDS - 1)
}

fn spawn_chunk_gen(job: impl FnOnce() + Send + 'static) {
    type ChunkGenJob = Box<dyn FnOnce() + Send>;
    static CHUNK_GEN_POOL: OnceLock<crossbeam::channel::Sender<ChunkGenJob>> = OnceLock::new();
    let tx = CHUNK_GEN_POOL.get_or_init(|| {
        let (tx, rx) = crossbeam::channel::unbounded::<ChunkGenJob>();
        let workers = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2)
            .clamp(2, 16);
        for i in 0..workers {
            let rx = rx.clone();
            let _ = std::thread::Builder::new()
                .name(format!("ferrite-chunk-gen-{i}"))
                .spawn(move || {
                    while let Ok(task) = rx.recv() {
                        task();
                    }
                });
        }
        tx
    });
    let _ = tx.send(Box::new(job));
}

/// Counters backing [`CacheStats`]. They are atomic so a lookup only bumps a
/// counter and the background encode task can count its own work.
#[derive(Default)]
struct Stats {
    lookups: AtomicU64,
    hits: AtomicU64,
    encodes: AtomicU64,
    invalidations: AtomicU64,
}

/// How the encoded chunk packet cache is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheStats {
    /// `get`/`prefetch` calls.
    pub lookups: u64,
    /// Lookups answered with an already encoded packet.
    pub hits: u64,
    /// `level_chunk_with_light` packets built.
    pub encodes: u64,
    /// Cached packets dropped because the chunk changed.
    pub invalidations: u64,
}

impl CacheStats {
    /// Share of lookups served from cache, `0.0..=1.0`.
    pub fn hit_rate(&self) -> f64 {
        if self.lookups == 0 {
            0.0
        } else {
            self.hits as f64 / self.lookups as f64
        }
    }
}

enum Entry {
    Pending { version: u64, biome: i32 },
    Ready(Result<Box<Column>, String>, AtomicU64),
}
struct Column {
    chunk: Arc<Chunk>,
    light: LightData,
    /// Pre-compressed wire frame for this chunk (`frame.raw` is the raw packet body+id).
    /// Shared across all recipients without copying per player.
    frame: Arc<SharedFrame>,
    /// Biome passed when this entry was built (relevant only in flat test worlds).
    biome: i32,
    /// This column was generated (or read from a flat source) rather than read back from an
    /// Anvil file. A disk-backed source writes it on chunk unload or server shutdown even when
    /// no block changed, matching vanilla, which saves every generated chunk.
    generated: bool,
}
struct CacheShard {
    entries: FxMap<(i32, i32), Entry>,
    dirty: FxMap<(i32, i32), Dirty>,
    /// Chunks queued for batched relight when `lighting_pool` is active.
    pending_relight: FxSet<(i32, i32)>,
    /// Counts every block or block-entity write to a chunk of this shard (see
    /// [`AnvilChunkSource::mutation_epoch`]).
    mutations: u64,
}
impl CacheShard {
    fn new() -> Self {
        Self {
            entries: FxMap::default(),
            dirty: FxMap::default(),
            pending_relight: FxSet::default(),
            mutations: 0,
        }
    }
    /// The loaded column of chunk `(x, z)` in O(1) time.
    fn ready_column(&self, x: i32, z: i32) -> Option<&Column> {
        match self.entries.get(&(x, z)) {
            Some(Entry::Ready(Ok(column), _)) => Some(column),
            _ => None,
        }
    }
}
struct Dirty {
    chunk: Arc<ferrite_world::Chunk>,
    light: LightData,
    frame: Option<Arc<SharedFrame>>,
    version: u64,
}

/// What a cache lookup found.
enum Lookup {
    Ready(Arc<SharedFrame>),
    Failed(String),
    Loading,
}

/// Block and light contents of one chunk, captured under the cache lock so a command snapshot
/// cannot observe half of a concurrent edit.
pub struct ChunkContent {
    pub min_y: i32,
    pub max_y: i32,
    /// Block states ordered `y`, then `z`, then `x`.
    pub blocks: Vec<u16>,
    pub sky_light: Vec<u8>,
    pub block_light: Vec<u8>,
}

struct FworldStore {
    blob_path: PathBuf,
    compression: BlobCompression,
    // [PATCH NOTE] RwLock allows concurrent region threads to read cold chunks in parallel.
    world: RwLock<FworldColdStore>,
    dirty: AtomicBool,
    has_chunks: AtomicBool,
}

/// A cache shard on its own cache line. `parking_lot::RwLock` keeps the uncontended read path a
/// single atomic op (no `Result`/poison bookkeeping) and its fair writer handoff avoids the
/// writer starvation `std::sync::RwLock` shows when many region threads read the same shard.
#[repr(align(64))]
struct AlignedShard(parking_lot::RwLock<CacheShard>);

impl std::ops::Deref for AlignedShard {
    type Target = parking_lot::RwLock<CacheShard>;
    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

pub struct AnvilChunkSource {
    path: Option<PathBuf>,
    registry: Arc<RuntimeRegistry>,
    shards: [AlignedShard; CACHE_SHARDS],
    clock: AtomicU64,
    pending: AtomicUsize,
    biome_hint: AtomicI32,
    stats: Stats,
    flush_lock: tokio::sync::Mutex<()>,
    pending_done: tokio::sync::Notify,
    flat: Mutex<FxMap<i32, (Chunk, LightData)>>,
    /// Vanilla generation for chunks missing from disk; `None` is the flat test world.
    terrain: Option<Arc<dyn ChunkGenerator>>,
    /// Which dimension this source reads, writes and generates.
    dimension: Dimension,
    /// Compression format used when flushing Anvil region chunks.
    region_compression: RegionCompression,
    /// Optional Ferrite single-blob (`.fworld`) RAM backend, flushed atomically when dirty.
    fworld: Option<Arc<FworldStore>>,
    /// Opt-in parallel `ferrite-light` pool toggle (default off).
    lighting_pool: AtomicBool,
    /// Guards overlapping background batch relight tasks.
    relight_in_flight: AtomicBool,
    /// Shared per-dimension `LightPool` instance keyed by worker count.
    light_pool: Mutex<Option<(usize, Arc<ferrite_light::LightPool>)>>,
    /// Shared wire frame encoder used to pre-compress cached chunk packets once per chunk.
    shared_encoder: RwLock<Arc<FrameEncoder>>,
    /// Set once for a runtime world, so code holding only the source resolves the right world.
    runtime_id: std::sync::OnceLock<uuid::Uuid>,
    /// Chunks whose chunk-generation animal spawn already ran (`claim_generation_spawn`).
    gen_spawned: Mutex<FxSet<(i32, i32)>>,
}
impl AnvilChunkSource {
    #[inline]
    /// A counter that grows whenever a block or block entity in the cache shard holding chunk
    /// `(cx, cz)` is written. Equal values at two moments prove nothing in those chunks changed
    /// in between, which lets idle hoppers skip their container scans.
    pub fn mutation_epoch(&self, cx: i32, cz: i32) -> u64 {
        self.shard(cx, cz).read().mutations
    }
    fn shard(&self, x: i32, z: i32) -> &parking_lot::RwLock<CacheShard> {
        &self.shards[shard_index(x, z)].0
    }
    pub fn new(path: PathBuf, registry: RuntimeRegistry) -> Arc<Self> {
        Self::new_with_terrain(path, registry, None)
    }
    pub fn new_with_terrain(
        path: PathBuf,
        registry: RuntimeRegistry,
        terrain: Option<Arc<dyn ChunkGenerator>>,
    ) -> Arc<Self> {
        Self::with_dimension(path, Arc::new(registry), terrain, Dimension::Overworld)
    }
    /// A disk-backed source for one dimension. `path` is the world root; the dimension's
    /// vanilla storage tree (`DIM-1`, `DIM1`, ...) is appended.
    pub fn with_dimension(
        path: PathBuf,
        registry: Arc<RuntimeRegistry>,
        terrain: Option<Arc<dyn ChunkGenerator>>,
        dimension: Dimension,
    ) -> Arc<Self> {
        Self::with_dimension_and_compression(
            path,
            registry,
            terrain,
            dimension,
            RegionCompression::Zlib,
        )
    }

    pub fn with_dimension_and_compression(
        path: PathBuf,
        registry: Arc<RuntimeRegistry>,
        terrain: Option<Arc<dyn ChunkGenerator>>,
        dimension: Dimension,
        region_compression: RegionCompression,
    ) -> Arc<Self> {
        Arc::new(Self {
            path: Some(path),
            registry,
            shards: std::array::from_fn(|_| {
                AlignedShard(parking_lot::RwLock::new(CacheShard::new()))
            }),
            clock: AtomicU64::new(0),
            pending: AtomicUsize::new(0),
            biome_hint: AtomicI32::new(0),
            stats: Stats::default(),
            flush_lock: tokio::sync::Mutex::new(()),
            pending_done: tokio::sync::Notify::new(),
            flat: Mutex::new(FxMap::default()),
            terrain,
            dimension,
            region_compression,
            fworld: None,
            lighting_pool: AtomicBool::new(false),
            relight_in_flight: AtomicBool::new(false),
            light_pool: Mutex::new(None),
            shared_encoder: RwLock::new(Arc::new(FrameEncoder::new_compressed(Some(256), 6, true))),
            runtime_id: Default::default(),
            gen_spawned: Mutex::new(FxSet::default()),
        })
    }

    /// A `.fworld` single-blob world source loaded wholly into RAM and persisted atomically.
    pub fn with_fworld(
        blob_path: PathBuf,
        registry: Arc<RuntimeRegistry>,
        terrain: Option<Arc<dyn ChunkGenerator>>,
        dimension: Dimension,
        compression: BlobCompression,
        spawn: [i32; 3],
    ) -> anyhow::Result<Arc<Self>> {
        let existed = blob_path.exists();
        let world = if existed {
            FworldColdStore::read_file(&blob_path, compression)?
        } else {
            FworldColdStore::new(spawn, compression)
        };
        let has_chunks = !world.chunks.is_empty();
        Ok(Arc::new(Self {
            path: None,
            registry,
            shards: std::array::from_fn(|_| {
                AlignedShard(parking_lot::RwLock::new(CacheShard::new()))
            }),
            clock: AtomicU64::new(0),
            pending: AtomicUsize::new(0),
            biome_hint: AtomicI32::new(0),
            stats: Stats::default(),
            flush_lock: tokio::sync::Mutex::new(()),
            pending_done: tokio::sync::Notify::new(),
            flat: Mutex::new(FxMap::default()),
            terrain,
            dimension,
            region_compression: RegionCompression::Lz4,
            fworld: Some(Arc::new(FworldStore {
                blob_path,
                compression,
                world: RwLock::new(world),
                dirty: AtomicBool::new(!existed),
                has_chunks: AtomicBool::new(has_chunks),
            })),
            lighting_pool: AtomicBool::new(false),
            relight_in_flight: AtomicBool::new(false),
            light_pool: Mutex::new(None),
            shared_encoder: RwLock::new(Arc::new(FrameEncoder::new_compressed(Some(256), 6, true))),
            runtime_id: Default::default(),
            gen_spawned: Mutex::new(FxSet::default()),
        }))
    }
    pub fn new_memory() -> Arc<Self> {
        Self::new_memory_with_terrain(None)
    }
    pub fn new_memory_with_terrain(terrain: Option<Arc<dyn ChunkGenerator>>) -> Arc<Self> {
        Self::new_memory_dimension(terrain, Dimension::Overworld)
    }
    /// An in-memory source for one dimension, used by tests and by worlds without a
    /// directory.
    pub fn new_memory_dimension(
        terrain: Option<Arc<dyn ChunkGenerator>>,
        dimension: Dimension,
    ) -> Arc<Self> {
        static REGISTRY: OnceLock<Arc<RuntimeRegistry>> = OnceLock::new();
        let registry = REGISTRY
            .get_or_init(|| {
                Arc::new(
                    RuntimeRegistry::load(ferrite_protocol::vanilla_generated_dir(Some(
                        std::path::Path::new(env!("CARGO_MANIFEST_DIR")),
                    )))
                    .expect("loading vanilla registry"),
                )
            })
            .clone();
        Arc::new(Self {
            path: None,
            registry,
            shards: std::array::from_fn(|_| {
                AlignedShard(parking_lot::RwLock::new(CacheShard::new()))
            }),
            clock: AtomicU64::new(0),
            pending: AtomicUsize::new(0),
            biome_hint: AtomicI32::new(0),
            stats: Stats::default(),
            flush_lock: tokio::sync::Mutex::new(()),
            pending_done: tokio::sync::Notify::new(),
            flat: Mutex::new(FxMap::default()),
            terrain,
            dimension,
            region_compression: RegionCompression::Zlib,
            fworld: None,
            lighting_pool: AtomicBool::new(false),
            relight_in_flight: AtomicBool::new(false),
            light_pool: Mutex::new(None),
            shared_encoder: RwLock::new(Arc::new(FrameEncoder::new_compressed(Some(256), 6, true))),
            runtime_id: Default::default(),
            gen_spawned: Mutex::new(FxSet::default()),
        })
    }
    pub fn dimension(&self) -> Dimension {
        self.dimension
    }
    pub fn region_compression(&self) -> RegionCompression {
        self.region_compression
    }
    pub fn fworld_blob_and_compression(&self) -> Option<(&std::path::Path, BlobCompression)> {
        self.fworld
            .as_ref()
            .map(|store| (store.blob_path.as_path(), store.compression))
    }
    pub fn fworld_dimension_path(base: &std::path::Path, dimension: Dimension) -> PathBuf {
        let suffix = match dimension {
            Dimension::Overworld => return base.to_path_buf(),
            Dimension::Nether => "nether",
            Dimension::End => "end",
        };
        let raw = base.to_string_lossy();
        if let Some(stem) = raw.strip_suffix(".fworld") {
            PathBuf::from(format!("{stem}.{suffix}.fworld"))
        } else {
            PathBuf::from(format!("{raw}.{suffix}.fworld"))
        }
    }
    /// Copy every block and light value of a resident chunk. The lock is held for the whole
    /// copy, so the result is one coherent state rather than a mix of before and after edits.
    pub fn chunk_content(&self, cx: i32, cz: i32) -> Option<ChunkContent> {
        let shard = self.shard(cx, cz).read();
        let (chunk, light) = if let Some(dirty) = shard.dirty.get(&(cx, cz)) {
            (&dirty.chunk, &dirty.light)
        } else {
            let column = shard.ready_column(cx, cz)?;
            (&column.chunk, &column.light)
        };
        let min_y = self.dimension.min_y();
        let max_y = min_y + self.dimension.height();
        let mut blocks = Vec::with_capacity((self.dimension.height() * 256) as usize);
        let mut highest = [min_y; 256];
        for y in min_y..max_y {
            for z in 0..16 {
                for x in 0..16 {
                    let state = u16::try_from(chunk.block(x, y, z)?).ok()?;
                    if !ferrite_data::block_props::get(state).is_air {
                        highest[z as usize * 16 + x as usize] = y;
                    }
                    blocks.push(state);
                }
            }
        }
        let mut sky_light = Vec::with_capacity(blocks.len());
        let mut block_light = Vec::with_capacity(blocks.len());
        for y in min_y..max_y {
            let section = usize::try_from(y.div_euclid(16) - min_y.div_euclid(16)).ok()?;
            for z in 0..16 {
                for x in 0..16 {
                    let index = (y.rem_euclid(16) as usize * 256) + (z as usize * 16) + x as usize;
                    let sky = match light.sky.get(section) {
                        Some(LightSection::Data(data)) => {
                            (data[index / 2] >> ((index % 2) * 4)) & 15
                        }
                        // A chunk without stored sky light falls back to an open-sky scan:
                        // everything above the highest non-air block sees the sky.
                        _ => u8::from(y > highest[z as usize * 16 + x as usize]) * 15,
                    };
                    let block = match light.block.get(section) {
                        Some(LightSection::Data(data)) => {
                            (data[index / 2] >> ((index % 2) * 4)) & 15
                        }
                        _ => 0,
                    };
                    sky_light.push(sky);
                    block_light.push(block);
                }
            }
        }
        Some(ChunkContent {
            min_y,
            max_y,
            blocks,
            sky_light,
            block_light,
        })
    }
    /// The independently ticking world this source belongs to.
    pub fn world_id(&self) -> super::WorldId {
        self.runtime_id
            .get()
            .map_or(super::WorldId::Vanilla(self.dimension), |id| {
                super::WorldId::Runtime(*id)
            })
    }
    pub(super) fn bind_runtime_world(&self, id: uuid::Uuid) {
        let _ = self.runtime_id.set(id);
    }
    pub(super) fn registry(&self) -> Arc<RuntimeRegistry> {
        Arc::clone(&self.registry)
    }
    pub(super) fn terrain(&self) -> Option<Arc<dyn ChunkGenerator>> {
        self.terrain.clone()
    }
    /// Whether missing chunks use the flat test world instead of vanilla terrain.
    pub fn is_flat(&self) -> bool {
        self.terrain.is_none()
    }
    /// The world directory this source reads and writes, when it is backed by disk.
    pub fn path(&self) -> Option<&std::path::Path> {
        self.path.as_deref()
    }
    /// Where a `.fworld` world keeps what the blob does not hold (entity sidecars, `level.dat`
    /// time/weather/difficulty): `<stem>-data` next to the blob (`world.fworld` ->
    /// `world-data/`), so it never collides with an Anvil `world/` tree. `None` for other
    /// storage.
    pub fn fworld_sidecar(&self) -> Option<PathBuf> {
        let store = self.fworld.as_ref()?;
        let stem = store.blob_path.file_stem()?.to_os_string();
        let mut name = stem;
        name.push("-data");
        Some(store.blob_path.with_file_name(name))
    }
    /// The world directory for the `data/minecraft` files and `level.dat`: the Anvil world, or
    /// the sidecar of a `.fworld` world. The nether and end blobs (`world.end.fworld`) share
    /// the overworld's sidecar, as their entities already do.
    fn data_root(&self) -> Option<PathBuf> {
        if let Some(path) = &self.path {
            return Some(path.clone());
        }
        let sidecar = self.fworld_sidecar()?;
        if self.dimension == Dimension::Overworld {
            return Some(sidecar);
        }
        let name = sidecar.file_name()?.to_str()?;
        let shared = name
            .replace(".end-data", "-data")
            .replace(".nether-data", "-data");
        Some(sidecar.with_file_name(shared))
    }
    /// The first free block above the generated surface, when vanilla generation is enabled.
    pub fn spawn_height(&self, x: i32, z: i32) -> Option<i32> {
        self.terrain
            .as_ref()?
            .spawn_height(self.dimension, x, z)
            .ok()
    }

    /// The nearest position with the given biome (`id` or `#tag`), when vanilla generation is
    /// enabled. A flat test world has no biome source and reports no match.
    pub fn locate_biome(
        &self,
        target: &str,
        x: i32,
        z: i32,
    ) -> Option<anyhow::Result<Option<(i32, i32, i32)>>> {
        let terrain = self.terrain.as_ref()?;
        Some(terrain.locate_biome(self.dimension, target, x, z, 6_400))
    }

    /// The biome id at a block, when vanilla generation is enabled.
    pub fn biome_at(&self, x: i32, y: i32, z: i32) -> Option<anyhow::Result<String>> {
        Some(self.terrain.as_ref()?.biome_at(self.dimension, x, y, z))
    }

    /// The nearest structure of `target` (`id` or `#tag`), when vanilla generation is enabled.
    pub fn locate_structure(
        &self,
        target: &str,
        x: i32,
        z: i32,
        radius: i32,
    ) -> Option<anyhow::Result<Option<(i32, i32, i32)>>> {
        let terrain = self.terrain.as_ref()?;
        Some(terrain.locate_structure(self.dimension, target, x, z, radius))
    }

    /// The nearest point of interest of a type (`id` or `#tag`), when vanilla generation is on.
    pub fn locate_poi(
        &self,
        target: &str,
        x: i32,
        y: i32,
        z: i32,
        radius: i32,
    ) -> Option<anyhow::Result<Option<(i32, i32, i32)>>> {
        let terrain = self.terrain.as_ref()?;
        Some(terrain.locate_poi(self.dimension, target, x, y, z, radius))
    }

    /// Runs a vanilla placement in the worldgen host, when vanilla generation is enabled.
    pub fn place(&self, argument: &str) -> Option<anyhow::Result<super::generator::Placed>> {
        Some(self.terrain.as_ref()?.place(self.dimension, argument))
    }

    /// The structures starting in a chunk, when vanilla generation is enabled.
    pub fn structure_starts(
        &self,
        chunk_x: i32,
        chunk_z: i32,
    ) -> Option<anyhow::Result<Vec<super::generator::StructureStart>>> {
        Some(
            self.terrain
                .as_ref()?
                .structure_starts(self.dimension, chunk_x, chunk_z),
        )
    }

    /// Whether a piece of structure `id` covers the block, when vanilla generation is enabled.
    pub fn structure_at(&self, id: &str, x: i32, y: i32, z: i32) -> Option<anyhow::Result<bool>> {
        Some(
            self.terrain
                .as_ref()?
                .structure_at(self.dimension, id, x, y, z),
        )
    }
    /// The 26.3 world data file that stores the live game rule values.
    pub(super) fn game_rules_path(&self) -> Option<PathBuf> {
        self.data_root()
            .map(|path| path.join("data/minecraft/game_rules.dat"))
    }

    /// Reads the persisted rules, falling back to the pre-26.3 `Data.GameRules`
    /// compound in `level.dat` for worlds created by older versions.
    pub(super) fn load_game_rules(&self) -> Option<GameRules> {
        if let Some(path) = self.game_rules_path()
            && let Ok(bytes) = std::fs::read(&path)
            && let Ok((_, tag)) = binary::read_compressed(&bytes, binary::Compression::Gzip)
            && let Some(rules) = GameRules::from_nbt(&tag)
        {
            return Some(rules);
        }
        let bytes = std::fs::read(self.data_root()?.join("level.dat")).ok()?;
        let (_, tag) = binary::read_compressed(&bytes, binary::Compression::Gzip).ok()?;
        GameRules::from_level_dat(&tag)
    }

    /// Writes `data/minecraft/game_rules.dat`, stamped with `level.dat`'s `DataVersion`
    /// like a vanilla save.
    pub(super) fn save_game_rules(&self, rules: &GameRules) -> anyhow::Result<()> {
        let Some(path) = self.game_rules_path() else {
            return Ok(());
        };
        let data_version = self
            .data_version()
            .unwrap_or(ferrite_command::gamerule::DATA_VERSION);
        let tag = rules.to_nbt(data_version);
        let bytes = binary::write_compressed("", &tag, binary::Compression::Gzip)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, bytes)?;
        Ok(())
    }

    /// A dimension's source owns its own storage root, so its tickets live beside its other
    /// `data/minecraft` files.
    fn tickets_path(&self) -> Option<PathBuf> {
        self.data_root().map(|path| {
            self.dimension
                .storage_root(&path)
                .join("data/minecraft/chunk_tickets.dat")
        })
    }

    /// The `/forceload`ed chunks stored in this dimension's `chunk_tickets.dat`.
    pub(super) fn load_forced_chunks(&self) -> std::collections::BTreeSet<(String, i32, i32)> {
        let mut forced = std::collections::BTreeSet::new();
        let key = self.dimension.key();
        'file: {
            let Some(path) = self.tickets_path() else {
                break 'file;
            };
            let Ok(bytes) = std::fs::read(path) else {
                break 'file;
            };
            let Ok((_, Tag::Compound(root))) =
                binary::read_compressed(&bytes, binary::Compression::Gzip)
            else {
                break 'file;
            };
            let Some(Tag::Compound(data)) = root.get("data") else {
                break 'file;
            };
            let Some(Tag::List(List::Compound(tickets))) = data.get("tickets") else {
                break 'file;
            };
            for ticket in tickets {
                let is_forced = matches!(ticket.get("type"), Some(Tag::String(kind)) if kind == "minecraft:forced");
                if let (true, Some(Tag::IntArray(pos))) = (is_forced, ticket.get("chunk_pos"))
                    && let [x, z] = pos[..]
                {
                    forced.insert((key.to_owned(), x, z));
                }
            }
        }
        forced
    }

    /// Writes the forced chunks of one dimension to its `chunk_tickets.dat`, like vanilla's
    /// `forced` tickets (level 31). Other ticket types are runtime state and are not kept.
    pub(super) fn save_forced_chunks(
        &self,
        dimension: &str,
        forced: &std::collections::BTreeSet<(String, i32, i32)>,
    ) -> anyhow::Result<()> {
        let Some(path) = self.tickets_path() else {
            return Ok(());
        };
        let tickets: Vec<ferrite_nbt::Compound> = forced
            .iter()
            .filter(|(key, ..)| key == dimension)
            .map(|(_, x, z)| {
                let mut ticket = ferrite_nbt::Compound::new();
                ticket.insert("chunk_pos".into(), Tag::IntArray(vec![*x, *z]));
                ticket.insert("level".into(), Tag::Int(31));
                ticket.insert("type".into(), Tag::String("minecraft:forced".into()));
                ticket
            })
            .collect();
        let mut data = ferrite_nbt::Compound::new();
        data.insert("tickets".into(), Tag::List(List::Compound(tickets)));
        let mut root = ferrite_nbt::Compound::new();
        root.insert("data".into(), Tag::Compound(data));
        root.insert(
            "DataVersion".into(),
            Tag::Int(
                self.data_version()
                    .unwrap_or(ferrite_command::gamerule::DATA_VERSION),
            ),
        );
        let bytes = binary::write_compressed("", &Tag::Compound(root), binary::Compression::Gzip)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, bytes)?;
        Ok(())
    }

    fn fight_path(&self) -> Option<PathBuf> {
        self.data_root().map(|path| {
            self.dimension
                .storage_root(&path)
                .join("data/minecraft/ender_dragon_fight.dat")
        })
    }

    /// The saved dragon fight of this (end) dimension, if there is one.
    pub(super) fn load_fight(&self) -> Option<super::end_fight::Saved> {
        let bytes = std::fs::read(self.fight_path()?).ok()?;
        let (_, Tag::Compound(root)) =
            binary::read_compressed(&bytes, binary::Compression::Gzip).ok()?
        else {
            return None;
        };
        let Tag::Compound(data) = root.get("data")? else {
            return None;
        };
        super::end_fight::Saved::from_nbt(data)
    }

    /// Writes the dragon fight beside the other `data/minecraft` files of the end.
    pub(super) fn save_fight(&self, saved: &super::end_fight::Saved) -> anyhow::Result<()> {
        let Some(path) = self.fight_path() else {
            return Ok(());
        };
        let mut root = ferrite_nbt::Compound::new();
        root.insert("data".into(), Tag::Compound(saved.to_nbt()));
        root.insert(
            "DataVersion".into(),
            Tag::Int(
                self.data_version()
                    .unwrap_or(ferrite_command::gamerule::DATA_VERSION),
            ),
        );
        let bytes = binary::write_compressed("", &Tag::Compound(root), binary::Compression::Gzip)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, bytes)?;
        Ok(())
    }

    fn data_version(&self) -> Option<i32> {
        let bytes = std::fs::read(self.data_root()?.join("level.dat")).ok()?;
        let (_, Tag::Compound(root)) =
            binary::read_compressed(&bytes, binary::Compression::Gzip).ok()?
        else {
            return None;
        };
        let Tag::Compound(data) = root.get("Data")? else {
            return None;
        };
        match data.get("DataVersion") {
            Some(Tag::Int(version)) => Some(*version),
            _ => None,
        }
    }
    pub fn modified_packet(&self, x: i32, z: i32) -> Option<Vec<u8>> {
        {
            let shard = self.shard(x, z).read();
            let dirty = shard.dirty.get(&(x, z))?;
            if let Some(frame) = &dirty.frame {
                return Some(frame.raw.to_vec());
            }
        }
        let mut shard = self.shard(x, z).write();
        let dirty = shard.dirty.get_mut(&(x, z))?;
        if let Some(frame) = &dirty.frame {
            return Some(frame.raw.to_vec());
        }
        let encoder = Arc::clone(&self.shared_encoder.read().unwrap());
        let frame = encode_column_packet(x, z, &dirty.chunk, &dirty.light, &encoder).ok()?;
        self.stats.encodes.fetch_add(1, Ordering::Relaxed);
        let raw = frame.raw.to_vec();
        dirty.frame = Some(frame);
        Some(raw)
    }
    /// Snapshot of the packet cache counters. The game loop and load tests
    /// report the hit rate from here.
    pub fn cache_stats(&self) -> CacheStats {
        CacheStats {
            lookups: self.stats.lookups.load(Ordering::Relaxed),
            hits: self.stats.hits.load(Ordering::Relaxed),
            encodes: self.stats.encodes.load(Ordering::Relaxed),
            invalidations: self.stats.invalidations.load(Ordering::Relaxed),
        }
    }

    pub fn pending_done_notify(&self) -> &tokio::sync::Notify {
        &self.pending_done
    }
    pub(super) fn with_loaded_chunk<R>(
        &self,
        x: i32,
        z: i32,
        f: impl FnOnce(&Chunk) -> R,
    ) -> Option<R> {
        let shard = self.shard(x, z).read();
        if let Some(dirty) = shard.dirty.get(&(x, z)) {
            return Some(f(&dirty.chunk));
        }
        let column = shard.ready_column(x, z)?;
        Some(f(&column.chunk))
    }
    /// Clones a shared reference to the loaded [`Chunk`] without copying sections.
    pub(super) fn chunk_arc(&self, x: i32, z: i32) -> Option<Arc<Chunk>> {
        let shard = self.shard(x, z).read();
        if let Some(dirty) = shard.dirty.get(&(x, z)) {
            return Some(Arc::clone(&dirty.chunk));
        }
        shard.ready_column(x, z).map(|col| Arc::clone(&col.chunk))
    }
    /// Whether the chunk is resident in this source right now (loaded and readable).
    pub fn chunk_resident(&self, x: i32, z: i32) -> bool {
        self.with_loaded_chunk(x, z, |_| ()).is_some()
    }
    /// The chunks currently resident in this source, sorted by chunk coordinates.
    pub fn resident_chunks(&self) -> Vec<(i32, i32)> {
        let mut chunks = std::collections::BTreeSet::new();
        for shard_lock in &self.shards {
            let shard = shard_lock.read();
            chunks.extend(shard.dirty.keys().copied());
            for (&(x, z), entry) in &shard.entries {
                if matches!(entry, Entry::Ready(Ok(_), _)) {
                    chunks.insert((x, z));
                }
            }
        }
        chunks.into_iter().collect()
    }
    /// Whether the chunk is stored in this source's region files or loaded `.fworld` blob. Never
    /// reads region files or creates chunks; a pure memory-backed source stores nothing.
    pub fn chunk_saved(&self, x: i32, z: i32) -> bool {
        if let Some(fworld) = &self.fworld {
            return fworld.world.read().unwrap().chunks.contains_key(&(x, z));
        }
        let Some(path) = &self.path else {
            return false;
        };
        let (rx, rz) = (x.div_euclid(32), z.div_euclid(32));
        let file = path
            .join(self.dimension.region_dir())
            .join(format!("r.{rx}.{rz}.mca"));
        file.is_file()
            && RegionFile::open(&file, rx, rz)
                .and_then(|region| region.read_chunk(x, z))
                .is_ok_and(|chunk| chunk.is_some())
    }
    pub(super) fn sky_and_block(&self, x: i32, y: i32, z: i32) -> Option<(u8, u8)> {
        let key = (x.div_euclid(16), z.div_euclid(16));
        // Empty sky sections carry no stored value. They are the flat test world and freshly
        // generated chunks before lighting; without the open-sky fallback `light_level`
        // answered 0 there, so crops such as pitcher plants could never see daylight.
        let (stored_sky, block) = {
            let shard = self.shard(key.0, key.1).read();
            let light = if let Some(d) = shard.dirty.get(&key) {
                &d.light
            } else {
                &shard.ready_column(key.0, key.1)?.light
            };
            let section =
                usize::try_from(y.div_euclid(16) - self.dimension.min_y().div_euclid(16) + 1)
                    .ok()?;
            let index = (y.rem_euclid(16) as usize * 256)
                + (z.rem_euclid(16) as usize * 16)
                + x.rem_euclid(16) as usize;
            let read = |sections: &[LightSection]| match sections.get(section) {
                Some(LightSection::Data(data)) => Some((data[index / 2] >> ((index % 2) * 4)) & 15),
                Some(LightSection::Empty) => None,
                _ => None,
            };
            (read(&light.sky), read(&light.block))
        };
        let sky = match stored_sky {
            Some(sky) => sky,
            // Dimensions without sky light (the Nether and the End) must stay dark above
            // ground, so only the overworld falls back to the open-sky scan.
            None if self.dimension.has_skylight() => self.open_sky_light(x, y, z)?,
            None => 0,
        };
        Some((sky, block.unwrap_or(0)))
    }
    pub(super) fn brightness(&self, x: i32, y: i32, z: i32) -> Option<u8> {
        let (sky, block) = self.sky_and_block(x, y, z)?;
        Some(sky.max(block))
    }
    pub fn block(&self, x: i32, y: i32, z: i32) -> Option<u32> {
        let key = (x.div_euclid(16), z.div_euclid(16));
        let shard = self.shard(key.0, key.1).read();
        if let Some(d) = shard.dirty.get(&key) {
            return d
                .chunk
                .block(x.rem_euclid(16) as u8, y, z.rem_euclid(16) as u8);
        }
        let column = shard.ready_column(key.0, key.1)?;
        column
            .chunk
            .block(x.rem_euclid(16) as u8, y, z.rem_euclid(16) as u8)
    }
    /// Stored sky light at a block. A chunk without light data (the flat test world) falls back
    /// to an open-sky scan, so daylight still matches what a client sees.
    pub fn sky_light(&self, x: i32, y: i32, z: i32) -> Option<u8> {
        let stored = {
            let key = (x.div_euclid(16), z.div_euclid(16));
            let shard = self.shard(key.0, key.1).read();
            let light = if let Some(dirty) = shard.dirty.get(&key) {
                &dirty.light
            } else {
                &shard.ready_column(key.0, key.1)?.light
            };
            let section =
                usize::try_from(y.div_euclid(16) - self.dimension.min_y().div_euclid(16) + 1)
                    .ok()?;
            let index = (y.rem_euclid(16) as usize * 256)
                + (z.rem_euclid(16) as usize * 16)
                + x.rem_euclid(16) as usize;
            match light.sky.get(section) {
                Some(LightSection::Data(data)) => Some((data[index / 2] >> ((index % 2) * 4)) & 15),
                _ => None,
            }
        };
        if let Some(value) = stored {
            return Some(value);
        }
        if !self.dimension.has_skylight() {
            return Some(0);
        }
        self.open_sky_light(x, y, z)
    }
    /// Sky light for a chunk with no stored sky data: walk up from `y` to the build ceiling. A
    /// column open to the sky is 15; a block above the sampled cell makes it 0. The scan clamps
    /// to the dimension, so callers below the world still get the column's value.
    fn open_sky_light(&self, x: i32, y: i32, z: i32) -> Option<u8> {
        let min_y = self.dimension.min_y();
        let max_y = min_y + self.dimension.height() - 1;
        for scan in y.clamp(min_y, max_y)..=max_y {
            let state = self.block(x, scan, z)?;
            if !ferrite_data::block_props::get(u16::try_from(state).ok()?).is_air {
                return Some(0);
            }
        }
        Some(15)
    }
    /// The biome name at a block, from the chunk's biome cells. The flat test world has no
    /// biome source and reports its generated plains column.
    pub fn biome_name(&self, x: i32, y: i32, z: i32) -> Option<String> {
        let biome = self
            .with_loaded_chunk(x.div_euclid(16), z.div_euclid(16), |chunk| {
                let section = usize::try_from(y.div_euclid(16) + 4).ok()?;
                let index = (((y.rem_euclid(16) as usize) >> 2) << 4)
                    | (((z.rem_euclid(16) as usize) >> 2) << 2)
                    | ((x.rem_euclid(16) as usize) >> 2);
                chunk.sections().get(section)?.biomes().get(index)
            })
            .flatten();
        if let Some(id) = biome
            && let Some(name) = self.registry.biome_name(id)
        {
            return Some(name.to_owned());
        }
        self.is_flat().then(|| "minecraft:plains".to_owned())
    }

    /// The configured features a bone meal on grass may place in `biome`, in vanilla order
    /// (`BiomeGenerationSettings.getBoneMealFeatures`). Empty without a worldgen host.
    pub fn bone_meal_features(&self, biome: &str) -> Vec<String> {
        let Some(data) = self
            .terrain
            .as_ref()
            .and_then(|terrain| terrain.worldgen_data())
        else {
            return Vec::new();
        };
        super::rust_gen::bone_meal_features(&data, biome)
    }

    /// `Feature.place` for one bone-meal flower against this world's live blocks.
    pub fn place_bone_meal_flower(
        &self,
        feature: &str,
        pos: [i32; 3],
        seed: u64,
    ) -> Option<Vec<([i32; 3], u16)>> {
        let data = self.terrain.as_ref()?.worldgen_data()?;
        Some(super::rust_gen::place_bone_meal_feature(
            &data, feature, self, pos, seed,
        ))
    }
    /// Loads the chunk through this world's own loader when it is not resident, waiting up to
    /// `timeout`. `true` once the chunk can be read. This is how command reads reach chunks no
    /// player holds; it adds no scheduler hold, so the chunk may be evicted again later.
    pub fn ensure_chunk_loaded(
        self: &Arc<Self>,
        x: i32,
        z: i32,
        timeout: std::time::Duration,
    ) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        // A flat source generates its biome cells from the requested variant. Command reads
        // have no client biome id, so use plains rather than registry id 0 (badlands).
        let biome = self
            .registry
            .biome_id("minecraft:plains")
            .and_then(|id| i32::try_from(id).ok())
            .unwrap_or(0);
        loop {
            if self.with_loaded_chunk(x, z, |_| ()).is_some() {
                return true;
            }
            self.prefetch(x, z, biome);
            if self.with_loaded_chunk(x, z, |_| ()).is_some() {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
    /// Generates one column and writes it straight to the backing store without caching a wire
    /// frame. Pregeneration only needs the persisted chunk: encoding a `level_chunk_with_light`
    /// packet for every chunk (and rewriting the whole `.fworld` blob every 256 chunks) was pure
    /// duplicate work. Returns whether a new column was written.
    pub fn pregenerate_chunk(&self, x: i32, z: i32) -> anyhow::Result<bool> {
        if self.path.is_none() && self.fworld.is_none() {
            return Ok(false);
        }
        let already_stored = if let Some(fworld) = &self.fworld {
            if !fworld.has_chunks.load(Ordering::Acquire) {
                false
            } else {
                fworld.world.read().unwrap().get_raw(x, z)?.is_some()
            }
        } else if let Some(path) = &self.path {
            read_column(path, &self.registry, self.dimension, x, z)?.is_some()
        } else {
            false
        };
        if already_stored {
            return Ok(false);
        }
        let terrain = self
            .terrain
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("pregen needs a terrain generator"))?;
        let started = std::time::Instant::now();
        let generated = terrain.generate(self.dimension, x, z)?;
        crate::metrics::record_chunk_gen(started.elapsed());
        let light = if self.lighting_pool.load(Ordering::Relaxed) {
            super::lighting::compute_initial_light(self.dimension, x, z, &generated.chunk)
        } else {
            generated.light
        };
        let bytes = serialize_column_nbt(
            x,
            z,
            &generated.chunk,
            &light,
            self.dimension,
            &self.registry,
        )?;
        if let Some(fworld) = &self.fworld {
            fworld.world.write().unwrap().insert_raw(x, z, &bytes)?;
            fworld.has_chunks.store(true, Ordering::Release);
            fworld.dirty.store(true, Ordering::Release);
        } else if let Some(path) = &self.path {
            let dir = path.join(self.dimension.region_dir());
            std::fs::create_dir_all(&dir)?;
            let rx = x.div_euclid(32);
            let rz = z.div_euclid(32);
            let region = RegionFile::open(dir.join(format!("r.{rx}.{rz}.mca")), rx, rz)?;
            region.write_chunk(x, z, &bytes, self.region_compression)?;
        }
        Ok(true)
    }
    /// Claims the chunk-generation animal spawn (`NaturalSpawner.spawnMobsForChunkGeneration`)
    /// of a chunk. `None` while the chunk is not cached yet; `Some(true)` exactly once for a
    /// chunk this server generated (rather than read from disk), `Some(false)` otherwise.
    pub fn claim_generation_spawn(&self, cx: i32, cz: i32) -> Option<bool> {
        let generated = {
            let shard = self.shard(cx, cz).read();
            match shard.ready_column(cx, cz) {
                Some(column) => column.generated,
                None if shard.dirty.contains_key(&(cx, cz)) => false,
                None => return None,
            }
        };
        if !generated {
            return Some(false);
        }
        Some(self.gen_spawned.lock().unwrap().insert((cx, cz)))
    }
    /// The entities structure templates placed in a chunk this server just generated, handed over
    /// once (`StructureTemplate.placeEntities` during structure placement).
    pub fn structure_entities(&self, cx: i32, cz: i32) -> Vec<ferrite_nbt::Compound> {
        self.terrain
            .as_ref()
            .map(|terrain| terrain.take_structure_entities(self.dimension, cx, cz))
            .unwrap_or_default()
    }
    /// Y of the highest block a vanilla heightmap counts in a loaded column, from the chunk's
    /// stored heightmap. An uncounted column answers `min_y - 1`, like Paper.
    pub fn heightmap_y(&self, x: i32, z: i32, kind: ferrite_world::HeightmapKind) -> Option<i32> {
        let stored = self
            .with_loaded_chunk(x.div_euclid(16), z.div_euclid(16), |chunk| {
                chunk.height(kind, x.rem_euclid(16) as u8, z.rem_euclid(16) as u8)
            })
            .flatten()?;
        Some(i32::from(stored) + self.dimension.min_y() - 1)
    }
    /// Block light only at a position in a loaded chunk (`Level.getBrightness(BLOCK, pos)`).
    pub fn block_light(&self, x: i32, y: i32, z: i32) -> Option<u8> {
        self.sky_and_block(x, y, z).map(|(_, block)| block)
    }
    /// The brighter of sky and block light at a position in a loaded chunk.
    pub fn light_level(&self, x: i32, y: i32, z: i32) -> Option<u8> {
        self.brightness(x, y, z)
    }
    /// The highest non-air block in a loaded column.
    pub fn highest_block_y(&self, x: i32, z: i32) -> Option<i32> {
        self.block(x, 0, z)?;
        for y in (-64..=319).rev() {
            let state = self.block(x, y, z)?;
            if !ferrite_data::block_props::get(u16::try_from(state).ok()?).is_air {
                return Some(y);
            }
        }
        Some(-64)
    }
    /// The block entity at a block, when its chunk is loaded and has one.
    pub fn block_entity(&self, x: i32, y: i32, z: i32) -> Option<ferrite_world::BlockEntity> {
        let local = (x.rem_euclid(16) as u8, y, z.rem_euclid(16) as u8);
        self.with_loaded_chunk(x.div_euclid(16), z.div_euclid(16), |chunk| {
            chunk.block_entities.get(&local).cloned()
        })
        .flatten()
    }
    /// Runs `f` on the block entity at a position without cloning its NBT (read lock only).
    pub fn with_block_entity<R>(
        &self,
        x: i32,
        y: i32,
        z: i32,
        f: impl FnOnce(Option<&ferrite_world::BlockEntity>) -> R,
    ) -> Option<R> {
        let local = (x.rem_euclid(16) as u8, y, z.rem_euclid(16) as u8);
        self.with_loaded_chunk(x.div_euclid(16), z.div_euclid(16), |chunk| {
            f(chunk.block_entities.get(&local))
        })
    }
    /// Every block entity in the loaded chunks, with its world position. Used by the beacon
    /// scan, which has to find block entities no player has opened.
    pub fn block_entities(&self) -> Vec<([i32; 3], ferrite_world::BlockEntity)> {
        let mut out = Vec::new();
        self.for_each_block_entity(|pos, entity| out.push((pos, entity.clone())));
        out
    }

    /// Positions of loaded block entities matching `predicate`, without cloning their NBT.
    ///
    /// The campfire, beehive and beacon scans only need the identifier and position; cloning
    /// every block entity's compound each tick is measurable on a generated world.
    pub fn block_entity_positions(
        &self,
        mut predicate: impl FnMut([i32; 3], &ferrite_world::BlockEntity) -> bool,
    ) -> Vec<[i32; 3]> {
        let mut out = Vec::new();
        self.for_each_block_entity(|pos, entity| {
            if predicate(pos, entity) {
                out.push(pos);
            }
        });
        out
    }

    /// Positions of loaded block entities inside `held` chunks matching `predicate`, probing only
    /// shards owned by `held` without cloning NBT compounds or scanning empty `block_entities` maps.
    pub fn block_entity_positions_in_held(
        &self,
        held: &std::collections::HashMap<ferrite_region::ChunkPos, usize>,
        mut predicate: impl FnMut([i32; 3], &ferrite_world::BlockEntity) -> bool,
    ) -> Vec<[i32; 3]> {
        if held.is_empty() {
            return Vec::new();
        }
        thread_local! {
            static HELD_BUCKETS: std::cell::RefCell<[Vec<(i32, i32)>; CACHE_SHARDS]> =
                std::cell::RefCell::new(std::array::from_fn(|_| Vec::new()));
        }
        let mut out = Vec::new();
        HELD_BUCKETS.with(|cell| {
            let mut buckets = cell.borrow_mut();
            for b in buckets.iter_mut() {
                b.clear();
            }
            for &pos in held.keys() {
                buckets[shard_index(pos.0, pos.1)].push((pos.0, pos.1));
            }
            for (si, bucket) in buckets.iter().enumerate() {
                if bucket.is_empty() {
                    continue;
                }
                let shard = self.shards[si].read();
                if bucket.len() <= shard.dirty.len() + shard.entries.len() {
                    for &(cx, cz) in bucket {
                        let chunk = if let Some(dirty) = shard.dirty.get(&(cx, cz)) {
                            &*dirty.chunk
                        } else if let Some(column) = shard.ready_column(cx, cz) {
                            &*column.chunk
                        } else {
                            continue;
                        };
                        if chunk.block_entities.is_empty() {
                            continue;
                        }
                        for (&(x, y, z), entity) in &chunk.block_entities {
                            let pos = [cx * 16 + i32::from(x), y, cz * 16 + i32::from(z)];
                            if predicate(pos, entity) {
                                out.push(pos);
                            }
                        }
                    }
                } else {
                    for (&(cx, cz), dirty) in &shard.dirty {
                        if dirty.chunk.block_entities.is_empty()
                            || !held.contains_key(&ferrite_region::ChunkPos(cx, cz))
                        {
                            continue;
                        }
                        for (&(x, y, z), entity) in &dirty.chunk.block_entities {
                            let pos = [cx * 16 + i32::from(x), y, cz * 16 + i32::from(z)];
                            if predicate(pos, entity) {
                                out.push(pos);
                            }
                        }
                    }
                    for (&(cx, cz), entry) in &shard.entries {
                        if let Entry::Ready(Ok(column), _) = entry {
                            if column.chunk.block_entities.is_empty()
                                || shard.dirty.contains_key(&(cx, cz))
                                || !held.contains_key(&ferrite_region::ChunkPos(cx, cz))
                            {
                                continue;
                            }
                            for (&(x, y, z), entity) in &column.chunk.block_entities {
                                let pos = [cx * 16 + i32::from(x), y, cz * 16 + i32::from(z)];
                                if predicate(pos, entity) {
                                    out.push(pos);
                                }
                            }
                        }
                    }
                }
            }
        });
        out
    }

    fn for_each_block_entity(&self, mut f: impl FnMut([i32; 3], &ferrite_world::BlockEntity)) {
        for shard_lock in &self.shards {
            let shard = shard_lock.read();
            for (&(cx, cz), dirty) in &shard.dirty {
                if dirty.chunk.block_entities.is_empty() {
                    continue;
                }
                for (&(x, y, z), entity) in &dirty.chunk.block_entities {
                    f([cx * 16 + i32::from(x), y, cz * 16 + i32::from(z)], entity);
                }
            }
            for (&(cx, cz), entry) in &shard.entries {
                if let Entry::Ready(Ok(column), _) = entry {
                    if column.chunk.block_entities.is_empty() || shard.dirty.contains_key(&(cx, cz))
                    {
                        continue;
                    }
                    for (&(x, y, z), entity) in &column.chunk.block_entities {
                        f([cx * 16 + i32::from(x), y, cz * 16 + i32::from(z)], entity);
                    }
                }
            }
        }
    }

    /// Edits the block entity at a block (`None` when there is none) in a loaded chunk; the
    /// chunk is marked modified when `f` reports a change, so it is resent and saved.
    pub fn update_block_entity<R>(
        &self,
        x: i32,
        y: i32,
        z: i32,
        f: impl FnOnce(&mut Option<ferrite_world::BlockEntity>) -> (bool, R),
    ) -> anyhow::Result<R> {
        let key = (x.div_euclid(16), z.div_euclid(16));
        let local = (x.rem_euclid(16) as u8, y, z.rem_euclid(16) as u8);
        let mut shard = self.shard(key.0, key.1).write();
        let (orig_chunk, light) = if let Some(d) = shard.dirty.get(&key) {
            (Arc::clone(&d.chunk), d.light.clone())
        } else {
            let column = shard
                .ready_column(key.0, key.1)
                .ok_or_else(|| anyhow::anyhow!("chunk not loaded"))?;
            (Arc::clone(&column.chunk), column.light.clone())
        };
        let mut entity = orig_chunk.block_entities.get(&local).cloned();
        let (changed, result) = f(&mut entity);
        if !changed {
            return Ok(result);
        }
        anyhow::ensure!(
            self.path.is_none()
                || shard.dirty.contains_key(&key)
                || shard.dirty.len() < SHARD_CACHE_LIMIT,
            "dirty chunk cache is full"
        );
        let mut chunk = orig_chunk;
        let chunk_mut = Arc::make_mut(&mut chunk);
        if let Some(entity) = entity {
            chunk_mut.block_entities.insert(local, entity);
        } else {
            chunk_mut.block_entities.remove(&local);
        }
        self.stats.encodes.fetch_add(1, Ordering::Relaxed);
        let encoder = Arc::clone(&self.shared_encoder.read().unwrap());
        let frame = encode_column_packet(key.0, key.1, &chunk, &light, &encoder)?;
        let version = self.clock.fetch_add(1, Ordering::Relaxed) + 1;
        invalidate(&mut shard, &self.pending, &self.stats, key.0, key.1);
        shard.dirty.insert(
            key,
            Dirty {
                chunk,
                light,
                frame: Some(frame),
                version,
            },
        );
        Ok(result)
    }
    pub fn set_block(&self, x: i32, y: i32, z: i32, state: u32) -> anyhow::Result<()> {
        self.compare_set_block(x, y, z, None, state)
    }
    pub fn compare_set_block(
        &self,
        x: i32,
        y: i32,
        z: i32,
        expected: Option<u32>,
        state: u32,
    ) -> anyhow::Result<()> {
        let key = (x >> 4, z >> 4);
        let lx = (x & 15) as u8;
        let lz = (z & 15) as u8;
        let mut shard = self.shard(key.0, key.1).write();
        // Fast path: mutate an already-dirty chunk in place so `Arc::make_mut` avoids deep-cloning
        // the 24-section `Chunk` and `Light` arrays when no external reader holds an `Arc`.
        if let Some(d) = shard.dirty.get_mut(&key) {
            if let Some(expected) = expected {
                anyhow::ensure!(d.chunk.block(lx, y, lz) == Some(expected), "block changed");
            }
            Arc::make_mut(&mut d.chunk).set_block(lx, y, lz, state, &*self.registry)?;
            self.stats.encodes.fetch_add(1, Ordering::Relaxed);
            let encoder = Arc::clone(&self.shared_encoder.read().unwrap());
            let frame = encode_column_packet(key.0, key.1, &d.chunk, &d.light, &encoder)?;
            let version = self.clock.fetch_add(1, Ordering::Relaxed) + 1;
            d.frame = Some(frame);
            d.version = version;
            invalidate(&mut shard, &self.pending, &self.stats, key.0, key.1);
            if self.lighting_pool.load(Ordering::Relaxed) {
                shard.pending_relight.insert(key);
            }
            return Ok(());
        }
        anyhow::ensure!(
            self.path.is_none() || shard.dirty.len() < SHARD_CACHE_LIMIT,
            "dirty chunk cache is full"
        );
        let (mut chunk, light) = {
            let column = shard
                .ready_column(key.0, key.1)
                .ok_or_else(|| anyhow::anyhow!("chunk not loaded"))?;
            (Arc::clone(&column.chunk), column.light.clone())
        };
        if let Some(expected) = expected {
            anyhow::ensure!(chunk.block(lx, y, lz) == Some(expected), "block changed");
        }
        Arc::make_mut(&mut chunk).set_block(lx, y, lz, state, &*self.registry)?;
        self.stats.encodes.fetch_add(1, Ordering::Relaxed);
        let encoder = Arc::clone(&self.shared_encoder.read().unwrap());
        let frame = encode_column_packet(key.0, key.1, &chunk, &light, &encoder)?;
        let version = self.clock.fetch_add(1, Ordering::Relaxed) + 1;
        invalidate(&mut shard, &self.pending, &self.stats, key.0, key.1);
        shard.dirty.insert(
            key,
            Dirty {
                chunk,
                light,
                frame: Some(frame),
                version,
            },
        );
        if self.lighting_pool.load(Ordering::Relaxed) {
            shard.pending_relight.insert(key);
        }
        Ok(())
    }

    /// Mutates a single block in place without immediately re-encoding the full chunk wire
    /// packet. Call [`Self::reencode_dirty_chunks`] once the batch of block updates finishes.
    pub fn compare_set_block_deferred(
        &self,
        x: i32,
        y: i32,
        z: i32,
        expected: Option<u32>,
        state: u32,
    ) -> anyhow::Result<()> {
        let key = (x >> 4, z >> 4);
        let lx = (x & 15) as u8;
        let lz = (z & 15) as u8;
        let mut shard = self.shard(key.0, key.1).write();
        // Fast path: mutate an already-dirty chunk in place so repeated fluid/random/redstone
        // writes avoid deep-cloning the 24-section `Chunk` and `Light` arrays on every block.
        if let Some(d) = shard.dirty.get_mut(&key) {
            if let Some(expected) = expected {
                anyhow::ensure!(d.chunk.block(lx, y, lz) == Some(expected), "block changed");
            }
            Arc::make_mut(&mut d.chunk).set_block(lx, y, lz, state, &*self.registry)?;
            let version = self.clock.fetch_add(1, Ordering::Relaxed) + 1;
            d.frame = None;
            d.version = version;
            shard.mutations += 1;
            if self.lighting_pool.load(Ordering::Relaxed) {
                shard.pending_relight.insert(key);
            }
            return Ok(());
        }
        anyhow::ensure!(
            self.path.is_none() || shard.dirty.len() < SHARD_CACHE_LIMIT,
            "dirty chunk cache is full"
        );
        let (mut chunk, light) = {
            let column = shard
                .ready_column(key.0, key.1)
                .ok_or_else(|| anyhow::anyhow!("chunk not loaded"))?;
            (Arc::clone(&column.chunk), column.light.clone())
        };
        if let Some(expected) = expected {
            anyhow::ensure!(chunk.block(lx, y, lz) == Some(expected), "block changed");
        }
        Arc::make_mut(&mut chunk).set_block(lx, y, lz, state, &*self.registry)?;
        shard.mutations += 1;
        let version = self.clock.fetch_add(1, Ordering::Relaxed) + 1;
        shard.dirty.insert(
            key,
            Dirty {
                chunk,
                light,
                frame: None,
                version,
            },
        );
        if self.lighting_pool.load(Ordering::Relaxed) {
            shard.pending_relight.insert(key);
        }
        Ok(())
    }

    /// Invalidates cached wire frames for a batch of dirty chunks so full chunk packets are
    /// encoded lazily only if a new viewer streams the chunk or it is flushed to [`Entry::Ready`].
    pub fn reencode_dirty_chunks(&self, keys: &[(i32, i32)]) -> anyhow::Result<()> {
        if keys.is_empty() {
            return Ok(());
        }
        for &(x, z) in keys {
            let mut shard = self.shard(x, z).write();
            if let Some(d) = shard.dirty.get_mut(&(x, z)) {
                let version = self.clock.fetch_add(1, Ordering::Relaxed) + 1;
                d.frame = None;
                d.version = version;
                invalidate(&mut shard, &self.pending, &self.stats, x, z);
            }
        }
        Ok(())
    }

    /// Atomically applies a set of expected-state block changes to loaded chunks.
    pub fn compare_set_blocks(&self, changes: &[([i32; 3], u32, u32)]) -> anyhow::Result<()> {
        let mut positions = FxSet::default();
        let mut shard_mask = 0u32;
        for &(pos @ [x, _, z], _, _) in changes {
            anyhow::ensure!(positions.insert(pos), "duplicate block position");
            shard_mask |= 1u32 << shard_index(x.div_euclid(16), z.div_euclid(16));
        }
        let mut guards: [Option<parking_lot::RwLockWriteGuard<'_, CacheShard>>; CACHE_SHARDS] =
            std::array::from_fn(|i| {
                if (shard_mask & (1u32 << i)) != 0 {
                    Some(self.shards[i].write())
                } else {
                    None
                }
            });
        let mut edited = std::collections::BTreeMap::new();
        for &([x, y, z], expected, state) in changes {
            let key = (x.div_euclid(16), z.div_euclid(16));
            let s_idx = shard_index(key.0, key.1);
            let shard = guards[s_idx].as_deref().expect("shard locked above");
            if let std::collections::btree_map::Entry::Vacant(entry) = edited.entry(key) {
                let column = if let Some(dirty) = shard.dirty.get(&key) {
                    (Arc::clone(&dirty.chunk), dirty.light.clone())
                } else {
                    let column = shard
                        .ready_column(key.0, key.1)
                        .ok_or_else(|| anyhow::anyhow!("chunk not loaded"))?;
                    (Arc::clone(&column.chunk), column.light.clone())
                };
                entry.insert(column);
            }
            let (chunk, _) = edited.get_mut(&key).expect("inserted above");
            let local_x = x.rem_euclid(16) as u8;
            let local_z = z.rem_euclid(16) as u8;
            anyhow::ensure!(
                chunk.block(local_x, y, local_z) == Some(expected),
                "block changed"
            );
            Arc::make_mut(chunk).set_block(local_x, y, local_z, state, &*self.registry)?;
        }
        if self.path.is_some() {
            let mut per_shard_new = [0usize; CACHE_SHARDS];
            for &key in edited.keys() {
                let s_idx = shard_index(key.0, key.1);
                let shard = guards[s_idx].as_deref().expect("shard locked above");
                if !shard.dirty.contains_key(&key) {
                    per_shard_new[s_idx] += 1;
                }
            }
            for s_idx in 0..CACHE_SHARDS {
                if per_shard_new[s_idx] > 0 {
                    let shard = guards[s_idx].as_deref().expect("shard locked above");
                    anyhow::ensure!(
                        shard.dirty.len() + per_shard_new[s_idx] <= SHARD_CACHE_LIMIT,
                        "dirty chunk cache is full"
                    );
                }
            }
        }
        // Encoding can fail: prepare every packet before publishing any modified chunk.
        let encoder = Arc::clone(&self.shared_encoder.read().unwrap());
        let mut prepared = Vec::with_capacity(edited.len());
        for ((x, z), (chunk, light)) in edited {
            let frame = encode_column_packet(x, z, &chunk, &light, &encoder)?;
            prepared.push(((x, z), chunk, light, frame));
        }
        let track_relight = self.lighting_pool.load(Ordering::Relaxed);
        for ((x, z), chunk, light, frame) in prepared {
            let s_idx = shard_index(x, z);
            let shard = guards[s_idx].as_deref_mut().expect("shard locked above");
            self.stats.encodes.fetch_add(1, Ordering::Relaxed);
            let version = self.clock.fetch_add(1, Ordering::Relaxed) + 1;
            invalidate(shard, &self.pending, &self.stats, x, z);
            shard.dirty.insert(
                (x, z),
                Dirty {
                    chunk,
                    light,
                    frame: Some(frame),
                    version,
                },
            );
            if track_relight {
                shard.pending_relight.insert((x, z));
            }
        }
        Ok(())
    }

    pub fn enable_lighting_pool(&self, enabled: bool) {
        self.lighting_pool.store(enabled, Ordering::Relaxed);
    }

    pub fn set_shared_compression(
        &self,
        threshold: Option<usize>,
        level: u32,
        skip_incompressible: bool,
    ) {
        *self.shared_encoder.write().unwrap() = Arc::new(FrameEncoder::new_compressed(
            threshold,
            level,
            skip_incompressible,
        ));
    }

    fn light_pool(&self, workers: usize) -> Arc<ferrite_light::LightPool> {
        let workers = workers.max(1);
        let mut guard = self.light_pool.lock().unwrap();
        if let Some((w, pool)) = &*guard
            && *w == workers
        {
            return Arc::clone(pool);
        }
        let pool = Arc::new(super::lighting::pool_for_dimension(self.dimension, workers));
        *guard = Some((workers, Arc::clone(&pool)));
        pool
    }

    /// Relights every loaded chunk in `coords` using `ferrite-light`'s parallel [`LightPool`],
    /// preparing every packet before publishing the whole batch under one cache lock.
    pub fn relight_batch(&self, coords: &[(i32, i32)], workers: usize) -> anyhow::Result<usize> {
        let mut targets = Vec::with_capacity(coords.len());
        let mut seen = FxSet::default();
        for &coord in coords {
            if !seen.insert(coord) {
                continue;
            }
            let shard = self.shard(coord.0, coord.1).read();
            if shard.dirty.contains_key(&coord) || shard.ready_column(coord.0, coord.1).is_some() {
                targets.push(coord);
            }
        }
        if targets.is_empty() {
            return Ok(0);
        }
        let needed = super::lighting::expand_neighbourhoods(&targets);
        let mut snapshot = std::collections::HashMap::with_capacity(needed.len());
        for (nx, nz) in needed {
            let shard = self.shard(nx, nz).read();
            if let Some(d) = shard.dirty.get(&(nx, nz)) {
                snapshot.insert((nx, nz), Arc::clone(&d.chunk));
            } else if let Some(col) = shard.ready_column(nx, nz) {
                snapshot.insert((nx, nz), Arc::clone(&col.chunk));
            }
        }

        let pool = self.light_pool(workers);
        let relit = super::lighting::relight_batch_from_snapshot(&pool, &targets, snapshot)?;
        if relit.is_empty() {
            return Ok(0);
        }

        let encoder = Arc::clone(&self.shared_encoder.read().unwrap());
        let mut to_encode: Vec<((i32, i32), LightData, Arc<Chunk>)> =
            Vec::with_capacity(relit.len());
        for ((cx, cz), light) in relit {
            let chunk = {
                let shard = self.shard(cx, cz).read();
                if let Some(d) = shard.dirty.get(&(cx, cz)) {
                    Some(Arc::clone(&d.chunk))
                } else {
                    shard.ready_column(cx, cz).map(|col| Arc::clone(&col.chunk))
                }
            };
            if let Some(chunk) = chunk {
                to_encode.push(((cx, cz), light, chunk));
            }
        }
        if to_encode.is_empty() {
            return Ok(0);
        }
        type EncodedItem = anyhow::Result<((i32, i32), LightData, Arc<SharedFrame>)>;
        let encoded_results: Vec<EncodedItem> = if to_encode.len() < 4 || workers <= 1 {
            to_encode
                .into_iter()
                .map(|((cx, cz), light, chunk)| {
                    let frame = encode_column_packet(cx, cz, &chunk, &light, &encoder)?;
                    Ok(((cx, cz), light, frame))
                })
                .collect()
        } else {
            let n_threads = workers.clamp(1, 8).min(to_encode.len().div_ceil(2)).max(1);
            let chunk_len = to_encode.len().div_ceil(n_threads);
            std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(n_threads);
                for slice in to_encode.chunks(chunk_len) {
                    let enc = &encoder;
                    handles.push(scope.spawn(move || -> Vec<EncodedItem> {
                        slice
                            .iter()
                            .map(|((cx, cz), light, chunk)| {
                                let frame = encode_column_packet(*cx, *cz, chunk, light, enc)?;
                                Ok(((*cx, *cz), light.clone(), frame))
                            })
                            .collect()
                    }));
                }
                handles
                    .into_iter()
                    .flat_map(|h| h.join().expect("relight encode worker panicked"))
                    .collect()
            })
        };

        let mut published = 0usize;
        for item in encoded_results {
            let ((cx, cz), light, frame) = item?;
            let mut shard = self.shard(cx, cz).write();
            let entry = if let Some(d) = shard.dirty.get(&(cx, cz)) {
                Some((true, Arc::clone(&d.chunk), 0, false))
            } else {
                shard
                    .ready_column(cx, cz)
                    .map(|col| (false, Arc::clone(&col.chunk), col.biome, col.generated))
            };
            let Some((is_dirty, chunk, col_biome, generated)) = entry else {
                continue;
            };
            self.stats.encodes.fetch_add(1, Ordering::Relaxed);
            let version = self.clock.fetch_add(1, Ordering::Relaxed) + 1;
            invalidate(&mut shard, &self.pending, &self.stats, cx, cz);
            if is_dirty {
                shard.dirty.insert(
                    (cx, cz),
                    Dirty {
                        chunk,
                        light,
                        frame: Some(frame),
                        version,
                    },
                );
            } else {
                shard.entries.insert(
                    (cx, cz),
                    Entry::Ready(
                        Ok(Box::new(Column {
                            chunk,
                            light,
                            frame,
                            biome: col_biome,
                            generated,
                        })),
                        AtomicU64::new(version),
                    ),
                );
            }
            published += 1;
        }
        Ok(published)
    }

    pub fn kick_pending_relight(self: &Arc<Self>, workers: usize) {
        if !self.lighting_pool.load(Ordering::Relaxed)
            || self
                .relight_in_flight
                .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
                .is_err()
        {
            return;
        }
        let mut pending = Vec::new();
        for shard_lock in &self.shards {
            let mut shard = shard_lock.write();
            pending.extend(shard.pending_relight.drain());
        }
        if pending.is_empty() {
            self.relight_in_flight.store(false, Ordering::Release);
            return;
        }
        let targets = super::lighting::expand_neighbourhoods(&pending);
        let source = Arc::clone(self);
        spawn_chunk_gen(move || {
            if let Err(error) = source.relight_batch(&targets, workers) {
                tracing::warn!(%error, "batched lighting pool update failed");
            }
            source.relight_in_flight.store(false, Ordering::Release);
        });
    }

    /// Sets the biome of every 4x4x4 cell touched by the block box `min..=max` (`/fillbiome`).
    /// `accept` sees the cell's current biome name and decides whether it is replaced. Returns
    /// the number of cells changed and the chunks that changed; fails, changing nothing, when a
    /// chunk of the box is not loaded or the biome is unknown.
    pub fn fill_biome(
        &self,
        min: [i32; 3],
        max: [i32; 3],
        biome: &str,
        accept: &dyn Fn(&str) -> bool,
    ) -> anyhow::Result<(usize, Vec<(i32, i32)>)> {
        let id = self
            .registry
            .biome_id(biome)
            .ok_or_else(|| anyhow::anyhow!("unknown biome {biome}"))?;
        let mut shard_mask = 0u32;
        for cx in min[0].div_euclid(16)..=max[0].div_euclid(16) {
            for cz in min[2].div_euclid(16)..=max[2].div_euclid(16) {
                shard_mask |= 1u32 << shard_index(cx, cz);
            }
        }
        let mut guards: [Option<parking_lot::RwLockWriteGuard<'_, CacheShard>>; CACHE_SHARDS] =
            std::array::from_fn(|i| {
                if (shard_mask & (1u32 << i)) != 0 {
                    Some(self.shards[i].write())
                } else {
                    None
                }
            });
        let mut edited = Vec::new();
        let mut count = 0;
        for cx in min[0].div_euclid(16)..=max[0].div_euclid(16) {
            for cz in min[2].div_euclid(16)..=max[2].div_euclid(16) {
                let key = (cx, cz);
                let shard = guards[shard_index(cx, cz)]
                    .as_deref()
                    .expect("shard locked above");
                let (orig_chunk, light) = if let Some(d) = shard.dirty.get(&key) {
                    (Arc::clone(&d.chunk), &d.light)
                } else {
                    let column = shard
                        .ready_column(key.0, key.1)
                        .ok_or_else(|| anyhow::anyhow!("chunk not loaded"))?;
                    (Arc::clone(&column.chunk), &column.light)
                };
                let mut edited_chunk: Option<Arc<Chunk>> = None;
                let mut changed = 0;
                for qy in (min[1] >> 2)..=(max[1] >> 2) {
                    let section = usize::try_from((qy >> 2) + 4).ok();
                    let Some(section) = section.filter(|s| *s < orig_chunk.sections().len()) else {
                        continue;
                    };
                    for qz in (min[2] >> 2)..=(max[2] >> 2) {
                        for qx in (min[0] >> 2)..=(max[0] >> 2) {
                            if qx.div_euclid(4) != cx || qz.div_euclid(4) != cz {
                                continue;
                            }
                            let index = (((qy & 3) as usize) << 4)
                                | (((qz & 3) as usize) << 2)
                                | ((qx & 3) as usize);
                            let current = edited_chunk.as_deref().unwrap_or(&orig_chunk).sections()
                                [section]
                                .biomes()
                                .get(index);
                            if current == Some(id) {
                                continue;
                            }
                            let name = current.and_then(|c| self.registry.biome_name(c));
                            if !name.is_some_and(accept) {
                                continue;
                            }
                            let chunk = edited_chunk.get_or_insert_with(|| Arc::clone(&orig_chunk));
                            Arc::make_mut(chunk).sections_mut()[section].set_biome(index, id)?;
                            changed += 1;
                        }
                    }
                }
                if changed > 0 {
                    count += changed;
                    edited.push((
                        key,
                        edited_chunk.expect("edited chunk present"),
                        light.clone(),
                    ));
                }
            }
        }
        let encoder = Arc::clone(&self.shared_encoder.read().unwrap());
        let mut chunks = Vec::new();
        for ((x, z), chunk, light) in edited {
            self.stats.encodes.fetch_add(1, Ordering::Relaxed);
            let frame = encode_column_packet(x, z, &chunk, &light, &encoder)?;
            let version = self.clock.fetch_add(1, Ordering::Relaxed) + 1;
            let shard = guards[shard_index(x, z)]
                .as_deref_mut()
                .expect("shard locked above");
            invalidate(shard, &self.pending, &self.stats, x, z);
            shard.dirty.insert(
                (x, z),
                Dirty {
                    chunk,
                    light,
                    frame: Some(frame),
                    version,
                },
            );
            chunks.push((x, z));
        }
        Ok((count, chunks))
    }
    /// Records a modified column, with caller-supplied light, for streaming and eventual Anvil
    /// writeback. Gameplay edits go through [`Self::set_block`], which does the same bookkeeping;
    /// this exists so tests can inject a column with exact light data.
    #[cfg(test)]
    pub fn mark_modified(
        &self,
        x: i32,
        z: i32,
        chunk: ferrite_world::Chunk,
        light: &LightData,
    ) -> anyhow::Result<()> {
        self.stats.encodes.fetch_add(1, Ordering::Relaxed);
        let encoder = Arc::clone(&self.shared_encoder.read().unwrap());
        let frame = encode_column_packet(x, z, &chunk, light, &encoder)?;
        let mut shard = self.shard(x, z).write();
        anyhow::ensure!(
            self.path.is_none()
                || shard.dirty.contains_key(&(x, z))
                || shard.dirty.len() < SHARD_CACHE_LIMIT,
            "dirty chunk cache is full"
        );
        let version = self.clock.fetch_add(1, Ordering::Relaxed) + 1;
        invalidate(&mut shard, &self.pending, &self.stats, x, z);
        shard.dirty.insert(
            (x, z),
            Dirty {
                chunk: Arc::new(chunk),
                light: light.clone(),
                frame: Some(frame),
                version,
            },
        );
        Ok(())
    }
    pub async fn flush_chunk(self: &Arc<Self>, x: i32, z: i32) -> anyhow::Result<()> {
        if self.path.is_none() && self.fworld.is_none() {
            return Ok(());
        }
        let _guard = self.flush_lock.lock().await;
        self.flush_chunk_locked(x, z).await
    }
    /// [`Self::flush_chunk`] for a caller that already holds `flush_lock`.
    async fn flush_chunk_locked(self: &Arc<Self>, x: i32, z: i32) -> anyhow::Result<()> {
        // A generated column has no dirty entry: it is still cached and has to reach disk like
        // a modified one. `dirty_version` distinguishes the two cases for the cleanup below.
        let item = {
            let shard = self.shard(x, z).read();
            if let Some(d) = shard.dirty.get(&(x, z)) {
                Some((Arc::clone(&d.chunk), d.light.clone(), Some(d.version)))
            } else {
                shard
                    .ready_column(x, z)
                    .filter(|col| col.generated)
                    .map(|col| (Arc::clone(&col.chunk), col.light.clone(), None))
            }
        };
        let Some((chunk, light, dirty_version)) = item else {
            return Ok(());
        };
        let source = Arc::clone(self);
        tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
            let bytes =
                serialize_column_nbt(x, z, &chunk, &light, source.dimension, &source.registry)?;
            if let Some(fworld) = &source.fworld {
                fworld.world.write().unwrap().insert_raw(x, z, &bytes)?;
                fworld.has_chunks.store(true, Ordering::Release);
                fworld.dirty.store(true, Ordering::Release);
            } else if let Some(path) = &source.path {
                let dir = path.join(source.dimension.region_dir());
                std::fs::create_dir_all(&dir)?;
                let rx = x.div_euclid(32);
                let rz = z.div_euclid(32);
                let region = RegionFile::open(dir.join(format!("r.{rx}.{rz}.mca")), rx, rz)?;
                region.write_chunk(x, z, &bytes, source.region_compression)?;
            }
            Ok(())
        })
        .await??;
        let mut shard = self.shard(x, z).write();
        match dirty_version {
            Some(version) => {
                if shard
                    .dirty
                    .get(&(x, z))
                    .is_some_and(|d| d.version == version)
                    && let Some(flushed) = shard.dirty.remove(&(x, z))
                {
                    let frame = match flushed.frame {
                        Some(f) => f,
                        None => {
                            let encoder = Arc::clone(&self.shared_encoder.read().unwrap());
                            self.stats.encodes.fetch_add(1, Ordering::Relaxed);
                            encode_column_packet(x, z, &flushed.chunk, &flushed.light, &encoder)?
                        }
                    };
                    let hint = self.biome_hint.load(Ordering::Relaxed);
                    let now = self.clock.fetch_add(1, Ordering::Relaxed) + 1;
                    shard.entries.insert(
                        (x, z),
                        Entry::Ready(
                            Ok(Box::new(Column {
                                chunk: flushed.chunk,
                                light: flushed.light,
                                frame,
                                biome: hint,
                                generated: false,
                            })),
                            AtomicU64::new(now),
                        ),
                    );
                }
            }
            None => {
                if let Some(Entry::Ready(Ok(column), _)) = shard.entries.get_mut(&(x, z)) {
                    column.generated = false;
                }
            }
        }
        Ok(())
    }
    /// Saves every pending column. Columns are serialized and compressed across CPU cores in
    /// parallel, then committed per region file (up to [`FLUSH_PARALLELISM`] concurrent region
    /// files) with one header write per `.mca` file, or in one atomic `.fworld` disk flush.
    /// [PATCH NOTE: ASYNC-AUTOSAVE-OFFLOAD] Runs `flush_all` on a detached background task so
    /// periodic 60s autosaves never stall the coordinator tick loop.
    pub fn spawn_background_flush(self: &Arc<Self>) -> tokio::task::JoinHandle<anyhow::Result<()>> {
        let this = Arc::clone(self);
        tokio::spawn(async move { this.flush_all().await })
    }

    pub async fn flush_all(self: &Arc<Self>) -> anyhow::Result<()> {
        if self.path.is_none() && self.fworld.is_none() {
            return Ok(());
        }
        let _guard = self.flush_lock.lock().await;
        if let Some(fworld) = &self.fworld {
            loop {
                type PendingBatchItem = (i32, i32, Arc<Chunk>, LightData, Option<u64>);
                let batch: Vec<PendingBatchItem> = {
                    let mut items = Vec::new();
                    let mut seen = FxSet::default();
                    for shard_lock in &self.shards {
                        let shard = shard_lock.read();
                        for (&(x, z), d) in &shard.dirty {
                            seen.insert((x, z));
                            items.push((
                                x,
                                z,
                                Arc::clone(&d.chunk),
                                d.light.clone(),
                                Some(d.version),
                            ));
                        }
                        for (&(x, z), entry) in &shard.entries {
                            if let Entry::Ready(Ok(column), _) = entry
                                && column.generated
                                && seen.insert((x, z))
                            {
                                items.push((
                                    x,
                                    z,
                                    Arc::clone(&column.chunk),
                                    column.light.clone(),
                                    None,
                                ));
                            }
                        }
                    }
                    items
                };
                if batch.is_empty() {
                    if fworld.dirty.swap(false, Ordering::AcqRel) {
                        let store = Arc::clone(fworld);
                        let res = tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
                            store
                                .world
                                .write()
                                .unwrap()
                                .write_file_atomic(&store.blob_path)?;
                            Ok(())
                        })
                        .await;
                        match res {
                            Ok(Ok(())) => {}
                            Ok(Err(err)) => {
                                fworld.dirty.store(true, Ordering::Release);
                                return Err(err);
                            }
                            Err(join_err) => {
                                fworld.dirty.store(true, Ordering::Release);
                                return Err(join_err.into());
                            }
                        }
                    }
                    return Ok(());
                }
                let versions: Vec<(i32, i32, Option<u64>)> =
                    batch.iter().map(|&(x, z, _, _, ver)| (x, z, ver)).collect();
                let source = Arc::clone(self);
                let store = Arc::clone(fworld);
                tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
                    let workers = std::thread::available_parallelism()
                        .map(|n| n.get())
                        .unwrap_or(1)
                        .min(batch.len())
                        .max(1);
                    let raw_entries: Vec<((i32, i32), Vec<u8>)> = if workers <= 1 || batch.len() < 4
                    {
                        let mut out = Vec::with_capacity(batch.len());
                        for (x, z, chunk, light, _) in &batch {
                            let bytes = serialize_column_nbt(
                                *x,
                                *z,
                                chunk,
                                light,
                                source.dimension,
                                &source.registry,
                            )?;
                            out.push(((*x, *z), bytes));
                        }
                        out
                    } else {
                        type NbtBatchResult = anyhow::Result<Vec<((i32, i32), Vec<u8>)>>;
                        let chunk_size = batch.len().div_ceil(workers);
                        let mut results: Vec<NbtBatchResult> =
                            (0..batch.len().div_ceil(chunk_size))
                                .map(|_| Ok(Vec::new()))
                                .collect();
                        std::thread::scope(|s| {
                            for (slot, slice) in results.iter_mut().zip(batch.chunks(chunk_size)) {
                                let reg = &source.registry;
                                let dim = source.dimension;
                                s.spawn(move || {
                                    let mut local = Vec::with_capacity(slice.len());
                                    for (x, z, chunk, light, _) in slice {
                                        match serialize_column_nbt(*x, *z, chunk, light, dim, reg) {
                                            Ok(bytes) => local.push(((*x, *z), bytes)),
                                            Err(e) => {
                                                *slot = Err(e);
                                                return;
                                            }
                                        }
                                    }
                                    *slot = Ok(local);
                                });
                            }
                        });
                        let mut out = Vec::with_capacity(batch.len());
                        for res in results {
                            out.extend(res?);
                        }
                        out
                    };
                    store
                        .world
                        .write()
                        .unwrap()
                        .insert_raw_batch(&raw_entries)?;
                    if !raw_entries.is_empty() {
                        store.has_chunks.store(true, Ordering::Release);
                    }
                    store.dirty.store(true, Ordering::Release);
                    Ok(())
                })
                .await??;
                let hint = self.biome_hint.load(Ordering::Relaxed);
                for (x, z, dirty_version) in versions {
                    let mut shard = self.shard(x, z).write();
                    match dirty_version {
                        Some(version) => {
                            if shard
                                .dirty
                                .get(&(x, z))
                                .is_some_and(|d| d.version == version)
                                && let Some(flushed) = shard.dirty.remove(&(x, z))
                            {
                                let frame = match flushed.frame {
                                    Some(f) => f,
                                    None => {
                                        let encoder =
                                            Arc::clone(&self.shared_encoder.read().unwrap());
                                        self.stats.encodes.fetch_add(1, Ordering::Relaxed);
                                        encode_column_packet(
                                            x,
                                            z,
                                            &flushed.chunk,
                                            &flushed.light,
                                            &encoder,
                                        )?
                                    }
                                };
                                let now = self.clock.fetch_add(1, Ordering::Relaxed) + 1;
                                shard.entries.insert(
                                    (x, z),
                                    Entry::Ready(
                                        Ok(Box::new(Column {
                                            chunk: flushed.chunk,
                                            light: flushed.light,
                                            frame,
                                            biome: hint,
                                            generated: false,
                                        })),
                                        AtomicU64::new(now),
                                    ),
                                );
                            }
                        }
                        None => {
                            if let Some(Entry::Ready(Ok(column), _)) =
                                shard.entries.get_mut(&(x, z))
                            {
                                column.generated = false;
                            }
                        }
                    }
                }
            }
        }
        let Some(base_path) = self.path.clone() else {
            return Ok(());
        };
        loop {
            type PendingBatchItem = (i32, i32, Arc<Chunk>, LightData, Option<u64>);
            let batch: Vec<PendingBatchItem> = {
                let mut items = Vec::new();
                let mut seen = FxSet::default();
                for shard_lock in &self.shards {
                    let shard = shard_lock.read();
                    for (&(x, z), d) in &shard.dirty {
                        seen.insert((x, z));
                        items.push((x, z, Arc::clone(&d.chunk), d.light.clone(), Some(d.version)));
                    }
                    for (&(x, z), entry) in &shard.entries {
                        if let Entry::Ready(Ok(column), _) = entry
                            && column.generated
                            && seen.insert((x, z))
                        {
                            items.push((
                                x,
                                z,
                                Arc::clone(&column.chunk),
                                column.light.clone(),
                                None,
                            ));
                        }
                    }
                }
                items
            };
            if batch.is_empty() {
                return Ok(());
            }
            let versions: Vec<(i32, i32, Option<u64>)> =
                batch.iter().map(|&(x, z, _, _, ver)| (x, z, ver)).collect();
            let source = Arc::clone(self);
            let dir = base_path.join(self.dimension.region_dir());
            tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
                std::fs::create_dir_all(&dir)?;
                let compression = source.region_compression;
                let workers = std::thread::available_parallelism()
                    .map(|n| n.get())
                    .unwrap_or(1)
                    .min(batch.len())
                    .max(1);
                let compressed_entries: Vec<(i32, i32, Vec<u8>)> = if workers <= 1
                    || batch.len() < 4
                {
                    let mut out = Vec::with_capacity(batch.len());
                    for (x, z, chunk, light, _) in &batch {
                        let nbt = serialize_column_nbt(
                            *x,
                            *z,
                            chunk,
                            light,
                            source.dimension,
                            &source.registry,
                        )?;
                        let comp = RegionFile::compress_chunk(&nbt, compression)?;
                        out.push((*x, *z, comp));
                    }
                    out
                } else {
                    type CompResult = anyhow::Result<Vec<(i32, i32, Vec<u8>)>>;
                    let chunk_size = batch.len().div_ceil(workers);
                    let mut results: Vec<CompResult> = (0..batch.len().div_ceil(chunk_size))
                        .map(|_| Ok(Vec::new()))
                        .collect();
                    std::thread::scope(|s| {
                        for (slot, slice) in results.iter_mut().zip(batch.chunks(chunk_size)) {
                            let reg = &source.registry;
                            let dim = source.dimension;
                            s.spawn(move || {
                                let mut local = Vec::with_capacity(slice.len());
                                for (x, z, chunk, light, _) in slice {
                                    let res = serialize_column_nbt(*x, *z, chunk, light, dim, reg)
                                        .and_then(|nbt| {
                                            RegionFile::compress_chunk(&nbt, compression)
                                                .map_err(Into::into)
                                        });
                                    match res {
                                        Ok(comp) => local.push((*x, *z, comp)),
                                        Err(e) => {
                                            *slot = Err(e);
                                            return;
                                        }
                                    }
                                }
                                *slot = Ok(local);
                            });
                        }
                    });
                    let mut out = Vec::with_capacity(batch.len());
                    for res in results {
                        out.extend(res?);
                    }
                    out
                };

                type CompressedEntry = (i32, i32, Vec<u8>);
                let mut groups: FxMap<(i32, i32), Vec<CompressedEntry>> = FxMap::default();
                for (x, z, comp) in compressed_entries {
                    groups
                        .entry((x.div_euclid(32), z.div_euclid(32)))
                        .or_default()
                        .push((x, z, comp));
                }
                let groups_vec: Vec<_> = groups.into_iter().collect();
                if groups_vec.len() <= 1 {
                    for ((rx, rz), entries) in groups_vec {
                        let region =
                            RegionFile::open(dir.join(format!("r.{rx}.{rz}.mca")), rx, rz)?;
                        region.write_compressed_batch(&entries, compression)?;
                    }
                } else {
                    let region_workers = groups_vec.len().clamp(1, FLUSH_PARALLELISM);
                    let group_chunk_size = groups_vec.len().div_ceil(region_workers);
                    let mut write_errs: Vec<anyhow::Result<()>> =
                        (0..groups_vec.len().div_ceil(group_chunk_size))
                            .map(|_| Ok(()))
                            .collect();
                    std::thread::scope(|s| {
                        for (slot, slice) in write_errs
                            .iter_mut()
                            .zip(groups_vec.chunks(group_chunk_size))
                        {
                            let dir = &dir;
                            s.spawn(move || {
                                for ((rx, rz), entries) in slice {
                                    let res = RegionFile::open(
                                        dir.join(format!("r.{rx}.{rz}.mca")),
                                        *rx,
                                        *rz,
                                    )
                                    .and_then(|region| {
                                        region.write_compressed_batch(entries, compression)
                                    });
                                    if let Err(e) = res {
                                        *slot = Err(e.into());
                                        return;
                                    }
                                }
                            });
                        }
                    });
                    for res in write_errs {
                        res?;
                    }
                }
                Ok(())
            })
            .await??;

            let hint = self.biome_hint.load(Ordering::Relaxed);
            for (x, z, dirty_version) in versions {
                let mut shard = self.shard(x, z).write();
                match dirty_version {
                    Some(version) => {
                        if shard
                            .dirty
                            .get(&(x, z))
                            .is_some_and(|d| d.version == version)
                            && let Some(flushed) = shard.dirty.remove(&(x, z))
                        {
                            let frame = match flushed.frame {
                                Some(f) => f,
                                None => {
                                    let encoder = Arc::clone(&self.shared_encoder.read().unwrap());
                                    self.stats.encodes.fetch_add(1, Ordering::Relaxed);
                                    encode_column_packet(
                                        x,
                                        z,
                                        &flushed.chunk,
                                        &flushed.light,
                                        &encoder,
                                    )?
                                }
                            };
                            let now = self.clock.fetch_add(1, Ordering::Relaxed) + 1;
                            shard.entries.insert(
                                (x, z),
                                Entry::Ready(
                                    Ok(Box::new(Column {
                                        chunk: flushed.chunk,
                                        light: flushed.light,
                                        frame,
                                        biome: hint,
                                        generated: false,
                                    })),
                                    AtomicU64::new(now),
                                ),
                            );
                        }
                    }
                    None => {
                        if let Some(Entry::Ready(Ok(column), _)) = shard.entries.get_mut(&(x, z)) {
                            column.generated = false;
                        }
                    }
                }
            }
        }
    }
    /// Flush after callers have stopped scheduling loads and mutations for this source.
    /// Existing background loads are allowed to finish before generated columns are saved.
    pub async fn flush_quiesced(self: &Arc<Self>) -> anyhow::Result<()> {
        loop {
            let notified = self.pending_done.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.pending.load(Ordering::Acquire) == 0 {
                break;
            }
            notified.await;
        }
        self.flush_all().await
    }
    /// Encoded `level_chunk_with_light` body for `(x, z)`, starting a
    /// background load on first use. `None` means the chunk is still loading.
    pub fn get(self: &Arc<Self>, x: i32, z: i32, biome: i32) -> Option<Result<Arc<[u8]>, String>> {
        match self.lookup(x, z, biome) {
            Lookup::Ready(frame) => Some(Ok(Arc::clone(&frame.raw))),
            Lookup::Failed(error) => Some(Err(error)),
            Lookup::Loading => None,
        }
    }
    /// Pre-compressed `SharedFrame` for `(x, z)`, starting a background load on first use.
    /// Allows all players receiving this chunk to share the same pre-compressed wire frame.
    pub fn get_frame(
        self: &Arc<Self>,
        x: i32,
        z: i32,
        biome: i32,
    ) -> Option<Result<Arc<SharedFrame>, String>> {
        match self.lookup(x, z, biome) {
            Lookup::Ready(frame) => Some(Ok(frame)),
            Lookup::Failed(error) => Some(Err(error)),
            Lookup::Loading => None,
        }
    }

    /// Batched version of [`Self::get_frame`] for chunk streaming (`chunks_tick`).
    ///
    /// Groups `coords` by cache shard to acquire at most one shared read lock per non-empty
    /// shard and performs a single atomic clock/stats update per batch instead of per chunk,
    /// while preserving exact spiral order and `require_first` semantics.
    pub fn get_frames_batch(
        self: &Arc<Self>,
        coords: &[(i32, i32)],
        max_count: usize,
        biome: i32,
        require_first: bool,
        out: &mut Vec<BatchFrameEntry>,
    ) {
        if coords.is_empty() || max_count == 0 {
            return;
        }
        let flat_mode = self.terrain.is_none();
        self.biome_hint.store(biome, Ordering::Relaxed);

        enum FastSlot {
            Slow,
            Loading,
            Ready(Arc<SharedFrame>),
            Failed(String),
        }

        type BatchItem = (u32, (i32, i32));
        thread_local! {
            static FRAME_BUCKETS: std::cell::RefCell<[Vec<BatchItem>; CACHE_SHARDS]> =
                std::cell::RefCell::new(std::array::from_fn(|_| Vec::new()));
            static FRAME_SLOTS: std::cell::RefCell<Vec<FastSlot>> =
                const { std::cell::RefCell::new(Vec::new()) };
        }

        let now = self.clock.fetch_add(1, Ordering::Relaxed) + 1;
        let mut fast_lookups = 0u64;
        let mut fast_hits = 0u64;

        FRAME_BUCKETS.with(|b_cell| {
            let mut buckets = b_cell.borrow_mut();
            for b in buckets.iter_mut() {
                b.clear();
            }
            for (idx, &(x, z)) in coords.iter().enumerate() {
                buckets[shard_index(x, z)].push((idx as u32, (x, z)));
            }

            FRAME_SLOTS.with(|s_cell| {
                let mut slots = s_cell.borrow_mut();
                slots.clear();
                slots.resize_with(coords.len(), || FastSlot::Slow);

                for (si, bucket) in buckets.iter().enumerate() {
                    if bucket.is_empty() {
                        continue;
                    }
                    let shard = self.shards[si].read();
                    for &(ord, key) in bucket {
                        let slot = &mut slots[ord as usize];
                        if let Some(dirty) = shard.dirty.get(&key) {
                            if let Some(frame) = &dirty.frame {
                                *slot = FastSlot::Ready(Arc::clone(frame));
                                fast_lookups += 1;
                                fast_hits += 1;
                            }
                        } else if let Some(entry) = shard.entries.get(&key) {
                            match entry {
                                Entry::Pending { biome: b, .. } if !flat_mode || *b == biome => {
                                    *slot = FastSlot::Loading;
                                    fast_lookups += 1;
                                }
                                Entry::Ready(data, used) => match data {
                                    Ok(column) if !flat_mode || column.biome == biome => {
                                        used.store(now, Ordering::Relaxed);
                                        *slot = FastSlot::Ready(Arc::clone(&column.frame));
                                        fast_lookups += 1;
                                        fast_hits += 1;
                                    }
                                    Ok(_) => {}
                                    Err(error) => {
                                        used.store(now, Ordering::Relaxed);
                                        *slot = FastSlot::Failed(error.clone());
                                        fast_lookups += 1;
                                        fast_hits += 1;
                                    }
                                },
                                _ => {}
                            }
                        }
                    }
                }

                if fast_lookups > 0 {
                    let prev = self
                        .stats
                        .lookups
                        .fetch_add(fast_lookups, Ordering::Relaxed);
                    if (prev + fast_lookups) / CACHE_LOG_INTERVAL > prev / CACHE_LOG_INTERVAL {
                        let stats = self.cache_stats();
                        tracing::debug!(
                            lookups = stats.lookups,
                            hits = stats.hits,
                            hit_rate = stats.hit_rate(),
                            encodes = stats.encodes,
                            invalidations = stats.invalidations,
                            "chunk packet cache"
                        );
                    }
                }
                if fast_hits > 0 {
                    self.stats.hits.fetch_add(fast_hits, Ordering::Relaxed);
                }

                for (idx, slot) in slots.iter_mut().enumerate() {
                    if out.len() >= max_count {
                        break;
                    }
                    let (x, z) = coords[idx];
                    match std::mem::replace(slot, FastSlot::Slow) {
                        FastSlot::Ready(frame) => {
                            out.push((idx, x, z, Ok(frame)));
                        }
                        FastSlot::Failed(error) => {
                            out.push((idx, x, z, Err(error)));
                            break;
                        }
                        FastSlot::Loading => {
                            if idx == 0 && require_first {
                                break;
                            }
                        }
                        FastSlot::Slow => match self.lookup(x, z, biome) {
                            Lookup::Ready(frame) => out.push((idx, x, z, Ok(frame))),
                            Lookup::Failed(error) => {
                                out.push((idx, x, z, Err(error)));
                                break;
                            }
                            Lookup::Loading => {
                                if idx == 0 && require_first {
                                    break;
                                }
                            }
                        },
                    }
                }
                slots.clear();
            });
        });
    }
    /// Ensure `(x, z)` is being loaded without copying its packet. Prefetching
    /// must not go through [`Self::get`]: that copied the whole body for every
    /// player while holding the cache lock, only to throw it away.
    /// Queue a background load if the chunk is not already ready or loading.
    /// Returns `true` when the chunk is already ready/failed, `false` when still loading.
    pub fn prefetch(self: &Arc<Self>, x: i32, z: i32, biome: i32) -> bool {
        !matches!(self.lookup(x, z, biome), Lookup::Loading)
    }

    /// Prefetch a slice of chunks, grouping cache misses into 4-chunk worker batches
    /// so `EvalCache`, `GEN_BLOCKS`, and `shared_encoder` stay hot per worker thread.
    /// Returns `true` if any chunk in `coords` is already ready or failed.
    pub fn prefetch_batch(self: &Arc<Self>, coords: &[(i32, i32)], biome: i32) -> (bool, usize) {
        if coords.is_empty() {
            return (false, 0);
        }
        // At the global in-flight cap, walking `coords` only takes a shard write lock per
        // miss and cannot start any work. Return before the shard passes so a crowded join
        // storm cannot turn the region tick into a lock convoy; the caller keeps its
        // watermark at this coordinate and retries on the next tick.
        if self.pending.load(Ordering::Relaxed) >= PENDING_LIMIT {
            return (false, 0);
        }
        let mut any_ready = false;
        // Leading coordinates the source handled (ready, already loading, or newly queued).
        // `chunks_tick` advances its prefetch watermark by exactly this many entries, so a
        // cap refusal is retried from the same coordinate instead of being skipped.
        let mut accepted = coords.len();
        let mut batch_hits = 0u64;
        let mut to_spawn: Vec<((i32, i32), u64)> = Vec::new();
        let flat_mode = self.terrain.is_none();

        let prev_lookups = self
            .stats
            .lookups
            .fetch_add(coords.len() as u64, Ordering::Relaxed);
        if (prev_lookups + coords.len() as u64) / CACHE_LOG_INTERVAL
            > prev_lookups / CACHE_LOG_INTERVAL
        {
            let stats = self.cache_stats();
            tracing::debug!(
                lookups = stats.lookups,
                hits = stats.hits,
                hit_rate = stats.hit_rate(),
                encodes = stats.encodes,
                invalidations = stats.invalidations,
                "chunk packet cache"
            );
        }
        self.biome_hint.store(biome, Ordering::Relaxed);

        type PrefetchItem = (u32, (i32, i32));
        thread_local! {
            static PREFETCH_BUCKETS: std::cell::RefCell<[Vec<PrefetchItem>; CACHE_SHARDS]> =
                std::cell::RefCell::new(std::array::from_fn(|_| Vec::new()));
            static PREFETCH_MISSES: std::cell::RefCell<Vec<PrefetchItem>> =
                const { std::cell::RefCell::new(Vec::new()) };
        }

        let read_now = self.clock.fetch_add(1, Ordering::Relaxed) + 1;
        let mut to_spawn_ordered: Vec<(u32, (i32, i32), u64)> = Vec::new();

        PREFETCH_BUCKETS.with(|b_cell| {
            let mut buckets = b_cell.borrow_mut();
            for b in buckets.iter_mut() {
                b.clear();
            }
            for (idx, &(x, z)) in coords.iter().enumerate() {
                buckets[shard_index(x, z)].push((idx as u32, (x, z)));
            }

            PREFETCH_MISSES.with(|m_cell| {
                let mut misses = m_cell.borrow_mut();
                misses.clear();

                // Pass 1: at most 1 shared read lock per non-empty shard.
                for (si, bucket) in buckets.iter().enumerate() {
                    if bucket.is_empty() {
                        continue;
                    }
                    let shard = self.shards[si].read();
                    for &(ord, key) in bucket {
                        if shard.dirty.contains_key(&key) {
                            batch_hits += 1;
                            any_ready = true;
                            continue;
                        }
                        if let Some(entry) = shard.entries.get(&key) {
                            match entry {
                                Entry::Pending { biome: b, .. } if !flat_mode || *b == biome => {
                                    continue;
                                }
                                Entry::Ready(data, used) => match data {
                                    Ok(column) if !flat_mode || column.biome == biome => {
                                        used.store(read_now, Ordering::Relaxed);
                                        batch_hits += 1;
                                        any_ready = true;
                                        continue;
                                    }
                                    Ok(_) => {}
                                    Err(_) => {
                                        used.store(read_now, Ordering::Relaxed);
                                        batch_hits += 1;
                                        any_ready = true;
                                        continue;
                                    }
                                },
                                _ => {}
                            }
                        }
                        misses.push((ord, key));
                    }
                }

                if misses.is_empty() {
                    return;
                }

                // Preserve caller's spiral priority order when `PENDING_LIMIT` caps new spawns.
                misses.sort_unstable_by_key(|&(ord, _)| ord);
                for b in buckets.iter_mut() {
                    b.clear();
                }
                for &(ord, key) in misses.iter() {
                    buckets[shard_index(key.0, key.1)].push((ord, key));
                }

                // Pass 2: at most 1 exclusive write lock per shard that actually had misses.
                // Iterate in spiral order only if we are close to `PENDING_LIMIT`, otherwise
                // batch per shard in one lock acquisition.
                if self.pending.load(Ordering::Relaxed) + misses.len() <= PENDING_LIMIT {
                    for (si, bucket) in buckets.iter().enumerate() {
                        if bucket.is_empty() {
                            continue;
                        }
                        let mut shard = self.shards[si].write();
                        let base_ver =
                            self.clock.fetch_add(bucket.len() as u64, Ordering::Relaxed) + 1;
                        let mut new_pending = 0usize;
                        for (offset, &(ord, key)) in bucket.iter().enumerate() {
                            let ver = base_ver + offset as u64;
                            if shard.dirty.contains_key(&key) {
                                batch_hits += 1;
                                any_ready = true;
                                continue;
                            }
                            let mut replacing_pending = false;
                            let mut skip = false;
                            if let Some(entry) = shard.entries.get(&key) {
                                match entry {
                                    Entry::Pending { biome: b, .. } => {
                                        if !flat_mode || *b == biome {
                                            skip = true;
                                        } else {
                                            replacing_pending = true;
                                        }
                                    }
                                    Entry::Ready(data, used) => match data {
                                        Ok(column) if !flat_mode || column.biome == biome => {
                                            used.store(ver, Ordering::Relaxed);
                                            batch_hits += 1;
                                            any_ready = true;
                                            skip = true;
                                        }
                                        Ok(_) => {}
                                        Err(_) => {
                                            used.store(ver, Ordering::Relaxed);
                                            batch_hits += 1;
                                            any_ready = true;
                                            skip = true;
                                        }
                                    },
                                }
                            }
                            if skip {
                                continue;
                            }
                            if !replacing_pending
                                && self.pending.load(Ordering::Relaxed) + new_pending
                                    >= PENDING_LIMIT
                            {
                                accepted = accepted.min(ord as usize);
                                continue;
                            }
                            if shard.entries.len() >= SHARD_CACHE_LIMIT {
                                let mut ready: Vec<_> = shard
                                    .entries
                                    .iter()
                                    .filter_map(|(k, v)| match v {
                                        Entry::Ready(_, used) => {
                                            Some((used.load(Ordering::Relaxed), *k))
                                        }
                                        Entry::Pending { .. } => None,
                                    })
                                    .collect();
                                if ready.is_empty() {
                                    continue;
                                }
                                let batch = EVICT_BATCH.max(1).min(ready.len());
                                ready.select_nth_unstable(batch - 1);
                                for (_, k) in &ready[..batch] {
                                    shard.entries.remove(k);
                                }
                            }
                            shard.entries.insert(
                                key,
                                Entry::Pending {
                                    version: ver,
                                    biome,
                                },
                            );
                            if !replacing_pending {
                                new_pending += 1;
                            }
                            to_spawn_ordered.push((ord, key, ver));
                        }
                        if new_pending > 0 {
                            self.pending.fetch_add(new_pending, Ordering::Relaxed);
                        }
                    }
                } else {
                    for &(ord, key) in misses.iter() {
                        let mut shard = self.shard(key.0, key.1).write();
                        let now = self.clock.fetch_add(1, Ordering::Relaxed) + 1;
                        if shard.dirty.contains_key(&key) {
                            batch_hits += 1;
                            any_ready = true;
                            continue;
                        }
                        let mut replacing_pending = false;
                        let mut skip = false;
                        if let Some(entry) = shard.entries.get(&key) {
                            match entry {
                                Entry::Pending { biome: b, .. } => {
                                    if !flat_mode || *b == biome {
                                        skip = true;
                                    } else {
                                        replacing_pending = true;
                                    }
                                }
                                Entry::Ready(data, used) => match data {
                                    Ok(column) if !flat_mode || column.biome == biome => {
                                        used.store(now, Ordering::Relaxed);
                                        batch_hits += 1;
                                        any_ready = true;
                                        skip = true;
                                    }
                                    Ok(_) => {}
                                    Err(_) => {
                                        used.store(now, Ordering::Relaxed);
                                        batch_hits += 1;
                                        any_ready = true;
                                        skip = true;
                                    }
                                },
                            }
                        }
                        if skip {
                            continue;
                        }
                        if !replacing_pending
                            && self.pending.load(Ordering::Relaxed) >= PENDING_LIMIT
                        {
                            accepted = accepted.min(ord as usize);
                            break;
                        }
                        if shard.entries.len() >= SHARD_CACHE_LIMIT {
                            let mut ready: Vec<_> = shard
                                .entries
                                .iter()
                                .filter_map(|(k, v)| match v {
                                    Entry::Ready(_, used) => {
                                        Some((used.load(Ordering::Relaxed), *k))
                                    }
                                    Entry::Pending { .. } => None,
                                })
                                .collect();
                            if ready.is_empty() {
                                continue;
                            }
                            let batch = EVICT_BATCH.max(1).min(ready.len());
                            ready.select_nth_unstable(batch - 1);
                            for (_, k) in &ready[..batch] {
                                shard.entries.remove(k);
                            }
                        }
                        shard.entries.insert(
                            key,
                            Entry::Pending {
                                version: now,
                                biome,
                            },
                        );
                        if !replacing_pending {
                            self.pending.fetch_add(1, Ordering::Relaxed);
                        }
                        to_spawn_ordered.push((ord, key, now));
                    }
                }
            });
        });

        to_spawn_ordered.sort_unstable_by_key(|&(ord, _, _)| ord);
        to_spawn.extend(to_spawn_ordered.into_iter().map(|(_, key, ver)| (key, ver)));

        if batch_hits > 0 {
            self.stats.hits.fetch_add(batch_hits, Ordering::Relaxed);
        }

        // Dispatch the first 9 chunks (spawn chunk + immediate 3x3 ring) individually so the
        // player's standing chunk finishes as fast as possible without waiting on a 4-chunk batch.
        let solo = to_spawn.len().min(9);
        for &(key, request) in &to_spawn[..solo] {
            let source = Arc::clone(self);
            spawn_chunk_gen(move || {
                let encoder = Arc::clone(&source.shared_encoder.read().unwrap());
                let (x, z) = key;
                let result = load_or_generate_column(&source, x, z, biome, &encoder);
                let mut shard = source.shard(x, z).write();
                let now = source.clock.fetch_add(1, Ordering::Relaxed) + 1;
                if matches!(
                    shard.entries.get(&(x, z)),
                    Some(Entry::Pending { version, .. }) if *version == request
                ) {
                    shard.entries.insert(
                        (x, z),
                        Entry::Ready(result.map(Box::new), AtomicU64::new(now)),
                    );
                    source.pending.fetch_sub(1, Ordering::Release);
                }
                drop(shard);
                source.pending_done.notify_waiters();
            });
        }
        for batch in to_spawn[solo..].chunks(4) {
            let source = Arc::clone(self);
            let batch_vec: Vec<((i32, i32), u64)> = batch.to_vec();
            spawn_chunk_gen(move || {
                let encoder = Arc::clone(&source.shared_encoder.read().unwrap());
                for ((x, z), request) in batch_vec {
                    let result = load_or_generate_column(&source, x, z, biome, &encoder);
                    let mut shard = source.shard(x, z).write();
                    let now = source.clock.fetch_add(1, Ordering::Relaxed) + 1;
                    if matches!(
                        shard.entries.get(&(x, z)),
                        Some(Entry::Pending { version, .. }) if *version == request
                    ) {
                        shard.entries.insert(
                            (x, z),
                            Entry::Ready(result.map(Box::new), AtomicU64::new(now)),
                        );
                        source.pending.fetch_sub(1, Ordering::Release);
                    }
                    drop(shard);
                }
                source.pending_done.notify_waiters();
            });
        }

        (any_ready, accepted)
    }
    fn lookup(self: &Arc<Self>, x: i32, z: i32, biome: i32) -> Lookup {
        let key = (x, z);
        let flat_mode = self.terrain.is_none();
        let lookups = self.stats.lookups.fetch_add(1, Ordering::Relaxed) + 1;
        if lookups.is_multiple_of(CACHE_LOG_INTERVAL) {
            let stats = self.cache_stats();
            tracing::debug!(
                lookups = stats.lookups,
                hits = stats.hits,
                hit_rate = stats.hit_rate(),
                encodes = stats.encodes,
                invalidations = stats.invalidations,
                "chunk packet cache"
            );
        }
        self.biome_hint.store(biome, Ordering::Relaxed);
        let shard_lock = self.shard(x, z);
        // Fast path: shared read lock for cache hits and already-pending loads.
        {
            let shard = shard_lock.read();
            let now = self.clock.fetch_add(1, Ordering::Relaxed) + 1;
            if let Some(dirty) = shard.dirty.get(&key) {
                if let Some(frame) = &dirty.frame {
                    self.stats.hits.fetch_add(1, Ordering::Relaxed);
                    return Lookup::Ready(Arc::clone(frame));
                }
            } else if let Some(entry) = shard.entries.get(&key) {
                match entry {
                    Entry::Pending { biome: b, .. } => {
                        if !flat_mode || *b == biome {
                            return Lookup::Loading;
                        }
                    }
                    Entry::Ready(data, used) => match data {
                        Ok(column) if !flat_mode || column.biome == biome => {
                            used.store(now, Ordering::Relaxed);
                            self.stats.hits.fetch_add(1, Ordering::Relaxed);
                            return Lookup::Ready(Arc::clone(&column.frame));
                        }
                        Ok(_) => {}
                        Err(error) => {
                            used.store(now, Ordering::Relaxed);
                            self.stats.hits.fetch_add(1, Ordering::Relaxed);
                            return Lookup::Failed(error.clone());
                        }
                    },
                }
            }
        }
        // Slow path: exclusive shard write lock for cache misses or unencoded dirty entries.
        let mut shard = shard_lock.write();
        let now = self.clock.fetch_add(1, Ordering::Relaxed) + 1;
        if let Some(dirty) = shard.dirty.get_mut(&key) {
            if let Some(frame) = &dirty.frame {
                self.stats.hits.fetch_add(1, Ordering::Relaxed);
                return Lookup::Ready(Arc::clone(frame));
            }
            let encoder = Arc::clone(&self.shared_encoder.read().unwrap());
            return match encode_column_packet(x, z, &dirty.chunk, &dirty.light, &encoder) {
                Ok(frame) => {
                    self.stats.encodes.fetch_add(1, Ordering::Relaxed);
                    self.stats.hits.fetch_add(1, Ordering::Relaxed);
                    dirty.frame = Some(Arc::clone(&frame));
                    Lookup::Ready(frame)
                }
                Err(error) => Lookup::Failed(format!("{error:#}")),
            };
        }
        let mut replacing_pending = false;
        if let Some(entry) = shard.entries.get(&key) {
            match entry {
                Entry::Pending { biome: b, .. } => {
                    if !flat_mode || *b == biome {
                        return Lookup::Loading;
                    }
                    replacing_pending = true;
                }
                Entry::Ready(data, used) => match data {
                    Ok(column) if !flat_mode || column.biome == biome => {
                        used.store(now, Ordering::Relaxed);
                        self.stats.hits.fetch_add(1, Ordering::Relaxed);
                        return Lookup::Ready(Arc::clone(&column.frame));
                    }
                    Ok(_) => {}
                    Err(error) => {
                        used.store(now, Ordering::Relaxed);
                        self.stats.hits.fetch_add(1, Ordering::Relaxed);
                        return Lookup::Failed(error.clone());
                    }
                },
            }
        }
        if !replacing_pending && self.pending.load(Ordering::Relaxed) >= PENDING_LIMIT {
            return Lookup::Loading;
        }
        if shard.entries.len() >= SHARD_CACHE_LIMIT {
            // Drop the least recently used eighth in one pass, so the scan under the shard lock
            // is paid once per `EVICT_BATCH` misses instead of on every miss.
            let mut ready: Vec<_> = shard
                .entries
                .iter()
                .filter_map(|(k, v)| match v {
                    Entry::Ready(_, used) => Some((used.load(Ordering::Relaxed), *k)),
                    Entry::Pending { .. } => None,
                })
                .collect();
            if ready.is_empty() {
                return Lookup::Loading;
            }
            let batch = EVICT_BATCH.max(1).min(ready.len());
            ready.select_nth_unstable(batch - 1);
            for (_, k) in &ready[..batch] {
                shard.entries.remove(k);
            }
        }
        shard.entries.insert(
            key,
            Entry::Pending {
                version: now,
                biome,
            },
        );
        if !replacing_pending {
            self.pending.fetch_add(1, Ordering::Relaxed);
        }
        drop(shard);
        let source = Arc::clone(self);
        let request = now;
        spawn_chunk_gen(move || {
            let encoder = Arc::clone(&source.shared_encoder.read().unwrap());
            let result = load_or_generate_column(&source, x, z, biome, &encoder);
            let mut shard = source.shard(x, z).write();
            let now = source.clock.fetch_add(1, Ordering::Relaxed) + 1;
            if matches!(
                shard.entries.get(&key),
                Some(Entry::Pending { version, .. }) if *version == request
            ) {
                shard
                    .entries
                    .insert(key, Entry::Ready(result.map(Box::new), AtomicU64::new(now)));
                source.pending.fetch_sub(1, Ordering::Release);
            }
            drop(shard);
            source.pending_done.notify_waiters();
        });
        Lookup::Loading
    }
}

fn load_or_generate_column(
    source: &AnvilChunkSource,
    x: i32,
    z: i32,
    biome: i32,
    encoder: &FrameEncoder,
) -> Result<Column, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        || -> anyhow::Result<Column> {
            let loaded = if let Some(fworld) = &source.fworld {
                if !fworld.has_chunks.load(Ordering::Acquire) {
                    None
                } else {
                    let bytes = fworld.world.read().unwrap().get_raw(x, z)?;
                    match bytes {
                        Some(raw) => Some(column_from_nbt_bytes(
                            &raw,
                            source.dimension,
                            &source.registry,
                        )?),
                        None => None,
                    }
                }
            } else {
                match &source.path {
                    Some(path) => read_column(path, &source.registry, source.dimension, x, z)?,
                    None => None,
                }
            };
            let generated = loaded.is_none() && (source.path.is_some() || source.fworld.is_some());
            let (chunk, light) = match loaded {
                Some(column) => column,
                None => {
                    if let Some(terrain) = &source.terrain {
                        let started = std::time::Instant::now();
                        let generated = terrain.generate(source.dimension, x, z)?;
                        crate::metrics::record_chunk_gen(started.elapsed());
                        let light = if source.lighting_pool.load(Ordering::Relaxed) {
                            super::lighting::compute_initial_light(
                                source.dimension,
                                x,
                                z,
                                &generated.chunk,
                            )
                        } else {
                            generated.light
                        };
                        (generated.chunk, light)
                    } else {
                        let mut flat = source.flat.lock().unwrap();
                        if let Some(column) = flat.get(&biome) {
                            column.clone()
                        } else {
                            let column = (
                                flat_chunk(&source.registry, biome, source.dimension)?,
                                LightData {
                                    sky: vec![
                                        LightSection::Empty;
                                        source.dimension.light_sections()
                                    ],
                                    block: vec![
                                        LightSection::Empty;
                                        source.dimension.light_sections()
                                    ],
                                },
                            );
                            flat.insert(biome, column.clone());
                            column
                        }
                    }
                }
            };
            source.stats.encodes.fetch_add(1, Ordering::Relaxed);
            let frame = encode_column_packet(x, z, &chunk, &light, encoder)?;
            Ok(Column {
                chunk: Arc::new(chunk),
                light,
                frame,
                biome,
                generated,
            })
        },
    ))
    .map_err(|_| "chunk loading task panicked".to_owned())
    .and_then(|result| result.map_err(|e| format!("{e:#}")))
}
fn serialize_column_nbt(
    x: i32,
    z: i32,
    chunk: &Chunk,
    light: &LightData,
    dimension: Dimension,
    registry: &RuntimeRegistry,
) -> anyhow::Result<Vec<u8>> {
    // Streams the chunk straight to NBT bytes (no `Tag` tree, no clone of the stale source
    // light that the fresh light replaces); byte-identical to the tree path it replaced.
    let mut bytes = Vec::new();
    ferrite_world::chunk_to_nbt_bytes(
        chunk,
        registry,
        (x, z),
        light,
        dimension.min_y().div_euclid(16) - 1,
        &mut bytes,
    )?;
    Ok(bytes)
}
/// Encode the complete `level_chunk_with_light` body (packet id + payload) and its pre-compressed
/// [`SharedFrame`] once so every recipient can share both the raw (`frame.raw`) and compressed wire bytes.
fn encode_column_packet(
    x: i32,
    z: i32,
    chunk: &Chunk,
    light: &LightData,
    encoder: &FrameEncoder,
) -> anyhow::Result<Arc<SharedFrame>> {
    thread_local! {
        static COL_PACKET_BUF: std::cell::RefCell<Vec<u8>> =
            std::cell::RefCell::new(Vec::with_capacity(32768));
    }
    let raw: Arc<[u8]> = COL_PACKET_BUF.with(|cell| -> anyhow::Result<Arc<[u8]>> {
        let mut packet = cell.borrow_mut();
        packet.clear();
        VarInt(ChunkData::ID).encode(&mut packet);
        encode_chunk_packet_into(x, z, chunk, light, &mut packet)?;
        Ok(Arc::from(packet.as_slice()))
    })?;
    Ok(shared_frame_arc(encoder, raw))
}
/// Drop any cached packet for chunk `(x, z)` in O(1) after a block or light change.
fn invalidate(shard: &mut CacheShard, pending: &AtomicUsize, stats: &Stats, x: i32, z: i32) {
    shard.mutations += 1;
    let removed = shard.entries.remove(&(x, z));
    if matches!(removed, Some(Entry::Pending { .. })) {
        pending.fetch_sub(1, Ordering::Release);
    }
    // A modified chunk's own packet is replaced by the caller right after this; that drops a
    // cached packet as well, so repeated edits of one chunk are counted too.
    if removed.is_some() || shard.dirty.contains_key(&(x, z)) {
        stats.invalidations.fetch_add(1, Ordering::Relaxed);
        tracing::debug!(x, z, "chunk packet cache invalidated");
    }
}
/// Writes the spawn into `level.dat` (creating it with the vanilla `Data` fields, see
/// `level_dat`) and keeps every other field already there.
pub fn write_spawn(world: &Path, spawn: [i32; 3]) -> anyhow::Result<()> {
    write_level(world, spawn, None, None)
}

/// Writes the spawn, seed and the dimension a Ferrite runtime world was opened with.
/// `level.dat` has no vanilla field for a runtime world's dimension (vanilla stores dimensions
/// as directories), so Ferrite records its own key and reopens the world in that dimension.
pub fn write_spawn_seed_and_dimension(
    world: &Path,
    spawn: [i32; 3],
    seed: i64,
    dimension: Dimension,
) -> anyhow::Result<()> {
    write_level(world, spawn, Some(seed), Some(dimension))
}

/// The dimension recorded by [`write_spawn_seed_and_dimension`], or `None` for a world written
/// before dimensions were stored.
pub fn read_dimension(world: &Path) -> anyhow::Result<Option<Dimension>> {
    let bytes = std::fs::read(world.join("level.dat"))?;
    let (_, tag) = binary::read_compressed(&bytes, binary::Compression::Gzip)?;
    let Tag::Compound(root) = tag else {
        anyhow::bail!("level.dat root is not a compound")
    };
    let Some(Tag::Compound(data)) = root.get("Data") else {
        anyhow::bail!("level.dat missing Data")
    };
    match data.get("FerriteDimension") {
        Some(Tag::String(key)) => Ok(Dimension::from_key(key)),
        Some(_) => anyhow::bail!("level.dat FerriteDimension is not a string"),
        None => Ok(None),
    }
}

fn write_level(
    world: &Path,
    spawn: [i32; 3],
    seed: Option<i64>,
    dimension: Option<Dimension>,
) -> anyhow::Result<()> {
    // A merge: the vanilla `Data` fields are modelled by `level_dat`, and a `level.dat` that
    // already has other fields (a vanilla world's, the clock, a plugin's) keeps them.
    super::level_dat::update(world, |info, data| {
        info.spawn = spawn;
        if let Some(seed) = seed {
            let mut settings = match data.shift_remove("WorldGenSettings") {
                Some(Tag::Compound(settings)) => settings,
                _ => ferrite_nbt::Compound::new(),
            };
            settings.insert("seed".into(), Tag::Long(seed));
            data.insert("WorldGenSettings".into(), Tag::Compound(settings));
        }
        if let Some(dimension) = dimension {
            data.insert(
                "FerriteDimension".into(),
                Tag::String(dimension.key().to_owned()),
            );
        }
    })
}

/// World time and weather as vanilla keeps them in `level.dat`'s `Data` compound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorldClock {
    /// `Time`: total world ticks.
    pub game_time: i64,
    /// `DayTime`: the overworld clock.
    pub day_time: i64,
    pub raining: bool,
    pub thundering: bool,
    pub rain_time: i32,
    pub thunder_time: i32,
    pub clear_weather_time: i32,
}

/// Merges `clock` into the world's `level.dat`, keeping every other field. Creates a minimal
/// file when there is none.
pub fn write_clock(world: &Path, clock: &WorldClock) -> anyhow::Result<()> {
    super::level_dat::update(world, |_, data| {
        data.insert("Time".into(), Tag::Long(clock.game_time));
        data.insert("DayTime".into(), Tag::Long(clock.day_time));
        data.insert("raining".into(), Tag::Byte(clock.raining.into()));
        data.insert("thundering".into(), Tag::Byte(clock.thundering.into()));
        data.insert("rainTime".into(), Tag::Int(clock.rain_time));
        data.insert("thunderTime".into(), Tag::Int(clock.thunder_time));
        data.insert(
            "clearWeatherTime".into(),
            Tag::Int(clock.clear_weather_time),
        );
    })
}

/// The vanilla name of a numeric difficulty (0 peaceful .. 3 hard).
fn difficulty_name(level: i32) -> &'static str {
    match level {
        0 => "peaceful",
        1 => "easy",
        3 => "hard",
        _ => "normal",
    }
}

/// Saves the difficulty into `level.dat`'s `difficulty_settings`, keeping every other field.
pub fn write_difficulty(world: &Path, level: i32) -> anyhow::Result<()> {
    super::level_dat::update(world, |info, _| {
        info.difficulty = difficulty_name(level).to_owned();
    })
}

/// The difficulty `level.dat` records (0..=3), or `None` when the world has no `level.dat`.
pub fn read_difficulty(world: &Path) -> Option<i32> {
    let info = super::level_dat::read_info(world)?;
    Some(match info.difficulty.as_str() {
        "peaceful" => 0,
        "easy" => 1,
        "hard" => 3,
        _ => 2,
    })
}

/// The clock saved by [`write_clock`] (or by vanilla), or `None` when `level.dat` has no `Time`.
pub fn read_clock(world: &Path) -> Option<WorldClock> {
    let bytes = std::fs::read(world.join("level.dat")).ok()?;
    let (_, Tag::Compound(root)) =
        binary::read_compressed(&bytes, binary::Compression::Gzip).ok()?
    else {
        return None;
    };
    let Some(Tag::Compound(data)) = root.get("Data") else {
        return None;
    };
    let long = |key: &str| match data.get(key) {
        Some(Tag::Long(v)) => Some(*v),
        _ => None,
    };
    let int = |key: &str| match data.get(key) {
        Some(Tag::Int(v)) => *v,
        _ => 0,
    };
    let flag = |key: &str| matches!(data.get(key), Some(Tag::Byte(v)) if *v != 0);
    let game_time = long("Time")?;
    Some(WorldClock {
        game_time,
        day_time: long("DayTime").unwrap_or(game_time),
        raining: flag("raining"),
        thundering: flag("thundering"),
        rain_time: int("rainTime"),
        thunder_time: int("thunderTime"),
        clear_weather_time: int("clearWeatherTime"),
    })
}

/// The seed recorded by [`write_spawn_seed_and_dimension`], or `None` for a `level.dat` that has none
/// (worlds created before seeds were stored).
pub fn read_seed(world: &Path) -> anyhow::Result<Option<i64>> {
    let bytes = std::fs::read(world.join("level.dat"))?;
    let (_, tag) = binary::read_compressed(&bytes, binary::Compression::Gzip)?;
    let Tag::Compound(root) = tag else {
        anyhow::bail!("level.dat root is not a compound")
    };
    let Some(Tag::Compound(data)) = root.get("Data") else {
        anyhow::bail!("level.dat missing Data")
    };
    Ok(match data.get("WorldGenSettings") {
        Some(Tag::Compound(settings)) => match settings.get("seed") {
            Some(Tag::Long(seed)) => Some(*seed),
            Some(_) => anyhow::bail!("level.dat seed is not a long"),
            None => None,
        },
        _ => None,
    })
}

pub fn read_spawn(world: &Path) -> anyhow::Result<[i32; 3]> {
    let bytes = std::fs::read(world.join("level.dat"))?;
    let (_, tag) = binary::read_compressed(&bytes, binary::Compression::Gzip)?;
    let Tag::Compound(root) = tag else {
        anyhow::bail!("level.dat root is not a compound")
    };
    let Some(Tag::Compound(data)) = root.get("Data") else {
        anyhow::bail!("level.dat missing Data")
    };
    let Some(Tag::Compound(spawn)) = data.get("spawn") else {
        anyhow::bail!("level.dat missing spawn")
    };
    let Some(Tag::IntArray(pos)) = spawn.get("pos") else {
        anyhow::bail!("level.dat missing spawn position")
    };
    anyhow::ensure!(pos.len() == 3, "invalid spawn position");
    Ok([pos[0], pos[1], pos[2]])
}

pub(super) fn flat_chunk(
    registry: &RuntimeRegistry,
    _biome: i32,
    dimension: Dimension,
) -> anyhow::Result<Chunk> {
    // The flat test world has no biome source; its generated column is plains regardless of
    // the cache hint a caller used.
    let biome = registry
        .biome_id("minecraft:plains")
        .ok_or_else(|| anyhow::anyhow!("missing minecraft:plains"))?;
    let state = |name: &str| {
        registry
            .block_id(name, &Default::default())
            .ok_or_else(|| anyhow::anyhow!("missing {name}"))
    };
    let air = state("minecraft:air")?;
    let bedrock = state("minecraft:bedrock")?;
    let mut chunk = Chunk::new(
        dimension.min_y(),
        dimension.height() as u32,
        air,
        biome,
        registry.block_bits(),
        registry.biome_bits(),
    )?;
    if dimension == Dimension::Overworld {
        let dirt = state("minecraft:dirt")?;
        let grass = state("minecraft:grass_block")?;
        for (section, layer, state) in [
            (7, 13, bedrock),
            (7, 14, dirt),
            (7, 15, dirt),
            (8, 0, grass),
        ] {
            for index in layer * 256..(layer + 1) * 256 {
                chunk.sections_mut()[section].set_block(index, state, registry)?;
            }
        }
    } else {
        // A small solid platform for the nether/end fallback, one block of bedrock at the
        // bottom. Real generation replaces it whenever the vanilla data is available.
        let top = state(match dimension {
            Dimension::Nether => "minecraft:netherrack",
            _ => "minecraft:end_stone",
        })?;
        for y in dimension.min_y()..=63 {
            let block = if y == dimension.min_y() { bedrock } else { top };
            for z in 0..16u8 {
                for x in 0..16u8 {
                    chunk.set_block(x, y, z, block, registry)?;
                }
            }
        }
    }
    chunk.recompute_heightmaps(registry);
    Ok(chunk)
}

#[cfg(test)]
mod tests {
    #[test]
    fn prefetch_batch_returns_immediately_at_the_pending_cap() {
        let source = super::AnvilChunkSource::new_memory();
        source
            .pending
            .store(super::PENDING_LIMIT, std::sync::atomic::Ordering::Relaxed);
        let before = source.cache_stats().lookups;
        let (ready, accepted) = source.prefetch_batch(&[(4, 4)], 0);
        assert!(!ready);
        assert_eq!(accepted, 0);
        assert_eq!(
            source.cache_stats().lookups,
            before,
            "the cap check must run before the shard passes"
        );
        source
            .pending
            .store(0, std::sync::atomic::Ordering::Relaxed);
    }

    #[tokio::test]
    async fn forced_chunks_survive_a_restart_per_dimension() {
        let dir = tempfile::tempdir().unwrap();
        let registry = Arc::new(
            RuntimeRegistry::load(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../vanilla/26.3/generated"),
            )
            .unwrap(),
        );
        let open = |dimension| {
            AnvilChunkSource::with_dimension(
                dir.path().to_path_buf(),
                registry.clone(),
                None,
                dimension,
            )
        };
        let nether = open(Dimension::Nether);
        assert!(nether.load_forced_chunks().is_empty());
        let key = Dimension::Nether.key().to_owned();
        let forced: std::collections::BTreeSet<_> =
            [(key.clone(), -3, 7), (key.clone(), 0, 0)].into();
        nether.save_forced_chunks(&key, &forced).unwrap();
        assert!(
            dir.path()
                .join("DIM-1/data/minecraft/chunk_tickets.dat")
                .exists()
        );
        assert_eq!(open(Dimension::Nether).load_forced_chunks(), forced);
        assert!(open(Dimension::Overworld).load_forced_chunks().is_empty());
        nether
            .save_forced_chunks(&key, &Default::default())
            .unwrap();
        assert!(open(Dimension::Nether).load_forced_chunks().is_empty());
    }

    #[tokio::test]
    async fn chunk_saved_sees_a_chunk_on_disk_that_is_not_resident() {
        let dir = tempfile::tempdir().unwrap();
        let registry = Arc::new(
            RuntimeRegistry::load(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../vanilla/26.3/generated"),
            )
            .unwrap(),
        );
        let open = || {
            AnvilChunkSource::with_dimension(
                dir.path().to_path_buf(),
                registry.clone(),
                None,
                Dimension::Overworld,
            )
        };
        let first = open();
        assert!(!first.chunk_saved(3, -2), "nothing is on disk yet");
        assert!(first.ensure_chunk_loaded(3, -2, std::time::Duration::from_secs(10)));
        assert!(first.chunk_resident(3, -2));
        first.flush_chunk(3, -2).await.unwrap();
        assert!(first.chunk_saved(3, -2), "flushed to the region file");
        assert!(!first.chunk_saved(4, -2), "a neighbour was never written");
        drop(first);

        // A fresh source over the same directory stands in for an evicted chunk.
        let second = open();
        assert!(!second.chunk_resident(3, -2), "nothing is resident yet");
        assert!(second.chunk_saved(3, -2), "the chunk is still on disk");
        assert!(!second.chunk_resident(3, -2), "asking never loads it");
    }

    use super::*;

    async fn ready(source: &Arc<AnvilChunkSource>, x: i32, z: i32, biome: i32) -> Arc<[u8]> {
        for _ in 0..500 {
            match source.get(x, z, biome) {
                Some(Ok(packet)) => return packet,
                Some(Err(error)) => panic!("chunk ({x}, {z}) failed: {error}"),
                None => tokio::time::sleep(std::time::Duration::from_millis(2)).await,
            }
        }
        panic!("chunk ({x}, {z}) never loaded");
    }

    /// What a caller that skipped the cache would build for a flat chunk.
    fn encode_uncached(source: &AnvilChunkSource, x: i32, z: i32, biome: i32) -> Vec<u8> {
        let chunk = flat_chunk(&source.registry, biome, source.dimension).unwrap();
        let light = LightData {
            sky: vec![LightSection::Empty; 26],
            block: vec![LightSection::Empty; 26],
        };
        let body = encode_chunk_packet(x, z, &chunk, &light).unwrap();
        let mut packet = Vec::new();
        VarInt(ChunkData::ID).encode(&mut packet);
        packet.extend(body);
        packet
    }

    /// Block reads run on every game tick under the cache lock. They used to scan every cache
    /// entry looking for the chunk, so a read cost grew with the number of loaded chunks (the End
    /// fight tests spent most of their tick time here). The cost must not depend on cache size.
    #[tokio::test]
    async fn block_reads_do_not_scan_the_whole_cache() {
        async fn load(source: &Arc<AnvilChunkSource>, chunks: i32) {
            for first in (0..chunks).step_by(100) {
                for i in first..(first + 100).min(chunks) {
                    source.prefetch(i % 40, i / 40, 0);
                }
                for i in first..(first + 100).min(chunks) {
                    ready(source, i % 40, i / 40, 0).await;
                }
            }
        }
        fn best_of(source: &AnvilChunkSource) -> std::time::Duration {
            (0..7)
                .map(|_| {
                    let start = std::time::Instant::now();
                    for i in 0..20_000 {
                        std::hint::black_box(source.block(i % 16, 0, 0));
                    }
                    start.elapsed()
                })
                .min()
                .unwrap()
        }
        let small = AnvilChunkSource::new_memory();
        load(&small, 1).await;
        let large = AnvilChunkSource::new_memory();
        load(&large, 1500).await;
        assert!(small.block(1, 0, 0).is_some() && large.block(1, 0, 0).is_some());
        let (one, many) = (best_of(&small), best_of(&large));
        eprintln!("block() x20000: 1 chunk cached {one:?}, 1500 chunks cached {many:?}");
        assert!(
            many < one * 5,
            "block reads slow down with the cache: {one:?} with 1 chunk, {many:?} with 1500"
        );
    }

    /// Whichever biome variant a chunk was cached under, block reads find it.
    #[tokio::test]
    async fn block_reads_find_a_chunk_cached_under_another_biome_variant() {
        let source = AnvilChunkSource::new_memory();
        ready(&source, 3, 4, 7).await;
        source.prefetch(5, 5, 0);
        ready(&source, 5, 5, 0).await;
        // The hint now points at variant 0, but chunk (3, 4) is only cached under variant 7.
        assert!(source.block(3 * 16, 0, 4 * 16).is_some());
        assert!(source.block(5 * 16, 0, 5 * 16).is_some());
        assert!(source.block(100 * 16, 0, 0).is_none());
    }

    #[tokio::test]
    async fn two_players_share_one_encoded_packet() {
        let source = AnvilChunkSource::new_memory();
        source.prefetch(0, 0, 0);
        let first = ready(&source, 0, 0, 0).await;
        let second = ready(&source, 0, 0, 0).await;

        assert!(
            Arc::ptr_eq(&first, &second),
            "both players must receive the same cached bytes"
        );
        assert_eq!(&*first, encode_uncached(&source, 0, 0, 0));
        let stats = source.cache_stats();
        assert_eq!(stats.encodes, 1, "{stats:?}");
        assert!(stats.hits >= 2, "{stats:?}");
        assert_eq!(stats.invalidations, 0, "{stats:?}");
    }

    #[tokio::test]
    async fn fill_biome_replaces_matching_cells_across_chunks() {
        let source = AnvilChunkSource::new_memory();
        let before = ready(&source, 0, 0, 0).await;
        ready(&source, 1, 0, 0).await;
        let initial = source.biome_name(0, 64, 0).unwrap();
        assert_ne!(initial, "minecraft:desert");

        // 8 blocks wide in x across the chunk border: 2 cells on each side, 1 in y and z.
        let (count, chunks) = source
            .fill_biome([8, 64, 0], [23, 64, 3], "minecraft:desert", &|_| true)
            .unwrap();
        assert_eq!(count, 4);
        assert_eq!(chunks.len(), 2);
        assert_eq!(
            source.biome_name(8, 64, 0).as_deref(),
            Some("minecraft:desert")
        );
        assert_eq!(
            source.biome_name(20, 64, 3).as_deref(),
            Some("minecraft:desert")
        );
        assert_eq!(
            source.biome_name(4, 64, 0).as_deref(),
            Some(initial.as_str())
        );
        assert_ne!(
            &*ready(&source, 0, 0, 0).await,
            &*before,
            "the chunk is re-encoded"
        );

        // A filter that rejects everything, and cells already holding the biome, change nothing.
        let (count, _) = source
            .fill_biome([0, 64, 0], [3, 64, 3], "minecraft:desert", &|name| {
                name == "minecraft:nonexistent"
            })
            .unwrap();
        assert_eq!(count, 0);
        let (count, _) = source
            .fill_biome([8, 64, 0], [23, 64, 3], "minecraft:desert", &|_| true)
            .unwrap();
        assert_eq!(count, 0);
        assert!(
            source
                .fill_biome([0, 64, 0], [3, 64, 3], "minecraft:nope", &|_| true)
                .is_err()
        );
        assert!(
            source
                .fill_biome([160, 64, 0], [163, 64, 3], "minecraft:desert", &|_| true)
                .is_err()
        );
    }

    #[tokio::test]
    async fn block_batch_is_atomic_across_loaded_chunks() {
        let source = AnvilChunkSource::new_memory();
        ready(&source, 0, 0, 0).await;
        ready(&source, 1, 0, 0).await;
        let stone = u32::from(ferrite_data::blocks::default_state("stone").unwrap());
        let a = [15, 70, 0];
        let b = [16, 70, 0];
        let old_a = source.block(a[0], a[1], a[2]).unwrap();
        let old_b = source.block(b[0], b[1], b[2]).unwrap();
        assert!(
            source
                .compare_set_blocks(&[(a, old_a, stone), (b, old_b + 1, stone)])
                .is_err()
        );
        assert_eq!(source.block(a[0], a[1], a[2]), Some(old_a));
        assert_eq!(source.block(b[0], b[1], b[2]), Some(old_b));
        source
            .compare_set_blocks(&[(a, old_a, stone), (b, old_b, stone)])
            .unwrap();
        assert_eq!(source.block(a[0], a[1], a[2]), Some(stone));
        assert_eq!(source.block(b[0], b[1], b[2]), Some(stone));
    }

    #[tokio::test]
    async fn block_change_invalidates_only_the_edited_chunk() {
        let source = AnvilChunkSource::new_memory();
        let edited_before = ready(&source, 0, 0, 0).await;
        let neighbour = ready(&source, 1, 0, 0).await;
        assert_eq!(source.cache_stats().encodes, 2);

        let stone = source
            .registry
            .block_id("minecraft:stone", &Default::default())
            .unwrap();
        source.set_block(0, 64, 0, stone).unwrap();

        let stats = source.cache_stats();
        assert_eq!(stats.invalidations, 1, "{stats:?}");
        assert_eq!(stats.encodes, 3, "{stats:?}");
        assert_eq!(source.block(0, 64, 0), Some(stone));

        let edited_after = ready(&source, 0, 0, 0).await;
        assert_ne!(
            &*edited_before, &*edited_after,
            "an edited chunk must not keep serving its old packet"
        );
        let neighbour_after = ready(&source, 1, 0, 0).await;
        assert!(Arc::ptr_eq(&neighbour, &neighbour_after));
        assert_eq!(
            source.cache_stats().encodes,
            3,
            "neighbour must not re-encode"
        );
    }

    #[tokio::test]
    async fn light_change_invalidates_the_cached_packet() {
        let source = AnvilChunkSource::new_memory();
        let before = ready(&source, 3, 3, 0).await;
        assert_eq!(source.cache_stats().encodes, 1);

        let mut light = LightData {
            sky: vec![LightSection::Empty; 26],
            block: vec![LightSection::Empty; 26],
        };
        light.sky[8] = LightSection::Data(Arc::new([0x5a; 2048]));
        let chunk = flat_chunk(&source.registry, 0, source.dimension).unwrap();
        source.mark_modified(3, 3, chunk, &light).unwrap();

        let stats = source.cache_stats();
        assert_eq!(stats.invalidations, 1, "{stats:?}");
        assert_eq!(stats.encodes, 2, "{stats:?}");
        let after = ready(&source, 3, 3, 0).await;
        assert_ne!(
            &*before, &*after,
            "a light change must re-encode the chunk packet"
        );
    }

    fn sign_entity(pos: [i32; 3], text: &str) -> ferrite_world::BlockEntity {
        let type_id = ferrite_data::registries::id("minecraft:block_entity_type", "minecraft:sign")
            .and_then(|id| u32::try_from(id).ok())
            .expect("sign block entity type");
        let mut data = ferrite_nbt::Compound::new();
        data.insert("id".into(), Tag::String("minecraft:sign".into()));
        data.insert("x".into(), Tag::Int(pos[0]));
        data.insert("y".into(), Tag::Int(pos[1]));
        data.insert("z".into(), Tag::Int(pos[2]));
        data.insert("marker".into(), Tag::String(text.into()));
        ferrite_world::BlockEntity { type_id, data }
    }

    /// Regression: a viewer asking for a chunk after a cache hit must receive the changed
    /// block entity, on the first edit and on later edits of an already modified chunk.
    #[tokio::test]
    async fn block_entity_change_reaches_a_viewer_after_a_cache_hit() {
        let source = AnvilChunkSource::new_memory();
        let pos = [3, 70, 4];
        let original = ready(&source, 0, 0, 0).await;
        // Cache hit: the packet is shared before any edit.
        assert!(Arc::ptr_eq(&original, &ready(&source, 0, 0, 0).await));

        source
            .update_block_entity(pos[0], pos[1], pos[2], |slot| {
                *slot = Some(sign_entity(pos, "first"));
                (true, ())
            })
            .unwrap();
        let first = ready(&source, 0, 0, 0).await;
        assert_ne!(&*original, &*first, "viewer still got the pre-edit packet");
        assert!(Arc::ptr_eq(&first, &ready(&source, 0, 0, 0).await));
        assert_eq!(source.cache_stats().invalidations, 1);

        // A second edit of the now-dirty chunk replaces the cached packet again.
        source
            .update_block_entity(pos[0], pos[1], pos[2], |slot| {
                *slot = Some(sign_entity(pos, "second"));
                (true, ())
            })
            .unwrap();
        let second = ready(&source, 0, 0, 0).await;
        assert_ne!(&*first, &*second, "second edit served from a stale packet");
        assert_eq!(source.cache_stats().invalidations, 2);

        // Removing the block entity is a change too.
        source
            .update_block_entity(pos[0], pos[1], pos[2], |slot| (slot.take().is_some(), ()))
            .unwrap();
        let removed = ready(&source, 0, 0, 0).await;
        assert_ne!(&*second, &*removed);
        assert_eq!(&*removed, &*original, "no block entity again");

        // A no-op closure must not re-encode or invalidate.
        let encodes = source.cache_stats().encodes;
        source
            .update_block_entity(pos[0], pos[1], pos[2], |_| (false, ()))
            .unwrap();
        assert_eq!(source.cache_stats().encodes, encodes);
    }

    #[tokio::test]
    async fn fworld_blob_persists_modified_and_generated_chunks() {
        let dir = tempfile::tempdir().unwrap();
        let blob_path = dir.path().join("world.fworld");
        let registry = Arc::new(
            RuntimeRegistry::load(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../vanilla/26.3/generated"),
            )
            .unwrap(),
        );
        const STONE: u32 = 1;

        let first = AnvilChunkSource::with_fworld(
            blob_path.clone(),
            registry.clone(),
            None,
            Dimension::Overworld,
            ferrite_world::BlobCompression::Lz4,
            [0, 65, 0],
        )
        .unwrap();
        let _ = ready(&first, 0, 0, 0).await;
        first.set_block(3, 70, 5, STONE).unwrap();
        assert_eq!(first.block(3, 70, 5), Some(STONE));
        first.flush_all().await.unwrap();
        assert!(blob_path.is_file(), ".fworld blob file should be written");
        drop(first);

        let second = AnvilChunkSource::with_fworld(
            blob_path,
            registry,
            None,
            Dimension::Overworld,
            ferrite_world::BlobCompression::Lz4,
            [0, 65, 0],
        )
        .unwrap();
        assert!(second.chunk_saved(0, 0));
        let _ = ready(&second, 0, 0, 0).await;
        assert_eq!(second.block(3, 70, 5), Some(STONE));
    }

    /// Regression: the dragon fight was never saved on `.fworld` worlds, so every restart in the
    /// end spawned one more dragon.
    #[tokio::test]
    async fn fworld_end_keeps_its_dragon_fight() {
        let dir = tempfile::tempdir().unwrap();
        let registry = Arc::new(
            RuntimeRegistry::load(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../vanilla/26.3/generated"),
            )
            .unwrap(),
        );
        let end = AnvilChunkSource::with_fworld(
            dir.path().join("world.end.fworld"),
            registry,
            None,
            Dimension::End,
            ferrite_world::BlobCompression::Lz4,
            [0, 65, 0],
        )
        .unwrap();
        let saved = super::super::end_fight::Saved {
            started: true,
            killed: false,
            dragon_alive: true,
            gateways: 0,
            crystals: vec![0, 1],
            respawn_stage: None,
            respawn_ticks: 0,
            exit_portal_level: Some(63),
        };
        end.save_fight(&saved).unwrap();
        assert!(
            dir.path()
                .join("world-data/DIM1/data/minecraft/ender_dragon_fight.dat")
                .exists()
        );
        assert_eq!(end.load_fight(), Some(saved));
    }

    /// Regression: a `.fworld` source reported no world directory, so entities, world time,
    /// weather and difficulty were never saved and a restart wiped every mob and item. The
    /// sidecar folder sits next to the blob, and other storage has none.
    #[tokio::test]
    async fn fworld_source_names_a_sidecar_folder_next_to_the_blob() {
        let dir = tempfile::tempdir().unwrap();
        let registry = Arc::new(
            RuntimeRegistry::load(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../vanilla/26.3/generated"),
            )
            .unwrap(),
        );
        let fworld = AnvilChunkSource::with_fworld(
            dir.path().join("world.fworld"),
            registry,
            None,
            Dimension::Overworld,
            ferrite_world::BlobCompression::Lz4,
            [0, 65, 0],
        )
        .unwrap();
        let sidecar = fworld.fworld_sidecar().expect("fworld has a sidecar");
        assert_eq!(sidecar, dir.path().join("world-data"));
        // Entities and the clock round-trip through it.
        let record = super::super::entity_save::load(&sidecar, (0, 0));
        assert!(record.is_empty());
        let clock = WorldClock {
            game_time: 4242,
            day_time: 100,
            raining: false,
            thundering: false,
            rain_time: 0,
            thunder_time: 0,
            clear_weather_time: 0,
        };
        write_clock(&sidecar, &clock).unwrap();
        assert_eq!(read_clock(&sidecar).unwrap().game_time, 4242);
        assert!(AnvilChunkSource::new_memory().fworld_sidecar().is_none());
    }

    #[tokio::test]
    async fn light_pool_batch_relight_matches_serial_and_publishes_atomically() {
        let torch = ferrite_data::blocks::default_state("torch").expect("torch default state");

        let setup = |workers: usize| {
            let src = AnvilChunkSource::new_memory();
            src.enable_lighting_pool(true);
            (src, workers)
        };

        let (serial_src, _) = setup(1);
        let (pool_src, _) = setup(4);

        let coords = [(0, 0), (1, 0), (0, 1), (1, 1)];
        for &(cx, cz) in &coords {
            let _ = ready(&serial_src, cx, cz, 0).await;
            let _ = ready(&pool_src, cx, cz, 0).await;
        }
        // Place a torch near chunk border (15, 70, 15) so light crosses into (1,0), (0,1), (1,1).
        serial_src.set_block(15, 70, 15, u32::from(torch)).unwrap();
        pool_src.set_block(15, 70, 15, u32::from(torch)).unwrap();

        let published_serial = serial_src.relight_batch(&coords, 1).unwrap();
        let published_pool = pool_src.relight_batch(&coords, 4).unwrap();
        assert_eq!(published_serial, 4);
        assert_eq!(published_pool, 4);

        for &(cx, cz) in &coords {
            let snap_s = serial_src.chunk_content(cx, cz).unwrap();
            let snap_p = pool_src.chunk_content(cx, cz).unwrap();
            assert_eq!(
                snap_s.sky_light, snap_p.sky_light,
                "sky light mismatch at ({cx}, {cz})"
            );
            assert_eq!(
                snap_s.block_light, snap_p.block_light,
                "block light mismatch at ({cx}, {cz})"
            );
            // Torch at (15, 70, 15) must illuminate neighbor chunk (16, 70, 15) above 0.
            if (cx, cz) == (1, 0) {
                let b = &snap_p.block_light;
                assert!(
                    b.iter().any(|&v| v > 0),
                    "expected block light spill into neighbour chunk (1, 0)"
                );
            }
        }
    }

    #[test]
    fn rust_generator_handles_all_dimensions_locate_biome_and_place_tree() {
        let vanilla_data =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        if !vanilla_data.join("reports/blocks.json").exists() {
            return;
        }
        let registry = Arc::new(RuntimeRegistry::load(&vanilla_data).unwrap());
        let generator = crate::game::RustGenerator::with_vanilla_data(42, registry, &vanilla_data);

        for dim in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
            let out = generator.generate(dim, 0, 0).unwrap();
            assert_eq!(out.chunk.sections().len() + 2, dim.light_sections());
            let biome = generator.biome_at(dim, 0, 64, 0).unwrap();
            assert!(biome.starts_with("minecraft:"), "unexpected biome {biome}");
        }
        let located = generator
            .locate_biome(Dimension::End, "minecraft:the_end", 0, 0, 128)
            .unwrap();
        assert_eq!(located, Some((0, 64, 0)));

        let placed = generator
            .place_tree(Dimension::Overworld, "minecraft:oak", [8, 65, 8], None)
            .unwrap();
        assert!(!placed.blocks.is_empty());

        let village = generator
            .locate_structure(Dimension::Overworld, "#minecraft:village", 0, 0, 4096)
            .unwrap();
        let (vx, vy, vz) = village.expect("village found within radius");
        assert!(
            generator
                .structure_at(Dimension::Overworld, "#minecraft:village", vx, vy, vz)
                .unwrap()
        );
        let starts = generator
            .structure_starts(Dimension::Overworld, vx.div_euclid(16), vz.div_euclid(16))
            .unwrap();
        assert!(!starts.is_empty());
        assert!(
            generator
                .locate_poi(Dimension::Overworld, "minecraft:meeting", 0, 64, 0, 4096)
                .unwrap()
                .is_some()
        );
        let placed_struct = generator
            .place(Dimension::Overworld, "structure;minecraft:igloo;0;64;0")
            .unwrap();
        assert!(placed_struct.blocks.len() > 9);
    }
}
