//! Ocelot trust and player avoidance (vanilla 26.3 `Ocelot.reassessTrustingGoals`,
//! `OcelotAvoidEntityGoal`, `Ocelot.mobInteract`).
//!
//! A wild ocelot that does not trust players avoids them within 16 blocks, walking at 0.8 and
//! sprinting at 1.33 once one is within 7 blocks. Feeding it raw cod or salmon gives a 1 in 3
//! chance that it starts trusting (the synched `TRUSTING` flag), after which it ignores players.

use crate::EntityKey;
use crate::ai::Target;
use crate::metadata::ocelot;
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
