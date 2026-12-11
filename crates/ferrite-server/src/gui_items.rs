//! Item catalog for the GUI item picker.
//!
//! Categories come from the official 26.3 item tags, so the picker's tabs mirror how vanilla
//! groups gear (swords, tools, armour, food) instead of guessing from item names. The block
//! category is the intersection with the block registry.

use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// One row in the picker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemEntry {
    pub id: String,
    pub category: String,
}

/// The vanilla data root next to the cwd or the executable (portable ZIP layout).
pub fn vanilla_data_root() -> Option<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        roots.push(dir.to_path_buf());
    }
    if let Some(root) = std::env::var_os("FERRITE_VANILLA_ROOT") {
        roots.push(PathBuf::from(root));
    }
    for suffix in ["vanilla/26.3/generated", "generated"] {
        for root in &roots {
            let path = root.join(suffix);
            if path.join("reports/registries.json").is_file() {
                return Some(path);
            }
        }
    }
    None
}

fn tag_values(root: &Path, tag: &str) -> Vec<String> {
    let Ok(text) =
        std::fs::read_to_string(root.join(format!("data/minecraft/tags/item/{tag}.json")))
    else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    value
        .get("values")
        .and_then(|values| values.as_array())
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str())
                .filter(|value| !value.starts_with('#'))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Every item in the 26.3 registry, bucketed into the picker tabs.
pub fn catalog() -> Vec<ItemEntry> {
    vanilla_data_root()
        .map(|root| catalog_from(&root))
        .unwrap_or_default()
}

pub fn catalog_from(root: &Path) -> Vec<ItemEntry> {
    let Ok(text) = std::fs::read_to_string(root.join("reports/registries.json")) else {
        return Vec::new();
    };
    let Ok(registry) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    let entries = |key: &str| {
        registry
            .get(key)
            .and_then(|value| value.get("entries"))
            .and_then(|value| value.as_object())
            .map(|entries| entries.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default()
    };
    let items = entries("minecraft:item");
    if items.is_empty() {
        return Vec::new();
    }
    let blocks: HashSet<String> = entries("minecraft:block").into_iter().collect();

    let mut categories: HashMap<String, String> = HashMap::new();
    {
        let mut assign = |tag: &str, category: &str| {
            for id in tag_values(root, tag) {
                categories.entry(id).or_insert_with(|| category.to_owned());
            }
        };
        assign("swords", "무기");
        assign("axes", "도구");
        assign("pickaxes", "도구");
        assign("shovels", "도구");
        assign("hoes", "도구");
        assign("fishing_rods", "도구");
        assign("head_armor", "방어구");
        assign("chest_armor", "방어구");
        assign("leg_armor", "방어구");
        assign("foot_armor", "방어구");
        assign("fishes", "음식");
        assign("piglin_food", "음식");
    }
    // Vanilla has no single `foods` tag; these are the cooked/plant foods missing from
    // `piglin_food`/`fishes`.
    for food in [
        "apple",
        "golden_apple",
        "enchanted_golden_apple",
        "bread",
        "carrot",
        "golden_carrot",
        "potato",
        "baked_potato",
        "poisonous_potato",
        "beetroot",
        "beetroot_soup",
        "mushroom_stew",
        "rabbit_stew",
        "melon_slice",
        "sweet_berries",
        "glow_berries",
        "cookie",
        "cake",
        "pumpkin_pie",
        "honey_bottle",
        "dried_kelp",
    ] {
        categories
            .entry(format!("minecraft:{food}"))
            .or_insert_with(|| "음식".to_owned());
    }

    let mut out: Vec<ItemEntry> = items
        .into_iter()
        .map(|id| {
            let category = categories.get(&id).cloned().unwrap_or_else(|| {
                if blocks.contains(&id) {
                    "블록".to_owned()
                } else {
                    "재료".to_owned()
                }
            });
            ItemEntry { id, category }
        })
        .collect();
    out.sort_by(|left, right| left.id.cmp(&right.id));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, relative: &str, body: &str) {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    #[test]
    fn tags_and_the_block_registry_classify_items() {
        let root = tempfile::tempdir().unwrap();
        write(
            root.path(),
            "reports/registries.json",
            r#"{
              "minecraft:item": {"entries": {
                "minecraft:diamond_sword": {},
                "minecraft:iron_pickaxe": {},
                "minecraft:diamond_helmet": {},
                "minecraft:cooked_beef": {},
                "minecraft:bread": {},
                "minecraft:oak_planks": {},
                "minecraft:stick": {}
              }},
              "minecraft:block": {"entries": {"minecraft:oak_planks": {}}}
            }"#,
        );
        write(
            root.path(),
            "data/minecraft/tags/item/swords.json",
            r#"{"values": ["minecraft:diamond_sword"]}"#,
        );
        write(
            root.path(),
            "data/minecraft/tags/item/pickaxes.json",
            r##"{"values": ["minecraft:iron_pickaxe", "#minecraft:ignored_nested"]}"##,
        );
        write(
            root.path(),
            "data/minecraft/tags/item/head_armor.json",
            r#"{"values": ["minecraft:diamond_helmet"]}"#,
        );
        write(
            root.path(),
            "data/minecraft/tags/item/piglin_food.json",
            r#"{"values": ["minecraft:cooked_beef"]}"#,
        );

        let catalog = catalog_from(root.path());
        let category = |id: &str| {
            catalog
                .iter()
                .find(|entry| entry.id == id)
                .map(|entry| entry.category.as_str())
        };
        assert_eq!(category("minecraft:diamond_sword"), Some("무기"));
        assert_eq!(category("minecraft:iron_pickaxe"), Some("도구"));
        assert_eq!(category("minecraft:diamond_helmet"), Some("방어구"));
        assert_eq!(category("minecraft:cooked_beef"), Some("음식"));
        assert_eq!(category("minecraft:bread"), Some("음식"));
        assert_eq!(category("minecraft:oak_planks"), Some("블록"));
        assert_eq!(category("minecraft:stick"), Some("재료"));
        assert_eq!(catalog.len(), 7);
    }

    #[test]
    fn a_missing_registry_yields_an_empty_catalog() {
        let root = tempfile::tempdir().unwrap();
        assert!(catalog_from(root.path()).is_empty());
    }
}
