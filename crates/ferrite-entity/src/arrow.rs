//! Arrow projectiles (vanilla `AbstractArrow`): the flight physics, block collision and hit
//! detection used by skeleton bows and player bows.
//!
//! An arrow is an ordinary entity of type `minecraft:arrow` with an [`ArrowState`] carrying the
//! damage and owner; the tracker sends it like any other entity. [`tick_arrows`] advances every
//! arrow against the region's blocks and entities and reports player hits, which the region
//! applies because players are not in the entity store.

use crate::id::EntityKey;
use crate::metadata::thrown;
use crate::mob;
use crate::physics::{self, BlockGetter};
use crate::rng::Rng;
use crate::store::{EntityData, EntityRecord, EntityStore, Flags};
use crate::{allocate_id, random_uuid};
use ferrite_math::{AABB, Vec3};
use ferrite_protocol::packets::play::{ItemStack, MetaValue};
use std::sync::OnceLock;
use uuid::Uuid;

/// Vanilla `AbstractArrow` gravity per tick.
pub const GRAVITY: f64 = 0.05;
/// Vanilla arrow drag (`0.99`).
pub const DRAG: f64 = 0.99;
/// Vanilla `AbstractArrow` despawn age (`1200` ticks).
pub const LIFETIME: u32 = 1200;
/// Vanilla full-draw arrow speed.
pub const SPEED: f64 = 3.0;
pub const WIDTH: f64 = 0.5;
pub const HEIGHT: f64 = 0.5;
/// Ticks before an arrow can hit its shooter.
pub const OWNER_GRACE: u32 = 5;
/// Vanilla `Stray.getArrow`: Slowness I for 30 seconds (600 ticks).
pub const STRAY_SLOWNESS_TICKS: i32 = 600;
/// Vanilla `Bogged.getArrow`: Poison I for 5 seconds (100 ticks).
pub const BOGGED_POISON_TICKS: i32 = 100;
/// Vanilla `AbstractHurtingProjectile.accelerationPower`.
pub const SMALL_FIREBALL_ACCELERATION: f64 = 0.1;
/// Vanilla `AbstractHurtingProjectile.getInertia()` in air and liquid.
pub const SMALL_FIREBALL_INERTIA: f64 = 0.95;
pub const SMALL_FIREBALL_WATER_INERTIA: f64 = 0.8;

/// Per-arrow state beside the entity columns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArrowState {
    /// Damage on the next hit.
    pub damage: f32,
    /// Shooter UUID, so an arrow does not hit its owner immediately.
    pub owner: Option<Uuid>,
    pub critical: bool,
    pub age: u32,
    /// A channeling trident calls lightning on the mob it hits during a thunderstorm.
    pub channeling: bool,
    /// Optional potion effect applied to struck living entities (Stray Slowness, Bogged Poison).
    pub effect: Option<crate::effect::MobEffectInstance>,
    /// The arrow hit a block and rests there (`IN_GROUND`), so a player can pick it up.
    pub stuck: bool,
    /// `minecraft:flame` bow enchantment: ignites struck entities for 100 ticks (5 seconds).
    pub flame: bool,
    /// `minecraft:punch` bow enchantment level: extra horizontal knockback on hit.
    pub punch: i32,
    /// `minecraft:piercing` crossbow enchantment level: remaining mobs the arrow can pierce through.
    pub pierce_level: i32,
}

/// Where channeling tridents hit a mob since the region last looked, and who threw them.
pub static CHANNELED: std::sync::Mutex<Vec<(Vec3, Option<Uuid>)>> =
    std::sync::Mutex::new(Vec::new());

/// Entity type id of `minecraft:arrow`.
/// Entity type id of `minecraft:spectral_arrow`.
pub fn spectral_arrow_type() -> u16 {
    static KIND: OnceLock<u16> = OnceLock::new();
    *KIND.get_or_init(|| {
        ferrite_data::entity_props::by_name("spectral_arrow")
            .expect("vanilla has a spectral_arrow entity type")
            .id
    })
}

/// Defines 26.3 per-type metadata for a projectile [`Kind`] (replacing any previous projectile
/// definitions on `metadata`).
pub fn define_projectile_metadata(metadata: &mut crate::Metadata, kind: Kind, critical: bool) {
    use crate::metadata::{arrow as meta, wither_skull};

    *metadata = crate::Metadata::default();
    match kind {
        Kind::Arrow | Kind::SpectralArrow => {
            metadata.define(meta::FLAGS, MetaValue::Byte(0));
            metadata.define(meta::PIERCE_LEVEL, MetaValue::Byte(0));
            metadata.define(meta::IN_GROUND, MetaValue::Boolean(false));
            if kind == Kind::Arrow {
                metadata.define(meta::EFFECT_COLOR, MetaValue::Int(-1));
            }
            if critical {
                metadata.set(meta::FLAGS, MetaValue::Byte(meta::FLAG_CRITICAL));
            }
        }
        Kind::Trident => {
            metadata.define(meta::FLAGS, MetaValue::Byte(0));
            metadata.define(meta::PIERCE_LEVEL, MetaValue::Byte(0));
            metadata.define(meta::IN_GROUND, MetaValue::Boolean(false));
            metadata.define(meta::TRIDENT_LOYALTY, MetaValue::Byte(0));
            metadata.define(meta::TRIDENT_FOIL, MetaValue::Boolean(false));
            if critical {
                metadata.set(meta::FLAGS, MetaValue::Byte(meta::FLAG_CRITICAL));
            }
        }
        Kind::WitherSkull => {
            metadata.define(wither_skull::DANGEROUS, MetaValue::Boolean(false));
        }
        Kind::Snowball
        | Kind::Egg
        | Kind::EnderPearl
        | Kind::ExperienceBottle
        | Kind::SplashPotion
        | Kind::LingeringPotion
        | Kind::Fireball
        | Kind::SmallFireball => {
            let item_name = match kind {
                Kind::Fireball | Kind::SmallFireball => "minecraft:fire_charge",
                Kind::Snowball => "minecraft:snowball",
                Kind::Egg => "minecraft:egg",
                Kind::EnderPearl => "minecraft:ender_pearl",
                Kind::ExperienceBottle => "minecraft:experience_bottle",
                Kind::SplashPotion => "minecraft:splash_potion",
                Kind::LingeringPotion => "minecraft:lingering_potion",
                _ => unreachable!(),
            };
            let stack = ferrite_item::item_id(item_name)
                .map(|id| ItemStack {
                    count: 1,
                    item_id: i32::from(id),
                })
                .unwrap_or_default();
            metadata.define(thrown::ITEM, MetaValue::ItemStack(stack));
        }
        Kind::DragonFireball
        | Kind::ShulkerBullet
        | Kind::LlamaSpit
        | Kind::WindCharge
        | Kind::BreezeWindCharge => {}
    }
    metadata.clear_dirty();
}

/// A spectral arrow: flies like an arrow and makes the mob it hits glow for ten seconds.
pub fn new_spectral_arrow(
    pos: Vec3,
    vel: Vec3,
    damage: f32,
    owner: Option<Uuid>,
    rng: &mut Rng,
) -> EntityRecord {
    let mut record = new_arrow(pos, vel, damage, owner, rng);
    record.data.kind = spectral_arrow_type();
    define_projectile_metadata(&mut record.data.metadata, Kind::SpectralArrow, false);
    record
}

/// `SpectralArrow.DEFAULT_DURATION`.
pub const SPECTRAL_GLOW_TICKS: i32 = 200;

pub fn arrow_type() -> u16 {
    static KIND: OnceLock<u16> = OnceLock::new();
    *KIND.get_or_init(|| {
        ferrite_data::entity_props::by_name("arrow")
            .expect("vanilla has an arrow entity type")
            .id
    })
}

/// A new arrow at `pos` flying with `vel`.
pub fn new_arrow(
    pos: Vec3,
    vel: Vec3,
    damage: f32,
    owner: Option<Uuid>,
    _rng: &mut Rng,
) -> EntityRecord {
    let mut data = EntityData::new(allocate_id(), random_uuid(), arrow_type(), WIDTH, HEIGHT);
    let horizontal = (vel.x * vel.x + vel.z * vel.z).sqrt();
    data.yaw = (-vel.x).atan2(vel.z).to_degrees() as f32;
    data.pitch = (-vel.y).atan2(horizontal).to_degrees() as f32;
    data.head_yaw = data.yaw;
    define_projectile_metadata(&mut data.metadata, Kind::Arrow, false);
    data.arrow = Some(ArrowState {
        damage,
        owner,
        critical: false,
        age: 0,
        channeling: false,
        effect: None,
        stuck: false,
        flame: false,
        punch: 0,
        pierce_level: 0,
    });
    // Vanilla arrows do not randomise their start inside the block.
    EntityRecord {
        pos,
        vel,
        flags: Flags::default(),
        data,
    }
}

/// Vanilla `ThrowableProjectile` gravity per tick (snowball, egg, ender pearl, potion).
pub const THROWN_GRAVITY: f64 = 0.03;
/// `ThrownExperienceBottle.getDefaultGravity`.
pub const EXPERIENCE_BOTTLE_GRAVITY: f64 = 0.07;
/// `ThrownPotion.getDefaultGravity`.
pub const POTION_GRAVITY: f64 = 0.05;
/// Box size of a thrown snowball, egg, ender pearl or bottle.
pub const THROWN_SIZE: f64 = 0.25;
/// `WindCharge` disappears after five seconds (`AbstractWindCharge.getLifetime`).
pub const WIND_CHARGE_LIFETIME: u32 = 100;
/// How far a wind charge bursts and how hard it pushes.
pub const WIND_CHARGE_RADIUS: f64 = 3.0;
pub const WIND_CHARGE_PUSH: f64 = 1.2;
/// Vanilla wind charges deal one point of damage.
pub const WIND_CHARGE_DAMAGE: f32 = 1.0;

/// Which projectile an entity of this module is, told apart by its entity type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Arrow,
    Snowball,
    Egg,
    EnderPearl,
    /// `minecraft:fireball` (the large one): flies straight and explodes where it lands.
    Fireball,
    /// `minecraft:small_fireball` (blaze, fire charge): flies straight; the region burns what it hits.
    SmallFireball,
    /// `minecraft:dragon_fireball`: flies straight; the region leaves a breath cloud where it lands.
    DragonFireball,
    /// `minecraft:wither_skull`: flies straight and explodes where it lands.
    WitherSkull,
    /// `minecraft:shulker_bullet`: flies straight (no homing) and hurts what it hits for 4.
    ShulkerBullet,
    /// `minecraft:spectral_arrow`: an arrow whose mob target glows.
    SpectralArrow,
    /// `minecraft:trident`: flies like an arrow for 8 damage; the region drops the item where it ends.
    Trident,
    /// `minecraft:llama_spit`: flies like an arrow for 1 damage.
    LlamaSpit,
    /// `minecraft:experience_bottle`: arcs like a thrown item and drops experience where it lands.
    ExperienceBottle,
    /// `minecraft:wind_charge`: flies straight, then bursts and pushes nearby entities.
    WindCharge,
    /// `minecraft:breeze_wind_charge`: flies and bursts like a wind charge.
    BreezeWindCharge,
    /// `minecraft:splash_potion`: arcs like a thrown item; the region bursts the potion where it lands.
    SplashPotion,
    /// `minecraft:lingering_potion`: arcs like a splash potion; the region leaves a cloud where it lands.
    LingeringPotion,
}

impl Kind {
    pub fn entity_name(self) -> &'static str {
        match self {
            Self::Arrow => "arrow",
            Self::Snowball => "snowball",
            Self::Egg => "egg",
            Self::EnderPearl => "ender_pearl",
            Self::Fireball => "fireball",
            Self::SmallFireball => "small_fireball",
            Self::DragonFireball => "dragon_fireball",
            Self::WitherSkull => "wither_skull",
            Self::ShulkerBullet => "shulker_bullet",
            Self::SpectralArrow => "spectral_arrow",
            Self::Trident => "trident",
            Self::LlamaSpit => "llama_spit",
            Self::ExperienceBottle => "experience_bottle",
            Self::WindCharge => "wind_charge",
            Self::BreezeWindCharge => "breeze_wind_charge",
            Self::SplashPotion => "splash_potion",
            Self::LingeringPotion => "lingering_potion",
        }
    }

    /// The projectile for a `minecraft:` entity key; arrows are not "thrown".
    pub fn thrown_from_name(name: &str) -> Option<Self> {
        match name.strip_prefix("minecraft:").unwrap_or(name) {
            "snowball" => Some(Self::Snowball),
            "egg" | "brown_egg" | "blue_egg" => Some(Self::Egg),
            "ender_pearl" => Some(Self::EnderPearl),
            "fireball" => Some(Self::Fireball),
            "small_fireball" => Some(Self::SmallFireball),
            "wither_skull" => Some(Self::WitherSkull),
            "shulker_bullet" => Some(Self::ShulkerBullet),
            "experience_bottle" => Some(Self::ExperienceBottle),
            "wind_charge" => Some(Self::WindCharge),
            "breeze_wind_charge" => Some(Self::BreezeWindCharge),
            "splash_potion" => Some(Self::SplashPotion),
            "lingering_potion" => Some(Self::LingeringPotion),
            _ => None,
        }
    }

    /// A thrown potion bottle, whose contents the region keeps beside the projectile.
    pub fn is_potion(self) -> bool {
        matches!(self, Self::SplashPotion | Self::LingeringPotion)
    }

    pub fn entity_type(self) -> u16 {
        ferrite_data::entity_props::by_name(self.entity_name())
            .expect("vanilla has the projectile entity types")
            .id
    }
}

/// The egg item of each chicken variant that is not temperate (0 cold, 2 warm).
const VARIANT_EGGS: [(u8, &str); 2] = [(0, "minecraft:blue_egg"), (2, "minecraft:brown_egg")];

/// The chicken variant an egg item hatches; `None` for the plain temperate egg.
pub fn egg_variant_of(item: &str) -> Option<u8> {
    VARIANT_EGGS
        .iter()
        .find(|(_, egg)| *egg == item)
        .map(|(variant, _)| *variant)
}

/// Gives a thrown egg the look (and so the hatch variant) of a brown or blue egg.
pub fn set_egg_variant(record: &mut EntityRecord, variant: Option<u8>) {
    let Some((_, egg)) = VARIANT_EGGS.iter().find(|(id, _)| Some(*id) == variant) else {
        return;
    };
    if let Some(id) = ferrite_item::item_id(egg) {
        let stack = ItemStack {
            count: 1,
            item_id: i32::from(id),
        };
        record
            .data
            .metadata
            .set(thrown::ITEM, MetaValue::ItemStack(stack));
    }
}

/// The variant of a thrown egg, read back from the item it shows.
fn thrown_egg_variant(data: &EntityData) -> Option<u8> {
    let Some(MetaValue::ItemStack(stack)) = data.metadata.get(thrown::ITEM) else {
        return None;
    };
    VARIANT_EGGS
        .iter()
        .find(|(_, egg)| ferrite_item::item_id(egg).map(i32::from) == Some(stack.item_id))
        .map(|(variant, _)| *variant)
}

/// Which projectile `data` is, when its type is one of ours.
pub fn kind_of(data: &EntityData) -> Option<Kind> {
    [
        Kind::Arrow,
        Kind::Snowball,
        Kind::Egg,
        Kind::EnderPearl,
        Kind::Fireball,
        Kind::SmallFireball,
        Kind::DragonFireball,
        Kind::WitherSkull,
        Kind::ShulkerBullet,
        Kind::SpectralArrow,
        Kind::Trident,
        Kind::LlamaSpit,
        Kind::ExperienceBottle,
        Kind::WindCharge,
        Kind::BreezeWindCharge,
        Kind::SplashPotion,
        Kind::LingeringPotion,
    ]
    .into_iter()
    .find(|kind| kind.entity_type() == data.kind)
}

/// A llama's spit: an arrow in flight for one point of damage.
pub fn new_spit(pos: Vec3, vel: Vec3) -> EntityRecord {
    let mut record = new_arrow(pos, vel, 1.0, None, &mut Rng::new(0));
    record.data.kind = Kind::LlamaSpit.entity_type();
    record.data.width = 0.25;
    record.data.height = 0.25;
    define_projectile_metadata(&mut record.data.metadata, Kind::LlamaSpit, false);
    record
}

/// A thrown trident: an arrow in flight with a bigger box and a trident damage.
pub fn new_trident(pos: Vec3, vel: Vec3, owner: Option<Uuid>) -> EntityRecord {
    let mut record = new_arrow(pos, vel, TRIDENT_DAMAGE, owner, &mut Rng::new(0));
    record.data.kind = Kind::Trident.entity_type();
    record.data.width = 0.5;
    record.data.height = 0.5;
    define_projectile_metadata(&mut record.data.metadata, Kind::Trident, false);
    record
}

/// Damage of a thrown trident (`ThrownTrident.BASE_DAMAGE`).
pub const TRIDENT_DAMAGE: f32 = 8.0;
/// A trident is thrown after being drawn this many ticks (`TridentItem.releaseUsing`).
pub const TRIDENT_MIN_DRAW: i32 = 10;
/// Launch speed of a thrown trident.
pub const TRIDENT_SPEED: f64 = 2.5;

/// Attaches a mob effect to an arrow projectile record (used by Strays and Bogged).
pub fn with_effect(
    mut record: EntityRecord,
    effect: crate::effect::MobEffectInstance,
) -> EntityRecord {
    if let Some(arrow) = record.data.arrow.as_mut() {
        arrow.effect = Some(effect);
    }
    record
}

/// A new snowball, egg or ender pearl at `pos` flying with `vel`.
pub fn new_thrown(kind: Kind, pos: Vec3, vel: Vec3, owner: Option<Uuid>) -> EntityRecord {
    let mut record = new_arrow(pos, vel, 0.0, owner, &mut Rng::new(0));
    record.data.kind = kind.entity_type();
    record.data.width = THROWN_SIZE;
    record.data.height = THROWN_SIZE;
    define_projectile_metadata(&mut record.data.metadata, kind, false);
    record
}

/// A thrown splash or lingering potion that carries its bottle stack on the entity record so
/// region handoffs keep the potion contents.
pub fn new_thrown_potion(
    kind: Kind,
    pos: Vec3,
    vel: Vec3,
    owner: Option<Uuid>,
    stack: ferrite_item::ItemStack,
) -> EntityRecord {
    let mut record = new_thrown(kind, pos, vel, owner);
    record.data.thrown_potion = Some(stack);
    record
}

/// What a thrown projectile hit when its flight ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    /// Collided with a solid block; `adjacent` is the air block outside the struck face.
    Block { adjacent: [i32; 3] },
    /// Collided with a player in the local region.
    Player(Uuid),
    /// Collided with a mob in the local region.
    Mob(EntityKey),
}

/// Where a thrown projectile ended.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Landing {
    pub kind: Kind,
    /// The projectile entity's uuid, for state the region keeps beside it (a potion's contents).
    pub uuid: Uuid,
    pub owner: Option<Uuid>,
    pub pos: Vec3,
    pub hit: HitTarget,
    /// The block cell the projectile collided with, when the hit was a block.
    pub block: Option<[i32; 3]>,
    /// The chicken variant of a brown or blue egg.
    pub egg_variant: Option<u8>,
}

/// Advances every snowball, egg and ender pearl one tick and reports where each one landed.
/// Mobs are pushed away (they take no damage); the region teleports pearl owners.
pub fn tick_thrown(
    store: &mut EntityStore,
    blocks: &impl BlockGetter,
    players: &[(Uuid, AABB)],
) -> Vec<Landing> {
    if !store.has_arrows() {
        return Vec::new();
    }
    let keys = store.keys().to_vec();
    let mut landings = Vec::new();
    for key in keys {
        let Some(data) = store.data(key) else {
            continue;
        };
        let (Some(mut state), Some(kind)) = (data.arrow, kind_of(data)) else {
            continue;
        };
        let data_uuid = data.uuid;
        if matches!(
            kind,
            Kind::Arrow | Kind::SpectralArrow | Kind::Trident | Kind::LlamaSpit
        ) || store
            .flags(key)
            .is_some_and(|flags| flags.has(Flags::REMOVED))
        {
            continue;
        }
        state.age += 1;
        let lifetime = match kind {
            Kind::WindCharge | Kind::BreezeWindCharge => WIND_CHARGE_LIFETIME,
            _ => LIFETIME,
        };
        if state.age > lifetime {
            remove(store, key);
            continue;
        }
        let mut vel = store.vel(key).unwrap_or_default();
        // A fireball and a wind charge keep their speed and ignore gravity; a thrown bottle
        // falls faster than a snowball; the rest arc like thrown items.
        match kind {
            Kind::SmallFireball | Kind::Fireball | Kind::DragonFireball | Kind::WitherSkull => {
                // `AbstractHurtingProjectile.applyInertia`: constant directional acceleration (0.1)
                // damped by 0.95 in air or 0.8 in water.
                let len_sq = vel.length_sqr();
                if len_sq > 1.0e-12 {
                    let dir = vel * (1.0 / len_sq.sqrt());
                    let in_water = store
                        .bbox(key)
                        .is_some_and(|area| physics::fluid_height(blocks, area, false) > 0.0);
                    let inertia = if in_water {
                        SMALL_FIREBALL_WATER_INERTIA
                    } else {
                        SMALL_FIREBALL_INERTIA
                    };
                    vel = (vel + dir * SMALL_FIREBALL_ACCELERATION) * inertia;
                }
            }
            Kind::ShulkerBullet => {
                // Vanilla `ShulkerBullet.selectNextMoveDirection`: steer along the dominant axis
                // toward the nearest target player within 24 blocks.
                let pos = store.pos(key).unwrap_or_default();
                let mut best: Option<(f64, Vec3)> = None;
                for (_, aabb) in players {
                    let center = Vec3::new(
                        (aabb.min.x + aabb.max.x) * 0.5,
                        (aabb.min.y + aabb.max.y) * 0.5,
                        (aabb.min.z + aabb.max.z) * 0.5,
                    );
                    let d2 = pos.distance_to_sqr(center);
                    if d2 <= 24.0 * 24.0 && best.is_none_or(|(bd, _)| d2 < bd) {
                        best = Some((d2, center));
                    }
                }
                if let Some((_, target)) = best {
                    let delta = target - pos;
                    let target_vel =
                        if delta.x.abs() >= delta.y.abs() && delta.x.abs() >= delta.z.abs() {
                            Vec3::new(delta.x.signum() * 0.45, 0.0, 0.0)
                        } else if delta.y.abs() >= delta.z.abs() {
                            Vec3::new(0.0, delta.y.signum() * 0.45, 0.0)
                        } else {
                            Vec3::new(0.0, 0.0, delta.z.signum() * 0.45)
                        };
                    vel = Vec3::new(
                        vel.x + (target_vel.x - vel.x) * 0.25,
                        vel.y + (target_vel.y - vel.y) * 0.25,
                        vel.z + (target_vel.z - vel.z) * 0.25,
                    );
                }
            }
            Kind::WindCharge | Kind::BreezeWindCharge => {
                vel.x *= DRAG;
                vel.z *= DRAG;
            }
            Kind::SplashPotion | Kind::LingeringPotion => {
                vel.y -= POTION_GRAVITY;
                vel.x *= DRAG;
                vel.y *= DRAG;
                vel.z *= DRAG;
            }
            Kind::ExperienceBottle => {
                vel.y -= EXPERIENCE_BOTTLE_GRAVITY;
                vel.x *= DRAG;
                vel.y *= DRAG;
                vel.z *= DRAG;
            }
            _ => {
                vel.y -= THROWN_GRAVITY;
                vel.x *= DRAG;
                vel.y *= DRAG;
                vel.z *= DRAG;
            }
        }
        store.set_vel(key, vel);
        physics::move_entity(store, key, vel, blocks);
        let pos = store.pos(key).unwrap_or_default();
        let block = store.bbox(key).map(|bbox| collision_block(pos, vel, bbox));
        let land = |store: &mut EntityStore,
                    landings: &mut Vec<Landing>,
                    hit: HitTarget,
                    block: Option<[i32; 3]>| {
            let egg_variant = (kind == Kind::Egg)
                .then(|| store.data(key).and_then(thrown_egg_variant))
                .flatten();
            landings.push(Landing {
                egg_variant,
                kind,
                uuid: data_uuid,
                owner: state.owner,
                pos,
                hit,
                block,
            });
            remove(store, key);
        };
        if store.flags(key).is_some_and(|flags| {
            flags.has(Flags::HORIZONTAL_COLLISION) || flags.has(Flags::VERTICAL_COLLISION)
        }) {
            let adjacent = [
                pos.x.floor() as i32,
                pos.y.floor() as i32,
                pos.z.floor() as i32,
            ];
            land(store, &mut landings, HitTarget::Block { adjacent }, block);
            continue;
        }
        let Some(bbox) = store.bbox(key) else {
            continue;
        };
        let grace = state.age <= OWNER_GRACE;
        if let Some((uuid, _)) = players
            .iter()
            .find(|(uuid, box_)| box_.intersects(bbox) && !(grace && state.owner == Some(*uuid)))
        {
            land(store, &mut landings, HitTarget::Player(*uuid), None);
            continue;
        }
        let target = store.query_vec(bbox).into_iter().find(|other| {
            *other != key
                && mob::is_mob(store, *other)
                && !(grace
                    && store
                        .data(*other)
                        .is_some_and(|d| state.owner == Some(d.uuid)))
        });
        if let Some(target) = target {
            // Vanilla `Snowball.onHitEntity`: blazes take 3 damage from snowballs.
            if kind == Kind::Snowball
                && mob::state(store, target).is_some_and(|s| s.kind == mob::MobKind::Blaze)
            {
                mob::hurt(store, target, 3.0, Some(pos));
            }
            if matches!(
                kind,
                Kind::Snowball | Kind::Egg | Kind::EnderPearl | Kind::ExperienceBottle
            ) {
                // Vanilla knockback of a thrown item: 0.4 away from the projectile's heading.
                let length = (vel.x * vel.x + vel.z * vel.z).sqrt().max(1.0e-4);
                let mut push = store.vel(target).unwrap_or_default();
                push.x += vel.x / length * 0.4;
                push.z += vel.z / length * 0.4;
                push.y = push.y.max(0.3);
                store.set_vel(target, push);
            }
            land(store, &mut landings, HitTarget::Mob(target), None);
            continue;
        }
        if let Some(data) = store.data_mut(key) {
            data.arrow = Some(state);
        }
    }
    landings
}

/// A wind charge burst: pushes every nearby mob away from the impact and hurts it for one.
/// Players are handled by the region through `player_hits`, because they are not stored here.
pub fn wind_burst(store: &mut EntityStore, center: Vec3) -> Vec<PlayerHit> {
    let area = AABB::new(
        center.x - WIND_CHARGE_RADIUS,
        center.y - WIND_CHARGE_RADIUS,
        center.z - WIND_CHARGE_RADIUS,
        center.x + WIND_CHARGE_RADIUS,
        center.y + WIND_CHARGE_RADIUS,
        center.z + WIND_CHARGE_RADIUS,
    );
    for key in store.query_vec(area) {
        if !mob::is_mob(store, key) {
            continue;
        }
        let Some(pos) = store.pos(key) else {
            continue;
        };
        let dx = pos.x - center.x;
        let dy = pos.y - center.y;
        let dz = pos.z - center.z;
        let length = (dx * dx + dy * dy + dz * dz).sqrt().max(1.0e-4);
        let mut vel = store.vel(key).unwrap_or_default();
        vel.x += dx / length * WIND_CHARGE_PUSH;
        vel.y += (dy / length).max(0.2) * WIND_CHARGE_PUSH;
        vel.z += dz / length * WIND_CHARGE_PUSH;
        store.set_vel(key, vel);
        if let Some(flags) = store.flags_mut(key) {
            flags.set(Flags::NEEDS_SYNC, true);
        }
        mob::hurt(store, key, WIND_CHARGE_DAMAGE, Some(center));
    }
    Vec::new()
}

/// A player an arrow hit; the region applies the damage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerHit {
    pub uuid: Uuid,
    pub damage: f32,
    pub effect: Option<crate::effect::MobEffectInstance>,
    pub flame: bool,
    pub punch: i32,
    /// The shooter (`AbstractArrow.getOwner`), named in the victim's death message.
    pub owner: Option<Uuid>,
}

/// A block an arrow, trident or llama spit collided with. The region decides whether the
/// projectile breaks it (`#minecraft:impact_projectiles` and the gamerule).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockImpact {
    pub kind: Kind,
    pub uuid: Uuid,
    pub owner: Option<Uuid>,
    pub pos: Vec3,
    pub block: [i32; 3],
    /// The projectile's speed on impact, for `SpeleothemBlock.onProjectileHit`'s `> 0.6` test.
    pub speed: f64,
}

/// A player hitting a flying fireball (`Fireball.hurtServer`): it flies along the player's look
/// direction and the player becomes its owner. Only the ghast and blaze fireballs can be
/// deflected; wither skulls and dragon fireballs are not pickable. Returns whether it applied.
pub fn deflect(store: &mut EntityStore, key: EntityKey, look: Vec3, owner: Uuid) -> bool {
    let Some(data) = store.data(key) else {
        return false;
    };
    let (Some(mut state), Some(kind)) = (data.arrow, kind_of(data)) else {
        return false;
    };
    if !matches!(kind, Kind::Fireball | Kind::SmallFireball) {
        return false;
    }
    state.owner = Some(owner);
    if let Some(data) = store.data_mut(key) {
        data.arrow = Some(state);
    }
    store.set_vel(key, look);
    true
}

fn is_mob_uuid(store: &EntityStore, uuid: Uuid) -> bool {
    store.keys().iter().any(|&key| {
        store
            .data(key)
            .is_some_and(|d| d.uuid == uuid && d.mob.is_some())
    })
}

thread_local! {
    /// Mobs a player's arrow killed on this region worker thread since last drained.
    static KILLS: std::cell::RefCell<Vec<(Uuid, &'static str)>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// Mobs a player's projectile hurt on this region worker thread since last drained.
    static HURT: std::cell::RefCell<Vec<(Uuid, &'static str)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Drains arrow-kill credits recorded on the current region thread (race-free across regions).
pub fn take_kills() -> Vec<(Uuid, &'static str)> {
    KILLS.with(|cell| std::mem::take(&mut *cell.borrow_mut()))
}

/// Drains projectile-hurt credits recorded on the current region thread (race-free across regions).
pub fn take_hurt() -> Vec<(Uuid, &'static str)> {
    HURT.with(|cell| std::mem::take(&mut *cell.borrow_mut()))
}

fn remove(store: &mut EntityStore, key: EntityKey) {
    if let Some(flags) = store.flags_mut(key) {
        flags.set(Flags::REMOVED, true);
    }
}

/// The block cell a collision stopped a projectile in. The entity's center can still sit in the
/// air cell before a partial collision shape such as a decorated pot, so use the leading bbox
/// face along the movement axis (with a tiny inset on the negative axes).
fn collision_block(pos: Vec3, vel: Vec3, bbox: AABB) -> [i32; 3] {
    let mut block = [
        pos.x.floor() as i32,
        pos.y.floor() as i32,
        pos.z.floor() as i32,
    ];
    const EPSILON: f64 = 1.0e-6;
    if vel.x > EPSILON {
        block[0] = bbox.max.x.floor() as i32;
    } else if vel.x < -EPSILON {
        block[0] = (bbox.min.x - EPSILON).floor() as i32;
    } else if vel.z > EPSILON {
        block[2] = bbox.max.z.floor() as i32;
    } else if vel.z < -EPSILON {
        block[2] = (bbox.min.z - EPSILON).floor() as i32;
    }
    if vel.y > EPSILON {
        block[1] = bbox.max.y.floor() as i32;
    } else if vel.y < -EPSILON {
        block[1] = (bbox.min.y - EPSILON).floor() as i32;
    }
    block
}

/// Advances every arrow one tick: gravity, drag, block collision and entity/player hits.
///
/// Mobs in `store` are hurt directly (vanilla `AbstractArrow.onHitEntity`), players are
/// returned for the region to damage. An arrow that hits anything is removed.
pub fn tick_arrows(
    store: &mut EntityStore,
    blocks: &impl BlockGetter,
    players: &[(Uuid, AABB)],
) -> Vec<PlayerHit> {
    tick_arrows_with_parts(store, blocks, players, &[])
}

/// [`tick_arrows`] with the eight vanilla dragon sub-hitboxes. Arrows only hit a dragon on one of
/// these parts, and non-head parts reduce the damage exactly like `EnderDragon.hurt`.
pub fn tick_arrows_with_parts(
    store: &mut EntityStore,
    blocks: &impl BlockGetter,
    players: &[(Uuid, AABB)],
    parts: &[(EntityKey, Vec<(crate::dragon::DragonPart, AABB)>)],
) -> Vec<PlayerHit> {
    tick_arrows_with_parts_and_blocks(store, blocks, players, parts).0
}

/// [`tick_arrows_with_parts`], also reporting every block an arrow struck so the region can run
/// vanilla `BlockState.onProjectileHit` (chorus flowers, decorated pots, pointed dripstone).
pub fn tick_arrows_with_parts_and_blocks(
    store: &mut EntityStore,
    blocks: &impl BlockGetter,
    players: &[(Uuid, AABB)],
    parts: &[(EntityKey, Vec<(crate::dragon::DragonPart, AABB)>)],
) -> (Vec<PlayerHit>, Vec<BlockImpact>) {
    tick_arrows_with_parts_blocks_and_anger(store, blocks, players, parts, false)
}

/// [`tick_arrows_with_parts_and_blocks`] with the `universal_anger` game rule for mob
/// retaliation: an angered neutral mob may turn on the nearest player instead of the shooter.
pub fn tick_arrows_with_parts_blocks_and_anger(
    store: &mut EntityStore,
    blocks: &impl BlockGetter,
    players: &[(Uuid, AABB)],
    parts: &[(EntityKey, Vec<(crate::dragon::DragonPart, AABB)>)],
    universal_anger: bool,
) -> (Vec<PlayerHit>, Vec<BlockImpact>) {
    if !store.has_arrows() {
        return (Vec::new(), Vec::new());
    }
    let player_centers: Vec<(Uuid, Vec3)> = players
        .iter()
        .map(|(uuid, aabb)| {
            (
                *uuid,
                Vec3::new(
                    (aabb.min.x + aabb.max.x) * 0.5,
                    (aabb.min.y + aabb.max.y) * 0.5,
                    (aabb.min.z + aabb.max.z) * 0.5,
                ),
            )
        })
        .collect();
    let keys = store.keys().to_vec();
    let mut hits = Vec::new();
    let mut block_hits = Vec::new();
    for key in keys {
        let Some(data) = store.data(key) else {
            continue;
        };
        let Some(kind) = kind_of(data) else {
            continue;
        };
        if !matches!(
            kind,
            Kind::Arrow | Kind::SpectralArrow | Kind::Trident | Kind::LlamaSpit
        ) {
            continue;
        }
        let data_uuid = data.uuid;
        let Some(mut arrow) = data.arrow else {
            continue;
        };
        if store
            .flags(key)
            .is_some_and(|flags| flags.has(Flags::REMOVED))
        {
            continue;
        }
        if arrow.stuck {
            // A landed arrow no longer moves, but still ages out like vanilla.
            arrow.age += 1;
            if arrow.age > LIFETIME {
                remove(store, key);
            } else if let Some(data) = store.data_mut(key) {
                data.arrow = Some(arrow);
            }
            continue;
        }
        arrow.age += 1;
        if arrow.age > LIFETIME {
            remove(store, key);
            continue;
        }
        let mut vel = store.vel(key).unwrap_or_default();
        vel.y -= GRAVITY;
        vel.x *= DRAG;
        vel.y *= DRAG;
        vel.z *= DRAG;
        store.set_vel(key, vel);
        physics::move_entity(store, key, vel, blocks);
        // An arrow sticks in the first block it touches (vanilla `AbstractArrow`), keeping its
        // damage and potion effect for a player to recover.
        if store.flags(key).is_some_and(|flags| {
            flags.has(Flags::HORIZONTAL_COLLISION) || flags.has(Flags::VERTICAL_COLLISION)
        }) {
            let pos = store.pos(key).unwrap_or_default();
            let block = store
                .bbox(key)
                .map(|bbox| collision_block(pos, vel, bbox))
                .unwrap_or([
                    pos.x.floor() as i32,
                    pos.y.floor() as i32,
                    pos.z.floor() as i32,
                ]);
            block_hits.push(BlockImpact {
                kind,
                uuid: data_uuid,
                owner: arrow.owner,
                pos,
                block,
                speed: vel.length(),
            });
            store.set_vel(key, Vec3::ZERO);
            if let Some(flags) = store.flags_mut(key) {
                flags.set(Flags::NO_PHYSICS, true);
                flags.set(Flags::HORIZONTAL_COLLISION, false);
                flags.set(Flags::VERTICAL_COLLISION, false);
            }
            if let Some(data) = store.data_mut(key) {
                if matches!(
                    kind_of(data),
                    Some(Kind::Arrow | Kind::SpectralArrow | Kind::Trident)
                ) {
                    data.metadata.set(
                        crate::metadata::arrow::IN_GROUND,
                        ferrite_protocol::packets::play::MetaValue::Boolean(true),
                    );
                }
                data.arrow = Some(ArrowState {
                    stuck: true,
                    ..arrow
                });
            }
            continue;
        }
        let Some(bbox) = store.bbox(key) else {
            continue;
        };
        // Vanilla `AbstractArrow.onHitEntity` ignores only its shooter, and only during the
        // first [`OWNER_GRACE`] ticks; every other player in the flight path is hit at once.
        let owner_grace = arrow.age <= OWNER_GRACE;
        if let Some((uuid, _)) = players.iter().find(|(uuid, box_)| {
            box_.intersects(bbox) && !(owner_grace && arrow.owner == Some(*uuid))
        }) {
            hits.push(PlayerHit {
                uuid: *uuid,
                damage: arrow.damage,
                effect: arrow.effect,
                flame: arrow.flame,
                punch: arrow.punch,
                owner: arrow.owner,
            });
            remove(store, key);
            continue;
        }
        let part_hit = parts.iter().find_map(|(target, boxes)| {
            boxes
                .iter()
                .find(|(_, part_box)| part_box.intersects(bbox))
                .map(|(part, _)| (*target, *part))
        });
        let target = part_hit.or_else(|| {
            store
                .query_vec(bbox)
                .into_iter()
                .find(|other| {
                    *other != key
                        && mob::is_mob(store, *other)
                        && !parts.iter().any(|(target, _)| target == other)
                        && !(owner_grace
                            && store
                                .data(*other)
                                .is_some_and(|d| arrow.owner == Some(d.uuid)))
                })
                .map(|target| {
                    let part = crate::dragon::DragonPart::Body;
                    (target, part)
                })
        });
        if let Some((target, _part)) = target {
            let part = part_hit.map(|(_, part)| part);
            let damage = part.map_or(arrow.damage, |part| {
                crate::dragon::damage_on_part(part, arrow.damage)
            });
            // Vanilla `WitherBoss.isPowered()` (immune to arrows at <= 50% HP) and `Breeze`
            // projectile deflection (reverses arrow velocity without taking damage).
            let breeze_deflect =
                mob::state(store, target).is_some_and(|s| s.kind == crate::mob::MobKind::Breeze);
            if breeze_deflect {
                if let Some(vel) = store.vel(key) {
                    store.set_vel(key, Vec3::new(-vel.x, -vel.y.min(-0.1), -vel.z));
                }
                continue;
            }
            let wither_armored = mob::state(store, target).is_some_and(|s| {
                s.kind == crate::mob::MobKind::Wither && s.health <= s.kind.max_health() * 0.5
            });
            let hurt = if wither_armored {
                Some(mob::Hurt::Immune)
            } else {
                mob::hurt(store, target, damage, None)
            };
            if hurt.is_some_and(|h| !matches!(h, mob::Hurt::Immune)) {
                // `DamageSource.getEntity` is the shooter and `getDirectEntity` the projectile;
                // `entities/creeper` reads the shooter's type (`#minecraft:skeletons`).
                let projectile = store.data(key).and_then(kind_of);
                let attacker = arrow.owner.map(|owner| {
                    mob::kind_of_uuid(store, owner).map_or("player", |kind| {
                        let name = kind.name();
                        name.strip_prefix("minecraft:").unwrap_or(name)
                    })
                });
                mob::record_damage(
                    store,
                    target,
                    mob::LastDamage {
                        damage_type: if projectile == Some(Kind::Trident) {
                            "minecraft:trident"
                        } else {
                            "minecraft:arrow"
                        },
                        attacker,
                        direct: projectile.map(Kind::entity_name),
                    },
                );
            }
            if store.data(key).and_then(kind_of) == Some(Kind::SpectralArrow) {
                mob::add_effect(
                    store,
                    target,
                    crate::effect::MobEffectInstance::new(23, SPECTRAL_GLOW_TICKS, 0),
                );
            }
            if let Some(effect) = arrow.effect
                && hurt.is_some_and(|h| !matches!(h, mob::Hurt::Immune))
            {
                mob::add_effect(store, target, effect);
            }
            if hurt.is_some_and(|h| !matches!(h, mob::Hurt::Immune)) {
                if arrow.flame
                    && mob::state(store, target).is_some_and(|s| !s.kind.is_fire_immune())
                {
                    mob::ignite(store, target, 100);
                }
                if arrow.punch > 0 {
                    let horiz = (vel.x * vel.x + vel.z * vel.z).sqrt();
                    if horiz > 1.0e-4 {
                        let scale = 0.6 * f64::from(arrow.punch) / horiz;
                        let mut push = store.vel(target).unwrap_or_default();
                        push.x += vel.x * scale;
                        push.z += vel.z * scale;
                        push.y = push.y.max(0.1);
                        store.set_vel(target, push);
                    }
                }
            }
            if arrow.channeling
                && let Some(at) = store.pos(target)
            {
                CHANNELED
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push((at, arrow.owner));
            }
            if let Some(owner) = arrow.owner
                && !is_mob_uuid(store, owner)
            {
                if hurt.is_some_and(|h| !matches!(h, mob::Hurt::Immune))
                    && let Some(kind) = store.data(key).and_then(kind_of)
                {
                    HURT.with(|cell| cell.borrow_mut().push((owner, kind.entity_name())));
                }
                mob::credit(store, target, owner);
                mob::retaliate_with(store, target, owner, universal_anger, &player_centers);
                if matches!(hurt, Some(mob::Hurt::Died))
                    && let Some(state) = mob::state(store, target)
                {
                    KILLS.with(|cell| cell.borrow_mut().push((owner, state.kind.name())));
                }
            }
            if arrow.pierce_level > 0 {
                arrow.pierce_level -= 1;
                if let Some(data) = store.data_mut(key) {
                    data.arrow = Some(arrow);
                }
                physics::move_entity(store, key, vel, blocks);
                continue;
            }
            remove(store, key);
            continue;
        }
        if let Some(data) = store.data_mut(key) {
            data.arrow = Some(arrow);
        }
    }
    (hits, block_hits)
}

/// Picks up landed arrows a player touches (vanilla `AbstractArrow.playerTouch`). A tipped arrow
/// keeps its custom potion effect as `minecraft:potion_contents`; a spectral arrow is recovered
/// as a spectral arrow.
pub fn pick_up_arrows(
    store: &mut EntityStore,
    picker: &mut crate::item::Picker<'_>,
    sink: &mut crate::tracker::Sink<'_>,
) -> bool {
    let p = picker.pos;
    let area = AABB::new(p.x - 0.3, p.y, p.z - 0.3, p.x + 0.3, p.y + 1.8, p.z + 0.3)
        .inflate(1.0, 0.5, 1.0);
    let mut changed = false;
    for key in store.query_vec(area) {
        let Some(data) = store.data(key) else {
            continue;
        };
        let Some(arrow) = data.arrow else {
            continue;
        };
        if !arrow.stuck || data.mob.is_some() {
            continue;
        }
        let Some(kind) = kind_of(data) else {
            continue;
        };
        if !matches!(kind, Kind::Arrow | Kind::SpectralArrow) {
            continue;
        }
        let item_name = match kind {
            Kind::SpectralArrow => "minecraft:spectral_arrow",
            _ if arrow.effect.is_some() => "minecraft:tipped_arrow",
            _ => "minecraft:arrow",
        };
        let Some(item_id) = ferrite_item::item_id(item_name) else {
            continue;
        };
        let mut stack = ferrite_item::ItemStack::with_count(item_id, 1);
        if let Some(effect) = arrow.effect {
            let effect_kind = crate::effect::Effect::from_id(effect.effect);
            let Some(component) = ferrite_item::component_id("minecraft:potion_contents") else {
                continue;
            };
            stack.components.insert(
                component,
                ferrite_item::Component::PotionContents(ferrite_item::PotionContents {
                    potion: None,
                    custom_color: None,
                    custom_effects: vec![ferrite_item::PotionEffect {
                        effect: format!("minecraft:{}", effect_kind.name()),
                        amplifier: effect.amplifier,
                        duration: effect.duration,
                        ambient: effect.ambient,
                        visible: effect.visible,
                        show_icon: effect.show_icon,
                    }],
                    custom_name: None,
                }),
            );
        }
        let mut full = stack;
        if !picker.inventory.add(&mut full, picker.infinite) {
            continue;
        }
        changed = true;
        crate::tracker::broadcast(
            store,
            key,
            &ferrite_protocol::packets::play::TakeItemEntity {
                item: ferrite_protocol::VarInt(data.id),
                collector: ferrite_protocol::VarInt(picker.entity_id),
                amount: ferrite_protocol::VarInt(1),
            },
            sink,
        );
        store.flags_mut(key).unwrap().set(Flags::REMOVED, true);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mob::{MobKind, new_mob};
    use crate::physics::tests::TestWorld;
    use ferrite_inventory::PlayerInventory;

    fn spawn_arrow(store: &mut EntityStore, pos: Vec3, vel: Vec3) -> EntityKey {
        store.insert(new_arrow(pos, vel, 4.0, None, &mut Rng::new(1)))
    }

    fn spawn_arrow_from(store: &mut EntityStore, pos: Vec3, vel: Vec3, owner: Uuid) -> EntityKey {
        store.insert(new_arrow(pos, vel, 4.0, Some(owner), &mut Rng::new(1)))
    }

    #[test]
    fn a_block_collision_reports_the_block_for_on_projectile_hit() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let key = spawn_arrow(
            &mut store,
            Vec3::new(0.5, 65.0, 0.5),
            Vec3::new(0.0, -1.0, 0.0),
        );
        let mut impacts = Vec::new();
        for _ in 0..20 {
            let (_, hit) = tick_arrows_with_parts_and_blocks(&mut store, &world, &[], &[]);
            impacts.extend(hit);
        }
        assert_eq!(impacts.len(), 1, "the arrow reports its one collision");
        assert_eq!(impacts[0].block, [0, 63, 0]);
        assert_eq!(impacts[0].kind, Kind::Arrow);
        assert_eq!(impacts[0].uuid, store.data(key).unwrap().uuid);
    }

    #[test]
    fn a_stuck_arrow_is_picked_up_as_an_item() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let mut rng = Rng::new(3);
        let key = store.insert(new_arrow(
            Vec3::new(0.5, 65.0, 0.5),
            Vec3::new(0.0, -1.0, 0.0),
            4.0,
            None,
            &mut rng,
        ));
        for _ in 0..40 {
            tick_arrows(&mut store, &world, &[]);
        }
        assert!(
            store.data(key).unwrap().arrow.unwrap().stuck,
            "the arrow is resting in the block"
        );
        let mut inventory = PlayerInventory::new();
        let mut sent = Vec::new();
        let mut sink = |_: crate::tracker::ViewerKey, packet: &[u8]| sent.push(packet.to_vec());
        let mut picker = crate::item::Picker {
            uuid: Uuid::from_u128(2),
            entity_id: 9,
            pos: Vec3::new(0.5, 64.0, 0.5),
            inventory: &mut inventory,
            infinite: false,
        };
        assert!(pick_up_arrows(&mut store, &mut picker, &mut sink));
        assert!(store.flags(key).unwrap().has(Flags::REMOVED));
        assert_eq!(inventory.get(0).name(), Some("minecraft:arrow"));
    }

    #[test]
    fn a_tipped_arrow_keeps_its_effect_when_recovered() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let mut rng = Rng::new(4);
        let mut record = new_arrow(
            Vec3::new(0.5, 65.0, 0.5),
            Vec3::new(0.0, -1.0, 0.0),
            4.0,
            None,
            &mut rng,
        );
        record.data.arrow.as_mut().unwrap().effect = Some(crate::effect::MobEffectInstance::new(
            crate::effect::Effect::Poison.id(),
            100,
            0,
        ));
        let _key = store.insert(record);
        for _ in 0..40 {
            tick_arrows(&mut store, &world, &[]);
        }
        let mut inventory = PlayerInventory::new();
        let mut sent = Vec::new();
        let mut sink = |_: crate::tracker::ViewerKey, packet: &[u8]| sent.push(packet.to_vec());
        let mut picker = crate::item::Picker {
            uuid: Uuid::from_u128(3),
            entity_id: 10,
            pos: Vec3::new(0.5, 64.0, 0.5),
            inventory: &mut inventory,
            infinite: false,
        };
        assert!(pick_up_arrows(&mut store, &mut picker, &mut sink));
        let stack = inventory.get(0);
        assert_eq!(stack.name(), Some("minecraft:tipped_arrow"));
        assert!(
            stack
                .components
                .get(ferrite_item::component_id("minecraft:potion_contents").unwrap())
                .is_some(),
            "the potion contents travel with the recovered arrow"
        );
    }

    #[test]
    fn an_experience_bottle_arcs_faster_and_lands() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let bottle = store.insert(new_thrown(
            Kind::ExperienceBottle,
            Vec3::new(0.5, 70.0, 0.5),
            Vec3::new(0.0, 0.0, 1.0),
            None,
        ));
        tick_thrown(&mut store, &world, &[]);
        let vel = store.vel(bottle).unwrap();
        assert!((vel.y + EXPERIENCE_BOTTLE_GRAVITY * DRAG).abs() < 1.0e-9);
        store.set_vel(bottle, Vec3::new(0.0, -8.0, 0.0));
        let landed = tick_thrown(&mut store, &world, &[]);
        assert_eq!(landed[0].kind, Kind::ExperienceBottle);
        assert!(store.flags(bottle).unwrap().has(Flags::REMOVED));
    }

    #[test]
    fn a_splash_potion_arcs_with_potion_gravity_and_reports_its_uuid_on_landing() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let potion = store.insert(new_thrown(
            Kind::SplashPotion,
            Vec3::new(0.5, 70.0, 0.5),
            Vec3::new(0.0, 0.0, 0.5),
            Some(Uuid::from_u128(4)),
        ));
        let uuid = store.data(potion).unwrap().uuid;
        assert_eq!(
            Kind::thrown_from_name("minecraft:splash_potion"),
            Some(Kind::SplashPotion)
        );
        assert_eq!(
            kind_of(store.data(potion).unwrap()),
            Some(Kind::SplashPotion)
        );
        tick_thrown(&mut store, &world, &[]);
        let vel = store.vel(potion).unwrap();
        assert!((vel.y + POTION_GRAVITY * DRAG).abs() < 1.0e-9);
        store.set_vel(potion, Vec3::new(0.0, -8.0, 0.0));
        let landed = tick_thrown(&mut store, &world, &[]);
        assert_eq!(landed.len(), 1);
        assert_eq!((landed[0].kind, landed[0].uuid), (Kind::SplashPotion, uuid));
        assert_eq!(landed[0].owner, Some(Uuid::from_u128(4)));
    }

    #[test]
    fn a_lingering_potion_flies_like_a_splash_potion_and_reports_its_kind() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let potion = store.insert(new_thrown(
            Kind::LingeringPotion,
            Vec3::new(0.5, 70.0, 0.5),
            Vec3::new(0.0, 0.0, 0.5),
            Some(Uuid::from_u128(5)),
        ));
        let uuid = store.data(potion).unwrap().uuid;
        assert_eq!(
            Kind::thrown_from_name("minecraft:lingering_potion"),
            Some(Kind::LingeringPotion)
        );
        assert_eq!(
            kind_of(store.data(potion).unwrap()),
            Some(Kind::LingeringPotion)
        );
        assert!(Kind::LingeringPotion.is_potion() && Kind::SplashPotion.is_potion());
        assert!(!Kind::Snowball.is_potion());
        tick_thrown(&mut store, &world, &[]);
        let vel = store.vel(potion).unwrap();
        assert!((vel.y + POTION_GRAVITY * DRAG).abs() < 1.0e-9);
        store.set_vel(potion, Vec3::new(0.0, -8.0, 0.0));
        let landed = tick_thrown(&mut store, &world, &[]);
        assert_eq!(landed.len(), 1);
        assert_eq!(
            (landed[0].kind, landed[0].uuid),
            (Kind::LingeringPotion, uuid)
        );
    }

    #[test]
    fn a_brown_egg_shows_itself_and_reports_its_variant_where_it_lands() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        assert_eq!(
            Kind::thrown_from_name("minecraft:brown_egg"),
            Some(Kind::Egg)
        );
        let mut record = new_thrown(
            Kind::Egg,
            Vec3::new(0.5, 66.0, 0.5),
            Vec3::new(0.0, -8.0, 0.0),
            None,
        );
        set_egg_variant(&mut record, egg_variant_of("minecraft:brown_egg"));
        store.insert(record);
        let landed = tick_thrown(&mut store, &world, &[]);
        assert_eq!(landed.len(), 1);
        assert_eq!(landed[0].egg_variant, Some(2));
    }

    #[test]
    fn a_wind_charge_flies_level_and_expires_after_its_lifetime() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let charge = store.insert(new_thrown(
            Kind::WindCharge,
            Vec3::new(0.5, 70.0, 0.5),
            Vec3::new(0.0, 0.0, 1.0),
            None,
        ));
        tick_thrown(&mut store, &world, &[]);
        assert_eq!(store.vel(charge).unwrap().y, 0.0, "no gravity");
        let age = store.data_mut(charge).unwrap().arrow.as_mut().unwrap();
        age.age = WIND_CHARGE_LIFETIME;
        tick_thrown(&mut store, &world, &[]);
        assert!(
            store.flags(charge).unwrap().has(Flags::REMOVED),
            "a wind charge expires after 100 ticks"
        );
    }

    #[test]
    fn a_spectral_arrow_makes_the_mob_it_hits_glow() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let cow = store.insert(new_mob(
            MobKind::Cow,
            Vec3::new(0.5, 64.0, 3.5),
            &mut Rng::new(2),
        ));
        let arrow = store.insert(new_spectral_arrow(
            Vec3::new(0.5, 64.5, 0.5),
            Vec3::new(0.0, 0.0, 1.5),
            2.0,
            None,
            &mut Rng::new(1),
        ));
        assert_eq!(
            kind_of(store.data(arrow).unwrap()),
            Some(Kind::SpectralArrow)
        );
        for _ in 0..6 {
            tick_arrows(&mut store, &world, &[]);
        }
        assert!(
            store
                .data(cow)
                .unwrap()
                .effects
                .get(crate::effect::Effect::Glowing)
                .is_some()
        );
    }

    /// Vanilla `Arrow.onHitEntity` hurts with the `arrow` damage type, `getEntity` the shooter and
    /// `getDirectEntity` the arrow; `entities/creeper` reads the shooter's type.
    #[test]
    fn a_mob_hit_by_a_skeleton_arrow_records_the_shooter_and_the_arrow() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let mut rng = Rng::new(2);
        let creeper = store.insert(new_mob(
            MobKind::Creeper,
            Vec3::new(0.5, 64.0, 3.5),
            &mut rng,
        ));
        let skeleton = store.insert(new_mob(
            MobKind::Skeleton,
            Vec3::new(0.5, 64.0, -9.0),
            &mut rng,
        ));
        let owner = store.data(skeleton).unwrap().uuid;
        spawn_arrow_from(
            &mut store,
            Vec3::new(0.5, 64.5, 0.5),
            Vec3::new(0.0, 0.0, 1.5),
            owner,
        );
        for _ in 0..6 {
            tick_arrows(&mut store, &world, &[]);
        }
        let damage = mob::state(&store, creeper).unwrap().last_damage.unwrap();
        assert_eq!(damage.damage_type, "minecraft:arrow");
        assert_eq!(damage.attacker, Some("skeleton"));
        assert_eq!(damage.direct, Some("arrow"));
    }

    #[test]
    fn a_shulker_bullet_flies_straight_and_lands() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let bullet = store.insert(new_thrown(
            Kind::ShulkerBullet,
            Vec3::new(0.5, 66.0, 0.5),
            Vec3::new(0.0, -1.0, 0.0),
            None,
        ));
        assert_eq!(
            kind_of(store.data(bullet).unwrap()),
            Some(Kind::ShulkerBullet)
        );
        let mut landed = Vec::new();
        for _ in 0..10 {
            landed = tick_thrown(&mut store, &world, &[]);
            if !landed.is_empty() {
                break;
            }
        }
        assert_eq!(landed[0].kind, Kind::ShulkerBullet);
        assert_eq!(store.vel(bullet).unwrap().x, 0.0);
    }

    #[test]
    fn a_wither_skull_flies_straight_and_lands_on_a_block() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let skull = store.insert(new_thrown(
            Kind::WitherSkull,
            Vec3::new(0.5, 70.0, 0.5),
            Vec3::new(0.0, -2.0, 0.0),
            None,
        ));
        assert_eq!(
            Kind::thrown_from_name("wither_skull"),
            Some(Kind::WitherSkull)
        );
        assert_eq!(kind_of(store.data(skull).unwrap()), Some(Kind::WitherSkull));
        let mut landed = Vec::new();
        for _ in 0..10 {
            landed = tick_thrown(&mut store, &world, &[]);
            if !landed.is_empty() {
                break;
            }
        }
        assert_eq!(landed.len(), 1);
        assert_eq!(landed[0].kind, Kind::WitherSkull);
    }

    #[test]
    fn a_breeze_wind_charge_flies_level_bursts_and_is_recognised() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let charge = store.insert(new_thrown(
            Kind::BreezeWindCharge,
            Vec3::new(0.5, 70.0, 0.5),
            Vec3::new(0.0, 0.0, 1.0),
            None,
        ));
        assert_eq!(
            Kind::thrown_from_name("minecraft:breeze_wind_charge"),
            Some(Kind::BreezeWindCharge)
        );
        assert_eq!(
            kind_of(store.data(charge).unwrap()),
            Some(Kind::BreezeWindCharge)
        );
        tick_thrown(&mut store, &world, &[]);
        assert_eq!(store.vel(charge).unwrap().y, 0.0, "no gravity");
        store.data_mut(charge).unwrap().arrow.as_mut().unwrap().age = WIND_CHARGE_LIFETIME;
        tick_thrown(&mut store, &world, &[]);
        assert!(store.flags(charge).unwrap().has(Flags::REMOVED));
    }

    #[test]
    fn a_wind_charge_burst_pushes_and_hurts_a_cow() {
        let mut store = EntityStore::default();
        let cow = store.insert(new_mob(
            MobKind::Cow,
            Vec3::new(2.0, 64.0, 0.0),
            &mut Rng::new(2),
        ));
        wind_burst(&mut store, Vec3::new(0.0, 64.0, 0.0));
        assert!(
            store.vel(cow).unwrap().x > 0.1,
            "pushed away from the burst"
        );
        assert_eq!(
            mob::state(&store, cow).unwrap().health,
            MobKind::Cow.max_health() - WIND_CHARGE_DAMAGE
        );
    }

    #[test]
    fn a_wind_charge_entity_type_is_mapped_from_its_item() {
        assert_eq!(
            Kind::thrown_from_name("minecraft:wind_charge"),
            Some(Kind::WindCharge)
        );
        assert_eq!(
            Kind::thrown_from_name("experience_bottle"),
            Some(Kind::ExperienceBottle)
        );
        assert_eq!(Kind::WindCharge.entity_name(), "wind_charge");
    }

    #[test]
    fn a_pearl_lands_where_it_hits_the_floor_and_a_snowball_shoves_a_cow() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let owner = Uuid::from_u128(5);
        let pearl = store.insert(new_thrown(
            Kind::EnderPearl,
            Vec3::new(0.5, 64.4, 0.5),
            Vec3::new(0.0, -1.0, 0.0),
            Some(owner),
        ));
        let landings = tick_thrown(&mut store, &world, &[]);
        assert_eq!(landings.len(), 1);
        assert_eq!(landings[0].kind, Kind::EnderPearl);
        assert_eq!(landings[0].owner, Some(owner));
        assert!(store.flags(pearl).unwrap().has(Flags::REMOVED));

        let cow = store.insert(new_mob(
            MobKind::Cow,
            Vec3::new(0.5, 64.0, 5.0),
            &mut Rng::new(2),
        ));
        store.insert(new_thrown(
            Kind::Snowball,
            Vec3::new(0.5, 64.9, 0.5),
            Vec3::new(0.0, 0.0, 1.5),
            None,
        ));
        let mut landed = Vec::new();
        for _ in 0..20 {
            landed = tick_thrown(&mut store, &world, &[]);
            if !landed.is_empty() {
                break;
            }
        }
        assert_eq!(landed[0].kind, Kind::Snowball);
        assert!(store.vel(cow).unwrap().z > 0.1, "the cow was shoved");
        assert_eq!(
            mob::state(&store, cow).unwrap().health,
            MobKind::Cow.max_health(),
            "snowballs do no damage"
        );
    }

    #[test]
    fn snowball_hurts_blaze_for_three_damage_and_ignores_owner_during_grace() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let mut rng = Rng::new(77);
        let golem = store.insert(mob::new_mob(
            MobKind::SnowGolem,
            Vec3::new(0.5, 64.0, 0.5),
            &mut rng,
        ));
        let golem_uuid = store.data(golem).unwrap().uuid;
        let blaze = store.insert(mob::new_mob(
            MobKind::Blaze,
            Vec3::new(2.0, 64.5, 0.5),
            &mut rng,
        ));
        let blaze_hp = mob::state(&store, blaze).unwrap().health;
        // Spawn inside the golem's bbox with owner = golem_uuid: must not immediately hit golem.
        store.insert(new_thrown(
            Kind::Snowball,
            Vec3::new(0.5, 65.0, 0.5),
            Vec3::new(0.8, 0.0, 0.0),
            Some(golem_uuid),
        ));
        let mut landed = false;
        for _ in 0..10 {
            if !tick_thrown(&mut store, &world, &[]).is_empty() {
                landed = true;
                break;
            }
        }
        assert!(
            landed,
            "snowball should travel past owner and hit the blaze"
        );
        assert_eq!(
            mob::state(&store, blaze).unwrap().health,
            blaze_hp - 3.0,
            "snowball must deal 3 damage to a blaze"
        );
    }

    #[test]
    fn a_small_fireball_flies_level_like_a_fireball() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let owner = Uuid::from_u128(0x51);
        let ball = store.insert(new_thrown(
            Kind::SmallFireball,
            Vec3::new(0.5, 70.0, 0.5),
            Vec3::new(0.0, 0.0, 1.0),
            Some(owner),
        ));
        tick_thrown(&mut store, &world, &[]);
        assert_eq!(store.vel(ball).unwrap().y, 0.0, "no gravity");
        assert_eq!(
            kind_of(store.data(ball).unwrap()),
            Some(Kind::SmallFireball)
        );
        store.set_vel(ball, Vec3::new(0.0, -8.0, 0.0));
        let landed = tick_thrown(&mut store, &world, &[]);
        assert_eq!(landed[0].kind, Kind::SmallFireball);
        assert_eq!(landed[0].owner, Some(owner));
    }

    #[test]
    fn a_small_fireball_ignores_its_owner_and_stops_on_another_player() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let owner = Uuid::from_u128(0x51);
        let target = Uuid::from_u128(0x52);
        let ball = store.insert(new_thrown(
            Kind::SmallFireball,
            Vec3::new(0.5, 70.0, 0.5),
            Vec3::new(0.0, 0.0, 2.0),
            Some(owner),
        ));
        let box_ = AABB::new(0.2, 69.0, 0.2, 0.8, 71.0, 40.0);
        let landed = tick_thrown(&mut store, &world, &[(owner, box_), (target, box_)]);
        assert_eq!(landed.len(), 1);
        assert_eq!(landed[0].kind, Kind::SmallFireball);
        assert_eq!(landed[0].owner, Some(owner));
        assert!(store.flags(ball).unwrap().has(Flags::REMOVED));
    }

    #[test]
    fn a_fireball_flies_level_and_lands_on_a_wall() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let fireball = store.insert(new_thrown(
            Kind::Fireball,
            Vec3::new(0.5, 70.0, 0.5),
            Vec3::new(0.0, 0.0, 1.0),
            None,
        ));
        tick_thrown(&mut store, &world, &[]);
        assert_eq!(store.vel(fireball).unwrap().y, 0.0, "no gravity");
        assert_eq!(kind_of(store.data(fireball).unwrap()), Some(Kind::Fireball));
        store.set_vel(fireball, Vec3::new(0.0, -8.0, 0.0));
        let landed = tick_thrown(&mut store, &world, &[]);
        assert_eq!(landed[0].kind, Kind::Fireball);
    }

    #[test]
    fn arrows_fall_with_gravity_and_stick_in_blocks() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        // One step above the floor, falling: the next tick sticks in it.
        let key = spawn_arrow(
            &mut store,
            Vec3::new(0.5, 64.6, 0.5),
            Vec3::new(0.0, -1.0, 0.0),
        );
        tick_arrows(&mut store, &world, &[]);
        assert!(
            store.data(key).unwrap().arrow.unwrap().stuck,
            "an arrow flying into a floor sticks"
        );
        assert!(store.flags(key).unwrap().has(Flags::ON_GROUND));
        assert!(!store.flags(key).unwrap().has(Flags::REMOVED));
    }

    #[test]
    fn arrows_hit_dragon_parts_and_scale_non_head_damage() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let dragon = store.insert(new_mob(
            MobKind::EnderDragon,
            Vec3::new(0.0, 64.0, 0.0),
            &mut Rng::new(2),
        ));
        store.data_mut(dragon).unwrap().yaw = 0.0;
        let parts = crate::dragon::part_boxes(Vec3::new(0.0, 64.0, 0.0), 0.0).to_vec();
        let head = parts
            .iter()
            .find(|(part, _)| *part == crate::dragon::DragonPart::Head)
            .unwrap()
            .1
            .center();
        spawn_arrow(&mut store, head, Vec3::ZERO);
        tick_arrows_with_parts(&mut store, &world, &[], &[(dragon, parts.clone())]);
        assert_eq!(mob::state(&store, dragon).unwrap().health, 196.0);

        let body = parts
            .iter()
            .find(|(part, _)| *part == crate::dragon::DragonPart::Body)
            .unwrap()
            .1
            .center();
        mob::state_mut(&mut store, dragon).unwrap().hurt_time = 0;
        spawn_arrow(&mut store, body, Vec3::ZERO);
        tick_arrows_with_parts(&mut store, &world, &[], &[(dragon, parts)]);
        assert_eq!(mob::state(&store, dragon).unwrap().health, 194.0);
    }

    #[test]
    fn a_players_arrow_that_kills_a_mob_is_credited_to_the_shooter() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let cow = store.insert(new_mob(
            MobKind::Cow,
            Vec3::new(0.5, 64.0, 6.0),
            &mut Rng::new(2),
        ));
        let shooter = Uuid::from_u128(0xa11ce);
        store.insert(new_arrow(
            Vec3::new(0.5, 64.9, 0.5),
            Vec3::new(0.0, 0.0, 2.0),
            100.0,
            Some(shooter),
            &mut Rng::new(1),
        ));
        for _ in 0..40 {
            tick_arrows(&mut store, &world, &[]);
        }
        assert!(mob::state(&store, cow).is_some_and(|mob| mob.is_dead()));
        let kills = take_kills();
        assert!(kills.contains(&(shooter, "minecraft:cow")));
    }

    #[test]
    fn a_projectile_that_hurts_a_mob_is_reported_for_the_advancement_trigger() {
        let world = TestWorld::flat(64);
        let archer = Uuid::from_u128(0xa7c4e5);
        let thrower = Uuid::from_u128(0x7a1de7);
        // One cow per projectile: a second hit inside the hurt cooldown would not count.
        for (shooter, name) in [(archer, "arrow"), (thrower, "trident")] {
            let mut store = EntityStore::default();
            store.insert(new_mob(
                MobKind::Cow,
                Vec3::new(0.5, 64.0, 6.0),
                &mut Rng::new(2),
            ));
            let from = Vec3::new(0.5, 64.9, 0.5);
            let vel = Vec3::new(0.0, 0.0, 2.0);
            if name == "arrow" {
                store.insert(new_arrow(from, vel, 2.0, Some(shooter), &mut Rng::new(1)));
            } else {
                store.insert(new_trident(from, vel, Some(shooter)));
            }
            for _ in 0..60 {
                tick_arrows(&mut store, &world, &[]);
            }
            assert!(take_hurt().contains(&(shooter, name)), "{name}");
        }
    }

    #[test]
    fn universal_anger_lets_an_arrow_hit_retarget_to_a_nearer_player() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let wolf = store.insert(new_mob(
            MobKind::Wolf,
            Vec3::new(0.5, 64.0, 6.0),
            &mut Rng::new(2),
        ));
        let shooter = Uuid::from_u128(0xa11ce);
        let bystander = Uuid::from_u128(0xb175);
        let player = |x: f64, z: f64| AABB::new(x - 0.3, 64.0, z - 0.3, x + 0.3, 65.8, z + 0.3);
        let players = [(shooter, player(0.5, 0.5)), (bystander, player(4.5, 3.5))];
        spawn_arrow_from(
            &mut store,
            Vec3::new(0.5, 64.6, 0.5),
            Vec3::new(0.0, 0.0, 2.0),
            shooter,
        );
        for _ in 0..40 {
            tick_arrows_with_parts_blocks_and_anger(&mut store, &world, &players, &[], true);
        }
        let mob = mob::state(&store, wolf).unwrap();
        assert_eq!(mob.target, Some(bystander));
        assert!(mob.anger > 0);
    }

    #[test]
    fn a_trident_hurts_a_mob_like_an_arrow_for_eight() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let cow = store.insert(new_mob(
            MobKind::Cow,
            Vec3::new(0.5, 64.0, 6.0),
            &mut Rng::new(2),
        ));
        let trident = store.insert(new_trident(
            Vec3::new(0.5, 64.9, 0.5),
            Vec3::new(0.0, 0.0, 2.0),
            None,
        ));
        assert_eq!(kind_of(store.data(trident).unwrap()), Some(Kind::Trident));
        for _ in 0..40 {
            tick_arrows(&mut store, &world, &[]);
        }
        let health = mob::state(&store, cow).map_or(0.0, |m| m.health);
        assert_eq!(health, MobKind::Cow.max_health() - TRIDENT_DAMAGE);
        assert!(store.flags(trident).unwrap().has(Flags::REMOVED));
    }

    #[test]
    fn a_channeling_trident_reports_where_it_hit_a_mob() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        store.insert(new_mob(
            MobKind::Cow,
            Vec3::new(0.5, 64.0, 6.0),
            &mut Rng::new(2),
        ));
        let trident = store.insert(new_trident(
            Vec3::new(0.5, 64.9, 0.5),
            Vec3::new(0.0, 0.0, 2.0),
            None,
        ));
        store
            .data_mut(trident)
            .unwrap()
            .arrow
            .as_mut()
            .unwrap()
            .channeling = true;
        CHANNELED.lock().unwrap().clear();
        for _ in 0..40 {
            tick_arrows(&mut store, &world, &[]);
        }
        let hits = CHANNELED.lock().unwrap().clone();
        assert_eq!(hits.len(), 1);
        assert!((hits[0].0.z - 6.0).abs() < 1.0);
    }

    #[test]
    fn an_arrow_hurts_a_mob_it_passes_through() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let cow = store.insert(new_mob(
            MobKind::Cow,
            Vec3::new(0.5, 64.0, 6.0),
            &mut Rng::new(2),
        ));
        spawn_arrow(
            &mut store,
            Vec3::new(0.5, 64.9, 0.5),
            Vec3::new(0.0, 0.0, 2.0),
        );
        for _ in 0..40 {
            tick_arrows(&mut store, &world, &[]);
            if mob::state(&store, cow).is_none_or(|mob| mob.health < MobKind::Cow.max_health()) {
                break;
            }
        }
        assert!(
            mob::state(&store, cow).unwrap().health < MobKind::Cow.max_health(),
            "arrow hit the cow"
        );
    }

    #[test]
    fn arrows_hit_a_player_who_is_not_the_shooter_at_once() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let shooter = Uuid::from_u128(1);
        let target = Uuid::from_u128(2);
        let key = spawn_arrow_from(
            &mut store,
            Vec3::new(0.5, 68.0, 0.5),
            Vec3::new(0.0, 0.0, 2.0),
            shooter,
        );
        // The box starts behind the arrow and covers its first step, so the grace must not
        // apply to a player who is not the shooter.
        let box_ = AABB::new(0.2, 66.0, 1.0, 0.8, 70.0, 40.0);
        assert_eq!(
            tick_arrows(&mut store, &world, &[(target, box_)]),
            [PlayerHit {
                uuid: target,
                damage: 4.0,
                effect: None,
                flame: false,
                punch: 0,
                owner: Some(shooter),
            }]
        );
        assert!(store.flags(key).unwrap().has(Flags::REMOVED));
    }

    #[test]
    fn arrows_ignore_their_shooter_for_the_grace() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let shooter = Uuid::from_u128(7);
        // The box spans the arrow's whole flight, so the owner grace is what delays the hit.
        let box_ = AABB::new(0.2, 64.0, 0.2, 0.8, 70.0, 40.0);
        let key = spawn_arrow_from(
            &mut store,
            Vec3::new(0.5, 68.0, 0.5),
            Vec3::new(0.0, 0.0, 0.2),
            shooter,
        );
        for _ in 0..OWNER_GRACE {
            assert!(tick_arrows(&mut store, &world, &[(shooter, box_)]).is_empty());
            assert!(!store.flags(key).unwrap().has(Flags::REMOVED));
        }
        assert_eq!(
            tick_arrows(&mut store, &world, &[(shooter, box_)]),
            [PlayerHit {
                uuid: shooter,
                damage: 4.0,
                effect: None,
                flame: false,
                punch: 0,
                owner: Some(shooter),
            }]
        );
    }

    #[test]
    fn stray_and_bogged_arrow_effects_apply_to_mobs_and_players() {
        use crate::effect::{Effect, MobEffectInstance};

        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let cow = store.insert(new_mob(
            MobKind::Cow,
            Vec3::new(0.5, 64.0, 4.0),
            &mut Rng::new(2),
        ));
        let slowness = MobEffectInstance::new(Effect::Slowness.id(), STRAY_SLOWNESS_TICKS, 0);
        let stray_arrow = with_effect(
            new_arrow(
                Vec3::new(0.5, 64.9, 0.5),
                Vec3::new(0.0, 0.0, 2.0),
                2.0,
                None,
                &mut Rng::new(1),
            ),
            slowness,
        );
        store.insert(stray_arrow);
        for _ in 0..10 {
            tick_arrows(&mut store, &world, &[]);
        }
        assert_eq!(
            store.data(cow).unwrap().effects.get(Effect::Slowness),
            Some(&slowness),
            "stray arrow applies 600 ticks of Slowness to struck mobs"
        );

        let player = Uuid::from_u128(0xB066);
        let poison = MobEffectInstance::new(Effect::Poison.id(), BOGGED_POISON_TICKS, 0);
        let bogged_arrow = with_effect(
            new_arrow(
                Vec3::new(0.5, 65.5, 0.5),
                Vec3::new(0.0, 0.0, 2.0),
                2.0,
                None,
                &mut Rng::new(1),
            ),
            poison,
        );
        store.insert(bogged_arrow);
        let box_ = AABB::new(0.2, 64.0, 2.0, 0.8, 66.0, 3.0);
        let hits = tick_arrows(&mut store, &world, &[(player, box_)]);
        assert_eq!(
            hits,
            [PlayerHit {
                uuid: player,
                damage: 2.0,
                effect: Some(poison),
                flame: false,
                punch: 0,
                owner: None,
            }]
        );
    }

    #[test]
    fn flame_and_punch_arrows_ignite_and_knock_back_mobs() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let cow = store.insert(new_mob(
            MobKind::Cow,
            Vec3::new(0.5, 64.0, 3.0),
            &mut Rng::new(4),
        ));
        let mut arrow = new_arrow(
            Vec3::new(0.5, 64.9, 0.5),
            Vec3::new(0.0, 0.0, 2.5),
            4.0,
            None,
            &mut Rng::new(1),
        );
        arrow.data.arrow.as_mut().unwrap().flame = true;
        arrow.data.arrow.as_mut().unwrap().punch = 2;
        store.insert(arrow);
        for _ in 0..5 {
            tick_arrows(&mut store, &world, &[]);
        }
        assert_eq!(mob::state(&store, cow).unwrap().fire, 100);
        assert!(store.vel(cow).unwrap().z > 1.0, "punch 2 pushes along +z");
    }

    #[test]
    fn piercing_arrow_passes_through_first_mob_and_hits_second() {
        let world = TestWorld::flat(64);
        let mut store = EntityStore::default();
        let cow1 = store.insert(new_mob(
            MobKind::Cow,
            Vec3::new(0.5, 64.0, 2.5),
            &mut Rng::new(4),
        ));
        let cow2 = store.insert(new_mob(
            MobKind::Cow,
            Vec3::new(0.5, 64.0, 5.5),
            &mut Rng::new(5),
        ));
        let mut arrow = new_arrow(
            Vec3::new(0.5, 64.9, 0.5),
            Vec3::new(0.0, 0.0, 1.5),
            4.0,
            None,
            &mut Rng::new(1),
        );
        arrow.data.arrow.as_mut().unwrap().pierce_level = 1;
        store.insert(arrow);
        for _ in 0..8 {
            tick_arrows(&mut store, &world, &[]);
        }
        assert!(mob::state(&store, cow1).unwrap().health < MobKind::Cow.max_health());
        assert!(mob::state(&store, cow2).unwrap().health < MobKind::Cow.max_health());
    }

    #[test]
    fn small_fireball_accelerates_without_gravity_and_ignores_shooter_grace() {
        struct WallWorld;
        impl BlockGetter for WallWorld {
            fn block_state(&self, x: i32, y: i32, z: i32) -> Option<u16> {
                if y < 64 || (z == 3 && (-2..=2).contains(&x) && (64..=70).contains(&y)) {
                    ferrite_data::blocks::default_state("stone")
                } else {
                    ferrite_data::blocks::default_state("air")
                }
            }
        }
        let mut store = EntityStore::default();
        let blaze = store.insert(new_mob(
            MobKind::Blaze,
            Vec3::new(0.5, 64.0, 0.5),
            &mut Rng::new(3),
        ));
        let blaze_uuid = store.data(blaze).unwrap().uuid;
        let ball = store.insert(new_thrown(
            Kind::SmallFireball,
            Vec3::new(0.5, 65.4, 0.5),
            Vec3::new(0.0, 0.0, SMALL_FIREBALL_ACCELERATION),
            Some(blaze_uuid),
        ));
        let landed = tick_thrown(&mut store, &WallWorld, &[]);
        assert!(
            landed.is_empty(),
            "owner grace protects firing blaze on tick 1"
        );
        let vel = store.vel(ball).unwrap();
        assert_eq!(vel.y, 0.0, "small fireballs ignore gravity");
        assert!(
            vel.z > SMALL_FIREBALL_ACCELERATION,
            "small fireballs accelerate along their heading: {vel:?}"
        );

        let mut hit = Vec::new();
        for _ in 0..20 {
            hit = tick_thrown(&mut store, &WallWorld, &[]);
            if !hit.is_empty() {
                break;
            }
        }
        assert_eq!(hit.len(), 1);
        assert_eq!(hit[0].owner, Some(blaze_uuid));
        assert!(
            matches!(hit[0].hit, HitTarget::Block { adjacent } if adjacent[2] == 2),
            "block impact reports adjacent air cell before wall: {:?}",
            hit[0]
        );
    }

    #[test]
    fn fireball_applies_inertia_and_shulker_bullet_homes_toward_player() {
        let mut store = EntityStore::default();
        let world = TestWorld::flat(64);
        let fireball = store.insert(new_thrown(
            Kind::Fireball,
            Vec3::new(0.5, 68.0, 0.5),
            Vec3::new(0.0, 0.0, SMALL_FIREBALL_ACCELERATION),
            None,
        ));
        let bullet = store.insert(new_thrown(
            Kind::ShulkerBullet,
            Vec3::new(0.5, 68.0, 0.5),
            Vec3::ZERO,
            None,
        ));
        let target_player = (
            Uuid::from_u128(0x55),
            AABB::new(8.0, 67.0, 0.0, 8.6, 68.8, 0.6),
        );
        let landed = tick_thrown(&mut store, &world, &[target_player]);
        assert!(landed.is_empty());
        let f_vel = store.vel(fireball).unwrap();
        assert_eq!(f_vel.y, 0.0);
        assert!(f_vel.z > SMALL_FIREBALL_ACCELERATION);

        let b_vel = store.vel(bullet).unwrap();
        assert!(
            b_vel.x > 0.05 && b_vel.z.abs() < 1.0e-9,
            "shulker bullet must steer along dominant +X axis toward player: {b_vel:?}"
        );
    }
}
