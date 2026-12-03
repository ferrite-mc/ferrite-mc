//! Which players hostile mobs may pick as a target. Vanilla's `NearestAttackableTargetGoal`
//! uses `TargetingConditions` with `isAttackable`, which excludes players that are creative or
//! spectator (`Player.isCreative`/`isSpectator` via `canBeSeenAsEnemy`/`isInvulnerable`).
//!
//! Mobs of one region read other regions' players only through the shared position snapshot,
//! which carries no game mode. Each owning region therefore publishes whether its players are
//! untargetable into this small table (bounded by the online player count, cleared when the
//! player leaves) and target lists are filtered through it.
//!
//! Every table is an immutable `Arc` snapshot behind an `RwLock`. Publishers compare against the
//! current snapshot under the shared read lock and only take the write lock (and copy the map
//! when a reader still holds it) when a value really changed, so a steady world never writes.
//! Readers clone the `Arc`, never the map.

use ferrite_entity::ai::PlayerSnapshot;
use ferrite_entity::enderman::Gaze;
use std::sync::{Arc, OnceLock, RwLock};

use ferrite_math::fx::{FxMap, FxSet};
use uuid::Uuid;

/// One published table: an immutable snapshot that writers replace copy-on-write.
struct Table<T>(RwLock<Option<Arc<T>>>);

impl<T: Default + Clone> Table<T> {
    const fn new() -> Self {
        Self(RwLock::new(None))
    }

    /// The current snapshot, or `None` when nothing was ever published.
    fn load(&self) -> Option<Arc<T>> {
        self.0.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Runs `check` against the current snapshot under the shared lock; when it returns the
    /// changes to make, applies them under the write lock.
    fn update<S>(&self, check: impl FnOnce(&T) -> Option<S>, apply: impl FnOnce(&mut T, S)) {
        let changes = {
            let guard = self.0.read().unwrap_or_else(|e| e.into_inner());
            let found = match guard.as_deref() {
                Some(current) => check(current),
                None => check(&T::default()),
            };
            match found {
                Some(changes) => changes,
                None => return,
            }
        };
        let mut guard = self.0.write().unwrap_or_else(|e| e.into_inner());
        let arc = guard.get_or_insert_with(Default::default);
        apply(Arc::make_mut(arc), changes);
    }
}

static UNTARGETABLE: Table<FxSet<Uuid>> = Table::new();
/// Where each player looks, for endermen in other regions (see [`publish_gazes`]).
static GAZES: Table<FxMap<Uuid, Gaze>> = Table::new();
/// Per-player health, effect flags, velocity, and golden armor state for cross-region mobs.
static SNAPSHOTS: Table<FxMap<Uuid, PlayerSnapshot>> = Table::new();

fn empty<T: Default + Send + Sync + 'static>(cell: &'static OnceLock<Arc<T>>) -> Arc<T> {
    cell.get_or_init(Default::default).clone()
}

/// Creative (1) and spectator (3) players are never chosen as a mob target.
pub fn is_untargetable_mode(gamemode: i32) -> bool {
    gamemode == 1 || gamemode == 3
}

/// Batches one region's players behind a single lock.
pub fn publish_many(players: impl IntoIterator<Item = (Uuid, i32)>) {
    UNTARGETABLE.update(
        |set| {
            let changes: Vec<(Uuid, bool)> = players
                .into_iter()
                .filter_map(|(player, gamemode)| {
                    let want = is_untargetable_mode(gamemode);
                    (set.contains(&player) != want).then_some((player, want))
                })
                .collect();
            (!changes.is_empty()).then_some(changes)
        },
        |set, changes| {
            for (player, want) in changes {
                if want {
                    set.insert(player);
                } else {
                    set.remove(&player);
                }
            }
        },
    );
}

#[cfg(test)]
pub fn publish(player: Uuid, gamemode: i32) {
    publish_many([(player, gamemode)]);
}

/// A player left the server.
pub fn forget(player: Uuid) {
    UNTARGETABLE.update(
        |set| set.contains(&player).then_some(()),
        |set, ()| {
            set.remove(&player);
        },
    );
    GAZES.update(
        |map| map.contains_key(&player).then_some(()),
        |map, ()| {
            map.remove(&player);
        },
    );
    SNAPSHOTS.update(
        |map| map.contains_key(&player).then_some(()),
        |map, ()| {
            map.remove(&player);
        },
    );
}

/// Inserts every `(player, value)` whose published value differs from the current one.
fn publish_values<V: Clone + PartialEq>(
    table: &Table<FxMap<Uuid, V>>,
    values: impl IntoIterator<Item = (Uuid, V)>,
) {
    table.update(
        |map| {
            let changes: Vec<(Uuid, V)> = values
                .into_iter()
                .filter(|(player, value)| map.get(player) != Some(value))
                .collect();
            (!changes.is_empty()).then_some(changes)
        },
        |map, changes| map.extend(changes),
    );
}

/// Batches one region's snapshots of health, active potion flags, velocity and golden armor
/// behind a single lock for cross-region witches and piglins.
pub fn publish_snapshots(snapshots: impl IntoIterator<Item = (Uuid, PlayerSnapshot)>) {
    publish_values(&SNAPSHOTS, snapshots);
}

#[cfg(test)]
pub fn publish_snapshot(player: Uuid, snapshot: PlayerSnapshot) {
    publish_snapshots([(player, snapshot)]);
}

/// The last published snapshots of every online player.
pub fn snapshots() -> Arc<FxMap<Uuid, PlayerSnapshot>> {
    static EMPTY: OnceLock<Arc<FxMap<Uuid, PlayerSnapshot>>> = OnceLock::new();
    SNAPSHOTS.load().unwrap_or_else(|| empty(&EMPTY))
}

/// Batches the view vector and carved-pumpkin state of one region's players behind a single
/// lock. An enderman in another region reads them from here, the same way it reads
/// [`publish_many`]ed game modes.
pub fn publish_gazes(gazes: impl IntoIterator<Item = (Uuid, Gaze)>) {
    publish_values(&GAZES, gazes);
}

#[cfg(test)]
pub fn publish_gaze(player: Uuid, gaze: Gaze) {
    publish_gazes([(player, gaze)]);
}

/// The last published gaze of every player.
pub fn gazes() -> Arc<FxMap<Uuid, Gaze>> {
    static EMPTY: OnceLock<Arc<FxMap<Uuid, Gaze>>> = OnceLock::new();
    GAZES.load().unwrap_or_else(|| empty(&EMPTY))
}

/// The players hostile mobs may not target right now.
pub fn untargetable() -> Arc<FxSet<Uuid>> {
    static EMPTY: OnceLock<Arc<FxSet<Uuid>>> = OnceLock::new();
    UNTARGETABLE.load().unwrap_or_else(|| empty(&EMPTY))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creative_and_spectator_players_are_published_until_they_change_mode_or_leave() {
        let (survival, creative, spectator, adventure) = (
            Uuid::from_u128(0x7a01),
            Uuid::from_u128(0x7a02),
            Uuid::from_u128(0x7a03),
            Uuid::from_u128(0x7a04),
        );
        publish(survival, 0);
        publish(creative, 1);
        publish(adventure, 2);
        publish(spectator, 3);
        let set = untargetable();
        assert!(!set.contains(&survival) && !set.contains(&adventure));
        assert!(set.contains(&creative) && set.contains(&spectator));
        publish(creative, 0);
        forget(spectator);
        let set = untargetable();
        assert!(!set.contains(&creative) && !set.contains(&spectator));
        for u in [survival, creative, adventure] {
            forget(u);
        }
    }
}
