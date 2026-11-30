//! Jigsaw structure blocks: places the templates of every placed piece into a chunk, the way
//! `PoolElementStructurePiece.postProcess` and `StructureTemplate.placeInWorld` do for one chunk
//! box. Written from the behaviour of the 26.3 server; no Mojang code or assets.
//!
//! Callers: `rust_gen` after terrain generation and before decoration. Data in: the pieces of a
//! structure start (`assembly::Piece`: templates, position, rotation, processors), the chunk's
//! block array and surface heights; data out: the blocks and block entities inside the chunk.
//!
//! Per template block, in vanilla's order: `BlockIgnore(structure_block)`, jigsaw replacement
//! (done by `Template`), the element's processor list (`rule`, `protected_blocks`,
//! `block_rot`), then the terrain-matching `GravityProcessor`; the result is rotated and
//! written when it lies inside the chunk. Not modelled: the `capped` processor, template
//! entities, waterlogging beyond `waterlogged` blocks standing in water.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use ferrite_nbt::Compound;
use ferrite_worldgen::random::get_seed;
use serde_json::Value;

use super::assembly::Piece;
use super::fortress::Legacy;
use crate::game::structure_template::{Mirror, Rotation, Template, transform_state};

type Members = Arc<std::collections::HashSet<String>>;

/// `RuleTest`: one input or location predicate.
enum Test {
    AlwaysTrue,
    BlockMatch(String),
    RandomBlockMatch(String, f32),
    TagMatch(Option<Members>),
    StateMatch(Option<u16>),
}

struct Rule {
    input: Test,
    location: Test,
    output: Option<u16>,
}

enum Processor {
    Rule(Vec<Rule>),
    Protected(Option<Members>),
    BlockRot {
        rottable: Option<Members>,
        integrity: f32,
    },
    /// A processor this module does not model (`capped`, ...); it leaves blocks alone.
    Other,
}

fn norm(name: &str) -> &str {
    name.trim_start_matches("minecraft:")
}

fn block_name(state: u16) -> &'static str {
    ferrite_data::blocks::state(state).map_or("", |(name, _)| norm(name))
}

fn parse_state_json(value: &Value) -> Option<u16> {
    match value {
        Value::String(text) => crate::game::structure_template::parse_state(text),
        Value::Object(map) => {
            let name = map
                .get("Name")
                .or_else(|| map.get("name"))
                .or_else(|| map.get("id"))?
                .as_str()?;
            let props: Vec<(String, String)> = map
                .get("Properties")
                .or_else(|| map.get("properties"))
                .and_then(Value::as_object)
                .map(|o| {
                    o.iter()
                        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                        .collect()
                })
                .unwrap_or_default();
            let refs: Vec<(&str, &str)> = props
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            ferrite_data::blocks::state_id(name, &refs)
        }
        _ => None,
    }
}

fn parse_test(json: &Value) -> Test {
    let kind = json
        .get("predicate_type")
        .and_then(Value::as_str)
        .map_or("", norm);
    let block = || {
        json.get("block")
            .and_then(Value::as_str)
            .map(|b| norm(b).to_owned())
            .unwrap_or_default()
    };
    match kind {
        "block_match" => Test::BlockMatch(block()),
        "random_block_match" => Test::RandomBlockMatch(
            block(),
            json.get("probability")
                .and_then(Value::as_f64)
                .unwrap_or(0.0) as f32,
        ),
        "tag_match" => Test::TagMatch(
            json.get("tag")
                .and_then(Value::as_str)
                .and_then(crate::game::block_tags::members),
        ),
        "blockstate_match" => Test::StateMatch(json.get("block_state").and_then(parse_state_json)),
        _ => Test::AlwaysTrue,
    }
}

fn parse_processor(json: &Value) -> Processor {
    let kind = json
        .get("processor_type")
        .and_then(Value::as_str)
        .map_or("", norm);
    match kind {
        "rule" => Processor::Rule(
            json.get("rules")
                .and_then(Value::as_array)
                .map(|rules| {
                    rules
                        .iter()
                        .map(|r| Rule {
                            input: parse_test(r.get("input_predicate").unwrap_or(&Value::Null)),
                            location: parse_test(
                                r.get("location_predicate").unwrap_or(&Value::Null),
                            ),
                            output: r.get("output_state").and_then(parse_state_json),
                        })
                        .collect()
                })
                .unwrap_or_default(),
        ),
        "protected_blocks" => Processor::Protected(
            json.get("value")
                .and_then(Value::as_str)
                .and_then(crate::game::block_tags::members),
        ),
        "block_rot" => Processor::BlockRot {
            rottable: json
                .get("rottable_blocks")
                .and_then(Value::as_str)
                .and_then(crate::game::block_tags::members),
            integrity: json.get("integrity").and_then(Value::as_f64).unwrap_or(1.0) as f32,
        },
        _ => Processor::Other,
    }
}

/// The processors of a pool element's `processors` field: a list name or an inline list.
fn processors(root: &Path, spec: &Value) -> Arc<Vec<Processor>> {
    type Cache = Mutex<HashMap<String, Arc<Vec<Processor>>>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let key = spec.to_string();
    if let Some(hit) = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
    {
        return hit.clone();
    }
    let list: Option<Value> = match spec {
        Value::String(name) => std::fs::read_to_string(
            root.join(format!("worldgen/processor_list/{}.json", norm(name))),
        )
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok()),
        Value::Object(_) => Some(spec.clone()),
        _ => None,
    };
    let compiled = Arc::new(
        list.as_ref()
            .and_then(|l| l.get("processors"))
            .and_then(Value::as_array)
            .map(|items| items.iter().map(parse_processor).collect::<Vec<_>>())
            .unwrap_or_default(),
    );
    CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, compiled.clone());
    compiled
}

fn template(location: &str) -> Option<Arc<Template>> {
    type Cache = Mutex<HashMap<String, Option<Arc<Template>>>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let mut cache = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    cache
        .entry(location.to_owned())
        .or_insert_with(|| Template::load(location).map(Arc::new))
        .clone()
}

/// The chunk a piece is placed into: its blocks and the first free height of each column.
pub(super) struct ChunkView<'a> {
    pub blocks: &'a [u16],
    pub min_y: i32,
    pub max_y: i32,
    pub base_x: i32,
    pub base_z: i32,
    /// `WORLD_SURFACE_WG` of each column (`z * 16 + x`), as the first free y.
    pub surface: &'a [i32; 256],
}

impl ChunkView<'_> {
    fn state(&self, x: i32, y: i32, z: i32) -> Option<u16> {
        let (lx, lz) = (x - self.base_x, z - self.base_z);
        if !(0..16).contains(&lx) || !(0..16).contains(&lz) || y < self.min_y || y > self.max_y {
            return None;
        }
        self.blocks
            .get((y - self.min_y) as usize * 256 + lz as usize * 16 + lx as usize)
            .copied()
    }
}

/// A block of a piece, inside the chunk.
pub(super) struct PlacedBlock {
    pub pos: [i32; 3],
    pub state: u16,
    pub nbt: Option<Compound>,
}

fn rule_test(test: &Test, state: u16, random: &mut Legacy) -> bool {
    match test {
        Test::AlwaysTrue => true,
        Test::BlockMatch(block) => block_name(state) == block,
        Test::RandomBlockMatch(block, probability) => {
            block_name(state) == block && random.next_float() < *probability
        }
        Test::TagMatch(Some(tag)) => {
            let name = block_name(state);
            tag.contains(name) || tag.contains(&format!("minecraft:{name}"))
        }
        Test::TagMatch(None) => false,
        Test::StateMatch(expected) => *expected == Some(state),
    }
}

fn in_tag(tag: &Members, state: u16) -> bool {
    let name = block_name(state);
    tag.contains(name) || tag.contains(&format!("minecraft:{name}"))
}

/// `waterlogged=false` becomes `true` for a block standing in water.
fn waterlog(state: u16) -> u16 {
    let Some((name, props)) = ferrite_data::blocks::state(state) else {
        return state;
    };
    if !props.contains(&("waterlogged", "false")) {
        return state;
    }
    let changed: Vec<(&str, &str)> = props
        .iter()
        .map(|&(k, v)| {
            if k == "waterlogged" {
                (k, "true")
            } else {
                (k, v)
            }
        })
        .collect();
    ferrite_data::blocks::state_id(name, &changed).unwrap_or(state)
}

/// The blocks of `piece` that fall inside `view`'s chunk.
pub(super) fn piece_blocks(root: &Path, piece: &Piece, view: &ChunkView<'_>) -> Vec<PlacedBlock> {
    let mut out = Vec::new();
    let b = piece.bounds;
    if b[0] > view.base_x + 15
        || b[3] < view.base_x
        || b[2] > view.base_z + 15
        || b[5] < view.base_z
    {
        return out;
    }
    let rotation = Rotation::from_steps(piece.rotation);
    for part in &piece.templates {
        let Some(template) = template(&part.location) else {
            continue;
        };
        let list = processors(root, &part.processors);
        for (local, state, nbt) in template.raw_blocks() {
            let name = block_name(state);
            if name == "structure_block" || name == "structure_void" {
                continue;
            }
            if part.ignore_air && name == "air" {
                continue;
            }
            let [lx, ly, lz] = local;
            let (rx, rz) = match rotation {
                Rotation::None => (lx, lz),
                Rotation::Clockwise90 => (-lz, lx),
                Rotation::Clockwise180 => (-lx, -lz),
                Rotation::CounterClockwise90 => (lz, -lx),
            };
            let (x, mut y, z) = (
                piece.position[0] + rx,
                piece.position[1] + ly,
                piece.position[2] + rz,
            );
            // The processors run on the unrotated state at the transformed position.
            let mut state = state;
            let mut keep = true;
            let mut random = Legacy::new(get_seed(x, y, z) as i64);
            let location = view.state(x, y, z);
            for processor in list.iter() {
                match processor {
                    Processor::Rule(rules) => {
                        let Some(location) = location else { continue };
                        for rule in rules {
                            if rule_test(&rule.input, state, &mut random)
                                && rule_test(&rule.location, location, &mut random)
                            {
                                if let Some(output) = rule.output {
                                    state = output;
                                }
                                break;
                            }
                        }
                    }
                    Processor::Protected(tag) => {
                        if let (Some(tag), Some(location)) = (tag, location)
                            && in_tag(tag, location)
                        {
                            keep = false;
                        }
                    }
                    Processor::BlockRot {
                        rottable,
                        integrity,
                    } => {
                        let applies = rottable.as_ref().is_none_or(|tag| in_tag(tag, state));
                        if applies && random.next_float() > *integrity {
                            keep = false;
                        }
                    }
                    Processor::Other => {}
                }
                if !keep {
                    break;
                }
            }
            if !keep {
                continue;
            }
            // `GravityProcessor(WORLD_SURFACE_WG, -1)` of terrain-matching elements.
            if !part.rigid {
                let (cx, cz) = (x - view.base_x, z - view.base_z);
                if !(0..16).contains(&cx) || !(0..16).contains(&cz) {
                    continue;
                }
                y = view.surface[(cz * 16 + cx) as usize] - 1 + ly;
            }
            if x < view.base_x
                || x > view.base_x + 15
                || z < view.base_z
                || z > view.base_z + 15
                || y < view.min_y
                || y > view.max_y
            {
                continue;
            }
            let mut state = transform_state(state, rotation, Mirror::None);
            if view
                .state(x, y, z)
                .is_some_and(|s| block_name(s) == "water")
            {
                state = waterlog(state);
            }
            out.push(PlacedBlock {
                pos: [x, y, z],
                state,
                nbt: nbt.cloned(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waterlogging_turns_the_flag_on() {
        let slab = ferrite_data::blocks::state_id("oak_slab", &[("waterlogged", "false")]).unwrap();
        let wet = waterlog(slab);
        assert_ne!(wet, slab);
        assert!(
            ferrite_data::blocks::state(wet)
                .unwrap()
                .1
                .contains(&("waterlogged", "true"))
        );
        let stone = ferrite_data::blocks::default_state("stone").unwrap();
        assert_eq!(waterlog(stone), stone);
    }

    #[test]
    fn output_states_accept_the_id_and_properties_spelling() {
        let state = parse_state_json(&serde_json::json!({
            "id": "minecraft:waxed_weathered_copper_bulb",
            "properties": {"lit": "true", "powered": "false"}
        }))
        .unwrap();
        let (name, props) = ferrite_data::blocks::state(state).unwrap();
        assert!(name.ends_with("waxed_weathered_copper_bulb"));
        assert!(props.contains(&("lit", "true")));
    }

    #[test]
    fn a_rule_replaces_a_matching_block_and_respects_the_location() {
        let spec: Value = serde_json::json!({"processors": [{
            "processor_type": "minecraft:rule",
            "rules": [{
                "input_predicate": {"predicate_type": "minecraft:block_match", "block": "minecraft:dirt_path"},
                "location_predicate": {"predicate_type": "minecraft:block_match", "block": "minecraft:water"},
                "output_state": {"Name": "minecraft:spruce_planks"}
            }]
        }]});
        let list = processors(Path::new("/nonexistent"), &spec);
        let Processor::Rule(rules) = &list[0] else {
            panic!("not a rule")
        };
        let mut random = Legacy::new(1);
        let path = ferrite_data::blocks::default_state("dirt_path").unwrap();
        let water = ferrite_data::blocks::default_state("water").unwrap();
        let stone = ferrite_data::blocks::default_state("stone").unwrap();
        assert!(rule_test(&rules[0].input, path, &mut random));
        assert!(rule_test(&rules[0].location, water, &mut random));
        assert!(!rule_test(&rules[0].location, stone, &mut random));
        assert_eq!(
            rules[0].output,
            ferrite_data::blocks::default_state("spruce_planks")
        );
    }
}
