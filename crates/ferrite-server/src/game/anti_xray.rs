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
    /// `hidden_ores` as a lookup table indexed by block state.
    hidden_lut: Box<[bool; STATE_COUNT]>,
    /// Whether each block state has a full collision box (vanilla's "opaque" for this engine).
    opaque_lut: Box<[bool; STATE_COUNT]>,
}

const STATE_COUNT: usize = ferrite_data::block_props::STATE_COUNT;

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
            let mut hidden_lut = Box::new([false; STATE_COUNT]);
            for &ore in &hidden_ores {
                if let Some(slot) = hidden_lut.get_mut(usize::from(ore)) {
                    *slot = true;
                }
            }
            let mut opaque_lut = Box::new([false; STATE_COUNT]);
            for (state, slot) in opaque_lut.iter_mut().enumerate() {
                *slot = ferrite_data::block_props::get(state as u16).full_collision;
            }
            AntiXrayPalette {
                hidden_lut,
                opaque_lut,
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
        self.hidden_lut
            .get(usize::from(state))
            .copied()
            .unwrap_or(false)
    }

    #[inline]
    fn is_opaque(&self, state: u16) -> bool {
        self.opaque_lut
            .get(usize::from(state))
            .copied()
            .unwrap_or(false)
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
    // Opacity of every cell the masking reads (rows 0..=max_y_idx), taken before any cell is
    // replaced, as one bit per block instead of a 196 KB copy of the whole buffer.
    let rows = (max_y_idx + 1).min(height);
    let mut opaque = vec![0u64; (rows * 256).div_ceil(64)];
    for (idx, &state) in blocks[..rows * 256].iter().enumerate() {
        if pal.is_opaque(state) {
            opaque[idx >> 6] |= 1 << (idx & 63);
        }
    }
    let is_opaque = |idx: usize| opaque[idx >> 6] & (1 << (idx & 63)) != 0;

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
                let st = blocks[idx];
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
                let buried = is_opaque(idx - 1)
                    && is_opaque(idx + 1)
                    && is_opaque(idx - 16)
                    && is_opaque(idx + 16)
                    && is_opaque(idx - 256)
                    && is_opaque(idx + 256);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The previous implementation: a full snapshot of the buffer and per-state property lookups.
    fn reference(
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
        let is_opaque = |state: u16| {
            usize::from(state) < STATE_COUNT && ferrite_data::block_props::get(state).full_collision
        };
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
            for lz in 1..15usize {
                for lx in 1..15usize {
                    let idx = y_idx * 256 + lz * 16 + lx;
                    let st = snapshot[idx];
                    let should_mask = match mode {
                        AntiXrayMode::Disabled => false,
                        AntiXrayMode::HideBuriedOres => pal.hidden_ores.contains(&st),
                        AntiXrayMode::FakeOres => {
                            pal.hidden_ores.contains(&st)
                                || st == pal.stone
                                || st == pal.deepslate
                                || st == pal.netherrack
                        }
                    };
                    if !should_mask {
                        continue;
                    }
                    let buried = is_opaque(snapshot[idx - 1])
                        && is_opaque(snapshot[idx + 1])
                        && is_opaque(snapshot[idx - 16])
                        && is_opaque(snapshot[idx + 16])
                        && is_opaque(snapshot[idx - 256])
                        && is_opaque(snapshot[idx + 256]);
                    if !buried {
                        continue;
                    }
                    blocks[idx] = match mode {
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

    /// A noisy column buffer: mostly stone and deepslate with ores, air and glass sprinkled in.
    fn sample(height: usize, seed: u64) -> Vec<u16> {
        let state = |name: &str| ferrite_data::blocks::default_state(name).unwrap();
        let palette = [
            state("stone"),
            state("stone"),
            state("stone"),
            state("deepslate"),
            state("diamond_ore"),
            state("iron_ore"),
            state("air"),
            state("glass"),
            state("netherrack"),
        ];
        let mut rng = seed | 1;
        (0..height * 256)
            .map(|_| {
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                palette[(rng >> 33) as usize % palette.len()]
            })
            .collect()
    }

    #[test]
    fn masking_matches_the_snapshot_implementation() {
        for mode in [
            AntiXrayMode::Disabled,
            AntiXrayMode::HideBuriedOres,
            AntiXrayMode::FakeOres,
        ] {
            for (seed, nether, top) in [(1, false, 64), (7, true, 200), (99, false, 400)] {
                let original = sample(384, seed);
                let mut expected = original.clone();
                let mut actual = original.clone();
                reference(&mut expected, -64, top, nether, mode);
                obfuscate_chunk_u16(&mut actual, -64, top, nether, mode);
                assert_eq!(actual, expected, "{mode:?} seed {seed}");
                if mode != AntiXrayMode::Disabled {
                    assert_ne!(actual, original, "{mode:?} masked something");
                }
            }
        }
    }

    #[test]
    fn hidden_ore_lookup_matches_the_list() {
        let pal = AntiXrayPalette::vanilla();
        for state in 0..STATE_COUNT as u16 {
            assert_eq!(pal.is_hidden_ore(state), pal.hidden_ores.contains(&state));
        }
        assert!(!pal.is_hidden_ore(u16::MAX));
    }

    /// `cargo test --release -p ferrite-server --lib anti_xray_cost -- --ignored --nocapture`.
    #[test]
    #[ignore = "benchmark; run explicitly in release mode"]
    fn anti_xray_cost() {
        use std::hint::black_box;
        use std::time::Instant;
        const N: u32 = 300;
        let original = sample(384, 5);
        AntiXrayPalette::vanilla();
        for mode in [AntiXrayMode::HideBuriedOres, AntiXrayMode::FakeOres] {
            let mut buffer = original.clone();
            let start = Instant::now();
            for _ in 0..N {
                buffer.copy_from_slice(&original);
                reference(black_box(&mut buffer), -64, 320, false, mode);
            }
            let before = start.elapsed();
            let start = Instant::now();
            for _ in 0..N {
                buffer.copy_from_slice(&original);
                obfuscate_chunk_u16(black_box(&mut buffer), -64, 320, false, mode);
            }
            let after = start.elapsed();
            println!(
                "ANTIXRAY {mode:?}: before {:.1} us, after {:.1} us per chunk",
                before.as_secs_f64() * 1e6 / f64::from(N),
                after.as_secs_f64() * 1e6 / f64::from(N)
            );
        }
    }
}
