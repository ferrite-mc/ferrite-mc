//! Tamed cat goals: `CatRelaxOnOwnerGoal` (3), `CatLieOnBlockGoal` (5) and `CatSitOnBlockGoal`
//! (7). A tamed cat that is not told to sit walks to a bed, chest or lit furnace and rests on
//! it, and curls up beside a sleeping owner and may leave a gift in the morning.

use crate::mob::{self, MobKind};
use crate::physics::BlockGetter;
use crate::rng::Rng;
use crate::{EntityKey, EntityStore};
use ferrite_math::Vec3;
use std::collections::HashSet;
use uuid::Uuid;

/// Vanilla `Cat$CatRelaxOnOwnerGoal`/`CatLieOnBlockGoal` move speed (`1.1`).
pub const LIE_SPEED: f64 = 1.1;
/// `CatSitOnBlockGoal` move speed.
pub const SIT_SPEED: f64 = 0.8;
/// `gameplay/cat_morning_gift` loot table.
pub const GIFT_TABLE: &str = "minecraft:gameplay/cat_morning_gift";
/// The morning value of the `cat_waking_up_gift_chance` environment attribute.
pub const GIFT_CHANCE: f64 = 0.7;
/// `Player.getSleepTimer() >= 100` ticks makes a night count as slept for the gift.
const GIFT_SLEEP_TICKS: u16 = 100;

/// Which cat goal is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Goal {
    #[default]
    None,
    Relax,
    Lie,
    Sit,
}

/// What a cat wants this tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// Nothing; lower goals run.
    Idle,
    /// Hold position (already resting on the block).
    Rest,
    /// Walk to `to` at `speed`.
    Walk { to: Vec3, speed: f64 },
    /// The owner woke up after a long sleep and this cat leaves a gift.
    Gift { owner: Uuid },
}

fn block_name(blocks: &impl BlockGetter, pos: [i32; 3]) -> Option<(&'static str, bool)> {
    let state = blocks.block_state(pos[0], pos[1], pos[2])?;
    let (name, props) = ferrite_data::blocks::state(state)?;
    let lit = props.iter().any(|&(k, v)| k == "lit" && v == "true");
    Some((name, lit))
}

fn bed_head(blocks: &impl BlockGetter, pos: [i32; 3]) -> bool {
    blocks
        .block_state(pos[0], pos[1], pos[2])
        .and_then(ferrite_data::blocks::state)
        .is_some_and(|(_, props)| props.iter().any(|&(k, v)| k == "part" && v == "head"))
}

fn air_above(blocks: &impl BlockGetter, pos: [i32; 3]) -> bool {
    blocks
        .block_state(pos[0], pos[1] + 1, pos[2])
        .is_none_or(|s| ferrite_data::blocks::state(s).is_some_and(|(n, _)| n.ends_with("air")))
}

/// `CatLieOnBlockGoal.isValidTarget`: free space above a block in `#cats_can_lie_on`.
pub fn lie_valid(blocks: &impl BlockGetter, pos: [i32; 3]) -> bool {
    air_above(blocks, pos)
        && block_name(blocks, pos)
            .is_some_and(|(name, _)| ferrite_data::tags::contains("block", "cats_can_lie_on", name))
}

/// `CatSitOnBlockGoal.isValidTarget`: free space above a chest, lit furnace or bed head.
pub fn sit_valid(blocks: &impl BlockGetter, pos: [i32; 3]) -> bool {
    if !air_above(blocks, pos) {
        return false;
    }
    let Some((name, lit)) = block_name(blocks, pos) else {
        return false;
    };
    if !ferrite_data::tags::contains("block", "cats_can_sit_on", name) {
        return false;
    }
    if name == "minecraft:furnace" {
        return lit;
    }
    if ferrite_data::tags::contains("block", "beds", name) {
        return bed_head(blocks, pos);
    }
    true
}

fn nearest(
    from: Vec3,
    range: i32,
    vertical: i32,
    check: impl Fn([i32; 3]) -> bool,
) -> Option<[i32; 3]> {
    let (bx, by, bz) = (
        from.x.floor() as i32,
        from.y.floor() as i32,
        from.z.floor() as i32,
    );
    let mut best: Option<(f64, [i32; 3])> = None;
    for dy in -vertical..=vertical {
        for dx in -range..=range {
            for dz in -range..=range {
                let pos = [bx + dx, by + dy, bz + dz];
                let d = f64::from(dx * dx + dz * dz) + f64::from(dy * dy);
                if best.is_some_and(|(b, _)| b <= d) {
                    continue;
                }
                if check(pos) {
                    best = Some((d, pos));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

fn top_centre(pos: [i32; 3]) -> Vec3 {
    Vec3::new(
        f64::from(pos[0]) + 0.5,
        f64::from(pos[1]) + 1.0,
        f64::from(pos[2]) + 0.5,
    )
}

/// `Cat$CatRelaxOnOwnerGoal.spaceIsOccupied`: another cat already lying or relaxed near the bed.
fn space_occupied(store: &EntityStore, me: EntityKey, bed: [i32; 3]) -> bool {
    store.keys().iter().any(|&k| {
        k != me
            && mob::state(store, k)
                .is_some_and(|s| s.kind == MobKind::Cat && (s.cat_lying || s.cat_relax))
            && store.pos(k).is_some_and(|p| {
                (p.x - f64::from(bed[0]) - 0.5).abs() <= 2.5
                    && (p.y - f64::from(bed[1])).abs() <= 3.0
                    && (p.z - f64::from(bed[2]) - 0.5).abs() <= 2.5
            })
    })
}

fn stop(store: &mut EntityStore, key: EntityKey) {
    if let Some(state) = mob::state_mut(store, key) {
        if state.cat_posing {
            state.sitting = false;
        }
        state.cat_posing = false;
        state.cat_lying = false;
        state.cat_relax = false;
        state.cat_goal = Goal::None;
        state.cat_block = None;
        state.cat_stay = 0;
    }
}

/// Runs the relax (3) and lie (5) goals, which outrank `FollowOwnerGoal`.
pub fn tick_high(
    store: &mut EntityStore,
    key: EntityKey,
    blocks: &impl BlockGetter,
    start: Vec3,
    owners: &[(Uuid, Vec3)],
    sleepers: &ferrite_math::fx::FxSet<Uuid>,
    rng: &mut Rng,
) -> Step {
    let Some(state) = mob::state(store, key).copied() else {
        return Step::Idle;
    };
    let Some(owner) = state.owner.filter(|_| state.kind == MobKind::Cat) else {
        return Step::Idle;
    };
    // A cat the player told to sit (not our own pose) does nothing.
    if state.sitting && !state.cat_posing {
        if state.cat_goal != Goal::None {
            stop(store, key);
        }
        return Step::Idle;
    }
    let owner_pos = owners.iter().find(|(u, _)| *u == owner).map(|(_, p)| *p);
    let owner_asleep = sleepers.contains(&owner);

    match state.cat_goal {
        Goal::Relax => {
            let bed_free = owner_pos.is_some_and(|p| {
                !space_occupied(
                    store,
                    key,
                    [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32],
                )
            });
            if !owner_asleep || !bed_free {
                let slept = state.cat_sleep >= GIFT_SLEEP_TICKS;
                stop(store, key);
                if slept && rng.next_f64() < GIFT_CHANCE {
                    return Step::Gift { owner };
                }
                return Step::Idle;
            }
            let p = owner_pos.unwrap_or(start);
            let near = start.distance_to_sqr(p) <= 2.25;
            if let Some(s) = mob::state_mut(store, key) {
                s.cat_sleep = s.cat_sleep.saturating_add(1);
                s.cat_lying = near;
                s.cat_relax = near;
            }
            return if near {
                Step::Rest
            } else {
                Step::Walk {
                    to: p,
                    speed: LIE_SPEED,
                }
            };
        }
        Goal::Lie => {
            let Some(block) = state.cat_block else {
                stop(store, key);
                return Step::Idle;
            };
            if state.cat_stay == 0 || !lie_valid(blocks, block) {
                stop(store, key);
                if let Some(s) = mob::state_mut(store, key) {
                    s.cat_delay = LIE_INTERVAL;
                }
                return Step::Idle;
            }
            let goal = top_centre(block);
            let reached = start.distance_to_sqr(goal) <= 1.0;
            if let Some(s) = mob::state_mut(store, key) {
                s.sitting = true;
                s.cat_posing = true;
                s.cat_lying = reached;
                if reached {
                    s.cat_stay -= 1;
                }
            }
            return if reached {
                Step::Rest
            } else {
                Step::Walk {
                    to: goal,
                    speed: LIE_SPEED,
                }
            };
        }
        Goal::Sit => return Step::Idle,
        Goal::None => {}
    }

    // Start CatRelaxOnOwnerGoal: owner asleep within 10 blocks on a bed with free space.
    if owner_asleep
        && let Some(p) = owner_pos
        && start.distance_to_sqr(p) <= 100.0
    {
        let bed = [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32];
        let on_lie_block = block_name(blocks, bed).is_some_and(|(name, _)| {
            ferrite_data::tags::contains("block", "cats_can_lie_on", name)
        });
        if on_lie_block && !space_occupied(store, key, bed) {
            if let Some(s) = mob::state_mut(store, key) {
                s.cat_goal = Goal::Relax;
                s.cat_sleep = 0;
                s.sitting = true;
                s.cat_posing = true;
            }
            return Step::Walk {
                to: p,
                speed: LIE_SPEED,
            };
        }
    }

    // Start CatLieOnBlockGoal (a `MoveToBlockGoal` that retries every 40 ticks).
    if let Some(s) = mob::state_mut(store, key) {
        if s.cat_delay > 0 {
            s.cat_delay -= 1;
            return Step::Idle;
        }
        s.cat_delay = LIE_INTERVAL;
    }
    if let Some(block) = nearest(start, 8, 6, |p| lie_valid(blocks, p)) {
        if let Some(s) = mob::state_mut(store, key) {
            s.cat_goal = Goal::Lie;
            s.cat_block = Some(block);
            s.cat_stay = stay_ticks(rng);
            s.sitting = true;
            s.cat_posing = true;
        }
        return Step::Walk {
            to: top_centre(block),
            speed: LIE_SPEED,
        };
    }
    Step::Idle
}

/// `MoveToBlockGoal.maxStayTicks`: `nextInt(nextInt(1200) + 1200) + 1200`.
fn stay_ticks(rng: &mut Rng) -> u16 {
    let bound = rng.next_int(1200) + 1200;
    (rng.next_int(bound) + 1200) as u16
}

/// Runs `CatSitOnBlockGoal` (7), which only gets a turn when nothing above it walked.
pub fn tick_sit(
    store: &mut EntityStore,
    key: EntityKey,
    blocks: &impl BlockGetter,
    start: Vec3,
    rng: &mut Rng,
) -> Step {
    let Some(state) = mob::state(store, key).copied() else {
        return Step::Idle;
    };
    if state.kind != MobKind::Cat || state.owner.is_none() {
        return Step::Idle;
    }
    if state.sitting && !state.cat_posing {
        return Step::Idle;
    }
    if state.cat_goal == Goal::Sit {
        let Some(block) = state.cat_block else {
            stop(store, key);
            return Step::Idle;
        };
        if state.cat_stay == 0 || !sit_valid(blocks, block) {
            stop(store, key);
            return Step::Idle;
        }
        let goal = top_centre(block);
        let reached = start.distance_to_sqr(goal) <= 1.0;
        if let Some(s) = mob::state_mut(store, key) {
            s.sitting = reached;
            s.cat_posing = true;
            if reached {
                s.cat_stay -= 1;
            }
        }
        return if reached {
            Step::Rest
        } else {
            Step::Walk {
                to: goal,
                speed: SIT_SPEED,
            }
        };
    }
    if state.cat_goal != Goal::None {
        return Step::Idle;
    }
    if let Some(s) = mob::state_mut(store, key) {
        if s.cat_delay > 0 {
            s.cat_delay -= 1;
            return Step::Idle;
        }
        s.cat_delay = (200 + rng.next_int(200)) as u16;
    }
    if let Some(block) = nearest(start, 8, 1, |p| sit_valid(blocks, p)) {
        if let Some(s) = mob::state_mut(store, key) {
            s.cat_goal = Goal::Sit;
            s.cat_block = Some(block);
            s.cat_stay = stay_ticks(rng);
        }
        return Step::Walk {
            to: top_centre(block),
            speed: SIT_SPEED,
        };
    }
    Step::Idle
}

/// Writes the lying and relax metadata of a cat.
pub fn write_metadata(metadata: &mut crate::metadata::Metadata, state: &mob::MobState) {
    use ferrite_protocol::packets::play::MetaValue;
    metadata.set(
        crate::tame::CAT_IS_LYING_INDEX,
        MetaValue::Boolean(state.cat_lying),
    );
    metadata.set(
        crate::tame::CAT_RELAX_STATE_ONE_INDEX,
        MetaValue::Boolean(state.cat_relax),
    );
}

/// `CatLieOnBlockGoal.nextStartTick`.
const LIE_INTERVAL: u16 = 40;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::{MobEvent, MobRules, Target, tick_full};
    use crate::mob::new_mob;
    use crate::physics::tests::TestWorld;

    fn tame_cat(store: &mut EntityStore, owner: Uuid, at: Vec3, rng: &mut Rng) -> EntityKey {
        let key = store.insert(new_mob(MobKind::Cat, at, rng));
        mob::state_mut(store, key).unwrap().owner = Some(owner);
        key
    }

    #[test]
    fn a_tamed_cat_lies_down_on_a_nearby_bed() {
        let owner = Uuid::from_u128(1);
        let mut store = EntityStore::default();
        let mut rng = Rng::new(3);
        let mut world = TestWorld::flat(64);
        world.blocks.insert(
            (4, 64, 0),
            ferrite_data::blocks::default_state("white_bed").unwrap(),
        );
        let targets = [Target {
            uuid: owner,
            pos: Vec3::new(8.0, 64.0, 0.5),
        }];
        let cat = tame_cat(&mut store, owner, Vec3::new(0.5, 64.0, 0.5), &mut rng);
        let mut lay = false;
        for _ in 0..400 {
            tick_full(
                &mut store,
                &world,
                &targets,
                &MobRules::default(),
                &[],
                &[],
                &mut rng,
            );
            lay |= mob::state(&store, cat).unwrap().cat_lying;
        }
        assert!(lay, "the cat settles on the bed");
        let state = mob::state(&store, cat).unwrap();
        assert_eq!(state.cat_goal, Goal::Lie);
        assert!(state.sitting, "lying cats are in the sitting pose");
    }

    #[test]
    fn a_tamed_cat_sits_on_a_chest_and_a_wild_one_ignores_it() {
        let owner = Uuid::from_u128(2);
        let mut rng = Rng::new(5);
        let mut world = TestWorld::flat(64);
        world.blocks.insert(
            (3, 64, 0),
            ferrite_data::blocks::default_state("chest").unwrap(),
        );
        let targets = [Target {
            uuid: owner,
            pos: Vec3::new(8.0, 64.0, 0.5),
        }];
        let sat = |tame: bool, rng: &mut Rng| {
            let mut store = EntityStore::default();
            let key = store.insert(new_mob(MobKind::Cat, Vec3::new(0.5, 64.0, 0.5), rng));
            if tame {
                mob::state_mut(&mut store, key).unwrap().owner = Some(owner);
            }
            let mut sat = false;
            for _ in 0..900 {
                tick_full(
                    &mut store,
                    &world,
                    &targets,
                    &MobRules::default(),
                    &[],
                    &[],
                    rng,
                );
                sat |= mob::state(&store, key).unwrap().sitting;
            }
            sat
        };
        assert!(sat(true, &mut rng));
        assert!(!sat(false, &mut rng));
    }

    #[test]
    fn a_cat_beside_a_sleeping_owner_leaves_a_gift_when_they_wake() {
        let owner = Uuid::from_u128(3);
        let mut store = EntityStore::default();
        let mut rng = Rng::new(9);
        let mut world = TestWorld::flat(64);
        world.blocks.insert(
            (2, 64, 0),
            ferrite_data::blocks::default_state("white_bed").unwrap(),
        );
        let targets = [Target {
            uuid: owner,
            pos: Vec3::new(2.5, 64.0, 0.5),
        }];
        let cat = tame_cat(&mut store, owner, Vec3::new(0.5, 64.0, 0.5), &mut rng);
        let mut rules = MobRules::default();
        rules.sleepers.insert(owner);
        let mut relaxed = false;
        for _ in 0..150 {
            tick_full(&mut store, &world, &targets, &rules, &[], &[], &mut rng);
            relaxed |= mob::state(&store, cat).unwrap().cat_relax;
        }
        assert!(relaxed, "the cat curls up next to the sleeper");
        rules.sleepers.clear();
        let mut gifted = false;
        for _ in 0..5 {
            let evs = tick_full(&mut store, &world, &targets, &rules, &[], &[], &mut rng);
            gifted |= evs.iter().any(|e| matches!(e, MobEvent::CatGift { .. }));
        }
        // The morning chance is 70 %, so run a few nights if the first roll missed.
        let mut nights = 0;
        while !gifted && nights < 20 {
            nights += 1;
            rules.sleepers.insert(owner);
            for _ in 0..150 {
                tick_full(&mut store, &world, &targets, &rules, &[], &[], &mut rng);
            }
            rules.sleepers.clear();
            for _ in 0..5 {
                let evs = tick_full(&mut store, &world, &targets, &rules, &[], &[], &mut rng);
                gifted |= evs.iter().any(|e| matches!(e, MobEvent::CatGift { .. }));
            }
        }
        assert!(gifted, "a gift appears within a few nights");
    }
}
