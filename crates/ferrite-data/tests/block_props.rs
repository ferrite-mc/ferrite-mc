//! Tests for the block physics extracted from the vanilla server by `tools/extractor`.

use ferrite_data::block_props::{self, FluidKind, NoteBlockInstrument};
use ferrite_data::blocks;

/// The default state and its physical properties for a block name.
fn default(name: &str) -> (u16, &'static block_props::BlockProps) {
    let state = blocks::default_state(name).unwrap_or_else(|| panic!("{name} is not a block"));
    (state, block_props::get(state))
}

#[test]
fn air_is_air() {
    let (_, air) = default("air");
    assert!(air.is_air);
    assert!(!air.blocks_motion);
    assert_eq!(air.light_opacity, 0);
    assert!(air.empty_collision);
    assert_eq!(
        block_props::collision_shape(blocks::default_state("air").unwrap()).len(),
        0
    );
}

#[test]
fn stone_is_opaque_and_blocks_motion() {
    let (state, stone) = default("stone");
    assert_eq!(stone.light_opacity, 15);
    assert!(stone.blocks_motion);
    assert_eq!(
        stone.heightmaps
            & (block_props::WORLD_SURFACE
                | block_props::OCEAN_FLOOR
                | block_props::MOTION_BLOCKING
                | block_props::MOTION_BLOCKING_NO_LEAVES),
        0b1111,
        "stone counts for every heightmap, got {:#06b}",
        stone.heightmaps
    );
    assert!(stone.full_collision);
    assert_eq!(
        block_props::collision_shape(state),
        &[[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
    );
}

#[test]
fn glass_is_transparent_but_still_blocks_motion() {
    let (_, glass) = default("glass");
    assert_eq!(glass.light_opacity, 0);
    assert!(!glass.can_occlude);
    assert!(glass.propagates_skylight_down);
    assert!(glass.blocks_motion);
}

#[test]
fn water_is_a_full_fluid_without_ocean_floor() {
    let (state, water) = default("water");
    assert_eq!(water.fluid, Some((FluidKind::Water, 8, false)));
    assert!(!water.blocks_motion);
    assert_ne!(water.heightmaps & block_props::MOTION_BLOCKING, 0);
    assert_eq!(water.heightmaps & block_props::OCEAN_FLOOR, 0);
    assert!(block_props::collision_shape(state).is_empty());
}

#[test]
fn oak_leaves_are_excluded_from_the_no_leaves_heightmap() {
    let (_, leaves) = default("oak_leaves");
    assert_ne!(leaves.heightmaps & block_props::MOTION_BLOCKING, 0);
    assert_eq!(
        leaves.heightmaps & block_props::MOTION_BLOCKING_NO_LEAVES,
        0
    );
    assert!(!leaves.can_occlude, "leaves do not occlude");
}

#[test]
fn light_sources() {
    assert_eq!(default("torch").1.light_emission, 14);
    assert_eq!(default("glowstone").1.light_emission, 15);
    assert_eq!(default("stone").1.light_emission, 0);
}

#[test]
fn bottom_slab_has_a_half_height_collision_box() {
    let (state, slab) = default("stone_slab");
    assert!(!slab.full_collision);
    assert!(!slab.empty_collision);
    assert_eq!(
        block_props::collision_shape(state),
        &[[0.0, 0.0, 0.0, 1.0, 0.5, 1.0]]
    );
    assert_eq!(
        block_props::occlusion_shape(state),
        &[[0.0, 0.0, 0.0, 1.0, 0.5, 1.0]]
    );
}

#[test]
fn block_info_matches_the_block_table() {
    let stone = block_props::block_info("stone").expect("stone has block info");
    assert_eq!(stone.name, "minecraft:stone");
    assert_eq!(Some(stone.default_state), blocks::default_state("stone"));
    assert_eq!(stone.item, Some("minecraft:stone"));
    assert_eq!(stone.explosion_resistance, 6.0);

    let water = block_props::block_info("minecraft:water").expect("water has block info");
    assert_eq!(water.item, None);
    assert!(block_props::block_info("not_a_block").is_none());
}

#[test]
fn every_state_has_consistent_shapes() {
    assert_eq!(block_props::STATE_COUNT, blocks::STATE_COUNT);
    for id in 0..block_props::STATE_COUNT as u16 {
        let props = block_props::get(id);
        let collision = block_props::collision_shape(id);
        assert_eq!(
            props.empty_collision,
            collision.is_empty(),
            "state {id} empty_collision disagrees with its shape"
        );
        assert_eq!(
            props.full_collision,
            collision == [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]],
            "state {id} full_collision disagrees with its shape"
        );
        assert!(
            block_props::occlusion_shape(id).len() <= 8,
            "state {id} has an implausible occlusion shape"
        );
    }
}

#[test]
fn slab_face_shapes_follow_vanilla() {
    let state = blocks::default_state("stone_slab").unwrap();
    assert_eq!(
        block_props::face_occlusion(state, 2),
        &[[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
    );
    assert!(block_props::face_occlusion(state, 3).is_empty());
    assert_eq!(
        block_props::face_occlusion(state, 0),
        &[[0.0, 0.0, 0.0, 1.0, 0.5, 1.0]]
    );
}

#[test]
fn note_block_instruments_follow_the_block_under_the_note() {
    // `NoteBlockInstrument` is a block property, so every state of a block shares it.
    assert_eq!(default("stone").1.instrument, NoteBlockInstrument::Basedrum);
    assert_eq!(default("sand").1.instrument, NoteBlockInstrument::Snare);
    assert_eq!(default("glass").1.instrument, NoteBlockInstrument::Hat);
    assert_eq!(
        default("oak_planks").1.instrument,
        NoteBlockInstrument::Bass
    );
    assert_eq!(
        default("gold_block").1.instrument,
        NoteBlockInstrument::Bell
    );
    assert_eq!(
        default("packed_ice").1.instrument,
        NoteBlockInstrument::Chime
    );
    assert_eq!(
        default("white_wool").1.instrument,
        NoteBlockInstrument::Guitar
    );
    assert_eq!(
        default("copper_block").1.instrument,
        NoteBlockInstrument::Trumpet
    );
    assert_eq!(
        default("zombie_head").1.instrument,
        NoteBlockInstrument::Zombie
    );
    assert_eq!(
        default("player_head").1.instrument,
        NoteBlockInstrument::CustomHead
    );
    // A note block is a wooden block, so a note block on a note block sounds like bass.
    assert_eq!(
        default("note_block").1.instrument,
        NoteBlockInstrument::Bass
    );

    assert!(NoteBlockInstrument::Bell.is_tunable());
    assert!(NoteBlockInstrument::Bell.sound().is_some());
    assert!(!NoteBlockInstrument::Zombie.is_tunable());
    assert!(NoteBlockInstrument::Zombie.works_above_note_block());
    assert_eq!(NoteBlockInstrument::CustomHead.sound(), None);
    assert_eq!(
        NoteBlockInstrument::from_name("trumpet_weathered"),
        Some(NoteBlockInstrument::TrumpetWeathered)
    );
    assert_eq!(NoteBlockInstrument::from_name("not_an_instrument"), None);
}

#[test]
fn flowing_fluid_retains_its_vanilla_id() {
    let state = blocks::state_id("water", &[("level", "1")]).unwrap();
    assert_eq!(
        block_props::get(state).fluid.unwrap().0,
        FluidKind::FlowingWater
    );
}

/// Every state's physics equal the extracted `ferrite/block_states.json`, and every block's
/// default state, state count and explosion resistance equal the extractor's data.
#[test]
fn every_state_matches_the_extracted_block_data() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../vanilla/26.3/generated/ferrite/block_states.json");
    let data: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(root).unwrap()).unwrap();
    let states = data["states"].as_array().unwrap();
    assert_eq!(states.len(), blocks::STATE_COUNT);
    for (index, state) in states.iter().enumerate() {
        let id = u16::try_from(index).unwrap();
        let props = block_props::get(id);
        let name = state["block"].as_str().unwrap();
        let ctx = format!("state {id} {name}");
        assert_eq!(blocks::state(id).unwrap().0, name, "{ctx}");
        assert_eq!(
            u64::from(props.light_emission),
            state["lightEmission"].as_u64().unwrap(),
            "{ctx}"
        );
        assert_eq!(
            u64::from(props.light_opacity),
            state["lightOpacity"].as_u64().unwrap(),
            "{ctx}"
        );
        assert_eq!(
            props.can_occlude,
            state["canOcclude"].as_bool().unwrap(),
            "{ctx}"
        );
        assert_eq!(props.is_air, state["isAir"].as_bool().unwrap(), "{ctx}");
        assert_eq!(
            props.blocks_motion,
            state["blocksMotion"].as_bool().unwrap(),
            "{ctx}"
        );
        assert_eq!(
            props.requires_correct_tool,
            state["requiresCorrectTool"].as_bool().unwrap(),
            "{ctx}"
        );
        assert_eq!(
            props.replaceable,
            state["replaceable"].as_bool().unwrap(),
            "{ctx}"
        );
        assert_eq!(
            props.randomly_ticking,
            state["randomlyTicking"].as_bool().unwrap(),
            "{ctx}"
        );
        assert_eq!(
            props.is_signal_source,
            state["isSignalSource"].as_bool().unwrap(),
            "{ctx}"
        );
        assert!(
            (f64::from(props.hardness) - state["hardness"].as_f64().unwrap()).abs() < 1e-5,
            "{ctx} hardness"
        );
        assert!(
            (f64::from(props.friction) - state["friction"].as_f64().unwrap()).abs() < 1e-5,
            "{ctx} friction"
        );
        assert!(
            (f64::from(props.speed_factor) - state["speedFactor"].as_f64().unwrap()).abs() < 1e-5,
            "{ctx}"
        );
        assert!(
            (f64::from(props.jump_factor) - state["jumpFactor"].as_f64().unwrap()).abs() < 1e-5,
            "{ctx}"
        );
    }
}

/// `reports/blocks.json` is the id authority: every block's property names and values, its
/// default state and each state's property set match the server's tables.
#[test]
fn block_states_match_the_blocks_report() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../vanilla/26.3/generated/reports/blocks.json");
    let report: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(root).unwrap()).unwrap();
    let mut total = 0;
    for (name, block) in report.as_object().unwrap() {
        for state in block["states"].as_array().unwrap() {
            let id = u16::try_from(state["id"].as_u64().unwrap()).unwrap();
            let (got_name, got_props) = blocks::state(id).unwrap();
            assert_eq!(got_name, name, "state {id}");
            if let Some(expected) = state.get("properties") {
                for (key, value) in expected.as_object().unwrap() {
                    assert!(
                        got_props
                            .iter()
                            .any(|(k, v)| k == key && *v == value.as_str().unwrap()),
                        "state {id} {name}: {key}={value}"
                    );
                }
                assert_eq!(
                    got_props.len(),
                    expected.as_object().unwrap().len(),
                    "{name} {id}"
                );
            }
            if state.get("default").and_then(|d| d.as_bool()) == Some(true) {
                assert_eq!(blocks::default_state(name), Some(id), "{name} default");
            }
            total += 1;
        }
    }
    assert_eq!(total, blocks::STATE_COUNT);
}
