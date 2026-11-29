//! Spear use for Zombie-family mobs and Zombified Piglin (the vanilla `SpearUseGoal`).
//!
//! The goal is a three-phase state machine: walk toward the target until within the approach
//! radius, charge (the spear is "in use" for [`combat::SPEAR_USE_DURATION`] ticks) and stab on
//! contact once the 12-tick kinetic delay has passed, then back off to a point 9..=11 blocks
//! away before engaging again. Constants come from the 26.3 jar (`SpearUseGoal(mob, 1.0, 1.0,
//! 10.0, 2.0)`); the pure functions here are driven from `ai.rs`.

use ferrite_math::Vec3;

use crate::combat;
use crate::rng::Rng;

/// Squared approach distance (`10.0` in the constructor).
pub const APPROACH_DISTANCE_SQR: f64 = 10.0 * 10.0;
/// Horizontal reach of a stab (`2.0` in the constructor).
pub const STAB_RANGE: f64 = 2.0;
/// `SpearUseGoal` `targetInRangeRadiusSq` (2.0 for zombies).
pub const TARGET_IN_RANGE_SQR: f64 = 2.0;
/// Ticks the mob runs away after a stab or an expired charge.
pub const MAX_FLEEING_TICKS: i32 = 100;
/// Back-off distance after a stab (vanilla cooldown distance 9..=11).
pub const COOLDOWN_DISTANCE_MIN: i32 = 9;
pub const COOLDOWN_DISTANCE_MAX: i32 = 11;
/// Run-up distance when repositioning (vanilla reposition distance 6..=7).
pub const REPOSITION_DISTANCE_MIN: i32 = 6;
pub const REPOSITION_DISTANCE_MAX: i32 = 7;

/// Per-mob spear state (`SpearUseState`: `engageTime`, `fleeingTime`, `awayPos`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SpearUse {
    /// Ticks of charge left; 0 when not charging.
    pub engage: i32,
    /// Ticks of retreat left; 0 when not retreating.
    pub fleeing: i32,
    /// Where the mob retreats to.
    pub away: Option<Vec3>,
    /// Position on the previous tick, to measure the charge speed.
    pub last_pos: Option<Vec3>,
    /// A run-up point 6..=7 blocks from the target the mob backs off to when it reached the
    /// target before the kinetic delay elapsed (`SpearUseGoal` repositioning).
    pub reposition: Option<Vec3>,
}

/// What the mob should do this tick.
#[derive(Debug, Clone, PartialEq)]
pub enum SpearAction {
    /// Too far away: chase the target normally.
    Approach,
    /// Charging: run at the target; no stab yet.
    Charge,
    /// Stab the target for `damage`.
    Stab { damage: f32 },
    /// Run to `to`.
    Retreat { to: Vec3 },
    /// Back off to `to` for a longer run-up, then charge again.
    Reposition { to: Vec3 },
}

impl SpearUse {
    /// Advances one tick. `dist_sqr` is the squared distance to the target.
    pub fn tick(
        &mut self,
        pos: Vec3,
        target: Vec3,
        dist_sqr: f64,
        attack_damage: f64,
        rng: &mut Rng,
    ) -> SpearAction {
        // Blocks per second over the last tick (relative speed against a standing target).
        let speed = self.last_pos.map_or(0.0, |prev| {
            let moved = pos - prev;
            (moved.x * moved.x + moved.z * moved.z).sqrt() * 20.0
        });
        self.last_pos = Some(pos);

        if self.fleeing > 0 {
            self.fleeing -= 1;
            let away = *self
                .away
                .get_or_insert_with(|| away_point(pos, target, rng));
            let dx = away.x - pos.x;
            let dz = away.z - pos.z;
            if self.fleeing == 0 || dx * dx + dz * dz < 2.25 {
                self.fleeing = 0;
                self.away = None;
            }
            return SpearAction::Retreat { to: away };
        }
        if self.engage == 0 {
            if dist_sqr > APPROACH_DISTANCE_SQR {
                return SpearAction::Approach;
            }
            self.engage = combat::SPEAR_USE_DURATION;
        }
        self.engage -= 1;
        if let Some(to) = self.reposition {
            let near = (to.x - pos.x).powi(2) + (to.z - pos.z).powi(2) < 2.25;
            if near || self.engage <= 0 {
                self.reposition = None;
            } else {
                return SpearAction::Reposition { to };
            }
        }
        let elapsed = combat::SPEAR_USE_DURATION - self.engage;
        let delay = combat::SPEAR_KINETIC_WEAPON.delay_ticks;
        let dx = target.x - pos.x;
        let dz = target.z - pos.z;
        let in_reach = dx * dx + dz * dz <= STAB_RANGE * STAB_RANGE + 1.0;
        // The player-side `KineticCondition` also demands a minimum relative speed (4.6 blocks/s
        // for damage), which an ordinary mob walking speed (about 3-4 blocks/s) never reaches, so
        // mobs only honor the duration window; the speed still scales the damage.
        if elapsed > delay
            && in_reach
            && elapsed - delay <= combat::SPEAR_KINETIC_WEAPON.damage.max_duration_ticks
        {
            self.begin_retreat();
            return SpearAction::Stab {
                damage: combat::kinetic_damage(attack_damage, speed),
            };
        }
        if self.engage <= 0 {
            self.begin_retreat();
            return SpearAction::Charge;
        }
        if dist_sqr < TARGET_IN_RANGE_SQR {
            // `SpearUseGoal`: within the target-in-range radius (squared 2.0) the mob backs off
            // for a run-up instead of pressing against the target.
            let to = away_point_between(
                pos,
                target,
                REPOSITION_DISTANCE_MIN,
                REPOSITION_DISTANCE_MAX,
                rng,
            );
            self.reposition = Some(to);
            return SpearAction::Reposition { to };
        }
        SpearAction::Charge
    }

    fn begin_retreat(&mut self) {
        self.engage = 0;
        self.fleeing = MAX_FLEEING_TICKS;
        self.away = None;
    }

    /// Clears the state (target lost or the spear was dropped).
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// A point 9..=11 blocks from `target`, on the far side of `pos`.
fn away_point(pos: Vec3, target: Vec3, rng: &mut Rng) -> Vec3 {
    away_point_between(
        pos,
        target,
        COOLDOWN_DISTANCE_MIN,
        COOLDOWN_DISTANCE_MAX,
        rng,
    )
}

/// `LandRandomPos.getPosAway(mob, min - d, max - d, 7, target)`: the distance is
/// `lerp(sqrt(nextDouble), lo, hi)` (`lo`, `hi` floored at 0 and 1 for the retreat, unclamped
/// for the run-up) and the direction is the line away from the target turned by up to 90 degrees
/// either way (`RandomPos.generateRandomDirectionWithinRadians`), so the mob scatters instead of
/// walking a perfect line.
fn away_point_between(pos: Vec3, target: Vec3, min: i32, max: i32, rng: &mut Rng) -> Vec3 {
    let dx = pos.x - target.x;
    let dz = pos.z - target.z;
    let d = (dx * dx + dz * dz).sqrt();
    let (lo, hi) = if min == COOLDOWN_DISTANCE_MIN {
        ((f64::from(min) - d).max(0.0), (f64::from(max) - d).max(1.0))
    } else {
        (f64::from(min) - d, f64::from(max) - d)
    };
    let travel = lo + rng.next_f64().sqrt() * (hi - lo);
    let half_pi = std::f64::consts::FRAC_PI_2;
    let angle = dz.atan2(dx) - half_pi + (2.0 * f64::from(rng.next_f32()) - 1.0) * half_pi;
    Vec3::new(
        pos.x - travel * angle.sin(),
        pos.y,
        pos.z + travel * angle.cos(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f64) -> Vec3 {
        Vec3::new(x, 64.0, 0.0)
    }

    #[test]
    fn far_targets_are_approached_not_charged() {
        let mut s = SpearUse::default();
        let mut rng = Rng::new(1);
        let a = s.tick(v(0.0), v(30.0), 900.0, 2.0, &mut rng);
        assert_eq!(a, SpearAction::Approach);
        assert_eq!(s.engage, 0);
    }

    #[test]
    fn charge_stabs_after_the_delay_then_retreats_9_to_11_blocks() {
        let mut s = SpearUse::default();
        let mut rng = Rng::new(7);
        let target = v(30.0);
        let mut pos = v(21.0);
        let mut stab = None;
        for _ in 0..200 {
            let dist_sqr = (target.x - pos.x).powi(2);
            match s.tick(pos, target, dist_sqr, 2.0, &mut rng) {
                SpearAction::Stab { damage } => {
                    stab = Some(damage);
                    break;
                }
                _ => pos = v(pos.x + 0.3),
            }
        }
        let damage = stab.expect("charge ends in a stab");
        // 0.3 blocks/tick = 6 blocks/s; floor(6 * 0.95) = 5 on top of the base damage.
        assert_eq!(damage, 7.0);
        assert_eq!(s.fleeing, MAX_FLEEING_TICKS);
        let SpearAction::Retreat { to } = s.tick(pos, target, 0.0, 2.0, &mut rng) else {
            panic!("retreats after the stab");
        };
        // The scatter keeps the walk within 90 degrees of straight away from the target and
        // no longer than `max(1, 11 - d)` blocks.
        let (away_x, away_z) = (pos.x - target.x, pos.z - target.z);
        let (mx, mz) = (to.x - pos.x, to.z - pos.z);
        assert!(mx * away_x + mz * away_z >= -1e-9, "not towards the target");
        let d0 = away_x.hypot(away_z);
        assert!(mx.hypot(mz) <= (11.0 - d0).max(1.0) + 1e-9);
    }

    #[test]
    fn expired_charge_without_contact_retreats() {
        let mut s = SpearUse::default();
        let mut rng = Rng::new(3);
        let (pos, target) = (v(0.0), v(9.0));
        for _ in 0..combat::SPEAR_USE_DURATION {
            assert!(matches!(
                s.tick(pos, target, 81.0, 2.0, &mut rng),
                SpearAction::Charge
            ));
        }
        assert!(s.fleeing > 0 && s.engage == 0);
    }

    #[test]
    fn reaching_the_target_before_the_delay_backs_off_for_a_run_up() {
        let mut s = SpearUse::default();
        let mut rng = Rng::new(4);
        let target = v(5.0);
        let SpearAction::Reposition { to } = s.tick(v(4.0), target, 1.0, 2.0, &mut rng) else {
            panic!("repositions when in reach before the delay");
        };
        let (away_x, away_z) = (4.0 - target.x, 0.0 - target.z);
        let (mx, mz) = (to.x - 4.0, to.z - 0.0);
        assert!(mx * away_x + mz * away_z >= -1e-9, "run-up backs away");
        assert!(mx.hypot(mz) <= 7.0 - 1.0 + 1e-9, "run-up distance");
        // Still repositioning on the way, charging again once there.
        assert!(matches!(
            s.tick(v(3.0), target, 4.0, 2.0, &mut rng),
            SpearAction::Reposition { .. }
        ));
        assert_eq!(s.tick(to, target, 49.0, 2.0, &mut rng), SpearAction::Charge);
        assert!(s.reposition.is_none());
    }
}
