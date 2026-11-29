//! [PATCH NOTE: ANTI-XRAY-ENGINE]
//! Paper-compatible Anti-Xray Engine (Mode 1 & Mode 2) for hiding underground ores before chunk
//! packet encoding, plus 6-neighbor reveal coordinate helpers when a player mines a block.

use std::sync::OnceLock;

/// Anti-Xray obfuscation mode matching Paper's `anticheat.anti-xray.engine-mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AntiXrayMode {
    #[default]
    Disabled,
    /// Mode 1: Replaces buried hidden ores (all 6 neighbors opaque) with stone/deepslate/netherrack.
    HideBuriedOres,
    /// Mode 2: Replaces buried replaceable blocks with deterministic fake ores to defeat X-ray.
    FakeOres,
}

/// Pre-resolved block state palette for fast O(1) anti-xray masking.
#[derive(Debug, Clone)]
pub struct AntiXrayPalette {
    pub stone: u16,
    pub deepslate: u16,
    pub netherrack: u16,
    pub hidden_ores: Vec<u16>,
    pub fake_ores: Vec<u16>,
}

impl AntiXrayPalette {
    pub fn vanilla() -> &'static Self {
        static PAL: OnceLock<AntiXrayPalette> = OnceLock::new();
        PAL.get_or_init(|| {
            let st = |name: &str| ferrite_data::blocks::default_state(name).unwrap_or(0);
            let ores = [
                "minecraft:diamond_ore",
                "minecraft:deepslate_diamond_ore",
                "minecraft:emerald_ore",
                "minecraft:deepslate_emerald_ore",
                "minecraft:gold_ore",
                "minecraft:deepslate_gold_ore",
                "minecraft:iron_ore",
                "minecraft:deepslate_iron_ore",
                "minecraft:lapis_ore",
                "minecraft:deepslate_lapis_ore",
                "minecraft:redstone_ore",
                "minecraft:deepslate_redstone_ore",
                "minecraft:ancient_debris",
                "minecraft:nether_gold_ore",
                "minecraft:nether_quartz_ore",
            ];
            let hidden_ores: Vec<u16> = ores.iter().map(|n| st(n)).filter(|&id| id != 0).collect();
            let fake_ores = hidden_ores.clone();
            AntiXrayPalette {
                stone: st("minecraft:stone"),
                deepslate: st("minecraft:deepslate"),
                netherrack: st("minecraft:netherrack"),
                hidden_ores,
                fake_ores,
            }
        })
    }

    #[inline]
    pub fn is_hidden_ore(&self, state: u16) -> bool {
        self.hidden_ores.contains(&state)
    }

    #[inline]
    fn is_opaque(state: u16) -> bool {
        let idx = usize::from(state);
        idx < ferrite_data::block_props::STATE_COUNT
            && ferrite_data::block_props::get(state).full_collision
    }
}

/// Obfuscates a Y-major `[y][z][x]` chunk block buffer (`height * 256` u16 state IDs) in place
/// before network serialization. Only interior columns `1..15` with 6 opaque neighbors are masked
/// to prevent exposed-cave visual artifacts.
pub fn obfuscate_chunk_u16(
    blocks: &mut [u16],
    min_y: i32,
    max_obfuscate_y: i32,
    is_nether: bool,
    mode: AntiXrayMode,
) {
    if mode == AntiXrayMode::Disabled || blocks.len() < 768 {
        return;
    }
    let pal = AntiXrayPalette::vanilla();
    let height = blocks.len() / 256;
    let max_y_idx = ((max_obfuscate_y - min_y).max(0) as usize).min(height.saturating_sub(1));
    let snapshot = blocks.to_vec();

    for y_idx in 1..max_y_idx {
        let wy = min_y + y_idx as i32;
        let replacement = if is_nether {
            pal.netherrack
        } else if wy < 0 {
            pal.deepslate
        } else {
            pal.stone
        };
        let row_off = y_idx * 256;
        for lz in 1..15usize {
            let z_off = row_off + lz * 16;
            for lx in 1..15usize {
                let idx = z_off + lx;
                let st = snapshot[idx];
                let should_mask = match mode {
                    AntiXrayMode::Disabled => false,
                    AntiXrayMode::HideBuriedOres => pal.is_hidden_ore(st),
                    AntiXrayMode::FakeOres => {
                        pal.is_hidden_ore(st)
                            || st == pal.stone
                            || st == pal.deepslate
                            || st == pal.netherrack
                    }
                };
                if !should_mask {
                    continue;
                }
                let buried = AntiXrayPalette::is_opaque(snapshot[idx - 1])
                    && AntiXrayPalette::is_opaque(snapshot[idx + 1])
                    && AntiXrayPalette::is_opaque(snapshot[idx - 16])
                    && AntiXrayPalette::is_opaque(snapshot[idx + 16])
                    && AntiXrayPalette::is_opaque(snapshot[idx - 256])
                    && AntiXrayPalette::is_opaque(snapshot[idx + 256]);
                if !buried {
                    continue;
                }
                blocks[idx] = match mode {
                    AntiXrayMode::HideBuriedOres => replacement,
                    AntiXrayMode::FakeOres if !pal.fake_ores.is_empty() => {
                        let hash = (idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
                            ^ (wy as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                        if (hash >> 56) & 7 == 0 {
                            pal.fake_ores[(hash as usize) % pal.fake_ores.len()]
                        } else {
                            replacement
                        }
                    }
                    _ => replacement,
                };
            }
        }
    }
}

/// Returns the 6 orthogonal neighbor block positions around `pos` whose true block state should
/// be re-sent to the mining player when `pos` is broken under Anti-Xray.
#[inline]
pub const fn reveal_neighbors(pos: [i32; 3]) -> [[i32; 3]; 6] {
    [
        [pos[0] + 1, pos[1], pos[2]],
        [pos[0] - 1, pos[1], pos[2]],
        [pos[0], pos[1] + 1, pos[2]],
        [pos[0], pos[1] - 1, pos[2]],
        [pos[0], pos[1], pos[2] + 1],
        [pos[0], pos[1], pos[2] - 1],
    ]
}
