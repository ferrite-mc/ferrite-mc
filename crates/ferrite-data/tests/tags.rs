//! Tests for the built-in registry tags generated from `data/minecraft/tags/**`.

use ferrite_data::tags;

/// Formats an integer with thousands separators (`20199` -> `20,199`).
fn grouped(value: usize) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[test]
fn built_in_tag_totals() {
    let registries = tags::registries().len();
    let count = tags::all().len();
    println!(
        "{registries} registries, {count} tags, {} resolved entries",
        grouped(tags::RESOLVED_ENTRIES)
    );

    assert_eq!(tags::REGISTRY_COUNT, registries);
    assert_eq!(tags::TAG_COUNT, count);
    assert_eq!(registries, 20);
    assert_eq!(count, 883);
    assert_eq!(tags::RESOLVED_ENTRIES, 20_199);
}

#[test]
fn logs_contain_oak_log() {
    assert!(tags::contains(
        "minecraft:block",
        "minecraft:logs",
        "minecraft:oak_log"
    ));
    assert!(tags::contains("block", "logs", "oak_log"));
    assert!(tags::contains_name("block", "logs", "oak_log"));
    assert_eq!(
        tags::get("minecraft:block", "minecraft:logs").map(tags::Tag::registry),
        Some("minecraft:block")
    );
    assert!(!tags::contains("block", "logs", "stone"));
}

#[test]
fn pickaxe_contains_stone() {
    let tag = tags::get("minecraft:block", "minecraft:mineable/pickaxe")
        .expect("#minecraft:mineable/pickaxe exists");
    assert!(tag.contains("stone"));
    assert!(tag.contains_name("stone"));
    assert!(tag.contains("minecraft:deepslate"));
    assert!(!tag.contains("oak_planks"));
}

#[test]
fn item_planks_contains_oak_planks() {
    let tag = tags::get("item", "planks").expect("#minecraft:planks exists");
    assert_eq!(tag.name(), "minecraft:planks");
    assert_eq!(tag.registry(), "minecraft:item");
    assert!(tag.contains_name("oak_planks"));
    assert!(tag.contains("minecraft:oak_planks"));
    assert!(!tag.contains("stone"));
}

#[test]
fn unknown_tags_and_registries_are_none() {
    assert!(tags::get("block", "not_a_tag").is_none());
    assert!(tags::get("not_a_registry", "logs").is_none());
    assert!(tags::get("entity_type", "logs").is_none());
    assert!(!tags::contains("block", "not_a_tag", "stone"));
    assert!(!tags::contains_name("item", "planks", "not_an_item"));
}

#[test]
fn tables_are_sorted_and_namespaced() {
    assert!(tags::registries().windows(2).all(|pair| pair[0] < pair[1]));

    let all = tags::all();
    assert!(all.windows(2).all(|pair| {
        (pair[0].registry(), pair[0].name()) < (pair[1].registry(), pair[1].name())
    }));
    for tag in all {
        assert!(tag.registry().starts_with("minecraft:"));
        assert!(tag.name().starts_with("minecraft:"));
        assert!(
            tag.entries().windows(2).all(|pair| pair[0] < pair[1]),
            "{} entries are not sorted and unique",
            tag.name()
        );
        assert!(
            tag.entries()
                .iter()
                .all(|entry| entry.starts_with("minecraft:")),
            "{} has a non-namespaced entry",
            tag.name()
        );
    }
}

#[test]
fn every_registry_has_a_tag() {
    for registry in tags::registries() {
        assert!(
            tags::all().iter().any(|tag| tag.registry() == *registry),
            "{registry} has no tags"
        );
    }
}

fn resolve(
    root: &std::path::Path,
    name: &str,
    seen: &mut std::collections::BTreeSet<String>,
    out: &mut std::collections::BTreeSet<String>,
) {
    if !seen.insert(name.to_owned()) {
        return;
    }
    let path = root.join(format!("{name}.json"));
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!("{}: {e}", path.display());
        }))
        .unwrap();
    for value in json["values"].as_array().unwrap() {
        let value = value
            .as_str()
            .or_else(|| value["id"].as_str())
            .unwrap()
            .trim_start_matches("minecraft:")
            .to_owned();
        match value.strip_prefix('#') {
            Some(inner) => resolve(root, inner.trim_start_matches("minecraft:"), seen, out),
            None => {
                out.insert(value);
            }
        }
    }
}

/// Every tag file of the data pack (including nested `#tag` references) resolves to exactly the
/// entries the server's tag table holds.
#[test]
fn every_tag_file_resolves_to_the_servers_set() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../vanilla/26.3/generated/data/minecraft/tags");
    let mut checked = 0;
    for registry in [
        "block",
        "item",
        "entity_type",
        "fluid",
        "game_event",
        "enchantment",
    ] {
        let dir = root.join(registry);
        let mut stack = vec![dir.clone()];
        while let Some(current) = stack.pop() {
            for entry in std::fs::read_dir(&current).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                let name = path
                    .strip_prefix(&dir)
                    .unwrap()
                    .with_extension("")
                    .to_string_lossy()
                    .replace('\\', "/");
                let mut expected = std::collections::BTreeSet::new();
                resolve(&dir, &name, &mut Default::default(), &mut expected);
                let tag = ferrite_data::tags::get(registry, &name)
                    .unwrap_or_else(|| panic!("{registry}/{name} is missing"));
                let got: std::collections::BTreeSet<String> = tag
                    .entries()
                    .iter()
                    .map(|e| e.trim_start_matches("minecraft:").to_owned())
                    .collect();
                assert_eq!(got, expected, "{registry}/{name}");
                checked += 1;
            }
        }
    }
    assert!(checked > 600, "{checked}");
}
