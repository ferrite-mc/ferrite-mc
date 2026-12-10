//! Vanilla chunk levels and player tickets (`ChunkLevel`, `DistanceManager`, `ChunkMap`),
//! checked against the 26.3 server bytecode.
//!
//! - `ChunkLevel`: a chunk is fully loaded at level `<= 33`, block ticking at `<= 32` and entity
//!   ticking at `<= 31`; `MAX_LEVEL` is `33 + RADIUS_AROUND_FULL_CHUNK`.
//! - `DistanceManager.PLAYER_TICKET_LEVEL` is the entity-ticking level (31). A player holds a
//!   `PLAYER_LOADING` ticket (no timeout) on every chunk within `viewDistance` (Chebyshev) of
//!   the chunk they stand in, and a `PLAYER_SIMULATION` ticket of level
//!   `max(0, 31 - simulationDistance)` on their own chunk. A ticket's level grows by one for every
//!   chunk away from it.
//! - `ChunkMap.setServerViewDistance` clamps the server view distance to `2..=32`;
//!   `getPlayerViewDistance` clamps the distance the client asked for to `2..=server`.
//!   `ChunkTrackingView` (what the client is sent) is the square of that radius.
//! - `ChunkMap.processUnloads` drops every chunk whose level rose above 33 on the next tick and
//!   saves it; there is no grace period for a chunk a player left.
//!
//! - A `/forceload` ticket is level 31 on its own chunk: that chunk entity-ticks, the ring around
//!   it block-ticks. Tickets a plugin or a viewer hold only keep a chunk loaded.
//!
//! [`loading_levels`], [`simulation_levels`] and [`ticking`] are the whole level graph. The live
//! path evaluates it through [`TickingChunks`], which gives the same answer for the chunks a
//! region holds without building the graph out to level 33 for every player every tick (a test
//! pins the two together).
//!
//! What stays different on purpose: Ferrite loads and holds exactly the square the client is sent
//! (no extra two-chunk ring of lower-status chunks), because chunks are held per region viewer
//! rather than through a level graph. [`TickingChunks`] evaluates the vanilla levels for the
//! chunks a region holds: entities, mob AI and natural spawning run on entity-ticking chunks
//! (`<= simulation distance` from a player), random ticks and scheduled block ticks on
//! block-ticking chunks (one further); everything else stays loaded and visible but frozen.
//! Fluid, fire, redstone, gravity and block-entity tickers (hoppers, dispensers, vaults, campfires, ...)
//! run on block-ticking chunks only; their due ticks wait for a player instead of being dropped.

// The level helpers document the vanilla model and are exercised by the tests; not all of them
// are on the live path.
#![cfg_attr(not(test), allow(dead_code))]

use ferrite_region::ChunkPos;
use std::collections::{HashMap, HashSet};

/// A simulation distance at or below this means "no limit": every held chunk ticks. It is what a
/// state that was never configured (unit tests) holds; the server clamps the real value to
/// `2..=32`.
pub const UNLIMITED: i32 = 0;

/// `ChunkLevel.FULL_CHUNK_LEVEL`.
pub const FULL_LEVEL: i32 = 33;
/// `ChunkLevel.BLOCK_TICKING_LEVEL`.
pub const BLOCK_TICKING_LEVEL: i32 = 32;
/// `ChunkLevel.ENTITY_TICKING_LEVEL`, also `DistanceManager.PLAYER_TICKET_LEVEL`.
pub const ENTITY_TICKING_LEVEL: i32 = 31;

/// `ChunkLevel.isLoaded`.
pub fn is_loaded(level: i32) -> bool {
    level <= FULL_LEVEL
}

/// `ChunkLevel.isBlockTicking`.
pub fn is_block_ticking(level: i32) -> bool {
    level <= BLOCK_TICKING_LEVEL
}

/// `ChunkLevel.isEntityTicking`.
pub fn is_entity_ticking(level: i32) -> bool {
    level <= ENTITY_TICKING_LEVEL
}

/// The level of a `PLAYER_SIMULATION` ticket (`DistanceManager.getPlayerTicketLevel`).
pub fn simulation_ticket_level(simulation_distance: i32) -> i32 {
    (ENTITY_TICKING_LEVEL - simulation_distance).max(0)
}

/// A chunk `distance` chunks (Chebyshev) from a ticket of `ticket_level`.
pub fn level_at(ticket_level: i32, distance: i32) -> i32 {
    ticket_level + distance
}

/// `ChunkMap.setServerViewDistance`-style clamp of `simulation-distance` (the client accepts
/// `2..=32`; vanilla's property parser uses the same range).
pub fn server_simulation(configured: i32) -> i32 {
    configured.clamp(2, 32)
}

/// The Chebyshev radius around a ticket of `ticket_level` whose chunks satisfy `at_most`.
fn radius_where(ticket_level: i32, at_most: i32) -> i32 {
    (at_most - ticket_level).max(-1)
}

/// How far from a player entities tick: `simulation_distance`.
pub fn entity_ticking_radius(simulation_distance: i32) -> i32 {
    radius_where(
        simulation_ticket_level(simulation_distance),
        ENTITY_TICKING_LEVEL,
    )
}

/// How far from a player blocks tick: the +1 border ring on top of the entity ticking square.
pub fn block_ticking_radius(simulation_distance: i32) -> i32 {
    radius_where(
        simulation_ticket_level(simulation_distance),
        BLOCK_TICKING_LEVEL,
    )
}

/// Which of a region's held chunks tick this tick. Built once per region tick by
/// [`TickingChunks::update`]; the sets and the key it compares against are reused.
#[derive(Debug)]
pub struct TickingChunks {
    entity: HashSet<ChunkPos>,
    block: HashSet<ChunkPos>,
    /// `true` when every held chunk entity-ticks, so callers can skip filtering.
    all_entity: bool,
    all_block: bool,
    key: Option<Key>,
}

/// Before the first update every chunk ticks, so a region that was never refreshed behaves as it
/// did without a simulation distance.
impl Default for TickingChunks {
    fn default() -> Self {
        Self {
            entity: HashSet::new(),
            block: HashSet::new(),
            all_entity: true,
            all_block: true,
            key: None,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Key {
    simulation: i32,
    held_epoch: u64,
    centers: Vec<(i32, i32)>,
    forced: Vec<(i32, i32)>,
}

impl TickingChunks {
    /// Recomputes the ticking sets when the simulation distance, the held chunks (`held_epoch`),
    /// the player chunks (`centers`) or the force-loaded chunks changed since the last call.
    /// `centers` and `forced` must be sorted and free of duplicates.
    pub fn update<H: std::hash::BuildHasher>(
        &mut self,
        simulation: i32,
        held_epoch: u64,
        held: &HashMap<ChunkPos, usize, H>,
        centers: &[(i32, i32)],
        forced: &[(i32, i32)],
    ) {
        if let Some(key) = &self.key
            && key.simulation == simulation
            && key.held_epoch == held_epoch
            && key.centers == centers
            && key.forced == forced
        {
            return;
        }
        match &mut self.key {
            Some(key) => {
                key.simulation = simulation;
                key.held_epoch = held_epoch;
                key.centers.clear();
                key.centers.extend_from_slice(centers);
                key.forced.clear();
                key.forced.extend_from_slice(forced);
            }
            None => {
                self.key = Some(Key {
                    simulation,
                    held_epoch,
                    centers: centers.to_vec(),
                    forced: forced.to_vec(),
                });
            }
        }
        self.entity.clear();
        self.block.clear();
        if simulation <= UNLIMITED {
            self.all_entity = true;
            self.all_block = true;
            return;
        }
        let entity_radius = entity_ticking_radius(simulation);
        let block_radius = block_ticking_radius(simulation);
        for &(cx, cz) in centers {
            Self::mark(&mut self.entity, held, cx, cz, entity_radius);
            Self::mark(&mut self.block, held, cx, cz, block_radius);
        }
        for &(cx, cz) in forced {
            Self::mark(&mut self.entity, held, cx, cz, 0);
            Self::mark(&mut self.block, held, cx, cz, 1);
        }
        // Entity ticking implies block ticking.
        self.block.extend(self.entity.iter().copied());
        self.all_entity = self.entity.len() == held.len();
        self.all_block = self.block.len() == held.len();
    }

    fn mark<H: std::hash::BuildHasher>(
        out: &mut HashSet<ChunkPos>,
        held: &HashMap<ChunkPos, usize, H>,
        cx: i32,
        cz: i32,
        radius: i32,
    ) {
        for x in cx - radius..=cx + radius {
            for z in cz - radius..=cz + radius {
                let chunk = ChunkPos(x, z);
                if held.contains_key(&chunk) {
                    out.insert(chunk);
                }
            }
        }
    }

    /// Whether `chunk` is entity ticking (entities, mob AI, natural spawning).
    pub fn entity_ticking(&self, chunk: ChunkPos) -> bool {
        self.all_entity || self.entity.contains(&chunk)
    }

    /// Whether `chunk` is block ticking (random ticks, scheduled block ticks).
    pub fn block_ticking(&self, chunk: ChunkPos) -> bool {
        self.all_block || self.block.contains(&chunk)
    }

    pub fn all_entity_ticking(&self) -> bool {
        self.all_entity
    }

    /// The block-ticking set, or `None` when every held chunk ticks.
    pub fn block_set(&self) -> Option<&HashSet<ChunkPos>> {
        (!self.all_block).then_some(&self.block)
    }
}

#[cfg(test)]
impl TickingChunks {
    /// A set for tests: simulation distance 2 with one player in each chunk of `players`, so
    /// every held chunk further than 3 chunks (the block-ticking ring) from them is frozen.
    pub fn around<H: std::hash::BuildHasher>(
        held: &HashMap<ChunkPos, usize, H>,
        players: &[(i32, i32)],
    ) -> Self {
        let mut centers = players.to_vec();
        centers.sort_unstable();
        centers.dedup();
        let mut ticking = Self::default();
        ticking.update(2, 1, held, &centers, &[]);
        ticking
    }
}

/// `ChunkMap.setServerViewDistance`.
pub fn server_view(configured: i32) -> i32 {
    configured.clamp(2, 32)
}

/// `ChunkMap.getPlayerViewDistance`: the distance the client asked for, within what the
/// server allows. A client that has not said anything gets the server's.
pub fn effective_view(requested: Option<i32>, server: i32) -> i32 {
    let server = server_view(server);
    requested.map_or(server, |asked| asked.clamp(2, server))
}

/// `PlayerTicketTracker.haveTicketFor`: whether a chunk `dx`, `dz` away from the player's chunk
/// holds a `PLAYER_LOADING` ticket, which is also whether the client is sent it.
pub fn in_view(dx: i32, dz: i32, view: i32) -> bool {
    dx.abs().max(dz.abs()) <= view
}

/// A chunk coordinate.
pub type ChunkXZ = (i32, i32);

/// `ChunkLevel.MAX_LEVEL` for loaded chunks: `33` is the last level that is still a full chunk,
/// and levels above it are dropped from the graph.
const GRAPH_LIMIT: i32 = FULL_LEVEL;

fn chebyshev(a: ChunkXZ, b: ChunkXZ) -> i32 {
    (a.0 - b.0).abs().max((a.1 - b.1).abs())
}

/// Inserts `level` for every chunk within `GRAPH_LIMIT - level` of `center` (`ChunkTracker`
/// raises a neighbour to `level + 1` in all eight directions), keeping the lowest level.
fn spread(levels: &mut HashMap<ChunkXZ, i32>, center: ChunkXZ, level: i32) {
    let radius = GRAPH_LIMIT - level;
    for dx in -radius..=radius {
        for dz in -radius..=radius {
            let at = level + dx.abs().max(dz.abs());
            let entry = levels.entry((center.0 + dx, center.1 + dz)).or_insert(at);
            *entry = (*entry).min(at);
        }
    }
}

/// `LoadingChunkTracker`: the loading level of every chunk a set of players keeps loaded. Each
/// player holds a `PLAYER_LOADING` ticket of level 31 on every chunk within their view distance
/// (`PlayerTicketTracker.onLevelChange`); the graph then adds one level per chunk further out, so
/// a chunk one beyond the view square is level 32 and two beyond is 33. Chunks above 33 are not
/// in the map.
pub fn loading_levels(players: &[(ChunkXZ, i32)]) -> HashMap<ChunkXZ, i32> {
    let mut levels = HashMap::new();
    for &(center, view) in players {
        spread(&mut levels, center, ENTITY_TICKING_LEVEL - view);
    }
    levels
}

/// `SimulationChunkTracker`: the simulation level of every chunk near a set of players. Each
/// player holds one `PLAYER_SIMULATION` ticket of level `max(0, 31 - simulationDistance)` on their
/// own chunk (`DistanceManager.getPlayerTicketLevel`), independent of their view distance.
pub fn simulation_levels(players: &[(ChunkXZ, i32)]) -> HashMap<ChunkXZ, i32> {
    let mut levels = HashMap::new();
    for &(center, simulation) in players {
        spread(&mut levels, center, simulation_ticket_level(simulation));
    }
    levels
}

/// What ticks in a chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ticking {
    /// Loaded but nothing ticks (level 33).
    Loaded,
    /// Block entities and random ticks run (level 32).
    Blocks,
    /// Entities tick as well (level 31 or lower).
    Entities,
}

/// The ticking a chunk gets from its loading and simulation levels: it must be loaded at that
/// level (`ChunkHolder` status) and inside the simulation range
/// (`DistanceManager.inEntityTickingRange` / `inBlockTickingRange` read the simulation tracker).
pub fn ticking(loading: Option<i32>, simulation: Option<i32>) -> Option<Ticking> {
    let loading = loading.filter(|level| is_loaded(*level))?;
    let simulation = simulation.unwrap_or(GRAPH_LIMIT + 1);
    Some(
        if is_entity_ticking(loading) && is_entity_ticking(simulation) {
            Ticking::Entities
        } else if is_block_ticking(loading) && is_block_ticking(simulation) {
            Ticking::Blocks
        } else {
            Ticking::Loaded
        },
    )
}

/// The distance of `chunk` to the nearest of `players`, for `ChunkMap` callers that only need
/// "within `n` chunks".
pub fn nearest_player_distance(players: &[ChunkXZ], chunk: ChunkXZ) -> Option<i32> {
    players.iter().map(|player| chebyshev(*player, chunk)).min()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_square_loads_at_31_and_two_more_rings_at_32_and_33() {
        let loading = loading_levels(&[((0, 0), 4)]);
        assert_eq!(loading[&(4, -4)], 31, "the view edge");
        assert_eq!(loading[&(5, 0)], 32);
        assert_eq!(loading[&(6, 6)], 33);
        assert!(!loading.contains_key(&(7, 0)));
        assert_eq!(loading.len(), 13 * 13);
    }

    #[test]
    fn simulation_distance_is_separate_from_view_distance() {
        // View 10, simulation 4: chunks load out to 10 but only tick out to 4.
        let players = [((0, 0), 10)];
        let loading = loading_levels(&players);
        let simulation = simulation_levels(&[((0, 0), 4)]);
        let at = |dx: i32| {
            ticking(
                loading.get(&(dx, 0)).copied(),
                simulation.get(&(dx, 0)).copied(),
            )
        };
        assert_eq!(at(4), Some(Ticking::Entities));
        assert_eq!(at(5), Some(Ticking::Blocks), "one ring of block ticking");
        assert_eq!(at(6), Some(Ticking::Loaded));
        assert_eq!(at(10), Some(Ticking::Loaded));
        assert_eq!(at(12), Some(Ticking::Loaded), "the two extra loading rings");
        assert_eq!(at(13), None);
    }

    #[test]
    fn a_large_simulation_distance_cannot_tick_chunks_that_are_not_loaded() {
        // Simulation 8 but view 2: nothing past the loading rings ticks.
        let loading = loading_levels(&[((0, 0), 2)]);
        let simulation = simulation_levels(&[((0, 0), 8)]);
        let at = |dx: i32| {
            ticking(
                loading.get(&(dx, 0)).copied(),
                simulation.get(&(dx, 0)).copied(),
            )
        };
        assert_eq!(at(2), Some(Ticking::Entities));
        assert_eq!(at(3), Some(Ticking::Blocks));
        assert_eq!(at(4), Some(Ticking::Loaded));
        assert_eq!(at(5), None);
    }

    #[test]
    fn two_players_keep_the_lower_level_of_their_tickets() {
        let simulation = simulation_levels(&[((0, 0), 3), ((10, 0), 3)]);
        assert_eq!(simulation[&(3, 0)], 31);
        assert_eq!(simulation[&(7, 0)], 31);
        assert_eq!(
            simulation[&(5, 0)],
            33,
            "between them the levels meet at 33"
        );
        assert_eq!(nearest_player_distance(&[(0, 0), (10, 0)], (7, 2)), Some(3));
    }

    #[test]
    fn levels_match_the_chunk_level_class() {
        assert!(is_loaded(33) && !is_loaded(34));
        assert!(is_block_ticking(32) && !is_block_ticking(33));
        assert!(is_entity_ticking(31) && !is_entity_ticking(32));
    }

    #[test]
    fn a_players_simulation_ticket_reaches_the_simulation_distance() {
        // Level 31 - 10 = 21 on the player's chunk: entity ticking out to 10 chunks, block
        // ticking one further, loaded two further still.
        let ticket = simulation_ticket_level(10);
        assert_eq!(ticket, 21);
        assert!(is_entity_ticking(level_at(ticket, 10)));
        assert!(!is_entity_ticking(level_at(ticket, 11)));
        assert!(is_block_ticking(level_at(ticket, 11)));
        assert!(is_loaded(level_at(ticket, 12)));
        assert!(!is_loaded(level_at(ticket, 13)));
        assert_eq!(simulation_ticket_level(40), 0, "never below zero");
    }

    #[test]
    fn the_client_view_is_clamped_to_the_server_like_vanilla() {
        assert_eq!(server_view(0), 2);
        assert_eq!(server_view(100), 32);
        assert_eq!(effective_view(None, 10), 10);
        assert_eq!(
            effective_view(Some(16), 10),
            10,
            "never more than the server"
        );
        assert_eq!(effective_view(Some(6), 10), 6);
        assert_eq!(effective_view(Some(0), 10), 2, "never less than two");
    }

    fn held(radius: i32) -> HashMap<ChunkPos, usize> {
        (-radius..=radius)
            .flat_map(|x| (-radius..=radius).map(move |z| (ChunkPos(x, z), 1)))
            .collect()
    }

    #[test]
    fn the_held_chunk_sets_agree_with_the_level_graph() {
        let held = held(12);
        let players = [((0, 0), 6), ((-9, 5), 6)];
        let loading = loading_levels(&[((0, 0), 12)]);
        let simulation = simulation_levels(&players);
        let mut ticking_chunks = TickingChunks::default();
        ticking_chunks.update(6, 1, &held, &[(-9, 5), (0, 0)], &[]);
        for &chunk in held.keys() {
            let at = (chunk.0, chunk.1);
            let graph = ticking(loading.get(&at).copied(), simulation.get(&at).copied());
            assert_eq!(
                ticking_chunks.entity_ticking(chunk),
                graph == Some(Ticking::Entities),
                "entity ticking at {at:?}"
            );
            assert_eq!(
                ticking_chunks.block_ticking(chunk),
                matches!(graph, Some(Ticking::Entities | Ticking::Blocks)),
                "block ticking at {at:?}"
            );
        }
    }

    #[test]
    fn ticking_radii_follow_the_levels() {
        assert_eq!(entity_ticking_radius(10), 10);
        assert_eq!(block_ticking_radius(10), 11);
        assert_eq!(entity_ticking_radius(2), 2);
    }

    #[test]
    fn a_chunk_beyond_the_simulation_distance_is_held_but_frozen() {
        let held = held(8);
        let mut ticking = TickingChunks::default();
        ticking.update(4, 1, &held, &[(0, 0)], &[]);
        assert!(ticking.entity_ticking(ChunkPos(4, -4)));
        assert!(!ticking.entity_ticking(ChunkPos(5, 0)));
        // The +1 border ring block-ticks without entity ticking.
        assert!(ticking.block_ticking(ChunkPos(5, 0)));
        assert!(!ticking.block_ticking(ChunkPos(6, 0)));
        assert!(!ticking.all_entity_ticking());
    }

    #[test]
    fn a_simulation_distance_covering_the_view_ticks_everything() {
        let held = held(4);
        let mut ticking = TickingChunks::default();
        ticking.update(10, 1, &held, &[(0, 0)], &[]);
        assert!(ticking.all_entity_ticking());
        assert!(ticking.block_set().is_none());
    }

    #[test]
    fn forced_chunks_tick_without_a_player_and_held_ones_do_not() {
        let held = held(3);
        let mut ticking = TickingChunks::default();
        ticking.update(4, 1, &held, &[], &[(2, 2)]);
        assert!(ticking.entity_ticking(ChunkPos(2, 2)));
        assert!(!ticking.entity_ticking(ChunkPos(1, 2)));
        assert!(ticking.block_ticking(ChunkPos(1, 2)));
        assert!(!ticking.block_ticking(ChunkPos(-3, -3)));
    }

    #[test]
    fn unconfigured_simulation_distance_is_unlimited() {
        let held = held(3);
        let mut ticking = TickingChunks::default();
        ticking.update(UNLIMITED, 1, &held, &[], &[]);
        assert!(ticking.entity_ticking(ChunkPos(3, 3)));
    }

    #[test]
    fn the_sets_follow_the_player_when_nothing_else_changes() {
        let held = held(8);
        let mut ticking = TickingChunks::default();
        ticking.update(2, 1, &held, &[(0, 0)], &[]);
        assert!(ticking.entity_ticking(ChunkPos(2, 0)));
        ticking.update(2, 1, &held, &[(6, 0)], &[]);
        assert!(!ticking.entity_ticking(ChunkPos(2, 0)));
        assert!(ticking.entity_ticking(ChunkPos(8, 0)));
    }

    #[test]
    fn the_view_square_edge_is_where_loading_stops() {
        assert!(in_view(4, -4, 4));
        assert!(!in_view(5, 0, 4));
        assert!(!in_view(0, -5, 4));
    }
}
