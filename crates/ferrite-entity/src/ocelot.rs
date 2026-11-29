//! Ocelot trust and player avoidance (vanilla 26.3 `Ocelot.reassessTrustingGoals`,
//! `OcelotAvoidEntityGoal`, `Ocelot.mobInteract`).
//!
//! A wild ocelot that does not trust players avoids them within 16 blocks, walking at 0.8 and
//! sprinting at 1.33 once one is within 7 blocks. Feeding it raw cod or salmon gives a 1 in 3
//! chance that it starts trusting (the synched `TRUSTING` flag), after which it ignores players.

use crate::EntityKey;
use crate::ai::Target;
use crate::metadata::ocelot;
use crate::mob::{self, MobKind};
use crate::rng::Rng;
use crate::store::EntityStore;
use ferrite_math::Vec3;
use ferrite_protocol::packets::play::MetaValue;

/// `OcelotAvoidEntityGoal(Player, 16.0, 0.8, 1.33)`.
pub const AVOID_RADIUS: f64 = 16.0;
pub const WALK_SPEED: f64 = 0.8;
pub const SPRINT_SPEED: f64 = 1.33;
/// `AvoidEntityGoal.tick` switches to the sprint modifier inside 7 blocks (squared 49).
const SPRINT_RADIUS_SQR: f64 = 49.0;

/// `LeapAtTargetGoal(0.3)` vertical speed of cats and ocelots.
const LEAP_Y: f64 = 0.3;
/// Horizontal pounce speed (`LeapAtTargetGoal.start` scales the direction by 0.4).
const LEAP_XZ: f64 = 0.4;

/// Whether `kind` hunts `prey` (`NonTameRandomTargetGoal` for cats, `NearestAttackableTargetGoal`
/// for ocelots, plus baby turtles on land for both).
fn is_prey(hunter: MobKind, prey: &mob::MobState) -> bool {
    match prey.kind {
        MobKind::Rabbit => hunter == MobKind::Cat,
        MobKind::Chicken => hunter == MobKind::Ocelot,
        MobKind::Turtle => prey.age < 0,
        _ => false,
    }
}

/// What a hunting cat or ocelot wants this tick.
pub struct Hunt {
    pub goal: Vec3,
    pub speed: f64,
}

/// `OcelotAttackGoal` with `LeapAtTargetGoal`: wild cats chase rabbits, ocelots chase chickens,
/// both pounce from 2 to 4 blocks and bite for the attack damage. Walks at 0.8, sprints at 1.33
/// between 2 and 4 blocks and slows to 0.6 inside 15 blocks.
pub fn hunt(
    store: &mut EntityStore,
    key: EntityKey,
    start: Vec3,
    on_ground: bool,
    rng: &mut Rng,
) -> Option<Hunt> {
    let state = *mob::state(store, key)?;
    if !matches!(state.kind, MobKind::Cat | MobKind::Ocelot) || state.owner.is_some() {
        return None;
    }
    // Keep the current victim while it lives, else roll for a new nearest one (interval 10).
    let current = state.stare_target.and_then(|uuid| {
        store.keys().iter().copied().find(|&k| {
            store.data(k).is_some_and(|d| d.uuid == uuid)
                && mob::state(store, k).is_some_and(|s| !s.is_dead() && is_prey(state.kind, s))
        })
    });
    let victim = current.or_else(|| {
        if rng.next_int(10) != 0 {
            return None;
        }
        store
            .keys()
            .iter()
            .copied()
            .filter(|&k| {
                mob::state(store, k).is_some_and(|s| !s.is_dead() && is_prey(state.kind, s))
            })
            .filter_map(|k| {
                let p = store.pos(k)?;
                let dx = p.x - start.x;
                let dz = p.z - start.z;
                (dx * dx + dz * dz <= 256.0 && (p.y - start.y).abs() <= 4.0)
                    .then_some((k, dx * dx + dz * dz))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(k, _)| k)
    });
    let Some(victim) = victim else {
        if let Some(s) = mob::state_mut(store, key) {
            s.stare_target = None;
        }
        return None;
    };
    let uuid = store.data(victim)?.uuid;
    let pos = store.pos(victim)?;
    if let Some(s) = mob::state_mut(store, key) {
        s.stare_target = Some(uuid);
    }
    let d2 = start.distance_to_sqr(pos);
    // `LeapAtTargetGoal`: one roll in five from 2 to 4 blocks away while on the ground.
    if on_ground && (4.0..=16.0).contains(&d2) && rng.next_int(5) == 0 {
        let vel = store.vel(key).unwrap_or_default();
        let dir = Vec3::new(pos.x - start.x, 0.0, pos.z - start.z);
        let (x, z) = if dir.length_sqr() > 1.0e-7 {
            let n = dir.normalize();
            (n.x * LEAP_XZ + vel.x * 0.2, n.z * LEAP_XZ + vel.z * 0.2)
        } else {
            (vel.x, vel.z)
        };
        store.set_vel(key, Vec3::new(x, LEAP_Y, z));
    }
    // `OcelotAttackGoal.tick`: reach is twice the body width (0.6) squared.
    let reach_sqr = (0.6f64 * 2.0).powi(2);
    if d2 <= reach_sqr {
        let ready = mob::state(store, key).is_some_and(|s| s.attack_cooldown == 0);
        if ready {
            mob::hurt(store, victim, state.kind.attack_damage(), Some(start));
            if let Some(s) = mob::state_mut(store, key) {
                s.attack_cooldown = 20;
            }
        }
    }
    let speed = if d2 > reach_sqr && d2 < 16.0 {
        SPRINT_SPEED
    } else if d2 < 225.0 {
        0.6
    } else {
        WALK_SPEED
    };
    Some(Hunt { goal: pos, speed })
}

/// Whether the ocelot trusts players.
pub fn is_trusting(store: &EntityStore, key: EntityKey) -> bool {
    matches!(
        store
            .data(key)
            .and_then(|d| d.metadata.get(ocelot::TRUSTING)),
        Some(MetaValue::Boolean(true))
    )
}

/// Sets the synched `TRUSTING` flag.
pub fn set_trusting(store: &mut EntityStore, key: EntityKey, trusting: bool) {
    if let Some(data) = store.data_mut(key) {
        data.metadata
            .set(ocelot::TRUSTING, MetaValue::Boolean(trusting));
    }
}

/// `Ocelot.mobInteract` with fish: a 1 in 3 chance to start trusting. Returns the entity status
/// to broadcast (41 hearts when it trusts, 40 smoke otherwise).
pub fn feed_fish(store: &mut EntityStore, key: EntityKey, rng: &mut Rng) -> Option<u8> {
    if is_trusting(store, key) {
        return None;
    }
    if rng.next_int(3) == 0 {
        set_trusting(store, key, true);
        Some(41)
    } else {
        Some(40)
    }
}

/// The direction and speed modifier of an untrusting ocelot running from the nearest player.
pub fn avoid_players(
    store: &EntityStore,
    key: EntityKey,
    start: Vec3,
    players: &[Target],
) -> Option<(Vec3, f64)> {
    if is_trusting(store, key) {
        return None;
    }
    let nearest = players
        .iter()
        .filter(|p| start.distance_to_sqr(p.pos) <= AVOID_RADIUS * AVOID_RADIUS)
        .min_by(|a, b| {
            start
                .distance_to_sqr(a.pos)
                .total_cmp(&start.distance_to_sqr(b.pos))
        })?;
    let speed = if start.distance_to_sqr(nearest.pos) < SPRINT_RADIUS_SQR {
        SPRINT_SPEED
    } else {
        WALK_SPEED
    };
    Some((
        Vec3::new(start.x - nearest.pos.x, 0.0, start.z - nearest.pos.z),
        speed,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mob::{MobKind, new_mob};
    use uuid::Uuid;

    fn player(x: f64) -> Target {
        Target {
            uuid: Uuid::from_u128(1),
            pos: Vec3::new(x, 64.0, 0.5),
        }
    }

    #[test]
    fn untrusting_ocelots_avoid_players_within_sixteen_blocks_and_sprint_inside_seven() {
        let mut store = EntityStore::default();
        let key = store.insert(new_mob(
            MobKind::Ocelot,
            Vec3::new(0.5, 64.0, 0.5),
            &mut Rng::new(1),
        ));
        let start = Vec3::new(0.5, 64.0, 0.5);
        assert!(avoid_players(&store, key, start, &[player(20.0)]).is_none());
        let (away, speed) = avoid_players(&store, key, start, &[player(12.0)]).unwrap();
        assert!(away.x < 0.0);
        assert_eq!(speed, WALK_SPEED);
        let (_, speed) = avoid_players(&store, key, start, &[player(4.0)]).unwrap();
        assert_eq!(speed, SPRINT_SPEED);
        set_trusting(&mut store, key, true);
        assert!(avoid_players(&store, key, start, &[player(4.0)]).is_none());
    }

    #[test]
    fn one_in_three_fish_make_an_ocelot_trusting() {
        let mut rng = Rng::new(7);
        let mut trusted = 0;
        for _ in 0..3000 {
            let mut store = EntityStore::default();
            let key = store.insert(new_mob(
                MobKind::Ocelot,
                Vec3::new(0.5, 64.0, 0.5),
                &mut Rng::new(1),
            ));
            if feed_fish(&mut store, key, &mut rng) == Some(41) {
                assert!(is_trusting(&store, key));
                trusted += 1;
            }
        }
        assert!((800..1200).contains(&trusted), "{trusted}");
    }
}
