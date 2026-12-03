//! Particle option data: what `ParticleTypes.STREAM_CODEC` writes after a particle's registry
//! id. Which layout follows the id is fixed by the 26.3 registry (`ParticleTypes`): most types
//! carry nothing, the rest one of the shapes in [`ParticleData`].

use crate::codec::{Decode, DecodeError, Encode, VarInt};

/// `minecraft:block`, `block_marker`, `falling_dust`, `dust_pillar` and `block_crumble`.
const BLOCK: [i32; 5] = [1, 2, 36, 121, 125];
/// `minecraft:geyser` and `geyser_plume`.
const GEYSER: [i32; 2] = [7, 10];
/// `minecraft:geyser_base` and `geyser_poof`.
const GEYSER_BASE: [i32; 2] = [8, 9];
/// `minecraft:dragon_breath`.
const DRAGON_BREATH: i32 = 15;
/// `minecraft:dust`.
const DUST: i32 = 21;
/// `minecraft:dust_color_transition`.
const DUST_TRANSITION: i32 = 22;
/// `minecraft:effect` and `instant_effect`.
const SPELL: [i32; 2] = [23, 56];
/// `minecraft:entity_effect`, `tinted_leaves` and `flash`.
const COLOR: [i32; 3] = [28, 46, 52];
/// `minecraft:sculk_charge`.
const SCULK_CHARGE: i32 = 48;
/// `minecraft:item`.
const ITEM: i32 = 57;
/// `minecraft:vibration`.
const VIBRATION: i32 = 58;
/// `minecraft:trail`.
const TRAIL: i32 = 59;
/// `minecraft:shriek`.
const SHRIEK: i32 = 115;

/// Where a vibration particle flies to (`PositionSource.STREAM_CODEC`: the source type id, then
/// that type's data).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VibrationTarget {
    /// `minecraft:block` (type 0): a packed block position.
    Block(i64),
    /// `minecraft:entity` (type 1): the entity network id and the height offset.
    Entity { id: i32, y_offset: f32 },
}

/// The option data of one particle.
#[derive(Debug, Clone, PartialEq)]
pub enum ParticleData {
    /// A particle with no options.
    None,
    /// `BlockParticleOption`: a block state id.
    Block { state: i32 },
    /// `DustParticleOptions`: an RGB colour and a scale.
    Dust { color: i32, scale: f32 },
    /// `DustColorTransitionOptions`: from and to colours and a scale.
    DustTransition { from: i32, to: i32, scale: f32 },
    /// `ColorParticleOption`: an ARGB colour.
    Color { argb: i32 },
    /// `SpellParticleOption`: a colour and a power.
    Spell { color: i32, power: f32 },
    /// `PowerParticleOption`.
    Power { power: f32 },
    /// `GeyserParticleOptions`.
    Geyser { water_blocks: i32 },
    /// `GeyserBaseParticleOptions`.
    GeyserBase {
        water_blocks: i32,
        burst_impulse_base: f32,
    },
    /// `SculkChargeParticleOptions`: the roll in radians.
    SculkCharge { roll: f32 },
    /// `ShriekParticleOption`: delay in ticks.
    Shriek { delay: i32 },
    /// `ItemParticleOption`: an item template (item id, count, an empty component patch).
    Item { item: i32, count: i32 },
    /// `VibrationParticleOption`: where it flies to and the arrival time in ticks.
    Vibration {
        target: VibrationTarget,
        arrival_ticks: i32,
    },
    /// `TrailParticleOption`: target position, colour and duration.
    Trail {
        target: [f64; 3],
        color: i32,
        duration: i32,
    },
}

impl ParticleData {
    /// Whether particle type `id` carries option data.
    pub fn has_options(id: i32) -> bool {
        BLOCK.contains(&id)
            || GEYSER.contains(&id)
            || GEYSER_BASE.contains(&id)
            || SPELL.contains(&id)
            || COLOR.contains(&id)
            || [
                DRAGON_BREATH,
                DUST,
                DUST_TRANSITION,
                SCULK_CHARGE,
                ITEM,
                VIBRATION,
                TRAIL,
                SHRIEK,
            ]
            .contains(&id)
    }

    /// Whether this data is the shape particle type `id` carries.
    pub fn fits(&self, id: i32) -> bool {
        match self {
            Self::None => !Self::has_options(id),
            Self::Block { .. } => BLOCK.contains(&id),
            Self::Dust { .. } => id == DUST,
            Self::DustTransition { .. } => id == DUST_TRANSITION,
            Self::Color { .. } => COLOR.contains(&id),
            Self::Spell { .. } => SPELL.contains(&id),
            Self::Power { .. } => id == DRAGON_BREATH,
            Self::Geyser { .. } => GEYSER.contains(&id),
            Self::GeyserBase { .. } => GEYSER_BASE.contains(&id),
            Self::SculkCharge { .. } => id == SCULK_CHARGE,
            Self::Shriek { .. } => id == SHRIEK,
            Self::Item { .. } => id == ITEM,
            Self::Vibration { .. } => id == VIBRATION,
            Self::Trail { .. } => id == TRAIL,
        }
    }

    /// Reads the option data particle type `id` carries.
    pub fn decode_for(id: i32, buf: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(if BLOCK.contains(&id) {
            Self::Block {
                state: VarInt::decode(buf)?.0,
            }
        } else if GEYSER.contains(&id) {
            Self::Geyser {
                water_blocks: i32::decode(buf)?,
            }
        } else if GEYSER_BASE.contains(&id) {
            Self::GeyserBase {
                water_blocks: i32::decode(buf)?,
                burst_impulse_base: f32::decode(buf)?,
            }
        } else if SPELL.contains(&id) {
            Self::Spell {
                color: i32::decode(buf)?,
                power: f32::decode(buf)?,
            }
        } else if COLOR.contains(&id) {
            Self::Color {
                argb: i32::decode(buf)?,
            }
        } else {
            match id {
                DRAGON_BREATH => Self::Power {
                    power: f32::decode(buf)?,
                },
                DUST => Self::Dust {
                    color: i32::decode(buf)?,
                    scale: f32::decode(buf)?,
                },
                DUST_TRANSITION => Self::DustTransition {
                    from: i32::decode(buf)?,
                    to: i32::decode(buf)?,
                    scale: f32::decode(buf)?,
                },
                SCULK_CHARGE => Self::SculkCharge {
                    roll: f32::decode(buf)?,
                },
                SHRIEK => Self::Shriek {
                    delay: VarInt::decode(buf)?.0,
                },
                ITEM => {
                    let item = VarInt::decode(buf)?.0;
                    let count = VarInt::decode(buf)?.0;
                    // The `DataComponentPatch`: counts of added and removed components. A patch
                    // with entries needs the item component codecs, which live in `ferrite_item`.
                    if VarInt::decode(buf)?.0 != 0 || VarInt::decode(buf)?.0 != 0 {
                        return Err(DecodeError::Invalid(
                            "item particle component patches are not supported",
                        ));
                    }
                    Self::Item { item, count }
                }
                VIBRATION => {
                    let target = match VarInt::decode(buf)?.0 {
                        0 => VibrationTarget::Block(i64::decode(buf)?),
                        1 => VibrationTarget::Entity {
                            id: VarInt::decode(buf)?.0,
                            y_offset: f32::decode(buf)?,
                        },
                        _ => return Err(DecodeError::Invalid("unknown position source type")),
                    };
                    Self::Vibration {
                        target,
                        arrival_ticks: VarInt::decode(buf)?.0,
                    }
                }
                TRAIL => Self::Trail {
                    target: [f64::decode(buf)?, f64::decode(buf)?, f64::decode(buf)?],
                    color: i32::decode(buf)?,
                    duration: VarInt::decode(buf)?.0,
                },
                _ => Self::None,
            }
        })
    }

    /// Reads the option data and returns it with the bytes it took.
    pub fn decode_raw<'a>(id: i32, buf: &mut &'a [u8]) -> Result<(Self, &'a [u8]), DecodeError> {
        let before: &'a [u8] = buf;
        let data = Self::decode_for(id, buf)?;
        let used = before.len() - buf.len();
        Ok((data, &before[..used]))
    }
}

impl Encode for ParticleData {
    fn encode(&self, out: &mut Vec<u8>) {
        match self {
            Self::None => {}
            Self::Block { state } => VarInt(*state).encode(out),
            Self::Dust { color, scale } => {
                color.encode(out);
                scale.encode(out);
            }
            Self::DustTransition { from, to, scale } => {
                from.encode(out);
                to.encode(out);
                scale.encode(out);
            }
            Self::Color { argb } => argb.encode(out),
            Self::Spell { color, power } => {
                color.encode(out);
                power.encode(out);
            }
            Self::Power { power } => power.encode(out),
            Self::Geyser { water_blocks } => water_blocks.encode(out),
            Self::GeyserBase {
                water_blocks,
                burst_impulse_base,
            } => {
                water_blocks.encode(out);
                burst_impulse_base.encode(out);
            }
            Self::SculkCharge { roll } => roll.encode(out),
            Self::Shriek { delay } => VarInt(*delay).encode(out),
            Self::Item { item, count } => {
                VarInt(*item).encode(out);
                VarInt(*count).encode(out);
                VarInt(0).encode(out);
                VarInt(0).encode(out);
            }
            Self::Vibration {
                target,
                arrival_ticks,
            } => {
                match target {
                    VibrationTarget::Block(pos) => {
                        VarInt(0).encode(out);
                        pos.encode(out);
                    }
                    VibrationTarget::Entity { id, y_offset } => {
                        VarInt(1).encode(out);
                        VarInt(*id).encode(out);
                        y_offset.encode(out);
                    }
                }
                VarInt(*arrival_ticks).encode(out);
            }
            Self::Trail {
                target,
                color,
                duration,
            } => {
                for axis in target {
                    axis.encode(out);
                }
                color.encode(out);
                VarInt(*duration).encode(out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(id: i32, data: ParticleData) {
        assert!(data.fits(id), "{data:?} fits {id}");
        let mut out = Vec::new();
        data.encode(&mut out);
        let mut slice = out.as_slice();
        let (decoded, raw) = ParticleData::decode_raw(id, &mut slice).unwrap();
        assert_eq!(decoded, data);
        assert_eq!(raw, out.as_slice());
        assert!(slice.is_empty(), "{data:?} left bytes");
    }

    #[test]
    fn every_option_shape_round_trips() {
        round_trip(1, ParticleData::Block { state: 4000 });
        round_trip(
            21,
            ParticleData::Dust {
                color: 0xff0000,
                scale: 1.5,
            },
        );
        round_trip(
            22,
            ParticleData::DustTransition {
                from: 1,
                to: 2,
                scale: 0.5,
            },
        );
        round_trip(28, ParticleData::Color { argb: -16711936 });
        round_trip(
            56,
            ParticleData::Spell {
                color: 7,
                power: 0.25,
            },
        );
        round_trip(15, ParticleData::Power { power: 1.0 });
        round_trip(7, ParticleData::Geyser { water_blocks: 3 });
        round_trip(
            8,
            ParticleData::GeyserBase {
                water_blocks: 3,
                burst_impulse_base: 0.5,
            },
        );
        round_trip(48, ParticleData::SculkCharge { roll: 3.0 });
        round_trip(115, ParticleData::Shriek { delay: 30 });
        round_trip(
            57,
            ParticleData::Item {
                item: 812,
                count: 1,
            },
        );
        round_trip(
            58,
            ParticleData::Vibration {
                target: VibrationTarget::Block(BLOCK_POS),
                arrival_ticks: 12,
            },
        );
        round_trip(
            58,
            ParticleData::Vibration {
                target: VibrationTarget::Entity {
                    id: 77,
                    y_offset: 1.62,
                },
                arrival_ticks: 5,
            },
        );
        round_trip(
            59,
            ParticleData::Trail {
                target: [1.0, 64.5, -3.25],
                color: 0x123456,
                duration: 20,
            },
        );
        round_trip(0, ParticleData::None);
    }

    const BLOCK_POS: i64 = 0x0123_4567_89ab;

    #[test]
    fn an_item_with_a_component_patch_is_refused() {
        let mut out = Vec::new();
        VarInt(1).encode(&mut out);
        VarInt(1).encode(&mut out);
        VarInt(1).encode(&mut out);
        VarInt(0).encode(&mut out);
        assert!(ParticleData::decode_for(57, &mut out.as_slice()).is_err());
    }

    #[test]
    fn dust_matches_the_vanilla_layout() {
        // `DustParticleOptions.STREAM_CODEC`: an INT colour, then a FLOAT scale.
        let mut out = Vec::new();
        ParticleData::Dust {
            color: 0x00ff00,
            scale: 1.0,
        }
        .encode(&mut out);
        assert_eq!(out, [0, 0, 0xff, 0, 0x3f, 0x80, 0, 0]);
    }

    /// The ids above are the 26.3 `particle_type` registry ids.
    #[test]
    fn ids_match_the_generated_registry_when_present() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../vanilla/26.3/generated/reports/registries.json");
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let section = &text[text.find("\"minecraft:particle_type\"").unwrap()..];
        let id = |name: &str| {
            let at = section.find(&format!("\"minecraft:{name}\": {{"))?;
            let rest = &section[at..];
            let rest = &rest[rest.find("\"protocol_id\":")? + "\"protocol_id\":".len()..];
            rest.trim_start()
                .split(|c: char| !c.is_ascii_digit())
                .next()?
                .parse::<i64>()
                .ok()
        };
        for (name, expected) in [
            ("block", BLOCK[0]),
            ("block_marker", BLOCK[1]),
            ("falling_dust", BLOCK[2]),
            ("dust_pillar", BLOCK[3]),
            ("block_crumble", BLOCK[4]),
            ("geyser", GEYSER[0]),
            ("geyser_plume", GEYSER[1]),
            ("geyser_base", GEYSER_BASE[0]),
            ("geyser_poof", GEYSER_BASE[1]),
            ("dragon_breath", DRAGON_BREATH),
            ("dust", DUST),
            ("dust_color_transition", DUST_TRANSITION),
            ("effect", SPELL[0]),
            ("instant_effect", SPELL[1]),
            ("entity_effect", COLOR[0]),
            ("tinted_leaves", COLOR[1]),
            ("flash", COLOR[2]),
            ("sculk_charge", SCULK_CHARGE),
            ("item", ITEM),
            ("vibration", VIBRATION),
            ("trail", TRAIL),
            ("shriek", SHRIEK),
        ] {
            assert_eq!(id(name), Some(i64::from(expected)), "{name}");
        }
    }
}
