//! Panda rolling, lying on the back and sitting (vanilla 26.3 `Panda$PandaRollGoal`,
//! `PandaLieOnBackGoal`, `PandaSitGoal`).
//!
//! - **Roll**: an adult playful panda on the ground rolls (1/60 per tick, or 1/500 for any
//!   panda): 32 steps, with a forward and upward push on step 1.
//! - **Lie on back**: a lazy panda lies down (1/400 per tick, after a 200 tick cooldown) and
//!   gets up with 1/600 per tick (any panda: 1/2000), or when it touches water.
//! - **Sit**: only while holding an item in its mouth. Items on the ground and the item search
//!   are not modelled yet.
//!
//! The pose lives in the synched `FLAGS` byte (sneeze 2, roll 4, sit 8, on back 16); the roll
//! step counter reuses `special_timer` and the lie-down cooldown `special_cooldown`.

use crate::EntityKey;
use crate::metadata::panda;
use crate::mob;
use crate::rng::Rng;
use crate::store::EntityStore;
use ferrite_math::Vec3;
use ferrite_protocol::packets::play::MetaValue;

pub const FLAG_SNEEZE: i8 = 2;
pub const FLAG_ROLL: i8 = 4;
pub const FLAG_SIT: i8 = 8;
pub const FLAG_ON_BACK: i8 = 16;
pub const ROLL_STEPS: u16 = 32;
const LIE_COOLDOWN: u16 = 200;

const GENE_LAZY: i8 = 1;
const GENE_PLAYFUL: i8 = 3;
const GENE_BROWN: i8 = 4;
const GENE_WEAK: i8 = 5;

/// What the panda does this tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PandaStep {
    /// No pose goal is running; normal movement applies.
    Free,
    /// Sitting, lying or rolling: movement is suspended (the goals hold MOVE and LOOK).
    Frozen,
}

fn variant(main: i8, hidden: i8) -> i8 {
    if main == GENE_BROWN || main == GENE_WEAK {
        if main == hidden { main } else { 0 }
    } else {
        main
    }
}

fn byte(store: &EntityStore, key: EntityKey, index: u8) -> i8 {
    match store.data(key).and_then(|d| d.metadata.get(index)) {
        Some(MetaValue::Byte(b)) => *b,
        _ => 0,
    }
}

fn set_flags(store: &mut EntityStore, key: EntityKey, flags: i8) {
    if let Some(data) = store.data_mut(key) {
        data.metadata.set(panda::FLAGS, MetaValue::Byte(flags));
    }
}

/// `Panda$Gene.getRandom`: 1/16 each lazy, worried, playful and aggressive; 5/16 weak;
/// 2/16 brown; the rest normal.
pub fn random_gene(rng: &mut Rng) -> i8 {
    match rng.next_int(16) {
        0 => GENE_LAZY,
        1 => 2,
        2 => GENE_PLAYFUL,
        4 => 6,
        i if i < 9 => GENE_WEAK,
        i if i < 11 => GENE_BROWN,
        _ => 0,
    }
}

/// `Panda.isLazy` / `isPlayful`.
pub fn temperament(store: &EntityStore, key: EntityKey) -> (bool, bool) {
    let v = variant(
        byte(store, key, panda::MAIN_GENE),
        byte(store, key, panda::HIDDEN_GENE),
    );
    (v == GENE_LAZY, v == GENE_PLAYFUL)
}

/// Runs the three pose goals for one tick.
pub fn tick_panda(
    store: &mut EntityStore,
    key: EntityKey,
    on_ground: bool,
    in_water: bool,
    yaw_rad: f64,
    baby: bool,
    rng: &mut Rng,
) -> PandaStep {
    let flags = byte(store, key, panda::FLAGS);
    let (lazy, playful) = temperament(store, key);
    let Some(state) = mob::state(store, key) else {
        return PandaStep::Free;
    };
    let (counter, cooldown, mouth) = (
        state.special_timer,
        state.special_cooldown,
        state.equipment[0],
    );
    if let Some(state) = mob::state_mut(store, key) {
        state.special_cooldown = cooldown.saturating_sub(1);
    }

    if flags & FLAG_ROLL != 0 {
        let step = counter + 1;
        if step > ROLL_STEPS {
            set_flags(store, key, flags & !FLAG_ROLL);
            if let Some(state) = mob::state_mut(store, key) {
                state.special_timer = 0;
            }
            return PandaStep::Free;
        }
        if step == 1 {
            let speed = if baby { 0.1 } else { 0.2 };
            let push = Vec3::new(-yaw_rad.sin() * speed, 0.27, yaw_rad.cos() * speed);
            let vel = store.vel(key).unwrap_or_default();
            store.set_vel(
                key,
                Vec3::new(vel.x + push.x, vel.y + push.y, vel.z + push.z),
            );
        }
        if let Some(state) = mob::state_mut(store, key) {
            state.special_timer = step;
        }
        return PandaStep::Frozen;
    }
    if flags & FLAG_ON_BACK != 0 {
        if in_water || (!lazy && rng.next_int(600) == 1) || rng.next_int(2000) == 1 {
            set_flags(store, key, flags & !FLAG_ON_BACK);
            if let Some(state) = mob::state_mut(store, key) {
                state.special_cooldown = LIE_COOLDOWN;
            }
            return PandaStep::Free;
        }
        return PandaStep::Frozen;
    }
    if flags & FLAG_SIT != 0 {
        if in_water || (mouth == 0 && !lazy) || rng.next_int(2000) == 1 {
            set_flags(store, key, flags & !FLAG_SIT);
            return PandaStep::Free;
        }
        return PandaStep::Frozen;
    }
    // `Panda.canPerformAction`: not on the back, scared, eating, rolling or sitting (the pose
    // flags are already clear here). Scared and eating are not modelled.
    if !baby && playful && on_ground && (rng.next_int(60) == 1 || rng.next_int(500) == 1) {
        set_flags(store, key, flags | FLAG_ROLL);
        if let Some(state) = mob::state_mut(store, key) {
            state.special_timer = 0;
        }
        return PandaStep::Frozen;
    }
    if cooldown == 0 && lazy && rng.next_int(400) == 1 {
        set_flags(store, key, flags | FLAG_ON_BACK);
        return PandaStep::Frozen;
    }
    if !baby && !in_water && mouth != 0 && rng.next_int(100) == 0 {
        set_flags(store, key, flags | FLAG_SIT);
        return PandaStep::Frozen;
    }
    PandaStep::Free
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::EntityStore;

    fn spawn(main: i8, equipment_item: u16) -> (EntityStore, EntityKey) {
        let mut store = EntityStore::default();
        let mut rng = Rng::new(1);
        let key = store.insert(mob::new_mob(
            mob::MobKind::Panda,
            Vec3::new(0.5, 64.0, 0.5),
            &mut rng,
        ));
        if let Some(data) = store.data_mut(key) {
            data.metadata.set(panda::MAIN_GENE, MetaValue::Byte(main));
        }
        if let Some(state) = mob::state_mut(&mut store, key) {
            state.equipment[0] = equipment_item;
        }
        (store, key)
    }

    #[test]
    fn playful_panda_eventually_rolls_for_32_steps() {
        let (mut store, key) = spawn(GENE_PLAYFUL, 0);
        let mut rng = Rng::new(11);
        let mut ticks = 0;
        while byte(&store, key, panda::FLAGS) & FLAG_ROLL == 0 {
            tick_panda(&mut store, key, true, false, 0.0, false, &mut rng);
            ticks += 1;
            assert!(ticks < 100_000, "never rolled");
        }
        let mut frozen = 0;
        while byte(&store, key, panda::FLAGS) & FLAG_ROLL != 0 {
            tick_panda(&mut store, key, true, false, 0.0, false, &mut rng);
            frozen += 1;
        }
        assert_eq!(frozen, 33);
        assert!(store.vel(key).unwrap().y > 0.2);
    }

    #[test]
    fn lazy_panda_lies_down_and_gets_up_in_water() {
        let (mut store, key) = spawn(GENE_LAZY, 0);
        let mut rng = Rng::new(5);
        for _ in 0..200 {
            tick_panda(&mut store, key, true, false, 0.0, false, &mut rng);
        }
        let mut ticks = 0;
        while byte(&store, key, panda::FLAGS) & FLAG_ON_BACK == 0 {
            tick_panda(&mut store, key, true, false, 0.0, false, &mut rng);
            ticks += 1;
            assert!(ticks < 100_000);
        }
        let step = tick_panda(&mut store, key, true, true, 0.0, false, &mut rng);
        assert_eq!(step, PandaStep::Free);
        assert_eq!(byte(&store, key, panda::FLAGS) & FLAG_ON_BACK, 0);
    }

    #[test]
    fn random_gene_matches_vanilla_distribution() {
        let mut rng = Rng::new(2);
        let mut counts = [0u32; 7];
        for _ in 0..16_000 {
            counts[random_gene(&mut rng) as usize] += 1;
        }
        // weak 5/16 (ids 3 is PLAYFUL 1/16): 1000 each for the single-slot genes.
        for gene in [1usize, 2, 3, 6] {
            assert!(
                (700..1300).contains(&counts[gene]),
                "gene {gene}: {counts:?}"
            );
        }
        assert!((4000..6000).contains(&counts[5]), "{counts:?}");
        assert!((1700..2300).contains(&counts[4]), "{counts:?}");
    }

    #[test]
    fn normal_panda_never_rolls_or_lies() {
        let (mut store, key) = spawn(0, 0);
        let mut rng = Rng::new(9);
        for _ in 0..5000 {
            assert_eq!(
                tick_panda(&mut store, key, true, false, 0.0, false, &mut rng),
                PandaStep::Free
            );
        }
    }
}
