//! Drowned daylight water goals (vanilla 26.3 `Drowned$DrownedGoToWaterGoal`,
//! `DrownedGoToBeachGoal`, `DrownedSwimUpGoal`).
//!
//! All three only run while it is bright outside and the drowned has no target:
//! - **GoToWater**: out of water, pick a random water block (up to 10 tries, ±20 horizontal,
//!   ±10 vertical) and walk to it.
//! - **SwimUp**: in water deeper than `SEA_LEVEL - 2`, swim toward the surface.
//! - **GoToBeach**: at the surface, walk to a dry block within 8 horizontal / 2 vertical.

use crate::physics::BlockGetter;
use crate::rng::Rng;
use crate::spawn::is_solid;
use crate::turtle::{SEA_LEVEL, block_center, is_water_block};
use ferrite_math::Vec3;

const WATER_TRIES: u32 = 10;
const WATER_RANGE: i32 = 20;
const WATER_RANGE_Y: i32 = 10;
const BEACH_RANGE: i32 = 8;
const BEACH_RANGE_Y: i32 = 2;

fn block_at(pos: Vec3) -> [i32; 3] {
    [
        pos.x.floor() as i32,
        pos.y.floor() as i32,
        pos.z.floor() as i32,
    ]
}

/// The point a daylight drowned should move toward, or `None` when no goal applies.
pub fn daylight_target(
    blocks: &impl BlockGetter,
    start: Vec3,
    in_water: bool,
    bright: bool,
    rng: &mut Rng,
) -> Option<Vec3> {
    if !bright {
        return None;
    }
    let base = block_at(start);
    if !in_water {
        for _ in 0..WATER_TRIES {
            let at = [
                base[0] + rng.next_int(WATER_RANGE * 2 + 1) - WATER_RANGE,
                base[1] + rng.next_int(WATER_RANGE_Y * 2 + 1) - WATER_RANGE_Y,
                base[2] + rng.next_int(WATER_RANGE * 2 + 1) - WATER_RANGE,
            ];
            if is_water_block(blocks, at) {
                return Some(block_center(at));
            }
        }
        return None;
    }
    if base[1] < SEA_LEVEL - 2 {
        return Some(Vec3::new(
            start.x + f64::from(rng.next_int(5) - 2),
            f64::from(SEA_LEVEL),
            start.z + f64::from(rng.next_int(5) - 2),
        ));
    }
    for _ in 0..WATER_TRIES {
        let at = [
            base[0] + rng.next_int(BEACH_RANGE * 2 + 1) - BEACH_RANGE,
            base[1] + rng.next_int(BEACH_RANGE_Y * 2 + 1) - BEACH_RANGE_Y,
            base[2] + rng.next_int(BEACH_RANGE * 2 + 1) - BEACH_RANGE,
        ];
        let standable = !is_water_block(blocks, at)
            && !blocks
                .block_state(at[0], at[1], at[2])
                .is_some_and(is_solid)
            && blocks
                .block_state(at[0], at[1] - 1, at[2])
                .is_some_and(is_solid);
        if standable {
            return Some(block_center(at));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::tests::TestWorld;

    fn water() -> u16 {
        ferrite_data::blocks::default_state("water").unwrap()
    }

    #[test]
    fn night_drowned_has_no_goal() {
        let world = TestWorld::flat(63);
        let mut rng = Rng::new(1);
        assert!(
            daylight_target(&world, Vec3::new(0.5, 63.0, 0.5), false, false, &mut rng).is_none()
        );
    }

    #[test]
    fn dry_daylight_drowned_heads_for_water() {
        let mut world = TestWorld::flat(63);
        for x in -3..=3 {
            for z in -3..=3 {
                world.blocks.insert((x, 62, z), water());
            }
        }
        let mut rng = Rng::new(7);
        let found = (0..50).find_map(|_| {
            daylight_target(&world, Vec3::new(10.5, 63.0, 0.5), false, true, &mut rng)
        });
        let t = found.expect("water within range is found");
        assert!(is_water_block(&world, block_at(t)));
    }

    #[test]
    fn deep_drowned_swims_up() {
        let mut world = TestWorld::flat(40);
        for y in 40..70 {
            world.blocks.insert((0, y, 0), water());
        }
        let mut rng = Rng::new(3);
        let t = daylight_target(&world, Vec3::new(0.5, 50.0, 0.5), true, true, &mut rng).unwrap();
        assert_eq!(t.y, f64::from(SEA_LEVEL));
    }

    #[test]
    fn surface_drowned_walks_to_the_beach() {
        let mut world = TestWorld::flat(62);
        for x in -20..=0 {
            for z in -20..=20 {
                world.blocks.insert((x, 62, z), water());
            }
        }
        let mut rng = Rng::new(5);
        let t = (0..50)
            .find_map(|_| daylight_target(&world, Vec3::new(-1.5, 62.0, 0.5), true, true, &mut rng))
            .expect("dry land is within 8 blocks");
        assert!(!is_water_block(&world, block_at(t)));
    }
}
