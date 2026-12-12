//! Minimal living-mob framework: the first passive animals, their health, damage and
//! knockback, death, fall damage and vanilla despawn rules.
//!
//! Kinds are resolved from the vanilla entity data (`ferrite_data::entity_props`), so
//! dimensions, tracking, attributes and loot table names come from the 26.3 generated
//! reports instead of being restated here. Active mob behaviour (goals, spawning) lives in
//! [`crate::ai`] and [`crate::spawn`].

use crate::id::{EntityKey, allocate_id, random_uuid};
use crate::rng::Rng;
use crate::store::{EntityData, EntityRecord, EntityStore, Flags};
use ferrite_data::entity_props::{self, EntityProps};
use ferrite_math::Vec3;

/// Ticks a mob ignores further hits after being hurt (vanilla `invulnerableTime / 2`).
pub const HURT_COOLDOWN: u16 = 10;
/// Vanilla creature despawn distance (`MobCategory.CREATURE.getDespawnDistance()`).
pub const DESPAWN_DISTANCE: f64 = 128.0;
/// Inside this radius a mob's no-action timer resets (`getNoDespawnDistance()`).
pub const NO_DESPAWN_DISTANCE: f64 = 32.0;
/// Ticks without a nearby player before the random despawn roll starts.
pub const NO_ACTION_TICKS: u32 = 600;
/// How long a wild wolf stays angry (vanilla 20 to 39 seconds, the shorter value here).
pub const WOLF_ANGER_TICKS: u16 = 400;
/// How long a provoked enderman hunts its attacker (`NeutralMob` persistent anger, ~30 s).
pub const ENDERMAN_ANGER_TICKS: u16 = 600;
/// How long an angered piglin hunts its attacker (`PiglinAi.ANGER_DURATION`, 600 ticks).
pub const PIGLIN_ANGER_TICKS: u16 = 600;
/// Baby piglin starting age (`AgeableMob.BABY_START_AGE`).
pub const PIGLIN_BABY_AGE: i32 = -24_000;
/// Vanilla `Blaze.DATA_FLAGS_ID` and `onFire` bit.
pub const BLAZE_FLAGS_INDEX: u8 = 16;
pub const BLAZE_FLAG_ON_FIRE: i8 = 1;
/// Vanilla `Witch.DATA_USING_ITEM` metadata index and drink duration (`Consumable.DEFAULT_CONSUME_SECONDS` * 20).
pub const WITCH_USING_ITEM_INDEX: u8 = 17;
pub const WITCH_DRINK_TICKS: u16 = 32;
/// Vanilla `Witch.getDamageAfterMagicAbsorb`: 85% resistance to `#minecraft:witch_resistant_to`.
pub const WITCH_MAGIC_DAMAGE_SCALE: f32 = 0.15;
/// Vanilla `Piglin.DATA_BABY_ID` and `Piglin.DATA_IS_CHARGING_CROSSBOW`.
pub const PIGLIN_BABY_INDEX: u8 = 17;
pub const PIGLIN_CHARGING_CROSSBOW_INDEX: u8 = 18;
/// Ticks a passive mob flees after being hurt (vanilla panic goal duration is 100-200).
pub const PANIC_TICKS: u16 = 100;
/// Vanilla `Chicken` waits 6000 to 11999 ticks between eggs.
pub const CHICKEN_EGG_MIN: u32 = 6000;
pub const CHICKEN_EGG_SPAN: i32 = 6000;

/// The mobs this server knows how to simulate: passive animals, neutral and hostile monsters,
/// villagers, golems, and bosses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MobKind {
    Chicken,
    Cow,
    Pig,
    Sheep,
    Zombie,
    Skeleton,
    Spider,
    Creeper,
    Enderman,
    Villager,
    EnderDragon,
    Wolf,
    Cat,
    Parrot,
    Horse,
    Donkey,
    Mule,
    Llama,
    /// `minecraft:trader_llama`: a llama led by a wandering trader.
    TraderLlama,
    /// `minecraft:wandering_trader`.
    WanderingTrader,
    Drowned,
    Husk,
    ZombieVillager,
    Stray,
    Bogged,
    WitherSkeleton,
    Blaze,
    CaveSpider,
    Witch,
    Piglin,
    ZombifiedPiglin,
    IronGolem,
    SnowGolem,
    Goat,
    Fox,
    Rabbit,
    Frog,
    Turtle,
    Bee,
    Mooshroom,
    Slime,
    MagmaCube,
    Hoglin,
    Zoglin,
    PiglinBrute,
    Vindicator,
    Pillager,
    Evoker,
    Ravager,
    Guardian,
    ElderGuardian,
    Phantom,
    Wither,
    Warden,
    Breeze,
    Creaking,
    Shulker,
    Strider,
    Allay,
    Axolotl,
    Camel,
    Sniffer,
    Armadillo,
    Ghast,
    Vex,
    Silverfish,
    Endermite,
    Squid,
    GlowSquid,
    Dolphin,
    Cod,
    Salmon,
    Pufferfish,
    TropicalFish,
    Tadpole,
    Bat,
    Ocelot,
    Panda,
    PolarBear,
    SkeletonHorse,
    ZombieHorse,
    Illusioner,
    Giant,
    CamelHusk,
    CopperGolem,
    HappyGhast,
    Nautilus,
    ZombieNautilus,
    Parched,
    SulfurCube,
}

impl MobKind {
    /// The passive kinds, in a fixed order for creature spawning.
    pub const ALL: [Self; 4] = [Self::Chicken, Self::Cow, Self::Pig, Self::Sheep];
    /// The hostile kinds, in a fixed order for monster spawning.
    pub const HOSTILE: [Self; 5] = [
        Self::Zombie,
        Self::Skeleton,
        Self::Spider,
        Self::Creeper,
        Self::Enderman,
    ];
    /// Every modelled kind.
    pub const ALL_MOBS: [Self; 90] = [
        Self::Chicken,
        Self::Cow,
        Self::Pig,
        Self::Sheep,
        Self::Zombie,
        Self::Skeleton,
        Self::Spider,
        Self::Creeper,
        Self::Enderman,
        Self::Villager,
        Self::EnderDragon,
        Self::Wolf,
        Self::Cat,
        Self::Parrot,
        Self::Horse,
        Self::Donkey,
        Self::Mule,
        Self::Llama,
        Self::TraderLlama,
        Self::WanderingTrader,
        Self::Drowned,
        Self::Husk,
        Self::ZombieVillager,
        Self::Stray,
        Self::Bogged,
        Self::WitherSkeleton,
        Self::Blaze,
        Self::CaveSpider,
        Self::Witch,
        Self::Piglin,
        Self::ZombifiedPiglin,
        Self::IronGolem,
        Self::SnowGolem,
        Self::Goat,
        Self::Fox,
        Self::Rabbit,
        Self::Frog,
        Self::Turtle,
        Self::Bee,
        Self::Mooshroom,
        Self::Slime,
        Self::MagmaCube,
        Self::Hoglin,
        Self::Zoglin,
        Self::PiglinBrute,
        Self::Vindicator,
        Self::Pillager,
        Self::Evoker,
        Self::Ravager,
        Self::Guardian,
        Self::ElderGuardian,
        Self::Phantom,
        Self::Wither,
        Self::Warden,
        Self::Breeze,
        Self::Creaking,
        Self::Shulker,
        Self::Strider,
        Self::Allay,
        Self::Axolotl,
        Self::Camel,
        Self::Sniffer,
        Self::Armadillo,
        Self::Ghast,
        Self::Vex,
        Self::Silverfish,
        Self::Endermite,
        Self::Squid,
        Self::GlowSquid,
        Self::Dolphin,
        Self::Cod,
        Self::Salmon,
        Self::Pufferfish,
        Self::TropicalFish,
        Self::Tadpole,
        Self::Bat,
        Self::Ocelot,
        Self::Panda,
        Self::PolarBear,
        Self::SkeletonHorse,
        Self::ZombieHorse,
        Self::Illusioner,
        Self::Giant,
        Self::CamelHusk,
        Self::CopperGolem,
        Self::HappyGhast,
        Self::Nautilus,
        Self::ZombieNautilus,
        Self::Parched,
        Self::SulfurCube,
    ];

    /// Vanilla entity type id, e.g. `"minecraft:cow"`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Chicken => "minecraft:chicken",
            Self::Cow => "minecraft:cow",
            Self::Pig => "minecraft:pig",
            Self::Sheep => "minecraft:sheep",
            Self::Zombie => "minecraft:zombie",
            Self::Skeleton => "minecraft:skeleton",
            Self::Spider => "minecraft:spider",
            Self::Creeper => "minecraft:creeper",
            Self::Enderman => "minecraft:enderman",
            Self::Villager => "minecraft:villager",
            Self::EnderDragon => "minecraft:ender_dragon",
            Self::Wolf => "minecraft:wolf",
            Self::Cat => "minecraft:cat",
            Self::Parrot => "minecraft:parrot",
            Self::Horse => "minecraft:horse",
            Self::Donkey => "minecraft:donkey",
            Self::Mule => "minecraft:mule",
            Self::Llama => "minecraft:llama",
            Self::TraderLlama => "minecraft:trader_llama",
            Self::WanderingTrader => "minecraft:wandering_trader",
            Self::Drowned => "minecraft:drowned",
            Self::Husk => "minecraft:husk",
            Self::ZombieVillager => "minecraft:zombie_villager",
            Self::Stray => "minecraft:stray",
            Self::Bogged => "minecraft:bogged",
            Self::WitherSkeleton => "minecraft:wither_skeleton",
            Self::Blaze => "minecraft:blaze",
            Self::CaveSpider => "minecraft:cave_spider",
            Self::Witch => "minecraft:witch",
            Self::Piglin => "minecraft:piglin",
            Self::ZombifiedPiglin => "minecraft:zombified_piglin",
            Self::IronGolem => "minecraft:iron_golem",
            Self::SnowGolem => "minecraft:snow_golem",
            Self::Goat => "minecraft:goat",
            Self::Fox => "minecraft:fox",
            Self::Rabbit => "minecraft:rabbit",
            Self::Frog => "minecraft:frog",
            Self::Turtle => "minecraft:turtle",
            Self::Bee => "minecraft:bee",
            Self::Mooshroom => "minecraft:mooshroom",
            Self::Slime => "minecraft:slime",
            Self::MagmaCube => "minecraft:magma_cube",
            Self::Hoglin => "minecraft:hoglin",
            Self::Zoglin => "minecraft:zoglin",
            Self::PiglinBrute => "minecraft:piglin_brute",
            Self::Vindicator => "minecraft:vindicator",
            Self::Pillager => "minecraft:pillager",
            Self::Evoker => "minecraft:evoker",
            Self::Ravager => "minecraft:ravager",
            Self::Guardian => "minecraft:guardian",
            Self::ElderGuardian => "minecraft:elder_guardian",
            Self::Phantom => "minecraft:phantom",
            Self::Wither => "minecraft:wither",
            Self::Warden => "minecraft:warden",
            Self::Breeze => "minecraft:breeze",
            Self::Creaking => "minecraft:creaking",
            Self::Shulker => "minecraft:shulker",
            Self::Strider => "minecraft:strider",
            Self::Allay => "minecraft:allay",
            Self::Axolotl => "minecraft:axolotl",
            Self::Camel => "minecraft:camel",
            Self::Sniffer => "minecraft:sniffer",
            Self::Armadillo => "minecraft:armadillo",
            Self::Ghast => "minecraft:ghast",
            Self::Vex => "minecraft:vex",
            Self::Silverfish => "minecraft:silverfish",
            Self::Endermite => "minecraft:endermite",
            Self::Squid => "minecraft:squid",
            Self::GlowSquid => "minecraft:glow_squid",
            Self::Dolphin => "minecraft:dolphin",
            Self::Cod => "minecraft:cod",
            Self::Salmon => "minecraft:salmon",
            Self::Pufferfish => "minecraft:pufferfish",
            Self::TropicalFish => "minecraft:tropical_fish",
            Self::Tadpole => "minecraft:tadpole",
            Self::Bat => "minecraft:bat",
            Self::Ocelot => "minecraft:ocelot",
            Self::Panda => "minecraft:panda",
            Self::PolarBear => "minecraft:polar_bear",
            Self::SkeletonHorse => "minecraft:skeleton_horse",
            Self::ZombieHorse => "minecraft:zombie_horse",
            Self::Illusioner => "minecraft:illusioner",
            Self::Giant => "minecraft:giant",
            Self::CamelHusk => "minecraft:camel_husk",
            Self::CopperGolem => "minecraft:copper_golem",
            Self::HappyGhast => "minecraft:happy_ghast",
            Self::Nautilus => "minecraft:nautilus",
            Self::ZombieNautilus => "minecraft:zombie_nautilus",
            Self::Parched => "minecraft:parched",
            Self::SulfurCube => "minecraft:sulfur_cube",
        }
    }

    /// Whether an owner can tame, seat and call this kind (`TamableAnimal`).
    pub fn is_tameable(self) -> bool {
        matches!(self, Self::Wolf | Self::Cat | Self::Parrot)
    }

    /// Horses, donkeys and mules: rideable, tamed by riding and saddled (`AbstractHorse`).
    pub fn is_equine(self) -> bool {
        matches!(
            self,
            Self::Horse
                | Self::Donkey
                | Self::Mule
                | Self::Llama
                | Self::TraderLlama
                | Self::SkeletonHorse
                | Self::ZombieHorse
        )
    }

    /// A llama or a trader llama.
    pub fn is_llama(self) -> bool {
        matches!(self, Self::Llama | Self::TraderLlama)
    }

    /// Zombie family (`Zombie`, `Drowned`, `Husk`, `ZombieVillager`, `ZombifiedPiglin`).
    pub fn is_zombie_like(self) -> bool {
        matches!(
            self,
            Self::Zombie
                | Self::Drowned
                | Self::Husk
                | Self::ZombieVillager
                | Self::ZombifiedPiglin
        )
    }

    /// Skeleton family (`Skeleton`, `Stray`, `Bogged`, `WitherSkeleton`, `Parched`).
    pub fn is_skeleton_like(self) -> bool {
        matches!(
            self,
            Self::Skeleton | Self::Stray | Self::Bogged | Self::WitherSkeleton | Self::Parched
        )
    }

    /// Ranged bow skeleton (`Skeleton`, `Stray`, `Bogged`, `Parched`).
    pub fn is_bow_skeleton(self) -> bool {
        matches!(
            self,
            Self::Skeleton | Self::Stray | Self::Bogged | Self::Parched
        )
    }

    /// Spider family (`Spider`, `CaveSpider`).
    pub fn is_spider_like(self) -> bool {
        matches!(self, Self::Spider | Self::CaveSpider)
    }

    /// Vanilla `minecraft:knockback_resistance` base attribute for mobs that resist knockback.
    pub fn knockback_resistance(self) -> f64 {
        match self {
            Self::IronGolem | Self::Warden | Self::Shulker => 1.0,
            Self::Ravager => 0.75,
            Self::Hoglin | Self::Zoglin => 0.6,
            _ => 0.0,
        }
    }

    /// Vanilla `#minecraft:undead` entity tag: takes bonus damage from Smite.
    pub fn is_undead(self) -> bool {
        self.is_zombie_like()
            || self.is_skeleton_like()
            || matches!(
                self,
                Self::Phantom
                    | Self::Wither
                    | Self::SkeletonHorse
                    | Self::ZombieHorse
                    | Self::Zoglin
                    | Self::ZombieNautilus
                    | Self::CamelHusk
            )
    }

    /// Vanilla `#minecraft:arthropod` entity tag: takes bonus damage + Slowness IV from Bane of Arthropods.
    pub fn is_arthropod(self) -> bool {
        self.is_spider_like() || matches!(self, Self::Silverfish | Self::Endermite | Self::Bee)
    }

    /// Vanilla `#minecraft:sensitive_to_impaling` / aquatic mobs: takes bonus damage from Impaling.
    pub fn is_aquatic(self) -> bool {
        matches!(
            self,
            Self::Squid
                | Self::GlowSquid
                | Self::Dolphin
                | Self::Cod
                | Self::Salmon
                | Self::Pufferfish
                | Self::TropicalFish
                | Self::Tadpole
                | Self::Guardian
                | Self::ElderGuardian
                | Self::Turtle
                | Self::Axolotl
                | Self::Nautilus
                | Self::ZombieNautilus
        )
    }

    /// Whether open daylight ignites this monster when unhelmeted (`Mob.isSunBurnTick`).
    /// Husks, wither skeletons, and zombified piglins are immune to sunlight.
    pub fn burns_in_daylight(self) -> bool {
        matches!(
            self,
            Self::Zombie
                | Self::Drowned
                | Self::ZombieVillager
                | Self::Skeleton
                | Self::Stray
                | Self::Bogged
                | Self::Phantom
                | Self::ZombieNautilus
        )
    }

    /// Whether this entity is immune to fire damage and ignition (`EntityType.fireImmune`).
    pub fn is_fire_immune(self) -> bool {
        matches!(
            self,
            Self::Blaze
                | Self::Ghast
                | Self::ZombifiedPiglin
                | Self::WitherSkeleton
                | Self::MagmaCube
                | Self::SulfurCube
                | Self::Zoglin
                | Self::Wither
                | Self::Strider
        )
    }

    /// Illagers and raiders (`Witch`, `Vindicator`, `Pillager`, `Evoker`, `Illusioner`, `Ravager`).
    pub fn is_raider(self) -> bool {
        matches!(
            self,
            Self::Witch
                | Self::Vindicator
                | Self::Pillager
                | Self::Evoker
                | Self::Illusioner
                | Self::Ravager
        )
    }

    /// Whether this kind hunts players (vanilla `Monster`/`Enemy`).
    pub fn is_hostile(self) -> bool {
        matches!(
            self,
            Self::Zombie
                | Self::Drowned
                | Self::Husk
                | Self::ZombieVillager
                | Self::Skeleton
                | Self::Stray
                | Self::Bogged
                | Self::WitherSkeleton
                | Self::Spider
                | Self::CaveSpider
                | Self::Creeper
                | Self::Enderman
                | Self::Blaze
                | Self::Witch
                | Self::Piglin
                | Self::ZombifiedPiglin
                | Self::Slime
                | Self::MagmaCube
                | Self::Hoglin
                | Self::Zoglin
                | Self::PiglinBrute
                | Self::Vindicator
                | Self::Pillager
                | Self::Evoker
                | Self::Illusioner
                | Self::Ravager
                | Self::Guardian
                | Self::ElderGuardian
                | Self::Phantom
                | Self::Wither
                | Self::Warden
                | Self::Breeze
                | Self::Creaking
                | Self::Shulker
                | Self::Ghast
                | Self::Vex
                | Self::Silverfish
                | Self::Endermite
                | Self::Giant
                | Self::Parched
                | Self::SulfurCube
        )
    }

    /// Vanilla `MobCategory` name from the generated entity data.
    pub fn category(self) -> &'static str {
        self.props().category
    }

    /// Melee damage, from the type's default `minecraft:attack_damage` attribute.
    pub fn attack_damage(self) -> f32 {
        entity_props::default_attribute(self.entity_type(), "attack_damage").unwrap_or(2.0) as f32
    }

    /// How far the mob notices and follows a player (`follow_range` attribute).
    pub fn follow_range(self) -> f64 {
        entity_props::default_attribute(self.entity_type(), "follow_range")
            .unwrap_or(16.0)
            .clamp(8.0, 48.0)
    }

    /// Mobs whose melee uses vanilla's default attack box (`Mob.DEFAULT_ATTACK_REACH`) rather
    /// than a bespoke range.
    pub fn uses_default_attack_reach(self) -> bool {
        matches!(
            self,
            Self::Zombie
                | Self::Drowned
                | Self::Husk
                | Self::ZombieVillager
                | Self::ZombifiedPiglin
                | Self::WitherSkeleton
                | Self::Spider
                | Self::CaveSpider
                | Self::Enderman
                | Self::PolarBear
        )
    }

    /// Vanilla melee reach of the modelled monsters.
    pub fn attack_reach(self) -> f64 {
        match self {
            Self::Giant => 3.5,
            Self::Zombie
            | Self::Drowned
            | Self::Husk
            | Self::ZombieVillager
            | Self::ZombifiedPiglin
            | Self::WitherSkeleton
            | Self::Spider
            | Self::CaveSpider
            | Self::Enderman
            | Self::IronGolem
            | Self::Ravager
            | Self::Warden
            | Self::PolarBear => 2.5,
            Self::Hoglin | Self::Zoglin | Self::PiglinBrute | Self::Vindicator | Self::Creaking => {
                2.2
            }
            _ => 2.0,
        }
    }

    /// Vanilla properties of this entity type.
    pub fn props(self) -> &'static EntityProps {
        entity_props::by_name(self.name()).expect("the vanilla data knows every mob kind")
    }

    /// Global protocol id of the entity type.
    pub fn entity_type(self) -> u16 {
        self.props().id
    }

    /// Base maximum health, from the type's default `minecraft:max_health` attribute.
    pub fn max_health(self) -> f32 {
        entity_props::default_attribute(self.entity_type(), "max_health").unwrap_or(10.0) as f32
    }

    /// Base movement speed, from the type's default `minecraft:movement_speed` attribute.
    pub fn movement_speed(self) -> f64 {
        entity_props::default_attribute(self.entity_type(), "movement_speed").unwrap_or(0.25)
    }

    /// Jump impulse, from the type's default `minecraft:jump_strength` attribute.
    pub fn jump_strength(self) -> f64 {
        entity_props::default_attribute(self.entity_type(), "jump_strength").unwrap_or(0.42)
    }

    /// The entity loot table, e.g. `minecraft:entities/cow`.
    pub fn loot_table(self) -> &'static str {
        match self {
            Self::Chicken => "minecraft:entities/chicken",
            Self::Cow => "minecraft:entities/cow",
            Self::Pig => "minecraft:entities/pig",
            Self::Sheep => "minecraft:entities/sheep",
            Self::Zombie => "minecraft:entities/zombie",
            Self::Skeleton => "minecraft:entities/skeleton",
            Self::Spider => "minecraft:entities/spider",
            Self::Creeper => "minecraft:entities/creeper",
            Self::Enderman => "minecraft:entities/enderman",
            // Villagers drop their held items only, which this server does not model.
            Self::Villager => "",
            // The dragon drops experience and the egg, handled by the fight.
            Self::EnderDragon => "",
            // A wolf drops nothing.
            Self::Wolf => "",
            Self::Cat => "minecraft:entities/cat",
            Self::Parrot => "minecraft:entities/parrot",
            Self::Horse => "minecraft:entities/horse",
            Self::Donkey => "minecraft:entities/donkey",
            Self::Mule => "minecraft:entities/mule",
            Self::Llama => "minecraft:entities/llama",
            Self::TraderLlama => "minecraft:entities/trader_llama",
            Self::WanderingTrader => "minecraft:entities/wandering_trader",
            Self::Drowned => "minecraft:entities/drowned",
            Self::Husk => "minecraft:entities/husk",
            Self::ZombieVillager => "minecraft:entities/zombie_villager",
            Self::Stray => "minecraft:entities/stray",
            Self::Bogged => "minecraft:entities/bogged",
            Self::WitherSkeleton => "minecraft:entities/wither_skeleton",
            Self::Blaze => "minecraft:entities/blaze",
            Self::CaveSpider => "minecraft:entities/cave_spider",
            Self::Witch => "minecraft:entities/witch",
            Self::Piglin => "minecraft:entities/piglin",
            Self::ZombifiedPiglin => "minecraft:entities/zombified_piglin",
            Self::IronGolem => "minecraft:entities/iron_golem",
            Self::SnowGolem => "minecraft:entities/snow_golem",
            Self::Goat => "minecraft:entities/goat",
            Self::Fox => "minecraft:entities/fox",
            Self::Rabbit => "minecraft:entities/rabbit",
            Self::Frog => "minecraft:entities/frog",
            Self::Turtle => "minecraft:entities/turtle",
            Self::Bee => "minecraft:entities/bee",
            Self::Mooshroom => "minecraft:entities/mooshroom",
            Self::Slime => "minecraft:entities/slime",
            Self::MagmaCube => "minecraft:entities/magma_cube",
            Self::Hoglin => "minecraft:entities/hoglin",
            Self::Zoglin => "minecraft:entities/zoglin",
            Self::PiglinBrute => "minecraft:entities/piglin_brute",
            Self::Vindicator => "minecraft:entities/vindicator",
            Self::Pillager => "minecraft:entities/pillager",
            Self::Evoker => "minecraft:entities/evoker",
            Self::Ravager => "minecraft:entities/ravager",
            Self::Guardian => "minecraft:entities/guardian",
            Self::ElderGuardian => "minecraft:entities/elder_guardian",
            Self::Phantom => "minecraft:entities/phantom",
            Self::Wither => "minecraft:entities/wither",
            Self::Warden => "minecraft:entities/warden",
            Self::Breeze => "minecraft:entities/breeze",
            Self::Creaking => "minecraft:entities/creaking",
            Self::Shulker => "minecraft:entities/shulker",
            Self::Strider => "minecraft:entities/strider",
            Self::Allay => "minecraft:entities/allay",
            Self::Axolotl => "minecraft:entities/axolotl",
            Self::Camel => "minecraft:entities/camel",
            Self::Sniffer => "minecraft:entities/sniffer",
            Self::Armadillo => "minecraft:entities/armadillo",
            Self::Ghast => "minecraft:entities/ghast",
            Self::Vex => "minecraft:entities/vex",
            Self::Silverfish => "minecraft:entities/silverfish",
            Self::Endermite => "minecraft:entities/endermite",
            Self::Squid => "minecraft:entities/squid",
            Self::GlowSquid => "minecraft:entities/glow_squid",
            Self::Dolphin => "minecraft:entities/dolphin",
            Self::Cod => "minecraft:entities/cod",
            Self::Salmon => "minecraft:entities/salmon",
            Self::Pufferfish => "minecraft:entities/pufferfish",
            Self::TropicalFish => "minecraft:entities/tropical_fish",
            Self::Tadpole => "minecraft:entities/tadpole",
            Self::Bat => "minecraft:entities/bat",
            Self::Ocelot => "minecraft:entities/ocelot",
            Self::Panda => "minecraft:entities/panda",
            Self::PolarBear => "minecraft:entities/polar_bear",
            Self::SkeletonHorse => "minecraft:entities/skeleton_horse",
            Self::ZombieHorse => "minecraft:entities/zombie_horse",
            Self::Illusioner => "minecraft:entities/illusioner",
            Self::Giant => "minecraft:entities/giant",
            Self::CamelHusk => "minecraft:entities/camel_husk",
            Self::CopperGolem => "minecraft:entities/copper_golem",
            Self::HappyGhast => "minecraft:entities/happy_ghast",
            Self::Nautilus => "minecraft:entities/nautilus",
            Self::ZombieNautilus => "minecraft:entities/zombie_nautilus",
            Self::Parched => "minecraft:entities/parched",
            Self::SulfurCube => "minecraft:entities/sulfur_cube",
        }
    }

    /// The kind of an entity type id, when it is one of the modelled mobs.
    pub fn from_entity_type(kind: u16) -> Option<Self> {
        Self::ALL_MOBS
            .into_iter()
            .find(|mob| mob.entity_type() == kind)
    }

    /// The kind of a name, with or without the namespace.
    pub fn from_name(name: &str) -> Option<Self> {
        entity_props::by_name(name).and_then(|props| Self::from_entity_type(props.id))
    }

    /// English display name, as used by `/summon` feedback.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Chicken => "Chicken",
            Self::Cow => "Cow",
            Self::Pig => "Pig",
            Self::Sheep => "Sheep",
            Self::Zombie => "Zombie",
            Self::Skeleton => "Skeleton",
            Self::Spider => "Spider",
            Self::Creeper => "Creeper",
            Self::Enderman => "Enderman",
            Self::Villager => "Villager",
            Self::EnderDragon => "Ender Dragon",
            Self::Wolf => "Wolf",
            Self::Cat => "Cat",
            Self::Parrot => "Parrot",
            Self::Horse => "Horse",
            Self::Donkey => "Donkey",
            Self::Mule => "Mule",
            Self::Llama => "Llama",
            Self::TraderLlama => "Trader Llama",
            Self::WanderingTrader => "Wandering Trader",
            Self::Drowned => "Drowned",
            Self::Husk => "Husk",
            Self::ZombieVillager => "Zombie Villager",
            Self::Stray => "Stray",
            Self::Bogged => "Bogged",
            Self::WitherSkeleton => "Wither Skeleton",
            Self::Blaze => "Blaze",
            Self::CaveSpider => "Cave Spider",
            Self::Witch => "Witch",
            Self::Piglin => "Piglin",
            Self::ZombifiedPiglin => "Zombified Piglin",
            Self::IronGolem => "Iron Golem",
            Self::SnowGolem => "Snow Golem",
            Self::Goat => "Goat",
            Self::Fox => "Fox",
            Self::Rabbit => "Rabbit",
            Self::Frog => "Frog",
            Self::Turtle => "Turtle",
            Self::Bee => "Bee",
            Self::Mooshroom => "Mooshroom",
            Self::Slime => "Slime",
            Self::MagmaCube => "Magma Cube",
            Self::Hoglin => "Hoglin",
            Self::Zoglin => "Zoglin",
            Self::PiglinBrute => "Piglin Brute",
            Self::Vindicator => "Vindicator",
            Self::Pillager => "Pillager",
            Self::Evoker => "Evoker",
            Self::Ravager => "Ravager",
            Self::Guardian => "Guardian",
            Self::ElderGuardian => "Elder Guardian",
            Self::Phantom => "Phantom",
            Self::Wither => "Wither",
            Self::Warden => "Warden",
            Self::Breeze => "Breeze",
            Self::Creaking => "Creaking",
            Self::Shulker => "Shulker",
            Self::Strider => "Strider",
            Self::Allay => "Allay",
            Self::Axolotl => "Axolotl",
            Self::Camel => "Camel",
            Self::Sniffer => "Sniffer",
            Self::Armadillo => "Armadillo",
            Self::Ghast => "Ghast",
            Self::Vex => "Vex",
            Self::Silverfish => "Silverfish",
            Self::Endermite => "Endermite",
            Self::Squid => "Squid",
            Self::GlowSquid => "Glow Squid",
            Self::Dolphin => "Dolphin",
            Self::Cod => "Cod",
            Self::Salmon => "Salmon",
            Self::Pufferfish => "Pufferfish",
            Self::TropicalFish => "Tropical Fish",
            Self::Tadpole => "Tadpole",
            Self::Bat => "Bat",
            Self::Ocelot => "Ocelot",
            Self::Panda => "Panda",
            Self::PolarBear => "Polar Bear",
            Self::SkeletonHorse => "Skeleton Horse",
            Self::ZombieHorse => "Zombie Horse",
            Self::Illusioner => "Illusioner",
            Self::Giant => "Giant",
            Self::CamelHusk => "Camel Husk",
            Self::CopperGolem => "Copper Golem",
            Self::HappyGhast => "Happy Ghast",
            Self::Nautilus => "Nautilus",
            Self::ZombieNautilus => "Zombie Nautilus",
            Self::Parched => "Parched",
            Self::SulfurCube => "Sulfur Cube",
        }
    }

    /// Vanilla `Animal.removeWhenFarAway` is false; monsters despawn when far away.
    pub fn despawns_when_far(self) -> bool {
        self.is_hostile()
    }

    /// Vanilla natural `Attributes.ARMOR` base value for mobs with innate armor.
    pub const fn base_armor(self) -> f32 {
        match self {
            Self::Zombie
            | Self::ZombieVillager
            | Self::Husk
            | Self::Drowned
            | Self::ZombifiedPiglin => 2.0,
            Self::Wither => 4.0,
            _ => 0.0,
        }
    }
}

/// Vanilla `EquipmentSlot` values used by `set_equipment`.
pub const MAIN_HAND: u8 = 0;
pub const EQUIPMENT_SLOTS: usize = 6;

/// Potions brewed, drunk, or thrown by witches (`Witch.aiStep` / `Witch.performRangedAttack`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WitchPotion {
    WaterBreathing,
    FireResistance,
    Healing,
    Swiftness,
    Slowness,
    Poison,
    Weakness,
    Harming,
}

impl WitchPotion {
    /// Vanilla `minecraft:potion` registry short name.
    pub const fn potion_name(self) -> &'static str {
        match self {
            Self::WaterBreathing => "water_breathing",
            Self::FireResistance => "fire_resistance",
            Self::Healing => "healing",
            Self::Swiftness => "swiftness",
            Self::Slowness => "slowness",
            Self::Poison => "poison",
            Self::Weakness => "weakness",
            Self::Harming => "harming",
        }
    }

    /// Creates a drinkable (`"minecraft:potion"`) or splash (`"minecraft:splash_potion"`) stack.
    pub fn stack(self, item_name: &str) -> ferrite_item::ItemStack {
        let mut stack = ferrite_item::ItemStack::from_name(item_name)
            .unwrap_or_else(|| ferrite_item::ItemStack::with_count(0, 1));
        stack.components.insert(
            ferrite_item::component_ids::POTION_CONTENTS,
            ferrite_item::Component::PotionContents(ferrite_item::PotionContents {
                potion: Some(format!("minecraft:{}", self.potion_name())),
                ..Default::default()
            }),
        );
        stack
    }
}

/// Vanilla `CrossbowAttack.CrossbowState` for piglins wielding crossbows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CrossbowState {
    #[default]
    Uncharged,
    Charging,
    Charged,
    ReadyToAttack,
}

/// The damage that last hurt a mob, as far as the loot tables can tell: the damage type, the
/// entity responsible (`DamageSource.getEntity`, a projectile's owner) and the one that dealt it
/// (`getDirectEntity`, the projectile). Entity types are bare names (`skeleton`, `arrow`).
/// A mob hurt by an unrecorded source has no record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LastDamage {
    pub damage_type: &'static str,
    pub attacker: Option<&'static str>,
    pub direct: Option<&'static str>,
}

/// Living state of a mob; travels with the entity across region hand-offs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MobState {
    /// The last recorded damage source (see [`LastDamage`]); cleared by every landed hit.
    pub last_damage: Option<LastDamage>,
    pub kind: MobKind,
    pub health: f32,
    /// Ticks left before the mob can be hurt again.
    pub hurt_time: u16,
    /// Ticks since this mob died (`LivingEntity.deathTime`); zero while alive. The client plays
    /// the death animation for these ticks and the mob leaves the world at the countdown's end.
    pub death_time: u8,
    /// Ticks since a player was last close enough to keep the mob active.
    pub no_action_time: u32,
    /// Blocks fallen since leaving the ground (vanilla `fallDistance`).
    pub fall_distance: f32,
    /// Vanilla `removeWhenFarAway`; animals keep this false.
    pub despawns: bool,
    /// Vanilla `Mob.persistenceRequired`: set by picking up an item, taming or breeding; the mob
    /// never despawns and no longer counts towards the natural spawn caps.
    pub persistent: bool,
    /// `AbstractSchoolingFish.leader`: the fish this one follows. Not saved, like vanilla.
    pub school_leader: Option<uuid::Uuid>,
    /// Whether the death loot was already rolled and spawned.
    pub loot_dropped: bool,
    /// Vanilla `NoAI`: no goals, so the mob never walks, looks or attacks; gravity still applies.
    pub no_ai: bool,
    /// True while Ferrite set `no_ai` to hand vehicle steering to a rider (not `{NoAI:1b}`).
    pub ride_controlled: bool,
    /// Heart block linked to a spawned `Creaking`; breaking or sleeping that heart kills it.
    pub home_heart: Option<[i32; 3]>,
    /// Ticks the mob keeps burning (`Entity.remainingFireTicks`); it takes 1 damage a second.
    pub fire: u16,
    /// Ticks until the wander goal picks a new direction; zero picks now.
    pub wander_timer: u32,
    /// The ender dragon's landing-cycle phase; unused by other mobs.
    pub dragon_phase: crate::dragon::DragonPhase,
    /// Ticks spent in [`Self::dragon_phase`].
    pub dragon_phase_ticks: u32,
    /// Flaming phases the perched dragon has finished (`DragonSittingFlamingPhase.flameCount`).
    pub perch_flames: u8,
    /// Where a charging dragon is headed, fixed when the charge started
    /// (`DragonChargePlayerPhase.targetLocation`). Saved as `DragonChargeTarget` so a restart
    /// resumes the charge; a save without a target still aborts to the holding pattern, as
    /// vanilla does.
    pub dragon_charge_target: Option<ferrite_math::Vec3>,
    /// Ticks since the charge reached its target (`timeSinceCharge`); zero while still flying.
    pub dragon_charge_recovery: u32,
    /// The scanning dragon's yaw rate (`EnderDragon.yRotA`).
    pub dragon_yaw_rate: f32,
    /// The last [`crate::dragon::FLIGHT_HISTORY`] ticks of the dragon's height and yaw
    /// (`DragonFlightHistory`), used to place the head, neck and tail parts exactly as
    /// `EnderDragon.aiStep` does.
    pub dragon_flight: crate::dragon::DragonFlight,
    /// A sheep's wool colour, the `DyeColor` id (`Sheep.DATA_WOOL_ID`).
    pub wool_color: u8,
    /// Whether a sheep has been sheared and not yet eaten grass.
    pub sheared: bool,
    /// Whether an iron golem was built by a player (`IronGolem.DATA_FLAGS_ID` bit `0x01`).
    pub player_created: bool,
    /// Ticks left in a sheep's `EatBlockGoal`; zero when it is not eating.
    pub eat_timer: u8,
    /// Whether a zombie may break doors (`Zombie.canBreakDoors`).
    pub can_break_doors: bool,
    /// The door a zombie is chewing on, and for how many ticks (`BreakDoorGoal.breakTime`).
    pub door_pos: Option<[i32; 3]>,
    pub door_ticks: u16,
    /// Lower half of the hand-openable door this mob opened and may close behind itself
    /// (`MemoryModuleType.DOORS_TO_CLOSE` / `InteractWithDoor`).
    pub opened_door: Option<[i32; 3]>,
    /// The shaded spot a burning skeleton is running to (`FleeSunGoal.wantedX/Y/Z`).
    pub shade_pos: Option<[i32; 3]>,
    /// Whether a spider carries a skeleton jockey (`hasControllingPassenger`), which stops its
    /// leap. Set by the region that mounts the jockey.
    pub has_rider: bool,
    /// Whether a creeper is charged by lightning (`Creeper.DATA_IS_POWERED`).
    pub powered: bool,
    /// The creeper's synched swell direction: `1` while the fuse burns, `-1` otherwise.
    pub swell_dir: i8,
    /// Ticks an enderman has been stared at by `stare_target` (`aggroTime`); zero when calm.
    pub stare_time: u8,
    pub stare_target: Option<uuid::Uuid>,
    /// Whether anything ever stared at this enderman (`DATA_STARED_AT`).
    pub stared_at: bool,
    /// The block state an enderman carries (`DATA_CARRY_STATE`), synced at metadata index 16.
    pub carried: Option<u16>,
    /// The turtle's home beach (`Turtle.homePos`), saved as `home_pos`.
    pub home: Option<[i32; 3]>,
    /// The bell a zombie is walking through (`MoveThroughVillageGoal`); transient.
    pub village_target: Option<[i32; 3]>,
    /// Ticks until the next village scan; transient.
    pub village_timer: u16,
    /// A turtle carries a clutch and must return home to lay it (`Turtle.HAS_EGG`).
    pub has_egg: bool,
    /// A turtle is standing on its nest counting down (`Turtle.LAYING_EGG`).
    pub laying_egg: bool,
    /// Ticks spent laying; vanilla does not save this transient counter.
    pub lay_egg_counter: u16,
    /// The sand block a turtle has chosen for its nest.
    pub lay_egg_target: Option<[i32; 3]>,
    /// A turtle is walking home (`Turtle.goingHome`). The rare idle trip and the egg trip share
    /// this state; it is transient, like vanilla's goal flag.
    pub going_home: bool,
    /// Ticks spent within 16 blocks of home on this trip
    /// (`TurtleGoHomeGoal.closeToHomeTryTicks`, capped at 600).
    pub home_trip_ticks: u16,
    /// The water block a turtle is walking to (`TurtleGoToWaterGoal.blockPos`).
    pub water_target: Option<[i32; 3]>,
    /// Ticks spent trying to reach `water_target` (`MoveToBlockGoal.tryTicks`, max 1200).
    pub water_try_ticks: u16,
    /// A swimming turtle's far target (`Turtle.travelPos`); transient.
    pub travel_pos: Option<[i32; 3]>,
    /// Yaw the wander goal walks along, in degrees.
    pub wander_yaw: f32,
    /// Whether the wander goal wants to move during this interval.
    pub moving: bool,
    /// Player this mob is hunting, for hostile kinds (vanilla `Mob.target`).
    pub target: Option<uuid::Uuid>,
    /// The last player to damage this mob, used to credit the kill after its death tick.
    pub last_killer: Option<uuid::Uuid>,
    /// Ticks until the next melee attack (`Mob.attackStrengthTicker`-like cooldown).
    pub attack_cooldown: u16,
    /// Armadillo: ticks left of the `DANGER_DETECTED_RECENTLY` memory (80 after a scare).
    pub danger_ticks: u8,
    /// Armadillo: ticks since its `ArmadilloState` last changed (`inStateTicks`).
    pub state_ticks: u16,
    /// Armadillo: ticks until the next shed scute (`Armadillo.scuteTime`); 0 until first rolled.
    pub scute_time: i32,
    /// Spear charge/retreat state (vanilla `SpearUseGoal`).
    pub spear: crate::spear::SpearUse,
    /// Silverfish: ticks until a hurt one wakes the infested blocks around it (0 = idle).
    pub friend_timer: u8,
    /// Ticks of panic left after being hurt (vanilla `PanicGoal`).
    pub panic: u16,
    /// Where the panic flee goal runs from.
    pub panic_from: Option<Vec3>,
    /// Creeper swell counter (`Creeper.swell`).
    pub swell: u16,
    /// Held and worn item ids in vanilla `EquipmentSlot` order: main hand, off hand, feet,
    /// legs, chest, head. Zero means empty. Skeleton bows are the only default equipment.
    pub equipment: [u16; EQUIPMENT_SLOTS],
    /// Ticks until the skeleton's next arrow.
    pub bow_timer: u16,
    /// `RangedBowAttackGoal.attackTime`; counts down to zero, `-1` before the first draw.
    pub bow_attack_time: i16,
    /// `RangedBowAttackGoal.seeTime`: positive while the target is seen, negative while not.
    pub bow_see_time: i16,
    /// `RangedBowAttackGoal.strafingTime`; `-1` while the mob is walking toward the target.
    pub bow_strafe_time: i16,
    /// `RangedBowAttackGoal.strafingClockwise`.
    pub bow_strafe_clockwise: bool,
    /// `RangedBowAttackGoal.strafingBackwards`.
    pub bow_strafe_backwards: bool,
    /// `LivingEntity.getTicksUsingItem` while a bow is drawn; `-1` when no item is in use.
    pub bow_use_ticks: i16,
    /// `Mob.isAggressive` (`DATA_MOB_FLAGS_ID` bit `0x04`).
    pub aggressive: bool,
    /// `LivingEntity.lastHurt`: the largest hit taken during the current hurt cooldown.
    pub last_hurt: f32,
    /// Ticks until a chicken lays its next egg (`Chicken.eggTime`); zero for other kinds.
    pub egg_time: u32,
    /// Path waypoints as block positions (`PathNavigation.getPath`).
    pub path: [[i32; 3]; crate::path::MAX_PATH],
    pub path_len: u8,
    pub path_index: u8,
    /// Ticks until the path is recomputed.
    pub path_timer: u16,
    /// Vanilla `AgeableMob.age`: negative for a baby (counts up to 0), positive for the breeding
    /// cooldown (counts down).
    pub age: i32,
    /// Ticks left in love (`Animal.inLove`).
    pub love: u16,
    /// The player who fed the animal, for the breeding advancement.
    pub love_cause: Option<uuid::Uuid>,
    /// Index into [`crate::variant`]'s table for a cat or wolf; `None` until one is picked.
    pub variant: Option<u8>,
    /// Ticks spent next to the mate.
    pub breed_timer: u16,
    /// The player a tamed animal belongs to (`TamableAnimal.owner`).
    pub owner: Option<uuid::Uuid>,
    /// The player holding this animal on a lead, and that player's entity id for the client.
    pub leash: Option<(uuid::Uuid, i32)>,
    /// The llama this one trails in a caravan (`Llama.caravanHead`).
    pub caravan: Option<uuid::Uuid>,
    /// Ticks until the mob vanishes without loot (a wandering trader and its llamas); 0 for never.
    pub lifetime: u32,
    /// Whether a tamed animal was told to sit.
    pub sitting: bool,
    /// Whether a tamed animal is walking to its owner (`FollowOwnerGoal`).
    pub following: bool,
    /// Ticks a wild wolf stays angry at its target (`NeutralMob` anger time).
    pub anger: u16,
    /// A tame horse wears a saddle and can be steered.
    pub saddled: bool,
    /// Item id of the horse armour it wears (0 for none).
    pub armor: u16,
    /// A donkey or mule carries a chest (`AbstractChestedHorse.hasChest`).
    pub chest: bool,
    /// Armour points of the worn horse armour (`Attributes.ARMOR`).
    pub armor_points: f32,
    /// Inherited `movement_speed` and `jump_strength` of an equine (0 when not rolled).
    pub speed: f32,
    pub jump: f32,
    /// How much a wild horse has come to accept riders (`AbstractHorse.temper`).
    pub temper: i32,
    /// Whether a creeper was ignited by flint and steel (`Creeper.DATA_IS_IGNITED`).
    pub ignited: bool,
    /// Swell ticks before a creeper explodes (`Creeper.maxSwell`, NBT `Fuse`).
    pub fuse: u16,
    /// Base explosion radius of a creeper (`Creeper.explosionRadius`, NBT `ExplosionRadius`).
    pub explosion_radius: u8,
    /// Ticks a zombie has spent submerged in water (`Zombie.inWaterTime`).
    pub in_water_time: u16,
    /// Whether a chicken spawned as a baby-zombie jockey (`Chicken.isChickenJockey`).
    pub is_chicken_jockey: bool,
    /// Whether a bee has already stung a target (`Bee.FLAG_HAS_STUNG`).
    pub has_stung: bool,
    /// Ticks elapsed since a bee stung (`Bee.timeSinceSting`).
    pub sting_ticks: u16,
    /// Whether a bee carries nectar (`Bee.FLAG_HAS_NECTAR` / `HasNectar`).
    pub has_nectar: bool,
    /// The hive block a bee calls home (`Bee.hivePos`, saved as `hive_pos`).
    pub hive_pos: Option<[i32; 3]>,
    /// The flower block a bee last pollinated (`Bee.savedFlowerPos`, saved as `flower_pos`).
    pub flower_pos: Option<[i32; 3]>,
    /// Crops grown since the last nectar drop-off (`Bee.numCropsGrownSincePollination`, max 10).
    pub crops_grown: u8,
    /// Ticks since the bee last pollinated (`Bee.ticksSincePollination`).
    pub ticks_since_pollination: u16,
    /// Ticks a bee must stay out of hives (`Bee.stayOutOfHiveCountdown`, saved as
    /// `CannotEnterHiveTicks`).
    pub stay_out_of_hive: u16,
    /// Ticks a bee has searched for nectar (`Bee.ticksWithoutNectarSinceExitingHive`).
    pub ticks_without_nectar: u16,
    /// Per-kind cooldown for special goals (goat ram, rabbit hop delay, fox pounce, frog tongue).
    pub special_cooldown: u16,
    /// Active phase tick counter for multi-tick special goals (goat ram, fox crouch, frog tongue).
    pub special_timer: u16,
    /// Evoker next-cast countdowns, indexed summon / fangs / wololo (`nextAttackTickCount`).
    pub spell_next: [u16; 3],
    /// Evoker cast warm-up left before the spell fires (`SpellcasterUseSpellGoal.attackWarmupDelay`).
    pub spell_warmup: u16,
    /// Ticks the caster stands still (`spellCastingTickCount`).
    pub spell_hold: u16,
    /// Spell being cast (`IllagerSpell` id: 0 none, 1 summon vex, 2 fangs).
    pub spell_kind: u8,
    /// The cat goal in progress (`CatRelaxOnOwnerGoal`, `CatLieOnBlockGoal`, `CatSitOnBlockGoal`).
    pub cat_goal: crate::cat::Goal,
    /// The block a cat is walking to or resting on.
    pub cat_block: Option<[i32; 3]>,
    /// Ticks until a cat looks for a block to rest on again.
    pub cat_delay: u16,
    /// Ticks a cat may keep resting on its block.
    pub cat_stay: u16,
    /// Ticks the owner has slept while the cat relaxes beside them.
    pub cat_sleep: u16,
    /// Cat `IS_LYING` flag.
    pub cat_lying: bool,
    /// Cat `RELAX_STATE_ONE` flag.
    pub cat_relax: bool,
    /// The cat's sitting pose came from a cat goal, not from a player's order.
    pub cat_posing: bool,
    /// Phantom circle parameters (`PhantomCircleAroundAnchorGoal`): distance, height, clockwise
    /// sign and angle. A zero distance means the circle has not started.
    pub circle: [f32; 4],
    /// The point a phantom is flying to (`Phantom.moveTargetPoint`).
    pub move_point: Option<Vec3>,
    /// Ticks until the mob may jump again (`LivingEntity.noJumpDelay`, 10 after a jump).
    pub jump_delay: u8,
    /// Nearest village point of interest found by the iron golem's last block scan.
    pub poi_cache: Option<Vec3>,
    /// Ticks until the golem scans for village points of interest again.
    pub poi_scan: u16,
    /// Angle (radians) the current flee path is turned away from the straight line, rolled once
    /// per path like `DefaultRandomPos.getPosAway` and kept until the threat is gone.
    pub flee_jitter: f32,
    /// Ticks the current flee path has run; a new path is picked after [`FLEE_REPATH`].
    pub flee_ticks: u16,
    /// Destination of the current flee path (`DefaultRandomPos.getPosAway` result).
    pub flee_target: Option<Vec3>,
    /// Air supply of a dolphin (`Entity.airSupply`, 4800 when full).
    pub air: i32,
    /// Dolphin moistness (`Dolphin.MOISTNESS`, 2400 when wet).
    pub moisture: i32,
    /// Cells of the points of interest a raider already walked through
    /// (`MoveThroughVillageGoal.visited`, at most 15, oldest dropped first).
    pub raid_visited: [u32; 15],
    /// How many entries of [`Self::raid_visited`] are used.
    pub raid_visited_len: u8,
    /// Cooldown between long jumps (goat and frog `LONG_JUMP_COOLING_DOWN`).
    pub long_jump_cooldown: u16,
    /// Target position locked by a goat's ram preparation/charge.
    pub ram_target: Option<Vec3>,
    /// Multi-phase state byte for special goals (0 = idle; goat 1=prepare/2=charge; fox 1=crouch/2=pounce; frog 1=tongue/2=catch).
    pub ram_phase: u8,
    /// Blaze charged/on-fire synched flag (`Blaze.DATA_FLAGS_ID` bit `0x01`).
    pub charged: bool,
    /// Blaze volley step (`0` idle, `1` charging 60 ticks, `2..=4` firing 3 fireballs).
    pub attack_step: u8,
    /// Consecutive ticks a blaze lacked line of sight to its target (`BlazeAttackGoal.lastSeen`).
    pub blaze_last_seen: u16,
    /// Blaze vertical hover offset above the player (`Blaze.allowedHeightOffset`).
    pub height_offset: f32,
    /// Ticks until a blaze rolls a new [`Self::height_offset`].
    pub height_offset_timer: u16,
    /// Witch item-drinking synched flag (`Witch.DATA_USING_ITEM`).
    pub using_item: bool,
    /// Witch raid-victory celebration flag (`Raider.IS_CELEBRATING`, metadata index 16).
    pub celebrating: bool,
    /// This raider leads a raid wave; killing it gives the player Bad Omen. Transient, like a
    /// patrol leader's banner.
    pub raid_captain: bool,
    /// The centre of the raid this raider belongs to (`PathfindToRaidGoal`). Transient.
    pub raid_home: Option<[i32; 3]>,
    /// The village point a raider is walking to (`RaiderMoveThroughVillageGoal.poiPos`). Transient.
    pub raid_poi: Option<[i32; 3]>,
    /// A fed dolphin heads for the treasure at this block (`Dolphin.treasurePos`). Transient.
    pub treasure_pos: Option<[i32; 3]>,
    /// The air position a parrot is flying to (`ParrotWanderGoal`, `FollowMobGoal`). Transient.
    pub fly_target: Option<[i32; 3]>,
    /// UUID of the banner captain this pillager follows while it has no target. Vanilla keeps
    /// the patrol leader's identity out of the save (`PatrollingMonster` runtime goal state).
    pub patrol_leader: Option<uuid::Uuid>,
    /// Remaining ticks while a witch finishes drinking its held potion.
    pub drink_timer: u16,
    /// Potion currently being drunk by a witch (applied on completion without faking inventory).
    pub drink_potion: Option<WitchPotion>,
    /// Consecutive ticks a witch has had line of sight (`RangedAttackGoal.seeTime`).
    pub see_time: u16,
    /// Whether the witch last suffered fire damage (`Witch.aiStep` fire-resistance check).
    pub last_damage_fire: bool,
    /// Piglin crossbow state (`CrossbowAttack.CrossbowState`).
    pub crossbow_state: CrossbowState,
    /// Piglin charging synched flag (`Piglin.DATA_IS_CHARGING_CROSSBOW`, metadata index 18).
    pub charging_crossbow: bool,
    /// Remaining ticks a piglin admires a held gold ingot (`MemoryModuleType.ADMIRING_ITEM`).
    pub admiring: u16,
    /// Goat screaming variant (`Goat.DATA_IS_SCREAMING_GOAT`).
    pub screaming: bool,
    /// Whether a goat still carries each horn (`Goat.DATA_HAS_LEFT_HORN` /
    /// `DATA_HAS_RIGHT_HORN`). Both default to true; a unihorn spawn clears one.
    pub has_left_horn: bool,
    pub has_right_horn: bool,
    /// Fox trusted players (`Fox.DATA_TRUSTED_ID_0`/`_1`), at most two.
    pub trusted: [Option<uuid::Uuid>; 2],
    /// Fox crouching synched flag; [`Self::sitting`] carries the sitting bit.
    pub fox_crouching: bool,
    /// Fox sleeping synched flag (`Fox.FLAG_SLEEPING`).
    pub fox_sleeping: bool,
    /// Piglin dancing (`Piglin.DATA_IS_DANCING`), set by the unmodelled hunt celebration.
    pub dancing: bool,
    /// Selected 26.3 sound-variant registry id; `None` keeps the kind's vanilla default.
    pub sound_variant: Option<u8>,
    /// Cube size for `Slime` and `MagmaCube` (`AbstractCubeMob.ID_SIZE`, clamped `1..=127`).
    pub cube_size: u8,
    /// Ticks spent by a piglin outside a `piglin_safe` dimension (`AbstractPiglin.timeInOverworld`).
    pub time_in_overworld: u16,
    /// Whether this piglin is immune to Overworld zombification (`AbstractPiglin.DATA_IMMUNE_TO_ZOMBIFICATION`).
    pub immune_to_zombification: bool,
}

impl MobState {
    /// A full-health mob of `kind`.
    pub fn new(kind: MobKind) -> Self {
        Self {
            kind,
            health: kind.max_health(),
            hurt_time: 0,
            death_time: 0,
            no_action_time: 0,
            fall_distance: 0.0,
            despawns: kind.despawns_when_far(),
            persistent: false,
            school_leader: None,
            loot_dropped: false,
            no_ai: false,
            ride_controlled: false,
            home_heart: None,
            fire: 0,
            wander_timer: 0,
            dragon_phase: crate::dragon::DragonPhase::Holding,
            dragon_phase_ticks: 0,
            perch_flames: 0,
            dragon_charge_target: None,
            dragon_charge_recovery: 0,
            dragon_yaw_rate: 0.0,
            dragon_flight: crate::dragon::DragonFlight::default(),
            wool_color: 0,
            sheared: false,
            player_created: false,
            eat_timer: 0,
            can_break_doors: false,
            door_pos: None,
            door_ticks: 0,
            opened_door: None,
            shade_pos: None,
            has_rider: false,
            powered: false,
            swell_dir: -1,
            ignited: false,
            fuse: crate::creeper::DEFAULT_FUSE,
            explosion_radius: crate::creeper::DEFAULT_EXPLOSION_RADIUS,
            in_water_time: 0,
            is_chicken_jockey: false,
            has_stung: false,
            sting_ticks: 0,
            has_nectar: false,
            hive_pos: None,
            flower_pos: None,
            crops_grown: 0,
            ticks_since_pollination: 0,
            stay_out_of_hive: 0,
            ticks_without_nectar: 0,
            special_cooldown: 0,
            special_timer: 0,
            scute_time: 0,
            danger_ticks: 0,
            state_ticks: 0,
            spell_next: [0; 3],
            spell_warmup: 0,
            spell_hold: 0,
            spell_kind: 0,
            cat_goal: crate::cat::Goal::None,
            cat_block: None,
            cat_delay: 0,
            cat_stay: 0,
            cat_sleep: 0,
            cat_lying: false,
            cat_relax: false,
            cat_posing: false,
            circle: [0.0; 4],
            move_point: None,
            jump_delay: 0,
            poi_cache: None,
            poi_scan: 0,
            flee_jitter: 0.0,
            flee_ticks: 0,
            flee_target: None,
            air: 4800,
            moisture: 2400,
            raid_visited: [0; 15],
            raid_visited_len: 0,
            long_jump_cooldown: 0,
            ram_target: None,
            ram_phase: 0,
            stare_time: 0,
            stare_target: None,
            stared_at: false,
            carried: None,
            home: None,
            village_target: None,
            village_timer: 0,
            has_egg: false,
            laying_egg: false,
            lay_egg_counter: 0,
            lay_egg_target: None,
            going_home: false,
            home_trip_ticks: 0,
            water_target: None,
            water_try_ticks: 0,
            travel_pos: None,
            wander_yaw: 0.0,
            moving: false,
            target: None,
            last_killer: None,
            last_damage: None,
            attack_cooldown: 0,
            spear: crate::spear::SpearUse::default(),
            friend_timer: 0,
            panic: 0,
            panic_from: None,
            swell: 0,
            cube_size: 1,
            equipment: if kind.is_bow_skeleton() {
                let mut equipment = [0; EQUIPMENT_SLOTS];
                equipment[MAIN_HAND as usize] = ferrite_item::item_id("minecraft:bow").unwrap_or(0);
                equipment
            } else if kind == MobKind::WitherSkeleton {
                let mut equipment = [0; EQUIPMENT_SLOTS];
                equipment[MAIN_HAND as usize] =
                    ferrite_item::item_id("minecraft:stone_sword").unwrap_or(0);
                equipment
            } else if matches!(kind, MobKind::Piglin | MobKind::ZombifiedPiglin) {
                let mut equipment = [0; EQUIPMENT_SLOTS];
                equipment[MAIN_HAND as usize] =
                    ferrite_item::item_id("minecraft:golden_sword").unwrap_or(0);
                equipment
            } else {
                [0; EQUIPMENT_SLOTS]
            },
            bow_timer: 0,
            bow_attack_time: -1,
            bow_see_time: 0,
            bow_strafe_time: -1,
            bow_strafe_clockwise: false,
            bow_strafe_backwards: false,
            bow_use_ticks: -1,
            aggressive: false,
            last_hurt: 0.0,
            egg_time: 0,
            path: [[0; 3]; crate::path::MAX_PATH],
            path_len: 0,
            path_index: 0,
            path_timer: 0,
            age: 0,
            love: 0,
            love_cause: None,
            variant: None,
            breed_timer: 0,
            owner: None,
            sitting: false,
            following: false,
            anger: 0,
            saddled: false,
            armor: 0,
            chest: false,
            leash: None,
            caravan: None,
            lifetime: 0,
            armor_points: kind.base_armor(),
            speed: 0.0,
            jump: 0.0,
            temper: 0,
            charged: false,
            attack_step: 0,
            blaze_last_seen: 0,
            height_offset: 0.5,
            height_offset_timer: 0,
            using_item: false,
            celebrating: false,
            raid_captain: false,
            raid_home: None,
            raid_poi: None,
            treasure_pos: None,
            fly_target: None,
            patrol_leader: None,
            drink_timer: 0,
            drink_potion: None,
            see_time: 0,
            last_damage_fire: false,
            crossbow_state: CrossbowState::Uncharged,
            charging_crossbow: false,
            admiring: 0,
            screaming: false,
            has_left_horn: true,
            has_right_horn: true,
            trusted: [None; 2],
            fox_crouching: false,
            fox_sleeping: false,
            dancing: false,
            sound_variant: None,
            time_in_overworld: 0,
            immune_to_zombification: false,
        }
    }

    pub fn is_dead(&self) -> bool {
        self.health <= 0.0
    }
}

/// The outcome of one hit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hurt {
    /// The hit landed and the mob survived with this much health left.
    Survived { health: f32 },
    /// The hurt cooldown swallowed the hit.
    Immune,
    /// The hit was lethal; the mob's death animation has started and it is removed after
    /// [`DEATH_TICKS`] ticks.
    Died,
}

/// `Mob.getEquipmentForSlot(slot, tier)` (26.3 jar): leather, copper, golden, chainmail, iron,
/// diamond for tiers 0..=5; any other tier gives nothing. `slot` is 0 head, 1 chest, 2 legs, 3 feet.
fn default_armor_item(slot: usize, tier: i32) -> Option<&'static str> {
    const ARMOR: [[&str; 6]; 4] = [
        [
            "minecraft:leather_helmet",
            "minecraft:copper_helmet",
            "minecraft:golden_helmet",
            "minecraft:chainmail_helmet",
            "minecraft:iron_helmet",
            "minecraft:diamond_helmet",
        ],
        [
            "minecraft:leather_chestplate",
            "minecraft:copper_chestplate",
            "minecraft:golden_chestplate",
            "minecraft:chainmail_chestplate",
            "minecraft:iron_chestplate",
            "minecraft:diamond_chestplate",
        ],
        [
            "minecraft:leather_leggings",
            "minecraft:copper_leggings",
            "minecraft:golden_leggings",
            "minecraft:chainmail_leggings",
            "minecraft:iron_leggings",
            "minecraft:diamond_leggings",
        ],
        [
            "minecraft:leather_boots",
            "minecraft:copper_boots",
            "minecraft:golden_boots",
            "minecraft:chainmail_boots",
            "minecraft:iron_boots",
            "minecraft:diamond_boots",
        ],
    ];
    ARMOR.get(slot)?.get(usize::try_from(tier).ok()?).copied()
}

/// `Mob.populateDefaultEquipmentSlots` armor roll, applied to the zombie family that inherits it
/// (`Zombie`, `Husk`, `ZombieVillager`). With probability `0.15 * special_multiplier` it picks a
/// tier (`nextInt(3)` plus three 0.1087 chances of +1) and fills head, chest, legs, feet in that
/// order, stopping after the first piece with probability 0.1 on Hard and 0.25 otherwise.
/// `special_multiplier` is `DifficultyInstance.getSpecialMultiplier` at the spawn position.
/// Armor enchantments (`populateDefaultEquipmentEnchantments`) and drop chances are not modelled.
pub fn apply_default_armor(
    data: &mut EntityData,
    rng: &mut Rng,
    hard: bool,
    special_multiplier: f32,
) {
    if !data.mob.as_ref().is_some_and(|m| {
        matches!(
            m.kind,
            MobKind::Zombie | MobKind::Husk | MobKind::ZombieVillager
        )
    }) {
        return;
    }
    if rng.next_f32() >= 0.15 * special_multiplier {
        return;
    }
    let mut tier = rng.next_int(3);
    for _ in 0..3 {
        if rng.next_f32() < 0.1087 {
            tier += 1;
        }
    }
    let stop_chance = if hard { 0.1 } else { 0.25 };
    let slots = [
        crate::EquipmentSlot::Head,
        crate::EquipmentSlot::Chest,
        crate::EquipmentSlot::Legs,
        crate::EquipmentSlot::Feet,
    ];
    for (index, slot) in slots.into_iter().enumerate() {
        if index > 0 && rng.next_f32() < stop_chance {
            break;
        }
        if let Some(name) = default_armor_item(index, tier)
            && let Some(stack) = ferrite_item::ItemStack::from_name(name)
        {
            set_equipment_stack_on_data(data, slot, Some(stack));
        }
    }
    data.equipment.clear_dirty();
}

/// A new mob at `pos` with a random yaw, like vanilla's `Mob.finalizeSpawn`-created entity.
pub fn new_mob(kind: MobKind, pos: Vec3, rng: &mut Rng) -> EntityRecord {
    new_mob_with_difficulty(kind, pos, rng, true)
}

/// A new mob at `pos` using `hard` to gate Hard-only `Zombie.finalizeSpawn` door-breaking rolls.
pub fn new_mob_with_difficulty(
    kind: MobKind,
    pos: Vec3,
    rng: &mut Rng,
    hard: bool,
) -> EntityRecord {
    let props = kind.props();
    let mut data = EntityData::new(
        allocate_id(),
        random_uuid(),
        kind.entity_type(),
        f64::from(props.width),
        f64::from(props.height),
    );
    data.yaw = rng.next_f32() * 360.0;
    data.mob = Some(MobState::new(kind));
    data.metadata.define_mob(kind);
    if kind == MobKind::Turtle
        && let Some(mob) = data.mob.as_mut()
    {
        // `Turtle.finalizeSpawn`: the spawn block is the home position.
        mob.home = Some([
            pos.x.floor() as i32,
            pos.y.floor() as i32,
            pos.z.floor() as i32,
        ]);
    }
    if kind == MobKind::Panda {
        // `Panda.finalizeSpawn`: both genes are drawn from `Gene.getRandom`.
        let main = crate::panda::random_gene(rng);
        let hidden = crate::panda::random_gene(rng);
        data.metadata.set(
            crate::metadata::panda::MAIN_GENE,
            ferrite_protocol::packets::play::MetaValue::Byte(main),
        );
        data.metadata.set(
            crate::metadata::panda::HIDDEN_GENE,
            ferrite_protocol::packets::play::MetaValue::Byte(hidden),
        );
    }
    if kind == MobKind::Chicken
        && let Some(mob) = data.mob.as_mut()
    {
        mob.egg_time = CHICKEN_EGG_MIN + rng.next_int(CHICKEN_EGG_SPAN) as u32;
    }
    if hard
        && matches!(
            kind,
            MobKind::Zombie | MobKind::Husk | MobKind::Drowned | MobKind::ZombieVillager
        )
        && let Some(mob) = data.mob.as_mut()
    {
        mob.can_break_doors = rng.next_int(100) < crate::sun::CAN_BREAK_DOORS_CHANCE;
    }
    if kind == MobKind::ZombieVillager {
        data.villager = Some(crate::villager::VillagerState::new(
            crate::villager::VillagerType::Plains,
            [pos.x, pos.y, pos.z],
        ));
    }
    if kind == MobKind::Sheep
        && let Some(mob) = data.mob.as_mut()
    {
        // `Sheep.finalizeSpawn` rolls the colour.
        mob.wool_color = crate::sheep::random_color(rng);
    }
    if kind == MobKind::Goat
        && let Some(mob) = data.mob.as_mut()
    {
        // `Goat.finalizeSpawn`: 2% screamers; a further 10% of adults spawn with one horn.
        mob.screaming = rng.next_f32() < crate::goat::SCREAMING_CHANCE;
        if rng.next_f32() < crate::goat::UNIHORN_CHANCE {
            if rng.next_int(2) == 0 {
                mob.has_left_horn = false;
            } else {
                mob.has_right_horn = false;
            }
        }
        // `GoatAi.initMemories`: screaming goats ram far more often.
        mob.special_cooldown = crate::goat::ram_cooldown(mob.screaming, rng);
        mob.long_jump_cooldown = 600 + rng.next_int(600) as u16;
    }
    if kind == MobKind::ElderGuardian
        && let Some(mob) = data.mob.as_mut()
    {
        // `(tickCount + id) % 1200 == 0`: each elder has its own phase in the curse cycle.
        mob.special_cooldown = rng.next_int(1200) as u16;
    }
    if kind == MobKind::Shulker
        && let Some(mob) = data.mob.as_mut()
    {
        // `ShulkerAttackGoal.start` arms a 20 tick delay before the first shot.
        mob.special_cooldown = 20;
    }
    if matches!(kind, MobKind::Slime | MobKind::MagmaCube)
        && let Some(mob) = data.mob.as_mut()
    {
        // `Slime.finalizeSpawn`: natural sizes 1, 2, or 4 (`1 << nextInt(3)`).
        let size = 1u8 << (rng.next_int(3) as u8);
        set_cube_size_state(mob, size);
    }
    if kind == MobKind::Frog
        && let Some(mob) = data.mob.as_mut()
    {
        mob.long_jump_cooldown = 100 + rng.next_int(40) as u16;
    }
    if kind.is_equine() {
        // `AbstractHorse.randomizeAttributes`: speed 0.1125 to 0.3375, jump 0.4 to 1.0 and 15 to
        // 30 health, each from several rolls so the middle is likelier.
        if let Some(mob) = data.mob.as_mut() {
            mob.speed =
                (0.45 + rng.next_f32() * 0.3 + rng.next_f32() * 0.3 + rng.next_f32() * 0.3) * 0.25;
            mob.jump = 0.4 + rng.next_f32() * 0.2 + rng.next_f32() * 0.2 + rng.next_f32() * 0.2;
            mob.health = 15.0 + rng.next_int(8) as f32 + rng.next_int(9) as f32;
        }
        if kind.is_llama() {
            // `Llama.finalizeSpawn`: mostly strength 1 to 3, with a 4% chance of 1 to 5, and one
            // of four coats.
            data.metadata.set(
                crate::horse::STRENGTH_INDEX,
                ferrite_protocol::packets::play::MetaValue::Int(crate::horse::random_strength(rng)),
            );
            data.metadata.set(
                crate::horse::LLAMA_VARIANT_INDEX,
                ferrite_protocol::packets::play::MetaValue::Int(rng.next_int(4)),
            );
        }
        if kind == MobKind::Horse {
            // A random coat (7 colours) with a random marking (5 of them), like
            // `Horse.finalizeSpawn`.
            let coat = rng.next_int(7) | (rng.next_int(5) << 8);
            data.metadata.set(
                crate::horse::VARIANT_INDEX,
                ferrite_protocol::packets::play::MetaValue::Int(coat),
            );
        }
    }
    if kind == MobKind::Villager {
        let state = crate::villager::VillagerState::new(
            crate::villager::VillagerType::Plains,
            [pos.x, pos.y, pos.z],
        );
        data.villager = Some(state);
        data.piglin_inventory = Some(crate::piglin::PiglinInventory::new());
    }
    if kind == MobKind::WanderingTrader {
        let mut state = crate::villager::VillagerState::new(
            crate::villager::VillagerType::Plains,
            [pos.x, pos.y, pos.z],
        );
        state.offers = crate::villager::trader_offers(data.uuid);
        data.villager = Some(state);
    }
    if kind == MobKind::Piglin {
        data.piglin_inventory = Some(crate::piglin::PiglinInventory::new());
        let is_baby = rng.next_f32() < 0.2;
        if is_baby {
            if let Some(mob) = data.mob.as_mut() {
                mob.age = PIGLIN_BABY_AGE;
                mob.equipment[MAIN_HAND as usize] = 0;
            }
        } else {
            // `Piglin.finalizeSpawn`: 50% crossbow, else 10% golden_spear / 90% golden_sword,
            // plus 10% chance per golden armor slot.
            let weapon = if rng.next_f32() < 0.5 {
                "minecraft:crossbow"
            } else if rng.next_int(10) == 0 {
                "minecraft:golden_spear"
            } else {
                "minecraft:golden_sword"
            };
            if let Some(stack) = ferrite_item::ItemStack::from_name(weapon) {
                set_equipment_stack_on_data(&mut data, crate::EquipmentSlot::MainHand, Some(stack));
            }
            for (slot, item) in [
                (crate::EquipmentSlot::Head, "minecraft:golden_helmet"),
                (crate::EquipmentSlot::Chest, "minecraft:golden_chestplate"),
                (crate::EquipmentSlot::Legs, "minecraft:golden_leggings"),
                (crate::EquipmentSlot::Feet, "minecraft:golden_boots"),
            ] {
                if rng.next_f32() < 0.1
                    && let Some(stack) = ferrite_item::ItemStack::from_name(item)
                {
                    set_equipment_stack_on_data(&mut data, slot, Some(stack));
                }
            }
            data.equipment.clear_dirty();
        }
    }
    if matches!(
        kind,
        MobKind::Zombie | MobKind::Husk | MobKind::ZombieVillager
    ) {
        // `Zombie.populateDefaultEquipmentSlots` (26.3 jar; `Husk` and `ZombieVillager` inherit
        // it, `Drowned` and `ZombifiedPiglin` override it): a main-hand weapon with probability
        // 0.05 on Hard and 0.01 otherwise; `nextInt(6)` picks an iron sword (0), an iron spear
        // (1) or an iron shovel (2..=5).
        let chance = if hard { 0.05 } else { 0.01 };
        if rng.next_f32() < chance {
            let weapon = match rng.next_int(6) {
                0 => "minecraft:iron_sword",
                1 => "minecraft:iron_spear",
                _ => "minecraft:iron_shovel",
            };
            if let Some(stack) = ferrite_item::ItemStack::from_name(weapon) {
                set_equipment_stack_on_data(&mut data, crate::EquipmentSlot::MainHand, Some(stack));
            }
            data.equipment.clear_dirty();
        }
    }
    // `Cow`/`Chicken`/`Pig`/`Wolf`/`Cat.finalizeSpawn` pick a random sound variant.
    if crate::variant::sound_names(kind).is_some()
        && let Some(mob) = data.mob.as_mut()
    {
        mob.sound_variant = Some(crate::variant::random_sound_index(kind, rng));
    }
    sync_state_metadata(&mut data);
    data.metadata.clear_dirty();
    let mut flags = Flags::default();
    if kind == MobKind::EnderDragon {
        // Vanilla `EnderDragon.<init>`: `this.noPhysics = true`.
        flags.set(Flags::NO_PHYSICS, true);
    }
    EntityRecord {
        pos,
        vel: Vec3::ZERO,
        flags,
        data,
    }
}

/// Living state of an entity, if it is a mob.
pub fn state(store: &EntityStore, key: EntityKey) -> Option<&MobState> {
    store.data(key)?.mob.as_ref()
}

/// Mutable living state of an entity, if it is a mob.
pub fn state_mut(store: &mut EntityStore, key: EntityKey) -> Option<&mut MobState> {
    store.data_mut(key)?.mob.as_mut()
}

/// Sets one of the six equipment slots (`0..6`: main hand, off hand, feet, legs, chest, head)
/// on any living mob. Returns `false` if `key` is not a mob or `slot >= EQUIPMENT_SLOTS`.
pub fn set_equipment(store: &mut EntityStore, key: EntityKey, slot: usize, item_id: u16) -> bool {
    if slot >= EQUIPMENT_SLOTS {
        return false;
    }
    let Some(eq_slot) = crate::EquipmentSlot::from_index(slot as u8) else {
        return false;
    };
    let stack = (item_id != 0).then(|| ferrite_item::ItemStack::with_count(item_id, 1));
    set_equipment_stack(store, key, eq_slot, stack)
}

/// Vanilla `Zombie.DATA_BABY_ID`, `DATA_SPECIAL_TYPE_ID`, `DATA_DROWNED_CONVERSION_ID`.
pub const ZOMBIE_BABY_INDEX: u8 = 16;
pub const ZOMBIE_SPECIAL_TYPE_INDEX: u8 = 17;
pub const ZOMBIE_DROWNED_CONVERSION_INDEX: u8 = 18;
/// Vanilla `ZombieVillager.DATA_CONVERTING_ID` & `DATA_VILLAGER_DATA`.
pub const ZOMBIE_VILLAGER_CONVERTING_INDEX: u8 = 19;
pub const ZOMBIE_VILLAGER_DATA_INDEX: u8 = 20;
/// Vanilla `Skeleton.DATA_STRAY_CONVERSION_ID`.
pub const SKELETON_STRAY_CONVERSION_INDEX: u8 = 16;

/// Defines `Zombie` synched data values and writes the current state.
pub fn define_zombie_metadata(metadata: &mut crate::Metadata, state: &MobState) {
    use ferrite_protocol::packets::play::MetaValue;
    metadata.define(ZOMBIE_BABY_INDEX, MetaValue::Boolean(false));
    metadata.define(ZOMBIE_SPECIAL_TYPE_INDEX, MetaValue::Int(0));
    metadata.define(ZOMBIE_DROWNED_CONVERSION_INDEX, MetaValue::Boolean(false));
    sync_zombie_metadata(metadata, state);
}

/// Syncs `Zombie` baby and drowned-conversion flags from `MobState`.
pub fn sync_zombie_metadata(metadata: &mut crate::Metadata, state: &MobState) {
    use ferrite_protocol::packets::play::MetaValue;
    metadata.set(ZOMBIE_BABY_INDEX, MetaValue::Boolean(state.age < 0));
    metadata.set(
        ZOMBIE_DROWNED_CONVERSION_INDEX,
        MetaValue::Boolean(state.in_water_time >= crate::ai::DROWNED_CONVERSION_TICKS),
    );
}

/// Syncs `MobState`-backed per-type metadata into `data.metadata` before tracker emission.
pub fn sync_state_metadata(data: &mut EntityData) {
    use ferrite_protocol::packets::play::MetaValue;
    data.metadata.set_custom_name(data.custom_name.as_deref());
    let Some(state) = data.mob else {
        // Every projectile carries `ArrowState`, but only arrows and tridents have the flag byte:
        // on thrown items index 8 is the item stack, and a byte there disconnects the client.
        if let Some(arrow) = data.arrow
            && matches!(
                crate::arrow::kind_of(data),
                Some(
                    crate::arrow::Kind::Arrow
                        | crate::arrow::Kind::SpectralArrow
                        | crate::arrow::Kind::Trident
                )
            )
        {
            data.metadata.set(
                crate::metadata::arrow::FLAGS,
                MetaValue::Byte(if arrow.critical {
                    crate::metadata::arrow::FLAG_CRITICAL
                } else {
                    0
                }),
            );
        }
        return;
    };
    data.metadata.set(
        crate::metadata::living::HEALTH,
        MetaValue::Float(state.health),
    );
    data.metadata.set(
        crate::metadata::mob::MOB_FLAGS,
        MetaValue::Byte(
            (if state.no_ai {
                crate::metadata::mob::FLAG_NO_AI
            } else {
                0
            } | if state.aggressive {
                crate::metadata::mob::FLAG_AGGRESSIVE
            } else {
                0
            }) as i8,
        ),
    );
    if state.kind.is_bow_skeleton() {
        // `LivingEntity.DATA_LIVING_ENTITY_FLAGS` bit `0x01`: a drawn bow is an item in use, which
        // is what raises the client's bow-and-arrow arm pose.
        data.metadata.set(
            crate::metadata::living::LIVING_FLAGS,
            MetaValue::Byte(i8::from(state.bow_use_ticks >= 0)),
        );
    }
    if state.kind.is_ageable() {
        data.metadata
            .set(crate::breed::BABY_INDEX, MetaValue::Boolean(state.age < 0));
    }
    match state.kind {
        MobKind::ZombieVillager => {
            sync_zombie_metadata(&mut data.metadata, &state);
            data.metadata.set(
                ZOMBIE_VILLAGER_CONVERTING_INDEX,
                MetaValue::Boolean(state.special_timer > 0),
            );
            if let Some(villager) = data.villager.as_ref() {
                data.metadata.set(
                    ZOMBIE_VILLAGER_DATA_INDEX,
                    MetaValue::VillagerData {
                        kind: villager.villager_type.id(),
                        profession: villager.profession.id(),
                        level: i32::from(villager.level),
                    },
                );
            }
        }
        k if k.is_zombie_like() => sync_zombie_metadata(&mut data.metadata, &state),
        MobKind::EnderDragon => {
            crate::dragon::sync_metadata(&mut data.metadata, state.dragon_phase)
        }
        MobKind::Sheep => crate::sheep::write_metadata(&mut data.metadata, &state),
        MobKind::Creeper => {
            data.metadata.set(
                crate::creeper::SWELL_DIR_INDEX,
                MetaValue::Int(i32::from(state.swell_dir)),
            );
            data.metadata.set(
                crate::creeper::POWERED_INDEX,
                MetaValue::Boolean(state.powered),
            );
            data.metadata.set(
                crate::creeper::IGNITED_INDEX,
                MetaValue::Boolean(state.ignited),
            );
        }
        MobKind::Enderman => {
            data.metadata.set(
                crate::enderman::CARRIED_BLOCK_INDEX,
                MetaValue::OptionalBlockState(state.carried),
            );
            data.metadata.set(
                crate::enderman::STARED_AT_INDEX,
                MetaValue::Boolean(state.stared_at),
            );
        }
        MobKind::Villager => {
            if let Some(villager) = data.villager.as_ref() {
                crate::villager::sync_metadata(&mut data.metadata, villager);
            }
        }
        MobKind::Bogged => {
            data.metadata.set(
                crate::metadata::bogged::SHEARED,
                MetaValue::Boolean(state.sheared),
            );
        }
        MobKind::IronGolem => {
            data.metadata.set(
                crate::metadata::iron_golem::FLAGS,
                MetaValue::Byte(if state.player_created {
                    crate::metadata::iron_golem::FLAG_PLAYER_CREATED
                } else {
                    0
                }),
            );
        }
        MobKind::Wither => {
            data.metadata.set(
                crate::metadata::wither::INVULNERABLE_TIME,
                MetaValue::Int(i32::from(state.special_timer)),
            );
        }
        MobKind::Warden => {
            data.metadata.set(
                crate::metadata::warden::ANGER_LEVEL,
                MetaValue::Int(i32::from(state.anger.min(150))),
            );
        }
        MobKind::SnowGolem => {
            data.metadata.set(
                crate::metadata::snow_golem::PUMPKIN,
                MetaValue::Byte(if state.sheared {
                    0
                } else {
                    crate::metadata::snow_golem::FLAG_HAS_PUMPKIN
                }),
            );
        }
        MobKind::Goat => {
            data.metadata.set(
                crate::metadata::goat::IS_SCREAMING,
                MetaValue::Boolean(state.screaming),
            );
            data.metadata.set(
                crate::metadata::goat::HAS_LEFT_HORN,
                MetaValue::Boolean(state.has_left_horn),
            );
            data.metadata.set(
                crate::metadata::goat::HAS_RIGHT_HORN,
                MetaValue::Boolean(state.has_right_horn),
            );
        }
        MobKind::Blaze => {
            data.metadata.set(
                BLAZE_FLAGS_INDEX,
                MetaValue::Byte(if state.charged { BLAZE_FLAG_ON_FIRE } else { 0 }),
            );
        }
        MobKind::Witch => {
            data.metadata
                .set(WITCH_USING_ITEM_INDEX, MetaValue::Boolean(state.using_item));
            data.metadata.set(
                crate::metadata::witch::CELEBRATING,
                MetaValue::Boolean(state.celebrating),
            );
        }
        MobKind::Piglin => {
            data.metadata.set(
                crate::metadata::piglin::IMMUNE_TO_ZOMBIFICATION,
                MetaValue::Boolean(state.immune_to_zombification),
            );
            data.metadata
                .set(PIGLIN_BABY_INDEX, MetaValue::Boolean(state.age < 0));
            data.metadata.set(
                PIGLIN_CHARGING_CROSSBOW_INDEX,
                MetaValue::Boolean(state.charging_crossbow),
            );
            data.metadata.set(
                crate::metadata::piglin::DANCING,
                MetaValue::Boolean(state.dancing),
            );
        }
        MobKind::Wolf => {
            // Vanilla 26.3 `Wolf.DATA_ANGER_END_TIME` (Long): client renders angry face when
            // `endTime > level.getGameTime()`, calm when `-1`. Using `i64::MAX` while angry keeps
            // the angry texture active regardless of server uptime and reverts immediately at 0.
            let anger = if state.anger > 0 { i64::MAX } else { -1 };
            data.metadata.set(
                crate::tame::WOLF_ANGER_END_TIME_INDEX,
                MetaValue::Long(anger),
            );
        }
        MobKind::Bee => {
            let anger = if state.anger > 0 { i64::MAX } else { -1 };
            data.metadata
                .set(crate::metadata::bee::ANGER_END_TIME, MetaValue::Long(anger));
        }
        MobKind::Fox => {
            if let Some(v) = state.variant {
                data.metadata
                    .set(crate::metadata::fox::TYPE, MetaValue::Int(i32::from(v)));
            }
            let mut flags = 0;
            if state.sitting {
                flags |= crate::metadata::fox::FLAG_SITTING;
            }
            if state.fox_crouching {
                flags |= crate::metadata::fox::FLAG_CROUCHING;
            }
            if state.fox_sleeping {
                flags |= crate::metadata::fox::FLAG_SLEEPING;
            }
            data.metadata
                .set(crate::metadata::fox::FLAGS, MetaValue::Byte(flags as i8));
            data.metadata.set(
                crate::metadata::fox::TRUSTED_0,
                MetaValue::OptionalUuid(state.trusted[0]),
            );
            data.metadata.set(
                crate::metadata::fox::TRUSTED_1,
                MetaValue::OptionalUuid(state.trusted[1]),
            );
        }
        MobKind::Rabbit => {
            if let Some(v) = state.variant {
                data.metadata
                    .set(crate::metadata::rabbit::TYPE, MetaValue::Int(i32::from(v)));
            }
        }
        MobKind::Frog => {
            let v = state
                .variant
                .map_or(crate::metadata::frog::DEFAULT_VARIANT, i32::from);
            data.metadata
                .set(crate::metadata::frog::VARIANT, MetaValue::FrogVariant(v));
        }
        MobKind::Mooshroom => {
            if let Some(v) = state.variant {
                data.metadata.set(
                    crate::metadata::mooshroom::TYPE,
                    MetaValue::Int(i32::from(v)),
                );
            }
        }
        MobKind::Slime | MobKind::MagmaCube => {
            data.metadata.set(
                crate::metadata::cube_mob::SIZE,
                MetaValue::Int(i32::from(state.cube_size.clamp(1, 127))),
            );
        }
        MobKind::Cow => {
            let v = state.variant.map_or(
                crate::metadata::animal_variant::DEFAULT_TEMPERATE,
                i32::from,
            );
            data.metadata.set(
                crate::metadata::animal_variant::COW_VARIANT,
                MetaValue::CowVariant(v),
            );
        }
        MobKind::Pig => {
            let v = state.variant.map_or(
                crate::metadata::animal_variant::DEFAULT_TEMPERATE,
                i32::from,
            );
            data.metadata.set(
                crate::metadata::animal_variant::PIG_VARIANT,
                MetaValue::PigVariant(v),
            );
        }
        MobKind::Chicken => {
            let v = state.variant.map_or(
                crate::metadata::animal_variant::DEFAULT_TEMPERATE,
                i32::from,
            );
            data.metadata.set(
                crate::metadata::animal_variant::CHICKEN_VARIANT,
                MetaValue::ChickenVariant(v),
            );
        }
        MobKind::Turtle => crate::turtle::sync_metadata(&mut data.metadata, &state),
        MobKind::Hoglin => {
            data.metadata.set(
                crate::metadata::hoglin::IMMUNE_TO_ZOMBIFICATION,
                MetaValue::Boolean(state.immune_to_zombification),
            );
        }
        MobKind::Zoglin => {
            data.metadata.set(
                crate::metadata::zoglin::BABY,
                MetaValue::Boolean(state.age < 0),
            );
        }
        MobKind::PiglinBrute => {
            data.metadata.set(
                crate::metadata::piglin::IMMUNE_TO_ZOMBIFICATION,
                MetaValue::Boolean(state.immune_to_zombification),
            );
        }
        MobKind::Vindicator | MobKind::Ravager => {
            data.metadata.set(
                crate::metadata::raider::CELEBRATING,
                MetaValue::Boolean(state.celebrating),
            );
        }
        MobKind::Pillager => {
            data.metadata.set(
                crate::metadata::raider::CELEBRATING,
                MetaValue::Boolean(state.celebrating),
            );
            data.metadata.set(
                crate::metadata::raider::CHARGING_CROSSBOW,
                MetaValue::Boolean(state.charging_crossbow),
            );
        }
        MobKind::Evoker => {
            data.metadata.set(
                crate::metadata::raider::CELEBRATING,
                MetaValue::Boolean(state.celebrating),
            );
            data.metadata.set(
                crate::metadata::raider::SPELL_CASTING,
                MetaValue::Byte(if state.spell_hold > 0 {
                    state.spell_kind as i8
                } else {
                    0
                }),
            );
        }
        MobKind::Vex => {
            data.metadata.set(
                crate::metadata::vex::FLAGS,
                MetaValue::Byte(i8::from(state.charged)),
            );
        }
        MobKind::Axolotl => {
            if let Some(v) = state.variant {
                data.metadata.set(
                    crate::metadata::axolotl::VARIANT,
                    MetaValue::Int(i32::from(v)),
                );
            }
        }
        k if k.is_tameable() => crate::tame::write_metadata(&mut data.metadata, &state),
        k if k.is_equine() => crate::horse::write_metadata(&mut data.metadata, &state),
        _ => {}
    }
    crate::variant::sync_sound_metadata(&mut data.metadata, state.kind, state.sound_variant);
}

/// Sets the cube size (`1..=127`) and scales health/speed on `state` (`AbstractCubeMob.setSize`).
pub fn set_cube_size_state(state: &mut MobState, size: u8) {
    let size = size.clamp(1, 127);
    state.cube_size = size;
    let s = f32::from(size);
    state.health = s * s;
    state.speed = 0.2 + 0.1 * s;
}

/// Sets a `Slime` or `MagmaCube` size and syncs its `ID_SIZE` metadata.
pub fn set_cube_size(store: &mut EntityStore, key: EntityKey, size: u8) {
    let Some(data) = store.data_mut(key) else {
        return;
    };
    if let Some(state) = data.mob.as_mut()
        && matches!(state.kind, MobKind::Slime | MobKind::MagmaCube)
    {
        set_cube_size_state(state, size);
    }
    sync_state_metadata(data);
}

/// Whether vanilla 26.3 models `slot` on `kind`.
///
/// The standard six slots (`MainHand`, `OffHand`, `Feet`, `Legs`, `Chest`, `Head`) are
/// available on every mob; `Body` is modelled on horses, llamas, trader llamas, and wolves;
/// `Saddle` is modelled on pigs, horses, donkeys, and mules.
pub const fn can_use_equipment_slot(kind: MobKind, slot: crate::EquipmentSlot) -> bool {
    use crate::EquipmentSlot;
    match slot {
        EquipmentSlot::MainHand
        | EquipmentSlot::OffHand
        | EquipmentSlot::Feet
        | EquipmentSlot::Legs
        | EquipmentSlot::Chest
        | EquipmentSlot::Head => true,
        EquipmentSlot::Body => matches!(
            kind,
            MobKind::Horse | MobKind::Llama | MobKind::TraderLlama | MobKind::Wolf
        ),
        EquipmentSlot::Saddle => {
            matches!(
                kind,
                MobKind::Pig
                    | MobKind::Strider
                    | MobKind::Horse
                    | MobKind::Donkey
                    | MobKind::Mule
                    | MobKind::Camel
            )
        }
    }
}

/// Sets one of the eight equipment slots on `data` directly (used by [`set_equipment_stack`]
/// and spawn initialization).
pub(crate) fn set_equipment_stack_on_data(
    data: &mut EntityData,
    slot: crate::EquipmentSlot,
    item: Option<ferrite_item::ItemStack>,
) -> bool {
    let Some(kind) = data.mob.as_ref().map(|mob| mob.kind) else {
        return false;
    };
    if !can_use_equipment_slot(kind, slot) {
        return false;
    }
    let normalized = item.filter(|stack| !stack.is_empty());
    let item_id = normalized.as_ref().map_or(0, |stack| stack.item);
    if let Some(mob) = data.mob.as_mut() {
        let idx = slot.as_index();
        if idx < EQUIPMENT_SLOTS {
            mob.equipment[idx] = item_id;
        } else if slot == crate::EquipmentSlot::Body {
            mob.armor = item_id;
            mob.armor_points = normalized
                .as_ref()
                .and_then(|s| s.name())
                .map_or(0.0, crate::horse::armor_points);
        } else if slot == crate::EquipmentSlot::Saddle {
            mob.saddled = normalized.is_some();
        }
    }
    data.equipment.set(slot, normalized);
    true
}

/// Sets one of the eight equipment slots on any living mob using a full [`ferrite_item::ItemStack`],
/// keeping `MobState::equipment` / `MobState::armor` / `MobState::saddled` and `EntityData::equipment`
/// in sync and marking the slot dirty. Returns `false` if `key` is not a mob or `slot` is not
/// modelled on its [`MobKind`].
pub fn set_equipment_stack(
    store: &mut EntityStore,
    key: EntityKey,
    slot: crate::EquipmentSlot,
    item: Option<ferrite_item::ItemStack>,
) -> bool {
    let Some(data) = store.data_mut(key) else {
        return false;
    };
    set_equipment_stack_on_data(data, slot, item)
}

/// Reads the full [`ferrite_item::ItemStack`] in `slot` for `key`, falling back to `MobState`
/// defaults when `EntityData::equipment` has no explicit stack.
pub fn equipment_stack(
    store: &EntityStore,
    key: EntityKey,
    slot: crate::EquipmentSlot,
) -> Option<ferrite_item::ItemStack> {
    let data = store.data(key)?;
    if let Some(stack) = data.equipment.get(slot) {
        return Some(stack.clone());
    }
    let state = data.mob.as_ref()?;
    if !can_use_equipment_slot(state.kind, slot) {
        return None;
    }
    let idx = slot.as_index();
    if idx < EQUIPMENT_SLOTS {
        let item = state.equipment[idx];
        (item != 0).then(|| ferrite_item::ItemStack::with_count(item, 1))
    } else if slot == crate::EquipmentSlot::Body && state.armor != 0 {
        Some(ferrite_item::ItemStack::with_count(state.armor, 1))
    } else if slot == crate::EquipmentSlot::Saddle && state.saddled {
        ferrite_item::ItemStack::from_name("minecraft:saddle")
    } else {
        None
    }
}

/// Reads the six-slot equipment array (`[main_hand, off_hand, feet, legs, chest, head]`) of `key`.
pub fn equipment(store: &EntityStore, key: EntityKey) -> Option<[u16; EQUIPMENT_SLOTS]> {
    state(store, key).map(|mob| mob.equipment)
}

/// Returns the drop chance of `slot` for `key` (defaults to [`crate::equipment::DEFAULT_DROP_CHANCE`]).
pub fn drop_chance(store: &EntityStore, key: EntityKey, slot: crate::EquipmentSlot) -> Option<f32> {
    let data = store.data(key)?;
    data.mob.as_ref()?;
    Some(data.equipment.drop_chance(slot))
}

/// Sets the drop chance of `slot` for `key` (finite, non-negative values only).
pub fn set_drop_chance(
    store: &mut EntityStore,
    key: EntityKey,
    slot: crate::EquipmentSlot,
    chance: f32,
) -> bool {
    if !chance.is_finite() || chance < 0.0 {
        return false;
    }
    let Some(data) = store.data_mut(key) else {
        return false;
    };
    if data.mob.is_none() {
        return false;
    }
    data.equipment.set_drop_chance(slot, chance);
    true
}

/// Marks `slot` on `key` as a guaranteed/preserved drop (`2.0f`).
pub fn set_guaranteed_drop(
    store: &mut EntityStore,
    key: EntityKey,
    slot: crate::EquipmentSlot,
) -> bool {
    set_drop_chance(store, key, slot, crate::equipment::GUARANTEED_DROP_CHANCE)
}

/// Returns all eight per-slot drop chances of `key` in wire order.
pub fn drop_chances(
    store: &EntityStore,
    key: EntityKey,
) -> Option<[f32; crate::equipment::SLOT_COUNT]> {
    let data = store.data(key)?;
    data.mob.as_ref()?;
    Some(data.equipment.drop_chances())
}

/// Whether a live, non-removed mob of one of the modelled kinds is at `key`.
pub fn is_mob(store: &EntityStore, key: EntityKey) -> bool {
    store.data(key).is_some_and(|data| data.mob.is_some())
        && store
            .flags(key)
            .is_some_and(|flags| !flags.has(Flags::REMOVED))
}

/// Applies vanilla `LivingEntity.hurt` rules, simplified to a half-second hurt cooldown:
/// knocks the mob away from `source` and starts the death countdown when health runs out.
pub fn hurt(
    store: &mut EntityStore,
    key: EntityKey,
    amount: f32,
    source: Option<Vec3>,
) -> Option<Hurt> {
    hurt_with(store, key, amount, source, false)
}

/// [`hurt`] with control over armour. Sources tagged as bypassing armour (explosions in this
/// server's damage model) pass `bypass_armor` so the hit lands at full strength.
pub fn hurt_with(
    store: &mut EntityStore,
    key: EntityKey,
    amount: f32,
    source: Option<Vec3>,
    bypass_armor: bool,
) -> Option<Hurt> {
    if !amount.is_finite() || amount <= 0.0 {
        return None;
    }
    if !is_mob(store, key) {
        return None;
    }
    let state = *state(store, key)?;
    if state.is_dead() {
        return None;
    }
    // `Armadillo.hurtServer`: a scared (rolled-up) armadillo takes `(amount - 1) / 2` of a hit
    // before the usual hurt rules run.
    let amount = if state.kind == MobKind::Armadillo && rolled_up(store, key) {
        ((amount - 1.0) / 2.0).max(0.0)
    } else {
        amount
    };
    if amount <= 0.0 {
        return Some(Hurt::Immune);
    }
    if state.kind == MobKind::Wither && state.special_timer > 0 {
        return Some(Hurt::Immune);
    }
    // Vanilla `Creaking.hurtServer`: a Creaking is invulnerable to normal melee/projectile hits;
    // only armor-bypassing damage (void, `/kill`, Creaking Heart destruction) can damage it.
    if state.kind == MobKind::Creaking && !bypass_armor {
        return Some(Hurt::Immune);
    }
    // `LivingEntity.hurtServer`: while the invulnerability window is still above half
    // (`invulnerableTime > 10`), a hit only lands when it is stronger than the last one and
    // then deals just the difference.
    let in_cooldown = state.hurt_time > 0;
    let (amount, full_hit) = if in_cooldown {
        if amount <= state.last_hurt {
            return Some(Hurt::Immune);
        }
        (amount - state.last_hurt, false)
    } else {
        (amount, true)
    };
    let raw_amount = amount + if full_hit { 0.0 } else { state.last_hurt };
    // `CombatRules.getDamageAfterAbsorb` + `getDamageAfterMagicAbsorb`: combine body armor
    // (`state.armor_points`, e.g. horse/wolf armor) with worn humanoid armor defense, toughness,
    // and generic Protection EPF.
    let amount = if !bypass_armor {
        let armor_stats = store
            .data(key)
            .map(|data| {
                let mut stacks = Vec::with_capacity(4);
                for slot in [
                    crate::EquipmentSlot::Feet,
                    crate::EquipmentSlot::Legs,
                    crate::EquipmentSlot::Chest,
                    crate::EquipmentSlot::Head,
                ] {
                    if let Some(stack) = data.equipment.get(slot) {
                        stacks.push(stack);
                    }
                }
                crate::combat::armor_stats(&stacks)
            })
            .unwrap_or_default();
        // Vanilla `Shulker.COVERED_ARMOR_MODIFIER`: a closed shulker (`PEEK == 0`) gains +20 armor.
        let shulker_shell_armor = if state.kind == MobKind::Shulker {
            let peek = store
                .data(key)
                .and_then(|d| d.metadata.get(crate::metadata::shulker::PEEK))
                .and_then(|v| match v {
                    ferrite_protocol::packets::play::MetaValue::Byte(b) => Some(*b),
                    _ => None,
                })
                .unwrap_or(0);
            if peek == 0 { 20.0 } else { 0.0 }
        } else {
            0.0
        };
        let magma_cube_armor = if state.kind == MobKind::MagmaCube {
            f32::from(state.cube_size.max(1)) * 3.0
        } else {
            0.0
        };
        let defense =
            state.armor_points + armor_stats.defense + shulker_shell_armor + magma_cube_armor;
        let after_armor = if defense > 0.0 {
            crate::combat::damage_after_armor(amount, defense, armor_stats.toughness)
        } else {
            amount
        };
        crate::combat::damage_after_protection(after_armor, armor_stats.epf_generic)
    } else {
        amount
    };
    let health = (state.health - amount).max(0.0);
    {
        let mob = state_mut(store, key)?;
        mob.health = health;
        mob.last_damage = None;
        mob.last_hurt = raw_amount;
        if full_hit {
            mob.hurt_time = HURT_COOLDOWN;
        }
        if mob.kind == MobKind::Silverfish && health > 0.0 {
            // `SilverfishWakeUpFriendsGoal.notifyHurt`.
            mob.friend_timer = crate::silverfish::WAKE_DELAY_TICKS;
        }
    }
    if let Some(source) = source {
        knockback(store, key, source);
    }
    // Passive mobs panic and flee from the attacker (vanilla `PanicGoal`); monsters, wolves,
    // iron golems, and unstung bees retaliate instead of fleeing.
    if let Some(source) = source
        && let Some(mob) = state_mut(store, key)
        && !mob.kind.is_hostile()
        && !matches!(mob.kind, MobKind::Wolf | MobKind::IronGolem)
        && !(mob.kind == MobKind::Bee && !mob.has_stung)
    {
        mob.panic = PANIC_TICKS;
        mob.panic_from = Some(source);
    }
    // `LivingEntity.hurtServer`: a lethal hit plays the death sound, any other the hurt sound.
    if let Some(pos) = store.pos(key) {
        let baby = state.age < 0;
        store.push_mob_sound(crate::store::MobSound {
            pos,
            kind: state.kind,
            baby,
            death: health <= 0.0,
        });
    }
    if health <= 0.0 {
        // Vanilla `LivingEntity.die`: the mob stays in the world so the client can play its
        // death animation; [`tick_death`] removes it once the countdown reaches
        // [`DEATH_TICKS`]. `kill` is still the immediate path for `/kill` and despawns.
        Some(Hurt::Died)
    } else {
        Some(Hurt::Survived { health })
    }
}

/// Vanilla `Armadillo.isScared`: the synched armadillo state is anything but idle.
fn rolled_up(store: &EntityStore, key: EntityKey) -> bool {
    store.data(key).is_some_and(|data| {
        matches!(
            data.metadata.get(crate::metadata::armadillo::STATE),
            Some(ferrite_protocol::packets::play::MetaValue::ArmadilloState(n)) if *n != 0
        )
    })
}

/// Applies the health side of effect events to a mob (`LivingEntity` instant health/damage,
/// regeneration, poison and wither). Absorption, hunger and saturation do not apply to mobs
/// here. Poison never kills: it stops at half a heart.
fn apply_effect_events(
    store: &mut EntityStore,
    key: EntityKey,
    events: Vec<crate::effect::EffectEvent>,
) {
    use crate::effect::EffectEvent;
    for event in events {
        match event {
            EffectEvent::Heal(amount) => {
                if let Some(mob) = state_mut(store, key)
                    && !mob.is_dead()
                {
                    mob.health = (mob.health + amount).min(mob.kind.max_health());
                }
            }
            EffectEvent::Damage {
                amount,
                can_kill,
                wither,
            } => {
                let Some((kind, health)) = state(store, key).map(|mob| (mob.kind, mob.health))
                else {
                    continue;
                };
                // Vanilla `Witch.getDamageAfterMagicAbsorb`: 85% resistance to magic / poison
                // (`DamageTypeTags.WITCH_RESISTANT_TO`), excluding wither.
                let amount = if kind == MobKind::Witch && !wither {
                    amount * WITCH_MAGIC_DAMAGE_SCALE
                } else {
                    amount
                };
                let amount = if can_kill {
                    amount
                } else {
                    amount.min(health - 1.0)
                };
                hurt_with(store, key, amount, None, true);
            }
            _ => {}
        }
    }
}

/// Vanilla `LivingEntity.isInvertedHealAndHarm`: undead mobs swap Instant Health and Instant
/// Damage so healing harms them (6 << amp) and harming heals them (4 << amp).
fn invert_instant_for_undead(
    kind: MobKind,
    instance: crate::effect::MobEffectInstance,
) -> crate::effect::MobEffectInstance {
    if !kind.is_undead() {
        return instance;
    }
    let inverted = match instance.kind() {
        crate::effect::Effect::InstantHealth => crate::effect::Effect::InstantDamage,
        crate::effect::Effect::InstantDamage => crate::effect::Effect::InstantHealth,
        _ => return instance,
    };
    crate::effect::MobEffectInstance::new(inverted.id(), instance.duration, instance.amplifier)
}

/// `LivingEntity.addEffect` on a mob: stores the effect (a weaker instance never replaces a
/// stronger one) and applies instant health or damage at once. Returns the instance now
/// stored when the client must be told about it, `None` for instant effects, a kept stronger
/// instance or anything that is not a live mob.
pub fn add_effect(
    store: &mut EntityStore,
    key: EntityKey,
    instance: crate::effect::MobEffectInstance,
) -> Option<crate::effect::MobEffectInstance> {
    let mob_kind = state(store, key)?.kind;
    let kind = instance.kind();
    // Vanilla `LivingEntity.canBeAffected`: undead mobs are immune to Poison and Regeneration;
    // spiders are immune to Poison.
    if mob_kind.is_undead()
        && matches!(
            kind,
            crate::effect::Effect::Poison | crate::effect::Effect::Regeneration
        )
    {
        return None;
    }
    if mob_kind.is_spider_like() && kind == crate::effect::Effect::Poison {
        return None;
    }
    let effective = invert_instant_for_undead(mob_kind, instance);
    let events = store.data_mut(key)?.effects.add(effective);
    apply_effect_events(store, key, events);
    if kind.is_instant() {
        return None;
    }
    let current = *store.data(key)?.effects.get(kind)?;
    (current == instance).then_some(current)
}

/// An instant effect (healing or harming) at `scale` of its strength, as a splash potion or a
/// lingering cloud applies it (`applyInstantenousEffect`). Nothing is stored or announced.
pub fn apply_instant_scaled(
    store: &mut EntityStore,
    key: EntityKey,
    instance: crate::effect::MobEffectInstance,
    scale: f64,
) {
    if let Some(mob_kind) = state(store, key).map(|s| s.kind) {
        let effective = invert_instant_for_undead(mob_kind, instance);
        let events = crate::effect::ActiveEffects::instant_events(effective, scale);
        apply_effect_events(store, key, events);
    }
}

/// One tick of a mob's effects: applies regeneration, poison and wither and returns the
/// effects that expired, whose removal the client must be told about.
pub fn tick_effects(
    store: &mut EntityStore,
    key: EntityKey,
) -> Vec<crate::effect::MobEffectInstance> {
    if !is_mob(store, key) {
        return Vec::new();
    }
    let Some(data) = store.data_mut(key) else {
        return Vec::new();
    };
    if data.effects.is_empty() {
        return Vec::new();
    }
    let ticks = data.effects.tick();
    apply_effect_events(store, key, ticks.events);
    ticks.expired
}

/// Makes a hostile mob hunt `player` after being attacked (vanilla `Mob.setTarget` in
/// `LivingEntity.hurt`'s retaliation hook). A player-created iron golem refuses player
/// retaliation, matching `IronGolem.canAttack`.
pub fn retaliate(store: &mut EntityStore, key: EntityKey, player: uuid::Uuid) -> bool {
    retaliate_with(store, key, player, false, &[])
}

/// [`retaliate`] with the `universal_anger` game rule and the players around the mob.
///
/// With `universal_anger` on, an angered neutral mob attacks *any* nearby player instead of
/// only the one who angered it (vanilla `NeutralMob.isAngryAtAllPlayers` and the
/// `NearestAttackableTargetGoal` that consumes it): the nearest player within
/// [`ANGER_TARGET_RADIUS`] becomes the target, falling back to the attacker when nobody is
/// closer. The rule never changes who is allowed to retaliate, only whom the mob hunts.
pub fn retaliate_with(
    store: &mut EntityStore,
    key: EntityKey,
    player: uuid::Uuid,
    universal_anger: bool,
    players: &[(uuid::Uuid, Vec3)],
) -> bool {
    let Some(mob) = state(store, key) else {
        return false;
    };
    let kind = mob.kind;
    if kind == MobKind::IronGolem && mob.player_created {
        return false;
    }
    if matches!(
        kind,
        MobKind::Wolf
            | MobKind::Llama
            | MobKind::TraderLlama
            | MobKind::Piglin
            | MobKind::ZombifiedPiglin
            | MobKind::IronGolem
            | MobKind::Bee
            | MobKind::PolarBear
    ) {
        // A wild wolf, llama, piglin, zombified piglin, iron golem, or unstung bee turns on
        // whoever hurt it; a tame animal or already-stung bee never does.
        if mob.owner.is_some() || (kind == MobKind::Bee && mob.has_stung) {
            return false;
        }
        let anger = retaliation_anger_ticks(kind);
        let target = retaliation_target(store, key, player, universal_anger, players);
        if let Some(mob) = state_mut(store, key) {
            mob.target = Some(target);
            mob.anger = anger;
        }
        if kind == MobKind::Piglin {
            crate::piglin::cancel_admiring(store, key);
        }
        if matches!(
            kind,
            MobKind::Wolf | MobKind::Piglin | MobKind::ZombifiedPiglin | MobKind::Bee
        ) {
            alert_pack(store, key, target, kind);
        }
        return true;
    }
    if !kind.is_hostile() {
        return false;
    }
    let target = if kind == MobKind::Enderman {
        retaliation_target(store, key, player, universal_anger, players)
    } else {
        player
    };
    if let Some(mob) = state_mut(store, key) {
        mob.target = Some(target);
        if kind == MobKind::Enderman {
            mob.anger = ENDERMAN_ANGER_TICKS;
        }
    }
    if matches!(
        kind,
        MobKind::Vindicator | MobKind::Pillager | MobKind::Evoker | MobKind::Illusioner
    ) {
        shout_to_raiders(store, key, target);
    }
    true
}

/// `Raider$HoldGroundAttackGoal.start`: a hurt illager shouts and every raider within 8 blocks
/// that is not already hunting takes the attacker as its target. Vanilla also requires the
/// illager to belong to a raid; the raid membership is not stored on the mob, so patrol members
/// shout too.
pub const HOLD_GROUND_SHOUT_RADIUS: f64 = 8.0;

fn shout_to_raiders(store: &mut EntityStore, key: EntityKey, attacker: uuid::Uuid) {
    let Some(center) = store.pos(key) else {
        return;
    };
    let near: Vec<EntityKey> = store
        .keys()
        .iter()
        .copied()
        .filter(|&other| other != key)
        .filter(|&other| {
            store.pos(other).is_some_and(|p| {
                let (dx, dy, dz) = (p.x - center.x, p.y - center.y, p.z - center.z);
                dx * dx + dy * dy + dz * dz <= HOLD_GROUND_SHOUT_RADIUS * HOLD_GROUND_SHOUT_RADIUS
            }) && state(store, other)
                .is_some_and(|m| m.kind.is_raider() && !m.is_dead() && m.target.is_none())
        })
        .collect();
    for other in near {
        if let Some(mob) = state_mut(store, other) {
            mob.target = Some(attacker);
        }
    }
}

/// Wild wolves (and zombified piglins) within this distance join one that was attacked. It is
/// also how far `universal_anger` looks for a player to attack instead of the attacker.
pub const ANGER_TARGET_RADIUS: f64 = 16.0;
const PACK_ALERT_RADIUS: f64 = ANGER_TARGET_RADIUS;

/// Whom an angered mob hunts: the attacker until `universal_anger` lets a closer player
/// become the target (`NearestAttackableTargetGoal` with `NeutralMob.isAngryAt`).
fn retaliation_target(
    store: &EntityStore,
    key: EntityKey,
    attacker: uuid::Uuid,
    universal_anger: bool,
    players: &[(uuid::Uuid, Vec3)],
) -> uuid::Uuid {
    if !universal_anger {
        return attacker;
    }
    let Some(center) = store.pos(key) else {
        return attacker;
    };
    let mut best = attacker;
    let mut best_distance = ANGER_TARGET_RADIUS * ANGER_TARGET_RADIUS;
    for (uuid, pos) in players {
        let (dx, dy, dz) = (pos.x - center.x, pos.y - center.y, pos.z - center.z);
        let distance = dx * dx + dy * dy + dz * dz;
        if distance <= best_distance {
            best_distance = distance;
            best = *uuid;
        }
    }
    best
}

/// How long a mob that turned on its attacker stays angry. The `NeutralMob`s with
/// `TimeUtil.rangeOfSeconds(20, 39)` (wolf, bee, iron golem, zombified piglin, polar bear) draw a
/// fresh 400 to 780 ticks each time (`startPersistentAngerTimer`); a piglin keeps
/// `PiglinAi.ANGER_DURATION`, and the rest (a llama has no anger timer) keep [`WOLF_ANGER_TICKS`].
fn retaliation_anger_ticks(kind: MobKind) -> u16 {
    match kind {
        MobKind::Piglin => PIGLIN_ANGER_TICKS,
        MobKind::Wolf
        | MobKind::Bee
        | MobKind::IronGolem
        | MobKind::ZombifiedPiglin
        | MobKind::PolarBear => 400 + Rng::default().next_int(381) as u16,
        _ => WOLF_ANGER_TICKS,
    }
}

/// Every other wild mob of `kind` near `key` turns on `player` as well.
fn alert_pack(store: &mut EntityStore, key: EntityKey, player: uuid::Uuid, kind: MobKind) {
    let Some(center) = store.pos(key) else {
        return;
    };
    let near: Vec<EntityKey> = store
        .keys()
        .iter()
        .copied()
        .filter(|&other| other != key)
        .filter(|&other| {
            store.pos(other).is_some_and(|p| {
                let (dx, dy, dz) = (p.x - center.x, p.y - center.y, p.z - center.z);
                dx * dx + dy * dy + dz * dz <= PACK_ALERT_RADIUS * PACK_ALERT_RADIUS
            }) && state(store, other).is_some_and(|m| {
                m.kind == kind && m.owner.is_none() && !(kind == MobKind::Bee && m.has_stung)
            })
        })
        .collect();
    for other in near {
        let anger = retaliation_anger_ticks(kind);
        if let Some(mob) = state_mut(store, other) {
            mob.target = Some(player);
            mob.anger = anger;
        }
    }
}

/// Vanilla `AbstractPiglin.CONVERSION_TIME`: ticks outside a piglin-safe dimension before converting.
pub const PIGLIN_ZOMBIFICATION_TICKS: u16 = 300;
/// Vanilla `AbstractPiglin.finishConversion`: duration of Nausea I applied to the converted mob.
pub const PIGLIN_CONVERSION_NAUSEA_TICKS: i32 = 200;

/// Ticks Overworld zombification on a `Piglin`. Returns `true` when the timer exceeds
/// [`PIGLIN_ZOMBIFICATION_TICKS`] (`> 300`) and it is ready to convert to `ZombifiedPiglin`.
pub fn tick_piglin_zombification(
    store: &mut EntityStore,
    key: EntityKey,
    piglin_safe_dimension: bool,
) -> bool {
    let Some(mob) = state_mut(store, key) else {
        return false;
    };
    if mob.kind != MobKind::Piglin {
        return false;
    }
    if piglin_safe_dimension || mob.immune_to_zombification || mob.no_ai {
        mob.time_in_overworld = 0;
        return false;
    }
    mob.time_in_overworld = mob.time_in_overworld.saturating_add(1);
    mob.time_in_overworld > PIGLIN_ZOMBIFICATION_TICKS
}

/// Vanilla `Piglin.finishConversion`: converts a `Piglin` into a `ZombifiedPiglin` preserving
/// health, baby age, equipment, custom name, position, velocity, and orientation, replacing
/// piglin accessors with zombie accessors and applying 200 ticks of Nausea I.
pub fn convert_zombified_piglin(store: &mut EntityStore, key: EntityKey) -> Option<MobKind> {
    if state(store, key)?.kind != MobKind::Piglin {
        return None;
    }
    let data = store.data_mut(key)?;
    let props = MobKind::ZombifiedPiglin.props();
    data.kind = MobKind::ZombifiedPiglin.entity_type();
    data.width = f64::from(props.width);
    data.height = f64::from(props.height);
    data.piglin_inventory = None;
    if let Some(mob) = data.mob.as_mut() {
        mob.kind = MobKind::ZombifiedPiglin;
        mob.time_in_overworld = 0;
        mob.admiring = 0;
        mob.charging_crossbow = false;
        mob.crossbow_state = CrossbowState::Uncharged;
        mob.dancing = false;
        mob.health = mob.health.min(MobKind::ZombifiedPiglin.max_health());
    }
    data.effects.add(crate::effect::MobEffectInstance::new(
        crate::effect::Effect::Nausea.id(),
        PIGLIN_CONVERSION_NAUSEA_TICKS,
        0,
    ));
    data.metadata.clear_accessors_from(16);
    data.metadata.define_mob(MobKind::ZombifiedPiglin);
    sync_state_metadata(data);
    Some(MobKind::ZombifiedPiglin)
}

/// Vanilla `Zombie.convertToZombieType`: converts a submerged `Zombie` into a `Drowned` (or a
/// submerged `Husk` into a `Zombie`), preserving health, custom name, baby age, equipment,
/// position, velocity, and orientation.
pub fn convert_submerged_zombie(store: &mut EntityStore, key: EntityKey) -> Option<MobKind> {
    let target_kind = match state(store, key)?.kind {
        MobKind::Zombie => MobKind::Drowned,
        MobKind::Husk => MobKind::Zombie,
        _ => return None,
    };
    let data = store.data_mut(key)?;
    let props = target_kind.props();
    data.kind = target_kind.entity_type();
    data.width = f64::from(props.width);
    data.height = f64::from(props.height);
    if let Some(mob) = data.mob.as_mut() {
        mob.kind = target_kind;
        mob.in_water_time = 0;
        mob.health = mob.health.min(target_kind.max_health());
    }
    sync_state_metadata(data);
    Some(target_kind)
}

/// Records `player` as the latest attacker, so a kill that happens on this or a later tick can be
/// credited by the region's death handling.
pub fn credit(store: &mut EntityStore, key: EntityKey, player: uuid::Uuid) {
    if let Some(mob) = state_mut(store, key) {
        mob.last_killer = Some(player);
    }
}

/// Records what just hurt the mob at `key`, for the loot tables' damage source conditions. Call
/// it right after the `hurt` that landed; the next landed hit clears it.
pub fn record_damage(store: &mut EntityStore, key: EntityKey, damage: LastDamage) {
    if let Some(mob) = state_mut(store, key) {
        mob.last_damage = Some(damage);
    }
}

/// The kind of the mob with `uuid`, if one is in the store.
pub fn kind_of_uuid(store: &EntityStore, uuid: uuid::Uuid) -> Option<MobKind> {
    store.keys().iter().find_map(|&key| {
        let data = store.data(key)?;
        (data.uuid == uuid).then_some(data.mob?.kind)
    })
}

/// Kills a mob outright (`/kill`, lethal effects), bypassing the hurt cooldown. Unlike a lethal
/// hit this skips the death animation and removes the entity at once.
pub fn kill(store: &mut EntityStore, key: EntityKey) -> bool {
    if !is_mob(store, key) {
        return false;
    }
    if let Some(mob) = state_mut(store, key) {
        mob.health = 0.0;
    }
    if let Some(flags) = store.flags_mut(key) {
        flags.set(Flags::REMOVED, true);
    }
    true
}

/// Ticks a mob stays in the world after a lethal hit so the client can play the fall-over
/// animation: vanilla removes a dead mob once `LivingEntity.deathTime` reaches 20.
pub const DEATH_TICKS: u8 = 20;

/// The entity event the client uses to start the death animation (`LivingEntity.die` broadcasts
/// status 3).
pub const DEATH_STATUS: u8 = 3;

/// Advances the death animation of a dead mob; true on the tick the mob must be removed
/// (`LivingEntity.tick`: `deathTime` reaching [`DEATH_TICKS`]).
pub fn tick_death(store: &mut EntityStore, key: EntityKey) -> bool {
    let Some(mob) = state_mut(store, key) else {
        return false;
    };
    mob.death_time = mob.death_time.saturating_add(1);
    mob.death_time >= DEATH_TICKS
}

/// Vanilla `LivingEntity.knockback`: 0.4 blocks/tick away from the attacker, plus 0.4 upward
/// while the mob stands on the ground.
pub fn knockback(store: &mut EntityStore, key: EntityKey, source: Vec3) {
    knockback_with(store, key, source, 0.4, 0.0);
}

/// Knockback with configurable horizontal strength and extra vertical launch (used by
/// `IronGolem.doHurtTarget`'s +0.4 fling and `Goat`'s heavy ram knockback).
pub fn knockback_with(
    store: &mut EntityStore,
    key: EntityKey,
    source: Vec3,
    strength_xz: f64,
    extra_y: f64,
) {
    let Some(pos) = store.pos(key) else { return };
    // Combine base mob knockback resistance (`IronGolem`/`Warden`/`Shulker`/`Ravager`/
    // `Hoglin`/`Zoglin`), `SulfurCube` absorbed resistance, and worn Netherite armor (+0.1 each).
    let resistance = store.data(key).map_or(0.0, |data| {
        let base = data.mob.map_or(0.0, |mob| mob.kind.knockback_resistance());
        let sulfur = if data.mob.is_some_and(|mob| mob.kind == MobKind::SulfurCube) {
            crate::sulfur::knockback_resistance(&data.absorbed)
        } else {
            0.0
        };
        let mut armor_kb = 0.0;
        for slot in [
            crate::EquipmentSlot::Feet,
            crate::EquipmentSlot::Legs,
            crate::EquipmentSlot::Chest,
            crate::EquipmentSlot::Head,
        ] {
            if let Some(name) = data.equipment.get(slot).and_then(|s| s.name())
                && name.contains("netherite_")
            {
                armor_kb += 0.1;
            }
        }
        (base + sulfur + armor_kb).clamp(0.0, 1.0)
    });
    let strength_xz = strength_xz * (1.0 - resistance);
    if strength_xz <= 0.0 && extra_y == 0.0 {
        return;
    }
    let mut dx = pos.x - source.x;
    let mut dz = pos.z - source.z;
    if dx * dx + dz * dz < 1.0e-5 {
        // Vanilla draws a small random direction; a fixed diagonal keeps it deterministic.
        dx = 0.01;
        dz = 0.01;
    }
    let length = (dx * dx + dz * dz).sqrt();
    let mut vel = store.vel(key).unwrap_or_default();
    if strength_xz > 0.0 {
        vel.x = vel.x * 0.5 + dx / length * strength_xz;
        vel.z = vel.z * 0.5 + dz / length * strength_xz;
        if store
            .flags(key)
            .is_some_and(|flags| flags.has(Flags::ON_GROUND))
        {
            vel.y = (vel.y * 0.5 + strength_xz).min(0.4);
        }
    }
    vel.y += extra_y;
    store.set_vel(key, vel);
    if let Some(flags) = store.flags_mut(key) {
        flags.set(Flags::NEEDS_SYNC, true);
    }
}

/// Vanilla `LivingEntity.checkFallDamage`, applied with the type's `safe_fall_distance` and
/// per-mob fall-damage immunity or reduction (`IronGolem`, `SnowGolem`, `Bee`, `Goat`, `Frog`).
pub fn apply_fall_damage(store: &mut EntityStore, key: EntityKey, distance: f32) -> Option<Hurt> {
    let kind = state(store, key)?.kind;
    if matches!(
        kind,
        MobKind::IronGolem
            | MobKind::SnowGolem
            | MobKind::Bee
            | MobKind::Chicken
            | MobKind::Parrot
            | MobKind::Blaze
            | MobKind::Breeze
            | MobKind::Wither
            | MobKind::Phantom
            | MobKind::Allay
            | MobKind::Bat
            | MobKind::Ghast
            | MobKind::HappyGhast
    ) {
        return None;
    }
    let safe = entity_props::default_attribute(kind.entity_type(), "safe_fall_distance")
        .unwrap_or(3.0) as f32;
    let reduction = match kind {
        MobKind::Goat => 10.0,
        MobKind::Frog => 5.0,
        _ => 0.0,
    };
    let damage = (distance - safe - reduction).floor();
    if damage <= 0.0 {
        return None;
    }
    hurt(store, key, damage, None)
}

/// Advances the per-mob clocks: `tickCount`, the hurt cooldown and the no-action timer.
pub fn tick_clock(store: &mut EntityStore, key: EntityKey) {
    let Some(data) = store.data_mut(key) else {
        return;
    };
    data.tick_count = data.tick_count.saturating_add(1);
    let mut burn = false;
    if let Some(mob) = &mut data.mob {
        mob.hurt_time = mob.hurt_time.saturating_sub(1);
        mob.no_action_time = mob.no_action_time.saturating_add(1);
        if mob.fire > 0 {
            mob.fire -= 1;
            burn = mob.fire % 20 == 0;
        }
    }
    if burn {
        if let Some(mob) = state_mut(store, key)
            && mob.kind == MobKind::Witch
        {
            mob.last_damage_fire = true;
        }
        hurt(store, key, 1.0, None);
    }
}

/// Sets a mob on fire for `ticks` (vanilla `Entity.igniteForSeconds`); it keeps the longer time.
pub fn ignite(store: &mut EntityStore, key: EntityKey, ticks: u16) {
    if let Some(mob) = state_mut(store, key) {
        if mob.kind.is_fire_immune() {
            return;
        }
        mob.fire = mob.fire.max(ticks);
        if mob.kind == MobKind::Witch {
            mob.last_damage_fire = true;
        }
    }
}

/// Vanilla `Mob.checkDespawn` for the modelled kinds.
///
/// Passive animals never satisfy `removeWhenFarAway`, so only the peaceful rule (which they
/// also do not use), the beyond-128-blocks rule and the 600-tick/no-player random roll can
/// remove them; [`MobState::despawns`] is kept as the knob future hostile kinds will set.
pub fn check_despawn(
    store: &mut EntityStore,
    key: EntityKey,
    players: &[Vec3],
    peaceful: bool,
    rng: &mut Rng,
) -> bool {
    let Some(mob) = state(store, key).copied() else {
        return false;
    };
    if mob.is_dead() || !is_mob(store, key) {
        return false;
    }
    if peaceful {
        // `Mob.shouldDespawnInPeaceful` is overridden only by monsters.
        return mob.kind.is_hostile() && remove(store, key);
    }
    // `Mob.checkDespawn` stops at `isPersistenceRequired`: name tags, leashes and the flag.
    let named_or_leashed = store
        .data(key)
        .is_some_and(|data| data.custom_name.is_some() || mob.leash.is_some());
    if !mob.despawns || mob.persistent || named_or_leashed {
        return false;
    }
    // `Entity.distanceToSqr` is three-dimensional, and the instant-despawn distance is the
    // category's (`MobCategory.getDespawnDistance`: 64 for water ambient, else 128).
    let at = store.pos(key).unwrap_or_default();
    let nearest = players
        .iter()
        .map(|player| {
            let dx = player.x - at.x;
            let dy = player.y - at.y;
            let dz = player.z - at.z;
            dx * dx + dy * dy + dz * dz
        })
        .fold(f64::INFINITY, f64::min);
    check_despawn_with_nearest_sqr(store, key, nearest, peaceful, rng)
}

/// Same as [`check_despawn`], using a precomputed squared distance to the nearest player
/// (allowing spatial-grid acceleration when hundreds of players are online).
pub fn check_despawn_with_nearest_sqr(
    store: &mut EntityStore,
    key: EntityKey,
    nearest: f64,
    peaceful: bool,
    rng: &mut Rng,
) -> bool {
    let Some(mob) = state(store, key).copied() else {
        return false;
    };
    if mob.is_dead() || !is_mob(store, key) {
        return false;
    }
    if peaceful {
        return mob.kind.is_hostile() && remove(store, key);
    }
    let named_or_leashed = store
        .data(key)
        .is_some_and(|data| data.custom_name.is_some() || mob.leash.is_some());
    if !mob.despawns || mob.persistent || named_or_leashed {
        return false;
    }
    let no_despawn = NO_DESPAWN_DISTANCE * NO_DESPAWN_DISTANCE;
    let despawn = crate::natural::category_of(mob.kind)
        .map_or(DESPAWN_DISTANCE, crate::natural::Category::despawn_distance);
    if nearest > despawn * despawn {
        return remove(store, key);
    }
    if mob.no_action_time > NO_ACTION_TICKS && nearest > no_despawn && rng.next_int(800) == 0 {
        return remove(store, key);
    }
    if nearest < no_despawn
        && let Some(mob) = state_mut(store, key)
    {
        mob.no_action_time = 0;
    }
    false
}

fn remove(store: &mut EntityStore, key: EntityKey) -> bool {
    match store.flags_mut(key) {
        Some(flags) => {
            flags.set(Flags::REMOVED, true);
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spawn(kind: MobKind) -> (EntityStore, EntityKey) {
        let mut store = EntityStore::default();
        let key = store.insert(new_mob(kind, Vec3::new(0.5, 64.0, 0.5), &mut Rng::new(1)));
        (store, key)
    }

    #[test]
    fn kinds_match_the_vanilla_entity_data() {
        assert_eq!(MobKind::Cow.entity_type(), 30);
        for kind in MobKind::ALL {
            assert_eq!(MobKind::from_name(kind.name()), Some(kind));
            assert_eq!(MobKind::from_entity_type(kind.entity_type()), Some(kind));
            assert!(kind.max_health() > 0.0);
            assert!(kind.movement_speed() > 0.0);
            assert_eq!(kind.props().category, "creature");
            assert!(kind.loot_table().starts_with("minecraft:entities/"));
            assert!(!kind.despawns_when_far());
        }
        assert_eq!(MobKind::Cow.max_health(), 10.0);
        assert_eq!(MobKind::Chicken.max_health(), 4.0);
        assert_eq!(MobKind::from_name("villager"), Some(MobKind::Villager));
        assert_eq!(MobKind::Villager.max_health(), 20.0);
        // Vanilla files villagers under `MobCategory.MISC`, not `CREATURE`.
        assert_eq!(MobKind::Villager.props().category, "misc");
    }

    #[test]
    fn a_killer_survives_the_mob_death_tick() {
        let (mut store, key) = spawn(MobKind::Cow);
        let player = uuid::Uuid::from_u128(0xc0ffee);
        credit(&mut store, key, player);
        assert_eq!(hurt(&mut store, key, 100.0, None), Some(Hurt::Died));
        assert_eq!(state(&store, key).unwrap().last_killer, Some(player));
    }

    #[test]
    fn damage_respects_the_hurt_cooldown_and_knocks_back() {
        let (mut store, key) = spawn(MobKind::Cow);
        let from = Vec3::new(-1.0, 64.0, 0.5);
        assert_eq!(
            hurt(&mut store, key, 1.0, Some(from)),
            Some(Hurt::Survived { health: 9.0 })
        );
        // The mob is shoved east, away from the attacker.
        assert!(store.vel(key).unwrap().x > 0.3);
        assert_eq!(hurt(&mut store, key, 1.0, Some(from)), Some(Hurt::Immune));
        for _ in 0..HURT_COOLDOWN {
            tick_clock(&mut store, key);
        }
        assert_eq!(
            hurt(&mut store, key, 2.0, None),
            Some(Hurt::Survived { health: 7.0 })
        );
    }

    #[test]
    fn a_rolled_up_armadillo_takes_half_damage_rounded_down() {
        let (mut store, key) = spawn(MobKind::Armadillo);
        let full = MobKind::Armadillo.max_health();
        let set_state = |store: &mut EntityStore, state: i32| {
            store.data_mut(key).unwrap().metadata.set(
                crate::metadata::armadillo::STATE,
                ferrite_protocol::packets::play::MetaValue::ArmadilloState(state),
            );
        };
        // `Armadillo.hurtServer`: `(amount - 1) / 2` while rolled up (states 1-3).
        set_state(&mut store, 2);
        assert_eq!(
            hurt(&mut store, key, 10.0, None),
            Some(Hurt::Survived { health: full - 4.5 })
        );
        // A hit of one point or less cannot get through the shell at all.
        for _ in 0..HURT_COOLDOWN {
            tick_clock(&mut store, key);
        }
        assert_eq!(hurt(&mut store, key, 1.0, None), Some(Hurt::Immune));
        // Unrolled, the same component of damage lands in full.
        set_state(&mut store, 0);
        for _ in 0..HURT_COOLDOWN {
            tick_clock(&mut store, key);
        }
        assert_eq!(
            hurt(&mut store, key, 5.0, None),
            Some(Hurt::Survived {
                health: full - 4.5 - 5.0
            })
        );
    }

    #[test]
    fn a_burning_mob_takes_one_damage_a_second_and_stops_after_its_time() {
        let mut rng = Rng::new(1);
        let mut store = EntityStore::default();
        let key = store.insert(new_mob(MobKind::Cow, Vec3::new(0.5, 64.0, 0.5), &mut rng));
        ignite(&mut store, key, 100);
        for _ in 0..100 {
            tick_clock(&mut store, key);
        }
        let state = state(&store, key).unwrap();
        assert_eq!(state.fire, 0);
        assert_eq!(state.health, MobKind::Cow.max_health() - 5.0);
    }

    #[test]
    fn lethal_damage_starts_the_death_animation_before_removal() {
        let (mut store, key) = spawn(MobKind::Sheep);
        assert_eq!(
            hurt(&mut store, key, MobKind::Sheep.max_health(), None),
            Some(Hurt::Died)
        );
        // The entity stays for the animation: no removal yet, and no second lethal hit.
        assert!(!store.flags(key).unwrap().has(Flags::REMOVED));
        assert!(is_mob(&store, key));
        assert_eq!(state(&store, key).unwrap().health, 0.0);
        assert_eq!(state(&store, key).unwrap().death_time, 0);
        assert_eq!(hurt(&mut store, key, 1.0, None), None);
        // The countdown removes the mob on its twentieth tick, not before.
        for _ in 1..DEATH_TICKS {
            assert!(!tick_death(&mut store, key));
        }
        assert_eq!(state(&store, key).unwrap().death_time, DEATH_TICKS - 1);
        assert!(tick_death(&mut store, key));
        assert_eq!(state(&store, key).unwrap().death_time, DEATH_TICKS);
        // `/kill` skips the cooldown and the animation.
        let (mut store, key) = spawn(MobKind::Pig);
        assert!(kill(&mut store, key));
        assert!(store.flags(key).unwrap().has(Flags::REMOVED));
        assert!(!kill(&mut store, key));
    }

    #[test]
    fn fall_damage_starts_above_the_safe_distance() {
        let (mut store, key) = spawn(MobKind::Cow);
        assert_eq!(apply_fall_damage(&mut store, key, 3.9), None);
        assert_eq!(
            apply_fall_damage(&mut store, key, 5.5),
            Some(Hurt::Survived { health: 8.0 })
        );
        let (mut store, key) = spawn(MobKind::Cow);
        assert_eq!(apply_fall_damage(&mut store, key, 40.0), Some(Hurt::Died));
    }

    #[test]
    fn a_stronger_hit_inside_the_cooldown_deals_only_the_difference() {
        let (mut store, key) = spawn(MobKind::Cow);
        let full = state(&store, key).unwrap().health;
        assert!(matches!(
            hurt(&mut store, key, 3.0, None),
            Some(Hurt::Survived { .. })
        ));
        // A weaker or equal hit during the cooldown is swallowed.
        assert_eq!(hurt(&mut store, key, 3.0, None), Some(Hurt::Immune));
        assert_eq!(hurt(&mut store, key, 2.0, None), Some(Hurt::Immune));
        // A stronger one lands for the difference only (`LivingEntity.hurtServer`).
        assert!(matches!(
            hurt(&mut store, key, 5.0, None),
            Some(Hurt::Survived { .. })
        ));
        assert_eq!(state(&store, key).unwrap().health, full - 5.0);
        // The window did not restart, so it still ends after the original cooldown.
        for _ in 0..HURT_COOLDOWN {
            tick_clock(&mut store, key);
        }
        assert!(matches!(
            hurt(&mut store, key, 1.0, None),
            Some(Hurt::Survived { .. })
        ));
        assert_eq!(state(&store, key).unwrap().health, full - 6.0);
    }

    #[test]
    fn every_hit_queues_a_hurt_or_death_sound_for_the_region() {
        let (mut store, key) = spawn(MobKind::Creeper);
        hurt(&mut store, key, 1.0, None);
        // The cooldown swallows this one without a sound.
        hurt(&mut store, key, 1.0, None);
        let sounds = store.take_mob_sounds();
        assert_eq!(sounds.len(), 1, "{sounds:?}");
        assert_eq!(sounds[0].kind, MobKind::Creeper);
        assert!(!sounds[0].death);
        let (mut store, key) = spawn(MobKind::Creeper);
        assert_eq!(hurt(&mut store, key, 100.0, None), Some(Hurt::Died));
        let sounds = store.take_mob_sounds();
        assert_eq!(sounds.len(), 1);
        assert!(sounds[0].death, "a lethal hit plays the death sound only");
        assert!(store.take_mob_sounds().is_empty(), "the queue drains");
    }

    #[test]
    fn passive_mobs_persist_until_their_despawn_policy_allows_it() {
        let (mut store, key) = spawn(MobKind::Cow);
        let mut rng = Rng::new(3);
        // Far from every player; animals still persist.
        assert!(!check_despawn(
            &mut store,
            key,
            &[Vec3::new(1000.0, 64.0, 1000.0)],
            false,
            &mut rng
        ));
        // A despawnable kind is removed beyond 128 blocks.
        state_mut(&mut store, key).unwrap().despawns = true;
        assert!(check_despawn(
            &mut store,
            key,
            &[Vec3::new(1000.0, 64.0, 1000.0)],
            false,
            &mut rng
        ));
        assert!(store.flags(key).unwrap().has(Flags::REMOVED));

        // Inside 32 blocks the no-action timer resets and nothing despawns.
        let (mut store, key) = spawn(MobKind::Pig);
        state_mut(&mut store, key).unwrap().despawns = true;
        state_mut(&mut store, key).unwrap().no_action_time = NO_ACTION_TICKS + 1;
        assert!(!check_despawn(
            &mut store,
            key,
            &[Vec3::new(8.0, 64.0, 0.5)],
            false,
            &mut rng
        ));
        assert_eq!(state(&store, key).unwrap().no_action_time, 0);
    }

    #[test]
    fn clocks_advance_and_state_survives_a_region_hand_off() {
        let (mut store, key) = spawn(MobKind::Chicken);
        state_mut(&mut store, key).unwrap().health = 2.0;
        hurt(&mut store, key, 1.0, None);
        tick_clock(&mut store, key);
        assert_eq!(state(&store, key).unwrap().hurt_time, HURT_COOLDOWN - 1);
        assert_eq!(store.data(key).unwrap().tick_count, 1);
        // Walk into another region section: the record carries the living state.
        let pos = store.pos(key).unwrap();
        store.set_pos(key, Vec3::new(pos.x + 400.0, pos.y, pos.z));
        let mut out = store.take_crossing();
        assert_eq!(out.len(), 1);
        let mut other = EntityStore::default();
        other.insert(out.pop().unwrap());
        let key = other.keys()[0];
        let mob = state(&other, key).unwrap();
        assert_eq!(mob.health, 1.0);
        assert_eq!(mob.kind, MobKind::Chicken);
        assert!(other.check_invariants().is_ok());
    }

    #[test]
    fn effects_on_a_mob_apply_instants_store_timed_ones_and_expire() {
        use crate::effect::{Effect, MobEffectInstance};
        let mut store = EntityStore::default();
        let key = store.insert(new_mob(
            MobKind::Cow,
            Vec3::new(8.0, 64.0, 8.0),
            &mut Rng::new(1),
        ));
        state_mut(&mut store, key).unwrap().health = 2.0;
        // Instant health heals at once and is not stored or announced.
        let heal = MobEffectInstance::new(Effect::InstantHealth.id(), 1, 0);
        assert_eq!(add_effect(&mut store, key, heal), None);
        assert_eq!(state(&store, key).unwrap().health, 6.0);
        assert!(store.data(key).unwrap().effects.is_empty());
        // Instant damage hurts through armour-free magic damage.
        let harm = MobEffectInstance::new(Effect::InstantDamage.id(), 1, 0);
        assert_eq!(add_effect(&mut store, key, harm), None);
        assert_eq!(state(&store, key).unwrap().health, 0.0);
        // The lethal effect starts the death animation; removal follows after its countdown.
        assert!(is_mob(&store, key));
        assert!(!store.flags(key).unwrap().has(Flags::REMOVED));
    }

    #[test]
    fn a_timed_effect_is_stored_a_weaker_one_is_kept_out_and_it_expires() {
        use crate::effect::{Effect, MobEffectInstance};
        let mut store = EntityStore::default();
        let key = store.insert(new_mob(
            MobKind::Cow,
            Vec3::new(8.0, 64.0, 8.0),
            &mut Rng::new(1),
        ));
        let strong = MobEffectInstance::new(Effect::Speed.id(), 3, 1);
        assert_eq!(add_effect(&mut store, key, strong), Some(strong));
        let weak = MobEffectInstance::new(Effect::Speed.id(), 100, 0);
        assert_eq!(add_effect(&mut store, key, weak), None);
        assert_eq!(store.data(key).unwrap().effects.level(Effect::Speed), 2);
        assert!(tick_effects(&mut store, key).is_empty());
        assert!(tick_effects(&mut store, key).is_empty());
        let expired = tick_effects(&mut store, key);
        assert_eq!(
            expired,
            vec![MobEffectInstance {
                duration: 0,
                ..strong
            }]
        );
        assert!(store.data(key).unwrap().effects.is_empty());
    }

    #[test]
    fn poison_stops_at_half_a_heart_and_regeneration_stops_at_full_health() {
        use crate::effect::{Effect, MobEffectInstance};
        let mut store = EntityStore::default();
        let key = store.insert(new_mob(
            MobKind::Cow,
            Vec3::new(8.0, 64.0, 8.0),
            &mut Rng::new(1),
        ));
        state_mut(&mut store, key).unwrap().health = 1.0;
        add_effect(
            &mut store,
            key,
            MobEffectInstance::new(Effect::Poison.id(), 25, 0),
        );
        for _ in 0..25 {
            tick_effects(&mut store, key);
        }
        assert_eq!(state(&store, key).unwrap().health, 1.0);
        add_effect(
            &mut store,
            key,
            MobEffectInstance::new(Effect::Regeneration.id(), 50, 0),
        );
        for _ in 0..50 {
            tick_effects(&mut store, key);
        }
        assert_eq!(state(&store, key).unwrap().health, 2.0);
    }

    #[test]
    fn all_39_mob_kinds_resolve_and_zombie_conversion_and_piglin_pack_alert_work() {
        for kind in MobKind::ALL_MOBS {
            assert_eq!(MobKind::from_name(kind.name()), Some(kind));
            assert_eq!(MobKind::from_entity_type(kind.entity_type()), Some(kind));
            assert!(kind.max_health() > 0.0);
            let (store, key) = spawn(kind);
            assert!(is_mob(&store, key));
        }

        let (mut store, zkey) = spawn(MobKind::Zombie);
        state_mut(&mut store, zkey).unwrap().health = 12.0;
        assert_eq!(
            convert_submerged_zombie(&mut store, zkey),
            Some(MobKind::Drowned)
        );
        assert_eq!(state(&store, zkey).unwrap().kind, MobKind::Drowned);
        assert_eq!(state(&store, zkey).unwrap().health, 12.0);
        assert_eq!(
            store.data(zkey).unwrap().kind,
            MobKind::Drowned.entity_type()
        );

        let (mut store, hkey) = spawn(MobKind::Husk);
        assert_eq!(
            convert_submerged_zombie(&mut store, hkey),
            Some(MobKind::Zombie)
        );
        assert_eq!(state(&store, hkey).unwrap().kind, MobKind::Zombie);

        let mut store = EntityStore::default();
        let mut rng = Rng::new(5);
        let p1 = store.insert(new_mob(
            MobKind::ZombifiedPiglin,
            Vec3::new(0.0, 64.0, 0.0),
            &mut rng,
        ));
        let p2 = store.insert(new_mob(
            MobKind::ZombifiedPiglin,
            Vec3::new(5.0, 64.0, 0.0),
            &mut rng,
        ));
        let attacker = uuid::Uuid::from_u128(0xBEEF);
        assert!(retaliate(&mut store, p1, attacker));
        assert_eq!(state(&store, p1).unwrap().target, Some(attacker));
        assert_eq!(state(&store, p2).unwrap().target, Some(attacker));
        assert!((400..=780).contains(&state(&store, p2).unwrap().anger));
    }

    #[test]
    fn retaliation_anger_follows_each_mobs_vanilla_duration() {
        let mut rng = Rng::new(7);
        let mut store = EntityStore::new(4);
        let attacker = uuid::Uuid::from_u128(0xBEEF);
        let mut spread = std::collections::HashSet::new();
        for i in 0..40 {
            let at = Vec3::new(f64::from(i) * 40.0, 64.0, 0.0);
            for kind in [
                MobKind::Wolf,
                MobKind::Bee,
                MobKind::IronGolem,
                MobKind::ZombifiedPiglin,
                MobKind::PolarBear,
            ] {
                let key = store.insert(new_mob(kind, at, &mut rng));
                assert!(retaliate(&mut store, key, attacker), "{kind:?}");
                let anger = state(&store, key).unwrap().anger;
                assert!(
                    (400..=780).contains(&anger),
                    "{kind:?} anger lasts 400 to 780 ticks, got {anger}"
                );
                spread.insert(anger);
            }
        }
        assert!(spread.len() > 20, "the anger time is drawn, not fixed");
        let piglin = store.insert(new_mob(
            MobKind::Piglin,
            Vec3::new(0.0, 64.0, 9.0),
            &mut rng,
        ));
        assert!(retaliate(&mut store, piglin, attacker));
        assert_eq!(state(&store, piglin).unwrap().anger, PIGLIN_ANGER_TICKS);
    }

    #[test]
    fn universal_anger_hunts_the_nearest_player_instead_of_the_attacker() {
        let mut store = EntityStore::default();
        let mut rng = Rng::new(5);
        let piglin = store.insert(new_mob(
            MobKind::ZombifiedPiglin,
            Vec3::new(10.5, 64.0, 0.5),
            &mut rng,
        ));
        let attacker = uuid::Uuid::from_u128(1);
        let bystander = uuid::Uuid::from_u128(2);
        let far = uuid::Uuid::from_u128(3);
        let players = [
            (attacker, Vec3::new(0.5, 64.0, 0.5)),
            (bystander, Vec3::new(14.5, 64.0, 0.5)),
            (far, Vec3::new(40.5, 64.0, 0.5)),
        ];
        assert!(retaliate_with(&mut store, piglin, attacker, true, &players));
        assert_eq!(
            state(&store, piglin).unwrap().target,
            Some(bystander),
            "universal anger attacks a nearby player, not only the attacker"
        );

        // Without the rule only the attacker is hunted.
        let mut plain = EntityStore::default();
        let piglin = plain.insert(new_mob(
            MobKind::ZombifiedPiglin,
            Vec3::new(10.5, 64.0, 0.5),
            &mut rng,
        ));
        assert!(retaliate_with(
            &mut plain, piglin, attacker, false, &players
        ));
        assert_eq!(state(&plain, piglin).unwrap().target, Some(attacker));

        // The rule never makes a mob that cannot retaliate (a tamed wolf) angry.
        let wolf = plain.insert(new_mob(MobKind::Wolf, Vec3::new(10.5, 64.0, 0.5), &mut rng));
        state_mut(&mut plain, wolf).unwrap().owner = Some(attacker);
        assert!(!retaliate_with(&mut plain, wolf, attacker, true, &players));
        assert_eq!(state(&plain, wolf).unwrap().target, None);
    }

    /// `Zombie.populateDefaultEquipmentSlots`: 5% on Hard and 1% otherwise to carry an iron
    /// sword, iron spear or iron shovel (1:1:4); Husk and ZombieVillager inherit it, Drowned and
    /// ZombifiedPiglin do not.
    #[test]
    fn zombie_family_weapon_roll_matches_vanilla_odds_and_inheritance() {
        let sword = ferrite_item::item_id("minecraft:iron_sword").unwrap();
        let spear = ferrite_item::item_id("minecraft:iron_spear").unwrap();
        let shovel = ferrite_item::item_id("minecraft:iron_shovel").unwrap();
        let mut rng = Rng::new(2026);
        let tally = |kind: MobKind, hard: bool, rng: &mut Rng| {
            let (mut armed, mut swords, mut spears, mut shovels) = (0, 0, 0, 0);
            for _ in 0..4000 {
                let rec = new_mob_with_difficulty(kind, Vec3::new(0.5, 64.0, 0.5), rng, hard);
                let main = rec.data.mob.unwrap().equipment[MAIN_HAND as usize];
                if main == 0 {
                    continue;
                }
                armed += 1;
                if main == sword {
                    swords += 1;
                } else if main == spear {
                    spears += 1;
                } else if main == shovel {
                    shovels += 1;
                }
                // Anything else is a subclass's own weapon (Drowned trident, Zombified Piglin
                // sword), which is not this roll.
            }
            (armed, swords, spears, shovels)
        };
        for kind in [MobKind::Zombie, MobKind::Husk, MobKind::ZombieVillager] {
            let (hard, swords, spears, shovels) = tally(kind, true, &mut rng);
            // 5% of 4000 = 200 expected; the split is 1:1:4.
            assert!((130..270).contains(&hard), "{kind:?} hard armed={hard}");
            assert!(
                swords > 5 && spears > 5,
                "{kind:?} swords={swords} spears={spears}"
            );
            assert!(
                shovels > swords && shovels > spears,
                "{kind:?} shovels={shovels}"
            );
            let (normal, ..) = tally(kind, false, &mut rng);
            // 1% of 4000 = 40 expected.
            assert!((10..90).contains(&normal), "{kind:?} normal armed={normal}");
        }
        for kind in [MobKind::Drowned, MobKind::ZombifiedPiglin] {
            let (_, swords, spears, shovels) = tally(kind, true, &mut rng);
            assert_eq!(
                swords + spears + shovels,
                0,
                "{kind:?} must not use the Zombie weapon roll"
            );
        }
    }

    /// `Mob.populateDefaultEquipmentSlots`: no armor at multiplier 0, about 15% at 1, the helmet
    /// first, only the zombie family, and every piece comes from the 26.3 tier table.
    #[test]
    fn default_armor_roll_scales_with_the_special_multiplier() {
        use crate::EquipmentSlot::{Chest, Feet, Head, Legs};
        let mut rng = Rng::new(7);
        let materials = [
            "leather",
            "copper",
            "golden",
            "chainmail",
            "iron",
            "diamond",
        ];
        let roll = |kind: MobKind, special: f32, rng: &mut Rng| {
            let mut data =
                new_mob_with_difficulty(kind, Vec3::new(0.5, 64.0, 0.5), rng, false).data;
            apply_default_armor(&mut data, rng, false, special);
            data
        };
        let worn = |data: &EntityData| {
            [Head, Chest, Legs, Feet].map(|slot| data.equipment.get(slot).and_then(|s| s.name()))
        };
        let (mut armored, mut four) = (0, 0);
        for _ in 0..4000 {
            assert!(
                worn(&roll(MobKind::Zombie, 0.0, &mut rng))
                    .iter()
                    .all(Option::is_none),
                "multiplier 0 never arms"
            );
            let pieces = worn(&roll(MobKind::Zombie, 1.0, &mut rng));
            if pieces.iter().any(Option::is_some) {
                armored += 1;
                assert!(pieces[0].is_some(), "the helmet is filled first");
                if pieces.iter().all(Option::is_some) {
                    four += 1;
                }
                // Every worn piece comes from the 26.3 tier table, in the right slot.
                for (piece, name) in ["helmet", "chestplate", "leggings", "boots"]
                    .iter()
                    .zip(pieces)
                {
                    if let Some(name) = name {
                        assert!(
                            materials
                                .iter()
                                .any(|m| name == format!("minecraft:{m}_{piece}")),
                            "unexpected {name} in the {piece} slot"
                        );
                    }
                }
            }
        }
        // 15% of 4000 = 600 expected.
        assert!((480..720).contains(&armored), "armored={armored}");
        assert!(four > 0 && four < armored, "four={four} armored={armored}");
        for kind in [MobKind::Skeleton, MobKind::Creeper, MobKind::Drowned] {
            for _ in 0..500 {
                assert!(worn(&roll(kind, 1.0, &mut rng)).iter().all(Option::is_none));
            }
        }
    }

    #[test]
    fn piglin_spawn_tables_pack_alert_and_blaze_witch_resistances() {
        use ferrite_protocol::packets::play::MetaValue;

        let mut rng = Rng::new(77);
        let mut babies = 0;
        let mut crossbows = 0;
        let mut swords = 0;
        let mut spears = 0;
        let mut armored = 0;
        let crossbow_id = ferrite_item::item_id("minecraft:crossbow").unwrap();
        let sword_id = ferrite_item::item_id("minecraft:golden_sword").unwrap();
        let spear_id = ferrite_item::item_id("minecraft:golden_spear").unwrap();

        for _ in 0..100 {
            let rec = new_mob(MobKind::Piglin, Vec3::new(0.5, 64.0, 0.5), &mut rng);
            let s = rec.data.mob.unwrap();
            if s.age < 0 {
                babies += 1;
                assert_eq!(s.age, PIGLIN_BABY_AGE);
                assert_eq!(s.equipment[MAIN_HAND as usize], 0);
                assert_eq!(
                    rec.data.metadata.get(PIGLIN_BABY_INDEX),
                    Some(&MetaValue::Boolean(true))
                );
            } else {
                let main = s.equipment[MAIN_HAND as usize];
                if main == crossbow_id {
                    crossbows += 1;
                } else if main == sword_id {
                    swords += 1;
                } else if main == spear_id {
                    spears += 1;
                } else {
                    panic!("unexpected piglin mainhand item id {main}");
                }
                if s.equipment[2..].iter().any(|&id| id != 0) {
                    armored += 1;
                }
            }
        }
        assert!(babies > 5 && babies < 40, "babies={babies}");
        assert!(crossbows > 15 && swords > 10 && spears >= 1);
        assert!(armored > 5, "armored={armored}");

        // Piglin pack alert + 600-tick anger duration.
        let mut store = EntityStore::default();
        let p1 = store.insert(new_mob(
            MobKind::Piglin,
            Vec3::new(0.5, 64.0, 0.5),
            &mut rng,
        ));
        let p2 = store.insert(new_mob(
            MobKind::Piglin,
            Vec3::new(8.5, 64.0, 0.5),
            &mut rng,
        ));
        let far = store.insert(new_mob(
            MobKind::Piglin,
            Vec3::new(25.5, 64.0, 0.5),
            &mut rng,
        ));
        let attacker = uuid::Uuid::from_u128(0xF161u128);
        assert!(retaliate(&mut store, p1, attacker));
        assert_eq!(state(&store, p1).unwrap().anger, PIGLIN_ANGER_TICKS);
        assert_eq!(state(&store, p2).unwrap().target, Some(attacker));
        assert_eq!(state(&store, p2).unwrap().anger, PIGLIN_ANGER_TICKS);
        assert_eq!(state(&store, far).unwrap().target, None);

        // Blaze immunity to fire ignition & fall damage + charged flag sync.
        let blaze = store.insert(new_mob(MobKind::Blaze, Vec3::new(0.5, 64.0, 0.5), &mut rng));
        ignite(&mut store, blaze, 100);
        assert_eq!(state(&store, blaze).unwrap().fire, 0);
        assert!(apply_fall_damage(&mut store, blaze, 20.0).is_none());
        state_mut(&mut store, blaze).unwrap().charged = true;
        sync_state_metadata(store.data_mut(blaze).unwrap());
        assert_eq!(
            store.data(blaze).unwrap().metadata.get(BLAZE_FLAGS_INDEX),
            Some(&MetaValue::Byte(BLAZE_FLAG_ON_FIRE))
        );

        // Witch 85% resistance to InstantDamage / Poison + using_item sync.
        let witch = store.insert(new_mob(MobKind::Witch, Vec3::new(0.5, 64.0, 0.5), &mut rng));
        let start_hp = state(&store, witch).unwrap().health;
        apply_instant_scaled(
            &mut store,
            witch,
            crate::effect::MobEffectInstance::new(crate::effect::Effect::InstantDamage.id(), 1, 0),
            1.0,
        );
        let dmg_taken = start_hp - state(&store, witch).unwrap().health;
        assert!(
            (dmg_taken - 6.0 * WITCH_MAGIC_DAMAGE_SCALE).abs() < 1e-4,
            "expected 85% magic reduction (0.9 dmg), got {dmg_taken}"
        );
        state_mut(&mut store, witch).unwrap().using_item = true;
        sync_state_metadata(store.data_mut(witch).unwrap());
        assert_eq!(
            store
                .data(witch)
                .unwrap()
                .metadata
                .get(WITCH_USING_ITEM_INDEX),
            Some(&MetaValue::Boolean(true))
        );
    }

    #[test]
    fn per_mob_flags_and_sound_variants_sync_from_state() {
        use ferrite_protocol::packets::play::MetaValue;
        let mut store = EntityStore::default();
        let mut rng = Rng::new(123);

        let goat = store.insert(new_mob(MobKind::Goat, Vec3::new(0.5, 64.0, 0.5), &mut rng));
        {
            let state = state_mut(&mut store, goat).unwrap();
            state.screaming = true;
            state.has_left_horn = false;
            state.has_right_horn = true;
        }
        sync_state_metadata(store.data_mut(goat).unwrap());
        let metadata = &store.data(goat).unwrap().metadata;
        assert_eq!(
            metadata.get(crate::metadata::goat::IS_SCREAMING),
            Some(&MetaValue::Boolean(true))
        );
        assert_eq!(
            metadata.get(crate::metadata::goat::HAS_LEFT_HORN),
            Some(&MetaValue::Boolean(false))
        );
        assert_eq!(
            metadata.get(crate::metadata::goat::HAS_RIGHT_HORN),
            Some(&MetaValue::Boolean(true))
        );

        let fox = store.insert(new_mob(MobKind::Fox, Vec3::new(1.5, 64.0, 0.5), &mut rng));
        let first = uuid::Uuid::from_u128(0x11);
        let second = uuid::Uuid::from_u128(0x22);
        {
            let state = state_mut(&mut store, fox).unwrap();
            state.sitting = true;
            state.fox_crouching = true;
            state.fox_sleeping = true;
            state.trusted = [Some(first), Some(second)];
        }
        sync_state_metadata(store.data_mut(fox).unwrap());
        let metadata = &store.data(fox).unwrap().metadata;
        assert_eq!(
            metadata.get(crate::metadata::fox::FLAGS),
            Some(&MetaValue::Byte(
                (crate::metadata::fox::FLAG_SITTING
                    | crate::metadata::fox::FLAG_CROUCHING
                    | crate::metadata::fox::FLAG_SLEEPING) as i8
            ))
        );
        assert_eq!(
            metadata.get(crate::metadata::fox::TRUSTED_0),
            Some(&MetaValue::OptionalUuid(Some(first)))
        );
        assert_eq!(
            metadata.get(crate::metadata::fox::TRUSTED_1),
            Some(&MetaValue::OptionalUuid(Some(second)))
        );

        let golem = store.insert(new_mob(
            MobKind::IronGolem,
            Vec3::new(2.5, 64.0, 0.5),
            &mut rng,
        ));
        state_mut(&mut store, golem).unwrap().player_created = true;
        sync_state_metadata(store.data_mut(golem).unwrap());
        assert_eq!(
            store
                .data(golem)
                .unwrap()
                .metadata
                .get(crate::metadata::iron_golem::FLAGS),
            Some(&MetaValue::Byte(
                crate::metadata::iron_golem::FLAG_PLAYER_CREATED
            ))
        );

        let piglin = store.insert(new_mob(
            MobKind::Piglin,
            Vec3::new(3.5, 64.0, 0.5),
            &mut rng,
        ));
        {
            let state = state_mut(&mut store, piglin).unwrap();
            state.charging_crossbow = true;
            state.dancing = true;
        }
        sync_state_metadata(store.data_mut(piglin).unwrap());
        let metadata = &store.data(piglin).unwrap().metadata;
        assert_eq!(
            metadata.get(crate::metadata::piglin::CHARGING_CROSSBOW),
            Some(&MetaValue::Boolean(true))
        );
        assert_eq!(
            metadata.get(crate::metadata::piglin::DANCING),
            Some(&MetaValue::Boolean(true))
        );

        let witch = store.insert(new_mob(MobKind::Witch, Vec3::new(3.5, 64.0, 1.5), &mut rng));
        {
            let state = state_mut(&mut store, witch).unwrap();
            state.using_item = true;
            state.celebrating = true;
        }
        sync_state_metadata(store.data_mut(witch).unwrap());
        let metadata = &store.data(witch).unwrap().metadata;
        assert_eq!(
            metadata.get(crate::metadata::witch::USING_ITEM),
            Some(&MetaValue::Boolean(true))
        );
        assert_eq!(
            metadata.get(crate::metadata::witch::CELEBRATING),
            Some(&MetaValue::Boolean(true))
        );

        let cow = store.insert(new_mob(MobKind::Cow, Vec3::new(4.5, 64.0, 0.5), &mut rng));
        state_mut(&mut store, cow).unwrap().sound_variant = Some(1);
        sync_state_metadata(store.data_mut(cow).unwrap());
        assert_eq!(
            store
                .data(cow)
                .unwrap()
                .metadata
                .get(crate::metadata::animal_variant::COW_SOUND_VARIANT),
            Some(&MetaValue::CowSoundVariant(1))
        );

        let wolf = store.insert(new_mob(MobKind::Wolf, Vec3::new(5.5, 64.0, 0.5), &mut rng));
        state_mut(&mut store, wolf).unwrap().sound_variant = Some(6);
        sync_state_metadata(store.data_mut(wolf).unwrap());
        assert_eq!(
            store
                .data(wolf)
                .unwrap()
                .metadata
                .get(crate::metadata::animal_variant::WOLF_SOUND_VARIANT),
            Some(&MetaValue::WolfSoundVariant(6))
        );
    }

    #[test]
    fn custom_name_metadata_and_piglin_zombification_and_hard_door_break() {
        use ferrite_protocol::packets::play::MetaValue;
        let mut rng = Rng::new(42);
        for _ in 0..200 {
            let z = new_mob_with_difficulty(MobKind::Zombie, Vec3::ZERO, &mut rng, false);
            assert!(!z.data.mob.unwrap().can_break_doors);
        }

        let mut store = EntityStore::new(4);
        let mut record = new_mob(MobKind::Piglin, Vec3::new(1.5, 64.0, 2.5), &mut rng);
        record.data.custom_name = Some("Barterer".into());
        sync_state_metadata(&mut record.data);
        let key = store.insert(record);

        assert_eq!(
            store
                .data(key)
                .unwrap()
                .metadata
                .get(crate::metadata::base::CUSTOM_NAME),
            Some(&MetaValue::OptionalText(Some(
                ferrite_protocol::types::NetworkText::Plain("Barterer".into())
            )))
        );

        // Immune piglin never advances conversion timer; nether resets it.
        state_mut(&mut store, key).unwrap().immune_to_zombification = true;
        sync_state_metadata(store.data_mut(key).unwrap());
        assert_eq!(
            store
                .data(key)
                .unwrap()
                .metadata
                .get(crate::metadata::piglin::IMMUNE_TO_ZOMBIFICATION),
            Some(&MetaValue::Boolean(true))
        );
        assert!(!tick_piglin_zombification(&mut store, key, false));
        assert_eq!(state(&store, key).unwrap().time_in_overworld, 0);

        state_mut(&mut store, key).unwrap().immune_to_zombification = false;
        assert!(!tick_piglin_zombification(&mut store, key, false));
        assert_eq!(state(&store, key).unwrap().time_in_overworld, 1);
        assert!(!tick_piglin_zombification(&mut store, key, true));
        assert_eq!(state(&store, key).unwrap().time_in_overworld, 0);

        for _ in 0..PIGLIN_ZOMBIFICATION_TICKS {
            assert!(!tick_piglin_zombification(&mut store, key, false));
        }
        assert!(tick_piglin_zombification(&mut store, key, false));
        assert_eq!(
            convert_zombified_piglin(&mut store, key),
            Some(MobKind::ZombifiedPiglin)
        );

        let converted = store.data(key).unwrap();
        assert_eq!(converted.mob.unwrap().kind, MobKind::ZombifiedPiglin);
        assert!(converted.piglin_inventory.is_none());
        assert_eq!(converted.custom_name.as_deref(), Some("Barterer"));
        assert!(converted.effects.has(crate::effect::Effect::Nausea));
        assert_eq!(
            converted.metadata.get(ZOMBIE_SPECIAL_TYPE_INDEX),
            Some(&MetaValue::Int(0))
        );
        assert!(converted.metadata.get(19).is_none());
    }

    #[test]
    fn undead_mobs_invert_instant_heal_harm_and_ignore_poison_regen() {
        use crate::effect::{Effect, MobEffectInstance};
        let mut store = EntityStore::default();
        let mut rng = Rng::new(1);
        let zombie = store.insert(new_mob(MobKind::Zombie, Vec3::ZERO, &mut rng));
        assert!(
            add_effect(
                &mut store,
                zombie,
                MobEffectInstance::new(Effect::Poison.id(), 100, 0)
            )
            .is_none()
        );
        assert!(
            add_effect(
                &mut store,
                zombie,
                MobEffectInstance::new(Effect::Regeneration.id(), 100, 0)
            )
            .is_none()
        );
        assert!(store.data(zombie).unwrap().effects.is_empty());
        // Instant Health damages undead (6 HP for amp 0).
        add_effect(
            &mut store,
            zombie,
            MobEffectInstance::new(Effect::InstantHealth.id(), 1, 0),
        );
        assert!((state(&store, zombie).unwrap().health - 14.0).abs() < 1e-5);
        // Instant Damage heals undead (+4 HP for amp 0).
        add_effect(
            &mut store,
            zombie,
            MobEffectInstance::new(Effect::InstantDamage.id(), 1, 0),
        );
        assert!((state(&store, zombie).unwrap().health - 18.0).abs() < 1e-5);
    }

    #[test]
    fn knockback_respects_mob_resistance_and_armor_toughness_reduces_damage() {
        let mut store = EntityStore::default();
        let mut rng = Rng::new(2);
        let golem = store.insert(new_mob(
            MobKind::IronGolem,
            Vec3::new(5.0, 64.0, 0.0),
            &mut rng,
        ));
        store.flags_mut(golem).unwrap().set(Flags::ON_GROUND, true);
        knockback(&mut store, golem, Vec3::new(0.0, 64.0, 0.0));
        assert_eq!(store.vel(golem).unwrap(), Vec3::ZERO);

        let zombie = store.insert(new_mob(MobKind::Zombie, Vec3::ZERO, &mut rng));
        for (slot, name) in [
            (crate::EquipmentSlot::Head, "minecraft:diamond_helmet"),
            (crate::EquipmentSlot::Chest, "minecraft:diamond_chestplate"),
            (crate::EquipmentSlot::Legs, "minecraft:diamond_leggings"),
            (crate::EquipmentSlot::Feet, "minecraft:diamond_boots"),
        ] {
            set_equipment_stack(
                &mut store,
                zombie,
                slot,
                ferrite_item::ItemStack::from_name(name),
            );
        }
        // Full diamond armor (20 defense, 8 toughness) on a 10 HP hit leaves > 16 HP.
        hurt(&mut store, zombie, 10.0, None);
        assert!(state(&store, zombie).unwrap().health > 16.0);
    }

    #[test]
    fn shulker_closed_shell_grants_20_armor_and_innate_mob_armor_applies() {
        let mut store = EntityStore::default();
        let mut rng = Rng::new(7);
        let closed = store.insert(new_mob(MobKind::Shulker, Vec3::ZERO, &mut rng));
        let open = store.insert(new_mob(MobKind::Shulker, Vec3::ZERO, &mut rng));
        store.data_mut(open).unwrap().metadata.set(
            crate::metadata::shulker::PEEK,
            ferrite_protocol::packets::play::MetaValue::Byte(30),
        );

        let closed_before = state(&store, closed).unwrap().health;
        let open_before = state(&store, open).unwrap().health;
        hurt(&mut store, closed, 10.0, None);
        hurt(&mut store, open, 10.0, None);
        let closed_dmg = closed_before - state(&store, closed).unwrap().health;
        let open_dmg = open_before - state(&store, open).unwrap().health;
        assert!(
            closed_dmg < open_dmg * 0.5,
            "closed shulker ({closed_dmg}) should take far less damage than open ({open_dmg})"
        );
        assert!((open_dmg - 10.0).abs() < 0.01);

        let zombie = store.insert(new_mob(MobKind::Zombie, Vec3::ZERO, &mut rng));
        let z_before = state(&store, zombie).unwrap().health;
        hurt(&mut store, zombie, 10.0, None);
        assert!(
            z_before - state(&store, zombie).unwrap().health < 10.0,
            "zombie natural +2 armor should reduce incoming damage"
        );
    }
}

#[cfg(test)]
mod projectile_metadata_tests {
    use super::*;
    use crate::arrow::Kind;
    use ferrite_protocol::packets::play::MetaValue;

    #[test]
    fn syncing_a_thrown_item_keeps_the_item_at_index_eight() {
        for kind in [
            Kind::Snowball,
            Kind::Egg,
            Kind::EnderPearl,
            Kind::SplashPotion,
        ] {
            let name = match kind {
                Kind::Snowball => "minecraft:snowball",
                Kind::Egg => "minecraft:egg",
                Kind::EnderPearl => "minecraft:ender_pearl",
                _ => "minecraft:splash_potion",
            };
            let mut data =
                crate::arrow::new_arrow(Vec3::ZERO, Vec3::ZERO, 2.0, None, &mut Rng::new(1)).data;
            data.kind = ferrite_data::entity_props::by_name(name).unwrap().id;
            crate::arrow::define_projectile_metadata(&mut data.metadata, kind, false);
            sync_state_metadata(&mut data);
            assert!(
                matches!(
                    data.metadata.get(crate::metadata::thrown::ITEM),
                    Some(MetaValue::ItemStack(_))
                ),
                "{name}"
            );
        }
    }
}
