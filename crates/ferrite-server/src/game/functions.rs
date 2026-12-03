//! Datapack functions: `.mcfunction` loading, tags, macros and the `/function` command.
//!
//! The loader reads `<world>/datapacks/*/data/<namespace>/function/**/*.mcfunction` and the
//! matching `tags/function` JSON files, so a world can ship a datapack without a jar. A
//! function line runs through the server command tree on the calling thread and its actions
//! join the caller's action channel, exactly like a command typed by that source.

use super::commands::Source;
use ferrite_command::{
    ArgumentType, ArgumentValue, CommandContext, CommandDispatcher, CommandError, NodeBuilder,
    NodeId, argument, literal,
};
use ferrite_nbt::{Compound, Tag, snbt};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The vanilla tag run once after startup.
pub const LOAD_TAG: &str = "minecraft:load";
/// The vanilla tag run at the start of every tick.
pub const TICK_TAG: &str = "minecraft:tick";
/// Vanilla's guard against a function that calls itself forever.
const MAX_DEPTH: u32 = 64;

/// One parsed `.mcfunction` file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Function {
    /// Command lines, with comments, blank lines and continuation backslashes removed.
    pub lines: Vec<String>,
    /// Whether at least one line starts with `$` and takes macro arguments.
    pub macros: bool,
}

impl Function {
    /// Parses a function file. A line ending in `\` continues on the next line; lines whose
    /// first non-space character is `#` are comments.
    pub fn parse(text: &str) -> Self {
        let mut lines = Vec::new();
        let mut macros = false;
        let mut pending: Option<String> = None;
        for raw in text.lines() {
            let raw = raw.strip_suffix('\r').unwrap_or(raw);
            if pending.is_none() {
                let trimmed = raw.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    continue;
                }
            }
            let (piece, continued) = match raw.trim_end().strip_suffix('\\') {
                Some(piece) => (piece, true),
                None => (raw, false),
            };
            let joined = match pending.take() {
                Some(mut line) => {
                    line.push_str(piece);
                    line
                }
                None => piece.to_owned(),
            };
            if continued {
                pending = Some(joined);
            } else {
                push_line(&mut lines, &joined, &mut macros);
            }
        }
        if let Some(line) = pending {
            push_line(&mut lines, &line, &mut macros);
        }
        Self { lines, macros }
    }

    /// The command lines to run, with macro arguments substituted.
    fn expand(&self, arguments: Option<&Compound>) -> Result<Vec<String>, CommandError> {
        if !self.macros {
            return Ok(self.lines.clone());
        }
        let Some(arguments) = arguments else {
            return Err(CommandError::failed(
                "A macro function needs a compound argument",
            ));
        };
        self.lines
            .iter()
            .map(|line| {
                if line.starts_with('$') {
                    substitute(line, arguments).map_err(CommandError::failed)
                } else {
                    Ok(line.clone())
                }
            })
            .collect()
    }
}

fn push_line(lines: &mut Vec<String>, line: &str, macros: &mut bool) {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return;
    }
    if line.starts_with('$') {
        *macros = true;
    }
    lines.push(line.to_owned());
}

/// Replaces every `$(name)` in a macro line with the matching compound value. The leading
/// `$` itself is removed. Strings are inserted verbatim; numbers and other tags use their
/// SNBT form.
pub fn substitute(line: &str, arguments: &Compound) -> Result<String, String> {
    let text = line.strip_prefix('$').unwrap_or(line);
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("$(") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find(')') else {
            return Err(format!("Unclosed macro in '{line}'"));
        };
        let name = &after[..end];
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(format!("Invalid macro name '$({name})'"));
        }
        let Some(value) = arguments.get(name) else {
            return Err(format!("No argument named '{name}' for macro '$({name})'"));
        };
        out.push_str(&argument_text(value));
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

fn argument_text(tag: &Tag) -> String {
    match tag {
        Tag::String(text) => text.clone(),
        Tag::Byte(value) => value.to_string(),
        Tag::Short(value) => value.to_string(),
        Tag::Int(value) => value.to_string(),
        Tag::Long(value) => value.to_string(),
        Tag::Float(value) => value.to_string(),
        Tag::Double(value) => value.to_string(),
        other => snbt::format(other),
    }
}

/// Every function and function tag loaded from one world's `datapacks` folder.
#[derive(Debug, Clone, Default)]
pub struct FunctionStore {
    functions: BTreeMap<String, Function>,
    tags: BTreeMap<String, Vec<String>>,
    /// `data/<ns>/item_modifier/**/*.json`; a file that fails to load keeps its reason.
    item_modifiers:
        BTreeMap<String, Result<std::sync::Arc<super::item_modifier::ItemModifier>, String>>,
    /// `data/<ns>/predicate/**/*.json`, raw JSON, later packs overriding earlier ones.
    predicates: BTreeMap<String, serde_json::Value>,
    /// `data/<ns>/test_instance/**/*.json`, raw JSON, for `/test`.
    test_instances: BTreeMap<String, serde_json::Value>,
}

impl FunctionStore {
    /// Loads `<world>/datapacks/*`, later packs overriding earlier ones. A world without a
    /// datapacks folder (or a memory-only world) gives an empty store.
    pub fn load(world: Option<&Path>) -> Self {
        Self::load_with_disabled(world, &BTreeSet::new())
    }

    /// Loads every pack except the disabled ones. `/datapack disable` persists its choice in
    /// `<world>/datapacks/.ferrite-disabled` and reloads through this function.
    pub fn load_with_disabled(world: Option<&Path>, disabled: &BTreeSet<String>) -> Self {
        let mut store = Self::default();
        let Some(packs) = world.map(|world| world.join("datapacks")) else {
            return store;
        };
        let Ok(entries) = std::fs::read_dir(&packs) else {
            return store;
        };
        let mut packs: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| !disabled.contains(name))
            })
            .collect();
        packs.sort();
        // `/datapack enable ... first|last|before|after` persists a load order; packs it does
        // not mention keep their alphabetical place after the ordered ones. Later packs
        // override earlier ones.
        let order = world.map(read_order).unwrap_or_default();
        let rank = |path: &PathBuf| {
            path.file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| order.iter().position(|ordered| ordered == name))
                .unwrap_or(usize::MAX)
        };
        packs.sort_by_key(rank);
        for pack in packs {
            store.load_pack(&pack);
        }
        store
    }

    fn load_pack(&mut self, pack: &Path) {
        let data = pack.join("data");
        let Ok(namespaces) = std::fs::read_dir(&data) else {
            return;
        };
        let mut namespaces: Vec<PathBuf> = namespaces
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        namespaces.sort();
        for namespace in namespaces {
            let Some(name) = namespace
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_owned)
            else {
                continue;
            };
            for (relative, path) in files_in(&namespace.join("function"), "mcfunction") {
                match std::fs::read_to_string(&path) {
                    Ok(text) => {
                        self.functions
                            .insert(format!("{name}:{relative}"), Function::parse(&text));
                    }
                    Err(error) => {
                        tracing::warn!(%error, path = %path.display(), "reading function failed");
                    }
                }
            }
            for (relative, path) in files_in(&namespace.join("item_modifier"), "json") {
                let id = format!("{name}:{relative}");
                let loaded = std::fs::read_to_string(&path)
                    .map_err(|error| error.to_string())
                    .and_then(|text| super::item_modifier::ItemModifier::parse(&text))
                    .map(std::sync::Arc::new);
                if let Err(reason) = &loaded {
                    tracing::warn!(%reason, modifier = %id, "item modifier cannot be used");
                }
                self.item_modifiers.insert(id, loaded);
            }
            for (relative, path) in files_in(&namespace.join("test_instance"), "json") {
                if let Ok(text) = std::fs::read_to_string(&path)
                    && let Ok(value) = serde_json::from_str(&text)
                {
                    self.test_instances
                        .insert(format!("{name}:{relative}"), value);
                }
            }
            for (relative, path) in files_in(&namespace.join("predicate"), "json") {
                match std::fs::read_to_string(&path)
                    .map_err(|error| error.to_string())
                    .and_then(|text| serde_json::from_str(&text).map_err(|e| e.to_string()))
                {
                    Ok(value) => {
                        self.predicates.insert(format!("{name}:{relative}"), value);
                    }
                    Err(reason) => {
                        tracing::warn!(%reason, path = %path.display(), "predicate cannot be read");
                    }
                }
            }
            for (relative, path) in files_in(&namespace.join("tags/function"), "json") {
                self.load_tag(&format!("{name}:{relative}"), &path);
            }
        }
    }

    fn load_tag(&mut self, id: &str, path: &Path) {
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            tracing::warn!(path = %path.display(), "invalid function tag");
            return;
        };
        let Some(values) = value.get("values").and_then(serde_json::Value::as_array) else {
            return;
        };
        let replace = value
            .get("replace")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let tag = self.tags.entry(id.to_owned()).or_default();
        if replace {
            tag.clear();
        }
        for value in values {
            let id = match value {
                serde_json::Value::String(id) => Some(id.as_str()),
                serde_json::Value::Object(map) => map.get("id").and_then(serde_json::Value::as_str),
                _ => None,
            };
            // Nested `#tag` entries are not expanded yet.
            if let Some(id) = id.filter(|id| !id.starts_with('#')) {
                tag.push(namespaced(id));
            }
        }
    }

    /// The item modifier `id` (`ns:path`), or the reason it could not be loaded. `None` when no pack has it.
    pub fn item_modifier(
        &self,
        id: &str,
    ) -> Option<&Result<std::sync::Arc<super::item_modifier::ItemModifier>, String>> {
        self.item_modifiers.get(id)
    }

    /// The datapack test instances, by id.
    pub fn test_instances(&self) -> &BTreeMap<String, serde_json::Value> {
        &self.test_instances
    }

    /// The datapack predicate `id` (`ns:path`), if a loaded pack defines it.
    pub fn predicate(&self, id: &str) -> Option<&serde_json::Value> {
        self.predicates.get(id)
    }

    pub fn get(&self, name: &str) -> Option<&Function> {
        self.functions.get(name)
    }

    pub fn tag(&self, name: &str) -> Option<&[String]> {
        self.tags.get(name).map(Vec::as_slice)
    }

    pub fn function_names(&self) -> impl Iterator<Item = &str> {
        self.functions.keys().map(String::as_str)
    }

    pub fn tag_names(&self) -> impl Iterator<Item = &str> {
        self.tags.keys().map(String::as_str)
    }
}

/// Folder names of every data pack in `<world>/datapacks`.
pub fn datapack_names(world: Option<&Path>) -> Vec<String> {
    let Some(world) = world else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(world.join("datapacks")) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
        // `.ferrite-disabled` is this server's own marker file, not a pack.
        .filter(|name| !name.starts_with('.'))
        .collect();
    names.sort();
    names
}

fn disabled_path(world: &Path) -> PathBuf {
    world.join("datapacks/.ferrite-disabled")
}

/// Pack folder names disabled by `/datapack disable`.
pub fn read_disabled(world: &Path) -> BTreeSet<String> {
    std::fs::read_to_string(disabled_path(world))
        .map(|text| {
            text.lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn order_path(world: &Path) -> PathBuf {
    world.join("datapacks/.ferrite-order")
}

/// The load order `/datapack enable` persisted, lowest priority first.
pub fn read_order(world: &Path) -> Vec<String> {
    std::fs::read_to_string(order_path(world))
        .map(|text| {
            text.lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

pub fn write_order(world: &Path, order: &[String]) -> std::io::Result<()> {
    let dir = world.join("datapacks");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(order_path(world), order.join("\n"))
}

/// Every pack on disk in load order (lowest priority first): the persisted order, then the
/// rest alphabetically.
pub fn ordered_packs(world: &Path) -> Vec<String> {
    let mut packs = datapack_names(Some(world));
    let order = read_order(world);
    packs.sort_by_key(|name| order.iter().position(|o| o == name).unwrap_or(usize::MAX));
    packs
}

/// One feedback line: translation key and its arguments.
pub type PackFeedback = (&'static str, Vec<String>);

fn pack_name(raw: &str) -> &str {
    raw.strip_prefix("file/").unwrap_or(raw)
}

/// `/datapack list [available|enabled]`. Includes the built-in `vanilla` pack alongside the
/// world's `datapacks` folder.
pub fn datapack_list(
    world: Option<&Path>,
    kind: super::commands_server::DatapackListKind,
) -> Vec<PackFeedback> {
    use super::commands_server::DatapackListKind as Kind;
    let packs = world.map(ordered_packs).unwrap_or_default();
    let disabled = world.map(read_disabled).unwrap_or_default();
    let (available, mut enabled): (Vec<String>, Vec<String>) =
        packs.into_iter().partition(|pack| disabled.contains(pack));
    if !enabled.iter().any(|p| p == "vanilla") {
        enabled.insert(0, "vanilla".to_owned());
    }
    let mut out = Vec::new();
    if kind != Kind::Available {
        if enabled.is_empty() {
            out.push(("commands.datapack.list.enabled.none", Vec::new()));
        } else {
            out.push((
                "commands.datapack.list.enabled.success",
                vec![enabled.len().to_string(), enabled.join(", ")],
            ));
        }
    }
    if kind != Kind::Enabled {
        if available.is_empty() {
            out.push(("commands.datapack.list.available.none", Vec::new()));
        } else {
            out.push((
                "commands.datapack.list.available.success",
                vec![available.len().to_string(), available.join(", ")],
            ));
        }
    }
    out
}

/// `/datapack enable|disable`. `Err` carries the failure line, `Ok` the success line.
pub fn datapack_set(
    world: &Path,
    pack: &str,
    enable: bool,
    placement: &super::commands_server::PackPlacement,
) -> Result<PackFeedback, PackFeedback> {
    use super::commands_server::PackPlacement as Placement;
    let pack = pack_name(pack).to_owned();
    if pack == "vanilla" {
        return Err((
            if enable {
                "commands.datapack.enable.failed"
            } else {
                "commands.datapack.disable.failed"
            },
            vec![pack],
        ));
    }
    let mut order = ordered_packs(world);
    if !order.contains(&pack) {
        return Err(("commands.datapack.unknown", vec![pack]));
    }
    let mut disabled = read_disabled(world);
    let already = !disabled.contains(&pack);
    if enable == already {
        let key = if enable {
            "commands.datapack.enable.failed"
        } else {
            "commands.datapack.disable.failed"
        };
        return Err((key, vec![pack]));
    }
    if enable {
        disabled.remove(&pack);
        order.retain(|name| *name != pack);
        let at = match placement {
            Placement::First => 0,
            Placement::Last => order.len(),
            Placement::Before(other) | Placement::After(other) => {
                let other = pack_name(other);
                let Some(index) = order.iter().position(|name| name == other) else {
                    return Err(("commands.datapack.unknown", vec![other.to_owned()]));
                };
                if matches!(placement, Placement::Before(_)) {
                    index
                } else {
                    index + 1
                }
            }
        };
        order.insert(at, pack.clone());
    } else {
        disabled.insert(pack.clone());
    }
    let io = |error: std::io::Error| ("commands.reload.failure", vec![error.to_string()]);
    write_disabled(world, &disabled).map_err(io)?;
    write_order(world, &order).map_err(io)?;
    let key = if enable {
        "commands.datapack.modify.enable"
    } else {
        "commands.datapack.modify.disable"
    };
    Ok((key, vec![pack]))
}

/// `/datapack create <id> <description>`: an empty pack with the current data-pack format.
/// The invalid-name rules (path separators, control characters, leading dot) are inferred from
/// the lang keys; vanilla's exact check is not in the extracted data.
pub fn datapack_create(world: &Path, id: &str, description: &str) -> PackFeedback {
    let invalid = id.is_empty()
        || id.starts_with('.')
        || id
            .chars()
            .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c));
    if invalid {
        return ("commands.datapack.create.invalid_name", vec![id.to_owned()]);
    }
    let dir = world.join("datapacks").join(id);
    if dir.exists() {
        return (
            "commands.datapack.create.already_exists",
            vec![id.to_owned()],
        );
    }
    let description = serde_json::from_str::<serde_json::Value>(description)
        .unwrap_or_else(|_| serde_json::Value::String(description.to_owned()));
    let mcmeta = serde_json::json!({
        "pack": { "description": description, "min_format": 121, "max_format": 121 }
    });
    let write = std::fs::create_dir_all(&dir).and_then(|()| {
        std::fs::write(
            dir.join("pack.mcmeta"),
            serde_json::to_string_pretty(&mcmeta).unwrap_or_default(),
        )
    });
    match write {
        Ok(()) => ("commands.datapack.create.success", vec![id.to_owned()]),
        Err(_) => ("commands.datapack.create.io_failure", vec![id.to_owned()]),
    }
}

/// Persists disabled pack names. Ferrite has no `level.dat` data-pack settings yet, so this
/// small marker file is the host-side equivalent.
pub fn write_disabled(world: &Path, disabled: &BTreeSet<String>) -> std::io::Result<()> {
    let dir = world.join("datapacks");
    std::fs::create_dir_all(&dir)?;
    let text = disabled.iter().cloned().collect::<Vec<_>>().join("\n");
    std::fs::write(disabled_path(world), text)
}

/// Reloads the function store from disk, honouring the persisted disabled pack list.
pub fn reload(
    world: Option<&Path>,
    state: &Arc<std::sync::Mutex<super::commands::GameState>>,
) -> Result<(), String> {
    let disabled = world.map(read_disabled).unwrap_or_default();
    let store = if disabled.is_empty() {
        FunctionStore::load(world)
    } else {
        FunctionStore::load_with_disabled(world, &disabled)
    };
    state.lock().unwrap().functions = Arc::new(store);
    Ok(())
}

fn files_in(dir: &Path, extension: &str) -> Vec<(String, PathBuf)> {
    fn visit(dir: &Path, prefix: &str, extension: &str, out: &mut Vec<(String, PathBuf)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                visit(&path, &format!("{prefix}{name}/"), extension, out);
            } else if path.extension().and_then(|value| value.to_str()) == Some(extension) {
                let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
                    continue;
                };
                out.push((format!("{prefix}{stem}"), path));
            }
        }
    }
    let mut out = Vec::new();
    visit(dir, "", extension, &mut out);
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn namespaced(raw: &str) -> String {
    if raw.contains(':') {
        raw.to_owned()
    } else {
        format!("minecraft:{raw}")
    }
}

fn unknown(name: &str) -> CommandError {
    CommandError::failed(super::feedback::render(
        "arguments.function.unknown",
        &[name],
    ))
}

/// Runs a `/function` argument: `ns:name`, `name`, or `#ns:tag`.
pub fn run_command(
    source: &Source,
    raw: &str,
    arguments: Option<&Compound>,
) -> Result<i32, CommandError> {
    let depth = source.function_depth + 1;
    if let Some(tag) = raw.strip_prefix('#') {
        let name = namespaced(tag);
        let functions = {
            let state = source.state.lock().unwrap();
            state.functions.tag(&name).map(<[String]>::to_vec)
        };
        let Some(functions) = functions else {
            return Err(unknown(&format!("#{name}")));
        };
        let mut result = 0;
        for function in functions {
            result = run(source, &function, arguments, depth)?;
        }
        return Ok(result);
    }
    run(source, &namespaced(raw), arguments, depth)
}

/// Runs one function by id. `return` stops the function and becomes its result.
pub fn run(
    source: &Source,
    name: &str,
    arguments: Option<&Compound>,
    depth: u32,
) -> Result<i32, CommandError> {
    if depth > MAX_DEPTH {
        return Err(CommandError::failed(format!(
            "Function call depth exceeded {MAX_DEPTH}"
        )));
    }
    let function = {
        let state = source.state.lock().unwrap();
        state.functions.get(name).cloned()
    };
    let Some(function) = function else {
        return Err(unknown(name));
    };
    let lines = function.expand(arguments)?;
    let tree = source
        .tree
        .as_ref()
        .ok_or_else(|| CommandError::failed("functions need a running command dispatcher"))?;
    let mut nested = source.clone();
    nested.function_depth = depth;
    let _frame = Frame::enter();
    let mut result = 0;
    for line in lines {
        result = match tree.execute(line.trim_start(), nested.clone()) {
            Ok(value) => value,
            // Vanilla tells the source why a line failed and carries on with the next one.
            Err(CommandError::Failed(message)) => {
                super::commands::send(
                    source,
                    super::commands::Action::Feedback(super::commands::Feedback {
                        key: "commands.function.line_failed",
                        args: vec![line.trim_start().to_owned(), message.clone()],
                        text: message,
                    }),
                )?;
                0
            }
            Err(error) => return Err(error),
        };
        if let Some(returned) = Frame::returned() {
            return Ok(returned);
        }
    }
    Ok(result)
}

thread_local! {
    /// One slot per function currently running on this thread: `Some` once a `return` ran in
    /// it. Functions run synchronously inside `tree.execute`, so a `return` reached through
    /// `execute ... run return` still finds the frame of the function that contains it.
    static FRAMES: std::cell::RefCell<Vec<Option<i32>>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A running function's return slot; popped when the function ends, however it ends.
struct Frame;

impl Frame {
    fn enter() -> Self {
        FRAMES.with(|frames| frames.borrow_mut().push(None));
        Self
    }

    /// The value the innermost function returned, if it has.
    fn returned() -> Option<i32> {
        FRAMES.with(|frames| frames.borrow().last().copied().flatten())
    }

    /// Records the innermost function's return value (the first `return` wins); `false` when
    /// no function is running.
    fn set_return(value: i32) -> bool {
        FRAMES.with(|frames| match frames.borrow_mut().last_mut() {
            Some(slot) => {
                slot.get_or_insert(value);
                true
            }
            None => false,
        })
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        FRAMES.with(|frames| {
            frames.borrow_mut().pop();
        });
    }
}

/// `/debug function`: runs the function line by line and writes each command and its result to
/// `debug/commands-<time>.txt`. Functions called from inside are run, not traced separately.
/// Returns (commands run, output file).
pub fn trace(source: &Source, raw: &str) -> Result<(usize, String), CommandError> {
    trace_into(source, raw, Path::new("debug"))
}

fn trace_into(source: &Source, raw: &str, dir: &Path) -> Result<(usize, String), CommandError> {
    let name = namespaced(raw);
    let function = {
        let state = source.state.lock().unwrap();
        state.functions.get(&name).cloned()
    };
    let Some(function) = function else {
        return Err(unknown(&name));
    };
    let lines = function.expand(None)?;
    let tree = source
        .tree
        .as_ref()
        .ok_or_else(|| CommandError::failed("functions need a running command dispatcher"))?;
    let mut nested = source.clone();
    nested.function_depth = source.function_depth + 1;
    let mut report = format!("# Tracing function {name}\n");
    let mut count = 0;
    for line in lines {
        let line = line.trim_start();
        if line == "return" || line.starts_with("return ") {
            return Err(CommandError::failed(crate::game::feedback::render(
                "commands.debug.function.noReturnRun",
                &[],
            )));
        }
        count += 1;
        report.push_str(&format!("$ {line}\n"));
        match tree.execute(line, nested.clone()) {
            Ok(result) => report.push_str(&format!("    = {result}\n")),
            Err(error) => report.push_str(&format!("    ! {error}\n")),
        }
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let file = dir.join(format!("commands-{stamp}.txt"));
    let written = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&file, report));
    if written.is_err() {
        return Err(CommandError::failed(crate::game::feedback::render(
            "commands.debug.function.traceFailed",
            &[],
        )));
    }
    Ok((count, file.to_string_lossy().replace('\\', "/")))
}

/// Adds `/function` and `/return` to the server tree.
pub fn register(tree: &mut CommandDispatcher<Source>) {
    tree.register(function_builder());
    let root = tree.root();
    tree.register(return_builder(root));
}

fn function_builder() -> NodeBuilder<Source> {
    literal::<Source>("function")
        .requires(|source| source.permission >= 2)
        .restricted(true)
        .then(
            argument::<Source>("name", ArgumentType::opaque("minecraft:function"))
                .suggests(|ctx, builder| {
                    let state = ctx.source().state.lock().unwrap();
                    for name in state.functions.function_names() {
                        builder.suggest(name.to_owned());
                    }
                    for name in state.functions.tag_names() {
                        builder.suggest(format!("#{name}"));
                    }
                })
                .executes(execute)
                .then(
                    argument::<Source>(
                        "arguments",
                        ArgumentType::opaque("minecraft:nbt_compound_tag"),
                    )
                    .executes(execute_with_arguments),
                )
                .then({
                    let mut with = literal::<Source>("with");
                    for (name, kind, ty) in [
                        (
                            "storage",
                            WithSource::Storage,
                            ArgumentType::ResourceLocation,
                        ),
                        ("entity", WithSource::Entity, ArgumentType::entity()),
                        ("block", WithSource::Block, ArgumentType::BlockPos),
                    ] {
                        with = with.then(
                            literal::<Source>(name).then(
                                argument::<Source>("source", ty)
                                    .executes(move |ctx| execute_with_data(ctx, kind))
                                    .then(
                                        argument::<Source>(
                                            "path",
                                            ArgumentType::opaque("minecraft:nbt_path"),
                                        )
                                        .executes(move |ctx| execute_with_data(ctx, kind)),
                                    ),
                            ),
                        );
                    }
                    with
                }),
        )
}

#[derive(Clone, Copy)]
enum WithSource {
    Storage,
    Entity,
    Block,
}

/// `function <name> with storage|entity|block <source> <path>`: the compound at the path is
/// the macro argument set. Only players have entity data here (see COMMANDS-STATUS.md).
fn execute_with_data(ctx: &CommandContext<Source>, kind: WithSource) -> Result<i32, CommandError> {
    let path = super::nbt_path::NbtPath::parse(ctx.string("path").unwrap_or(""))
        .map_err(CommandError::failed)?;
    let source = ctx.source();
    let root: Option<Tag> = match kind {
        WithSource::Storage => {
            let raw = ctx.string("source").unwrap_or_default();
            let id = if raw.contains(':') {
                raw.to_owned()
            } else {
                format!("minecraft:{raw}")
            };
            source.state.lock().unwrap().storage.get(&id).cloned()
        }
        WithSource::Entity => {
            let Some(ArgumentValue::Entity(target)) = ctx.argument("source") else {
                return Err(CommandError::failed("Missing entity source"));
            };
            let state = source.state.lock().unwrap();
            let found = super::commands_exec::resolve(&state, target, source.uuid, source.origin)
                .map_err(|error| CommandError::failed(error.to_string()))?;
            let first = found
                .first()
                .ok_or_else(|| CommandError::failed("No entity was found"))?;
            state
                .players
                .iter()
                .find(|player| player.uuid == first.uuid)
                .map(super::commands_data::player_tag)
                .or_else(|| {
                    let index = state.entities.lock().unwrap();
                    index
                        .nbt_of(first.uuid)
                        .or_else(|| {
                            index
                                .get(first.uuid)
                                .map(super::commands_data::fallback_entity_nbt)
                        })
                        .map(Tag::Compound)
                })
        }
        WithSource::Block => {
            let Some(ArgumentValue::BlockPos(coords)) = ctx.argument("source") else {
                return Err(CommandError::failed("Missing block position"));
            };
            let at = coords.resolve(source.origin, source.yaw, source.pitch);
            let pos = [
                at[0].floor() as i32,
                at[1].floor() as i32,
                at[2].floor() as i32,
            ];
            source
                .world
                .as_ref()
                .and_then(|world| world.block_entity(pos[0], pos[1], pos[2]))
                .map(|entity| Tag::Compound(entity.data))
        }
    };
    let root = root.ok_or_else(|| CommandError::failed("That target has no data"))?;
    let value = if path.is_root() {
        Some(root)
    } else {
        path.get(&root)
    };
    // `commands.function.error.missing_argument`-style failures: the path must hold a compound.
    match value {
        Some(Tag::Compound(compound)) => run_command(source, name_arg(ctx)?, Some(&compound)),
        _ => Err(CommandError::failed(
            "Function arguments must be a compound tag",
        )),
    }
}

fn name_arg(ctx: &CommandContext<Source>) -> Result<&str, CommandError> {
    ctx.string("name")
        .ok_or_else(|| CommandError::failed("Missing function name"))
}

fn execute(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    run_command(ctx.source(), name_arg(ctx)?, None)
}

fn execute_with_arguments(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let arguments = match snbt::parse(ctx.string("arguments").unwrap_or_default()) {
        Ok(Tag::Compound(compound)) => compound,
        Ok(_) => {
            return Err(CommandError::failed(
                "Function arguments must be a compound tag",
            ));
        }
        Err(error) => return Err(CommandError::failed(error.to_string())),
    };
    run_command(ctx.source(), name_arg(ctx)?, Some(&arguments))
}

fn return_builder(root: NodeId) -> NodeBuilder<Source> {
    literal::<Source>("return")
        .requires(|source| source.permission >= 2)
        .restricted(true)
        .then(
            argument::<Source>("value", ArgumentType::integer()).executes(|ctx| {
                let value = ctx.integer("value").unwrap_or(0);
                return_value(value, value)
            }),
        )
        .then(literal("fail").executes(|_| return_value(0, 0)))
        // Vanilla's `return run`: a root redirect whose modifier captures the result of the
        // command parsed after it, so a bad command fails at parse time like any other.
        .then(
            literal::<Source>("run")
                .redirect(root)
                .captures(|_, outcome| match outcome {
                    Ok(result) => return_value(result, result),
                    // A command that fails at run time makes the function return fail.
                    Err(_) => return_value(0, 0),
                }),
        )
}

/// Ends the running function with `returned`; halts any remaining fork branches in the command.
fn return_value(returned: i32, result: i32) -> Result<i32, CommandError> {
    if Frame::set_return(returned) {
        ferrite_command::dispatcher::halt_command(returned);
        Ok(result)
    } else {
        not_in_function_error()
    }
}

/// Not a vanilla message: `lang_en_us.json` has no key for `/return` outside a function, and
/// whether vanilla 26.3 accepts it there is unverified (see docs/COMMANDS-STATUS.md).
fn not_in_function_error() -> Result<i32, CommandError> {
    Err(CommandError::failed(super::feedback::render(
        "ferrite.function.return.not_in_function",
        &[],
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::commands::{Action, GameState, Source};
    use std::sync::{Arc, Mutex};

    fn source(
        tree: &Arc<CommandDispatcher<Source>>,
        functions: FunctionStore,
    ) -> (Source, tokio::sync::mpsc::UnboundedReceiver<Action>) {
        let (actions, received) = tokio::sync::mpsc::unbounded_channel();
        let mut state = GameState::new(1, 0, 20);
        state.functions = Arc::new(functions);
        (
            Source {
                permission: 4,
                origin: [0.0, 64.0, 0.0],
                yaw: 0.0,
                pitch: 0.0,
                uuid: None,
                name: None,
                anchor: ferrite_command::EntityAnchor::Feet,
                dimension: crate::game::Dimension::Overworld,
                world: None,
                admin: None,
                state: Arc::new(Mutex::new(state)),
                actions,
                tree: Some(Arc::clone(tree)),
                function_depth: 0,
            },
            received,
        )
    }

    fn store(functions: &[(&str, &str)]) -> FunctionStore {
        let mut store = FunctionStore::default();
        for (name, text) in functions {
            store
                .functions
                .insert((*name).to_owned(), Function::parse(text));
        }
        store
    }

    fn compound(text: &str) -> Compound {
        match snbt::parse(text).unwrap() {
            Tag::Compound(compound) => compound,
            other => panic!("expected a compound, got {other:?}"),
        }
    }

    #[test]
    fn parser_skips_comments_and_blank_lines_and_joins_continuations() {
        let function =
            Function::parse("# a comment\n\n  # indented comment\nsay one \\\n two\nsay three\n");
        assert_eq!(
            function.lines,
            vec!["say one  two".to_owned(), "say three".to_owned()]
        );
        assert!(!function.macros);
    }

    #[test]
    fn datapack_create_list_enable_order_and_disable() {
        use super::super::commands_server::{DatapackListKind as Kind, PackPlacement as At};
        let dir = tempfile::tempdir().unwrap();
        let world = dir.path();
        let keys = |lines: Vec<PackFeedback>| lines.into_iter().map(|(k, _)| k).collect::<Vec<_>>();
        assert_eq!(
            keys(datapack_list(Some(world), Kind::Both)),
            vec![
                "commands.datapack.list.enabled.success",
                "commands.datapack.list.available.none"
            ]
        );
        assert_eq!(
            datapack_set(world, "vanilla", false, &At::Last)
                .unwrap_err()
                .0,
            "commands.datapack.disable.failed"
        );
        // create: a pack.mcmeta in the current format, then a duplicate and a bad name fail.
        let (key, _) = datapack_create(world, "a", r#"{"text":"A"}"#);
        assert_eq!(key, "commands.datapack.create.success");
        assert_eq!(
            datapack_create(world, "a", "x").0,
            "commands.datapack.create.already_exists"
        );
        assert_eq!(
            datapack_create(world, "x/y", "x").0,
            "commands.datapack.create.invalid_name"
        );
        datapack_create(world, "b", "plain text");
        let meta: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(world.join("datapacks/a/pack.mcmeta")).unwrap(),
        )
        .unwrap();
        assert_eq!(meta["pack"]["min_format"], 121);
        assert_eq!(meta["pack"]["description"]["text"], "A");
        // Both packs define the same function; the later one in the load order wins.
        for (pack, text) in [("a", "say from a"), ("b", "say from b")] {
            let f = world.join(format!("datapacks/{pack}/data/demo/function"));
            std::fs::create_dir_all(&f).unwrap();
            std::fs::write(f.join("f.mcfunction"), text).unwrap();
        }
        let winner = || {
            FunctionStore::load(Some(world))
                .get("demo:f")
                .unwrap()
                .lines[0]
                .clone()
        };
        assert_eq!(winner(), "say from b", "alphabetical by default");
        // disable b, then enable it `first` (lowest priority): a wins.
        assert_eq!(
            datapack_set(world, "b", false, &At::Last).unwrap().0,
            "commands.datapack.modify.disable"
        );
        assert_eq!(
            datapack_set(world, "b", false, &At::Last).unwrap_err().0,
            "commands.datapack.disable.failed"
        );
        let list = datapack_list(Some(world), Kind::Available);
        assert_eq!(
            list,
            vec![(
                "commands.datapack.list.available.success",
                vec!["1".into(), "b".into()]
            )]
        );
        assert_eq!(
            datapack_set(world, "file/b", true, &At::First).unwrap().0,
            "commands.datapack.modify.enable"
        );
        assert_eq!(
            datapack_set(world, "b", true, &At::Last).unwrap_err().0,
            "commands.datapack.enable.failed"
        );
        assert_eq!(ordered_packs(world), vec!["b", "a"]);
        let disabled = read_disabled(world);
        let store = FunctionStore::load_with_disabled(Some(world), &disabled);
        assert_eq!(store.get("demo:f").unwrap().lines[0], "say from a");
        // after / before an existing pack, and unknown packs.
        datapack_set(world, "b", false, &At::Last).unwrap();
        datapack_set(world, "b", true, &At::After("a".into())).unwrap();
        assert_eq!(ordered_packs(world), vec!["a", "b"]);
        datapack_set(world, "a", false, &At::Last).unwrap();
        datapack_set(world, "a", true, &At::Before("b".into())).unwrap();
        assert_eq!(ordered_packs(world), vec!["a", "b"]);
        assert_eq!(
            datapack_set(world, "nope", true, &At::Last).unwrap_err().0,
            "commands.datapack.unknown"
        );
        assert_eq!(
            datapack_set(world, "a", true, &At::Before("nope".into()))
                .unwrap_err()
                .0,
            "commands.datapack.enable.failed"
        );
        assert_eq!(winner(), "say from b");
    }

    #[test]
    fn loader_reads_datapack_functions_and_tags() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("datapacks/pack/data");
        std::fs::create_dir_all(data.join("demo/function/nested")).unwrap();
        std::fs::write(
            data.join("demo/function/nested/greet.mcfunction"),
            "# greeting\n$say hi $(name)\n",
        )
        .unwrap();
        std::fs::create_dir_all(data.join("minecraft/tags/function")).unwrap();
        std::fs::write(
            data.join("minecraft/tags/function/tick.json"),
            r#"{"values":["demo:nested/greet",{"id":"demo:other","required":false}]}"#,
        )
        .unwrap();
        let store = FunctionStore::load(Some(dir.path()));
        let greet = store.get("demo:nested/greet").expect("loaded function");
        assert_eq!(greet.lines, vec!["$say hi $(name)".to_owned()]);
        assert!(greet.macros);
        assert_eq!(
            store.tag("minecraft:tick").unwrap().to_vec(),
            vec!["demo:nested/greet".to_owned(), "demo:other".to_owned()]
        );
    }

    #[test]
    fn macros_substitute_compound_arguments() {
        let function = Function::parse("$say $(name) has $(count)\n");
        let arguments = compound("{name:\"Steve\",count:3}");
        assert_eq!(
            function.expand(Some(&arguments)).unwrap(),
            vec!["say Steve has 3".to_owned()]
        );
        assert!(function.expand(None).is_err());
        assert!(
            function
                .expand(Some(&compound("{name:\"Steve\"}")))
                .is_err()
        );
    }

    #[test]
    fn function_command_unknown_function_errors() {
        let tree = Arc::new(crate::game::commands::dispatcher());
        let (source, _received) = source(&tree, FunctionStore::default());
        let error = tree
            .execute("function test:missing", source)
            .expect_err("unknown function must fail");
        assert!(error.to_string().contains("Unknown function"), "{error}");
    }

    #[test]
    fn function_command_substitutes_macros_and_return_stops_the_function() {
        let functions = store(&[
            ("test:greet", "$say hello $(who)"),
            ("test:stop", "say before\nreturn 7\nsay after"),
        ]);
        let tree = Arc::new(crate::game::commands::dispatcher());
        let (source, mut received) = source(&tree, functions);
        tree.execute("function test:greet {who:\"Alex\"}", source.clone())
            .unwrap();
        let actions: Vec<Action> = std::iter::from_fn(|| received.try_recv().ok()).collect();
        assert!(
            matches!(
                actions.as_slice(),
                [Action::Broadcast(feedback)] if feedback.text.contains("hello Alex")
            ),
            "{actions:?}"
        );
        let result = tree.execute("function test:stop", source).unwrap();
        assert_eq!(result, 7);
        let actions: Vec<Action> = std::iter::from_fn(|| received.try_recv().ok()).collect();
        assert_eq!(actions.len(), 1, "{actions:?}");
        assert!(
            matches!(&actions[0], Action::Broadcast(feedback) if feedback.text.contains("before"))
        );
    }

    #[test]
    fn function_with_storage_entity_and_missing_data() {
        let functions = store(&[("test:greet", "$say hello $(who)")]);
        let tree = Arc::new(crate::game::commands::dispatcher());
        let (source, mut received) = source(&tree, functions);
        source.state.lock().unwrap().storage.insert(
            "test:args".into(),
            Tag::Compound(
                snbt::parse("{outer:{who:\"Storage\"}}")
                    .map(|tag| match tag {
                        Tag::Compound(c) => c,
                        _ => Compound::new(),
                    })
                    .unwrap(),
            ),
        );
        // commands.json: `function <name> with storage <source> <path>`.
        tree.execute(
            "function test:greet with storage test:args outer",
            source.clone(),
        )
        .unwrap();
        assert!(broadcasts(&mut received)[0].contains("hello Storage"));
        // The source alone (no path) is executable too and passes the whole compound.
        source
            .state
            .lock()
            .unwrap()
            .storage
            .insert("test:whole".into(), snbt::parse("{who:\"Whole\"}").unwrap());
        tree.execute(
            "function test:greet with storage test:whole",
            source.clone(),
        )
        .unwrap();
        assert!(broadcasts(&mut received)[0].contains("hello Whole"));
        // A path that is not a compound, or a missing storage, fails.
        assert!(
            tree.execute(
                "function test:greet with storage test:args outer.who",
                source.clone()
            )
            .is_err()
        );
        assert!(
            tree.execute(
                "function test:greet with storage test:none {}",
                source.clone()
            )
            .is_err()
        );
        // `with entity @s <path>` reads the player's data (a compound at the root).
        let result = tree.execute("function test:greet with entity @s Brain", source.clone());
        assert!(result.is_err(), "no such path in the player data");
    }

    fn broadcasts(received: &mut tokio::sync::mpsc::UnboundedReceiver<Action>) -> Vec<String> {
        std::iter::from_fn(|| received.try_recv().ok())
            .filter_map(|action| match action {
                Action::Broadcast(feedback) => Some(feedback.text),
                _ => None,
            })
            .collect()
    }

    fn set_points(source: &Source, value: i32) {
        let mut state = source.state.lock().unwrap();
        state.objectives.insert(
            "points".into(),
            crate::game::commands::Objective {
                criteria: "dummy".into(),
                display_name: "points".into(),
                render_type: 0,
            },
        );
        state
            .scores
            .insert(("Alice".into(), "points".into()), value);
    }

    #[test]
    fn a_conditional_return_inside_execute_stops_the_function() {
        let functions = store(&[(
            "test:gate",
            "say a\nexecute if score Alice points matches 5 run return 9\nsay b",
        )]);
        let tree = Arc::new(crate::game::commands::dispatcher());
        let (source, mut received) = source(&tree, functions);
        set_points(&source, 5);
        assert_eq!(
            tree.execute("function test:gate", source.clone()).unwrap(),
            9
        );
        assert_eq!(broadcasts(&mut received).len(), 1, "say b must not run");
        set_points(&source, 4);
        let _ = tree.execute("function test:gate", source);
        assert_eq!(broadcasts(&mut received).len(), 2, "both say lines run");
    }

    #[test]
    fn return_fail_and_return_run_end_only_their_own_function() {
        let functions = store(&[
            ("test:fail", "say a\nreturn fail\nsay b"),
            ("test:run", "return run say x\nsay after"),
            ("test:inner", "return 3\nsay hidden"),
            ("test:outer", "function test:inner\nsay outer"),
        ]);
        let tree = Arc::new(crate::game::commands::dispatcher());
        let (source, mut received) = source(&tree, functions);
        assert_eq!(
            tree.execute("function test:fail", source.clone()).unwrap(),
            0
        );
        assert_eq!(broadcasts(&mut received).len(), 1);
        assert_eq!(
            tree.execute("function test:run", source.clone()).unwrap(),
            1
        );
        assert_eq!(
            broadcasts(&mut received).len(),
            1,
            "only the returned command"
        );
        tree.execute("function test:outer", source).unwrap();
        let said = broadcasts(&mut received);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].contains("outer"), "{said:?}");
    }

    #[test]
    fn return_inside_a_forked_execute_stops_remaining_fork_branches() {
        let functions = store(&[("test:fork_ret", "execute as @e run return 9\nsay never")]);
        let tree = Arc::new(crate::game::commands::dispatcher());
        let (source, mut received) = source(&tree, functions);
        let pig_id = ferrite_data::entity_props::by_name("minecraft:pig")
            .unwrap()
            .id;
        {
            let state = source.state.lock().unwrap();
            let mut index = state.entities.lock().unwrap();
            for i in [1u128, 2u128, 3u128] {
                index.insert(crate::game::entity_index::CommandEntity {
                    uuid: uuid::Uuid::from_u128(i),
                    network_id: i as i32,
                    kind: pig_id,
                    pos: [0.0, 64.0, 0.0],
                    yaw: 0.0,
                    pitch: 0.0,
                    dimension: crate::game::Dimension::Overworld,
                    tags: Default::default(),
                    custom_name: None,
                    health: Some(10.0),
                    attacker: None,
                    owner: None,
                    leasher: None,
                    target: None,
                });
            }
        }
        assert_eq!(
            tree.execute("function test:fork_ret", source).unwrap(),
            9,
            "return halts the fork on the first branch and returns 9"
        );
        assert!(broadcasts(&mut received).is_empty());
    }

    #[test]
    fn return_run_is_a_root_redirect_that_captures_the_inner_result() {
        let functions = store(&[(
            "test:bad",
            "return run data merge storage t {a:1}\nsay after",
        )]);
        let tree = Arc::new(crate::game::commands::dispatcher());
        let (source, mut received) = source(&tree, functions);
        // The inner command is parsed with the line, so a bad one fails as a syntax error.
        assert!(
            tree.execute("return run nonsense", source.clone()).is_err(),
            "unknown inner command"
        );
        let node = tree.find_node(&["return", "run"]).unwrap();
        assert_eq!(tree.node(node).redirect(), Some(tree.root()));
        assert!(tree.node(node).children().is_empty());
        // The first run changes storage (result 1); the function returns that and stops.
        assert_eq!(
            tree.execute("function test:bad", source.clone()).unwrap(),
            1
        );
        assert!(broadcasts(&mut received).is_empty());
        // A command failing at run time makes the function return fail (0).
        assert_eq!(
            tree.execute("function test:bad", source.clone()).unwrap(),
            0
        );
        assert!(broadcasts(&mut received).is_empty());
    }

    #[test]
    fn return_outside_a_function_still_fails() {
        let tree = Arc::new(crate::game::commands::dispatcher());
        let (source, _received) = source(&tree, FunctionStore::default());
        assert!(tree.execute("return 1", source.clone()).is_err());
        assert!(tree.execute("return fail", source).is_err());
    }

    #[test]
    fn a_failing_command_is_reported_and_the_function_carries_on() {
        // The second merge changes nothing, which fails; vanilla reports it and runs the rest.
        let functions = store(&[(
            "test:carry",
            "data merge storage t {a:1}\ndata merge storage t {a:1}\nsay after",
        )]);
        let tree = Arc::new(crate::game::commands::dispatcher());
        let (source, mut received) = source(&tree, functions);
        tree.execute("function test:carry", source).unwrap();
        let actions: Vec<Action> = std::iter::from_fn(|| received.try_recv().ok()).collect();
        assert!(
            actions.iter().any(
                |action| matches!(action, Action::Feedback(f) if f.text.contains("Nothing changed"))
            ),
            "the failure is reported to the source: {actions:?}"
        );
        assert!(
            actions
                .iter()
                .any(|action| matches!(action, Action::Broadcast(f) if f.text.contains("after"))),
            "the line after the failure still runs: {actions:?}"
        );
    }

    #[test]
    fn debug_function_writes_each_command_and_its_result() {
        let functions = store(&[("test:two", "say a\nsay b\nnosuchcommand")]);
        let tree = Arc::new(crate::game::commands::dispatcher());
        let (source, _received) = source(&tree, functions);
        let dir = tempfile::tempdir().unwrap();
        let (count, file) = trace_into(&source, "test:two", dir.path()).unwrap();
        assert_eq!(count, 3);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("# Tracing function test:two"), "{text}");
        assert!(text.contains("$ say a\n    = 1"), "{text}");
        assert!(text.contains("$ nosuchcommand\n    ! "), "{text}");
        assert!(trace_into(&source, "test:none", dir.path()).is_err());
    }

    #[test]
    fn function_with_entity_reads_non_player_entity_nbt() {
        let functions = store(&[("test:macro_mob", "$say $(CustomName)")]);
        let tree = Arc::new(crate::game::commands::dispatcher());
        let (source, mut received) = source(&tree, functions);
        let mob_uuid = uuid::Uuid::from_u128(0xBEEF);
        let cow_id = ferrite_data::entity_props::by_name("minecraft:cow")
            .unwrap()
            .id;
        {
            let state = source.state.lock().unwrap();
            let mut index = state.entities.lock().unwrap();
            index.insert(crate::game::entity_index::CommandEntity {
                uuid: mob_uuid,
                network_id: 22,
                kind: cow_id,
                pos: [0.0, 64.0, 0.0],
                yaw: 0.0,
                pitch: 0.0,
                dimension: crate::game::Dimension::Overworld,
                tags: Default::default(),
                custom_name: Some("Moo".to_owned()),
                health: Some(10.0),
                attacker: None,
                owner: None,
                leasher: None,
                target: None,
            });
        }
        assert_eq!(
            tree.execute(
                &format!("function test:macro_mob with entity {mob_uuid}"),
                source,
            )
            .unwrap(),
            1
        );
        let said = broadcasts(&mut received);
        assert_eq!(said.len(), 1);
        assert!(said[0].contains("Moo"), "{said:?}");
    }
}
