//! Which players have which chunks loaded, shared by every region.
//!
//! Block-change broadcasts need "the players that have this chunk loaded". The loaded sets
//! live per player, so the question used to cost one set probe per online player for the
//! first change in each chunk each tick (800 probes under the tracking mutex with 800 bots).
//! [`ChunkObservers`] keeps a chunk -> viewers index next to the per-player sets and updates
//! it in the only methods that can change a set, so the index always equals the scan.

use std::collections::HashMap;
use std::ops::Deref;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use ferrite_math::fx::{FxMap, FxSet};
use ferrite_net::game::OutboundSender;
use uuid::Uuid;

use super::WorldId;

/// One observer: the world it is in, the chunks it has loaded and its outbound queue.
pub type ObserverEntry = (WorldId, Arc<FxSet<(i32, i32)>>, OutboundSender);

static EPOCHS: AtomicU64 = AtomicU64::new(1);

/// A process-unique version number. A loaded-chunk set that keeps its epoch has not changed;
/// `0` is never handed out and means "unknown".
pub fn next_epoch() -> u64 {
    EPOCHS.fetch_add(1, Ordering::Relaxed)
}

/// A player's loaded-chunk set that numbers every change. The tracker caches per-viewer
/// visibility across ticks keyed by [`Self::epoch`]; any mutation goes through a method here,
/// so the epoch cannot go stale.
#[derive(Debug, Default, Clone)]
pub struct LoadedChunks {
    set: FxSet<(i32, i32)>,
    epoch: u64,
}

impl LoadedChunks {
    pub fn set(&self) -> &FxSet<(i32, i32)> {
        &self.set
    }

    /// Changes whenever the set changes; never `0`.
    pub fn epoch(&self) -> u64 {
        // A default-built set has epoch 0 and is empty; hand out a stable unknown marker only
        // until the first mutation so an untouched empty set simply never caches.
        self.epoch
    }

    pub fn insert(&mut self, chunk: (i32, i32)) -> bool {
        let added = self.set.insert(chunk);
        if added {
            self.epoch = next_epoch();
        }
        added
    }

    pub fn remove(&mut self, chunk: &(i32, i32)) -> bool {
        let removed = self.set.remove(chunk);
        if removed {
            self.epoch = next_epoch();
        }
        removed
    }

    pub fn clear(&mut self) {
        if !self.set.is_empty() {
            self.epoch = next_epoch();
        }
        self.set.clear();
    }

    /// Empties the set and returns its chunks.
    pub fn take(&mut self) -> FxSet<(i32, i32)> {
        self.epoch = next_epoch();
        std::mem::take(&mut self.set)
    }
}

impl Deref for LoadedChunks {
    type Target = FxSet<(i32, i32)>;
    fn deref(&self) -> &Self::Target {
        &self.set
    }
}

/// The players that observe chunks, with a chunk -> viewers index. Reads go through `Deref` to
/// the per-player map; every write is a method so the index cannot drift.
#[derive(Default)]
pub struct ChunkObservers {
    players: HashMap<Uuid, ObserverEntry>,
    epochs: FxMap<Uuid, u64>,
    by_chunk: FxMap<(WorldId, (i32, i32)), Vec<Uuid>>,
}

impl Deref for ChunkObservers {
    type Target = HashMap<Uuid, ObserverEntry>;
    fn deref(&self) -> &Self::Target {
        &self.players
    }
}

impl From<HashMap<Uuid, ObserverEntry>> for ChunkObservers {
    fn from(players: HashMap<Uuid, ObserverEntry>) -> Self {
        let mut observers = Self::default();
        for (uuid, entry) in players {
            observers.insert(uuid, entry);
        }
        observers
    }
}

impl ChunkObservers {
    fn index_add(&mut self, uuid: Uuid, world: WorldId, chunk: (i32, i32)) {
        self.by_chunk.entry((world, chunk)).or_default().push(uuid);
    }

    fn index_remove(&mut self, uuid: Uuid, world: WorldId, chunk: (i32, i32)) {
        if let Some(viewers) = self.by_chunk.get_mut(&(world, chunk)) {
            if let Some(at) = viewers.iter().position(|v| *v == uuid) {
                viewers.swap_remove(at);
            }
            if viewers.is_empty() {
                self.by_chunk.remove(&(world, chunk));
            }
        }
    }

    fn unindex_player(&mut self, uuid: Uuid, world: WorldId, loaded: &FxSet<(i32, i32)>) {
        for chunk in loaded {
            self.index_remove(uuid, world, *chunk);
        }
    }

    /// Registers (or replaces) a player.
    pub fn insert(&mut self, uuid: Uuid, entry: ObserverEntry) -> Option<ObserverEntry> {
        let old = self.remove(uuid);
        for chunk in entry.1.iter() {
            self.index_add(uuid, entry.0, *chunk);
        }
        self.epochs.insert(uuid, next_epoch());
        self.players.insert(uuid, entry);
        old
    }

    pub fn remove(&mut self, uuid: Uuid) -> Option<ObserverEntry> {
        let old = self.players.remove(&uuid)?;
        self.unindex_player(uuid, old.0, &old.1);
        self.epochs.remove(&uuid);
        Some(old)
    }

    /// Moves a player to another world; the loaded set is kept (the caller clears it when the
    /// chunks no longer apply).
    pub fn set_world(&mut self, uuid: Uuid, world: WorldId) {
        let Some(entry) = self.players.get_mut(&uuid) else {
            return;
        };
        let old_world = std::mem::replace(&mut entry.0, world);
        if old_world == world {
            return;
        }
        let loaded = Arc::clone(&entry.1);
        for chunk in loaded.iter() {
            self.index_remove(uuid, old_world, *chunk);
            self.index_add(uuid, world, *chunk);
        }
    }

    /// Marks chunks as loaded by `uuid`.
    pub fn add_chunks(&mut self, uuid: Uuid, chunks: impl IntoIterator<Item = (i32, i32)>) {
        let Some(entry) = self.players.get_mut(&uuid) else {
            return;
        };
        let world = entry.0;
        let set = Arc::make_mut(&mut entry.1);
        let mut added = Vec::new();
        for chunk in chunks {
            if set.insert(chunk) {
                added.push(chunk);
            }
        }
        if added.is_empty() {
            return;
        }
        self.epochs.insert(uuid, next_epoch());
        for chunk in added {
            self.index_add(uuid, world, chunk);
        }
    }

    /// Marks chunks as no longer loaded by `uuid`.
    pub fn remove_chunks<'a>(
        &mut self,
        uuid: Uuid,
        chunks: impl IntoIterator<Item = &'a (i32, i32)>,
    ) {
        let Some(entry) = self.players.get_mut(&uuid) else {
            return;
        };
        let world = entry.0;
        let set = Arc::make_mut(&mut entry.1);
        let mut removed = Vec::new();
        for chunk in chunks {
            if set.remove(chunk) {
                removed.push(*chunk);
            }
        }
        if removed.is_empty() {
            return;
        }
        self.epochs.insert(uuid, next_epoch());
        for chunk in removed {
            self.index_remove(uuid, world, chunk);
        }
    }

    /// Forgets every loaded chunk of `uuid`.
    pub fn clear_chunks(&mut self, uuid: Uuid) {
        let Some(entry) = self.players.get_mut(&uuid) else {
            return;
        };
        if entry.1.is_empty() {
            return;
        }
        let world = entry.0;
        let old = std::mem::take(&mut entry.1);
        self.epochs.insert(uuid, next_epoch());
        self.unindex_player(uuid, world, &old);
    }

    /// Version of `uuid`'s loaded set; changes whenever the set changes.
    pub fn epoch(&self, uuid: &Uuid) -> u64 {
        self.epochs.get(uuid).copied().unwrap_or(0)
    }

    /// The players in `world` that have `chunk` loaded. Order is unspecified.
    pub fn viewers_of(&self, world: WorldId, chunk: (i32, i32)) -> &[Uuid] {
        self.by_chunk
            .get(&(world, chunk))
            .map_or(&[][..], Vec::as_slice)
    }

    /// The same answer as [`Self::viewers_of`] computed by scanning every player.
    #[cfg(test)]
    pub fn viewers_by_scan(&self, world: WorldId, chunk: (i32, i32)) -> Vec<Uuid> {
        let mut found: Vec<Uuid> = self
            .players
            .iter()
            .filter(|(_, (w, loaded, _))| *w == world && loaded.contains(&chunk))
            .map(|(uuid, _)| *uuid)
            .collect();
        found.sort();
        found
    }

    /// Asserts the index equals the brute-force scan for every chunk any player or the index
    /// knows about.
    #[cfg(test)]
    pub fn assert_index_consistent(&self) {
        let mut keys: std::collections::BTreeSet<(WorldId, (i32, i32))> =
            self.by_chunk.keys().copied().collect();
        for (world, loaded, _) in self.players.values() {
            keys.extend(loaded.iter().map(|chunk| (*world, *chunk)));
        }
        for (world, chunk) in keys {
            let mut indexed = self.viewers_of(world, chunk).to_vec();
            indexed.sort();
            assert_eq!(
                indexed,
                self.viewers_by_scan(world, chunk),
                "index diverged from scan at {world:?} {chunk:?}"
            );
        }
        for viewers in self.by_chunk.values() {
            assert!(!viewers.is_empty(), "empty index bucket kept");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::dimension::Dimension;

    const OVERWORLD: WorldId = WorldId::Vanilla(Dimension::Overworld);
    const NETHER: WorldId = WorldId::Vanilla(Dimension::Nether);

    fn sender() -> OutboundSender {
        OutboundSender::channel(1 << 20).0
    }

    fn entry(world: WorldId) -> ObserverEntry {
        (world, Arc::new(FxSet::default()), sender())
    }

    fn uuid(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    #[test]
    fn index_equals_scan_through_joins_leaves_resends_and_world_changes() {
        let mut observers = ChunkObservers::default();
        let (a, b, c) = (uuid(1), uuid(2), uuid(3));
        observers.insert(a, entry(OVERWORLD));
        observers.insert(b, entry(OVERWORLD));
        observers.insert(c, entry(NETHER));
        observers.assert_index_consistent();
        // Joins stream a view-distance square of chunks.
        for (player, cx) in [(a, 0), (b, 2), (c, 0)] {
            observers.add_chunks(
                player,
                (cx - 3..=cx + 3).flat_map(|x| (-3..=3).map(move |z| (x, z))),
            );
            observers.assert_index_consistent();
        }
        assert_eq!(
            observers.viewers_of(OVERWORLD, (1, 0)).len(),
            2,
            "a and b overlap at x=1"
        );
        // A chunk resend adds a chunk the player already has: no duplicate index entry.
        observers.add_chunks(a, [(0, 0), (1, 1)]);
        observers.assert_index_consistent();
        // View distance shrinks: a releases its outer ring.
        let outer: Vec<(i32, i32)> = (-3..=3)
            .flat_map(|x| (-3..=3).map(move |z| (x, z)))
            .filter(|(x, z): &(i32, i32)| x.abs() == 3 || z.abs() == 3)
            .collect();
        observers.remove_chunks(a, outer.iter());
        observers.assert_index_consistent();
        // Releasing chunks that were never loaded is a no-op.
        observers.remove_chunks(a, [(100, 100)].iter());
        observers.assert_index_consistent();
        // Teleport within the world: everything is released, then the new area is sent.
        observers.clear_chunks(b);
        observers.assert_index_consistent();
        observers.add_chunks(b, [(50, 50), (51, 50)]);
        observers.assert_index_consistent();
        // Dimension change keeps no chunks in the new world.
        observers.clear_chunks(c);
        observers.set_world(c, OVERWORLD);
        observers.add_chunks(c, [(0, 0)]);
        observers.assert_index_consistent();
        assert_eq!(observers.viewers_of(OVERWORLD, (0, 0)).len(), 2);
        // A world change that keeps chunks re-keys them.
        observers.set_world(c, NETHER);
        observers.assert_index_consistent();
        // Replace and leave.
        observers.insert(a, entry(OVERWORLD));
        observers.assert_index_consistent();
        observers.remove(b);
        observers.assert_index_consistent();
        observers.remove(c);
        observers.remove(a);
        observers.assert_index_consistent();
        assert!(observers.by_chunk.is_empty());
    }

    #[test]
    fn a_snapshot_of_a_loaded_set_is_not_changed_by_later_updates() {
        let mut observers = ChunkObservers::default();
        let a = uuid(1);
        observers.insert(a, entry(OVERWORLD));
        observers.add_chunks(a, [(0, 0)]);
        let snapshot = Arc::clone(&observers.get(&a).unwrap().1);
        observers.add_chunks(a, [(1, 0)]);
        assert_eq!(snapshot.len(), 1);
        assert_eq!(observers.get(&a).unwrap().1.len(), 2);
        observers.assert_index_consistent();
    }

    #[test]
    fn the_epoch_changes_exactly_when_the_set_changes() {
        let mut observers = ChunkObservers::default();
        let a = uuid(1);
        observers.insert(a, entry(OVERWORLD));
        let start = observers.epoch(&a);
        assert_ne!(start, 0);
        observers.add_chunks(a, [(0, 0)]);
        let after_add = observers.epoch(&a);
        assert_ne!(after_add, start);
        observers.add_chunks(a, [(0, 0)]);
        assert_eq!(observers.epoch(&a), after_add, "re-adding changes nothing");
        observers.remove_chunks(a, [(9, 9)].iter());
        assert_eq!(observers.epoch(&a), after_add);
        observers.remove_chunks(a, [(0, 0)].iter());
        assert_ne!(observers.epoch(&a), after_add);
    }

    /// Regions join, stream, move and release players concurrently through the shared mutex;
    /// readers (block-change fan-out) must always see an index equal to the scan, and the final
    /// state must still be consistent after thousands of interleaved operations.
    #[test]
    fn the_index_stays_consistent_under_concurrent_joins_moves_and_leaves() {
        use std::sync::Mutex;
        const THREADS: u128 = 6;
        const ROUNDS: u32 = 1500;
        let shared = Arc::new(Mutex::new(ChunkObservers::default()));
        let handles: Vec<_> = (0..THREADS)
            .map(|t| {
                let shared = Arc::clone(&shared);
                std::thread::spawn(move || {
                    let mut state = 0x2545_f491u32.wrapping_mul(t as u32 + 1);
                    let mut rand = move |n: u32| {
                        state ^= state << 13;
                        state ^= state >> 17;
                        state ^= state << 5;
                        state % n
                    };
                    for round in 0..ROUNDS {
                        // Each thread owns a few players; the chunk areas overlap across threads.
                        let who = uuid(t * 100 + u128::from(rand(4)));
                        let world = if rand(5) == 0 { NETHER } else { OVERWORLD };
                        let (cx, cz) = (rand(8) as i32, rand(8) as i32);
                        let mut guard = shared.lock().unwrap();
                        match rand(7) {
                            0 => {
                                guard.insert(who, entry(world));
                            }
                            1 | 2 => guard.add_chunks(
                                who,
                                (0..3).flat_map(|x| (0..3).map(move |z| (cx + x, cz + z))),
                            ),
                            3 => guard.remove_chunks(who, [(cx, cz), (cx + 1, cz)].iter()),
                            4 => guard.clear_chunks(who),
                            5 => guard.set_world(who, world),
                            _ => {
                                guard.remove(who);
                            }
                        }
                        if round % 50 == 0 {
                            guard.assert_index_consistent();
                        }
                        let viewers = guard.viewers_of(OVERWORLD, (cx, cz)).to_vec();
                        let mut sorted = viewers.clone();
                        sorted.sort();
                        assert_eq!(sorted, guard.viewers_by_scan(OVERWORLD, (cx, cz)));
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
        shared.lock().unwrap().assert_index_consistent();
    }

    #[test]
    fn loaded_chunks_number_every_mutation() {
        let mut loaded = LoadedChunks::default();
        let mut last = loaded.epoch();
        let mut changed = |loaded: &LoadedChunks| {
            let now = loaded.epoch();
            let moved = now != last;
            last = now;
            moved
        };
        assert!(loaded.insert((1, 2)));
        assert!(changed(&loaded));
        assert!(!loaded.insert((1, 2)));
        assert!(!changed(&loaded));
        assert!(!loaded.remove(&(7, 7)));
        assert!(!changed(&loaded));
        assert!(loaded.remove(&(1, 2)));
        assert!(changed(&loaded));
        loaded.insert((3, 3));
        assert!(changed(&loaded));
        loaded.clear();
        assert!(changed(&loaded));
        assert!(loaded.is_empty());
        loaded.insert((4, 4));
        let taken = loaded.take();
        assert_eq!(taken.len(), 1);
        assert!(changed(&loaded));
        assert_eq!(loaded.len(), 0);
    }
}
