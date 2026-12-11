//! Item defaults against the 26.3 item component reports: every item's stack size, durability
//! and food values equal the report's.

use ferrite_item::{Component, ItemStack, component_ids};
use std::path::PathBuf;

#[test]
fn every_item_default_matches_its_component_report() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../vanilla/26.3/generated/reports/minecraft/components/item");
    let mut seen = 0;
    for entry in std::fs::read_dir(&dir).expect("item component reports") {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
        let report: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let components = &report["components"];
        let stack = ItemStack::from_name(&name).unwrap_or_else(|| panic!("unknown item {name}"));
        let size = components["minecraft:max_stack_size"].as_i64().unwrap_or(1);
        assert_eq!(i64::from(stack.max_stack_size()), size, "{name} stack size");
        let damage = components["minecraft:max_damage"].as_i64();
        assert_eq!(
            stack.max_damage().map(i64::from),
            damage,
            "{name} max damage"
        );
        let food = &components["minecraft:food"];
        let have = stack.effective_component(component_ids::FOOD);
        match (food.is_object(), have) {
            (true, Some(Component::Food(have))) => {
                assert_eq!(
                    i64::from(have.nutrition),
                    food["nutrition"].as_i64().unwrap(),
                    "{name}"
                );
                let saturation = food["saturation"].as_f64().unwrap();
                assert!(
                    (f64::from(have.saturation) - saturation).abs() < 1e-4,
                    "{name}"
                );
                assert_eq!(
                    have.can_always_eat,
                    food["can_always_eat"].as_bool().unwrap_or(false),
                    "{name} can_always_eat"
                );
            }
            (false, None) => {}
            (expected, got) => panic!("{name}: food in report {expected}, in server {got:?}"),
        }
        seen += 1;
    }
    assert!(seen > 1_300, "{seen}");
}
