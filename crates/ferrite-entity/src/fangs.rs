//! Evoker fangs (vanilla `EvokerFangs`): a jaw that rises after a warm-up, bites once and
//! disappears. The warm-up lives in [`EntityData::fuse`], counting down past zero.

use crate::store::{EntityData, EntityRecord, EntityStore, Flags};
use crate::{EntityKey, allocate_id, random_uuid};
use ferrite_math::Vec3;
use std::sync::OnceLock;
use uuid::Uuid;

/// Vanilla `EvokerFangs` dimensions.
pub const WIDTH: f64 = 0.5;
pub const HEIGHT: f64 = 0.8;
/// Vanilla `EvokerFangs.lifeTicks` start value.
pub const LIFE_TICKS: i32 = 22;
/// The warm-up value at which the jaws deal damage (`warmupDelayTicks == -8`).
pub const BITE_AT: i32 = -8;
/// Damage dealt by a bite (`EvokerFangs.dealDamageTo`).
pub const DAMAGE: f32 = 6.0;
/// Entity event the client uses to start the bite animation (`handleEntityEvent(4)`).
pub const STATUS_START: u8 = 4;

/// Entity type id of `minecraft:evoker_fangs`.
pub fn fangs_type() -> u16 {
    static KIND: OnceLock<u16> = OnceLock::new();
    *KIND.get_or_init(|| {
        ferrite_data::entity_props::by_name("evoker_fangs")
            .expect("vanilla has an evoker_fangs entity type")
            .id
    })
}

/// A fangs entity that bites after `warmup` ticks (vanilla `EvokerFangs` constructor).
pub fn new_fangs(pos: Vec3, warmup: i32, owner: Option<Uuid>) -> EntityRecord {
    let mut data = EntityData::new(allocate_id(), random_uuid(), fangs_type(), WIDTH, HEIGHT);
    data.fuse = Some(warmup);
    data.origin_owner = owner;
    data.metadata.clear_dirty();
    EntityRecord {
        pos,
        vel: Vec3::default(),
        flags: Flags::default(),
        data,
    }
}

/// Something a fangs entity did this tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FangsEvent {
    /// The warm-up ended; clients start the animation (entity event 4).
    Started(EntityKey, Vec3),
    /// The jaws closed: damage everything inside the bounding box inflated by (0.2, 0, 0.2).
    Bite { pos: Vec3, owner: Option<Uuid> },
}

/// Ticks every fangs entity (vanilla `EvokerFangs.tick`) and removes the spent ones.
pub fn tick_fangs(store: &mut EntityStore) -> Vec<FangsEvent> {
    if !store.has_fangs() {
        return Vec::new();
    }
    let kind = fangs_type();
    let mut events = Vec::new();
    for key in store.keys().to_vec() {
        let Some(pos) = store.pos(key) else {
            continue;
        };
        let Some(data) = store.data_mut(key) else {
            continue;
        };
        if data.kind != kind {
            continue;
        }
        let Some(fuse) = data.fuse else {
            continue;
        };
        let owner = data.origin_owner;
        let next = fuse - 1;
        data.fuse = Some(next);
        if next == -1 {
            events.push(FangsEvent::Started(key, pos));
        }
        if next == BITE_AT {
            events.push(FangsEvent::Bite { pos, owner });
        }
        // `lifeTicks` only counts down once the warm-up is over.
        if next < -LIFE_TICKS {
            store.remove(key);
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fangs_start_bite_and_expire_on_the_vanilla_schedule() {
        let mut store = EntityStore::default();
        let key = store.insert(new_fangs(Vec3::new(0.5, 64.0, 0.5), 3, None));
        let mut started = None;
        let mut bitten = None;
        let mut gone = None;
        for tick in 1..=60 {
            for ev in tick_fangs(&mut store) {
                match ev {
                    FangsEvent::Started(..) => started = Some(tick),
                    FangsEvent::Bite { .. } => bitten = Some(tick),
                }
            }
            if gone.is_none() && store.pos(key).is_none() {
                gone = Some(tick);
            }
        }
        assert_eq!(started, Some(4));
        assert_eq!(bitten, Some(11));
        assert_eq!(gone, Some(26));
    }
}
