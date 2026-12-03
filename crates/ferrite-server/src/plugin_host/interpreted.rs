//! Turns an auto-conversion plan into an [`InterpretedPlugin`], so a converted jar still works
//! when no Rust compiler is available to build its native library.
//!
//! The grouping rules mirror `generate_standalone_cdylib_rs`: handlers of one event are
//! concatenated, a command runs the shared `onCommand` actions followed by its own, and a
//! command without actions of its own falls back to the shared ones.

use std::collections::BTreeMap;

use ferrite_dynamic_plugins::{Act, CommandHandler, Event, InterpretedPlugin};
use ferrite_plugin_convert::bytecode::{AutoConvertPlan, HandlerAction, NativeEventKind};

fn event(kind: NativeEventKind) -> Event {
    match kind {
        NativeEventKind::PluginEnable => Event::Enable,
        NativeEventKind::PluginDisable => Event::Disable,
        NativeEventKind::PlayerJoin => Event::Join,
        NativeEventKind::PlayerQuit => Event::Quit,
        NativeEventKind::PlayerChat => Event::Chat,
        NativeEventKind::BlockBreak => Event::BlockBreak,
        NativeEventKind::BlockPlace => Event::BlockPlace,
        NativeEventKind::PlayerMove => Event::Move,
        NativeEventKind::PlayerInteract => Event::Interact,
        NativeEventKind::EntityDamage => Event::EntityDamage,
        NativeEventKind::PlayerDeath => Event::Death,
        NativeEventKind::PlayerRespawn => Event::Respawn,
        NativeEventKind::InventoryClick => Event::InventoryClick,
        NativeEventKind::PlayerCommand => Event::PlayerCommand,
        NativeEventKind::MobSpawn => Event::MobSpawn,
        NativeEventKind::FireSpread => Event::FireSpread,
        NativeEventKind::WeatherChange => Event::Weather,
        NativeEventKind::ChunkLoad => Event::ChunkLoad,
        NativeEventKind::ServerTick => Event::Tick,
    }
}

fn act(action: &HandlerAction) -> Act {
    match action.clone() {
        HandlerAction::SendMessage(m) => Act::SendMessage(m),
        HandlerAction::Broadcast(m) => Act::Broadcast(m),
        HandlerAction::SendActionBar(m) => Act::SendActionBar(m),
        HandlerAction::SendTitle { title, subtitle } => Act::SendTitle { title, subtitle },
        HandlerAction::PlaySound(s) => Act::PlaySound(s),
        HandlerAction::SetGameMode(m) => Act::SetGameMode(m),
        HandlerAction::RequirePermission(p) => Act::RequirePermission(p),
        HandlerAction::CancelEvent => Act::CancelEvent,
        HandlerAction::KeepInventory => Act::KeepInventory,
        HandlerAction::KickPlayer(r) => Act::KickPlayer(r),
        HandlerAction::PerformCommand(c) => Act::PerformCommand(c),
        HandlerAction::SetHealth(h) => Act::SetHealth(h),
        HandlerAction::SetFood(f) => Act::SetFood(f),
        HandlerAction::SetWorldTime(t) => Act::SetWorldTime(t),
        HandlerAction::GiveItem { item, amount } => Act::GiveItem { item, amount },
        HandlerAction::Log { level, message } => Act::Log { level, message },
        HandlerAction::Teleport {
            world,
            x,
            y,
            z,
            yaw,
            pitch,
        } => Act::Teleport {
            world,
            x,
            y,
            z,
            yaw,
            pitch,
        },
        HandlerAction::SetDamage(d) => Act::SetDamage(d),
        HandlerAction::SetBlock {
            world,
            x,
            y,
            z,
            state_id,
        } => Act::SetBlock {
            world,
            x,
            y,
            z,
            state_id,
        },
        HandlerAction::SetJoinQuitMessage(m) => Act::SetJoinQuitMessage(m),
        HandlerAction::RequireOp => Act::RequireOp,
        HandlerAction::SetLevel(l) => Act::SetLevel(l),
        HandlerAction::AddPotionEffect {
            effect,
            duration_ticks,
            amplifier,
        } => Act::AddPotionEffect {
            effect,
            duration_ticks,
            amplifier,
        },
        HandlerAction::SpawnParticle { particle, count } => Act::SpawnParticle { particle, count },
    }
}

fn acts(actions: &[HandlerAction]) -> Vec<Act> {
    actions.iter().map(act).collect()
}

/// The text a command answers with: its first message action, or `OK`.
fn reply(actions: &[Act]) -> String {
    actions
        .iter()
        .find_map(|a| match a {
            Act::SendMessage(m) | Act::Broadcast(m) => Some(m.clone()),
            _ => None,
        })
        .unwrap_or_else(|| "OK".to_owned())
}

/// Builds the interpreter input for an eligible conversion plan.
pub fn interpreted_from_plan(plan: &AutoConvertPlan) -> InterpretedPlugin {
    let mut events = Vec::new();
    let mut default_cmd: Vec<Act> = Vec::new();
    let mut per_cmd: BTreeMap<String, Vec<Act>> = BTreeMap::new();
    for handler in &plan.handlers {
        if let Some(kind) = handler.event {
            events.push((event(kind), acts(&handler.actions)));
        }
        if handler.is_command {
            match &handler.command_name {
                Some(name) => per_cmd
                    .entry(name.to_ascii_lowercase())
                    .or_default()
                    .extend(acts(&handler.actions)),
                None => default_cmd.extend(acts(&handler.actions)),
            }
        }
    }

    let mut commands = Vec::new();
    if !plan.meta.commands.is_empty() && (!default_cmd.is_empty() || !per_cmd.is_empty()) {
        let mut fallback_names = Vec::new();
        for (name, description) in &plan.meta.commands {
            let lower = name.to_ascii_lowercase();
            let mut names = vec![lower.clone()];
            let mut matched = per_cmd.get(&lower).cloned();
            for alias in &description.aliases {
                let alias = alias.to_ascii_lowercase();
                if matched.is_none() {
                    matched = per_cmd.get(&alias).cloned();
                }
                names.push(alias);
            }
            match matched {
                Some(own) => {
                    let mut actions = default_cmd.clone();
                    actions.extend(own);
                    commands.push(CommandHandler {
                        reply: reply(&actions),
                        names,
                        actions,
                    });
                }
                None => fallback_names.extend(names),
            }
        }
        if !fallback_names.is_empty() {
            let actions = if default_cmd.is_empty() {
                per_cmd.values().flatten().cloned().collect()
            } else {
                default_cmd
            };
            commands.push(CommandHandler {
                reply: reply(&actions),
                names: fallback_names,
                actions,
            });
        }
    }

    InterpretedPlugin {
        name: plan.meta.name.clone(),
        version: plan.meta.version.clone(),
        events,
        commands,
    }
}
