//! JVM `.class` bytecode `Code`-attribute decoder and zero-dependency Rust C-ABI v2
//! auto-transpiler/compiler for simple-to-moderate Bukkit/Paper plugins.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use ferrite_plugin_meta::PluginMeta;
use zip::ZipArchive;

use crate::compat::{CompatReport, CompatVerdict, ConvertError, inspect_jar};

/// Recognized Bukkit/Paper event hook target extracted from a listener method descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NativeEventKind {
    PluginEnable,
    PluginDisable,
    PlayerJoin,
    PlayerQuit,
    PlayerChat,
    BlockBreak,
    BlockPlace,
    PlayerMove,
    PlayerInteract,
    EntityDamage,
    PlayerDeath,
    PlayerRespawn,
    InventoryClick,
    PlayerCommand,
    MobSpawn,
    FireSpread,
    WeatherChange,
    ChunkLoad,
    ServerTick,
}

/// High-level action extracted from JVM method bytecode.
#[derive(Debug, Clone, PartialEq)]
pub enum HandlerAction {
    SendMessage(String),
    Broadcast(String),
    SendActionBar(String),
    SendTitle {
        title: String,
        subtitle: String,
    },
    PlaySound(String),
    SetGameMode(u8),
    RequirePermission(String),
    CancelEvent,
    KeepInventory,
    KickPlayer(String),
    PerformCommand(String),
    SetHealth(u8),
    SetFood(u8),
    SetWorldTime(i64),
    GiveItem {
        item: String,
        amount: u8,
    },
    Log {
        level: u8,
        message: String,
    },
    Teleport {
        world: String,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
    },
    SetDamage(f64),
    SetBlock {
        world: String,
        x: i32,
        y: i32,
        z: i32,
        state_id: u32,
    },
    SetJoinQuitMessage(String),
    RequireOp,
    SetLevel(i32),
    AddPotionEffect {
        effect: String,
        duration_ticks: i32,
        amplifier: u8,
    },
    SpawnParticle {
        particle: String,
        count: i32,
    },
}

/// One extracted event listener handler or `onCommand` body.
#[derive(Debug, Clone, PartialEq)]
pub struct ExtractedHandler {
    pub event: Option<NativeEventKind>,
    pub is_command: bool,
    pub command_name: Option<String>,
    pub actions: Vec<HandlerAction>,
}

/// Result of analyzing a `.jar` for automatic zero-JNI Rust native compilation.
#[derive(Debug, Clone)]
pub struct AutoConvertPlan {
    pub meta: PluginMeta,
    pub report: CompatReport,
    pub handlers: Vec<ExtractedHandler>,
    pub auto_convertible: bool,
    pub fallback_reason: Option<String>,
}

/// Outcome of [`auto_build_native_plugin`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutoBuildOutcome {
    /// Compiled directly to a drop-in C-ABI v2 shared library at `path`.
    Built(PathBuf),
    /// Not eligible for automatic native transpilation; run via embedded JVM host instead.
    FallbackToJvm(String),
}

enum Cp {
    Empty,
    Utf8(String),
    Int(i32),
    Float(f32),
    Long(i64),
    Double(f64),
    Class(u16),
    StringLit(u16),
    NameAndType(u16),
    FieldRef { class_idx: u16, nat_idx: u16 },
    MethodRef { class_idx: u16, nat_idx: u16 },
    InvokeDynamic(u16),
    Other,
}

struct ByteCur<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> ByteCur<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }
    fn u8(&mut self) -> Option<u8> {
        let b = *self.bytes.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }
    fn u16(&mut self) -> Option<u16> {
        let s = self.bytes.get(self.pos..self.pos + 2)?;
        self.pos += 2;
        Some(u16::from_be_bytes([s[0], s[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        let s = self.bytes.get(self.pos..self.pos + 4)?;
        self.pos += 4;
        Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn skip(&mut self, n: usize) -> Option<()> {
        let end = self.pos.checked_add(n)?;
        if end > self.bytes.len() {
            return None;
        }
        self.pos = end;
        Some(())
    }
    fn slice(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let s = self.bytes.get(self.pos..end)?;
        self.pos = end;
        Some(s)
    }
}

fn event_from_descriptor(mname: &str, desc: &str) -> Option<NativeEventKind> {
    if mname == "onEnable" && desc == "()V" {
        return Some(NativeEventKind::PluginEnable);
    }
    if mname == "onDisable" && desc == "()V" {
        return Some(NativeEventKind::PluginDisable);
    }
    if mname == "run" && desc == "()V" {
        return Some(NativeEventKind::ServerTick);
    }
    if desc.contains("Lorg/bukkit/event/player/PlayerJoinEvent;") {
        Some(NativeEventKind::PlayerJoin)
    } else if desc.contains("Lorg/bukkit/event/player/PlayerQuitEvent;") {
        Some(NativeEventKind::PlayerQuit)
    } else if desc.contains("Lorg/bukkit/event/player/AsyncPlayerChatEvent;")
        || desc.contains("Lorg/bukkit/event/player/PlayerChatEvent;")
        || desc.contains("Lio/papermc/paper/event/player/AsyncChatEvent;")
    {
        Some(NativeEventKind::PlayerChat)
    } else if desc.contains("Lorg/bukkit/event/block/BlockBreakEvent;") {
        Some(NativeEventKind::BlockBreak)
    } else if desc.contains("Lorg/bukkit/event/block/BlockPlaceEvent;") {
        Some(NativeEventKind::BlockPlace)
    } else if desc.contains("Lorg/bukkit/event/block/BlockBurnEvent;")
        || desc.contains("Lorg/bukkit/event/block/BlockIgniteEvent;")
        || desc.contains("Lorg/bukkit/event/block/BlockSpreadEvent;")
    {
        Some(NativeEventKind::FireSpread)
    } else if desc.contains("Lorg/bukkit/event/player/PlayerMoveEvent;")
        || desc.contains("Lorg/bukkit/event/player/PlayerTeleportEvent;")
    {
        Some(NativeEventKind::PlayerMove)
    } else if desc.contains("Lorg/bukkit/event/player/PlayerInteractEvent;")
        || desc.contains("Lorg/bukkit/event/player/PlayerInteractEntityEvent;")
        || desc.contains("Lorg/bukkit/event/player/PlayerInteractAtEntityEvent;")
    {
        Some(NativeEventKind::PlayerInteract)
    } else if desc.contains("Lorg/bukkit/event/entity/EntityDamageEvent;")
        || desc.contains("Lorg/bukkit/event/entity/EntityDamageByEntityEvent;")
    {
        Some(NativeEventKind::EntityDamage)
    } else if desc.contains("Lorg/bukkit/event/entity/PlayerDeathEvent;") {
        Some(NativeEventKind::PlayerDeath)
    } else if desc.contains("Lorg/bukkit/event/player/PlayerRespawnEvent;") {
        Some(NativeEventKind::PlayerRespawn)
    } else if desc.contains("Lorg/bukkit/event/inventory/InventoryClickEvent;") {
        Some(NativeEventKind::InventoryClick)
    } else if desc.contains("Lorg/bukkit/event/player/PlayerCommandPreprocessEvent;") {
        Some(NativeEventKind::PlayerCommand)
    } else if desc.contains("Lorg/bukkit/event/entity/CreatureSpawnEvent;")
        || desc.contains("Lorg/bukkit/event/entity/EntitySpawnEvent;")
    {
        Some(NativeEventKind::MobSpawn)
    } else if desc.contains("Lorg/bukkit/event/weather/WeatherChangeEvent;")
        || desc.contains("Lorg/bukkit/event/weather/ThunderChangeEvent;")
    {
        Some(NativeEventKind::WeatherChange)
    } else if desc.contains("Lorg/bukkit/event/world/ChunkLoadEvent;")
        || desc.contains("Lorg/bukkit/event/world/ChunkPopulateEvent;")
    {
        Some(NativeEventKind::ChunkLoad)
    } else {
        None
    }
}

/// Decodes methods and `Code` attributes from one JVM `.class` buffer and extracts high-level
/// Bukkit event/command actions.
pub fn extract_handlers_from_class(bytes: &[u8]) -> Vec<ExtractedHandler> {
    extract_handlers_from_class_with_config(bytes, &std::collections::HashMap::new())
}

/// Decodes methods and `Code` attributes from one JVM `.class` buffer, resolving
/// `getConfig().getString("key")` calls against `config_kv`.
pub fn extract_handlers_from_class_with_config(
    bytes: &[u8],
    config_kv: &std::collections::HashMap<String, String>,
) -> Vec<ExtractedHandler> {
    let mut cur = ByteCur::new(bytes);
    if cur.u32() != Some(0xCAFE_BABE) {
        return Vec::new();
    }
    if cur.u16().is_none() || cur.u16().is_none() {
        return Vec::new();
    }
    let Some(cp_count) = cur.u16().map(usize::from) else {
        return Vec::new();
    };
    let mut cp = Vec::with_capacity(cp_count);
    cp.push(Cp::Empty);
    let mut i = 1;
    while i < cp_count {
        let Some(tag) = cur.u8() else {
            return Vec::new();
        };
        match tag {
            1 => {
                let Some(len) = cur.u16().map(usize::from) else {
                    return Vec::new();
                };
                let Some(raw) = cur.slice(len) else {
                    return Vec::new();
                };
                cp.push(Cp::Utf8(String::from_utf8_lossy(raw).into_owned()));
            }
            3 => {
                let Some(v) = cur.u32() else {
                    return Vec::new();
                };
                cp.push(Cp::Int(v as i32));
            }
            4 => {
                let Some(v) = cur.u32() else {
                    return Vec::new();
                };
                cp.push(Cp::Float(f32::from_bits(v)));
            }
            5 => {
                let (Some(hi), Some(lo)) = (cur.u32(), cur.u32()) else {
                    return Vec::new();
                };
                let v = ((u64::from(hi) << 32) | u64::from(lo)) as i64;
                cp.push(Cp::Long(v));
                cp.push(Cp::Empty);
                i += 1;
            }
            6 => {
                let (Some(hi), Some(lo)) = (cur.u32(), cur.u32()) else {
                    return Vec::new();
                };
                let v = f64::from_bits((u64::from(hi) << 32) | u64::from(lo));
                cp.push(Cp::Double(v));
                cp.push(Cp::Empty);
                i += 1;
            }
            7 => {
                let Some(name_idx) = cur.u16() else {
                    return Vec::new();
                };
                cp.push(Cp::Class(name_idx));
            }
            8 => {
                let Some(idx) = cur.u16() else {
                    return Vec::new();
                };
                cp.push(Cp::StringLit(idx));
            }
            16 | 19 | 20 => {
                if cur.skip(2).is_none() {
                    return Vec::new();
                }
                cp.push(Cp::Other);
            }
            9 => {
                let (Some(c), Some(n)) = (cur.u16(), cur.u16()) else {
                    return Vec::new();
                };
                cp.push(Cp::FieldRef {
                    class_idx: c,
                    nat_idx: n,
                });
            }
            17 => {
                if cur.skip(4).is_none() {
                    return Vec::new();
                }
                cp.push(Cp::Other);
            }
            18 => {
                let (Some(bsm_idx), Some(_nat_idx)) = (cur.u16(), cur.u16()) else {
                    return Vec::new();
                };
                cp.push(Cp::InvokeDynamic(bsm_idx));
            }
            10 | 11 => {
                let (Some(c), Some(n)) = (cur.u16(), cur.u16()) else {
                    return Vec::new();
                };
                cp.push(Cp::MethodRef {
                    class_idx: c,
                    nat_idx: n,
                });
            }
            12 => {
                let (Some(n), Some(_d)) = (cur.u16(), cur.u16()) else {
                    return Vec::new();
                };
                cp.push(Cp::NameAndType(n));
            }
            15 => {
                if cur.skip(3).is_none() {
                    return Vec::new();
                }
                cp.push(Cp::Other);
            }
            _ => return Vec::new(),
        }
        i += 1;
    }

    let utf8 = |idx: u16| -> Option<&str> {
        match cp.get(usize::from(idx)) {
            Some(Cp::Utf8(s)) => Some(s.as_str()),
            _ => None,
        }
    };
    let class_name = |idx: u16| -> Option<&str> {
        match cp.get(usize::from(idx)) {
            Some(Cp::Class(u)) => utf8(*u),
            _ => None,
        }
    };
    let string_lit = |idx: u16| -> Option<&str> {
        match cp.get(usize::from(idx)) {
            Some(Cp::StringLit(u)) => utf8(*u),
            Some(Cp::Utf8(s)) => Some(s.as_str()),
            _ => None,
        }
    };
    let num_lit = |idx: u16| -> Option<f64> {
        match cp.get(usize::from(idx)) {
            Some(Cp::Int(v)) => Some(f64::from(*v)),
            Some(Cp::Float(v)) => Some(f64::from(*v)),
            Some(Cp::Long(v)) => Some(*v as f64),
            Some(Cp::Double(v)) => Some(*v),
            _ => None,
        }
    };
    let method_ref = |idx: u16| -> Option<(&str, &str)> {
        let Some(Cp::MethodRef { class_idx, nat_idx }) = cp.get(usize::from(idx)) else {
            return None;
        };
        let Some(Cp::NameAndType(name_idx)) = cp.get(usize::from(*nat_idx)) else {
            return None;
        };
        let owner = class_name(*class_idx).unwrap_or("");
        Some((owner, utf8(*name_idx)?))
    };
    let field_ref = |idx: u16| -> Option<(&str, &str)> {
        let Some(Cp::FieldRef { class_idx, nat_idx }) = cp.get(usize::from(idx)) else {
            return None;
        };
        let Some(Cp::NameAndType(name_idx)) = cp.get(usize::from(*nat_idx)) else {
            return None;
        };
        let owner = class_name(*class_idx).unwrap_or("");
        Some((owner, utf8(*name_idx)?))
    };

    // access_flags, this_class, super_class
    if cur.skip(6).is_none() {
        return Vec::new();
    }
    let Some(ifaces) = cur.u16().map(usize::from) else {
        return Vec::new();
    };
    if cur.skip(ifaces * 2).is_none() {
        return Vec::new();
    }
    // Skip fields
    let Some(fields) = cur.u16().map(usize::from) else {
        return Vec::new();
    };
    for _ in 0..fields {
        if cur.skip(6).is_none() {
            return Vec::new();
        }
        let Some(attrs) = cur.u16().map(usize::from) else {
            return Vec::new();
        };
        for _ in 0..attrs {
            if cur.skip(2).is_none() {
                return Vec::new();
            }
            let Some(len) = cur.u32().map(|v| v as usize) else {
                return Vec::new();
            };
            if cur.skip(len).is_none() {
                return Vec::new();
            }
        }
    }

    // Parse methods first (collect Code slices so class-level BootstrapMethods can be read next)
    let Some(methods) = cur.u16().map(usize::from) else {
        return Vec::new();
    };
    let mut pending: Vec<(Option<NativeEventKind>, bool, &[u8])> = Vec::new();
    for _ in 0..methods {
        let (Some(_acc), Some(name_idx), Some(desc_idx), Some(attrs)) =
            (cur.u16(), cur.u16(), cur.u16(), cur.u16())
        else {
            break;
        };
        let mname = utf8(name_idx).unwrap_or("");
        let mdesc = utf8(desc_idx).unwrap_or("");
        let event = event_from_descriptor(mname, mdesc);
        let is_command = mname == "onCommand";

        let mut code_bytes: Option<&[u8]> = None;
        for _ in 0..attrs {
            let (Some(attr_name_idx), Some(attr_len)) = (cur.u16(), cur.u32()) else {
                break;
            };
            let Some(attr_data) = cur.slice(attr_len as usize) else {
                break;
            };
            if utf8(attr_name_idx) == Some("Code") && attr_data.len() >= 8 {
                let code_len =
                    u32::from_be_bytes([attr_data[4], attr_data[5], attr_data[6], attr_data[7]])
                        as usize;
                if 8 + code_len <= attr_data.len() {
                    code_bytes = Some(&attr_data[8..8 + code_len]);
                }
            }
        }

        if (event.is_some() || is_command)
            && let Some(code) = code_bytes
        {
            pending.push((event, is_command, code));
        }
    }

    // Parse class-level BootstrapMethods attribute for Java 9+ invokedynamic string concat recipes
    let mut bsm_recipes: Vec<Option<String>> = Vec::new();
    if let Some(class_attrs) = cur.u16().map(usize::from) {
        for _ in 0..class_attrs {
            let (Some(attr_name_idx), Some(attr_len)) = (cur.u16(), cur.u32()) else {
                break;
            };
            let Some(attr_data) = cur.slice(attr_len as usize) else {
                break;
            };
            if utf8(attr_name_idx) == Some("BootstrapMethods") && attr_data.len() >= 2 {
                let mut bcur = ByteCur::new(attr_data);
                if let Some(num_bsm) = bcur.u16().map(usize::from) {
                    for _ in 0..num_bsm {
                        let (Some(_bsm_ref), Some(num_args)) = (bcur.u16(), bcur.u16()) else {
                            break;
                        };
                        let mut recipe = None;
                        for _ in 0..num_args {
                            let Some(arg_idx) = bcur.u16() else {
                                break;
                            };
                            if recipe.is_none()
                                && let Some(s) = string_lit(arg_idx)
                            {
                                recipe = Some(s.to_owned());
                            }
                        }
                        bsm_recipes.push(recipe);
                    }
                }
            }
        }
    }

    let indy_recipe = |idx: u16| -> Option<&str> {
        let Some(Cp::InvokeDynamic(bsm_idx)) = cp.get(usize::from(idx)) else {
            return None;
        };
        bsm_recipes
            .get(usize::from(*bsm_idx))
            .and_then(|opt| opt.as_deref())
    };

    let mut out = Vec::new();
    for (event, is_command, code) in pending {
        if is_command {
            let buckets = decode_command_buckets(
                code,
                &string_lit,
                &num_lit,
                &method_ref,
                &field_ref,
                &indy_recipe,
                config_kv,
            );
            for (command_name, actions) in buckets {
                if !actions.is_empty() {
                    out.push(ExtractedHandler {
                        event: None,
                        is_command: true,
                        command_name,
                        actions,
                    });
                }
            }
        } else {
            let actions = decode_actions(
                code,
                &string_lit,
                &num_lit,
                &method_ref,
                &field_ref,
                &indy_recipe,
                config_kv,
            );
            if !actions.is_empty() {
                out.push(ExtractedHandler {
                    event,
                    is_command: false,
                    command_name: None,
                    actions,
                });
            }
        }
    }
    out
}

fn flatten_yaml_value(
    prefix: &str,
    val: &serde_norway::Value,
    out: &mut std::collections::HashMap<String, String>,
) {
    match val {
        serde_norway::Value::Mapping(map) => {
            for (k, v) in map {
                if let Some(ks) = k.as_str() {
                    let next = if prefix.is_empty() {
                        ks.to_owned()
                    } else {
                        format!("{prefix}.{ks}")
                    };
                    flatten_yaml_value(&next, v, out);
                }
            }
        }
        serde_norway::Value::String(s) if !prefix.is_empty() => {
            out.insert(prefix.to_owned(), s.clone());
        }
        serde_norway::Value::Bool(b) if !prefix.is_empty() => {
            out.insert(prefix.to_owned(), b.to_string());
        }
        serde_norway::Value::Number(n) if !prefix.is_empty() => {
            out.insert(prefix.to_owned(), n.to_string());
        }
        _ => {}
    }
}

fn parse_simple_yaml_kv(yaml: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    if let Ok(val) = serde_norway::from_str::<serde_norway::Value>(yaml) {
        flatten_yaml_value("", &val, &mut map);
    }
    if map.is_empty() {
        for line in yaml.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once(':') {
                let key = k.trim();
                let val = v.trim().trim_matches('"').trim_matches('\'');
                if !key.is_empty() && !val.is_empty() {
                    map.insert(key.to_owned(), val.to_owned());
                }
            }
        }
    }
    map
}

fn is_non_material_enum(owner: &str, fname: &str) -> bool {
    if owner.contains("ChatColor")
        || owner.contains("NamedTextColor")
        || owner.contains("TextDecoration")
        || owner.contains("BarColor")
        || owner.contains("BarStyle")
        || owner.contains("BlockFace")
        || owner.contains("EquipmentSlot")
        || owner.contains("EventPriority")
        || owner.contains("Difficulty")
        || owner.contains("Sound")
        || owner.contains("Particle")
        || owner.contains("Action")
    {
        return true;
    }
    matches!(
        fname,
        "BLACK"
            | "DARK_BLUE"
            | "DARK_GREEN"
            | "DARK_AQUA"
            | "DARK_RED"
            | "DARK_PURPLE"
            | "GOLD"
            | "GRAY"
            | "DARK_GRAY"
            | "BLUE"
            | "GREEN"
            | "AQUA"
            | "RED"
            | "LIGHT_PURPLE"
            | "YELLOW"
            | "WHITE"
            | "BOLD"
            | "ITALIC"
            | "UNDERLINE"
            | "STRIKETHROUGH"
            | "RESET"
            | "MAGIC"
    )
}

fn common_block_state_id(material: &str) -> u32 {
    let short = material.strip_prefix("minecraft:").unwrap_or(material);
    match short {
        "air" | "cave_air" | "void_air" => 0,
        "stone" => 1,
        "grass_block" => 9,
        "dirt" => 10,
        "cobblestone" => 14,
        "oak_planks" => 15,
        "bedrock" => 85,
        "water" => 86,
        "lava" => 102,
        "sand" => 118,
        "gravel" => 121,
        "glass" => 290,
        "obsidian" => 1599,
        "glowstone" => 4480,
        _ => 1,
    }
}

fn decode_command_buckets<'a>(
    code: &[u8],
    string_lit: &impl Fn(u16) -> Option<&'a str>,
    num_lit: &impl Fn(u16) -> Option<f64>,
    method_ref: &impl Fn(u16) -> Option<(&'a str, &'a str)>,
    field_ref: &impl Fn(u16) -> Option<(&'a str, &'a str)>,
    indy_recipe: &impl Fn(u16) -> Option<&'a str>,
    config_kv: &std::collections::HashMap<String, String>,
) -> Vec<(Option<String>, Vec<HandlerAction>)> {
    decode_actions_inner(
        code,
        string_lit,
        num_lit,
        method_ref,
        field_ref,
        indy_recipe,
        config_kv,
        true,
    )
}

fn decode_actions<'a>(
    code: &[u8],
    string_lit: &impl Fn(u16) -> Option<&'a str>,
    num_lit: &impl Fn(u16) -> Option<f64>,
    method_ref: &impl Fn(u16) -> Option<(&'a str, &'a str)>,
    field_ref: &impl Fn(u16) -> Option<(&'a str, &'a str)>,
    indy_recipe: &impl Fn(u16) -> Option<&'a str>,
    config_kv: &std::collections::HashMap<String, String>,
) -> Vec<HandlerAction> {
    decode_actions_inner(
        code,
        string_lit,
        num_lit,
        method_ref,
        field_ref,
        indy_recipe,
        config_kv,
        false,
    )
    .into_iter()
    .flat_map(|(_, acts)| acts)
    .collect()
}

#[allow(clippy::too_many_arguments)]
fn decode_actions_inner<'a>(
    code: &[u8],
    string_lit: &impl Fn(u16) -> Option<&'a str>,
    num_lit: &impl Fn(u16) -> Option<f64>,
    method_ref: &impl Fn(u16) -> Option<(&'a str, &'a str)>,
    field_ref: &impl Fn(u16) -> Option<(&'a str, &'a str)>,
    indy_recipe: &impl Fn(u16) -> Option<&'a str>,
    config_kv: &std::collections::HashMap<String, String>,
    split_commands: bool,
) -> Vec<(Option<String>, Vec<HandlerAction>)> {
    let mut buckets: Vec<(Option<String>, Vec<HandlerAction>)> = vec![(None, Vec::new())];
    let mut cur_bucket = 0usize;
    let mut str_stack: Vec<String> = Vec::new();
    let mut num_stack: Vec<f64> = Vec::new();
    let mut last_bool: Option<bool> = None;
    let mut last_gamemode: Option<u8> = None;
    let mut last_material: Option<String> = None;
    let mut last_potion: Option<String> = None;
    let mut last_particle: Option<String> = None;
    let mut last_world: String = "world".to_owned();
    let mut last_location: Option<(String, f64, f64, f64, f32, f32)> = None;
    let mut pc = 0usize;

    let push_action = |buckets: &mut Vec<(Option<String>, Vec<HandlerAction>)>,
                       idx: usize,
                       act: HandlerAction| {
        buckets[idx].1.push(act);
    };

    while pc < code.len() {
        let op_pc = pc;
        let op = code[pc];
        pc += 1;
        match op {
            0x02 => num_stack.push(-1.0), // iconst_m1
            0x03 => {
                last_bool = Some(false);
                num_stack.push(0.0);
            }
            0x04 => {
                last_bool = Some(true);
                num_stack.push(1.0);
            }
            0x05..=0x08 => num_stack.push(f64::from(op - 0x03)), // iconst_2..5
            0x09 => num_stack.push(0.0),                         // lconst_0
            0x0a => num_stack.push(1.0),                         // lconst_1
            0x0b => num_stack.push(0.0),                         // fconst_0
            0x0c => num_stack.push(1.0),                         // fconst_1
            0x0d => num_stack.push(2.0),                         // fconst_2
            0x0e => num_stack.push(0.0),                         // dconst_0
            0x0f => num_stack.push(1.0),                         // dconst_1
            0x10 => {
                // bipush (1-byte signed immediate)
                if let Some(&b) = code.get(pc) {
                    pc += 1;
                    num_stack.push(f64::from(b as i8));
                }
            }
            0x11 => {
                // sipush (2-byte signed immediate)
                if pc + 2 <= code.len() {
                    let v = i16::from_be_bytes([code[pc], code[pc + 1]]);
                    pc += 2;
                    num_stack.push(f64::from(v));
                }
            }
            0x12 => {
                // ldc (1-byte index)
                if let Some(&idx) = code.get(pc) {
                    pc += 1;
                    if let Some(s) = string_lit(u16::from(idx)) {
                        str_stack.push(s.to_owned());
                    } else if let Some(n) = num_lit(u16::from(idx)) {
                        num_stack.push(n);
                    }
                }
            }
            0x13 | 0x14 => {
                // ldc_w / ldc2_w (2-byte index)
                if pc + 2 <= code.len() {
                    let idx = u16::from_be_bytes([code[pc], code[pc + 1]]);
                    pc += 2;
                    if let Some(s) = string_lit(idx) {
                        str_stack.push(s.to_owned());
                    } else if let Some(n) = num_lit(idx) {
                        num_stack.push(n);
                    }
                }
            }
            0xb2 => {
                // getstatic (e.g. GameMode.CREATIVE / Material.DIAMOND / Sound.*)
                if pc + 2 <= code.len() {
                    let idx = u16::from_be_bytes([code[pc], code[pc + 1]]);
                    pc += 2;
                    if let Some((owner, fname)) = field_ref(idx) {
                        match fname {
                            "SURVIVAL" => last_gamemode = Some(0),
                            "CREATIVE" => last_gamemode = Some(1),
                            "ADVENTURE" => last_gamemode = Some(2),
                            "SPECTATOR" => last_gamemode = Some(3),
                            other if owner.contains("Sound") => {
                                str_stack.push(format!(
                                    "minecraft:{}",
                                    other.to_ascii_lowercase().replace('_', ".")
                                ));
                            }
                            other if owner.contains("PotionEffectType") => {
                                last_potion =
                                    Some(format!("minecraft:{}", other.to_ascii_lowercase()));
                            }
                            other if owner.contains("Particle") => {
                                last_particle =
                                    Some(format!("minecraft:{}", other.to_ascii_lowercase()));
                            }
                            other
                                if !is_non_material_enum(owner, other)
                                    && other
                                        .chars()
                                        .all(|c| c.is_ascii_uppercase() || c == '_')
                                    && other.len() >= 3 =>
                            {
                                last_material =
                                    Some(format!("minecraft:{}", other.to_ascii_lowercase()));
                            }
                            _ => {}
                        }
                    }
                }
            }
            0xb6..=0xb9 => {
                // invokevirtual, invokespecial, invokestatic, invokeinterface
                if pc + 2 <= code.len() {
                    let idx = u16::from_be_bytes([code[pc], code[pc + 1]]);
                    pc += if op == 0xb9 { 4 } else { 2 };
                    if let Some((owner, name)) = method_ref(idx) {
                        match name {
                            "<init>" if owner.ends_with("/Location") => {
                                if num_stack.len() >= 5 {
                                    let pitch = num_stack.pop().unwrap_or(0.0) as f32;
                                    let yaw = num_stack.pop().unwrap_or(0.0) as f32;
                                    let z = num_stack.pop().unwrap_or(0.0);
                                    let y = num_stack.pop().unwrap_or(64.0);
                                    let x = num_stack.pop().unwrap_or(0.0);
                                    last_location = Some((last_world.clone(), x, y, z, yaw, pitch));
                                } else if num_stack.len() >= 3 {
                                    let z = num_stack.pop().unwrap_or(0.0);
                                    let y = num_stack.pop().unwrap_or(64.0);
                                    let x = num_stack.pop().unwrap_or(0.0);
                                    last_location = Some((last_world.clone(), x, y, z, 0.0, 0.0));
                                }
                            }
                            "getWorld" => {
                                if let Some(w) = str_stack.pop() {
                                    last_world = w;
                                }
                            }
                            "append" | "concat" if str_stack.len() >= 2 => {
                                if let (Some(rhs), Some(lhs)) = (str_stack.pop(), str_stack.pop()) {
                                    str_stack.push(format!("{lhs}{rhs}"));
                                }
                            }
                            "equalsIgnoreCase" | "equals" if split_commands => {
                                if let Some(cmd_name) = str_stack.pop() {
                                    let lower = cmd_name.to_ascii_lowercase();
                                    if !lower.is_empty()
                                        && lower.chars().all(|c| {
                                            c.is_ascii_alphanumeric() || c == '_' || c == '-'
                                        })
                                    {
                                        buckets.push((Some(lower), Vec::new()));
                                        cur_bucket = buckets.len() - 1;
                                    }
                                }
                            }
                            "getString" => {
                                if let Some(key) = str_stack.pop() {
                                    let resolved = config_kv.get(&key).cloned().unwrap_or(key);
                                    str_stack.push(resolved);
                                }
                            }
                            "getInt" | "getDouble" | "getLong" => {
                                if let Some(key) = str_stack.pop()
                                    && let Some(val) =
                                        config_kv.get(&key).and_then(|v| v.parse::<f64>().ok())
                                {
                                    num_stack.push(val);
                                }
                            }
                            "getBoolean" => {
                                if let Some(key) = str_stack.pop()
                                    && let Some(val) =
                                        config_kv.get(&key).and_then(|v| v.parse::<bool>().ok())
                                {
                                    last_bool = Some(val);
                                }
                            }
                            "hasPermission" => {
                                if let Some(perm) = str_stack.pop() {
                                    push_action(
                                        &mut buckets,
                                        cur_bucket,
                                        HandlerAction::RequirePermission(perm),
                                    );
                                }
                            }
                            "sendMessage" | "sendPlainMessage" | "sendRichMessage" => {
                                if let Some(msg) = str_stack.pop() {
                                    push_action(
                                        &mut buckets,
                                        cur_bucket,
                                        HandlerAction::SendMessage(msg),
                                    );
                                }
                            }
                            "broadcastMessage" | "broadcast" => {
                                if let Some(msg) = str_stack.pop() {
                                    push_action(
                                        &mut buckets,
                                        cur_bucket,
                                        HandlerAction::Broadcast(msg),
                                    );
                                }
                            }
                            "setJoinMessage" | "setQuitMessage" | "joinMessage" | "quitMessage" => {
                                if let Some(msg) = str_stack.pop() {
                                    push_action(
                                        &mut buckets,
                                        cur_bucket,
                                        HandlerAction::SetJoinQuitMessage(msg),
                                    );
                                }
                            }
                            "sendActionBar" => {
                                if let Some(msg) = str_stack.pop() {
                                    push_action(
                                        &mut buckets,
                                        cur_bucket,
                                        HandlerAction::SendActionBar(msg),
                                    );
                                }
                            }
                            "sendTitle" | "showTitle" => {
                                let subtitle = str_stack.pop().unwrap_or_default();
                                let title = str_stack.pop().unwrap_or_default();
                                if !title.is_empty() || !subtitle.is_empty() {
                                    push_action(
                                        &mut buckets,
                                        cur_bucket,
                                        HandlerAction::SendTitle { title, subtitle },
                                    );
                                }
                            }
                            "playSound" => {
                                if let Some(sound) = str_stack.pop() {
                                    push_action(
                                        &mut buckets,
                                        cur_bucket,
                                        HandlerAction::PlaySound(sound),
                                    );
                                }
                            }
                            "setGameMode" => {
                                if let Some(gm) = last_gamemode.take() {
                                    push_action(
                                        &mut buckets,
                                        cur_bucket,
                                        HandlerAction::SetGameMode(gm),
                                    );
                                }
                            }
                            "setCancelled" => {
                                if last_bool == Some(true) {
                                    push_action(
                                        &mut buckets,
                                        cur_bucket,
                                        HandlerAction::CancelEvent,
                                    );
                                }
                                last_bool = None;
                            }
                            "setKeepInventory" => {
                                if last_bool == Some(true) {
                                    push_action(
                                        &mut buckets,
                                        cur_bucket,
                                        HandlerAction::KeepInventory,
                                    );
                                }
                                last_bool = None;
                            }
                            "setDamage" => {
                                let dmg = num_stack.pop().unwrap_or(0.0).max(0.0);
                                push_action(
                                    &mut buckets,
                                    cur_bucket,
                                    HandlerAction::SetDamage(dmg),
                                );
                            }
                            "kickPlayer" | "kick" => {
                                let reason = str_stack
                                    .pop()
                                    .unwrap_or_else(|| "Kicked by plugin".to_owned());
                                push_action(
                                    &mut buckets,
                                    cur_bucket,
                                    HandlerAction::KickPlayer(reason),
                                );
                            }
                            "performCommand" | "dispatchCommand" => {
                                if let Some(cmd) = str_stack.pop() {
                                    push_action(
                                        &mut buckets,
                                        cur_bucket,
                                        HandlerAction::PerformCommand(cmd),
                                    );
                                }
                            }
                            "setHealth" => {
                                let hp =
                                    num_stack.pop().unwrap_or(20.0).round().clamp(0.0, 20.0) as u8;
                                push_action(&mut buckets, cur_bucket, HandlerAction::SetHealth(hp));
                            }
                            "setFoodLevel" => {
                                let food =
                                    num_stack.pop().unwrap_or(20.0).round().clamp(0.0, 20.0) as u8;
                                push_action(&mut buckets, cur_bucket, HandlerAction::SetFood(food));
                            }
                            "setTime" | "setFullTime" => {
                                let ticks =
                                    num_stack.pop().unwrap_or(1000.0).round().max(0.0) as i64;
                                push_action(
                                    &mut buckets,
                                    cur_bucket,
                                    HandlerAction::SetWorldTime(ticks),
                                );
                            }
                            "addItem" => {
                                if let Some(item) = last_material.take() {
                                    let amount =
                                        num_stack.pop().unwrap_or(1.0).round().clamp(1.0, 64.0)
                                            as u8;
                                    push_action(
                                        &mut buckets,
                                        cur_bucket,
                                        HandlerAction::GiveItem { item, amount },
                                    );
                                }
                            }
                            "teleport" | "teleportAsync" => {
                                if let Some((world, x, y, z, yaw, pitch)) = last_location.take() {
                                    push_action(
                                        &mut buckets,
                                        cur_bucket,
                                        HandlerAction::Teleport {
                                            world,
                                            x,
                                            y,
                                            z,
                                            yaw,
                                            pitch,
                                        },
                                    );
                                }
                            }
                            "setType" => {
                                if let Some(mat) = last_material.take()
                                    && let Some((world, x, y, z, _, _)) = last_location.take()
                                {
                                    push_action(
                                        &mut buckets,
                                        cur_bucket,
                                        HandlerAction::SetBlock {
                                            world,
                                            x: x.floor() as i32,
                                            y: y.floor() as i32,
                                            z: z.floor() as i32,
                                            state_id: common_block_state_id(&mat),
                                        },
                                    );
                                }
                            }
                            "info" | "fine" | "println" => {
                                if let Some(message) = str_stack.pop() {
                                    push_action(
                                        &mut buckets,
                                        cur_bucket,
                                        HandlerAction::Log { level: 1, message },
                                    );
                                }
                            }
                            "warning" => {
                                if let Some(message) = str_stack.pop() {
                                    push_action(
                                        &mut buckets,
                                        cur_bucket,
                                        HandlerAction::Log { level: 2, message },
                                    );
                                }
                            }
                            "severe" => {
                                if let Some(message) = str_stack.pop() {
                                    push_action(
                                        &mut buckets,
                                        cur_bucket,
                                        HandlerAction::Log { level: 3, message },
                                    );
                                }
                            }
                            "isOp" => {
                                push_action(&mut buckets, cur_bucket, HandlerAction::RequireOp);
                            }
                            "setLevel" | "giveExpLevels" => {
                                let lvl = num_stack.pop().unwrap_or(1.0).round() as i32;
                                push_action(&mut buckets, cur_bucket, HandlerAction::SetLevel(lvl));
                            }
                            "addPotionEffect" => {
                                if let Some(effect) = last_potion.take() {
                                    let amplifier =
                                        num_stack.pop().unwrap_or(0.0).round().clamp(0.0, 255.0)
                                            as u8;
                                    let duration_ticks =
                                        num_stack.pop().unwrap_or(200.0).round().max(20.0) as i32;
                                    push_action(
                                        &mut buckets,
                                        cur_bucket,
                                        HandlerAction::AddPotionEffect {
                                            effect,
                                            duration_ticks,
                                            amplifier,
                                        },
                                    );
                                }
                            }
                            "spawnParticle" => {
                                if let Some(particle) = last_particle.take() {
                                    let count =
                                        num_stack.pop().unwrap_or(10.0).round().clamp(1.0, 256.0)
                                            as i32;
                                    push_action(
                                        &mut buckets,
                                        cur_bucket,
                                        HandlerAction::SpawnParticle { particle, count },
                                    );
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            0xba => {
                // invokedynamic: resolve Java 9+ StringConcatFactory.makeConcatWithConstants recipe
                if pc + 4 <= code.len() {
                    let idx = u16::from_be_bytes([code[pc], code[pc + 1]]);
                    pc += 4;
                    if let Some(recipe) = indy_recipe(idx) {
                        let slot_count = recipe.chars().filter(|&c| c == '\u{0001}').count();
                        let mut args = Vec::with_capacity(slot_count);
                        for _ in 0..slot_count {
                            args.push(str_stack.pop().unwrap_or_else(|| "{player}".to_owned()));
                        }
                        args.reverse();
                        let mut rendered = String::with_capacity(recipe.len() + 16);
                        let mut arg_iter = args.into_iter();
                        for ch in recipe.chars() {
                            if ch == '\u{0001}' {
                                if let Some(a) = arg_iter.next() {
                                    rendered.push_str(&a);
                                }
                            } else {
                                rendered.push(ch);
                            }
                        }
                        if !rendered.is_empty() {
                            str_stack.push(rendered);
                        }
                    }
                }
            }
            // Variable-length JVM opcodes
            0xaa => {
                // tableswitch: 0..3 pad bytes to 4-byte boundary after opcode, default(4), low(4), high(4), (high-low+1)*4
                let pad = (4 - ((op_pc + 1) % 4)) % 4;
                pc = pc.saturating_add(pad);
                if pc + 12 <= code.len() {
                    let low = i32::from_be_bytes([
                        code[pc + 4],
                        code[pc + 5],
                        code[pc + 6],
                        code[pc + 7],
                    ]);
                    let high = i32::from_be_bytes([
                        code[pc + 8],
                        code[pc + 9],
                        code[pc + 10],
                        code[pc + 11],
                    ]);
                    pc += 12;
                    if high >= low {
                        let count = (high as i64 - low as i64 + 1) as usize;
                        pc = pc.saturating_add(count.saturating_mul(4));
                    }
                }
            }
            0xab => {
                // lookupswitch: 0..3 pad bytes, default(4), npairs(4), npairs*8
                let pad = (4 - ((op_pc + 1) % 4)) % 4;
                pc = pc.saturating_add(pad);
                if pc + 8 <= code.len() {
                    let npairs = i32::from_be_bytes([
                        code[pc + 4],
                        code[pc + 5],
                        code[pc + 6],
                        code[pc + 7],
                    ]);
                    pc += 8;
                    if npairs > 0 {
                        pc = pc.saturating_add((npairs as usize).saturating_mul(8));
                    }
                }
            }
            0xc4 => {
                // wide: 1-byte sub-opcode + 2-byte index (+ 2-byte const if iinc 0x84)
                if let Some(&sub) = code.get(pc) {
                    pc += if sub == 0x84 { 5 } else { 3 };
                }
            }
            // Skip known fixed-size multi-byte opcodes so pc stays aligned
            0x15..=0x19 | 0x36..=0x3a | 0xbc => pc = pc.saturating_add(1),
            0x84 | 0x99..=0xa8 | 0xb3..=0xb5 | 0xbb | 0xbd | 0xc0 | 0xc1 | 0xc6 | 0xc7 => {
                pc = pc.saturating_add(2)
            }
            0xc5 => pc = pc.saturating_add(3),
            0xc8 | 0xc9 => pc = pc.saturating_add(4),
            _ => {}
        }
    }
    buckets
}

/// Inspects a `.jar` archive and determines whether it can be automatically transpiled and
/// compiled into a zero-JNI Rust C-ABI v2 native plugin.
pub fn analyze_jar_for_auto_convert(jar_path: &Path) -> Result<AutoConvertPlan, ConvertError> {
    let (meta, config, report) = inspect_jar(jar_path)?;
    let config_kv = config
        .as_deref()
        .map(parse_simple_yaml_kv)
        .unwrap_or_default();
    let file = File::open(jar_path)?;
    let mut archive = ZipArchive::new(file)?;
    let mut handlers = Vec::new();
    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx)?;
        if entry.name()?.ends_with(".class") {
            let mut bytes = Vec::with_capacity(entry.size() as usize);
            entry.read_to_end(&mut bytes)?;
            handlers.extend(extract_handlers_from_class_with_config(&bytes, &config_kv));
        }
    }

    let fallback_reason = if report.verdict != CompatVerdict::ReadyForJvmHost {
        Some(format!(
            "verdict is {:?} (blockers={}, unverified={})",
            report.verdict,
            report.blockers.len(),
            report.unverified_apis.len()
        ))
    } else if report.class_files_scanned > 64 {
        Some(format!(
            "plugin has {} class files (> 64); routing to embedded JVM host for full fidelity",
            report.class_files_scanned
        ))
    } else if handlers.is_empty() {
        Some("no auto-transpilable event/command actions detected".to_owned())
    } else {
        None
    };

    let auto_convertible = fallback_reason.is_none();
    Ok(AutoConvertPlan {
        meta,
        report,
        handlers,
        auto_convertible,
        fallback_reason,
    })
}

fn emit_actions_rs(actions: &[HandlerAction], has_player: bool) -> String {
    let mut out = String::new();
    for action in actions {
        match action {
            HandlerAction::SendMessage(msg) if has_player => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ let m = {msg:?}; (cb.send_message)(uuid_ptr, m.as_ptr(), m.len()); }}\n"
                ));
            }
            HandlerAction::SendMessage(msg) | HandlerAction::Broadcast(msg) => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ let m = {msg:?}; (cb.broadcast)(m.as_ptr(), m.len()); }}\n"
                ));
            }
            HandlerAction::SendActionBar(msg) if has_player => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ let m = {msg:?}; (cb.send_action_bar)(uuid_ptr, m.as_ptr(), m.len()); }}\n"
                ));
            }
            HandlerAction::SendTitle { title, subtitle } if has_player => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ let t = {title:?}; let s = {subtitle:?}; (cb.send_title)(uuid_ptr, t.as_ptr(), t.len(), s.as_ptr(), s.len(), 10, 70, 20); }}\n"
                ));
            }
            HandlerAction::PlaySound(sound) if has_player => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ let s = {sound:?}; (cb.play_sound)(uuid_ptr, s.as_ptr(), s.len(), 0.0, 0.0, 0.0, 1.0, 1.0); }}\n"
                ));
            }
            HandlerAction::SetGameMode(gm) if has_player => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ (cb.set_gamemode)(uuid_ptr, {gm}); }}\n"
                ));
            }
            HandlerAction::RequirePermission(perm) if has_player => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ let p = {perm:?}; if (cb.has_permission)(uuid_ptr, p.as_ptr(), p.len()) == 0 {{ let deny = \"No permission\"; (cb.send_message)(uuid_ptr, deny.as_ptr(), deny.len()); return Default::default(); }} }}\n"
                ));
            }
            HandlerAction::KickPlayer(reason) if has_player => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ let r = {reason:?}; (cb.kick_player)(uuid_ptr, r.as_ptr(), r.len()); }}\n"
                ));
            }
            HandlerAction::PerformCommand(cmd) if has_player => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ let c = {cmd:?}; (cb.perform_command)(uuid_ptr, c.as_ptr(), c.len()); }}\n"
                ));
            }
            HandlerAction::SetHealth(hp) if has_player => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ (cb.set_health)(uuid_ptr, {hp}.0); }}\n"
                ));
            }
            HandlerAction::SetFood(food) if has_player => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ (cb.set_food)(uuid_ptr, {food}); }}\n"
                ));
            }
            HandlerAction::SetWorldTime(ticks) => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ (cb.set_world_time)({ticks}); }}\n"
                ));
            }
            HandlerAction::GiveItem { item, amount } if has_player => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ let it = {item:?}; (cb.give_item)(uuid_ptr, it.as_ptr(), it.len(), {amount}); }}\n"
                ));
            }
            HandlerAction::Log { level, message } => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ let m = {message:?}; (cb.log)({level}, m.as_ptr(), m.len()); }}\n"
                ));
            }
            HandlerAction::Teleport {
                world,
                x,
                y,
                z,
                yaw,
                pitch,
            } if has_player => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ let w = {world:?}; (cb.teleport)(uuid_ptr, w.as_ptr(), w.len(), {x:?}, {y:?}, {z:?}, {yaw:?}, {pitch:?}); }}\n"
                ));
            }
            HandlerAction::SetBlock {
                world,
                x,
                y,
                z,
                state_id,
            } => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ let w = {world:?}; let _ = (cb.set_block)(w.as_ptr(), w.len(), {x}, {y}, {z}, {state_id}); }}\n"
                ));
            }
            HandlerAction::SetJoinQuitMessage(msg) => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ let m = {msg:?}; (cb.broadcast)(m.as_ptr(), m.len()); }}\n"
                ));
            }
            HandlerAction::RequireOp if has_player => {
                out.push_str(
                    "        if let Some(cb) = HOST_CB.get() { if (cb.is_op)(uuid_ptr) == 0 { let deny = \"Operator required\"; (cb.send_message)(uuid_ptr, deny.as_ptr(), deny.len()); return Default::default(); } }\n",
                );
            }
            HandlerAction::SetLevel(lvl) if has_player => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ (cb.set_level)(uuid_ptr, {lvl}); }}\n"
                ));
            }
            HandlerAction::AddPotionEffect {
                effect,
                duration_ticks,
                amplifier,
            } if has_player => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ let ef = {effect:?}; (cb.add_potion_effect)(uuid_ptr, ef.as_ptr(), ef.len(), {duration_ticks}, {amplifier}); }}\n"
                ));
            }
            HandlerAction::SpawnParticle { particle, count } if has_player => {
                out.push_str(&format!(
                    "        if let Some(cb) = HOST_CB.get() {{ let p = {particle:?}; (cb.spawn_particle)(uuid_ptr, p.as_ptr(), p.len(), 0.0, 0.0, 0.0, {count}); }}\n"
                ));
            }
            _ => {}
        }
    }
    out
}

/// Generates a zero-dependency standalone Rust C-ABI v1 + v2 source file ready for direct
/// compilation via `rustc --crate-type cdylib --edition 2024`.
pub fn generate_standalone_cdylib_rs(plan: &AutoConvertPlan) -> String {
    let mut actions_by_event =
        std::collections::BTreeMap::<NativeEventKind, Vec<HandlerAction>>::new();
    let mut default_cmd_actions = Vec::<HandlerAction>::new();
    let mut per_cmd_actions = std::collections::BTreeMap::<String, Vec<HandlerAction>>::new();
    for h in &plan.handlers {
        if let Some(ev) = h.event {
            actions_by_event
                .entry(ev)
                .or_default()
                .extend(h.actions.clone());
        }
        if h.is_command {
            if let Some(cmd) = &h.command_name {
                per_cmd_actions
                    .entry(cmd.to_ascii_lowercase())
                    .or_default()
                    .extend(h.actions.clone());
            } else {
                default_cmd_actions.extend(h.actions.clone());
            }
        }
    }

    let mut fns = String::new();
    let enable_slot = if let Some(acts) = actions_by_event.get(&NativeEventKind::PluginEnable) {
        let body = emit_actions_rs(acts, false);
        fns.push_str(&format!("extern \"C\" fn abi_on_enable() {{\n{body}}}\n"));
        "Some(abi_on_enable)"
    } else {
        "None"
    };
    let disable_slot = if let Some(acts) = actions_by_event.get(&NativeEventKind::PluginDisable) {
        let body = emit_actions_rs(acts, false);
        fns.push_str(&format!("extern \"C\" fn abi_on_disable() {{\n{body}}}\n"));
        "Some(abi_on_disable)"
    } else {
        "None"
    };
    let move_slot = if let Some(acts) = actions_by_event.get(&NativeEventKind::PlayerMove) {
        let body = emit_actions_rs(acts, true);
        let ret = if acts.iter().any(|a| matches!(a, HandlerAction::CancelEvent)) {
            "0"
        } else {
            "1"
        };
        fns.push_str(&format!(
            "extern \"C\" fn abi_on_move(uuid_ptr: *const u8, _fx: f64, _fy: f64, _fz: f64, _tx: f64, _ty: f64, _tz: f64) -> u8 {{\n{body}    {ret}\n}}\n"
        ));
        "Some(abi_on_move)"
    } else {
        "None"
    };
    let damage_slot = if let Some(acts) = actions_by_event.get(&NativeEventKind::EntityDamage) {
        let body = emit_actions_rs(acts, true);
        let ret = if acts.iter().any(|a| matches!(a, HandlerAction::CancelEvent)) {
            "0.0".to_owned()
        } else if let Some(dmg) = acts.iter().rev().find_map(|a| match a {
            HandlerAction::SetDamage(d) => Some(*d),
            _ => None,
        }) {
            format!("{dmg:?}")
        } else {
            "damage".to_owned()
        };
        fns.push_str(&format!(
            "extern \"C\" fn abi_on_entity_damage(uuid_ptr: *const u8, damage: f64) -> f64 {{\n{body}    {ret}\n}}\n"
        ));
        "Some(abi_on_entity_damage)"
    } else {
        "None"
    };
    let fire_spread_slot = if let Some(acts) = actions_by_event.get(&NativeEventKind::FireSpread) {
        let body = emit_actions_rs(acts, false);
        let ret = if acts.iter().any(|a| matches!(a, HandlerAction::CancelEvent)) {
            "0"
        } else {
            "1"
        };
        fns.push_str(&format!(
            "extern \"C\" fn abi_on_fire_spread(_x: i32, _y: i32, _z: i32) -> u8 {{\n{body}    {ret}\n}}\n"
        ));
        "Some(abi_on_fire_spread)"
    } else {
        "None"
    };
    let tick_slot = if let Some(acts) = actions_by_event.get(&NativeEventKind::ServerTick) {
        let body = emit_actions_rs(acts, false);
        fns.push_str(&format!("extern \"C\" fn abi_on_tick() {{\n{body}}}\n"));
        "Some(abi_on_tick)"
    } else {
        "None"
    };
    let join_slot = if let Some(acts) = actions_by_event.get(&NativeEventKind::PlayerJoin) {
        let body = emit_actions_rs(acts, true);
        fns.push_str(&format!(
            "extern \"C\" fn abi_on_join(uuid_ptr: *const u8, _n: *const u8, _l: usize) {{\n{body}}}\n"
        ));
        "Some(abi_on_join)"
    } else {
        "None"
    };
    let quit_slot = if let Some(acts) = actions_by_event.get(&NativeEventKind::PlayerQuit) {
        let body = emit_actions_rs(acts, true);
        fns.push_str(&format!(
            "extern \"C\" fn abi_on_quit(uuid_ptr: *const u8, _n: *const u8, _l: usize) {{\n{body}}}\n"
        ));
        "Some(abi_on_quit)"
    } else {
        "None"
    };
    let chat_slot = if let Some(acts) = actions_by_event.get(&NativeEventKind::PlayerChat) {
        let body = emit_actions_rs(acts, true);
        let ret = if acts.iter().any(|a| matches!(a, HandlerAction::CancelEvent)) {
            "0"
        } else {
            "1"
        };
        fns.push_str(&format!(
            "extern \"C\" fn abi_on_chat(uuid_ptr: *const u8, _m: *const u8, _l: usize) -> u8 {{\n{body}    {ret}\n}}\n"
        ));
        "Some(abi_on_chat)"
    } else {
        "None"
    };
    let break_slot = if let Some(acts) = actions_by_event.get(&NativeEventKind::BlockBreak) {
        let body = emit_actions_rs(acts, true);
        let ret = if acts.iter().any(|a| matches!(a, HandlerAction::CancelEvent)) {
            "0"
        } else {
            "1"
        };
        fns.push_str(&format!(
            "extern \"C\" fn abi_on_break(uuid_ptr: *const u8, _x: i32, _y: i32, _z: i32) -> u8 {{\n{body}    {ret}\n}}\n"
        ));
        "Some(abi_on_break)"
    } else {
        "None"
    };
    let place_slot = if let Some(acts) = actions_by_event.get(&NativeEventKind::BlockPlace) {
        let body = emit_actions_rs(acts, true);
        let ret = if acts.iter().any(|a| matches!(a, HandlerAction::CancelEvent)) {
            "0"
        } else {
            "1"
        };
        fns.push_str(&format!(
            "extern \"C\" fn abi_on_place(uuid_ptr: *const u8, _x: i32, _y: i32, _z: i32) -> u8 {{\n{body}    {ret}\n}}\n"
        ));
        "Some(abi_on_place)"
    } else {
        "None"
    };
    let death_slot = if let Some(acts) = actions_by_event.get(&NativeEventKind::PlayerDeath) {
        let body = emit_actions_rs(acts, true);
        let ret = if acts
            .iter()
            .any(|a| matches!(a, HandlerAction::KeepInventory))
        {
            "1"
        } else {
            "0"
        };
        fns.push_str(&format!(
            "extern \"C\" fn abi_on_death(uuid_ptr: *const u8) -> u8 {{\n{body}    {ret}\n}}\n"
        ));
        "Some(abi_on_death)"
    } else {
        "None"
    };
    let respawn_slot = if let Some(acts) = actions_by_event.get(&NativeEventKind::PlayerRespawn) {
        let body = emit_actions_rs(acts, true);
        fns.push_str(&format!(
            "extern \"C\" fn abi_on_respawn(uuid_ptr: *const u8, _x: f64, _y: f64, _z: f64) {{\n{body}}}\n"
        ));
        "Some(abi_on_respawn)"
    } else {
        "None"
    };
    let inv_click_slot = if let Some(acts) = actions_by_event.get(&NativeEventKind::InventoryClick)
    {
        let body = emit_actions_rs(acts, true);
        let ret = if acts.iter().any(|a| matches!(a, HandlerAction::CancelEvent)) {
            "0"
        } else {
            "1"
        };
        fns.push_str(&format!(
            "extern \"C\" fn abi_on_inv_click(uuid_ptr: *const u8, _slot: i32) -> u8 {{\n{body}    {ret}\n}}\n"
        ));
        "Some(abi_on_inv_click)"
    } else {
        "None"
    };
    let interact_slot = if let Some(acts) = actions_by_event.get(&NativeEventKind::PlayerInteract) {
        let body = emit_actions_rs(acts, true);
        let ret = if acts.iter().any(|a| matches!(a, HandlerAction::CancelEvent)) {
            "0"
        } else {
            "1"
        };
        fns.push_str(&format!(
            "extern \"C\" fn abi_on_interact(uuid_ptr: *const u8, _a: u8, _x: i32, _y: i32, _z: i32) -> u8 {{\n{body}    {ret}\n}}\n"
        ));
        "Some(abi_on_interact)"
    } else {
        "None"
    };
    let player_cmd_slot = if let Some(acts) = actions_by_event.get(&NativeEventKind::PlayerCommand)
    {
        let body = emit_actions_rs(acts, true);
        let ret = if acts.iter().any(|a| matches!(a, HandlerAction::CancelEvent)) {
            "0"
        } else {
            "1"
        };
        fns.push_str(&format!(
            "extern \"C\" fn abi_on_player_cmd(uuid_ptr: *const u8, _c: *const u8, _l: usize) -> u8 {{\n{body}    {ret}\n}}\n"
        ));
        "Some(abi_on_player_cmd)"
    } else {
        "None"
    };
    let mob_spawn_slot = if let Some(acts) = actions_by_event.get(&NativeEventKind::MobSpawn) {
        let body = emit_actions_rs(acts, false);
        let ret = if acts.iter().any(|a| matches!(a, HandlerAction::CancelEvent)) {
            "0"
        } else {
            "1"
        };
        fns.push_str(&format!(
            "extern \"C\" fn abi_on_mob_spawn(_x: i32, _y: i32, _z: i32) -> u8 {{\n{body}    {ret}\n}}\n"
        ));
        "Some(abi_on_mob_spawn)"
    } else {
        "None"
    };
    let weather_slot = if let Some(acts) = actions_by_event.get(&NativeEventKind::WeatherChange) {
        let body = emit_actions_rs(acts, false);
        let ret = if acts.iter().any(|a| matches!(a, HandlerAction::CancelEvent)) {
            "0"
        } else {
            "1"
        };
        fns.push_str(&format!(
            "extern \"C\" fn abi_on_weather(_r: u8) -> u8 {{\n{body}    {ret}\n}}\n"
        ));
        "Some(abi_on_weather)"
    } else {
        "None"
    };
    let chunk_load_slot = if let Some(acts) = actions_by_event.get(&NativeEventKind::ChunkLoad) {
        let body = emit_actions_rs(acts, false);
        fns.push_str(&format!(
            "extern \"C\" fn abi_on_chunk_load(_x: i32, _z: i32, _n: u8) {{\n{body}}}\n"
        ));
        "Some(abi_on_chunk_load)"
    } else {
        "None"
    };

    let has_any_cmd = !default_cmd_actions.is_empty() || !per_cmd_actions.is_empty();
    let cmd_slot = if !plan.meta.commands.is_empty() && has_any_cmd {
        let mut arms = String::new();
        let mut fallback_patterns = Vec::new();
        for (name, desc) in &plan.meta.commands {
            let lower = name.to_ascii_lowercase();
            let mut pats = vec![format!("{lower:?}")];
            let mut matched_actions = per_cmd_actions.get(&lower).cloned();
            for alias in &desc.aliases {
                let al = alias.to_ascii_lowercase();
                pats.push(format!("{al:?}"));
                if matched_actions.is_none() {
                    matched_actions = per_cmd_actions.get(&al).cloned();
                }
            }
            if let Some(mut acts) = matched_actions {
                if !default_cmd_actions.is_empty() {
                    let mut combined = default_cmd_actions.clone();
                    combined.append(&mut acts);
                    acts = combined;
                }
                let reply_msg = acts
                    .iter()
                    .find_map(|a| match a {
                        HandlerAction::SendMessage(m) | HandlerAction::Broadcast(m) => {
                            Some(m.as_str())
                        }
                        _ => None,
                    })
                    .unwrap_or("OK");
                let extra_body = emit_actions_rs(&acts, true);
                arms.push_str(&format!(
                    "        {} => {{\n{extra_body}            let reply = {reply_msg:?};\n            let rb = reply.as_bytes();\n            let n = rb.len().min(out_cap);\n            if !out_buf.is_null() && n > 0 {{\n                unsafe {{ std::ptr::copy_nonoverlapping(rb.as_ptr(), out_buf, n); }}\n            }}\n            n as isize\n        }}\n",
                    pats.join(" | ")
                ));
            } else {
                fallback_patterns.extend(pats);
            }
        }
        if !fallback_patterns.is_empty() {
            let fallback_acts: Vec<HandlerAction> = if !default_cmd_actions.is_empty() {
                default_cmd_actions.clone()
            } else {
                per_cmd_actions
                    .values()
                    .flat_map(|v| v.iter().cloned())
                    .collect()
            };
            let reply_msg = fallback_acts
                .iter()
                .find_map(|a| match a {
                    HandlerAction::SendMessage(m) | HandlerAction::Broadcast(m) => Some(m.as_str()),
                    _ => None,
                })
                .unwrap_or("OK");
            let extra_body = emit_actions_rs(&fallback_acts, true);
            arms.push_str(&format!(
                "        {} => {{\n{extra_body}            let reply = {reply_msg:?};\n            let rb = reply.as_bytes();\n            let n = rb.len().min(out_cap);\n            if !out_buf.is_null() && n > 0 {{\n                unsafe {{ std::ptr::copy_nonoverlapping(rb.as_ptr(), out_buf, n); }}\n            }}\n            n as isize\n        }}\n",
                fallback_patterns.join(" | ")
            ));
        }
        fns.push_str(&format!(
            r#"extern "C" fn abi_on_command(uuid_ptr: *const u8, line_ptr: *const u8, line_len: usize, out_buf: *mut u8, out_cap: usize) -> isize {{
    if line_ptr.is_null() {{ return -1; }}
    let bytes = unsafe {{ std::slice::from_raw_parts(line_ptr, line_len) }};
    let Ok(line) = std::str::from_utf8(bytes) else {{ return -1; }};
    let cmd = line.trim().trim_start_matches('/').split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    match cmd.as_str() {{
{arms}        _ => -1,
    }}
}}
"#
        ));
        "Some(abi_on_command)"
    } else {
        "None"
    };

    let name_lit = plan.meta.name.as_str();
    let version_lit = plan.meta.version.as_str();
    format!(
        r#"//! Auto-transpiled zero-JNI Ferrite C-ABI v2 native plugin from `{name_lit}` v{version_lit}.

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FerriteHostCallbacks {{
    pub log: extern "C" fn(u8, *const u8, usize),
    pub send_message: extern "C" fn(*const u8, *const u8, usize),
    pub broadcast: extern "C" fn(*const u8, usize),
    pub send_action_bar: extern "C" fn(*const u8, *const u8, usize),
    pub teleport: extern "C" fn(*const u8, *const u8, usize, f64, f64, f64, f32, f32),
    pub get_block: extern "C" fn(*const u8, usize, i32, i32, i32) -> i32,
    pub set_block: extern "C" fn(*const u8, usize, i32, i32, i32, u32) -> u8,
    pub send_title: extern "C" fn(*const u8, *const u8, usize, *const u8, usize, i32, i32, i32),
    pub play_sound: extern "C" fn(*const u8, *const u8, usize, f64, f64, f64, f32, f32),
    pub kick_player: extern "C" fn(*const u8, *const u8, usize),
    pub set_gamemode: extern "C" fn(*const u8, u8),
    pub perform_command: extern "C" fn(*const u8, *const u8, usize),
    pub has_permission: extern "C" fn(*const u8, *const u8, usize) -> u8,
    pub set_health: extern "C" fn(*const u8, f64),
    pub set_food: extern "C" fn(*const u8, u8),
    pub set_world_time: extern "C" fn(i64),
    pub give_item: extern "C" fn(*const u8, *const u8, usize, u8),
    pub set_level: extern "C" fn(*const u8, i32),
    pub add_potion_effect: extern "C" fn(*const u8, *const u8, usize, i32, u8),
    pub spawn_particle: extern "C" fn(*const u8, *const u8, usize, f64, f64, f64, i32),
    pub is_op: extern "C" fn(*const u8) -> u8,
}}
unsafe impl Send for FerriteHostCallbacks {{}}
unsafe impl Sync for FerriteHostCallbacks {{}}

#[repr(C)]
pub struct FerritePluginVTable {{
    pub abi_version: u32,
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub version_ptr: *const u8,
    pub version_len: usize,
    pub on_enable: Option<extern "C" fn()>,
    pub on_disable: Option<extern "C" fn()>,
    pub on_player_join: Option<extern "C" fn(*const u8, *const u8, usize)>,
    pub on_player_quit: Option<extern "C" fn(*const u8, *const u8, usize)>,
    pub on_chat: Option<extern "C" fn(*const u8, *const u8, usize) -> u8>,
    pub on_block_break: Option<extern "C" fn(*const u8, i32, i32, i32) -> u8>,
    pub on_block_place: Option<extern "C" fn(*const u8, i32, i32, i32) -> u8>,
    pub on_command: Option<extern "C" fn(*const u8, *const u8, usize, *mut u8, usize) -> isize>,
}}
unsafe impl Sync for FerritePluginVTable {{}}

#[repr(C)]
pub struct FerritePluginVTableV2 {{
    pub abi_version: u32,
    pub on_host_ready: Option<extern "C" fn(*const FerriteHostCallbacks)>,
    pub on_player_move: Option<extern "C" fn(*const u8, f64, f64, f64, f64, f64, f64) -> u8>,
    pub on_player_interact: Option<extern "C" fn(*const u8, u8, i32, i32, i32) -> u8>,
    pub on_entity_damage: Option<extern "C" fn(*const u8, f64) -> f64>,
    pub on_tick: Option<extern "C" fn()>,
    pub on_player_death: Option<extern "C" fn(*const u8) -> u8>,
    pub on_player_respawn: Option<extern "C" fn(*const u8, f64, f64, f64)>,
    pub on_inventory_click: Option<extern "C" fn(*const u8, i32) -> u8>,
    pub on_player_command: Option<extern "C" fn(*const u8, *const u8, usize) -> u8>,
    pub on_packet_inbound: Option<extern "C" fn(*const u8, i32, *const u8, usize) -> u8>,
    pub on_packet_outbound: Option<extern "C" fn(*const u8, i32, *const u8, usize) -> u8>,
    pub on_mob_spawn: Option<extern "C" fn(i32, i32, i32) -> u8>,
    pub on_fire_spread: Option<extern "C" fn(i32, i32, i32) -> u8>,
    pub on_weather_change: Option<extern "C" fn(u8) -> u8>,
    pub on_chunk_load: Option<extern "C" fn(i32, i32, u8)>,
}}
unsafe impl Sync for FerritePluginVTableV2 {{}}

static HOST_CB: std::sync::OnceLock<FerriteHostCallbacks> = std::sync::OnceLock::new();
extern "C" fn abi_on_host_ready(cb: *const FerriteHostCallbacks) {{
    if !cb.is_null() {{ let _ = HOST_CB.set(unsafe {{ *cb }}); }}
}}

{fns}
static NAME: &str = {name_lit:?};
static VERSION: &str = {version_lit:?};

static VTABLE: FerritePluginVTable = FerritePluginVTable {{
    abi_version: 1,
    name_ptr: NAME.as_ptr(),
    name_len: NAME.len(),
    version_ptr: VERSION.as_ptr(),
    version_len: VERSION.len(),
    on_enable: {enable_slot},
    on_disable: {disable_slot},
    on_player_join: {join_slot},
    on_player_quit: {quit_slot},
    on_chat: {chat_slot},
    on_block_break: {break_slot},
    on_block_place: {place_slot},
    on_command: {cmd_slot},
}};

static VTABLE_V2: FerritePluginVTableV2 = FerritePluginVTableV2 {{
    abi_version: 2,
    on_host_ready: Some(abi_on_host_ready),
    on_player_move: {move_slot},
    on_player_interact: {interact_slot},
    on_entity_damage: {damage_slot},
    on_tick: {tick_slot},
    on_player_death: {death_slot},
    on_player_respawn: {respawn_slot},
    on_inventory_click: {inv_click_slot},
    on_player_command: {player_cmd_slot},
    on_packet_inbound: None,
    on_packet_outbound: None,
    on_mob_spawn: {mob_spawn_slot},
    on_fire_spread: {fire_spread_slot},
    on_weather_change: {weather_slot},
    on_chunk_load: {chunk_load_slot},
}};

#[unsafe(no_mangle)]
pub extern "C" fn ferrite_plugin_entry() -> *const FerritePluginVTable {{ &VTABLE }}

#[unsafe(no_mangle)]
pub extern "C" fn ferrite_plugin_entry_v2() -> *const FerritePluginVTableV2 {{ &VTABLE_V2 }}
"#
    )
}

fn native_lib_extension() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "dll"
    }
    #[cfg(target_os = "macos")]
    {
        "dylib"
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        "so"
    }
}

/// Automatically transpiles and compiles `jar_path` into a drop-in C-ABI v2 `.so`/`.dll`/`.dylib`
/// inside `out_native_dir` when eligible, or returns [`AutoBuildOutcome::FallbackToJvm`].
pub fn auto_build_native_plugin(
    jar_path: &Path,
    out_native_dir: &Path,
) -> Result<AutoBuildOutcome, ConvertError> {
    let plan = analyze_jar_for_auto_convert(jar_path)?;
    if !plan.auto_convertible {
        return Ok(AutoBuildOutcome::FallbackToJvm(
            plan.fallback_reason
                .unwrap_or_else(|| "not eligible for auto-conversion".to_owned()),
        ));
    }
    std::fs::create_dir_all(out_native_dir)?;
    let slug: String = plan
        .meta
        .name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let rs_path = std::env::temp_dir().join(format!(
        "ferrite-autoconv-{}-{}.rs",
        slug,
        std::process::id()
    ));
    let out_lib = out_native_dir.join(format!("lib{slug}.{}", native_lib_extension()));
    // A library newer than its jar is already the conversion of this jar: skip the compiler,
    // which otherwise runs on every server start.
    if native_is_fresh(jar_path, &out_lib) {
        return Ok(AutoBuildOutcome::Built(out_lib));
    }
    let source = generate_standalone_cdylib_rs(&plan);
    std::fs::write(&rs_path, source)?;

    let status = Command::new("rustc")
        .args(["--crate-type", "cdylib", "--edition", "2024", "-O", "-o"])
        .arg(&out_lib)
        .arg(&rs_path)
        .output();
    let _ = std::fs::remove_file(&rs_path);

    match status {
        Ok(output) if output.status.success() => Ok(AutoBuildOutcome::Built(out_lib)),
        Ok(output) => Ok(AutoBuildOutcome::FallbackToJvm(format!(
            "rustc failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ))),
        Err(err) => Ok(AutoBuildOutcome::FallbackToJvm(format!(
            "rustc unavailable ({err}); install the Rust toolchain (rustup) so convertible \
             plugins can be compiled, or enable the embedded JVM host"
        ))),
    }
}

/// Whether `lib` exists and was written after `jar` was last modified.
fn native_is_fresh(jar: &Path, lib: &Path) -> bool {
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    matches!((modified(jar), modified(lib)), (Some(j), Some(l)) if l >= j)
}

/// Summary row for one `.jar` processed by [`scan_and_convert_dir`].
#[derive(Debug, Clone)]
pub struct BatchConvertEntry {
    pub jar_path: PathBuf,
    pub plugin_name: String,
    pub verdict: CompatVerdict,
    pub class_files: usize,
    pub handlers_extracted: usize,
    pub outcome: AutoBuildOutcome,
}

/// Scans `plugins_dir` for `*.jar` archives, analyzes each one, and auto-builds every eligible
/// plugin into `out_native_dir`.
pub fn scan_and_convert_dir(
    plugins_dir: &Path,
    out_native_dir: &Path,
) -> Result<Vec<BatchConvertEntry>, ConvertError> {
    let mut jars = Vec::new();
    for entry in std::fs::read_dir(plugins_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("jar"))
        {
            jars.push(path);
        }
    }
    jars.sort();

    let mut results = Vec::with_capacity(jars.len());
    for jar_path in jars {
        let plan = match analyze_jar_for_auto_convert(&jar_path) {
            Ok(plan) => plan,
            Err(err) => {
                results.push(BatchConvertEntry {
                    plugin_name: jar_path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("unknown")
                        .to_owned(),
                    jar_path,
                    verdict: CompatVerdict::NeedsVerification,
                    class_files: 0,
                    handlers_extracted: 0,
                    outcome: AutoBuildOutcome::FallbackToJvm(err.to_string()),
                });
                continue;
            }
        };
        let outcome = auto_build_native_plugin(&jar_path, out_native_dir)?;
        results.push(BatchConvertEntry {
            jar_path,
            plugin_name: plan.meta.name,
            verdict: plan.report.verdict,
            class_files: plan.report.class_files_scanned,
            handlers_extracted: plan.handlers.len(),
            outcome,
        });
    }
    Ok(results)
}

#[cfg(test)]
mod freshness_tests {
    use super::native_is_fresh;
    use std::time::{Duration, SystemTime};

    #[test]
    fn a_library_older_than_its_jar_is_rebuilt() {
        let dir = std::env::temp_dir().join(format!("ferrite-fresh-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (jar, lib) = (dir.join("a.jar"), dir.join("liba.so"));
        std::fs::write(&jar, b"j").unwrap();
        assert!(!native_is_fresh(&jar, &lib), "missing library is not fresh");
        std::fs::write(&lib, b"l").unwrap();
        let now = SystemTime::now();
        let set = |p: &std::path::Path, t: SystemTime| {
            std::fs::File::options()
                .write(true)
                .open(p)
                .unwrap()
                .set_modified(t)
                .unwrap();
        };
        set(&jar, now);
        set(&lib, now - Duration::from_secs(60));
        assert!(!native_is_fresh(&jar, &lib));
        set(&lib, now + Duration::from_secs(60));
        assert!(native_is_fresh(&jar, &lib));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
