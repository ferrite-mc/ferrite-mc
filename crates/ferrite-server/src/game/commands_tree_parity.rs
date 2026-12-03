//! Tree-parity test: walks the live server tree (`dispatcher()`) through the public
//! `CommandDispatcher` API and diffs it, path by path, against the vanilla 26.3
//! `commands.json` report. Redirecting nodes are leaves on both sides.
//!
//! A difference is not automatically a gap. Every accepted difference is listed in
//! [`ALLOWED`] with its classification and reason (see `docs/COMMANDS-STATUS.md`); a new
//! difference, or an allow-list entry that no longer occurs, fails the test.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ferrite_command::{CommandDispatcher, NodeId, NodeKind};
use serde_json::Value;

use super::commands::{Source, dispatcher};

/// `(root, difference glob, class, reason)`. `*` in the glob matches any text; the root `*`
/// matches every root. Classes: `a` behaviour-equivalent layout, `c` cosmetic or an
/// extra-lenient extension, `x` a real gap with a written blocker in `docs/COMMANDS-STATUS.md`,
/// `o` owned by another lane (reported to it, not fixed here).
pub(super) const ALLOWED: &[(&str, &str, char, &str)] = &[
    // /execute layout.
    (
        "execute",
        "execute run: redirect vanilla=false ferrite=true",
        'a',
        "vanilla's `commands.json` omits `redirect` when the target is the root; Ferrite's live `run` node carries the root redirect as in Brigadier",
    ),
    // /gamerule: ferrite also registers the pre-26 camelCase names.
    (
        "gamerule",
        "gamerule *: only in ferrite",
        'c',
        "legacy camelCase gamerule names are accepted as aliases for backward compatibility (vanilla 26.3 only has the snake_case ids)",
    ),
    (
        "return",
        "return run: redirect vanilla=false ferrite=true",
        'a',
        "vanilla's `commands.json` omits `redirect` when the target is the root; Ferrite's live `run` node carries the root redirect and a result-capturing modifier as in Brigadier",
    ),
    // Non-vanilla roots.
    (
        "mspt",
        "mspt: root only in ferrite",
        'c',
        "Paper/Folia diagnostic command (intentional non-vanilla extension)",
    ),
    (
        "tps",
        "tps: root only in ferrite",
        'c',
        "Paper/Folia diagnostic command (intentional non-vanilla extension)",
    ),
    (
        "profile",
        "profile: root only in ferrite",
        'c',
        "Spark-style profiling command (intentional non-vanilla extension)",
    ),
    (
        "backup",
        "backup: root only in ferrite",
        'c',
        "Live non-blocking world backup command (intentional non-vanilla extension)",
    ),
    (
        "pregen",
        "pregen: root only in ferrite",
        'c',
        "Parallel chunk pregeneration command (intentional non-vanilla extension)",
    ),
];

/// `*` matches any run of characters.
fn glob(pattern: &[u8], text: &[u8]) -> bool {
    match pattern.split_first() {
        None => text.is_empty(),
        Some((b'*', rest)) => (0..=text.len()).any(|skip| glob(rest, &text[skip..])),
        Some((c, rest)) => text.first() == Some(c) && glob(rest, &text[1..]),
    }
}

/// Differences that match no allow-list entry, and entries that matched nothing.
pub(super) fn unexplained(all: &BTreeMap<String, Vec<String>>) -> (Vec<String>, Vec<&'static str>) {
    let mut used = vec![false; ALLOWED.len()];
    let mut bad = Vec::new();
    for (root, diffs) in all {
        for diff in diffs {
            let hit = ALLOWED.iter().position(|(r, g, _, _)| {
                (*r == "*" || r == root) && glob(g.as_bytes(), diff.as_bytes())
            });
            match hit {
                Some(i) => used[i] = true,
                None => bad.push(format!("[{root}] {diff}")),
            }
        }
    }
    let stale = ALLOWED
        .iter()
        .zip(used)
        .filter(|(_, used)| !used)
        .map(|((_, glob, _, _), _)| *glob)
        .collect();
    (bad, stale)
}

fn vanilla() -> Option<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../vanilla/26.3/generated/reports/commands.json");
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn ferrite_children(tree: &CommandDispatcher<Source>, id: NodeId) -> BTreeMap<String, NodeId> {
    tree.node(id)
        .children()
        .iter()
        .map(|c| (tree.node(*c).name().to_owned(), *c))
        .collect()
}

fn walk(
    tree: &CommandDispatcher<Source>,
    id: NodeId,
    vanilla: &Value,
    path: &str,
    out: &mut Vec<String>,
) {
    let node = tree.node(id);
    let v_exec = vanilla
        .get("executable")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if v_exec != node.is_executable() {
        out.push(format!(
            "{path}: executable vanilla={v_exec} ferrite={}",
            node.is_executable()
        ));
    }
    let v_redirect = vanilla.get("redirect").is_some();
    if v_redirect != node.redirect().is_some() {
        out.push(format!(
            "{path}: redirect vanilla={v_redirect} ferrite={}",
            node.redirect().is_some()
        ));
    }
    if v_redirect || node.redirect().is_some() {
        return;
    }
    let ours = ferrite_children(tree, id);
    let empty = serde_json::Map::new();
    let theirs = vanilla
        .get("children")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let names: BTreeSet<&str> = ours
        .keys()
        .map(String::as_str)
        .chain(theirs.keys().map(String::as_str))
        .collect();
    for name in names {
        let child_path = format!("{path} {name}");
        match (ours.get(name), theirs.get(name)) {
            (Some(o), Some(t)) => {
                if let NodeKind::Argument { ty, .. } = tree.node(*o).kind() {
                    let v_parser = t.get("parser").and_then(Value::as_str).unwrap_or("?");
                    if v_parser != ty.parser_id() {
                        out.push(format!(
                            "{child_path}: parser vanilla={v_parser} ferrite={}",
                            ty.parser_id()
                        ));
                    }
                }
                walk(tree, *o, t, &child_path, out);
            }
            (Some(_), None) => out.push(format!("{child_path}: only in ferrite")),
            (None, Some(_)) => out.push(format!("{child_path}: only in vanilla")),
            (None, None) => {}
        }
    }
}

/// Differences of one root, or `None` when the root is missing on either side.
fn diff_root(tree: &CommandDispatcher<Source>, vanilla: &Value, root: &str) -> Vec<String> {
    let mut out = Vec::new();
    let ours = tree
        .root_literals()
        .into_iter()
        .find(|(n, _)| *n == root)
        .map(|(_, id)| id);
    let theirs = vanilla["children"].get(root);
    match (ours, theirs) {
        (Some(o), Some(t)) => walk(tree, o, t, root, &mut out),
        (None, Some(_)) => out.push(format!("{root}: root only in vanilla")),
        (Some(_), None) => out.push(format!("{root}: root only in ferrite")),
        (None, None) => {}
    }
    out
}

/// Every difference of the live tree, keyed by root.
pub(super) fn all_diffs() -> Option<BTreeMap<String, Vec<String>>> {
    let vanilla = vanilla()?;
    let tree = dispatcher();
    let mut roots: BTreeSet<String> = tree
        .root_literals()
        .into_iter()
        .map(|(n, _)| n.to_owned())
        .collect();
    roots.extend(vanilla["children"].as_object().unwrap().keys().cloned());
    let mut all = BTreeMap::new();
    for root in roots {
        let d = diff_root(&tree, &vanilla, &root);
        if !d.is_empty() {
            all.insert(root, d);
        }
    }
    Some(all)
}

/// The live tree equals vanilla's 26.3 `commands.json` except for the allow-listed
/// differences, and the allow-list has no stale entries.
#[test]
fn tree_matches_vanilla_except_the_allow_list() {
    let Some(all) = all_diffs() else { return };
    if std::env::var_os("FERRITE_TREE_DUMP").is_some() {
        for (root, diffs) in &all {
            for d in diffs {
                println!("DIFF [{root}] {d}");
            }
        }
        println!(
            "TREE roots_with_diffs={} allow_list={}",
            all.len(),
            ALLOWED.len()
        );
    }
    let (bad, stale) = unexplained(&all);
    assert!(
        bad.is_empty(),
        "differences from vanilla's command tree not in the allow-list:\n{}",
        bad.join("\n")
    );
    assert!(stale.is_empty(), "stale allow-list entries: {stale:#?}");
}

#[test]
fn allow_list_globs_behave() {
    assert!(glob(b"a*c", b"abbc"));
    assert!(glob(b"*", b""));
    assert!(!glob(b"a*c", b"abbd"));
}

#[test]
fn live_tree_serializes_with_no_unknown_parsers() {
    let reports =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated/reports");
    let Ok(registry) = ferrite_command::ParserRegistry::load(&reports) else {
        return;
    };
    let source = Source {
        permission: 4,
        origin: [0.0; 3],
        yaw: 0.0,
        pitch: 0.0,
        uuid: None,
        name: None,
        anchor: ferrite_command::EntityAnchor::Feet,
        dimension: super::Dimension::Overworld,
        world: None,
        admin: None,
        tree: None,
        function_depth: 0,
        state: Default::default(),
        actions: tokio::sync::mpsc::unbounded_channel().0,
    };
    let serialized = dispatcher().serialize_commands(&source, &registry).unwrap();
    assert!(
        serialized.unknown_parsers.is_empty(),
        "unknown parsers in live tree: {:?}",
        serialized.unknown_parsers
    );
}

/// Decodes the serialized tree the way the vanilla client does (fixed-width `int`/`long`
/// bounds, parser-specific properties) and requires every byte to be consumed. A client
/// that disagrees closes the connection with "Failed to decode packet commands".
#[test]
fn op_tree_decodes_like_the_vanilla_client() {
    use ferrite_protocol::{Decode, VarInt};
    let reports =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated/reports");
    let Ok(registry) = ferrite_command::ParserRegistry::load(&reports) else {
        return;
    };
    for permission in [0u8, 2, 4] {
        let source = Source {
            permission,
            origin: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            uuid: None,
            name: None,
            anchor: ferrite_command::EntityAnchor::Feet,
            dimension: super::Dimension::Overworld,
            world: None,
            admin: None,
            tree: None,
            function_depth: 0,
            state: Default::default(),
            actions: tokio::sync::mpsc::unbounded_channel().0,
        };
        let body = dispatcher()
            .serialize_commands(&source, &registry)
            .unwrap()
            .body;
        let ids = registry.identifiers();
        let mut input = body.as_slice();
        let count = VarInt::decode(&mut input).unwrap().0 as usize;
        for index in 0..count {
            let flags = u8::decode(&mut input).unwrap();
            assert_eq!(flags & 0xC0, 0, "perm {permission} node {index} flags");
            let children = Vec::<VarInt>::decode(&mut input).unwrap();
            for c in &children {
                assert!((c.0 as usize) < count, "perm {permission} child {}", c.0);
            }
            if flags & 8 != 0 {
                let r = VarInt::decode(&mut input).unwrap().0 as usize;
                assert!(r < count, "perm {permission} redirect {r}");
            }
            let kind = flags & 3;
            let name = if kind != 0 {
                String::decode(&mut input).unwrap()
            } else {
                String::new()
            };
            if kind == 2 {
                let id = VarInt::decode(&mut input).unwrap().0 as usize;
                let parser = *ids
                    .get(id)
                    .unwrap_or_else(|| panic!("perm {permission} `{name}`: parser id {id}"));
                let bounds = |input: &mut &[u8], wide: bool, float: bool| {
                    let bits = u8::decode(input).unwrap();
                    assert!(bits & !3 == 0, "`{name}` {parser}: bound flags {bits:#x}");
                    for bit in [1, 2] {
                        if bits & bit != 0 {
                            match (wide, float) {
                                (false, false) => drop(i32::decode(input).unwrap()),
                                (true, false) => drop(i64::decode(input).unwrap()),
                                (false, true) => drop(f32::decode(input).unwrap()),
                                (true, true) => drop(f64::decode(input).unwrap()),
                            }
                        }
                    }
                };
                match parser {
                    "brigadier:integer" => bounds(&mut input, false, false),
                    "brigadier:long" => bounds(&mut input, true, false),
                    "brigadier:float" => bounds(&mut input, false, true),
                    "brigadier:double" => bounds(&mut input, true, true),
                    "brigadier:string" => {
                        let kind = VarInt::decode(&mut input).unwrap().0;
                        assert!((0..=2).contains(&kind), "`{name}` string kind {kind}");
                    }
                    "minecraft:entity" | "minecraft:score_holder" => {
                        let bits = u8::decode(&mut input).unwrap();
                        assert!(bits <= 3, "`{name}` {parser}: flags {bits:#x}");
                    }
                    "minecraft:time" => drop(i32::decode(&mut input).unwrap()),
                    "minecraft:resource_or_tag"
                    | "minecraft:resource_or_tag_key"
                    | "minecraft:resource"
                    | "minecraft:resource_key"
                    | "minecraft:resource_selector" => drop(String::decode(&mut input).unwrap()),
                    _ => {}
                }
                if flags & 0x10 != 0 {
                    drop(String::decode(&mut input).unwrap());
                }
            }
        }
        let root = VarInt::decode(&mut input).unwrap().0 as usize;
        assert!(root < count);
        assert!(
            input.is_empty(),
            "perm {permission}: {} trailing bytes",
            input.len()
        );
    }
}
