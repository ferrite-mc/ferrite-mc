//! In-process interpreter for converted plugin handlers.
//!
//! `ferrite-plugin-convert` turns a jar's event listeners into lists of simple actions and, when
//! a Rust compiler is available, compiles them into a C-ABI v2 library. This module runs the
//! same action lists directly, so a server without `rustc` still gets the converted plugin. The
//! semantics deliberately mirror the generated code: the same host callbacks, the same
//! allow/cancel return values, and the same early return when a permission check fails.
//!
//! The C-ABI function pointers carry no user data, so each interpreted plugin owns one of
//! [`SLOT_COUNT`] statically instantiated function sets (the slot is a const generic). A slot is
//! released when its plugin is disabled.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use crate::{
    DynamicLoadError, DynamicPluginManager, FERRITE_NATIVE_ABI_V2_VERSION,
    FERRITE_NATIVE_ABI_VERSION, FerritePluginVTable, FerritePluginVTableV2, HOST_CALLBACKS,
    LoadedDynamicPlugin,
};

/// How many interpreted plugins may be loaded at once.
pub const SLOT_COUNT: usize = 16;

/// One step of a handler body.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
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

/// The events a handler can listen to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Event {
    Enable,
    Disable,
    Join,
    Quit,
    Chat,
    BlockBreak,
    BlockPlace,
    Move,
    Interact,
    EntityDamage,
    Death,
    Respawn,
    InventoryClick,
    PlayerCommand,
    MobSpawn,
    FireSpread,
    Weather,
    ChunkLoad,
    Tick,
}

/// A plugin command: lower-case names (command plus aliases) and what running it does.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandHandler {
    pub names: Vec<String>,
    pub actions: Vec<Act>,
    /// Text written back to the sender.
    pub reply: String,
}

/// A converted plugin ready to be interpreted.
#[derive(Debug, Clone, Default)]
pub struct InterpretedPlugin {
    pub name: String,
    pub version: String,
    /// Handlers per event; several handlers of one event are concatenated.
    pub events: Vec<(Event, Vec<Act>)>,
    pub commands: Vec<CommandHandler>,
}

struct Program {
    acts: Vec<Act>,
    /// A `CancelEvent` anywhere in the body denies the event (as in the generated code).
    cancels: bool,
    keeps_inventory: bool,
    damage: Option<f64>,
}

struct Compiled {
    events: HashMap<Event, Program>,
    commands: Vec<CommandHandler>,
}

static TABLE: [RwLock<Option<Arc<Compiled>>>; SLOT_COUNT] =
    [const { RwLock::new(None) }; SLOT_COUNT];

fn compile(plugin: &InterpretedPlugin) -> Compiled {
    let mut events: HashMap<Event, Program> = HashMap::new();
    for (event, acts) in &plugin.events {
        let program = events.entry(*event).or_insert_with(|| Program {
            acts: Vec::new(),
            cancels: false,
            keeps_inventory: false,
            damage: None,
        });
        program.acts.extend(acts.iter().cloned());
    }
    for program in events.values_mut() {
        program.cancels = program.acts.contains(&Act::CancelEvent);
        program.keeps_inventory = program.acts.contains(&Act::KeepInventory);
        program.damage = program.acts.iter().rev().find_map(|a| match a {
            Act::SetDamage(d) => Some(*d),
            _ => None,
        });
    }
    Compiled {
        events,
        commands: plugin.commands.clone(),
    }
}

/// Whether running the actions finished, or a permission check ended the handler early.
#[derive(PartialEq)]
enum Flow {
    Done,
    Denied,
}

/// Runs `acts`. `player` is the 16 UUID bytes the host passed, or null when the event has no
/// player; player-only actions are skipped in that case, like the generated code does.
fn run(acts: &[Act], player: *const u8, has_player: bool) -> Flow {
    let cb = &HOST_CALLBACKS;
    for act in acts {
        match act {
            Act::SendMessage(m) if has_player => (cb.send_message)(player, m.as_ptr(), m.len()),
            Act::SendMessage(m) | Act::Broadcast(m) | Act::SetJoinQuitMessage(m) => {
                (cb.broadcast)(m.as_ptr(), m.len());
            }
            Act::SendActionBar(m) if has_player => {
                (cb.send_action_bar)(player, m.as_ptr(), m.len());
            }
            Act::SendTitle { title, subtitle } if has_player => (cb.send_title)(
                player,
                title.as_ptr(),
                title.len(),
                subtitle.as_ptr(),
                subtitle.len(),
                10,
                70,
                20,
            ),
            Act::PlaySound(s) if has_player => {
                (cb.play_sound)(player, s.as_ptr(), s.len(), 0.0, 0.0, 0.0, 1.0, 1.0);
            }
            Act::SetGameMode(mode) if has_player => (cb.set_gamemode)(player, *mode),
            Act::RequirePermission(node) if has_player => {
                if (cb.has_permission)(player, node.as_ptr(), node.len()) == 0 {
                    let deny = "No permission";
                    (cb.send_message)(player, deny.as_ptr(), deny.len());
                    return Flow::Denied;
                }
            }
            Act::RequireOp if has_player => {
                if (cb.is_op)(player) == 0 {
                    let deny = "Operator required";
                    (cb.send_message)(player, deny.as_ptr(), deny.len());
                    return Flow::Denied;
                }
            }
            Act::KickPlayer(r) if has_player => (cb.kick_player)(player, r.as_ptr(), r.len()),
            Act::PerformCommand(c) if has_player => {
                (cb.perform_command)(player, c.as_ptr(), c.len());
            }
            Act::SetHealth(hp) if has_player => (cb.set_health)(player, f64::from(*hp)),
            Act::SetFood(food) if has_player => (cb.set_food)(player, *food),
            Act::SetWorldTime(ticks) => (cb.set_world_time)(*ticks),
            Act::GiveItem { item, amount } if has_player => {
                (cb.give_item)(player, item.as_ptr(), item.len(), *amount);
            }
            Act::Log { level, message } => (cb.log)(*level, message.as_ptr(), message.len()),
            Act::Teleport {
                world,
                x,
                y,
                z,
                yaw,
                pitch,
            } if has_player => {
                (cb.teleport)(
                    player,
                    world.as_ptr(),
                    world.len(),
                    *x,
                    *y,
                    *z,
                    *yaw,
                    *pitch,
                );
            }
            Act::SetBlock {
                world,
                x,
                y,
                z,
                state_id,
            } => {
                let _ = (cb.set_block)(world.as_ptr(), world.len(), *x, *y, *z, *state_id);
            }
            Act::SetLevel(level) if has_player => (cb.set_level)(player, *level),
            Act::AddPotionEffect {
                effect,
                duration_ticks,
                amplifier,
            } if has_player => {
                (cb.add_potion_effect)(
                    player,
                    effect.as_ptr(),
                    effect.len(),
                    *duration_ticks,
                    *amplifier,
                );
            }
            Act::SpawnParticle { particle, count } if has_player => {
                (cb.spawn_particle)(
                    player,
                    particle.as_ptr(),
                    particle.len(),
                    0.0,
                    0.0,
                    0.0,
                    *count,
                );
            }
            _ => {}
        }
    }
    Flow::Done
}

fn compiled(slot: usize) -> Option<Arc<Compiled>> {
    TABLE[slot]
        .read()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}

/// Runs an event body and returns whether the event is allowed (`true`) or cancelled.
fn allow<const S: usize>(event: Event, player: *const u8, has_player: bool) -> bool {
    let Some(plugin) = compiled(S) else {
        return true;
    };
    let Some(program) = plugin.events.get(&event) else {
        return true;
    };
    run(&program.acts, player, has_player) == Flow::Done && !program.cancels
}

fn fire<const S: usize>(event: Event, player: *const u8, has_player: bool) {
    if let Some(plugin) = compiled(S)
        && let Some(program) = plugin.events.get(&event)
    {
        let _ = run(&program.acts, player, has_player);
    }
}

extern "C" fn on_enable<const S: usize>() {
    fire::<S>(Event::Enable, std::ptr::null(), false);
}

extern "C" fn on_disable<const S: usize>() {
    fire::<S>(Event::Disable, std::ptr::null(), false);
    *TABLE[S].write().unwrap_or_else(|p| p.into_inner()) = None;
}

extern "C" fn on_join<const S: usize>(player: *const u8, _name: *const u8, _len: usize) {
    fire::<S>(Event::Join, player, true);
}

extern "C" fn on_quit<const S: usize>(player: *const u8, _name: *const u8, _len: usize) {
    fire::<S>(Event::Quit, player, true);
}

extern "C" fn on_chat<const S: usize>(player: *const u8, _msg: *const u8, _len: usize) -> u8 {
    u8::from(allow::<S>(Event::Chat, player, true))
}

extern "C" fn on_break<const S: usize>(player: *const u8, _x: i32, _y: i32, _z: i32) -> u8 {
    u8::from(allow::<S>(Event::BlockBreak, player, true))
}

extern "C" fn on_place<const S: usize>(player: *const u8, _x: i32, _y: i32, _z: i32) -> u8 {
    u8::from(allow::<S>(Event::BlockPlace, player, true))
}

extern "C" fn on_move<const S: usize>(
    player: *const u8,
    _fx: f64,
    _fy: f64,
    _fz: f64,
    _tx: f64,
    _ty: f64,
    _tz: f64,
) -> u8 {
    u8::from(allow::<S>(Event::Move, player, true))
}

extern "C" fn on_interact<const S: usize>(
    player: *const u8,
    _action: u8,
    _x: i32,
    _y: i32,
    _z: i32,
) -> u8 {
    u8::from(allow::<S>(Event::Interact, player, true))
}

extern "C" fn on_damage<const S: usize>(player: *const u8, damage: f64) -> f64 {
    let Some(plugin) = compiled(S) else {
        return damage;
    };
    let Some(program) = plugin.events.get(&Event::EntityDamage) else {
        return damage;
    };
    if run(&program.acts, player, true) == Flow::Denied || program.cancels {
        0.0
    } else {
        program.damage.unwrap_or(damage)
    }
}

extern "C" fn on_tick<const S: usize>() {
    fire::<S>(Event::Tick, std::ptr::null(), false);
}

extern "C" fn on_death<const S: usize>(player: *const u8) -> u8 {
    let Some(plugin) = compiled(S) else {
        return 0;
    };
    let Some(program) = plugin.events.get(&Event::Death) else {
        return 0;
    };
    u8::from(run(&program.acts, player, true) == Flow::Done && program.keeps_inventory)
}

extern "C" fn on_respawn<const S: usize>(player: *const u8, _x: f64, _y: f64, _z: f64) {
    fire::<S>(Event::Respawn, player, true);
}

extern "C" fn on_inventory_click<const S: usize>(player: *const u8, _slot: i32) -> u8 {
    u8::from(allow::<S>(Event::InventoryClick, player, true))
}

extern "C" fn on_player_command<const S: usize>(
    player: *const u8,
    _cmd: *const u8,
    _len: usize,
) -> u8 {
    u8::from(allow::<S>(Event::PlayerCommand, player, true))
}

extern "C" fn on_mob_spawn<const S: usize>(_x: i32, _y: i32, _z: i32) -> u8 {
    u8::from(allow::<S>(Event::MobSpawn, std::ptr::null(), false))
}

extern "C" fn on_fire_spread<const S: usize>(_x: i32, _y: i32, _z: i32) -> u8 {
    u8::from(allow::<S>(Event::FireSpread, std::ptr::null(), false))
}

extern "C" fn on_weather<const S: usize>(_rain: u8) -> u8 {
    u8::from(allow::<S>(Event::Weather, std::ptr::null(), false))
}

extern "C" fn on_chunk_load<const S: usize>(_x: i32, _z: i32, _new: u8) {
    fire::<S>(Event::ChunkLoad, std::ptr::null(), false);
}

extern "C" fn on_command<const S: usize>(
    player: *const u8,
    line_ptr: *const u8,
    line_len: usize,
    out_buf: *mut u8,
    out_cap: usize,
) -> isize {
    if line_ptr.is_null() {
        return -1;
    }
    // SAFETY: the host passes a valid byte range for the duration of the call.
    let bytes = unsafe { std::slice::from_raw_parts(line_ptr, line_len) };
    let Ok(line) = std::str::from_utf8(bytes) else {
        return -1;
    };
    let name = line
        .trim()
        .trim_start_matches('/')
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let Some(plugin) = compiled(S) else {
        return -1;
    };
    let Some(command) = plugin.commands.iter().find(|c| c.names.contains(&name)) else {
        return -1;
    };
    if run(&command.actions, player, true) == Flow::Denied {
        return 0;
    }
    let reply = command.reply.as_bytes();
    let n = reply.len().min(out_cap);
    if !out_buf.is_null() && n > 0 {
        // SAFETY: `out_buf` has room for `out_cap` bytes and `n <= out_cap`.
        unsafe { std::ptr::copy_nonoverlapping(reply.as_ptr(), out_buf, n) };
    }
    n as isize
}

fn tables<const S: usize>(
    plugin: &Compiled,
    name: &'static str,
    version: &'static str,
) -> (FerritePluginVTable, FerritePluginVTableV2) {
    let has = |event: Event| plugin.events.contains_key(&event);
    let v1 = FerritePluginVTable {
        abi_version: FERRITE_NATIVE_ABI_VERSION,
        name_ptr: name.as_ptr(),
        name_len: name.len(),
        version_ptr: version.as_ptr(),
        version_len: version.len(),
        on_enable: has(Event::Enable).then_some(on_enable::<S> as extern "C" fn()),
        // Always installed: it releases the slot.
        on_disable: Some(on_disable::<S> as extern "C" fn()),
        on_player_join: has(Event::Join).then_some(on_join::<S> as _),
        on_player_quit: has(Event::Quit).then_some(on_quit::<S> as _),
        on_chat: has(Event::Chat).then_some(on_chat::<S> as _),
        on_block_break: has(Event::BlockBreak).then_some(on_break::<S> as _),
        on_block_place: has(Event::BlockPlace).then_some(on_place::<S> as _),
        on_command: (!plugin.commands.is_empty()).then_some(on_command::<S> as _),
    };
    let v2 = FerritePluginVTableV2 {
        abi_version: FERRITE_NATIVE_ABI_V2_VERSION,
        on_host_ready: None,
        on_player_move: has(Event::Move).then_some(on_move::<S> as _),
        on_player_interact: has(Event::Interact).then_some(on_interact::<S> as _),
        on_entity_damage: has(Event::EntityDamage).then_some(on_damage::<S> as _),
        on_tick: has(Event::Tick).then_some(on_tick::<S> as _),
        on_player_death: has(Event::Death).then_some(on_death::<S> as _),
        on_player_respawn: has(Event::Respawn).then_some(on_respawn::<S> as _),
        on_inventory_click: has(Event::InventoryClick).then_some(on_inventory_click::<S> as _),
        on_player_command: has(Event::PlayerCommand).then_some(on_player_command::<S> as _),
        on_packet_inbound: None,
        on_packet_outbound: None,
        on_mob_spawn: has(Event::MobSpawn).then_some(on_mob_spawn::<S> as _),
        on_fire_spread: has(Event::FireSpread).then_some(on_fire_spread::<S> as _),
        on_weather_change: has(Event::Weather).then_some(on_weather::<S> as _),
        on_chunk_load: has(Event::ChunkLoad).then_some(on_chunk_load::<S> as _),
    };
    (v1, v2)
}

macro_rules! tables_for_slot {
    ($slot:expr, $plugin:expr, $name:expr, $version:expr; $($n:literal)*) => {
        match $slot {
            $($n => tables::<$n>($plugin, $name, $version),)*
            _ => unreachable!("slot index is below SLOT_COUNT"),
        }
    };
}

/// Why an interpreted plugin could not be registered.
#[derive(Debug, thiserror::Error)]
pub enum InterpretError {
    #[error("all {SLOT_COUNT} interpreter slots are in use")]
    NoFreeSlot,
    #[error(transparent)]
    Load(#[from] DynamicLoadError),
}

impl DynamicPluginManager {
    /// Registers a converted plugin that runs in the interpreter instead of a compiled library.
    /// An already loaded plugin with the same name is replaced.
    pub fn register_interpreted(
        &self,
        plugin: &InterpretedPlugin,
    ) -> Result<LoadedDynamicPlugin, InterpretError> {
        self.unload_by_name(&plugin.name);
        let slot = TABLE
            .iter()
            .position(|s| s.read().unwrap_or_else(|p| p.into_inner()).is_none())
            .ok_or(InterpretError::NoFreeSlot)?;
        let program = Arc::new(compile(plugin));
        *TABLE[slot].write().unwrap_or_else(|p| p.into_inner()) = Some(Arc::clone(&program));
        // The vtable keeps raw pointers to these, so they live for the rest of the process.
        let name: &'static str = Box::leak(plugin.name.clone().into_boxed_str());
        let version: &'static str = Box::leak(plugin.version.clone().into_boxed_str());
        let (v1, v2) = tables_for_slot!(
            slot, &program, name, version;
            0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15
        );
        match self.register_static_vtable_with_v2(v1, Some(v2)) {
            Ok(meta) => Ok(meta),
            Err(error) => {
                *TABLE[slot].write().unwrap_or_else(|p| p.into_inner()) = None;
                Err(error.into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DynamicHostBridge, install_host_bridge};
    use std::sync::Mutex;
    use uuid::Uuid;

    #[derive(Default)]
    struct Recorder {
        log: Mutex<Vec<String>>,
        permitted: bool,
    }

    impl DynamicHostBridge for Recorder {
        fn send_message(&self, player: Uuid, message: &str) {
            self.log
                .lock()
                .unwrap()
                .push(format!("msg {player} {message}"));
        }
        fn broadcast(&self, message: &str) {
            self.log.lock().unwrap().push(format!("all {message}"));
        }
        fn send_action_bar(&self, _: Uuid, _: &str) {}
        fn teleport(&self, _: Uuid, _: &str, _: f64, _: f64, _: f64, _: f32, _: f32) {}
        fn get_block(&self, _: &str, _: i32, _: i32, _: i32) -> Option<u32> {
            None
        }
        fn set_block(&self, _: &str, _: i32, _: i32, _: i32, _: u32) -> bool {
            true
        }
        fn has_permission(&self, _: Uuid, _: &str) -> bool {
            self.permitted
        }
        fn set_health(&self, player: Uuid, health: f64) {
            self.log
                .lock()
                .unwrap()
                .push(format!("hp {player} {health}"));
        }
    }

    // The bridge and the slot table are process-wide, so the cases share one test.
    #[test]
    fn interpreted_handlers_behave_like_the_generated_library() {
        let _bridge = crate::tests::BRIDGE_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let bridge = Arc::new(Recorder {
            permitted: false,
            ..Default::default()
        });
        install_host_bridge(Arc::clone(&bridge) as Arc<dyn DynamicHostBridge>);
        let manager = DynamicPluginManager::new();
        let player = Uuid::from_u128(7);
        let plugin = InterpretedPlugin {
            name: "interp-test".into(),
            version: "1.0".into(),
            events: vec![
                (Event::Join, vec![Act::SendMessage("welcome".into())]),
                (Event::Chat, vec![Act::CancelEvent]),
                (
                    Event::BlockBreak,
                    vec![Act::RequirePermission("x.break".into())],
                ),
                (Event::EntityDamage, vec![Act::SetDamage(2.5)]),
                (Event::Death, vec![Act::KeepInventory]),
                (Event::Enable, vec![Act::Broadcast("enabled".into())]),
            ],
            commands: vec![CommandHandler {
                names: vec!["heal".into(), "h".into()],
                actions: vec![Act::SetHealth(20)],
                reply: "healed".into(),
            }],
        };
        manager.register_interpreted(&plugin).unwrap();
        assert_eq!(bridge.log.lock().unwrap()[0], "all enabled");

        manager.dispatch_player_join(player, "Steve");
        assert_eq!(
            bridge.log.lock().unwrap().last().unwrap(),
            &format!("msg {player} welcome")
        );
        // A cancelling chat handler denies the event.
        assert!(!manager.dispatch_chat(player, "hi"));
        // The permission check fails: the player is told and the break is cancelled.
        assert!(!manager.dispatch_block_break(player, 1, 2, 3));
        assert_eq!(
            bridge.log.lock().unwrap().last().unwrap(),
            &format!("msg {player} No permission")
        );
        // The command runs its actions and replies; unknown commands are not handled.
        assert_eq!(
            manager.dispatch_command(player, "/H now").as_deref(),
            Some("healed")
        );
        assert!(
            bridge
                .log
                .lock()
                .unwrap()
                .iter()
                .any(|l| l == &format!("hp {player} 20"))
        );
        assert_eq!(manager.dispatch_command(player, "/other"), None);
        // The slot is released when the plugin goes away, so it can be registered again.
        assert!(manager.unload_by_name("interp-test"));
        manager.register_interpreted(&plugin).unwrap();
        assert!(manager.unload_by_name("interp-test"));
    }
}
