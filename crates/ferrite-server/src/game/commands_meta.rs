//! Scoreboard, boss bar, tag and team commands.
//!
//! The command trees match the 26.3 `commands.json` report. State lives in [`GameState`] so
//! `/scoreboard`, `/bossbar` and `/team` survive command boundaries, and every visible change
//! is mirrored by the packet the client expects.

use std::collections::BTreeSet;

use ferrite_command::{
    ArgumentType, ArgumentValue, CommandContext, CommandDispatcher, CommandError, NodeBuilder,
    argument,
    arguments::{EntityTarget, ScoreHolder},
    literal,
};
use ferrite_nbt::Tag;
use ferrite_protocol::{
    VarInt,
    packets::play::{
        BossBar, BossBarAction, NumberFormat, NumberStyle, PlayerTeam, ResetScore,
        SetDisplayObjective, SetObjective, SetScore, TeamAction, TeamParams,
    },
    types::PlainText,
};
use uuid::Uuid;

use super::commands::{Action, BossBarState, Objective, Source, TeamState, resolved_targets, send};
use super::commands_exec::EntityView;
use super::commands_extras::{PlayerPacket, component_text, feedback, packets};

/// Registers `/scoreboard`, `/bossbar`, `/tag` and `/team` once each.
pub fn register(tree: &mut CommandDispatcher<Source>) {
    tree.register(scoreboard_tree());
    tree.register(bossbar_tree());
    tree.register(tag_tree());
    tree.register(team_tree());
}

fn gamemasters() -> impl Fn(&Source) -> bool + Send + Sync + 'static {
    |source| source.permission >= 2
}

fn namespaced(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

pub(super) fn holders(
    ctx: &CommandContext<Source>,
    name: &str,
) -> Result<Vec<String>, CommandError> {
    let state = ctx.source().state.lock().unwrap();
    match ctx.argument(name) {
        Some(ArgumentValue::ScoreHolder(ScoreHolder::All)) => {
            let mut all: BTreeSet<String> = state
                .players
                .iter()
                .map(|player| player.name.clone())
                .collect();
            all.extend(state.scores.keys().map(|(holder, _)| holder.clone()));
            Ok(all.into_iter().collect())
        }
        Some(ArgumentValue::ScoreHolder(ScoreHolder::Target(target))) => match target {
            EntityTarget::Name(name) => Ok(vec![name.clone()]),
            EntityTarget::Uuid(raw) => Ok(vec![raw.clone()]),
            EntityTarget::Selector { .. } => {
                let uuids = super::commands::resolve_players(
                    &state,
                    target,
                    ctx.source().uuid,
                    ctx.source().origin,
                )?;
                Ok(uuids
                    .into_iter()
                    .filter_map(|uuid| {
                        state
                            .players
                            .iter()
                            .find(|player| player.uuid == uuid)
                            .map(|player| player.name.clone())
                    })
                    .collect())
            }
        },
        _ => Err(CommandError::failed("Missing score holder")),
    }
}

fn objective_name(ctx: &CommandContext<Source>) -> String {
    ctx.string("objective").unwrap_or_default().to_owned()
}

fn require_objective<'a>(
    state: &'a super::commands::GameState,
    name: &str,
) -> Result<&'a Objective, CommandError> {
    state
        .objectives
        .get(name)
        .ok_or_else(|| CommandError::failed(format!("Unknown objective '{name}'")))
}

fn send_score(
    ctx: &CommandContext<Source>,
    holder: &str,
    objective: &str,
    value: i32,
) -> Result<i32, CommandError> {
    let (display_name, number_format) = {
        let state = ctx.source().state.lock().unwrap();
        let key = (holder.to_owned(), objective.to_owned());
        (
            state.more.score_display_name.get(&key).cloned(),
            state.more.score_number_format.get(&key).cloned(),
        )
    };
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::SetScore(SetScore {
            entity: holder.to_owned(),
            objective: objective.to_owned(),
            value: VarInt(value),
            display_name: display_name.map(PlainText),
            number_format,
        }),
    )
}

/// Re-sends each holder's score so clients see the new display name or number format. A holder
/// without a score gets one at 0, like vanilla's `getOrCreatePlayerScore`.
fn resend_scores(
    ctx: &CommandContext<Source>,
    holders: &[String],
    objective: &str,
) -> Result<(), CommandError> {
    for holder in holders {
        let value = *ctx
            .source()
            .state
            .lock()
            .unwrap()
            .scores
            .entry((holder.clone(), objective.to_owned()))
            .or_insert(0);
        send_score(ctx, holder, objective, value)?;
    }
    Ok(())
}

/// Sends the objective's current display name, render type and number format (update mode).
fn resend_objective(ctx: &CommandContext<Source>, name: &str) -> Result<i32, CommandError> {
    let (display, render, number_format) = {
        let state = ctx.source().state.lock().unwrap();
        let Some(objective) = state.objectives.get(name) else {
            return Ok(0);
        };
        (
            objective.display_name.clone(),
            objective.render_type,
            state.more.objective_number_format.get(name).cloned(),
        )
    };
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::SetObjective(SetObjective {
            name: name.to_owned(),
            mode: 2,
            display_name: Some(PlainText(display)),
            render_type: Some(VarInt(render)),
            number_format,
        }),
    )
}

fn slot_id(name: &str) -> Option<i32> {
    match name {
        "list" => Some(0),
        "sidebar" => Some(1),
        "below_name" => Some(2),
        other => other
            .strip_prefix("sidebar.team.")
            .and_then(color_id)
            .map(|color| 3 + color),
    }
}

const TEAM_COLORS: [(&str, i32); 16] = [
    ("black", 0),
    ("dark_blue", 1),
    ("dark_green", 2),
    ("dark_aqua", 3),
    ("dark_red", 4),
    ("dark_purple", 5),
    ("gold", 6),
    ("gray", 7),
    ("dark_gray", 8),
    ("blue", 9),
    ("green", 10),
    ("aqua", 11),
    ("red", 12),
    ("light_purple", 13),
    ("yellow", 14),
    ("white", 15),
];

fn color_id(name: &str) -> Option<i32> {
    TEAM_COLORS
        .iter()
        .find(|(color, _)| *color == name)
        .map(|(_, id)| *id)
}

// ---------------------------------------------------------------------------------------------
// /scoreboard
// ---------------------------------------------------------------------------------------------

fn scoreboard_tree() -> NodeBuilder<Source> {
    literal::<Source>("scoreboard")
        .requires(gamemasters())
        .restricted(true)
        .then(
            literal("objectives")
                .then(
                    literal("add").then(
                        argument("objective", ArgumentType::word()).then(
                            argument(
                                "criteria",
                                ArgumentType::opaque("minecraft:objective_criteria"),
                            )
                            .executes(add_objective)
                            .then(
                                argument("displayName", ArgumentType::Component)
                                    .executes(add_objective),
                            ),
                        ),
                    ),
                )
                .then(literal("list").executes(list_objectives))
                .then(
                    literal("modify").then(
                        argument("objective", ArgumentType::opaque("minecraft:objective"))
                            .then(
                                literal("displayname").then(
                                    argument("displayName", ArgumentType::Component)
                                        .executes(set_objective_display),
                                ),
                            )
                            .then(literal("displayautoupdate").then(
                                argument("value", ArgumentType::bool()).executes(set_auto_update),
                            ))
                            .then(number_format_nodes(
                                literal("numberformat"),
                                set_objective_number_format,
                            ))
                            .then(
                                literal("rendertype")
                                    .then(
                                        literal("hearts")
                                            .executes(|ctx| set_objective_render_type(ctx, 1)),
                                    )
                                    .then(
                                        literal("integer")
                                            .executes(|ctx| set_objective_render_type(ctx, 0)),
                                    ),
                            ),
                    ),
                )
                .then(
                    literal("remove").then(
                        argument("objective", ArgumentType::opaque("minecraft:objective"))
                            .executes(remove_objective),
                    ),
                )
                .then(
                    literal("setdisplay").then(
                        argument("slot", ArgumentType::opaque("minecraft:scoreboard_slot"))
                            .executes(clear_display)
                            .then(
                                argument("objective", ArgumentType::opaque("minecraft:objective"))
                                    .executes(set_display),
                            ),
                    ),
                ),
        )
        .then(
            literal("players")
                .then(
                    literal("display")
                        .then(
                            literal("name").then(
                                argument("targets", ArgumentType::ScoreHolder { multiple: true })
                                    .then(
                                        argument(
                                            "objective",
                                            ArgumentType::opaque("minecraft:objective"),
                                        )
                                        .executes(|ctx| set_score_display_name(ctx, false))
                                        .then(
                                            argument("name", ArgumentType::Component)
                                                .executes(|ctx| set_score_display_name(ctx, true)),
                                        ),
                                    ),
                            ),
                        )
                        .then(literal("numberformat").then(
                            argument("targets", ArgumentType::ScoreHolder { multiple: true }).then(
                                number_format_nodes(
                                    argument(
                                        "objective",
                                        ArgumentType::opaque("minecraft:objective"),
                                    ),
                                    set_score_number_format,
                                ),
                            ),
                        )),
                )
                .then(
                    literal("add").then(
                        argument("targets", ArgumentType::ScoreHolder { multiple: true }).then(
                            argument("objective", ArgumentType::opaque("minecraft:objective"))
                                .then(
                                    argument("score", ArgumentType::integer_range(0, i32::MAX))
                                        .executes(|ctx| add_score(ctx, false)),
                                ),
                        ),
                    ),
                )
                .then(
                    literal("enable").then(
                        argument("targets", ArgumentType::ScoreHolder { multiple: true }).then(
                            argument("objective", ArgumentType::opaque("minecraft:objective"))
                                .executes(enable_trigger),
                        ),
                    ),
                )
                .then(
                    literal("get").then(
                        argument("target", ArgumentType::ScoreHolder { multiple: false }).then(
                            argument("objective", ArgumentType::opaque("minecraft:objective"))
                                .executes(get_score),
                        ),
                    ),
                )
                .then(
                    literal("list").executes(list_all_scores).then(
                        argument("target", ArgumentType::ScoreHolder { multiple: false })
                            .executes(list_scores),
                    ),
                )
                .then(
                    literal("operation").then(
                        argument("targets", ArgumentType::ScoreHolder { multiple: true }).then(
                            argument(
                                "targetObjective",
                                ArgumentType::opaque("minecraft:objective"),
                            )
                            .then(
                                argument("operation", ArgumentType::opaque("minecraft:operation"))
                                    .then(
                                        argument(
                                            "source",
                                            ArgumentType::ScoreHolder { multiple: false },
                                        )
                                        .then(
                                            argument(
                                                "sourceObjective",
                                                ArgumentType::opaque("minecraft:objective"),
                                            )
                                            .executes(operate),
                                        ),
                                    ),
                            ),
                        ),
                    ),
                )
                .then(
                    literal("remove").then(
                        argument("targets", ArgumentType::ScoreHolder { multiple: true }).then(
                            argument("objective", ArgumentType::opaque("minecraft:objective"))
                                .then(
                                    argument("score", ArgumentType::integer_range(0, i32::MAX))
                                        .executes(|ctx| add_score(ctx, true)),
                                ),
                        ),
                    ),
                )
                .then(
                    literal("reset").then(
                        argument("targets", ArgumentType::ScoreHolder { multiple: true })
                            .executes(reset_all_scores)
                            .then(
                                argument("objective", ArgumentType::opaque("minecraft:objective"))
                                    .executes(reset_scores),
                            ),
                    ),
                )
                .then(
                    literal("set").then(
                        argument("targets", ArgumentType::ScoreHolder { multiple: true }).then(
                            argument("objective", ArgumentType::opaque("minecraft:objective"))
                                .then(
                                    argument("score", ArgumentType::integer()).executes(set_score),
                                ),
                        ),
                    ),
                ),
        )
}

fn add_objective(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let name = objective_name(ctx);
    let criteria = namespaced(ctx.string("criteria").unwrap_or_default());
    let display = ctx
        .string("displayName")
        .map(component_text)
        .unwrap_or_else(|| name.clone());
    {
        let mut state = ctx.source().state.lock().unwrap();
        if state.objectives.contains_key(&name) {
            return Err(CommandError::failed(
                "An objective already exists by that name",
            ));
        }
        state.objectives.insert(
            name.clone(),
            Objective {
                criteria,
                display_name: display.clone(),
                render_type: 0,
            },
        );
    }
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::SetObjective(SetObjective {
            name: name.clone(),
            mode: 0,
            display_name: Some(PlainText(display)),
            render_type: Some(VarInt(0)),
            number_format: None,
        }),
    )?;
    feedback(
        ctx,
        "commands.scoreboard.objectives.add.success",
        vec![name],
    )
}

fn list_objectives(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let names = {
        let state = ctx.source().state.lock().unwrap();
        state.objectives.keys().cloned().collect::<Vec<_>>()
    };
    if names.is_empty() {
        feedback(ctx, "commands.scoreboard.objectives.list.empty", Vec::new())
    } else {
        feedback(
            ctx,
            "commands.scoreboard.objectives.list.success",
            vec![names.len().to_string(), names.join(", ")],
        )
    }
}

fn remove_objective(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let name = objective_name(ctx);
    {
        let mut state = ctx.source().state.lock().unwrap();
        if state.objectives.remove(&name).is_none() {
            return Err(CommandError::failed(format!("Unknown objective '{name}'")));
        }
        state.scores.retain(|(_, objective), _| objective != &name);
        state.displays.retain(|_, objective| objective != &name);
    }
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::SetObjective(SetObjective {
            name: name.clone(),
            mode: 1,
            display_name: None,
            render_type: None,
            number_format: None,
        }),
    )?;
    feedback(
        ctx,
        "commands.scoreboard.objectives.remove.success",
        vec![name],
    )
}

/// A number format: no node (clear), `blank`, `fixed <contents>` or `styled <style>`.
fn number_format_nodes(
    base: ferrite_command::NodeBuilder<Source>,
    run: fn(&CommandContext<Source>, Option<NumberFormat>) -> Result<i32, CommandError>,
) -> ferrite_command::NodeBuilder<Source> {
    base.executes(move |ctx| run(ctx, None))
        .then(literal("blank").executes(move |ctx| run(ctx, Some(NumberFormat::Blank))))
        .then(
            literal("fixed").then(argument("contents", ArgumentType::Component).executes(
                move |ctx| {
                    let text = component_text(ctx.string("contents").unwrap_or_default());
                    run(ctx, Some(NumberFormat::Fixed(PlainText(text))))
                },
            )),
        )
        .then(literal("styled").then(
            argument("style", ArgumentType::opaque("minecraft:style")).executes(move |ctx| {
                run(
                    ctx,
                    Some(NumberFormat::Styled(parse_style(
                        ctx.string("style").unwrap_or_default(),
                    )?)),
                )
            }),
        ))
}

/// A `minecraft:style` argument (`{color:"red",bold:true}` as SNBT or JSON) as a wire style.
fn parse_style(text: &str) -> Result<NumberStyle, CommandError> {
    let Tag::Compound(map) = ferrite_nbt::snbt::parse(text)
        .map_err(|error| CommandError::failed(format!("Invalid style: {error}")))?
    else {
        return Err(CommandError::failed("Invalid style: expected an object"));
    };
    let flag = |name: &str| match map.get(name) {
        Some(Tag::Byte(value)) => Some(*value != 0),
        _ => None,
    };
    Ok(NumberStyle {
        color: match map.get("color") {
            Some(Tag::String(color)) => Some(color.clone()),
            _ => None,
        },
        bold: flag("bold"),
        italic: flag("italic"),
        underlined: flag("underlined"),
        strikethrough: flag("strikethrough"),
        obfuscated: flag("obfuscated"),
    })
}

fn set_auto_update(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let name = objective_name(ctx);
    let enabled = matches!(ctx.argument("value"), Some(ArgumentValue::Bool(true)));
    {
        let mut state = ctx.source().state.lock().unwrap();
        require_objective(&state, &name)?;
        if enabled {
            state.more.objective_auto_update.insert(name.clone());
        } else {
            state.more.objective_auto_update.remove(&name);
        }
    }
    feedback(
        ctx,
        if enabled {
            "commands.scoreboard.objectives.modify.displayAutoUpdate.enable"
        } else {
            "commands.scoreboard.objectives.modify.displayAutoUpdate.disable"
        },
        vec![name],
    )
}

fn set_objective_number_format(
    ctx: &CommandContext<Source>,
    format: Option<NumberFormat>,
) -> Result<i32, CommandError> {
    let name = objective_name(ctx);
    let cleared = format.is_none();
    {
        let mut state = ctx.source().state.lock().unwrap();
        require_objective(&state, &name)?;
        match format.clone() {
            Some(format) => state
                .more
                .objective_number_format
                .insert(name.clone(), format),
            None => state.more.objective_number_format.remove(&name),
        };
    }
    resend_objective(ctx, &name)?;
    feedback(
        ctx,
        if cleared {
            "commands.scoreboard.objectives.modify.objectiveFormat.clear"
        } else {
            "commands.scoreboard.objectives.modify.objectiveFormat.set"
        },
        vec![name],
    )
}

fn set_score_display_name(
    ctx: &CommandContext<Source>,
    with_name: bool,
) -> Result<i32, CommandError> {
    let objective = objective_name(ctx);
    let holders = holders(ctx, "targets")?;
    let text = with_name.then(|| component_text(ctx.string("name").unwrap_or_default()));
    {
        let mut state = ctx.source().state.lock().unwrap();
        require_objective(&state, &objective)?;
        for holder in &holders {
            let key = (holder.clone(), objective.clone());
            match &text {
                Some(text) => state.more.score_display_name.insert(key, text.clone()),
                None => state.more.score_display_name.remove(&key),
            };
        }
    }
    resend_scores(ctx, &holders, &objective)?;
    let (key, args) =
        score_display_feedback(DisplayKind::Name, text.as_deref(), &holders, &objective);
    feedback(ctx, key, args)
}

fn set_score_number_format(
    ctx: &CommandContext<Source>,
    format: Option<NumberFormat>,
) -> Result<i32, CommandError> {
    let objective = objective_name(ctx);
    let holders = holders(ctx, "targets")?;
    {
        let mut state = ctx.source().state.lock().unwrap();
        require_objective(&state, &objective)?;
        for holder in &holders {
            let key = (holder.clone(), objective.clone());
            match &format {
                Some(format) => state.more.score_number_format.insert(key, format.clone()),
                None => state.more.score_number_format.remove(&key),
            };
        }
    }
    resend_scores(ctx, &holders, &objective)?;
    let (key, args) = score_display_feedback(
        DisplayKind::NumberFormat,
        format.as_ref().map(|_| ""),
        &holders,
        &objective,
    );
    feedback(ctx, key, args)
}

#[derive(Clone, Copy)]
enum DisplayKind {
    Name,
    NumberFormat,
}

/// The `commands.scoreboard.players.display.*` key and arguments: `value` is the new name or
/// format, and `None` means the setting was cleared.
fn score_display_feedback(
    kind: DisplayKind,
    value: Option<&str>,
    holders: &[String],
    objective: &str,
) -> (&'static str, Vec<String>) {
    let multiple = holders.len() != 1;
    let shown = if multiple {
        holders.len().to_string()
    } else {
        holders[0].clone()
    };
    let key = match (kind, value.is_some(), multiple) {
        (DisplayKind::Name, true, false) => {
            "commands.scoreboard.players.display.name.set.success.single"
        }
        (DisplayKind::Name, true, true) => {
            "commands.scoreboard.players.display.name.set.success.multiple"
        }
        (DisplayKind::Name, false, false) => {
            "commands.scoreboard.players.display.name.clear.success.single"
        }
        (DisplayKind::Name, false, true) => {
            "commands.scoreboard.players.display.name.clear.success.multiple"
        }
        (DisplayKind::NumberFormat, true, false) => {
            "commands.scoreboard.players.display.numberFormat.set.success.single"
        }
        (DisplayKind::NumberFormat, true, true) => {
            "commands.scoreboard.players.display.numberFormat.set.success.multiple"
        }
        (DisplayKind::NumberFormat, false, false) => {
            "commands.scoreboard.players.display.numberFormat.clear.success.single"
        }
        (DisplayKind::NumberFormat, false, true) => {
            "commands.scoreboard.players.display.numberFormat.clear.success.multiple"
        }
    };
    let args = match (kind, value) {
        (DisplayKind::Name, Some(text)) => vec![text.to_owned(), shown, objective.to_owned()],
        _ => vec![shown, objective.to_owned()],
    };
    (key, args)
}

fn set_objective_display(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let name = objective_name(ctx);
    let display = component_text(ctx.string("displayName").unwrap_or_default());
    {
        let mut state = ctx.source().state.lock().unwrap();
        let objective = state
            .objectives
            .get_mut(&name)
            .ok_or_else(|| CommandError::failed(format!("Unknown objective '{name}'")))?;
        objective.display_name = display.clone();
    }
    resend_objective(ctx, &name)?;
    feedback(
        ctx,
        "commands.scoreboard.objectives.modify.displayname",
        vec![name, display],
    )
}

fn set_objective_render_type(
    ctx: &CommandContext<Source>,
    render_type: i32,
) -> Result<i32, CommandError> {
    let name = objective_name(ctx);
    {
        let mut state = ctx.source().state.lock().unwrap();
        let objective = state
            .objectives
            .get_mut(&name)
            .ok_or_else(|| CommandError::failed(format!("Unknown objective '{name}'")))?;
        objective.render_type = render_type;
    }
    resend_objective(ctx, &name)?;
    feedback(
        ctx,
        "commands.scoreboard.objectives.modify.rendertype",
        vec![name],
    )
}

fn slot_name(ctx: &CommandContext<Source>) -> String {
    ctx.string("slot").unwrap_or_default().to_owned()
}

fn clear_display(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let name = slot_name(ctx);
    let slot =
        slot_id(&name).ok_or_else(|| CommandError::failed(format!("Unknown slot '{name}'")))?;
    {
        let mut state = ctx.source().state.lock().unwrap();
        if state.displays.remove(&slot).is_none() {
            return Err(CommandError::failed(
                "Nothing changed. That display slot is already empty",
            ));
        }
    }
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::SetDisplayObjective(SetDisplayObjective {
            slot: VarInt(slot),
            objective: String::new(),
        }),
    )?;
    feedback(
        ctx,
        "commands.scoreboard.objectives.display.cleared",
        vec![name],
    )
}

fn set_display(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let name = slot_name(ctx);
    let slot =
        slot_id(&name).ok_or_else(|| CommandError::failed(format!("Unknown slot '{name}'")))?;
    let objective = objective_name(ctx);
    {
        let mut state = ctx.source().state.lock().unwrap();
        require_objective(&state, &objective)?;
        if state.displays.get(&slot) == Some(&objective) {
            return Err(CommandError::failed(
                "Nothing changed. That display slot is already showing that objective",
            ));
        }
        state.displays.insert(slot, objective.clone());
    }
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::SetDisplayObjective(SetDisplayObjective {
            slot: VarInt(slot),
            objective: objective.clone(),
        }),
    )?;
    feedback(
        ctx,
        "commands.scoreboard.objectives.display.set",
        vec![name, objective],
    )
}

/// Fails with vanilla's unknown-objective message unless `objective` exists.
pub(super) fn check_objective(
    ctx: &CommandContext<Source>,
    objective: &str,
) -> Result<(), CommandError> {
    let state = ctx.source().state.lock().unwrap();
    require_objective(&state, objective).map(|_| ())
}

/// Stores `value` as `holder`'s score and tells the clients (`/execute store ... score`).
pub(super) fn write_score(
    ctx: &CommandContext<Source>,
    holder: &str,
    objective: &str,
    value: i32,
) -> Result<(), CommandError> {
    {
        let mut state = ctx.source().state.lock().unwrap();
        require_objective(&state, objective)?;
        state
            .scores
            .insert((holder.to_owned(), objective.to_owned()), value);
    }
    send_score(ctx, holder, objective, value).map(|_| ())
}

fn set_score(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let targets = holders(ctx, "targets")?;
    let objective = objective_name(ctx);
    let score = ctx.integer("score").unwrap_or(0);
    {
        let mut state = ctx.source().state.lock().unwrap();
        require_objective(&state, &objective)?;
        for target in &targets {
            state
                .scores
                .insert((target.clone(), objective.clone()), score);
        }
    }
    for target in &targets {
        send_score(ctx, target, &objective, score)?;
    }
    if targets.len() == 1 {
        feedback(
            ctx,
            "commands.scoreboard.players.set.success.single",
            vec![objective, targets[0].clone(), score.to_string()],
        )
    } else {
        feedback(
            ctx,
            "commands.scoreboard.players.set.success.multiple",
            vec![objective, targets.len().to_string(), score.to_string()],
        )
    }
}

fn add_score(ctx: &CommandContext<Source>, remove: bool) -> Result<i32, CommandError> {
    let targets = holders(ctx, "targets")?;
    let objective = objective_name(ctx);
    let amount = ctx.integer("score").unwrap_or(0);
    let mut scored = Vec::new();
    {
        let mut state = ctx.source().state.lock().unwrap();
        require_objective(&state, &objective)?;
        for target in &targets {
            let key = (target.clone(), objective.clone());
            let current = state.scores.get(&key).copied().unwrap_or(0);
            let value = if remove {
                current.saturating_sub(amount)
            } else {
                current.saturating_add(amount)
            };
            state.scores.insert(key, value);
            scored.push((target.clone(), value));
        }
    }
    for (target, value) in &scored {
        send_score(ctx, target, &objective, *value)?;
    }
    let key = if remove {
        if scored.len() == 1 {
            "commands.scoreboard.players.remove.success.single"
        } else {
            "commands.scoreboard.players.remove.success.multiple"
        }
    } else if scored.len() == 1 {
        "commands.scoreboard.players.add.success.single"
    } else {
        "commands.scoreboard.players.add.success.multiple"
    };
    if scored.len() == 1 {
        feedback(
            ctx,
            key,
            vec![
                amount.to_string(),
                objective,
                scored[0].0.clone(),
                scored[0].1.to_string(),
            ],
        )
    } else {
        feedback(
            ctx,
            key,
            vec![amount.to_string(), objective, scored.len().to_string()],
        )
    }
}

fn get_score(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let targets = holders(ctx, "target")?;
    let target = targets
        .first()
        .ok_or_else(|| CommandError::failed("Missing score holder"))?
        .clone();
    let objective = objective_name(ctx);
    let value = {
        let state = ctx.source().state.lock().unwrap();
        require_objective(&state, &objective)?;
        state
            .scores
            .get(&(target.clone(), objective.clone()))
            .copied()
    };
    match value {
        Some(value) => feedback(
            ctx,
            "commands.scoreboard.players.get.success",
            vec![target, value.to_string(), objective],
        ),
        None => Err(CommandError::failed(format!(
            "Can't get value of {objective} for {target}; none is set"
        ))),
    }
}

fn list_all_scores(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let names = {
        let state = ctx.source().state.lock().unwrap();
        let mut names = BTreeSet::new();
        names.extend(state.scores.keys().map(|(holder, _)| holder.clone()));
        names.extend(state.players.iter().map(|player| player.name.clone()));
        names.into_iter().collect::<Vec<_>>()
    };
    if names.is_empty() {
        feedback(ctx, "commands.scoreboard.players.list.empty", Vec::new())
    } else {
        feedback(
            ctx,
            "commands.scoreboard.players.list.success",
            vec![names.len().to_string(), names.join(", ")],
        )
    }
}

fn list_scores(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let targets = holders(ctx, "target")?;
    let target = targets
        .first()
        .ok_or_else(|| CommandError::failed("Missing score holder"))?
        .clone();
    let scores = {
        let state = ctx.source().state.lock().unwrap();
        state
            .scores
            .iter()
            .filter(|((holder, _), _)| holder == &target)
            .map(|((_, objective), value)| (objective.clone(), *value))
            .collect::<Vec<_>>()
    };
    if scores.is_empty() {
        return feedback(
            ctx,
            "commands.scoreboard.players.list.entity.empty",
            vec![target],
        );
    }
    feedback(
        ctx,
        "commands.scoreboard.players.list.entity.success",
        vec![target.clone(), scores.len().to_string()],
    )?;
    for (objective, value) in scores {
        feedback(
            ctx,
            "commands.scoreboard.players.list.entity.entry",
            vec![objective, value.to_string()],
        )?;
    }
    Ok(1)
}

fn reset_all_scores(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let targets = holders(ctx, "targets")?;
    {
        let mut state = ctx.source().state.lock().unwrap();
        for target in &targets {
            state.scores.retain(|(holder, _), _| holder != target);
        }
    }
    for target in &targets {
        packets(
            ctx,
            Vec::new(),
            PlayerPacket::ResetScore(ResetScore {
                entity: target.clone(),
                objective: None,
            }),
        )?;
    }
    if targets.len() == 1 {
        feedback(
            ctx,
            "commands.scoreboard.players.reset.all.single",
            vec![targets[0].clone()],
        )
    } else {
        feedback(
            ctx,
            "commands.scoreboard.players.reset.all.multiple",
            vec![targets.len().to_string()],
        )
    }
}

fn reset_scores(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let targets = holders(ctx, "targets")?;
    let objective = objective_name(ctx);
    {
        let mut state = ctx.source().state.lock().unwrap();
        require_objective(&state, &objective)?;
        for target in &targets {
            state.scores.remove(&(target.clone(), objective.clone()));
        }
    }
    for target in &targets {
        packets(
            ctx,
            Vec::new(),
            PlayerPacket::ResetScore(ResetScore {
                entity: target.clone(),
                objective: Some(objective.clone()),
            }),
        )?;
    }
    if targets.len() == 1 {
        feedback(
            ctx,
            "commands.scoreboard.players.reset.specific.single",
            vec![objective, targets[0].clone()],
        )
    } else {
        feedback(
            ctx,
            "commands.scoreboard.players.reset.specific.multiple",
            vec![objective, targets.len().to_string()],
        )
    }
}

fn operate(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let targets = holders(ctx, "targets")?;
    let source = holders(ctx, "source")?
        .first()
        .ok_or_else(|| CommandError::failed("Missing source score holder"))?
        .clone();
    let target_objective = ctx.string("targetObjective").unwrap_or_default().to_owned();
    let source_objective = ctx.string("sourceObjective").unwrap_or_default().to_owned();
    let operation = ctx.string("operation").unwrap_or_default().to_owned();
    let (_, results) = {
        let mut state = ctx.source().state.lock().unwrap();
        require_objective(&state, &target_objective)?;
        require_objective(&state, &source_objective)?;
        let source_value = state
            .scores
            .get(&(source.clone(), source_objective.clone()))
            .copied()
            .unwrap_or(0);
        let mut results = Vec::new();
        for target in &targets {
            let key = (target.clone(), target_objective.clone());
            let current = state.scores.get(&key).copied().unwrap_or(0);
            let value = match operation.as_str() {
                "=" => source_value,
                "+=" => current.saturating_add(source_value),
                "-=" => current.saturating_sub(source_value),
                "*=" => current.saturating_mul(source_value),
                "/=" => {
                    if source_value == 0 {
                        return Err(CommandError::failed("Cannot divide by zero"));
                    }
                    current / source_value
                }
                "%=" => {
                    if source_value == 0 {
                        return Err(CommandError::failed("Cannot divide by zero"));
                    }
                    current % source_value
                }
                "<" => current.min(source_value),
                ">" => current.max(source_value),
                "><" => source_value,
                other => {
                    return Err(CommandError::failed(format!("Unknown operation '{other}'")));
                }
            };
            state.scores.insert(key, value);
            results.push((target.clone(), value));
        }
        if operation == "><" {
            state
                .scores
                .insert((source.clone(), source_objective.clone()), results[0].1);
        }
        (source_value, results)
    };
    for (target, value) in &results {
        send_score(ctx, target, &target_objective, *value)?;
    }
    if results.len() == 1 {
        feedback(
            ctx,
            "commands.scoreboard.players.operation.success.single",
            vec![
                target_objective,
                results[0].0.clone(),
                results[0].1.to_string(),
            ],
        )
    } else {
        feedback(
            ctx,
            "commands.scoreboard.players.operation.success.multiple",
            vec![target_objective, results.len().to_string()],
        )
    }
}

fn enable_trigger(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let targets = holders(ctx, "targets")?;
    let objective = objective_name(ctx);
    {
        let mut state = ctx.source().state.lock().unwrap();
        let entry = require_objective(&state, &objective)?;
        if !entry.criteria.ends_with("trigger") {
            return Err(CommandError::failed(
                "Enable only works on trigger-objectives",
            ));
        }
        // `/trigger` only accepts scores a player primed for that objective.
        for target in &targets {
            state
                .trigger_enabled
                .insert((objective.clone(), target.clone()));
        }
    }
    let objective = objective_name(ctx);
    if targets.len() == 1 {
        feedback(
            ctx,
            "commands.scoreboard.players.enable.success.single",
            vec![objective, targets[0].clone()],
        )
    } else {
        feedback(
            ctx,
            "commands.scoreboard.players.enable.success.multiple",
            vec![objective, targets.len().to_string()],
        )
    }
}

// ---------------------------------------------------------------------------------------------
// /bossbar
// ---------------------------------------------------------------------------------------------

fn bossbar_id(ctx: &CommandContext<Source>) -> String {
    namespaced(ctx.string("id").unwrap_or_default())
}

fn bossbar_tree() -> NodeBuilder<Source> {
    literal::<Source>("bossbar")
        .requires(gamemasters())
        .restricted(true)
        .then(
            literal("add").then(
                argument("id", ArgumentType::ResourceLocation)
                    .then(argument("name", ArgumentType::Component).executes(add_bossbar)),
            ),
        )
        .then(
            literal("get").then(
                argument("id", ArgumentType::ResourceLocation)
                    .then(literal("max").executes(|ctx| get_bossbar(ctx, BossBarKind::Max)))
                    .then(literal("value").executes(|ctx| get_bossbar(ctx, BossBarKind::Value)))
                    .then(literal("players").executes(|ctx| get_bossbar(ctx, BossBarKind::Players)))
                    .then(
                        literal("visible").executes(|ctx| get_bossbar(ctx, BossBarKind::Visible)),
                    ),
            ),
        )
        .then(literal("list").executes(list_bossbars))
        .then(
            literal("remove")
                .then(argument("id", ArgumentType::ResourceLocation).executes(remove_bossbar)),
        )
        .then(
            literal("set").then(
                argument("id", ArgumentType::ResourceLocation)
                    .then({
                        let mut color = literal("color");
                        for (name, id) in [
                            ("blue", 1),
                            ("green", 3),
                            ("pink", 0),
                            ("purple", 5),
                            ("red", 2),
                            ("white", 6),
                            ("yellow", 4),
                        ] {
                            color = color.then(
                                literal::<Source>(name)
                                    .executes(move |ctx| set_bossbar_color(ctx, id)),
                            );
                        }
                        color
                    })
                    .then(
                        literal("max").then(
                            argument("max", ArgumentType::integer_range(1, i32::MAX))
                                .executes(set_bossbar_max),
                        ),
                    )
                    .then(
                        literal("name").then(
                            argument("name", ArgumentType::Component).executes(set_bossbar_name),
                        ),
                    )
                    .then(literal("players").executes(clear_bossbar_players).then(
                        argument("targets", ArgumentType::players()).executes(set_bossbar_players),
                    ))
                    .then({
                        let mut style = literal("style");
                        for (name, id) in [
                            ("notched_6", 1),
                            ("notched_10", 2),
                            ("notched_12", 3),
                            ("notched_20", 4),
                            ("progress", 0),
                        ] {
                            style = style.then(
                                literal::<Source>(name)
                                    .executes(move |ctx| set_bossbar_style(ctx, id)),
                            );
                        }
                        style
                    })
                    .then(
                        literal("value").then(
                            argument("value", ArgumentType::integer_range(0, i32::MAX))
                                .executes(set_bossbar_value),
                        ),
                    )
                    .then(literal("visible").then(
                        argument("visible", ArgumentType::bool()).executes(set_bossbar_visible),
                    )),
            ),
        )
}

#[derive(Debug, Clone, Copy)]
enum BossBarKind {
    Max,
    Value,
    Players,
    Visible,
}

fn add_bossbar(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let id = bossbar_id(ctx);
    let name = component_text(ctx.string("name").unwrap_or_default());
    let uuid = Uuid::new_v4();
    {
        let mut state = ctx.source().state.lock().unwrap();
        if state.bossbars.contains_key(&id) {
            return Err(CommandError::failed(format!(
                "A bossbar already exists with the ID '{id}'"
            )));
        }
        state.bossbars.insert(
            id.clone(),
            BossBarState {
                uuid,
                name: name.clone(),
                progress: 0.0,
                value: 0,
                max: 100,
                color: 0,
                overlay: 0,
                visible: true,
                players: BTreeSet::new(),
            },
        );
    }
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::BossBar(BossBar {
            uuid,
            action: BossBarAction::Add {
                name: PlainText(name),
                progress: 0.0,
                color: VarInt(0),
                overlay: 0,
                flags: 0,
            },
        }),
    )?;
    feedback(ctx, "commands.bossbar.create.success", vec![id])
}

fn remove_bossbar(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let id = bossbar_id(ctx);
    let uuid = {
        let mut state = ctx.source().state.lock().unwrap();
        state
            .bossbars
            .remove(&id)
            .ok_or_else(|| CommandError::failed(format!("No bossbar exists with the ID '{id}'")))?
            .uuid
    };
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::BossBar(BossBar {
            uuid,
            action: BossBarAction::Remove,
        }),
    )?;
    feedback(ctx, "commands.bossbar.remove.success", vec![id])
}

fn list_bossbars(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let names = {
        let state = ctx.source().state.lock().unwrap();
        state.bossbars.keys().cloned().collect::<Vec<_>>()
    };
    if names.is_empty() {
        feedback(ctx, "commands.bossbar.list.bars.none", Vec::new())
    } else {
        feedback(
            ctx,
            "commands.bossbar.list.bars.some",
            vec![names.len().to_string(), names.join(", ")],
        )
    }
}

fn bossbar_state(ctx: &CommandContext<Source>, id: &str) -> Result<BossBarState, CommandError> {
    ctx.source()
        .state
        .lock()
        .unwrap()
        .bossbars
        .get(id)
        .cloned()
        .ok_or_else(|| CommandError::failed(format!("No bossbar exists with the ID '{id}'")))
}

fn online_names(ctx: &CommandContext<Source>) -> Vec<String> {
    ctx.source()
        .state
        .lock()
        .unwrap()
        .players
        .iter()
        .map(|player| player.name.clone())
        .collect()
}

fn get_bossbar(ctx: &CommandContext<Source>, kind: BossBarKind) -> Result<i32, CommandError> {
    let id = bossbar_id(ctx);
    let bar = bossbar_state(ctx, &id)?;
    match kind {
        BossBarKind::Max => feedback(
            ctx,
            "commands.bossbar.get.max",
            vec![id, bar.max.to_string()],
        ),
        BossBarKind::Value => feedback(
            ctx,
            "commands.bossbar.get.value",
            vec![id, bar.value.to_string()],
        ),
        BossBarKind::Players => {
            let names = if bar.players.is_empty() {
                online_names(ctx)
            } else {
                let state = ctx.source().state.lock().unwrap();
                bar.players
                    .iter()
                    .filter_map(|uuid| {
                        state
                            .players
                            .iter()
                            .find(|player| player.uuid == *uuid)
                            .map(|player| player.name.clone())
                    })
                    .collect()
            };
            if names.is_empty() {
                feedback(ctx, "commands.bossbar.get.players.none", vec![id])
            } else {
                feedback(
                    ctx,
                    "commands.bossbar.get.players.some",
                    vec![id, names.len().to_string(), names.join(", ")],
                )
            }
        }
        BossBarKind::Visible => feedback(
            ctx,
            if bar.visible {
                "commands.bossbar.get.visible.visible"
            } else {
                "commands.bossbar.get.visible.hidden"
            },
            vec![id],
        ),
    }
}

fn set_bossbar_color(ctx: &CommandContext<Source>, color: i32) -> Result<i32, CommandError> {
    let id = bossbar_id(ctx);
    let (uuid, overlay) = {
        let mut state = ctx.source().state.lock().unwrap();
        let bar = state
            .bossbars
            .get_mut(&id)
            .ok_or_else(|| CommandError::failed(format!("No bossbar exists with the ID '{id}'")))?;
        if bar.color == color {
            return Err(CommandError::failed(
                "Nothing changed. That's already the color of this bossbar",
            ));
        }
        bar.color = color;
        (bar.uuid, bar.overlay)
    };
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::BossBar(BossBar {
            uuid,
            action: BossBarAction::UpdateStyle {
                color: VarInt(color),
                overlay: overlay as u8,
            },
        }),
    )?;
    feedback(ctx, "commands.bossbar.set.color.success", vec![id])
}

fn set_bossbar_style(ctx: &CommandContext<Source>, overlay: i32) -> Result<i32, CommandError> {
    let id = bossbar_id(ctx);
    let (uuid, color) = {
        let mut state = ctx.source().state.lock().unwrap();
        let bar = state
            .bossbars
            .get_mut(&id)
            .ok_or_else(|| CommandError::failed(format!("No bossbar exists with the ID '{id}'")))?;
        if bar.overlay == overlay {
            return Err(CommandError::failed(
                "Nothing changed. That's already the style of this bossbar",
            ));
        }
        bar.overlay = overlay;
        (bar.uuid, bar.color)
    };
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::BossBar(BossBar {
            uuid,
            action: BossBarAction::UpdateStyle {
                color: VarInt(color),
                overlay: overlay as u8,
            },
        }),
    )?;
    feedback(ctx, "commands.bossbar.set.style.success", vec![id])
}

fn set_bossbar_max(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let id = bossbar_id(ctx);
    let max = ctx.integer("max").unwrap_or(1);
    let (uuid, progress) = {
        let mut state = ctx.source().state.lock().unwrap();
        let bar = state
            .bossbars
            .get_mut(&id)
            .ok_or_else(|| CommandError::failed(format!("No bossbar exists with the ID '{id}'")))?;
        bar.max = max;
        bar.value = bar.value.min(max);
        bar.progress = (bar.value as f32 / max as f32).clamp(0.0, 1.0);
        (bar.uuid, bar.progress)
    };
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::BossBar(BossBar {
            uuid,
            action: BossBarAction::UpdateProgress(progress),
        }),
    )?;
    feedback(
        ctx,
        "commands.bossbar.set.max.success",
        vec![id, max.to_string()],
    )
}

fn set_bossbar_value(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let id = bossbar_id(ctx);
    let value = ctx.integer("value").unwrap_or(0);
    let (uuid, progress) = {
        let mut state = ctx.source().state.lock().unwrap();
        let bar = state
            .bossbars
            .get_mut(&id)
            .ok_or_else(|| CommandError::failed(format!("No bossbar exists with the ID '{id}'")))?;
        bar.value = value;
        bar.progress = (value as f32 / bar.max as f32).clamp(0.0, 1.0);
        (bar.uuid, bar.progress)
    };
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::BossBar(BossBar {
            uuid,
            action: BossBarAction::UpdateProgress(progress),
        }),
    )?;
    feedback(
        ctx,
        "commands.bossbar.set.value.success",
        vec![id, value.to_string()],
    )
}

fn set_bossbar_name(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let id = bossbar_id(ctx);
    let name = component_text(ctx.string("name").unwrap_or_default());
    let uuid = {
        let mut state = ctx.source().state.lock().unwrap();
        let bar = state
            .bossbars
            .get_mut(&id)
            .ok_or_else(|| CommandError::failed(format!("No bossbar exists with the ID '{id}'")))?;
        if bar.name == name {
            return Err(CommandError::failed(
                "Nothing changed. That's already the name of this bossbar",
            ));
        }
        bar.name = name.clone();
        bar.uuid
    };
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::BossBar(BossBar {
            uuid,
            action: BossBarAction::UpdateName(PlainText(name)),
        }),
    )?;
    feedback(ctx, "commands.bossbar.set.name.success", vec![id])
}

fn clear_bossbar_players(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let id = bossbar_id(ctx);
    {
        let mut state = ctx.source().state.lock().unwrap();
        let bar = state
            .bossbars
            .get_mut(&id)
            .ok_or_else(|| CommandError::failed(format!("No bossbar exists with the ID '{id}'")))?;
        if bar.players.is_empty() {
            return Err(CommandError::failed(
                "Nothing changed. Those players are already on the bossbar with nobody to add or remove",
            ));
        }
        bar.players.clear();
    }
    feedback(ctx, "commands.bossbar.set.players.success.none", vec![id])
}

fn set_bossbar_players(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let id = bossbar_id(ctx);
    let targets = resolved_targets(ctx, "targets")?;
    let names = {
        let state = ctx.source().state.lock().unwrap();
        targets
            .iter()
            .filter_map(|uuid| {
                state
                    .players
                    .iter()
                    .find(|player| player.uuid == *uuid)
                    .map(|player| player.name.clone())
            })
            .collect::<Vec<_>>()
    };
    {
        let mut state = ctx.source().state.lock().unwrap();
        let bar = state
            .bossbars
            .get_mut(&id)
            .ok_or_else(|| CommandError::failed(format!("No bossbar exists with the ID '{id}'")))?;
        bar.players = targets.into_iter().collect();
    }
    feedback(
        ctx,
        "commands.bossbar.set.players.success.some",
        vec![id, names.len().to_string(), names.join(", ")],
    )
}

fn set_bossbar_visible(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let id = bossbar_id(ctx);
    let visible = ctx
        .argument("visible")
        .and_then(ArgumentValue::as_bool)
        .ok_or_else(|| CommandError::failed("Missing visibility"))?;
    let bar = {
        let mut state = ctx.source().state.lock().unwrap();
        let bar = state
            .bossbars
            .get_mut(&id)
            .ok_or_else(|| CommandError::failed(format!("No bossbar exists with the ID '{id}'")))?;
        if bar.visible == visible {
            return Err(CommandError::failed(if visible {
                "Nothing changed. The bossbar is already visible"
            } else {
                "Nothing changed. The bossbar is already hidden"
            }));
        }
        bar.visible = visible;
        bar.clone()
    };
    let action = if visible {
        BossBarAction::Add {
            name: PlainText(bar.name),
            progress: bar.progress,
            color: VarInt(bar.color),
            overlay: bar.overlay as u8,
            flags: 0,
        }
    } else {
        BossBarAction::Remove
    };
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::BossBar(BossBar {
            uuid: bar.uuid,
            action,
        }),
    )?;
    feedback(
        ctx,
        if visible {
            "commands.bossbar.set.visible.success.visible"
        } else {
            "commands.bossbar.set.visible.success.hidden"
        },
        vec![id],
    )
}

// ---------------------------------------------------------------------------------------------
// /tag
// ---------------------------------------------------------------------------------------------

fn tag_tree() -> NodeBuilder<Source> {
    literal::<Source>("tag")
        .requires(gamemasters())
        .restricted(true)
        .then(
            argument("targets", ArgumentType::entities()).then(
                literal("add").then(argument("name", ArgumentType::word()).executes(add_tag)),
            ),
        )
        .then(
            argument("targets", ArgumentType::entities())
                .then(literal("list").executes(list_tags))
                .then(
                    literal("remove")
                        .then(argument("name", ArgumentType::word()).executes(remove_tag)),
                ),
        )
}

/// `/tag` takes any entity, not only players.
fn tag_targets(ctx: &CommandContext<Source>) -> Result<Vec<EntityView>, CommandError> {
    super::commands_exec::resolve_in(ctx, "targets")
}

/// Adds or removes one tag on every target; returns how many changed.
fn change_tags(
    ctx: &CommandContext<Source>,
    targets: &[EntityView],
    name: &str,
    add: bool,
) -> Result<usize, CommandError> {
    let mut changed = 0;
    let mut entities = Vec::new();
    {
        let mut state = ctx.source().state.lock().unwrap();
        for target in targets {
            if target.player {
                let Some(player) = state
                    .players
                    .iter_mut()
                    .find(|player| player.uuid == target.uuid)
                else {
                    continue;
                };
                let did = if add {
                    player.tags.insert(name.to_owned())
                } else {
                    player.tags.remove(name)
                };
                changed += usize::from(did);
            } else if state
                .entities
                .lock()
                .unwrap()
                .set_tag(target.uuid, name, add)
            {
                changed += 1;
                entities.push((target.uuid, target.pos, target.dimension));
            }
        }
    }
    // The region that owns the entity holds the tags that are saved.
    for (uuid, pos, dimension) in entities {
        send(
            ctx.source(),
            Action::EntityTag {
                uuid,
                pos,
                dimension,
                name: name.to_owned(),
                add,
            },
        )?;
    }
    Ok(changed)
}

fn add_tag(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let targets = tag_targets(ctx)?;
    let name = ctx.string("name").unwrap_or_default().to_owned();
    if change_tags(ctx, &targets, &name, true)? == 0 {
        return Err(CommandError::failed(
            "Target either already has the tag or has too many tags",
        ));
    }
    tag_feedback(
        ctx,
        &targets,
        &name,
        "commands.tag.add.success.single",
        "commands.tag.add.success.multiple",
    )
}

fn remove_tag(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let targets = tag_targets(ctx)?;
    let name = ctx.string("name").unwrap_or_default().to_owned();
    if change_tags(ctx, &targets, &name, false)? == 0 {
        return Err(CommandError::failed("Target does not have this tag"));
    }
    tag_feedback(
        ctx,
        &targets,
        &name,
        "commands.tag.remove.success.single",
        "commands.tag.remove.success.multiple",
    )
}

fn tag_feedback(
    ctx: &CommandContext<Source>,
    targets: &[EntityView],
    name: &str,
    single: &'static str,
    multiple: &'static str,
) -> Result<i32, CommandError> {
    match targets {
        [target] => feedback(ctx, single, vec![name.to_owned(), target.name.clone()]),
        _ => feedback(
            ctx,
            multiple,
            vec![name.to_owned(), targets.len().to_string()],
        ),
    }
}

fn list_tags(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let targets = tag_targets(ctx)?;
    let tags = {
        let state = ctx.source().state.lock().unwrap();
        let entities = state.entities.lock().unwrap();
        let mut tags = BTreeSet::new();
        for target in &targets {
            if let Some(player) = state.players.iter().find(|p| p.uuid == target.uuid) {
                tags.extend(player.tags.iter().cloned());
            } else if let Some(entity) = entities.get(target.uuid) {
                tags.extend(entity.tags.iter().cloned());
            }
        }
        tags.into_iter().collect::<Vec<_>>()
    };
    if let [target] = targets.as_slice() {
        let target = target.name.clone();
        if tags.is_empty() {
            feedback(ctx, "commands.tag.list.single.empty", vec![target])
        } else {
            feedback(
                ctx,
                "commands.tag.list.single.success",
                vec![target, tags.len().to_string(), tags.join(", ")],
            )
        }
    } else if tags.is_empty() {
        feedback(
            ctx,
            "commands.tag.list.multiple.empty",
            vec![targets.len().to_string()],
        )
    } else {
        feedback(
            ctx,
            "commands.tag.list.multiple.success",
            vec![
                targets.len().to_string(),
                tags.len().to_string(),
                tags.join(", "),
            ],
        )
    }
}
// ---------------------------------------------------------------------------------------------
// /team
// ---------------------------------------------------------------------------------------------

fn team_name(ctx: &CommandContext<Source>) -> String {
    ctx.string("team").unwrap_or_default().to_owned()
}

fn team_tree() -> NodeBuilder<Source> {
    literal::<Source>("team")
        .requires(gamemasters())
        .restricted(true)
        .then(
            literal("add").then(
                argument("team", ArgumentType::word())
                    .executes(add_team)
                    .then(argument("displayName", ArgumentType::Component).executes(add_team)),
            ),
        )
        .then(
            literal("empty").then(
                argument("team", ArgumentType::opaque("minecraft:team")).executes(empty_team),
            ),
        )
        .then(
            literal("join").then(
                argument("team", ArgumentType::opaque("minecraft:team"))
                    // `/team join <team>` joins the executing entity.
                    .executes(join_team)
                    .then(
                        argument("members", ArgumentType::ScoreHolder { multiple: true })
                            .executes(join_team),
                    ),
            ),
        )
        .then(literal("leave").then(
            argument("members", ArgumentType::ScoreHolder { multiple: true }).executes(leave_team),
        ))
        .then(
            literal("list")
                .executes(list_teams)
                .then(argument("team", ArgumentType::opaque("minecraft:team")).executes(list_team)),
        )
        .then(
            literal("modify").then(
                argument("team", ArgumentType::opaque("minecraft:team"))
                    .then(
                        literal("color")
                            .then(
                                literal::<Source>("reset")
                                    .executes(|ctx| team_modify(ctx, TeamModify::ColorReset)),
                            )
                            .then(
                                argument("value", ArgumentType::opaque("minecraft:team_color"))
                                    .suggests(|_ctx, builder| {
                                        for (name, _) in TEAM_COLORS {
                                            builder.suggest_matching(name);
                                        }
                                    })
                                    .executes(|ctx| team_modify(ctx, TeamModify::ColorValue)),
                            ),
                    )
                    .then(
                        literal("displayName").then(
                            argument("displayName", ArgumentType::Component)
                                .executes(|ctx| team_modify(ctx, TeamModify::DisplayName)),
                        ),
                    )
                    .then(
                        literal("friendlyFire").then(
                            argument("allowed", ArgumentType::bool())
                                .executes(|ctx| team_modify(ctx, TeamModify::FriendlyFire)),
                        ),
                    )
                    .then(
                        literal("prefix").then(
                            argument("prefix", ArgumentType::Component)
                                .executes(|ctx| team_modify(ctx, TeamModify::Prefix)),
                        ),
                    )
                    .then(
                        literal("suffix").then(
                            argument("suffix", ArgumentType::Component)
                                .executes(|ctx| team_modify(ctx, TeamModify::Suffix)),
                        ),
                    )
                    .then(
                        literal("seeFriendlyInvisibles").then(
                            argument("allowed", ArgumentType::bool()).executes(|ctx| {
                                team_modify(ctx, TeamModify::SeeFriendlyInvisibles)
                            }),
                        ),
                    )
                    .then(rule_literal(
                        "nametagVisibility",
                        &VISIBILITY,
                        TeamModify::NametagVisibility,
                    ))
                    .then(rule_literal(
                        "collisionRule",
                        &COLLISION,
                        TeamModify::CollisionRule,
                    ))
                    .then(rule_literal(
                        "deathMessageVisibility",
                        &VISIBILITY,
                        TeamModify::DeathMessageVisibility,
                    )),
            ),
        )
        .then(
            literal("remove").then(
                argument("team", ArgumentType::opaque("minecraft:team")).executes(remove_team),
            ),
        )
}

/// One literal per accepted value under `nametagVisibility`, `deathMessageVisibility` or
/// `collisionRule`: siblings, as in commands.json (they used to be nested under the first one,
/// which made every value but the first unreachable).
fn rule_literal(
    name: &'static str,
    values: &[&'static str],
    make: fn(&'static str) -> TeamModify,
) -> NodeBuilder<Source> {
    let mut node = literal::<Source>(name);
    for value in values {
        let value: &'static str = value;
        node =
            node.then(literal::<Source>(value).executes(move |ctx| team_modify(ctx, make(value))));
    }
    node
}

const VISIBILITY: [&str; 4] = ["always", "hideForOtherTeams", "hideForOwnTeam", "never"];
const COLLISION: [&str; 4] = ["always", "never", "pushOtherTeams", "pushOwnTeam"];

#[derive(Debug, Clone, Copy)]
enum TeamModify {
    ColorReset,
    ColorValue,
    DisplayName,
    FriendlyFire,
    Prefix,
    Suffix,
    SeeFriendlyInvisibles,
    NametagVisibility(&'static str),
    CollisionRule(&'static str),
    DeathMessageVisibility(&'static str),
}

/// The wire id of a name tag visibility or collision rule (`always`, `never`, then the two
/// team-relative values in vanilla order).
fn rule_id(value: &str) -> i32 {
    match value {
        "never" => 1,
        "hideForOtherTeams" | "pushOtherTeams" => 2,
        "hideForOwnTeam" | "pushOwnTeam" => 3,
        _ => 0,
    }
}

pub(super) fn team_params(team: &TeamState) -> TeamParams {
    TeamParams {
        display_name: PlainText(team.display_name.clone()),
        prefix: PlainText(team.prefix.clone()),
        suffix: PlainText(team.suffix.clone()),
        nametag_visibility: VarInt(rule_id(&team.nametag_visibility)),
        collision_rule: VarInt(rule_id(&team.collision_rule)),
        color: (0..=15).contains(&team.color).then_some(VarInt(team.color)),
        options: u8::from(team.friendly_fire) | (u8::from(team.see_friendly_invisibles) << 1),
    }
}

/// A new, empty team; its members are sent with separate join packets.
fn team_add_packet(name: &str, team: &TeamState) -> PlayerTeam {
    PlayerTeam {
        name: name.to_owned(),
        action: TeamAction::Add {
            params: team_params(team),
            players: Vec::new(),
        },
    }
}

/// New settings for a team the client already has.
fn team_packet(name: &str, team: &TeamState) -> PlayerTeam {
    PlayerTeam {
        name: name.to_owned(),
        action: TeamAction::Change(team_params(team)),
    }
}

fn add_team(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let name = team_name(ctx);
    let display = ctx
        .string("displayName")
        .map(component_text)
        .unwrap_or_else(|| name.clone());
    let team = {
        let mut state = ctx.source().state.lock().unwrap();
        if state.teams.contains_key(&name) {
            return Err(CommandError::failed("A team already exists by that name"));
        }
        let team = TeamState {
            display_name: display,
            color: 15,
            prefix: String::new(),
            suffix: String::new(),
            friendly_fire: true,
            see_friendly_invisibles: false,
            nametag_visibility: "always".into(),
            collision_rule: "always".into(),
            death_message_visibility: "always".into(),
            members: BTreeSet::new(),
        };
        state.teams.insert(name.clone(), team.clone());
        team
    };
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::PlayerTeam(team_add_packet(&name, &team)),
    )?;
    feedback(ctx, "commands.team.add.success", vec![name])
}

fn remove_team(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let name = team_name(ctx);
    {
        let mut state = ctx.source().state.lock().unwrap();
        let team = state
            .teams
            .remove(&name)
            .ok_or_else(|| CommandError::failed(format!("Unknown team '{name}'")))?;
        for member in &team.members {
            if let Some(player) = state
                .players
                .iter_mut()
                .find(|player| player.uuid == *member)
            {
                player.team = None;
            }
        }
    }
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::PlayerTeam(PlayerTeam {
            name: name.clone(),
            action: TeamAction::Remove,
        }),
    )?;
    feedback(ctx, "commands.team.remove.success", vec![name])
}

fn empty_team(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let name = team_name(ctx);
    let members = {
        let mut state = ctx.source().state.lock().unwrap();
        let team = state
            .teams
            .get_mut(&name)
            .ok_or_else(|| CommandError::failed(format!("Unknown team '{name}'")))?;
        if team.members.is_empty() {
            return Err(CommandError::failed(
                "Nothing changed. That team is already empty",
            ));
        }
        let members = std::mem::take(&mut team.members);
        for member in &members {
            if let Some(player) = state
                .players
                .iter_mut()
                .find(|player| player.uuid == *member)
            {
                player.team = None;
            }
        }
        members
    };
    let names = member_names(ctx, &members);
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::PlayerTeam(PlayerTeam {
            name: name.clone(),
            action: TeamAction::Leave(names),
        }),
    )?;
    feedback(
        ctx,
        "commands.team.empty.success",
        vec![members.len().to_string(), name],
    )
}

fn member_names(ctx: &CommandContext<Source>, members: &BTreeSet<Uuid>) -> Vec<String> {
    let state = ctx.source().state.lock().unwrap();
    members
        .iter()
        .map(|uuid| {
            state
                .players
                .iter()
                .find(|player| player.uuid == *uuid)
                .map(|player| player.name.clone())
                .unwrap_or_else(|| uuid.to_string())
        })
        .collect()
}

fn member_uuids(ctx: &CommandContext<Source>) -> Result<Vec<(Uuid, String)>, CommandError> {
    let names = if ctx.argument("members").is_some() {
        holders(ctx, "members")?
    } else {
        vec![
            ctx.source()
                .name
                .clone()
                .ok_or_else(super::commands::player_only)?,
        ]
    };
    let state = ctx.source().state.lock().unwrap();
    Ok(names
        .into_iter()
        .map(|name| {
            let uuid = state
                .players
                .iter()
                .find(|player| player.name.eq_ignore_ascii_case(&name))
                .map(|player| player.uuid)
                .unwrap_or_else(|| super::commands::offline_uuid(&name));
            (uuid, name)
        })
        .collect())
}

fn join_team(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let name = team_name(ctx);
    let members = member_uuids(ctx)?;
    {
        let mut state = ctx.source().state.lock().unwrap();
        if !state.teams.contains_key(&name) {
            return Err(CommandError::failed(format!("Unknown team '{name}'")));
        }
        for (uuid, _) in &members {
            for other in state.teams.values_mut() {
                other.members.remove(uuid);
            }
        }
        if let Some(team) = state.teams.get_mut(&name) {
            for (uuid, _) in &members {
                team.members.insert(*uuid);
            }
        }
    }
    {
        let mut state = ctx.source().state.lock().unwrap();
        for (uuid, _) in &members {
            if let Some(player) = state.players.iter_mut().find(|player| player.uuid == *uuid) {
                player.team = Some(name.clone());
            }
        }
    }
    let names = members.iter().map(|(_, name)| name.clone()).collect();
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::PlayerTeam(PlayerTeam {
            name: name.clone(),
            action: TeamAction::Join(names),
        }),
    )?;
    if members.len() == 1 {
        feedback(
            ctx,
            "commands.team.join.success.single",
            vec![members[0].1.clone(), name],
        )
    } else {
        feedback(
            ctx,
            "commands.team.join.success.multiple",
            vec![members.len().to_string(), name],
        )
    }
}

fn leave_team(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let members = member_uuids(ctx)?;
    let names = members
        .iter()
        .map(|(_, name)| name.clone())
        .collect::<Vec<_>>();
    {
        let mut state = ctx.source().state.lock().unwrap();
        for (uuid, _) in &members {
            for team in state.teams.values_mut() {
                team.members.remove(uuid);
            }
            if let Some(player) = state.players.iter_mut().find(|player| player.uuid == *uuid) {
                player.team = None;
            }
        }
    }
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::PlayerTeam(PlayerTeam {
            name: String::new(),
            action: TeamAction::Leave(names.clone()),
        }),
    )?;
    if names.len() == 1 {
        feedback(
            ctx,
            "commands.team.leave.success.single",
            vec![names[0].clone()],
        )
    } else {
        feedback(
            ctx,
            "commands.team.leave.success.multiple",
            vec![names.len().to_string()],
        )
    }
}

fn list_teams(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let names = {
        let state = ctx.source().state.lock().unwrap();
        state.teams.keys().cloned().collect::<Vec<_>>()
    };
    if names.is_empty() {
        feedback(ctx, "commands.team.list.teams.empty", Vec::new())
    } else {
        feedback(
            ctx,
            "commands.team.list.teams.success",
            vec![names.len().to_string(), names.join(", ")],
        )
    }
}

fn list_team(ctx: &CommandContext<Source>) -> Result<i32, CommandError> {
    let name = team_name(ctx);
    let members = {
        let state = ctx.source().state.lock().unwrap();
        let team = state
            .teams
            .get(&name)
            .ok_or_else(|| CommandError::failed(format!("Unknown team '{name}'")))?;
        team.members.clone()
    };
    let names = member_names(ctx, &members);
    if names.is_empty() {
        feedback(ctx, "commands.team.list.members.empty", vec![name])
    } else {
        feedback(
            ctx,
            "commands.team.list.members.success",
            vec![name, names.len().to_string(), names.join(", ")],
        )
    }
}

fn team_modify(ctx: &CommandContext<Source>, option: TeamModify) -> Result<i32, CommandError> {
    let name = team_name(ctx);
    let key = match option {
        TeamModify::ColorReset | TeamModify::ColorValue => "commands.team.option.color.success",
        TeamModify::DisplayName => "commands.team.option.name.success",
        TeamModify::FriendlyFire => "commands.team.option.friendlyfire.enabled",
        TeamModify::Prefix => "commands.team.option.prefix.success",
        TeamModify::Suffix => "commands.team.option.suffix.success",
        TeamModify::SeeFriendlyInvisibles => "commands.team.option.seeFriendlyInvisibles.enabled",
        TeamModify::NametagVisibility(_) => "commands.team.option.nametagVisibility.success",
        TeamModify::CollisionRule(_) => "commands.team.option.collisionRule.success",
        TeamModify::DeathMessageVisibility(_) => {
            "commands.team.option.deathMessageVisibility.success"
        }
    };
    let args;
    let team = {
        let mut state = ctx.source().state.lock().unwrap();
        let team = state
            .teams
            .get_mut(&name)
            .ok_or_else(|| CommandError::failed(format!("Unknown team '{name}'")))?;
        match option {
            TeamModify::ColorReset => {
                if team.color == -1 {
                    return Err(CommandError::failed(
                        "Nothing changed. That team already has that color",
                    ));
                }
                team.color = -1;
                args = vec![name.clone()];
            }
            TeamModify::ColorValue => {
                let raw = ctx.string("value").unwrap_or_default();
                let Some(color) = color_id(raw) else {
                    return Err(CommandError::Syntax(
                        ferrite_command::CommandSyntaxError::new(
                            "argument.color.invalid",
                            vec![raw.to_owned()],
                            format!("Unknown color '{raw}'"),
                        ),
                    ));
                };
                if team.color == color {
                    return Err(CommandError::failed(
                        "Nothing changed. That team already has that color",
                    ));
                }
                team.color = color;
                args = vec![name.clone(), raw.to_owned()];
            }
            TeamModify::DisplayName => {
                let display = component_text(ctx.string("displayName").unwrap_or_default());
                team.display_name = display;
                args = vec![name.clone()];
            }
            TeamModify::FriendlyFire => {
                let allowed = ctx
                    .argument("allowed")
                    .and_then(ArgumentValue::as_bool)
                    .unwrap_or(true);
                team.friendly_fire = allowed;
                args = vec![name.clone()];
            }
            TeamModify::Prefix => {
                team.prefix = component_text(ctx.string("prefix").unwrap_or_default());
                args = vec![team.prefix.clone()];
            }
            TeamModify::Suffix => {
                team.suffix = component_text(ctx.string("suffix").unwrap_or_default());
                args = vec![team.suffix.clone()];
            }
            TeamModify::SeeFriendlyInvisibles => {
                let allowed = ctx
                    .argument("allowed")
                    .and_then(ArgumentValue::as_bool)
                    .unwrap_or(true);
                team.see_friendly_invisibles = allowed;
                args = vec![name.clone()];
            }
            TeamModify::NametagVisibility(value) => {
                team.nametag_visibility = value.to_owned();
                args = vec![name.clone(), value.to_owned()];
            }
            TeamModify::CollisionRule(value) => {
                team.collision_rule = value.to_owned();
                args = vec![name.clone(), value.to_owned()];
            }
            TeamModify::DeathMessageVisibility(value) => {
                team.death_message_visibility = value.to_owned();
                args = vec![name.clone(), value.to_owned()];
            }
        }
        team.clone()
    };
    let key = match option {
        TeamModify::ColorReset => "commands.team.option.color.clear.success",
        TeamModify::FriendlyFire if !team.friendly_fire => {
            "commands.team.option.friendlyfire.disabled"
        }
        TeamModify::SeeFriendlyInvisibles if !team.see_friendly_invisibles => {
            "commands.team.option.seeFriendlyInvisibles.disabled"
        }
        _ => key,
    };
    packets(
        ctx,
        Vec::new(),
        PlayerPacket::PlayerTeam(team_packet(&name, &team)),
    )?;
    feedback(ctx, key, args)
}

#[cfg(test)]
mod tests {
    use super::super::commands::{Action, GameState};
    use super::*;
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    const ALICE: u128 = 1;

    fn source(permission: u8) -> (Source, UnboundedReceiver<Action>) {
        let mut state = GameState::default();
        state.join(Uuid::from_u128(ALICE), "Alice".into(), 1, 20);
        let (actions, received) = unbounded_channel();
        (
            Source {
                permission,
                origin: [0.0, 64.0, 0.0],
                yaw: 0.0,
                pitch: 0.0,
                uuid: Some(Uuid::from_u128(ALICE)),
                name: Some("Alice".into()),
                state: std::sync::Arc::new(std::sync::Mutex::new(state)),
                actions,
                anchor: ferrite_command::EntityAnchor::Feet,
                dimension: crate::game::Dimension::Overworld,
                world: None,
                admin: None,
                tree: None,
                function_depth: 0,
            },
            received,
        )
    }

    fn execute(
        tree: &CommandDispatcher<Source>,
        source: Source,
        received: &mut UnboundedReceiver<Action>,
        input: &str,
    ) -> Vec<Action> {
        tree.execute(input, source)
            .unwrap_or_else(|error| panic!("{input}: {error}"));
        std::iter::from_fn(|| received.try_recv().ok()).collect()
    }

    fn feedback_text(actions: &[Action]) -> Vec<&str> {
        actions
            .iter()
            .filter_map(|action| match action {
                Action::Feedback(feedback) => Some(feedback.text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn scoreboard_objectives_and_players() {
        let tree = super::super::commands::dispatcher();
        let (source, mut received) = source(2);
        let actions = execute(
            &tree,
            source.clone(),
            &mut received,
            "scoreboard objectives add points dummy",
        );
        assert_eq!(
            feedback_text(&actions),
            vec!["Created new objective points"]
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Packets {
                packet: PlayerPacket::SetObjective(_),
                ..
            }
        )));
        let state = source.state.clone();
        assert!(state.lock().unwrap().objectives.contains_key("points"));

        let actions = execute(
            &tree,
            source.clone(),
            &mut received,
            "scoreboard players set @s points 7",
        );
        assert_eq!(feedback_text(&actions), vec!["Set points for Alice to 7"]);
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Packets {
                packet: PlayerPacket::SetScore(_),
                ..
            }
        )));

        let actions = execute(
            &tree,
            source.clone(),
            &mut received,
            "scoreboard objectives list",
        );
        assert_eq!(
            feedback_text(&actions),
            vec!["There are 1 objective(s): points"]
        );

        let error = tree
            .execute("scoreboard objectives add points dummy", source.clone())
            .unwrap_err();
        assert!(error.to_string().contains("already exists"));
        let error = tree
            .execute("scoreboard players set @s missing 1", source)
            .unwrap_err();
        assert!(error.to_string().contains("Unknown objective"));
        let (guest, _) = self::source(1);
        assert!(tree.execute("scoreboard objectives list", guest).is_err());
    }

    #[test]
    fn bossbar_creates_updates_and_lists() {
        let tree = super::super::commands::dispatcher();
        let (source, mut received) = source(2);
        let actions = execute(
            &tree,
            source.clone(),
            &mut received,
            "bossbar add minecraft:test {\"text\":\"Boss\"}",
        );
        assert_eq!(
            feedback_text(&actions),
            vec!["Created custom bossbar minecraft:test"]
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Packets {
                packet: PlayerPacket::BossBar(_),
                ..
            }
        )));
        let actions = execute(
            &tree,
            source.clone(),
            &mut received,
            "bossbar set minecraft:test value 50",
        );
        assert_eq!(
            feedback_text(&actions),
            vec!["Custom bossbar minecraft:test has changed value to 50"]
        );
        let actions = execute(&tree, source.clone(), &mut received, "bossbar list");
        assert_eq!(
            feedback_text(&actions),
            vec!["There are 1 custom bossbar(s) active: minecraft:test"]
        );
        let error = tree
            .execute("bossbar remove minecraft:missing", source)
            .unwrap_err();
        assert!(error.to_string().contains("No bossbar exists"));
    }

    #[test]
    fn tags_reach_entities_that_are_not_players() {
        let tree = super::super::commands::dispatcher();
        let (source, mut received) = source(2);
        let pig = Uuid::from_u128(0x7a6);
        source
            .state
            .lock()
            .unwrap()
            .entities
            .lock()
            .unwrap()
            .insert(super::super::entity_index::CommandEntity {
                uuid: pig,
                network_id: 7,
                kind: ferrite_data::entity_props::by_name("minecraft:pig")
                    .unwrap()
                    .id,
                pos: [1.0, 64.0, 1.0],
                yaw: 0.0,
                pitch: 0.0,
                dimension: super::super::Dimension::Overworld,
                tags: Default::default(),
                custom_name: None,
                health: Some(10.0),
                attacker: None,
                owner: None,
                leasher: None,
                target: None,
            });
        let actions = execute(
            &tree,
            source.clone(),
            &mut received,
            "tag @e[type=pig] add herd",
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::EntityTag { uuid, name, add: true, .. } if *uuid == pig && name == "herd"
        )));
        let state = source.state.lock().unwrap();
        assert!(state.players[0].tags.is_empty());
        assert!(
            state
                .entities
                .lock()
                .unwrap()
                .get(pig)
                .unwrap()
                .tags
                .contains("herd")
        );
    }

    #[test]
    fn tags_add_list_and_remove() {
        let tree = super::super::commands::dispatcher();
        let (source, mut received) = source(2);
        let actions = execute(&tree, source.clone(), &mut received, "tag @s add veteran");
        assert_eq!(
            feedback_text(&actions),
            vec!["Added tag 'veteran' to Alice"]
        );
        let actions = execute(&tree, source.clone(), &mut received, "tag @s list");
        assert_eq!(feedback_text(&actions), vec!["Alice has 1 tag(s): veteran"]);
        let error = tree
            .execute("tag @s add veteran", source.clone())
            .unwrap_err();
        assert!(error.to_string().contains("already has the tag"));
        let actions = execute(&tree, source, &mut received, "tag @s remove veteran");
        assert_eq!(
            feedback_text(&actions),
            vec!["Removed tag 'veteran' from Alice"]
        );
    }

    #[test]
    fn teams_add_join_and_modify() {
        let tree = super::super::commands::dispatcher();
        let (source, mut received) = source(2);
        let actions = execute(&tree, source.clone(), &mut received, "team add red");
        assert_eq!(feedback_text(&actions), vec!["Created team red"]);
        let actions = execute(&tree, source.clone(), &mut received, "team join red @s");
        assert_eq!(feedback_text(&actions), vec!["Added Alice to team red"]);
        let state = source.state.clone();
        assert_eq!(
            state
                .lock()
                .unwrap()
                .players
                .iter()
                .find(|player| player.uuid == Uuid::from_u128(ALICE))
                .unwrap()
                .team
                .as_deref(),
            Some("red")
        );
        let actions = execute(
            &tree,
            source.clone(),
            &mut received,
            "team modify red color dark_red",
        );
        assert_eq!(
            feedback_text(&actions),
            vec!["Updated the color for team red to dark_red"]
        );
        let error = tree.execute("team add red", source.clone()).unwrap_err();
        assert!(error.to_string().contains("already exists"));
        let error = tree.execute("team join missing @s", source).unwrap_err();
        assert!(error.to_string().contains("Unknown team"));
    }

    #[test]
    fn team_options_accept_every_value_and_join_defaults_to_self() {
        let tree = super::super::commands::dispatcher();
        let (source, mut received) = source(2);
        execute(&tree, source.clone(), &mut received, "team add red");
        // Regression: the 2nd..4th value of each option used to be nested under the first
        // literal (`nametagVisibility always never`), so `... never` did not parse.
        for input in [
            "team modify red nametagVisibility always",
            "team modify red nametagVisibility hideForOtherTeams",
            "team modify red nametagVisibility hideForOwnTeam",
            "team modify red nametagVisibility never",
            "team modify red deathMessageVisibility never",
            "team modify red deathMessageVisibility hideForOwnTeam",
            "team modify red collisionRule never",
            "team modify red collisionRule pushOtherTeams",
            "team modify red collisionRule pushOwnTeam",
        ] {
            execute(&tree, source.clone(), &mut received, input);
        }
        assert_eq!(
            source.state.lock().unwrap().teams["red"].collision_rule,
            "pushOwnTeam"
        );
        assert!(
            tree.execute(
                "team modify red nametagVisibility always never",
                source.clone()
            )
            .is_err(),
            "the nested forms are gone"
        );
        // `team join <team>` joins the executing entity.
        let actions = execute(&tree, source.clone(), &mut received, "team join red");
        assert_eq!(feedback_text(&actions), vec!["Added Alice to team red"]);
    }

    #[test]
    fn scoreboard_display_settings_are_stored_and_reported() {
        let tree = super::super::commands::dispatcher();
        let (source, mut received) = source(2);
        let mut run = |command: &str| {
            let actions = execute(&tree, source.clone(), &mut received, command);
            feedback_text(&actions)
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        run("scoreboard objectives add points dummy");
        assert_eq!(
            run("scoreboard objectives modify points displayautoupdate true"),
            vec!["Enabled display auto-update for objective points"]
        );
        assert!(
            source
                .state
                .lock()
                .unwrap()
                .more
                .objective_auto_update
                .contains("points")
        );
        assert_eq!(
            run("scoreboard objectives modify points displayautoupdate false"),
            vec!["Disabled display auto-update for objective points"]
        );
        assert_eq!(
            run("scoreboard objectives modify points numberformat blank"),
            vec!["Changed default number format of objective points"]
        );
        assert_eq!(
            source.state.lock().unwrap().more.objective_number_format["points"],
            NumberFormat::Blank
        );
        assert_eq!(
            run("scoreboard objectives modify points numberformat"),
            vec!["Cleared default number format of objective points"]
        );
        assert_eq!(
            run("scoreboard players display name Alice points \"Boss\""),
            vec!["Changed display name to Boss for Alice in points"]
        );
        assert_eq!(
            source.state.lock().unwrap().more.score_display_name
                [&("Alice".to_owned(), "points".to_owned())],
            "Boss"
        );
        assert_eq!(
            run("scoreboard players display name Alice points"),
            vec!["Cleared display name for Alice in points"]
        );
        assert_eq!(
            run("scoreboard players display numberformat Alice points fixed \"x\""),
            vec!["Changed number format for Alice in points"]
        );
        assert_eq!(
            run("scoreboard players display numberformat Alice points"),
            vec!["Cleared number format for Alice in points"]
        );
        assert!(
            source
                .state
                .lock()
                .unwrap()
                .more
                .score_number_format
                .is_empty()
        );
    }

    #[test]
    fn number_formats_reach_the_wire() {
        let tree = super::super::commands::dispatcher();
        let (source, mut received) = source(2);
        let mut packets = |command: &str| {
            execute(&tree, source.clone(), &mut received, command)
                .into_iter()
                .filter_map(|action| match action {
                    Action::Packets { packet, .. } => Some(packet),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        packets("scoreboard objectives add points dummy");
        let sent = packets("scoreboard objectives modify points numberformat fixed \"n/a\"");
        assert!(sent.iter().any(|p| matches!(p,
            PlayerPacket::SetObjective(o) if o.mode == 2
                && o.number_format == Some(NumberFormat::Fixed(PlainText("n/a".into()))))));
        let sent = packets(
            "scoreboard objectives modify points numberformat styled {color:\"red\",bold:true}",
        );
        assert!(sent.iter().any(|p| matches!(p,
            PlayerPacket::SetObjective(o) if o.number_format == Some(NumberFormat::Styled(
                NumberStyle { color: Some("red".into()), bold: Some(true), ..NumberStyle::default() })))));
        let sent = packets("scoreboard players display numberformat Alice points blank");
        assert!(sent.iter().any(|p| matches!(p,
            PlayerPacket::SetScore(s) if s.entity == "Alice" && s.number_format == Some(NumberFormat::Blank))));
        let sent = packets("scoreboard players display name Alice points \"Boss\"");
        assert!(sent.iter().any(|p| matches!(p,
            PlayerPacket::SetScore(s) if s.display_name == Some(PlainText("Boss".into()))
                && s.number_format == Some(NumberFormat::Blank))));
        // Clearing sends no format.
        let sent = packets("scoreboard players display numberformat Alice points");
        assert!(sent.iter().any(|p| matches!(p,
            PlayerPacket::SetScore(s) if s.number_format.is_none())));
        // A plain score update keeps the stored display settings.
        let sent = packets("scoreboard players set Alice points 5");
        assert!(sent.iter().any(|p| matches!(p,
            PlayerPacket::SetScore(s) if s.display_name == Some(PlainText("Boss".into())))));
    }

    #[test]
    fn team_color_uses_team_color_argument_and_reset_literal() {
        let tree = super::super::commands::dispatcher();
        let (source, mut received) = source(2);
        execute(&tree, source.clone(), &mut received, "team add red");
        let suggestions = tree.suggest("team modify red color ", source.clone());
        assert!(suggestions.texts().contains(&"dark_red"), "{suggestions:?}");
        let actions = execute(
            &tree,
            source.clone(),
            &mut received,
            "team modify red color dark_red",
        );
        assert_eq!(
            feedback_text(&actions),
            vec!["Updated the color for team red to dark_red"]
        );
        assert_eq!(source.state.lock().unwrap().teams["red"].color, 4);
        let actions = execute(
            &tree,
            source.clone(),
            &mut received,
            "team modify red color reset",
        );
        assert_eq!(
            feedback_text(&actions),
            vec!["Cleared the color for team red"]
        );
        assert_eq!(source.state.lock().unwrap().teams["red"].color, -1);
        let error = tree
            .execute("team modify red color bogus", source)
            .unwrap_err();
        assert_eq!(error.to_string(), "Unknown color 'bogus'");
    }
}
