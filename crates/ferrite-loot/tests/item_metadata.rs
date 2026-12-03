//! `set_name`, `set_components`, `enchant_randomly` and the `entity_properties` condition are
//! evaluated, not passed through: each one changes the outcome of a roll.

use ferrite_loot::{EntityFacts, LootContext, LootStack, LootTables, Rng};
use ferrite_nbt::Tag;
use std::path::{Path, PathBuf};

struct Lcg(u64);

impl Rng for Lcg {
    fn next_int(&mut self, bound: i32) -> i32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) % bound.max(1) as u64) as i32
    }

    fn next_float(&mut self) -> f32 {
        self.next_int(1 << 24) as f32 / (1 << 24) as f32
    }
}

/// A loot directory written to a scratch folder, removed again on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str, tables: &[(&str, &str)]) -> Self {
        let root = std::env::temp_dir().join(format!("ferrite-loot-{name}-{}", std::process::id()));
        let dir = root.join("data/minecraft/loot_table");
        std::fs::create_dir_all(&dir).unwrap();
        for (id, json) in tables {
            let path = dir.join(format!("{id}.json"));
            std::fs::write(path, json).unwrap();
        }
        Self(root)
    }

    fn load(&self) -> LootTables {
        LootTables::load(self.0.join("data/minecraft/loot_table")).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn apply(tables: &LootTables, json: &str, stack: &mut LootStack) {
    let function = tables
        .parse_function(&serde_json::from_str(json).unwrap())
        .unwrap();
    function.apply_to(stack, &LootContext::default(), &mut Lcg(3));
}

#[test]
fn set_name_writes_the_name_component_chosen_by_target() {
    let scratch = Scratch::new("set-name", &[("empty", r#"{"pools": []}"#)]);
    let tables = scratch.load();
    let mut stack = LootStack::new("minecraft:stone");
    apply(
        &tables,
        r#"{"type":"minecraft:set_name","name":"Hi"}"#,
        &mut stack,
    );
    assert_eq!(
        stack.components.get("minecraft:custom_name"),
        Some(&Tag::String("Hi".to_owned()))
    );
    apply(
        &tables,
        r#"{"type":"minecraft:set_name","name":"Item","target":"item_name"}"#,
        &mut stack,
    );
    assert_eq!(
        stack.components.get("minecraft:item_name"),
        Some(&Tag::String("Item".to_owned()))
    );
}

#[test]
fn set_components_writes_each_listed_component() {
    let scratch = Scratch::new("set-components", &[("empty", r#"{"pools": []}"#)]);
    let tables = scratch.load();
    let mut stack = LootStack::new("minecraft:stone");
    apply(
        &tables,
        r#"{"type":"minecraft:set_components","components":{"minecraft:max_stack_size":16,"minecraft:rarity":"epic"}}"#,
        &mut stack,
    );
    assert_eq!(
        stack.components.get("minecraft:max_stack_size"),
        Some(&Tag::Int(16))
    );
    assert_eq!(
        stack.components.get("minecraft:rarity"),
        Some(&Tag::String("epic".to_owned()))
    );
}

#[test]
fn enchant_randomly_adds_one_enchantment_to_a_book() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../vanilla/26.3/generated/data/minecraft/loot_table");
    if !dir.is_dir() {
        return;
    }
    let tables = LootTables::load(dir).unwrap();
    let mut book = LootStack::new("minecraft:book");
    apply(
        &tables,
        r#"{"type":"minecraft:enchant_randomly"}"#,
        &mut book,
    );
    assert_eq!(book.item, "minecraft:enchanted_book");
    let Some(Tag::Compound(levels)) = book.components.get("minecraft:stored_enchantments") else {
        panic!("no stored enchantments: {:?}", book.components);
    };
    assert_eq!(levels.len(), 1, "{levels:?}");
}

const FIRE_ONLY: &str = r#"{
  "type": "minecraft:entity",
  "pools": [{"rolls": 1, "entries": [{
    "type": "minecraft:item", "name": "minecraft:cooked_beef",
    "conditions": [{"type": "minecraft:entity_properties", "entity": "this",
      "predicate": {"minecraft:flags": {"is_on_fire": true}}}]
  }]}]
}"#;

#[test]
fn entity_properties_is_evaluated_against_the_entity_facts() {
    let scratch = Scratch::new("entity-properties", &[("fire", FIRE_ONLY)]);
    let tables = scratch.load();
    let table = tables.get("minecraft:fire").unwrap();
    let roll = |on_fire: bool| {
        let context = LootContext {
            this_entity: Some(EntityFacts {
                entity_type: "minecraft:cow".to_owned(),
                on_fire,
                ..EntityFacts::default()
            }),
            ..LootContext::default()
        };
        table.roll(&context, &mut Lcg(1)).len()
    };
    assert_eq!(roll(true), 1);
    assert_eq!(roll(false), 0, "a cow that is not burning drops nothing");
}
