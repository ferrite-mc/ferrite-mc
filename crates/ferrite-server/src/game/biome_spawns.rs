//! The biomes' natural spawn lists (`minecraft:gameplay/natural_mob_spawns` in the biome files of
//! the user's own server jar): every spawning category, the `spawn_costs` budgets, and the
//! structures' `spawn_overrides` lists.

use ferrite_entity::mob::MobKind;
use ferrite_entity::natural::{Category, SpawnCost};
use ferrite_entity::spawn::SpawnEntry;
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

#[derive(Default)]
struct Lists {
    /// Indexed like [`Category::ALL`].
    by_category: [Vec<SpawnEntry>; 7],
    costs: HashMap<MobKind, SpawnCost>,
    /// `creature_world_gen_spawn_probability`; the attribute's default is 0.1.
    world_gen_probability: f32,
}

/// The categories a structure overrides, with an empty list meaning "nothing spawns here".
#[derive(Default)]
struct Override {
    by_category: [Option<Vec<SpawnEntry>>; 7],
}

static BIOMES: OnceLock<HashMap<String, Lists>> = OnceLock::new();
static STRUCTURES: OnceLock<HashMap<String, Override>> = OnceLock::new();

fn index(category: Category) -> usize {
    Category::ALL
        .iter()
        .position(|c| *c == category)
        .unwrap_or(0)
}

/// The spawn list of a biome and category (`minecraft:plains`); `None` when the biome files
/// are missing, so the caller falls back to its default spawns.
pub fn spawns(biome: &str, category: Category) -> Option<&'static [SpawnEntry]> {
    Some(&biomes().get(biome)?.by_category[index(category)])
}

/// The biome's `spawn_costs` entry for a kind.
pub fn cost(biome: &str, kind: MobKind) -> Option<SpawnCost> {
    biomes().get(biome)?.costs.get(&kind).copied()
}

/// The biome's `creature_world_gen_spawn_probability`.
pub fn world_gen_probability(biome: &str) -> Option<f32> {
    Some(biomes().get(biome)?.world_gen_probability)
}

/// The spawn list a structure (`minecraft:swamp_hut`) overrides a category with.
pub fn structure(id: &str, category: Category) -> Option<&'static [SpawnEntry]> {
    structures().get(id)?.by_category[index(category)].as_deref()
}

/// The structure ids that override at least one category.
pub fn structure_ids() -> impl Iterator<Item = &'static str> {
    structures().keys().map(String::as_str)
}

fn data_dir(sub: &str) -> std::path::PathBuf {
    ferrite_protocol::vanilla_generated_dir(Some(Path::new(env!("CARGO_MANIFEST_DIR"))))
        .join("data/minecraft/worldgen")
        .join(sub)
}

fn read_all(dir: &Path) -> Vec<(String, serde_json::Value)> {
    if !dir.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let Some(name) = path
            .file_stem()
            .filter(|_| path.extension().is_some_and(|e| e == "json"))
        else {
            continue;
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        out.push((format!("minecraft:{}", name.to_string_lossy()), json));
    }
    out
}

fn biomes() -> &'static HashMap<String, Lists> {
    BIOMES.get_or_init(|| {
        read_all(&data_dir("biome"))
            .into_iter()
            .map(|(name, json)| (name, parse(&json)))
            .collect()
    })
}

fn structures() -> &'static HashMap<String, Override> {
    STRUCTURES.get_or_init(|| {
        read_all(&data_dir("structure"))
            .into_iter()
            .filter_map(|(name, json)| {
                let overrides = json.get("spawn_overrides")?.as_object()?;
                let mut out = Override::default();
                for (key, value) in overrides {
                    if let Some(category) = Category::from_name(key) {
                        out.by_category[index(category)] = Some(entries(&value["spawns"]));
                    }
                }
                Some((name, out))
            })
            .collect()
    })
}

fn parse(biome: &serde_json::Value) -> Lists {
    let argument = &biome["attributes"]["minecraft:gameplay/natural_mob_spawns"]["argument"];
    let mut lists = Lists {
        world_gen_probability:
            biome["attributes"]["minecraft:gameplay/creature_world_gen_spawn_probability"]
                .as_f64()
                .map_or(0.1, |p| p as f32),
        ..Lists::default()
    };
    for category in Category::ALL {
        let key = match category {
            Category::Monster => "monster",
            Category::Creature => "creature",
            Category::Ambient => "ambient",
            Category::Axolotls => "axolotls",
            Category::UndergroundWaterCreature => "underground_water_creature",
            Category::WaterCreature => "water_creature",
            Category::WaterAmbient => "water_ambient",
        };
        lists.by_category[index(category)] = entries(&argument["spawns_by_category"][key]);
    }
    if let Some(costs) = argument["spawn_costs"].as_object() {
        for (name, value) in costs {
            if let (Some(kind), Some(charge), Some(budget)) = (
                MobKind::from_name(name),
                value["charge"].as_f64(),
                value["energy_budget"].as_f64(),
            ) {
                lists.costs.insert(
                    kind,
                    SpawnCost {
                        charge,
                        energy_budget: budget,
                    },
                );
            }
        }
    }
    lists
}

/// The modelled kinds of one category. A fixed `count` or a `uniform` range gives the group size.
fn entries(list: &serde_json::Value) -> Vec<SpawnEntry> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let kind = MobKind::from_name(entry["type"].as_str()?)?;
            let (min, max) = match &entry["count"] {
                serde_json::Value::Number(n) => {
                    let n = i32::try_from(n.as_i64()?).ok()?;
                    (n, n)
                }
                range => (
                    i32::try_from(range["min_inclusive"].as_i64()?).ok()?,
                    i32::try_from(range["max_inclusive"].as_i64()?).ok()?,
                ),
            };
            Some(SpawnEntry {
                kind,
                weight: i32::try_from(entry["weight"].as_i64()?).ok()?,
                min,
                max: max.max(min),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_fixed_or_uniform_and_every_category_is_parsed() {
        let json = serde_json::json!({"attributes": {"minecraft:gameplay/natural_mob_spawns": {
            "argument": {"spawn_costs": {"minecraft:enderman": {"charge": 1.0, "energy_budget": 0.12}},
              "spawns_by_category": {"creature": [
                {"type": "minecraft:wolf", "count": 4, "weight": 8},
                {"type": "minecraft:cow", "count": {"type": "minecraft:uniform",
                    "min_inclusive": 2, "max_inclusive": 3}, "weight": 4},
                {"type": "minecraft:armor_stand", "count": 1, "weight": 2}],
              "ambient": [{"type": "minecraft:bat", "count": 8, "weight": 10}],
              "water_ambient": [{"type": "minecraft:cod", "count": {"type": "minecraft:uniform",
                    "min_inclusive": 3, "max_inclusive": 6}, "weight": 15}]}}}}});
        let lists = parse(&json);
        let creature = &lists.by_category[index(Category::Creature)];
        assert_eq!(
            creature,
            &vec![
                SpawnEntry {
                    kind: MobKind::Wolf,
                    weight: 8,
                    min: 4,
                    max: 4
                },
                SpawnEntry {
                    kind: MobKind::Cow,
                    weight: 4,
                    min: 2,
                    max: 3
                },
            ],
            "unmodelled kinds are dropped"
        );
        assert_eq!(
            lists.by_category[index(Category::Ambient)][0].kind,
            MobKind::Bat
        );
        assert_eq!(lists.by_category[index(Category::WaterAmbient)][0].max, 6);
        assert!(lists.by_category[index(Category::Monster)].is_empty());
        assert_eq!(
            lists.costs.get(&MobKind::Enderman),
            Some(&SpawnCost {
                charge: 1.0,
                energy_budget: 0.12
            })
        );
    }

    #[test]
    fn the_real_taiga_spawns_wolves_and_the_deep_ocean_squid_when_the_data_is_there() {
        let Some(list) = spawns("minecraft:taiga", Category::Creature) else {
            return;
        };
        assert!(list.iter().any(|e| e.kind == MobKind::Wolf));
        assert!(
            !spawns("minecraft:plains", Category::Creature)
                .unwrap()
                .iter()
                .any(|e| e.kind == MobKind::Wolf)
        );
        assert!(
            spawns("minecraft:deep_ocean", Category::WaterCreature)
                .unwrap()
                .iter()
                .any(|e| e.kind == MobKind::Squid)
        );
        assert!(
            spawns("minecraft:dripstone_caves", Category::Monster).is_some()
                && spawns("minecraft:lush_caves", Category::Axolotls)
                    .unwrap()
                    .iter()
                    .any(|e| e.kind == MobKind::Axolotl)
        );
        assert!(cost("minecraft:soul_sand_valley", MobKind::Skeleton).is_some());
        assert!(cost("minecraft:plains", MobKind::Skeleton).is_none());
    }

    #[test]
    fn structure_overrides_replace_the_lists() {
        if structure("minecraft:swamp_hut", Category::Monster).is_none() {
            return;
        }
        let hut = structure("minecraft:swamp_hut", Category::Monster).unwrap();
        assert_eq!(hut.len(), 1);
        assert_eq!(hut[0].kind, MobKind::Witch);
        assert_eq!(
            structure("minecraft:monument", Category::Monster).unwrap()[0].kind,
            MobKind::Guardian
        );
        assert!(
            structure("minecraft:trial_chambers", Category::Monster)
                .unwrap()
                .is_empty(),
            "an empty override stops natural spawns inside"
        );
        assert!(structure("minecraft:fortress", Category::Creature).is_none());
    }
}
