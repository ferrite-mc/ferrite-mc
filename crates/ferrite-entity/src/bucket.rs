//! Mob buckets (vanilla `Bucketable`): which mobs a water bucket picks up, and what the
//! filled bucket remembers until it is emptied again.

use crate::metadata::{axolotl, fish};
use crate::mob::MobKind;
use crate::store::EntityData;
use ferrite_nbt::{Compound, Tag};
use ferrite_protocol::packets::play::MetaValue;

/// The bucket item each bucketable mob fills.
const BUCKETS: [(MobKind, &str); 6] = [
    (MobKind::Axolotl, "minecraft:axolotl_bucket"),
    (MobKind::Cod, "minecraft:cod_bucket"),
    (MobKind::Pufferfish, "minecraft:pufferfish_bucket"),
    (MobKind::Salmon, "minecraft:salmon_bucket"),
    (MobKind::Tadpole, "minecraft:tadpole_bucket"),
    (MobKind::TropicalFish, "minecraft:tropical_fish_bucket"),
];

pub fn bucket_for(kind: MobKind) -> Option<&'static str> {
    BUCKETS
        .iter()
        .find(|(mob, _)| *mob == kind)
        .map(|(_, item)| *item)
}

pub fn mob_in(item: &str) -> Option<MobKind> {
    BUCKETS
        .iter()
        .find(|(_, bucket)| *bucket == item)
        .map(|(mob, _)| *mob)
}

/// What the bucket keeps about the mob (`bucket_entity_data`).
pub fn capture(data: &EntityData) -> Compound {
    let mut saved = Compound::new();
    let Some(state) = data.mob else {
        return saved;
    };
    if let Some(variant) = state.variant {
        saved.insert("Variant".into(), Tag::Int(i32::from(variant)));
    }
    saved.insert("Age".into(), Tag::Int(state.age));
    saved
}

/// Applies a bucket's data to the mob it releases and keeps that mob from despawning.
pub fn release(data: &mut EntityData, saved: &Compound) {
    let Some(state) = data.mob.as_mut() else {
        return;
    };
    if let Some(Tag::Int(variant)) = saved.get("Variant") {
        state.variant = u8::try_from(*variant).ok();
    }
    if let Some(Tag::Int(age)) = saved.get("Age") {
        state.age = *age;
    }
    state.persistent = true;
    let kind = state.kind;
    crate::mob::sync_state_metadata(data);
    let flag = match kind {
        MobKind::Axolotl => Some(axolotl::FROM_BUCKET),
        MobKind::Cod | MobKind::Pufferfish | MobKind::Salmon | MobKind::TropicalFish => {
            Some(fish::FROM_BUCKET)
        }
        _ => None,
    };
    if let Some(flag) = flag {
        data.metadata.set(flag, MetaValue::Boolean(true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mob::new_mob;
    use crate::rng::Rng;
    use ferrite_math::Vec3;

    #[test]
    fn a_bucketed_axolotl_keeps_its_variant_and_stays() {
        let mut rng = Rng::new(7);
        let mut caught = new_mob(MobKind::Axolotl, Vec3::ZERO, &mut rng);
        caught.data.mob.as_mut().unwrap().variant = Some(3);
        let saved = capture(&caught.data);

        let mut released = new_mob(MobKind::Axolotl, Vec3::ZERO, &mut rng);
        release(&mut released.data, &saved);
        let state = released.data.mob.unwrap();
        assert_eq!(state.variant, Some(3));
        assert!(state.persistent);
        assert_eq!(
            released.data.metadata.get(axolotl::FROM_BUCKET),
            Some(&MetaValue::Boolean(true))
        );
    }

    #[test]
    fn every_bucket_names_its_own_mob() {
        for (kind, item) in BUCKETS {
            assert!(ferrite_item::item_id(item).is_some(), "{item}");
            assert_eq!(mob_in(item), Some(kind));
            assert_eq!(bucket_for(kind), Some(item));
        }
        assert_eq!(mob_in("minecraft:water_bucket"), None);
    }
}
