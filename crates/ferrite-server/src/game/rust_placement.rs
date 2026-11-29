//! Vanilla `random_spread` structure-set placement: which chunk a set starts in, the frequency
//! reduction and exclusion zone, and the weighted choice between the set's structures.
//!
//! A Rust re-implementation written from the behaviour of the 26.3 server
//! (`RandomSpreadStructurePlacement`, `AbstractSpreadingStructurePlacement` and
//! `ChunkGenerator.createStructures`); the table below holds the numbers of the generated
//! `worldgen/structure_set` data. It contains no Mojang code or assets.

use super::fortress::Legacy;

/// `AbstractSpreadingStructurePlacement.FrequencyReductionMethod`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Method {
    Default,
    Legacy1,
    Legacy2,
    Legacy3,
}

/// One structure of a set with its selection weight and the biome tag it may start in.
pub(super) struct Member {
    pub id: &'static str,
    pub weight: i32,
    pub biomes: &'static str,
}

/// One `random_spread` structure set.
pub(super) struct Set {
    pub id: &'static str,
    pub spacing: i32,
    pub separation: i32,
    pub salt: i32,
    pub triangular: bool,
    pub frequency: f32,
    pub method: Method,
    /// `(other_set, chunk_count)`.
    pub exclusion: Option<(&'static str, i32)>,
    pub members: &'static [Member],
}

pub(super) const SETS: &[Set] = &[
    Set {
        id: "abandoned_camp",
        spacing: 37,
        separation: 8,
        salt: 91231127,
        triangular: false,
        frequency: 1.0,
        method: Method::Default,
        exclusion: None,
        members: &[
            Member {
                id: "abandoned_camp_bamboo_jungle",
                weight: 1,
                biomes: "minecraft:has_structure/abandoned_camp_bamboo_jungle",
            },
            Member {
                id: "abandoned_camp_birch_forest",
                weight: 1,
                biomes: "minecraft:has_structure/abandoned_camp_birch_forest",
            },
            Member {
                id: "abandoned_camp_cherry_grove",
                weight: 1,
                biomes: "minecraft:has_structure/abandoned_camp_cherry_grove",
            },
            Member {
                id: "abandoned_camp_dappled_forest",
                weight: 1,
                biomes: "minecraft:has_structure/abandoned_camp_dappled_forest",
            },
            Member {
                id: "abandoned_camp_flower_forest",
                weight: 1,
                biomes: "minecraft:has_structure/abandoned_camp_flower_forest",
            },
            Member {
                id: "abandoned_camp_forest",
                weight: 1,
                biomes: "minecraft:has_structure/abandoned_camp_forest",
            },
            Member {
                id: "abandoned_camp_meadow",
                weight: 1,
                biomes: "minecraft:has_structure/abandoned_camp_meadow",
            },
            Member {
                id: "abandoned_camp_old_growth_pine_taiga",
                weight: 1,
                biomes: "minecraft:has_structure/abandoned_camp_old_growth_pine_taiga",
            },
            Member {
                id: "abandoned_camp_old_growth_birch_forest",
                weight: 1,
                biomes: "minecraft:has_structure/abandoned_camp_old_growth_birch_forest",
            },
            Member {
                id: "abandoned_camp_old_growth_spruce_taiga",
                weight: 1,
                biomes: "minecraft:has_structure/abandoned_camp_old_growth_spruce_taiga",
            },
            Member {
                id: "abandoned_camp_pale_garden",
                weight: 1,
                biomes: "minecraft:has_structure/abandoned_camp_pale_garden",
            },
            Member {
                id: "abandoned_camp_savanna",
                weight: 1,
                biomes: "minecraft:has_structure/abandoned_camp_savanna",
            },
            Member {
                id: "abandoned_camp_snowy_taiga",
                weight: 1,
                biomes: "minecraft:has_structure/abandoned_camp_snowy_taiga",
            },
            Member {
                id: "abandoned_camp_sparse_jungle",
                weight: 1,
                biomes: "minecraft:has_structure/abandoned_camp_sparse_jungle",
            },
            Member {
                id: "abandoned_camp_swamp",
                weight: 1,
                biomes: "minecraft:has_structure/abandoned_camp_swamp",
            },
            Member {
                id: "abandoned_camp_taiga",
                weight: 1,
                biomes: "minecraft:has_structure/abandoned_camp_taiga",
            },
            Member {
                id: "abandoned_camp_windswept_forest",
                weight: 1,
                biomes: "minecraft:has_structure/abandoned_camp_windswept_forest",
            },
            Member {
                id: "abandoned_camp_wooded_badlands",
                weight: 1,
                biomes: "minecraft:has_structure/abandoned_camp_wooded_badlands",
            },
        ],
    },
    Set {
        id: "ancient_cities",
        spacing: 24,
        separation: 8,
        salt: 20083232,
        triangular: false,
        frequency: 1.0,
        method: Method::Default,
        exclusion: None,
        members: &[Member {
            id: "ancient_city",
            weight: 1,
            biomes: "minecraft:has_structure/ancient_city",
        }],
    },
    Set {
        id: "buried_treasures",
        spacing: 1,
        separation: 0,
        salt: 0,
        triangular: false,
        frequency: 0.01,
        method: Method::Legacy2,
        exclusion: None,
        members: &[Member {
            id: "buried_treasure",
            weight: 1,
            biomes: "minecraft:has_structure/buried_treasure",
        }],
    },
    Set {
        id: "desert_pyramids",
        spacing: 32,
        separation: 8,
        salt: 14357617,
        triangular: false,
        frequency: 1.0,
        method: Method::Default,
        exclusion: None,
        members: &[Member {
            id: "desert_pyramid",
            weight: 1,
            biomes: "minecraft:has_structure/desert_pyramid",
        }],
    },
    Set {
        id: "end_cities",
        spacing: 20,
        separation: 11,
        salt: 10387313,
        triangular: true,
        frequency: 1.0,
        method: Method::Default,
        exclusion: None,
        members: &[Member {
            id: "end_city",
            weight: 1,
            biomes: "minecraft:has_structure/end_city",
        }],
    },
    Set {
        id: "igloos",
        spacing: 32,
        separation: 8,
        salt: 14357618,
        triangular: false,
        frequency: 1.0,
        method: Method::Default,
        exclusion: None,
        members: &[Member {
            id: "igloo",
            weight: 1,
            biomes: "minecraft:has_structure/igloo",
        }],
    },
    Set {
        id: "jungle_temples",
        spacing: 32,
        separation: 8,
        salt: 14357619,
        triangular: false,
        frequency: 1.0,
        method: Method::Default,
        exclusion: None,
        members: &[Member {
            id: "jungle_pyramid",
            weight: 1,
            biomes: "minecraft:has_structure/jungle_temple",
        }],
    },
    Set {
        id: "mineshafts",
        spacing: 1,
        separation: 0,
        salt: 0,
        triangular: false,
        frequency: 0.004,
        method: Method::Legacy3,
        exclusion: None,
        members: &[
            Member {
                id: "mineshaft",
                weight: 1,
                biomes: "minecraft:has_structure/mineshaft",
            },
            Member {
                id: "mineshaft_mesa",
                weight: 1,
                biomes: "minecraft:has_structure/mineshaft_mesa",
            },
        ],
    },
    Set {
        id: "nether_complexes",
        spacing: 27,
        separation: 4,
        salt: 30084232,
        triangular: false,
        frequency: 1.0,
        method: Method::Default,
        exclusion: None,
        members: &[
            Member {
                id: "fortress",
                weight: 2,
                biomes: "minecraft:has_structure/nether_fortress",
            },
            Member {
                id: "bastion_remnant",
                weight: 3,
                biomes: "minecraft:has_structure/bastion_remnant",
            },
        ],
    },
    Set {
        id: "nether_fossils",
        spacing: 2,
        separation: 1,
        salt: 14357921,
        triangular: false,
        frequency: 1.0,
        method: Method::Default,
        exclusion: None,
        members: &[Member {
            id: "nether_fossil",
            weight: 1,
            biomes: "minecraft:has_structure/nether_fossil",
        }],
    },
    Set {
        id: "ocean_monuments",
        spacing: 32,
        separation: 5,
        salt: 10387313,
        triangular: true,
        frequency: 1.0,
        method: Method::Default,
        exclusion: None,
        members: &[Member {
            id: "monument",
            weight: 1,
            biomes: "minecraft:has_structure/ocean_monument",
        }],
    },
    Set {
        id: "ocean_ruins",
        spacing: 20,
        separation: 8,
        salt: 14357621,
        triangular: false,
        frequency: 1.0,
        method: Method::Default,
        exclusion: None,
        members: &[
            Member {
                id: "ocean_ruin_cold",
                weight: 1,
                biomes: "minecraft:has_structure/ocean_ruin_cold",
            },
            Member {
                id: "ocean_ruin_warm",
                weight: 1,
                biomes: "minecraft:has_structure/ocean_ruin_warm",
            },
        ],
    },
    Set {
        id: "pillager_outposts",
        spacing: 32,
        separation: 8,
        salt: 165745296,
        triangular: false,
        frequency: 0.2,
        method: Method::Legacy1,
        exclusion: Some(("villages", 10)),
        members: &[Member {
            id: "pillager_outpost",
            weight: 1,
            biomes: "minecraft:has_structure/pillager_outpost",
        }],
    },
    Set {
        id: "ruined_portals",
        spacing: 40,
        separation: 15,
        salt: 34222645,
        triangular: false,
        frequency: 1.0,
        method: Method::Default,
        exclusion: None,
        members: &[
            Member {
                id: "ruined_portal",
                weight: 1,
                biomes: "minecraft:has_structure/ruined_portal_standard",
            },
            Member {
                id: "ruined_portal_desert",
                weight: 1,
                biomes: "minecraft:has_structure/ruined_portal_desert",
            },
            Member {
                id: "ruined_portal_jungle",
                weight: 1,
                biomes: "minecraft:has_structure/ruined_portal_jungle",
            },
            Member {
                id: "ruined_portal_swamp",
                weight: 1,
                biomes: "minecraft:has_structure/ruined_portal_swamp",
            },
            Member {
                id: "ruined_portal_mountain",
                weight: 1,
                biomes: "minecraft:has_structure/ruined_portal_mountain",
            },
            Member {
                id: "ruined_portal_ocean",
                weight: 1,
                biomes: "minecraft:has_structure/ruined_portal_ocean",
            },
            Member {
                id: "ruined_portal_nether",
                weight: 1,
                biomes: "minecraft:has_structure/ruined_portal_nether",
            },
        ],
    },
    Set {
        id: "shipwrecks",
        spacing: 24,
        separation: 4,
        salt: 165745295,
        triangular: false,
        frequency: 1.0,
        method: Method::Default,
        exclusion: None,
        members: &[
            Member {
                id: "shipwreck",
                weight: 1,
                biomes: "minecraft:has_structure/shipwreck",
            },
            Member {
                id: "shipwreck_beached",
                weight: 1,
                biomes: "minecraft:has_structure/shipwreck_beached",
            },
        ],
    },
    Set {
        id: "swamp_huts",
        spacing: 32,
        separation: 8,
        salt: 14357620,
        triangular: false,
        frequency: 1.0,
        method: Method::Default,
        exclusion: None,
        members: &[Member {
            id: "swamp_hut",
            weight: 1,
            biomes: "minecraft:has_structure/swamp_hut",
        }],
    },
    Set {
        id: "trail_ruins",
        spacing: 34,
        separation: 8,
        salt: 83469867,
        triangular: false,
        frequency: 1.0,
        method: Method::Default,
        exclusion: None,
        members: &[Member {
            id: "trail_ruins",
            weight: 1,
            biomes: "minecraft:has_structure/trail_ruins",
        }],
    },
    Set {
        id: "trial_chambers",
        spacing: 34,
        separation: 12,
        salt: 94251327,
        triangular: false,
        frequency: 1.0,
        method: Method::Default,
        exclusion: None,
        members: &[Member {
            id: "trial_chambers",
            weight: 1,
            biomes: "minecraft:has_structure/trial_chambers",
        }],
    },
    Set {
        id: "villages",
        spacing: 34,
        separation: 8,
        salt: 10387312,
        triangular: false,
        frequency: 1.0,
        method: Method::Default,
        exclusion: None,
        members: &[
            Member {
                id: "village_plains",
                weight: 1,
                biomes: "minecraft:has_structure/village_plains",
            },
            Member {
                id: "village_desert",
                weight: 1,
                biomes: "minecraft:has_structure/village_desert",
            },
            Member {
                id: "village_savanna",
                weight: 1,
                biomes: "minecraft:has_structure/village_savanna",
            },
            Member {
                id: "village_snowy",
                weight: 1,
                biomes: "minecraft:has_structure/village_snowy",
            },
            Member {
                id: "village_taiga",
                weight: 1,
                biomes: "minecraft:has_structure/village_taiga",
            },
        ],
    },
    Set {
        id: "woodland_mansions",
        spacing: 80,
        separation: 20,
        salt: 10387319,
        triangular: true,
        frequency: 1.0,
        method: Method::Default,
        exclusion: None,
        members: &[Member {
            id: "mansion",
            weight: 1,
            biomes: "minecraft:has_structure/woodland_mansion",
        }],
    },
];

/// The set that contains the structure `id` (without namespace).
pub(super) fn set_of(id: &str) -> Option<&'static Set> {
    let id = id.strip_prefix("minecraft:").unwrap_or(id);
    SETS.iter()
        .find(|set| set.members.iter().any(|m| m.id == id))
}

fn set_named(id: &str) -> Option<&'static Set> {
    SETS.iter().find(|set| set.id == id)
}

/// `RandomSpreadStructurePlacement.getPotentialStructureChunk`.
pub(super) fn potential_chunk(set: &Set, seed: u64, source_x: i32, source_z: i32) -> (i32, i32) {
    let grid_x = source_x.div_euclid(set.spacing);
    let grid_z = source_z.div_euclid(set.spacing);
    let mut random = Legacy::with_salt(seed as i64, grid_x, grid_z, set.salt);
    let limit = set.spacing - set.separation;
    let spread = |random: &mut Legacy| {
        if set.triangular {
            let a = random.next_int(limit);
            let b = random.next_int(limit);
            (a + b) / 2
        } else {
            random.next_int(limit)
        }
    };
    let spread_x = spread(&mut random);
    let spread_z = spread(&mut random);
    (
        grid_x * set.spacing + spread_x,
        grid_z * set.spacing + spread_z,
    )
}

/// `AbstractSpreadingStructurePlacement.applyAdditionalChunkRestrictions`.
fn passes_frequency(set: &Set, seed: u64, chunk_x: i32, chunk_z: i32) -> bool {
    if set.frequency >= 1.0 {
        return true;
    }
    let seed = seed as i64;
    match set.method {
        // The argument order is vanilla's: the salt takes the x slot.
        Method::Default => {
            let mut random = Legacy::with_salt(seed, set.salt, chunk_x, chunk_z);
            random.next_float() < set.frequency
        }
        Method::Legacy1 => {
            let (cx, cz) = (chunk_x >> 4, chunk_z >> 4);
            let mut random = Legacy::new(0);
            random.set_seed(i64::from(cx ^ (cz << 4)) ^ seed);
            random.next(32);
            random.next_int((1.0_f32 / set.frequency) as i32) == 0
        }
        Method::Legacy2 => {
            let mut random = Legacy::with_salt(seed, chunk_x, chunk_z, 10_387_320);
            random.next_float() < set.frequency
        }
        Method::Legacy3 => {
            let mut random = Legacy::large_feature_seed(seed, chunk_x, chunk_z);
            random.next_double() < f64::from(set.frequency)
        }
    }
}

/// `StructurePlacement.isStructureChunk`: the set's placement chunk, its frequency roll and its
/// exclusion zone. Biomes and the structure's own start conditions are checked afterwards.
pub(super) fn is_structure_chunk(set: &Set, seed: u64, chunk_x: i32, chunk_z: i32) -> bool {
    if potential_chunk(set, seed, chunk_x, chunk_z) != (chunk_x, chunk_z) {
        return false;
    }
    if !passes_frequency(set, seed, chunk_x, chunk_z) {
        return false;
    }
    let Some((other, range)) = set.exclusion else {
        return true;
    };
    let Some(other) = set_named(other) else {
        return true;
    };
    for test_x in chunk_x - range..=chunk_x + range {
        for test_z in chunk_z - range..=chunk_z + range {
            if is_structure_chunk(other, seed, test_x, test_z) {
                return false;
            }
        }
    }
    true
}

/// `ChunkGenerator.createStructures`: which structure of the set starts in the placement chunk.
/// `valid` is the structure's own start check (biome and terrain); a rejected structure is
/// removed and the weighted choice repeats with the rest.
pub(super) fn pick(
    set: &'static Set,
    seed: u64,
    chunk_x: i32,
    chunk_z: i32,
    valid: &mut dyn FnMut(&'static Member) -> bool,
) -> Option<&'static Member> {
    if set.members.len() == 1 {
        return valid(&set.members[0]).then(|| &set.members[0]);
    }
    let mut options: Vec<&'static Member> = set.members.iter().collect();
    let mut random = Legacy::large_feature_seed(seed as i64, chunk_x, chunk_z);
    let mut total: i32 = options.iter().map(|m| m.weight).sum();
    while !options.is_empty() {
        let mut choice = random.next_int(total);
        let mut index = 0;
        for option in &options {
            choice -= option.weight;
            if choice < 0 {
                break;
            }
            index += 1;
        }
        let selected = options[index];
        if valid(selected) {
            return Some(selected);
        }
        options.remove(index);
        total -= selected.weight;
    }
    None
}

/// `ConcentricRingsStructurePlacement` positions (`ChunkGeneratorStructureState
/// .generateRingPositions`): the start chunks of the strongholds. `allowed(quart_x, quart_z)` is
/// whether the preferred-biome tag holds at that quart column (at block y 0).
pub(super) fn ring_positions(
    seed: u64,
    distance: i32,
    spread: i32,
    count: i32,
    allowed: &(dyn Fn(i32, i32) -> bool + Sync),
) -> Vec<(i32, i32)> {
    if count == 0 {
        return Vec::new();
    }
    // `RandomSource.create(seed)` is the legacy LCG.
    let mut random = Legacy::new(seed as i64);
    let mut angle = random.next_double() * std::f64::consts::PI * 2.0;
    let mut position_in_circle = 0;
    let mut circle = 0;
    let mut spread = spread;
    // The ring sequence is sequential (it forks the random per position); the biome searches
    // that follow are independent.
    let mut searches = Vec::with_capacity(count as usize);
    for i in 0..count {
        let dist = f64::from(4 * distance)
            + f64::from(distance * circle * 6)
            + (random.next_double() - 0.5) * (f64::from(distance) * 2.5);
        let initial_x = (angle.cos() * dist + 0.5).floor() as i64 as i32;
        let initial_z = (angle.sin() * dist + 0.5).floor() as i64 as i32;
        let fork = Legacy::new(random.next_long());
        searches.push((initial_x, initial_z, fork));
        angle += std::f64::consts::PI * 2.0 / f64::from(spread);
        position_in_circle += 1;
        if position_in_circle == spread {
            circle += 1;
            position_in_circle = 0;
            spread += 2 * spread / (circle + 1);
            spread = spread.min(count - i);
            angle += random.next_double() * std::f64::consts::PI * 2.0;
        }
    }
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(8);
    let per = searches.len().div_ceil(workers).max(1);
    let mut positions = vec![(0, 0); searches.len()];
    std::thread::scope(|scope| {
        for (jobs, out) in searches.chunks_mut(per).zip(positions.chunks_mut(per)) {
            scope.spawn(move || {
                for ((initial_x, initial_z, fork), slot) in jobs.iter_mut().zip(out) {
                    *slot = ring_biome_search(*initial_x, *initial_z, fork, allowed)
                        .unwrap_or((*initial_x, *initial_z));
                }
            });
        }
    });
    positions
}

/// `BiomeSource.findBiomeHorizontal` (radius 112, one-quart steps, `findClosest` false): a
/// uniformly random allowed quart column, by reservoir sampling on the forked random.
fn ring_biome_search(
    initial_x: i32,
    initial_z: i32,
    random: &mut Legacy,
    allowed: &(dyn Fn(i32, i32) -> bool + Sync),
) -> Option<(i32, i32)> {
    let center_x = (initial_x * 16 + 8) >> 2;
    let center_z = (initial_z * 16 + 8) >> 2;
    let radius = 112 >> 2;
    let mut result = None;
    let mut found = 0;
    for z in -radius..=radius {
        for x in -radius..=radius {
            let (quart_x, quart_z) = (center_x + x, center_z + z);
            if allowed(quart_x, quart_z) {
                if result.is_none() || random.next_int(found + 1) == 0 {
                    result = Some((quart_x, quart_z));
                }
                found += 1;
            }
        }
    }
    // `blockToSectionCoord(quart * 4)`.
    result.map(|(quart_x, quart_z)| ((quart_x * 4) >> 4, (quart_z * 4) >> 4))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Folded values of the 26.3 server's placement for every set: the potential chunk, the
    /// frequency roll and the weighted pick (index + 1, 0 for a single structure) over
    /// 3 seeds x a 7x7 grid of cells.
    #[test]
    fn placement_matches_the_26_3_server() {
        let expected: &[(&str, u64)] = &[
            ("abandoned_camp", 3890000528944390088),
            ("ancient_cities", 16841174540755644449),
            ("buried_treasures", 6782808049307122622),
            ("desert_pyramids", 3110393736646455698),
            ("end_cities", 12429360084209848062),
            ("igloos", 552717459586405885),
            ("jungle_temples", 11585922948342023581),
            ("mineshafts", 9696207431680420699),
            ("nether_complexes", 8469971926885830044),
            ("nether_fossils", 10956442466362017613),
            ("ocean_monuments", 15794497603618457746),
            ("ocean_ruins", 11880800743849402909),
            ("pillager_outposts", 9144436962763442940),
            ("ruined_portals", 3015427178775188133),
            ("shipwrecks", 13834414425983479667),
            ("swamp_huts", 15447852119810941158),
            ("trail_ruins", 8162043272161770223),
            ("trial_chambers", 15098164218616119235),
            ("villages", 18171807481337051219),
            ("woodland_mansions", 5075228658407784478),
        ];
        for (name, want) in expected {
            let set = set_named(name).unwrap();
            let mut folded: u64 = 0;
            for seed in [4242_i64, -99, 123_456_789_012] {
                for gx in -3..=3 {
                    for gz in -3..=3 {
                        let (cx, cz) =
                            potential_chunk(set, seed as u64, gx * set.spacing, gz * set.spacing);
                        let ok = passes_frequency(set, seed as u64, cx, cz);
                        let index = if set.members.len() > 1 {
                            let first = pick(set, seed as u64, cx, cz, &mut |_| true).unwrap();
                            set.members.iter().position(|m| m.id == first.id).unwrap() as i64 + 1
                        } else {
                            0
                        };
                        for value in [i64::from(cx), i64::from(cz), i64::from(ok), index] {
                            folded = folded.wrapping_mul(31).wrapping_add(value as u64);
                        }
                    }
                }
            }
            assert_eq!(folded, *want, "{name}");
        }
    }

    #[test]
    fn stronghold_rings_start_at_the_vanilla_distances() {
        let positions = ring_positions(1234, 32, 3, 128, &|_, _| false);
        assert_eq!(positions.len(), 128);
        // The first ring has 3 strongholds 4 * 32 +- 40 chunks from the origin.
        for &(x, z) in &positions[..3] {
            let dist = f64::from(x).hypot(f64::from(z));
            assert!((88.0..=168.0).contains(&dist), "{dist}");
        }
    }

    /// The ring walk and the reservoir biome search against the server's own random classes, with
    /// a fixed predicate standing in for the biome tag.
    #[test]
    fn stronghold_rings_match_the_26_3_server() {
        let allowed = |qx: i32, qz: i32| {
            (qx * 7 + qz * 13).rem_euclid(5) == 0 && (qx / 3 + qz).rem_euclid(7) < 3
        };
        for (seed, want) in [
            (1234_u64, -5_691_453_107_725_324_986_i64),
            ((-99_i64) as u64, 8_239_882_394_205_092_099),
            (987_654_321_987, -6_048_729_265_731_141_600),
        ] {
            let mut folded: i64 = 0;
            for (x, z) in ring_positions(seed, 32, 3, 128, &allowed) {
                folded = folded.wrapping_mul(31).wrapping_add(i64::from(x));
                folded = folded.wrapping_mul(31).wrapping_add(i64::from(z));
            }
            assert_eq!(folded, want, "seed {seed}");
        }
    }

    #[test]
    fn every_member_belongs_to_exactly_one_set() {
        for set in SETS {
            for member in set.members {
                assert_eq!(set_of(member.id).map(|s| s.id), Some(set.id));
            }
        }
        assert_eq!(
            set_of("minecraft:village_snowy").map(|s| s.id),
            Some("villages")
        );
        assert!(set_of("minecraft:stronghold").is_none());
    }

    #[test]
    fn spacing_one_sets_start_in_every_chunk_that_passes_the_frequency_roll() {
        let treasure = set_named("buried_treasures").unwrap();
        let mut hits = 0;
        for x in 0..100 {
            for z in 0..100 {
                if is_structure_chunk(treasure, 9, x, z) {
                    hits += 1;
                }
            }
        }
        assert!(
            (50..=160).contains(&hits),
            "about 1% of 10000 chunks: {hits}"
        );
    }

    #[test]
    fn a_pillager_outpost_never_starts_within_ten_chunks_of_a_village() {
        let outposts = set_named("pillager_outposts").unwrap();
        let villages = set_named("villages").unwrap();
        let mut found = 0;
        for x in -150..150 {
            for z in -150..150 {
                if !is_structure_chunk(outposts, 77, x, z) {
                    continue;
                }
                found += 1;
                for dx in -10..=10 {
                    for dz in -10..=10 {
                        assert!(!is_structure_chunk(villages, 77, x + dx, z + dz));
                    }
                }
            }
        }
        assert!(found > 0);
    }

    #[test]
    fn a_rejected_structure_is_removed_and_the_choice_repeats() {
        let villages = set_named("villages").unwrap();
        let mut tried = Vec::new();
        let picked = pick(villages, 5, 3, 4, &mut |m| {
            tried.push(m.id);
            m.id == "village_taiga"
        });
        assert_eq!(picked.map(|m| m.id), Some("village_taiga"));
        assert!(!tried.is_empty() && tried.len() <= 5);
        let none = pick(villages, 5, 3, 4, &mut |_| false);
        assert!(none.is_none());
    }
}
