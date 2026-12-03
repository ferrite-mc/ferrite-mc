//! Village raids: the Bad Omen trigger and the wave composition vanilla `Raid` uses.
//!
//! The server's region owns the live raid (spawning, wave clearing, victory). This module holds
//! the deterministic parts: how many waves a Bad Omen level asks for, and which raiders a wave
//! brings. Wave composition follows the vanilla `Raid.RaiderType` groups closely enough to be
//! testable: pillagers first, vindicators from the second wave, then evokers, ravagers and the
//! witches that heal them.
//!
//! Vanilla reference values: `Raids.RAID_REMOVE_DELAY`, `Raid.getNumGroups` with the Bad Omen
//! amplifier, and `RaiderType` spawn counts. The exact per-difficulty counts are simplified to
//! fixed groups; every raider spawned this way still uses the ordinary mob AI.

use crate::mob::MobKind;

/// Bad Omen lasts this long when a player kills a raid captain (`Raids` gives 120000 ticks).
pub const BAD_OMEN_DURATION: i32 = 120_000;
/// Hero of the Village lasts 48000 ticks at Bad Omen I (`Raid` victory reward).
pub const HERO_DURATION: i32 = 48_000;
/// A player with Bad Omen this close to a villager starts a raid (`Raids.isVillage` box).
pub const VILLAGE_RANGE: f64 = 96.0;
/// Ticks between the last raider of a wave and the next wave.
pub const WAVE_BREAK_TICKS: u32 = 300;
/// A raid that cannot finish in this many ticks is abandoned.
pub const RAID_TIMEOUT_TICKS: u32 = 48_000;
/// How long surviving raiders celebrate before the raid is removed.
pub const CELEBRATION_TICKS: u32 = 600;
/// Raiders spawn this far from the village centre.
pub const SPAWN_RADIUS: f64 = 32.0;
/// Vanilla raids only happen in the Overworld.
pub const RAID_DIMENSION: &str = "overworld";

/// Vanilla 26.3 `Raid$RaiderType.spawnsPerWaveBeforeBonus` tables (index 1..=7 = waves 1..=7).
const VINDICATOR_PER_WAVE: [u32; 8] = [0, 0, 2, 0, 1, 4, 2, 5];
const EVOKER_PER_WAVE: [u32; 8] = [0, 0, 0, 0, 0, 1, 1, 2];
const PILLAGER_PER_WAVE: [u32; 8] = [0, 4, 3, 3, 4, 4, 4, 2];
const WITCH_PER_WAVE: [u32; 8] = [0, 0, 0, 0, 3, 0, 0, 1];
const RAVAGER_PER_WAVE: [u32; 8] = [0, 0, 0, 1, 0, 1, 0, 2];

/// Number of waves for a Bad Omen amplifier (level I is 3 waves, each extra level adds one).
pub fn wave_count(bad_omen_amplifier: i32) -> u32 {
    3 + bad_omen_amplifier.clamp(0, 2) as u32
}

/// Vanilla 26.3 `Raid.getNumGroups(Difficulty)` plus the bonus wave when `bad_omen_amplifier >= 1`.
/// `difficulty`: `1 = Easy (3)`, `2 = Normal (5)`, `3 = Hard (7)`.
pub fn wave_count_for_difficulty(difficulty: i32, bad_omen_amplifier: i32) -> u32 {
    let base = match difficulty {
        1 => 3,
        2 => 5,
        3 => 7,
        _ => 0,
    };
    if base == 0 {
        0
    } else if bad_omen_amplifier >= 1 {
        base + 1
    } else {
        base
    }
}

/// `Raid.spawnGroup`'s rider for the `index`-th ravager of a wave (`wave_number` is one-based): a
/// pillager on the normal difficulty's last wave, and from the hard difficulty's last wave on an
/// evoker for the first ravager and vindicators for the rest.
pub fn ravager_rider(wave_number: u32, index: u32) -> Option<MobKind> {
    if wave_number == wave_count_for_difficulty(2, 0) {
        Some(MobKind::Pillager)
    } else if wave_number >= wave_count_for_difficulty(3, 0) {
        Some(if index == 0 {
            MobKind::Evoker
        } else {
            MobKind::Vindicator
        })
    } else {
        None
    }
}

/// `Raid.getOminousBannerInstance`: a white banner with the raid pattern, named
/// `block.minecraft.ominous_banner`. A wave's captain wears it on their head.
pub fn ominous_banner() -> Option<ferrite_item::ItemStack> {
    use ferrite_nbt::{Compound, List, Tag};
    // (colour, pattern), bottom layer first, as vanilla builds the instance.
    const LAYERS: [(&str, &str); 8] = [
        ("cyan", "minecraft:rhombus"),
        ("light_gray", "minecraft:stripe_bottom"),
        ("gray", "minecraft:stripe_center"),
        ("light_gray", "minecraft:border"),
        ("black", "minecraft:stripe_middle"),
        ("light_gray", "minecraft:half_horizontal"),
        ("light_gray", "minecraft:circle"),
        ("black", "minecraft:border"),
    ];
    let patterns: Vec<Compound> = LAYERS
        .iter()
        .map(|(color, pattern)| {
            let mut layer = Compound::new();
            layer.insert("color".to_owned(), Tag::String((*color).to_owned()));
            layer.insert("pattern".to_owned(), Tag::String((*pattern).to_owned()));
            layer
        })
        .collect();
    let mut name = Compound::new();
    name.insert(
        "translate".to_owned(),
        Tag::String("block.minecraft.ominous_banner".to_owned()),
    );
    let mut components = Compound::new();
    components.insert(
        "minecraft:banner_patterns".to_owned(),
        Tag::List(List::Compound(patterns)),
    );
    components.insert("minecraft:item_name".to_owned(), Tag::Compound(name));
    let mut root = Compound::new();
    root.insert(
        "id".to_owned(),
        Tag::String("minecraft:white_banner".to_owned()),
    );
    root.insert("count".to_owned(), Tag::Int(1));
    root.insert("components".to_owned(), Tag::Compound(components));
    ferrite_item::ItemStack::from_nbt(&root).ok()
}

/// Vanilla 26.3 `Raid.getDefaultNumSpawns` for zero-based `wave` (`0..=6`) and `is_bonus`.
///
/// Matches `Raid$RaiderType.spawnsPerWaveBeforeBonus` with Pillager placed first so the wave-0
/// captain is always a pillager.
pub fn wave_raiders_for_difficulty(wave: u32, difficulty: i32, is_bonus: bool) -> Vec<MobKind> {
    let base_waves = match difficulty {
        1 => 3u32,
        2 => 5u32,
        3 => 7u32,
        _ => return Vec::new(),
    };
    // Vanilla indexes `spawnsPerWaveBeforeBonus` by 1-based wave (`1..=7`); bonus wave reuses
    // `numGroups` (the last regular wave index).
    let idx = if is_bonus {
        base_waves as usize
    } else {
        ((wave + 1) as usize).min(7)
    };
    let mut raiders = Vec::new();
    for (kind, table) in [
        (MobKind::Pillager, &PILLAGER_PER_WAVE),
        (MobKind::Vindicator, &VINDICATOR_PER_WAVE),
        (MobKind::Evoker, &EVOKER_PER_WAVE),
        (MobKind::Witch, &WITCH_PER_WAVE),
        (MobKind::Ravager, &RAVAGER_PER_WAVE),
    ] {
        for _ in 0..table[idx] {
            raiders.push(kind);
        }
    }
    raiders
}

/// `Raid.getPotentialBonusSpawns`: the extra raiders of `kind` on top of the table count.
/// `wave` is the 1-based wave number; `difficulty` is `1 = Easy`, `2 = Normal`, `3 = Hard`.
pub fn potential_bonus_spawns(
    kind: MobKind,
    rng: &mut crate::Rng,
    wave: u32,
    difficulty: i32,
    is_bonus: bool,
) -> u32 {
    let easy = difficulty <= 1;
    let normal = difficulty == 2;
    let bound = match kind {
        MobKind::Witch => {
            if easy || wave <= 2 || wave == 4 {
                return 0;
            }
            1
        }
        MobKind::Pillager | MobKind::Vindicator => {
            if easy {
                // `random.nextInt(2)` on Easy.
                return rng.next_int(2) as u32;
            } else if normal {
                1
            } else {
                2
            }
        }
        MobKind::Ravager => i32::from(!easy && is_bonus),
        _ => 0,
    };
    if bound > 0 {
        rng.next_int(bound + 1) as u32
    } else {
        0
    }
}

/// One wave of a raid as `Raid.spawnGroup` builds it: the table count of every `RaiderType`
/// (vindicator, evoker, pillager, witch, ravager - the enum order, so the first raider that can
/// carry the banner is the wave's captain) plus the random bonus spawns.
pub fn wave_composition(
    wave: u32,
    difficulty: i32,
    is_bonus: bool,
    rng: &mut crate::Rng,
) -> Vec<MobKind> {
    let base = wave_raiders_for_difficulty(wave, difficulty, is_bonus);
    let mut raiders = Vec::with_capacity(base.len() + 4);
    for kind in [
        MobKind::Vindicator,
        MobKind::Evoker,
        MobKind::Pillager,
        MobKind::Witch,
        MobKind::Ravager,
    ] {
        let count = base.iter().filter(|k| **k == kind).count() as u32
            + potential_bonus_spawns(kind, rng, wave + 1, difficulty, is_bonus);
        raiders.extend(std::iter::repeat_n(kind, count as usize));
    }
    raiders
}

/// `Raid.findRandomSpawnPos` ring: `outer` attempts 0, 1, 2 use 2, 1, 0 times 32 blocks.
pub fn spawn_ring_radius(outer: u32) -> f64 {
    SPAWN_RADIUS
        * f64::from(if outer == 0 {
            2
        } else {
            2u32.saturating_sub(outer)
        })
}

/// The raiders of one wave, in spawn order. The first raider of the first wave is the captain,
/// whose death gives the killer Bad Omen.
pub fn wave_raiders(wave: u32) -> Vec<MobKind> {
    let mut raiders = vec![MobKind::Pillager, MobKind::Pillager];
    if wave >= 1 {
        raiders.push(MobKind::Vindicator);
        raiders.push(MobKind::Vindicator);
    }
    if wave >= 2 {
        raiders.push(MobKind::Evoker);
        raiders.push(MobKind::Ravager);
        // Witches join to heal the raiders and are the reason `Raider.IS_CELEBRATING` is
        // visible on a witch after a victory.
        raiders.push(MobKind::Witch);
    }
    if wave >= 3 {
        raiders.push(MobKind::Ravager);
        raiders.push(MobKind::Witch);
    }
    raiders
}

#[cfg(test)]
mod tests {
    #[test]
    fn ravager_riders_follow_the_wave_number() {
        // Normal's last wave (5): a pillager rides every ravager.
        assert_eq!(ravager_rider(5, 0), Some(MobKind::Pillager));
        assert_eq!(ravager_rider(5, 1), Some(MobKind::Pillager));
        // Hard's last wave (7) and the bonus wave: the first gets an evoker, the rest vindicators.
        assert_eq!(ravager_rider(7, 0), Some(MobKind::Evoker));
        assert_eq!(ravager_rider(7, 1), Some(MobKind::Vindicator));
        assert_eq!(ravager_rider(8, 0), Some(MobKind::Evoker));
        assert_eq!(ravager_rider(4, 0), None);
        assert_eq!(ravager_rider(6, 0), None);
    }

    #[test]
    fn the_ominous_banner_carries_the_raid_pattern_and_name() {
        let banner = ominous_banner().expect("banner builds");
        assert_eq!(banner.name(), Some("minecraft:white_banner"));
        let nbt = banner.to_nbt().unwrap();
        let text = format!("{nbt:?}");
        assert!(text.contains("minecraft:rhombus"), "{text}");
        assert!(text.contains("block.minecraft.ominous_banner"), "{text}");
    }

    use super::*;

    #[test]
    fn bad_omen_level_adds_waves() {
        assert_eq!(wave_count(0), 3);
        assert_eq!(wave_count(1), 4);
        assert_eq!(wave_count(2), 5);
        assert_eq!(wave_count(9), 5, "the level is capped like vanilla");
    }

    #[test]
    fn waves_grow_from_pillagers_to_evokers_and_witches() {
        let first = wave_raiders(0);
        assert_eq!(first, vec![MobKind::Pillager, MobKind::Pillager]);
        assert!(first.iter().all(|kind| kind.is_raider()));

        let second = wave_raiders(1);
        assert!(second.contains(&MobKind::Vindicator));
        assert!(!second.contains(&MobKind::Witch), "witches join later");

        let third = wave_raiders(2);
        assert!(third.contains(&MobKind::Evoker));
        assert!(third.contains(&MobKind::Ravager));
        assert!(third.contains(&MobKind::Witch));
        assert!(third.iter().all(|kind| kind.is_raider()));

        assert!(wave_raiders(3).len() > third.len());
    }

    #[test]
    fn every_raid_has_a_captain_and_a_celebrating_witch_later() {
        // The server marks `wave_raiders(0)[0]` as the captain. Later waves include a witch,
        // whose `CELEBRATING` metadata is already wired in `mob::sync_state_metadata`.
        assert_eq!(wave_raiders(0)[0], MobKind::Pillager);
        assert!(wave_raiders(2).contains(&MobKind::Witch));
        assert_eq!(RAID_DIMENSION, "overworld");
    }

    #[test]
    fn wave_composition_adds_difficulty_bonus_in_vanilla_order() {
        let mut rng = crate::Rng::new(3);
        // Normal wave 1: 4 pillagers plus 0..=1 bonus pillagers and 0..=1 bonus vindicators.
        for _ in 0..50 {
            let wave = wave_composition(0, 2, false, &mut rng);
            assert!(
                wave.iter()
                    .all(|k| matches!(k, MobKind::Pillager | MobKind::Vindicator))
            );
            assert!((4..=6).contains(&wave.len()), "{wave:?}");
        }
        // Hard wave 5 has vindicators first (captain order) and 0..=2 bonus pillagers.
        let mut saw_bonus = false;
        for _ in 0..100 {
            let wave = wave_composition(4, 3, false, &mut rng);
            assert_eq!(wave[0], MobKind::Vindicator);
            let pillagers = wave.iter().filter(|k| **k == MobKind::Pillager).count();
            assert!((4..=6).contains(&pillagers));
            let witches = wave.iter().filter(|k| **k == MobKind::Witch).count();
            // Table count 0 on wave 5, plus the 0..=1 witch bonus.
            assert!(witches <= 1);
            saw_bonus |= pillagers > 4;
        }
        assert!(saw_bonus);
        // Witches never get bonuses on Easy, waves 1-2 or wave 4; ravagers only on a bonus wave.
        assert_eq!(
            potential_bonus_spawns(MobKind::Witch, &mut rng, 4, 3, false),
            0
        );
        assert_eq!(
            potential_bonus_spawns(MobKind::Ravager, &mut rng, 7, 3, false),
            0
        );
        assert_eq!(
            potential_bonus_spawns(MobKind::Ravager, &mut rng, 8, 1, true),
            0
        );
        assert_eq!(spawn_ring_radius(0), 64.0);
        assert_eq!(spawn_ring_radius(1), 32.0);
        assert_eq!(spawn_ring_radius(2), 0.0);
    }

    #[test]
    fn vanilla_raider_type_tables_match_26_3_waves() {
        assert_eq!(wave_count_for_difficulty(0, 0), 0);
        assert_eq!(wave_count_for_difficulty(1, 0), 3);
        assert_eq!(wave_count_for_difficulty(2, 0), 5);
        assert_eq!(wave_count_for_difficulty(3, 0), 7);
        assert_eq!(wave_count_for_difficulty(3, 1), 8);

        // Wave 1 (index 0): 4 pillagers
        let w1 = wave_raiders_for_difficulty(0, 2, false);
        assert_eq!(w1, vec![MobKind::Pillager; 4]);
        // Wave 4 (index 3): 4 pillagers, 1 vindicator, 3 witches
        let w4 = wave_raiders_for_difficulty(3, 2, false);
        assert_eq!(w4.iter().filter(|&&k| k == MobKind::Pillager).count(), 4);
        assert_eq!(w4.iter().filter(|&&k| k == MobKind::Vindicator).count(), 1);
        assert_eq!(w4.iter().filter(|&&k| k == MobKind::Witch).count(), 3);
        // Wave 7 (index 6): 2 pillagers, 5 vindicators, 2 evokers, 1 witch, 2 ravagers
        let w7 = wave_raiders_for_difficulty(6, 3, false);
        assert_eq!(w7.iter().filter(|&&k| k == MobKind::Pillager).count(), 2);
        assert_eq!(w7.iter().filter(|&&k| k == MobKind::Vindicator).count(), 5);
        assert_eq!(w7.iter().filter(|&&k| k == MobKind::Evoker).count(), 2);
        assert_eq!(w7.iter().filter(|&&k| k == MobKind::Witch).count(), 1);
        assert_eq!(w7.iter().filter(|&&k| k == MobKind::Ravager).count(), 2);
        // Bonus wave on Hard reuses wave 7
        assert_eq!(wave_raiders_for_difficulty(7, 3, true), w7);
    }
}

/// `PathfindToRaidGoal` leaves the goal once the raider is inside the village; the village check
/// is approximated by this horizontal distance from the raid centre.
pub const VILLAGE_RADIUS: f64 = 24.0;
/// `PathfindToRaidGoal` picks a point up to 15 blocks toward the raid centre.
pub const STEP_DISTANCE: f64 = 15.0;

/// The next point a raider heads for, or `None` when it has no raid, a target, or is already
/// inside the village.
pub fn pathfind_to_raid(
    store: &crate::store::EntityStore,
    key: crate::EntityKey,
    start: ferrite_math::Vec3,
    rng: &mut crate::rng::Rng,
) -> Option<ferrite_math::Vec3> {
    let state = crate::mob::state(store, key)?;
    let home = state.raid_home?;
    if !state.kind.is_raider() || state.target.is_some() || state.is_dead() || state.has_rider {
        return None;
    }
    let dx = f64::from(home[0]) + 0.5 - start.x;
    let dz = f64::from(home[2]) + 0.5 - start.z;
    let distance = dx.hypot(dz);
    if distance <= VILLAGE_RADIUS {
        return None;
    }
    // Within a quarter turn of the straight line, like `getPosTowards(.., π / 2)`.
    let angle = dz.atan2(dx) + (f64::from(rng.next_f32()) - 0.5) * std::f64::consts::FRAC_PI_2;
    let step = STEP_DISTANCE.min(distance);
    Some(ferrite_math::Vec3::new(
        start.x + angle.cos() * step,
        start.y,
        start.z + angle.sin() * step,
    ))
}

/// `RaiderMoveThroughVillageGoal` speed.
pub const VILLAGE_SPEED: f64 = 1.05;
/// POI search radius of `RaiderMoveThroughVillageGoal`.
pub const POI_RADIUS: f64 = 48.0;
/// Distance at which the walk to a point of interest counts as done.
const POI_REACHED_SQR: f64 = 3.0 * 3.0;

/// The 4-block cell of a point of interest, hashed for the visited list.
fn cell(pos: ferrite_math::Vec3) -> u32 {
    let (x, y, z) = (
        (pos.x.floor() as i32) >> 2,
        (pos.y.floor() as i32) >> 2,
        (pos.z.floor() as i32) >> 2,
    );
    (x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663) ^ z.wrapping_mul(83_492_791)) as u32
}

fn has_visited(list: &[u32; 15], len: u8, pos: ferrite_math::Vec3) -> bool {
    let c = cell(pos);
    list[..usize::from(len)].contains(&c)
}

/// `MoveThroughVillageGoal` keeps the last 15 visited points; the oldest drops out first.
fn remember_visited(state: &mut crate::mob::MobState, poi: [i32; 3]) {
    let c = cell(ferrite_math::Vec3::new(
        f64::from(poi[0]),
        f64::from(poi[1]),
        f64::from(poi[2]),
    ));
    let len = usize::from(state.raid_visited_len);
    if state.raid_visited[..len].contains(&c) {
        return;
    }
    if len == state.raid_visited.len() {
        state.raid_visited.copy_within(1.., 0);
        state.raid_visited[len - 1] = c;
    } else {
        state.raid_visited[len] = c;
        state.raid_visited_len += 1;
    }
}

/// `RaiderMoveThroughVillageGoal`: once inside the village a raider with no target walks from
/// one point of interest to the next. There is no global POI table, so villagers' positions
/// within 48 blocks stand in for beds, bells and workstations. Returns the point to walk to.
pub fn move_through_village(
    store: &mut crate::store::EntityStore,
    key: crate::EntityKey,
    start: ferrite_math::Vec3,
    rng: &mut crate::rng::Rng,
) -> Option<ferrite_math::Vec3> {
    let state = crate::mob::state(store, key)?;
    if state.raid_home.is_none()
        || !state.kind.is_raider()
        || state.target.is_some()
        || state.is_dead()
        || state.has_rider
    {
        return None;
    }
    if let Some(poi) = state.raid_poi {
        let goal = ferrite_math::Vec3::new(
            f64::from(poi[0]) + 0.5,
            f64::from(poi[1]),
            f64::from(poi[2]) + 0.5,
        );
        if start.distance_to_sqr(goal) > POI_REACHED_SQR {
            return Some(goal);
        }
        if let Some(state) = crate::mob::state_mut(store, key) {
            state.raid_poi = None;
            remember_visited(state, poi);
        }
    }
    let visited = crate::mob::state(store, key)
        .map(|s| (s.raid_visited, s.raid_visited_len))
        .unwrap_or_default();
    let mut candidates = Vec::new();
    for (&other, &pos) in store.keys().iter().zip(store.positions()) {
        if other == key {
            continue;
        }
        let Some(s) = crate::mob::state(store, other) else {
            continue;
        };
        if s.kind == crate::mob::MobKind::Villager
            && !s.is_dead()
            && start.distance_to_sqr(pos) <= POI_RADIUS * POI_RADIUS
            && start.distance_to_sqr(pos) > POI_REACHED_SQR
            && !has_visited(&visited.0, visited.1, pos)
        {
            candidates.push(pos);
        }
    }
    if candidates.is_empty() {
        // Everything nearby was visited: start the tour again.
        if let Some(state) = crate::mob::state_mut(store, key) {
            state.raid_visited_len = 0;
        }
        return None;
    }
    let pos = candidates[rng.next_int(candidates.len() as i32) as usize];
    let poi = [
        pos.x.floor() as i32,
        pos.y.floor() as i32,
        pos.z.floor() as i32,
    ];
    if let Some(state) = crate::mob::state_mut(store, key) {
        state.raid_poi = Some(poi);
    }
    Some(ferrite_math::Vec3::new(
        f64::from(poi[0]) + 0.5,
        f64::from(poi[1]),
        f64::from(poi[2]) + 0.5,
    ))
}

#[cfg(test)]
mod village_walk_tests {
    use super::*;
    use crate::mob::{MobKind, new_mob};
    use crate::rng::Rng;
    use crate::store::EntityStore;
    use ferrite_math::Vec3;

    #[test]
    fn raider_in_the_village_walks_between_villagers_and_ignores_far_ones() {
        let mut store = EntityStore::default();
        let mut rng = Rng::new(1);
        let raider = store.insert(new_mob(
            MobKind::Pillager,
            Vec3::new(0.5, 64.0, 0.5),
            &mut rng,
        ));
        store.insert(new_mob(
            MobKind::Villager,
            Vec3::new(10.5, 64.0, 0.5),
            &mut rng,
        ));
        store.insert(new_mob(
            MobKind::Villager,
            Vec3::new(200.5, 64.0, 0.5),
            &mut rng,
        ));
        let start = Vec3::new(0.5, 64.0, 0.5);
        assert!(move_through_village(&mut store, raider, start, &mut rng).is_none());
        crate::mob::state_mut(&mut store, raider).unwrap().raid_home = Some([0, 64, 0]);
        let goal = move_through_village(&mut store, raider, start, &mut rng).unwrap();
        assert!((goal.x - 10.5).abs() < 1.0, "heads for the near villager");
        // Arriving clears the point of interest and, with none left, the goal ends.
        assert!(
            move_through_village(&mut store, raider, Vec3::new(10.0, 64.0, 0.5), &mut rng)
                .is_none()
        );
        assert!(
            crate::mob::state(&store, raider)
                .unwrap()
                .raid_poi
                .is_none()
        );
    }
}

#[cfg(test)]
mod visited_tests {
    use super::*;
    use crate::mob::{MobKind, new_mob};
    use crate::rng::Rng;
    use crate::store::EntityStore;
    use ferrite_math::Vec3;

    #[test]
    fn a_raider_tours_every_point_before_repeating_and_remembers_at_most_fifteen() {
        let mut store = EntityStore::default();
        let mut rng = Rng::new(2);
        let raider = store.insert(new_mob(
            MobKind::Pillager,
            Vec3::new(0.5, 64.0, 0.5),
            &mut rng,
        ));
        crate::mob::state_mut(&mut store, raider).unwrap().raid_home = Some([0, 64, 0]);
        for x in [10.5, 20.5, 30.5] {
            store.insert(new_mob(
                MobKind::Villager,
                Vec3::new(x, 64.0, 0.5),
                &mut rng,
            ));
        }
        let mut seen = Vec::new();
        let mut pos = Vec3::new(0.5, 64.0, 0.5);
        for _ in 0..3 {
            let goal = move_through_village(&mut store, raider, pos, &mut rng).unwrap();
            assert!(
                !seen.contains(&goal.x.floor()),
                "visited {seen:?}, again {goal:?}"
            );
            seen.push(goal.x.floor());
            pos = goal;
            // Arrive: the next call records the point as visited and picks the next.
            let _ = move_through_village(&mut store, raider, pos, &mut rng);
            crate::mob::state_mut(&mut store, raider).unwrap().raid_poi = None;
        }
        assert_eq!(seen.len(), 3);
        let state = crate::mob::state_mut(&mut store, raider).unwrap();
        for i in 0..40 {
            remember_visited(state, [i * 8, 64, 0]);
        }
        assert_eq!(state.raid_visited_len, 15);
    }
}

#[cfg(test)]
mod pathing_tests {
    use super::*;
    use crate::mob::{MobKind, new_mob};
    use crate::rng::Rng;
    use crate::store::EntityStore;
    use ferrite_math::Vec3;

    #[test]
    fn far_raider_heads_toward_the_raid_centre_and_stops_inside() {
        let mut store = EntityStore::default();
        let mut rng = Rng::new(1);
        let key = store.insert(new_mob(
            MobKind::Pillager,
            Vec3::new(100.5, 64.0, 0.5),
            &mut rng,
        ));
        assert!(pathfind_to_raid(&store, key, Vec3::new(100.5, 64.0, 0.5), &mut rng).is_none());
        crate::mob::state_mut(&mut store, key).unwrap().raid_home = Some([0, 64, 0]);
        let t = pathfind_to_raid(&store, key, Vec3::new(100.5, 64.0, 0.5), &mut rng).unwrap();
        assert!(t.x < 100.5, "moves west toward the centre");
        assert!(t.x > 100.5 - 15.1);
        assert!(pathfind_to_raid(&store, key, Vec3::new(10.5, 64.0, 0.5), &mut rng).is_none());
    }

    #[test]
    fn a_targeting_raider_keeps_fighting() {
        let mut store = EntityStore::default();
        let mut rng = Rng::new(1);
        let key = store.insert(new_mob(
            MobKind::Vindicator,
            Vec3::new(100.5, 64.0, 0.5),
            &mut rng,
        ));
        let st = crate::mob::state_mut(&mut store, key).unwrap();
        st.raid_home = Some([0, 64, 0]);
        st.target = Some(uuid::Uuid::nil());
        assert!(pathfind_to_raid(&store, key, Vec3::new(100.5, 64.0, 0.5), &mut rng).is_none());
    }
}
