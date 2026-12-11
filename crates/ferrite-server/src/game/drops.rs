//! Block drops: vanilla loot tables rolled when a survival player breaks a block.

use ferrite_loot::{LootContext, LootTables};
use ferrite_protocol::packets::play::ItemStack;
use std::sync::OnceLock;

/// Loot tables from the extracted vanilla data, loaded on first use. `None` (no data on this
/// machine, or a load error) means blocks drop nothing.
pub(super) fn tables() -> Option<&'static LootTables> {
    static TABLES: OnceLock<Option<LootTables>> = OnceLock::new();
    TABLES
        .get_or_init(|| {
            let dir = ferrite_protocol::vanilla_generated_dir(Some(std::path::Path::new(env!(
                "CARGO_MANIFEST_DIR"
            ))))
            .join("data/minecraft/loot_table");
            LootTables::load(&dir)
                .inspect_err(|error| tracing::warn!(%error, "block drops disabled: no loot tables"))
                .ok()
        })
        .as_ref()
}

/// What loot functions ask the server: item defaults, and blocks from a world when `/loot` has
/// one. Biomes are not available here, so `location_check` on a biome fails (vanilla would
/// look the biome up).
#[derive(Default)]
pub struct ServerLootHost {
    world: Option<std::sync::Arc<super::anvil::AnvilChunkSource>>,
}

impl std::fmt::Debug for ServerLootHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerLootHost")
            .field("world", &self.world.is_some())
            .finish()
    }
}

impl ServerLootHost {
    /// A host that can also answer `block_at` from `world`.
    pub fn with_world(
        world: Option<std::sync::Arc<super::anvil::AnvilChunkSource>>,
    ) -> std::sync::Arc<dyn ferrite_loot::LootHost> {
        std::sync::Arc::new(Self { world })
    }
}

impl ferrite_loot::LootHost for ServerLootHost {
    fn enchantability(&self, item: &str) -> Option<i32> {
        let id = ferrite_item::item_id(item)?;
        match ferrite_item::default_components(id)?
            .get(&ferrite_item::component_ids::ENCHANTABLE)?
        {
            ferrite_nbt::Tag::Int(value) => Some(*value),
            ferrite_nbt::Tag::Compound(fields) => match fields.get("value") {
                Some(ferrite_nbt::Tag::Int(value)) => Some(*value),
                _ => None,
            },
            _ => None,
        }
    }

    fn max_damage(&self, item: &str) -> Option<i32> {
        ferrite_item::item_defaults_by_name(item)?.max_damage
    }

    fn max_stack_size(&self, item: &str) -> i32 {
        ferrite_item::item_defaults_by_name(item).map_or(64, |defaults| defaults.max_stack_size)
    }

    fn default_component(&self, item: &str, component: &str) -> Option<ferrite_nbt::Tag> {
        let id = ferrite_item::item_id(item)?;
        let component = ferrite_item::component_id(component)?;
        ferrite_item::default_components(id)?.remove(&component)
    }

    fn registry_ids(&self, registry: &str) -> Vec<String> {
        ferrite_data::registries::entries(registry)
            .map(|names| {
                names
                    .iter()
                    .map(|name| {
                        if name.contains(':') {
                            (*name).to_owned()
                        } else {
                            format!("minecraft:{name}")
                        }
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn biome_at(&self, pos: [i32; 3]) -> Option<String> {
        self.world.as_ref()?.biome_name(pos[0], pos[1], pos[2])
    }

    fn block_at(
        &self,
        pos: [i32; 3],
    ) -> Option<(String, std::collections::BTreeMap<String, String>)> {
        let state = self.world.as_ref()?.block(pos[0], pos[1], pos[2])?;
        let (name, props) = ferrite_data::blocks::state(u16::try_from(state).ok()?)?;
        Some((
            name.to_owned(),
            props
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        ))
    }
}

/// The default host (no world), shared.
pub fn default_host() -> std::sync::Arc<dyn ferrite_loot::LootHost> {
    static HOST: OnceLock<std::sync::Arc<dyn ferrite_loot::LootHost>> = OnceLock::new();
    HOST.get_or_init(|| ServerLootHost::with_world(None))
        .clone()
}

/// Rolls a loot table by id for `/loot`: `(namespaced item id, count)` stacks, or `None` when
/// the table does not exist (or the vanilla data is missing).
pub fn roll_table(id: &str, context: &LootContext) -> Option<Vec<(String, i32)>> {
    Some(
        roll_table_stacks(id, context)?
            .into_iter()
            .map(|stack| (stack.item, stack.count))
            .collect(),
    )
}

/// [`roll_table`] keeping the components loot functions attached (such as a shulker box's
/// contents copied from the block entity in `context`).
pub fn roll_table_stacks(id: &str, context: &LootContext) -> Option<Vec<ferrite_loot::LootStack>> {
    let id = if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    };
    let table = tables()?.get(&id)?;
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64);
    let mut rng = ferrite_entity::Rng::new(seed);
    Some(table.roll_stacks(context, &mut LootRng(&mut rng)))
}

/// Loads the loot tables off the tick threads, so the first broken block does not stall its
/// region while they parse.
pub fn preload() {
    std::thread::spawn(|| {
        tables();
    });
}

/// Adapts the entity RNG to loot evaluation.
pub(super) struct LootRng<'a>(pub(super) &'a mut ferrite_entity::Rng);

impl ferrite_loot::Rng for LootRng<'_> {
    fn next_int(&mut self, bound: i32) -> i32 {
        self.0.next_int(bound)
    }

    fn next_float(&mut self) -> f32 {
        self.0.next_f32()
    }
}

/// Vanilla `Tool.isCorrectForDrops`: the first rule that names the block and decides drops.
fn tool_is_correct(item_id: u16, block: &str) -> bool {
    let Some(defaults) = ferrite_item::item_defaults(item_id) else {
        return false;
    };
    let tool_id = ferrite_item::component_ids::TOOL;
    let Some(tag) = defaults.components().remove(&tool_id) else {
        return false;
    };
    let ferrite_item::Component::Tool(tool) = ferrite_item::Component::from_nbt(tool_id, &tag)
    else {
        return false;
    };
    tool.rules
        .iter()
        .filter_map(|rule| rule.correct_for_drops.map(|correct| (rule, correct)))
        .find(|(rule, _)| match rule.blocks.strip_prefix('#') {
            Some(tag) => ferrite_data::tags::contains("block", tag, block),
            None => rule.blocks.split(',').any(|b| {
                b.trim().strip_prefix("minecraft:").unwrap_or(b.trim())
                    == block.strip_prefix("minecraft:").unwrap_or(block)
            }),
        })
        .is_some_and(|(_, correct)| correct)
}

/// Rolls the loot table of `state` broken with `tool`; `None` when the block has no table or
/// the tool is not correct for it. `block_entity` is what the broken block entity writes onto
/// its item, for `copy_components`.
fn roll_block(
    state: u16,
    tool: &ferrite_item::ItemStack,
    rng: &mut ferrite_entity::Rng,
    block_entity: &std::collections::BTreeMap<String, ferrite_nbt::Tag>,
) -> Vec<ferrite_loot::LootStack> {
    if usize::from(state) >= ferrite_data::blocks::STATE_COUNT {
        return Vec::new();
    }
    let Some((name, props)) = ferrite_data::blocks::state(state) else {
        return Vec::new();
    };
    if ferrite_data::block_props::get(state).requires_correct_tool
        && (tool.count <= 0 || !tool_is_correct(tool.item, name))
    {
        return Vec::new();
    }
    let Some(table) = tables().and_then(|t| {
        t.get(&format!(
            "minecraft:blocks/{}",
            name.strip_prefix("minecraft:").unwrap_or(name)
        ))
    }) else {
        return Vec::new();
    };
    // Vanilla `LootContextParams.TOOL`: the item's enchantments feed `match_tool` predicates
    // (silk touch) and `apply_bonus` (fortune).
    let mut tool_enchantments = std::collections::BTreeMap::new();
    let mut fortune = 0;
    if let Some(ferrite_item::Component::Enchantments(enchantments)) = tool
        .components
        .get(ferrite_item::component_ids::ENCHANTMENTS)
    {
        for (name, level) in &enchantments.levels {
            tool_enchantments.insert(name.clone(), *level);
        }
        fortune = enchantments.level("minecraft:fortune").unwrap_or(0);
    }
    let context = LootContext {
        tool: (tool.count > 0)
            .then(|| ferrite_item::item_name(tool.item))
            .flatten()
            .map(str::to_owned),
        tool_enchantments,
        fortune,
        block: Some(name.to_owned()),
        block_state: props
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
        block_entity_components: block_entity.clone(),
        host: Some(default_host()),
        ..LootContext::default()
    };
    table.roll_stacks(&context, &mut LootRng(rng))
}

/// What breaking `state` with `tool` drops (vanilla `Block.getDrops`, only when the player
/// `hasCorrectToolForDrops`), as plain id and count stacks. The game itself uses
/// [`block_drop_stacks`], which keeps components; this is the plain form the tests compare.
#[cfg(test)]
pub fn block_drops(
    state: u16,
    tool: &ferrite_item::ItemStack,
    rng: &mut ferrite_entity::Rng,
) -> Vec<ItemStack> {
    roll_block(state, tool, rng, &Default::default())
        .into_iter()
        .filter_map(|stack| {
            let item_id = ferrite_data::registries::id("minecraft:item", &stack.item)?;
            (stack.count > 0).then_some(ItemStack {
                count: stack.count,
                item_id,
            })
        })
        .collect()
}

fn loot_stack_to_item(rolled: ferrite_loot::LootStack) -> Option<ferrite_item::ItemStack> {
    let item = ferrite_item::item_id(&rolled.item)?;
    if rolled.count <= 0 {
        return None;
    }
    let mut stack = ferrite_item::ItemStack::with_count(item, rolled.count);
    for (name, tag) in &rolled.components {
        if let Some(id) = ferrite_item::component_id(name) {
            stack
                .components
                .insert(id, ferrite_item::Component::from_nbt(id, tag));
        }
    }
    Some(stack)
}

/// [`block_drops`] with the components a loot table copied from the broken block entity, such
/// as a shulker box's contents, name and lock.
pub fn block_drop_stacks(
    state: u16,
    tool: &ferrite_item::ItemStack,
    rng: &mut ferrite_entity::Rng,
    block_entity: &std::collections::BTreeMap<String, ferrite_nbt::Tag>,
) -> Vec<ferrite_item::ItemStack> {
    roll_block(state, tool, rng, block_entity)
        .into_iter()
        .filter_map(loot_stack_to_item)
        .collect()
}

/// The experience a player gets for breaking `state` with `tool` (vanilla
/// `Block.spawnAfterBreak` -> `popExperience`): coal ore 0-2, nether gold ore 0-1, diamond and
/// emerald ore 3-7, lapis and nether quartz ore 2-5, redstone ore 1-5, a spawner 15-43, sculk
/// 1 and the sculk catalyst, sensors and shrieker 5. Nothing without the correct tool for
/// drops, and Silk Touch's `minecraft:block_experience` effect sets it to 0.
pub fn block_experience(
    state: u16,
    tool: &ferrite_item::ItemStack,
    rng: &mut ferrite_entity::Rng,
) -> i32 {
    if usize::from(state) >= ferrite_data::blocks::STATE_COUNT {
        return 0;
    }
    let Some((name, _)) = ferrite_data::blocks::state(state) else {
        return 0;
    };
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    let mut uniform = |low: i32, high: i32| low + rng.next_int(high - low + 1);
    let xp = match name {
        "coal_ore" | "deepslate_coal_ore" => uniform(0, 2),
        "nether_gold_ore" => uniform(0, 1),
        "diamond_ore" | "deepslate_diamond_ore" | "emerald_ore" | "deepslate_emerald_ore" => {
            uniform(3, 7)
        }
        "lapis_ore" | "deepslate_lapis_ore" | "nether_quartz_ore" => uniform(2, 5),
        "redstone_ore" | "deepslate_redstone_ore" => uniform(1, 5),
        "spawner" => 15 + uniform(0, 14) + uniform(0, 14),
        "sculk" => 1,
        "sculk_catalyst" | "sculk_sensor" | "calibrated_sculk_sensor" | "sculk_shrieker" => 5,
        _ => return 0,
    };
    if ferrite_data::block_props::get(state).requires_correct_tool
        && (tool.count <= 0 || !tool_is_correct(tool.item, name))
    {
        return 0;
    }
    if ferrite_entity::combat::enchantment_level(tool, "minecraft:silk_touch") > 0 {
        return 0;
    }
    xp
}

/// Rolls a mob's entity loot table with a player credited for the kill (vanilla
/// `LivingEntity.dropFromLootTable`), for example leather and beef for a cow.
#[cfg(test)]
pub fn mob_drops(
    kind: ferrite_entity::mob::MobKind,
    rng: &mut ferrite_entity::Rng,
) -> Vec<ItemStack> {
    mob_drops_by(kind, rng, Some(uuid::Uuid::nil()), false)
}

#[cfg(test)]
/// [`mob_drops`] for a kill by `killer` (a player, with their held weapon's looting and
/// enchantments) or no player at all, of a mob that is `burning`.
pub fn mob_drops_by(
    kind: ferrite_entity::mob::MobKind,
    rng: &mut ferrite_entity::Rng,
    killer: Option<uuid::Uuid>,
    burning: bool,
) -> Vec<ItemStack> {
    mob_drops_with(kind, rng, killer, burning, &[])
}

/// Looting enchantment level of `killer`'s main-hand weapon from `HELD_TOOLS` (0 when absent).
pub fn killer_looting(killer: Option<uuid::Uuid>) -> i32 {
    killer
        .and_then(|uuid| {
            super::commands_loot::HELD_TOOLS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&uuid)
                .and_then(|hands| hands[0].as_ref().map(|held| held.looting))
        })
        .unwrap_or(0)
}

/// Whether `stack` carries `minecraft:vanishing_curse` (`EnchantmentEffectComponents.PREVENT_EQUIPMENT_DROP`).
fn has_vanishing_curse(stack: &ferrite_item::ItemStack) -> bool {
    matches!(
        stack.effective_component(ferrite_item::component_ids::ENCHANTMENTS),
        Some(ferrite_item::Component::Enchantments(enchantments))
            if enchantments.level("minecraft:vanishing_curse").unwrap_or(0) > 0
    )
}

/// Rolls a mob's equipped slots against its per-slot drop chances, applying vanilla 26.3
/// `minecraft:looting` (`+0.01` per level from `looting.json`) and `minecraft:vanishing_curse`
/// suppression (`Mob.dropCustomDeathLoot`).
///
/// Equine `Body` and `Saddle` slots are skipped when `skip_equine_gear` is `true` because
/// `equine_chest::gear` drops them unconditionally.
pub fn roll_equipment_drops(
    store: &ferrite_entity::EntityStore,
    key: ferrite_entity::EntityKey,
    killer: Option<uuid::Uuid>,
    looting: i32,
    skip_equine_gear: bool,
    rng: &mut ferrite_entity::Rng,
) -> Vec<ferrite_item::ItemStack> {
    let killed_by_player = killer.is_some();
    let mut dropped = Vec::new();
    for slot in ferrite_entity::EquipmentSlot::ALL {
        if skip_equine_gear
            && matches!(
                slot,
                ferrite_entity::EquipmentSlot::Body | ferrite_entity::EquipmentSlot::Saddle
            )
        {
            continue;
        }
        let Some(base_chance) = ferrite_entity::mob::drop_chance(store, key, slot) else {
            continue;
        };
        let chance = ferrite_entity::equipment::effective_drop_chance(
            base_chance,
            killed_by_player,
            looting,
        );
        if chance > 0.0
            && let Some(stack) = ferrite_entity::mob::equipment_stack(store, key, slot)
            && !stack.is_empty()
            && !has_vanishing_curse(&stack)
            && rng.next_f32() < chance
        {
            dropped.push(stack);
        }
    }
    dropped
}

/// What a mob died of, for the loot tables' `damage_source_properties` and `vehicle` conditions.
/// Entity types are bare names (`skeleton`, `fireball`); `attacker` may also be `player`.
#[derive(Debug, Clone, Default)]
pub struct DeathCause {
    /// Namespaced damage type; empty means `minecraft:generic`.
    pub damage_type: String,
    /// The entity responsible (`DamageSource.getEntity`).
    pub attacker: Option<String>,
    /// The entity that dealt the damage (`getDirectEntity`).
    pub direct: Option<String>,
    /// What the dying mob was riding.
    pub vehicle: Option<String>,
}

/// [`mob_drops_by`] for a mob whose loot table reads more facts about it, such as a sheep's
/// colour (`components/minecraft:sheep/color`) and `type_specific/sheep/sheared`.
#[cfg(test)]
pub fn mob_drops_with(
    kind: ferrite_entity::mob::MobKind,
    rng: &mut ferrite_entity::Rng,
    killer: Option<uuid::Uuid>,
    burning: bool,
    properties: &[(String, String)],
) -> Vec<ItemStack> {
    mob_drops_caused(
        kind,
        rng,
        killer,
        burning,
        properties,
        &DeathCause::default(),
    )
}

/// [`mob_drops_with`] knowing the damage source: a recorded attacker or direct entity replaces
/// the default (the credited player), so `entities/creeper` can see a skeleton's arrow and
/// `entities/ghast` a player-owned fireball. `killed_by_player` and looting still follow
/// `killer` alone, so a death nobody credited never drops player-only loot.
pub fn mob_drops_caused(
    kind: ferrite_entity::mob::MobKind,
    rng: &mut ferrite_entity::Rng,
    killer: Option<uuid::Uuid>,
    burning: bool,
    properties: &[(String, String)],
    cause: &DeathCause,
) -> Vec<ItemStack> {
    let Some(table) = tables().and_then(|tables| tables.get(kind.loot_table())) else {
        return Vec::new();
    };
    let weapon = killer.and_then(|uuid| {
        super::commands_loot::HELD_TOOLS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&uuid)
            .and_then(|hands| hands[0].clone())
    });
    let player = ferrite_loot::EntityFacts {
        entity_type: "minecraft:player".to_owned(),
        mainhand: weapon
            .as_ref()
            .map(|held| (held.item.clone(), held.tool_enchantments.clone())),
        ..Default::default()
    };
    // The credited player is the default attacker; a recorded source overrides it.
    let facts_of = |name: &str| {
        if name == "player" {
            player.clone()
        } else {
            ferrite_loot::EntityFacts {
                entity_type: format!("minecraft:{name}"),
                ..Default::default()
            }
        }
    };
    let default_player = killer.map(|_| player.clone());
    let default_damage = if killer.is_some() && cause.damage_type.is_empty() {
        "minecraft:player_attack"
    } else {
        "minecraft:generic"
    };
    let context = LootContext {
        killed_by_player: killer.is_some(),
        looting: weapon.as_ref().map_or(0, |held| held.looting),
        this_entity: Some(ferrite_loot::EntityFacts {
            entity_type: format!("minecraft:{}", kind.name().trim_start_matches("minecraft:")),
            on_fire: burning,
            properties: properties.iter().cloned().collect(),
            vehicle: cause.vehicle.as_deref().map(|vehicle| {
                Box::new(ferrite_loot::EntityFacts {
                    entity_type: format!("minecraft:{vehicle}"),
                    ..Default::default()
                })
            }),
            ..Default::default()
        }),
        damage_source: Some(ferrite_loot::DamageFacts {
            damage_type: if cause.damage_type.is_empty() {
                default_damage.to_owned()
            } else {
                cause.damage_type.clone()
            },
            source_entity: cause
                .attacker
                .as_deref()
                .map(facts_of)
                .or_else(|| default_player.clone()),
            direct_entity: cause.direct.as_deref().map(facts_of).or(default_player),
        }),
        host: Some(default_host()),
        ..LootContext::default()
    };
    table
        .roll(&context, &mut LootRng(rng))
        .into_iter()
        .filter_map(|(item, count)| {
            let item_id = ferrite_data::registries::id("minecraft:item", &item)?;
            (count > 0).then_some(ItemStack { count, item_id })
        })
        .collect()
}

/// The loot facts of a slime or magma cube: `minecraft:type_specific/cube_mob` `size`, which the
/// `entities/slime` (size 1 only) and `entities/magma_cube` (size 2 and up) tables test.
pub fn cube_mob_properties(size: u8) -> Vec<(String, String)> {
    vec![("type_specific/cube_mob/size".to_owned(), size.to_string())]
}

/// The loot facts of a raider: `minecraft:type_specific/raider` `is_captain`, which
/// `entities/pillager` tests before dropping its ominous bottle.
pub fn raider_properties(captain: bool) -> Vec<(String, String)> {
    vec![(
        "type_specific/raider/is_captain".to_owned(),
        captain.to_string(),
    )]
}

/// Rolls a shearing loot table for an entity with `properties`.
fn shearing_table_drops(
    table_name: &str,
    entity_type: &str,
    properties: &[(String, String)],
    rng: &mut ferrite_entity::Rng,
) -> Vec<ferrite_item::ItemStack> {
    let Some(table) = tables().and_then(|tables| tables.get(table_name)) else {
        return Vec::new();
    };
    let context = LootContext {
        this_entity: Some(ferrite_loot::EntityFacts {
            entity_type: entity_type.to_owned(),
            properties: properties.iter().cloned().collect(),
            ..Default::default()
        }),
        host: Some(default_host()),
        ..LootContext::default()
    };
    table
        .roll(&context, &mut LootRng(rng))
        .into_iter()
        .filter_map(|(item, count)| {
            let id = ferrite_item::item_id(&item)?;
            (count > 0).then(|| ferrite_item::ItemStack::with_count(id, count))
        })
        .collect()
}

/// Rolls the `shearing/sheep` loot table for a sheep with `properties` (see
/// `ferrite_entity::sheep::loot_properties`): one to three wool of its colour.
pub fn shearing_drops(
    properties: &[(String, String)],
    rng: &mut ferrite_entity::Rng,
) -> Vec<ferrite_item::ItemStack> {
    shearing_table_drops(
        "minecraft:shearing/sheep",
        "minecraft:sheep",
        properties,
        rng,
    )
}

/// Rolls `shearing/snow_golem` (one carved pumpkin) after a snow golem is sheared.
pub fn snow_golem_shearing_drops(rng: &mut ferrite_entity::Rng) -> Vec<ferrite_item::ItemStack> {
    shearing_table_drops(
        "minecraft:shearing/snow_golem",
        "minecraft:snow_golem",
        &[],
        rng,
    )
}

/// Rolls the shearing drops for a red (`brown == false`) or brown (`brown == true`) mooshroom
/// (`minecraft:shearing/mooshroom/red` or `minecraft:shearing/mooshroom/brown`).
pub fn mooshroom_shearing_drops(
    brown: bool,
    rng: &mut ferrite_entity::Rng,
) -> Vec<ferrite_item::ItemStack> {
    let table = if brown {
        "minecraft:shearing/mooshroom/brown"
    } else {
        "minecraft:shearing/mooshroom/red"
    };
    shearing_table_drops(table, "minecraft:mooshroom", &[], rng)
}

/// Rolls the fishing table (`gameplay/fishing`) for a rod. The context's luck is the hook's
/// Luck of the Sea level plus the player's luck attribute (`FishingHook.retrieve`), and the hook
/// is the `this` entity, so the treasure branch's `fishing_hook.in_open_water` predicate is
/// really evaluated. Empty when the loot data is missing.
pub fn fishing_catch(
    rod: &ferrite_item::ItemStack,
    open_water: bool,
    luck: f32,
    rng: &mut ferrite_entity::Rng,
) -> Vec<ItemStack> {
    let Some(table) = tables().and_then(|tables| tables.get("minecraft:gameplay/fishing")) else {
        return Vec::new();
    };
    let mut hook = ferrite_loot::EntityFacts {
        entity_type: "minecraft:fishing_bobber".to_owned(),
        ..Default::default()
    };
    hook.properties.insert(
        "type_specific/fishing_hook/in_open_water".to_owned(),
        open_water.to_string(),
    );
    let context = LootContext {
        tool: rod.name().map(str::to_owned),
        luck,
        this_entity: Some(hook),
        host: Some(default_host()),
        ..LootContext::default()
    };
    table
        .roll(&context, &mut LootRng(rng))
        .into_iter()
        .filter_map(|(item, count)| {
            let item_id = ferrite_data::registries::id("minecraft:item", &item)?;
            (count > 0).then_some(ItemStack { count, item_id })
        })
        .collect()
}

/// The Luck of the Sea level of a fishing rod (`fishing_luck_bonus`).
pub fn rod_luck_of_the_sea(rod: &ferrite_item::ItemStack) -> i32 {
    match rod.effective_component(ferrite_item::component_ids::ENCHANTMENTS) {
        Some(ferrite_item::Component::Enchantments(enchantments)) => {
            enchantments.level("minecraft:luck_of_the_sea").unwrap_or(0)
        }
        _ => 0,
    }
}

/// Rolls the piglin bartering loot table (`minecraft:gameplay/piglin_bartering`) and preserves
/// components such as `soul_speed` enchantments and `fire_resistance`/`water` potion contents.
pub fn piglin_barter(rng: &mut ferrite_entity::Rng) -> Vec<ferrite_item::ItemStack> {
    let Some(table) =
        tables().and_then(|tables| tables.get(ferrite_entity::piglin::BARTER_LOOT_TABLE))
    else {
        return Vec::new();
    };
    let context = LootContext {
        this_entity: Some(ferrite_loot::EntityFacts {
            entity_type: "minecraft:piglin".to_owned(),
            ..Default::default()
        }),
        host: Some(default_host()),
        ..LootContext::default()
    };
    table
        .roll_stacks(&context, &mut LootRng(rng))
        .into_iter()
        .filter_map(loot_stack_to_item)
        .collect()
}

/// Rolls a hero-of-the-village gift table (`GiveGiftToHero`), with the villager as the entity.
pub fn villager_gift(
    table_id: &str,
    rng: &mut ferrite_entity::Rng,
) -> Vec<ferrite_item::ItemStack> {
    let Some(table) = tables().and_then(|tables| tables.get(table_id)) else {
        return Vec::new();
    };
    let context = LootContext {
        this_entity: Some(ferrite_loot::EntityFacts {
            entity_type: "minecraft:villager".to_owned(),
            ..Default::default()
        }),
        host: Some(default_host()),
        ..LootContext::default()
    };
    table
        .roll_stacks(&context, &mut LootRng(rng))
        .into_iter()
        .filter_map(loot_stack_to_item)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item_id(name: &str) -> i32 {
        ferrite_data::registries::id("minecraft:item", name).unwrap()
    }

    fn sheep_facts(color: &str, sheared: bool) -> Vec<(String, String)> {
        vec![
            (
                "components/minecraft:sheep/color".to_owned(),
                color.to_owned(),
            ),
            (
                "type_specific/sheep/sheared".to_owned(),
                sheared.to_string(),
            ),
        ]
    }

    #[test]
    fn shearing_a_sheep_rolls_one_to_three_wool_of_its_colour() {
        if tables().is_none() {
            return;
        }
        let mut rng = ferrite_entity::Rng::new(4);
        let wool = ferrite_item::item_id("minecraft:blue_wool").unwrap();
        let mut counts = std::collections::BTreeSet::new();
        for _ in 0..60 {
            let drops = shearing_drops(&sheep_facts("blue", false), &mut rng);
            let total: i32 = drops
                .iter()
                .inspect(|stack| assert_eq!(stack.item, wool, "wrong colour"))
                .map(|stack| stack.count)
                .sum();
            counts.insert(total);
        }
        assert_eq!(counts, [1, 2, 3].into_iter().collect());
    }

    #[test]
    fn a_dead_sheep_drops_wool_of_its_colour_and_a_sheared_one_none() {
        if tables().is_none() {
            return;
        }
        let mut rng = ferrite_entity::Rng::new(4);
        let kind = ferrite_entity::mob::MobKind::Sheep;
        let player = Some(uuid::Uuid::from_u128(1));
        let red = item_id("minecraft:red_wool");
        let wool_of = |facts: &[(String, String)], rng: &mut ferrite_entity::Rng| {
            (0..30)
                .flat_map(|_| mob_drops_with(kind, rng, player, false, facts))
                .filter(|stack| stack.item_id == red)
                .count()
        };
        assert!(wool_of(&sheep_facts("red", false), &mut rng) > 0);
        assert_eq!(wool_of(&sheep_facts("red", true), &mut rng), 0);
        assert_eq!(wool_of(&sheep_facts("blue", false), &mut rng), 0);
    }

    #[test]
    fn a_burning_cow_drops_cooked_beef_and_a_cold_one_raw_beef() {
        if tables().is_none() {
            return;
        }
        let mut rng = ferrite_entity::Rng::new(9);
        let kind = ferrite_entity::mob::MobKind::Cow;
        let player = Some(uuid::Uuid::from_u128(1));
        let mut ids = |burning| -> std::collections::BTreeSet<i32> {
            (0..40)
                .flat_map(|_| mob_drops_by(kind, &mut rng, player, burning))
                .map(|stack| stack.item_id)
                .collect()
        };
        let cold = ids(false);
        assert!(
            cold.contains(&item_id("minecraft:beef"))
                && !cold.contains(&item_id("minecraft:cooked_beef"))
        );
        let burning = ids(true);
        assert!(
            burning.contains(&item_id("minecraft:cooked_beef"))
                && !burning.contains(&item_id("minecraft:beef"))
        );
    }

    #[test]
    fn a_mob_with_no_credited_player_skips_the_player_only_pools() {
        if tables().is_none() {
            return;
        }
        let mut rng = ferrite_entity::Rng::new(4);
        let kind = ferrite_entity::mob::MobKind::Spider;
        let rod = item_id("minecraft:spider_eye");
        let by_player = (0..60)
            .flat_map(|_| mob_drops_by(kind, &mut rng, Some(uuid::Uuid::from_u128(1)), false))
            .any(|stack| stack.item_id == rod);
        let alone = (0..60)
            .flat_map(|_| mob_drops_by(kind, &mut rng, None, false))
            .any(|stack| stack.item_id == rod);
        assert!(by_player && !alone);
    }

    #[test]
    fn luck_of_the_sea_shifts_a_catch_towards_treasure() {
        if tables().is_none() {
            return;
        }
        let plain = ferrite_item::ItemStack::from_name("minecraft:fishing_rod").unwrap();
        let mut lucky = plain.clone();
        let mut enchantments = ferrite_item::Enchantments::default();
        enchantments.set("minecraft:luck_of_the_sea".to_owned(), 3);
        lucky.components.insert(
            ferrite_item::component_ids::ENCHANTMENTS,
            ferrite_item::Component::Enchantments(enchantments),
        );
        let treasure = [
            item_id("minecraft:saddle"),
            item_id("minecraft:name_tag"),
            item_id("minecraft:nautilus_shell"),
        ];
        let count = |rod: &ferrite_item::ItemStack| {
            let mut rng = ferrite_entity::Rng::new(77);
            (0..3000)
                .flat_map(|_| fishing_catch(rod, true, rod_luck_of_the_sea(rod) as f32, &mut rng))
                .filter(|stack| treasure.contains(&stack.item_id))
                .count()
        };
        let (base, with_luck) = (count(&plain), count(&lucky));
        assert!(with_luck > base, "treasure {base} -> {with_luck}");
        assert_eq!(rod_luck_of_the_sea(&lucky), 3);
        // Outside open water the treasure branch's `in_open_water` predicate fails.
        let mut rng = ferrite_entity::Rng::new(77);
        let closed = (0..3000)
            .flat_map(|_| fishing_catch(&lucky, false, 3.0, &mut rng))
            .filter(|stack| treasure.contains(&stack.item_id))
            .count();
        assert_eq!(closed, 0, "no treasure outside open water");
    }

    /// Every shipped table rolls under the server host, and the components its functions attach
    /// survive the conversion to item stacks (enchantments stay readable as typed components).
    #[test]
    fn every_shipped_table_rolls_with_the_server_host() {
        let Some(tables) = tables() else { return };
        assert_eq!(tables.unsupported(), Vec::<String>::new());
        let context = LootContext {
            killed_by_player: true,
            looting: 1,
            host: Some(default_host()),
            ..LootContext::default()
        };
        let mut enchanted = 0;
        for id in tables.ids().map(str::to_owned).collect::<Vec<_>>() {
            let mut rng = ferrite_entity::Rng::new(id.len() as u64);
            for stack in tables
                .get(&id)
                .unwrap()
                .roll_stacks(&context, &mut LootRng(&mut rng))
            {
                assert!(
                    ferrite_item::item_id(&stack.item).is_some(),
                    "{id}: unknown item {}",
                    stack.item
                );
                if stack.components.contains_key("minecraft:enchantments")
                    || stack
                        .components
                        .contains_key("minecraft:stored_enchantments")
                {
                    enchanted += 1;
                }
            }
        }
        assert!(enchanted > 0, "no table enchanted anything");
    }

    #[tokio::test]
    async fn an_exploration_map_without_a_structure_search_stays_unchanged() {
        use ferrite_loot::LootHost;
        let destinations = ["minecraft:buried_treasure".to_owned()];
        // No world at all, and no vanilla terrain behind a world: nothing is found, so the
        // stack is left as it is, like vanilla's "no structure found".
        assert!(
            ServerLootHost::default()
                .exploration_map([0.0; 3], &destinations, "minecraft:red_x", 1, false)
                .is_none()
        );
        let world = crate::game::anvil::AnvilChunkSource::new_memory();
        let host = ServerLootHost { world: Some(world) };
        assert!(
            host.exploration_map([0.0; 3], &destinations, "minecraft:red_x", 1, false)
                .is_none()
        );
    }

    #[test]
    fn the_server_host_reads_item_defaults() {
        use ferrite_loot::LootHost;
        let host = ServerLootHost::default();
        assert_eq!(host.enchantability("minecraft:iron_pickaxe"), Some(14));
        assert_eq!(host.enchantability("minecraft:stone"), None);
        assert_eq!(host.max_damage("minecraft:diamond_sword"), Some(1561));
        assert_eq!(host.max_stack_size("minecraft:diamond_sword"), 1);
        assert_eq!(host.max_stack_size("minecraft:stone"), 64);
    }

    #[test]
    fn the_fishing_table_yields_items_for_a_rod() {
        let rod = ferrite_item::ItemStack::from_name("minecraft:fishing_rod").unwrap();
        let mut rng = ferrite_entity::Rng::new(3);
        for _ in 0..20 {
            let catch = fishing_catch(&rod, true, 0.0, &mut rng);
            assert!(!catch.is_empty(), "every roll catches something");
            assert!(catch.iter().all(|stack| stack.count > 0));
        }
    }

    fn tool(name: &str) -> ferrite_item::ItemStack {
        ferrite_item::ItemStack::from_name(name).unwrap()
    }

    fn drop_stack(name: &str) -> ItemStack {
        ItemStack {
            count: 1,
            item_id: ferrite_data::registries::id("minecraft:item", name).unwrap(),
        }
    }

    #[test]
    fn blocks_drop_their_loot_with_the_right_tool() {
        let mut rng = ferrite_entity::Rng::new(4);
        let empty = ferrite_item::ItemStack::empty();
        let grass = ferrite_data::blocks::default_state("grass_block").unwrap();
        assert_eq!(
            block_drops(grass, &empty, &mut rng),
            [drop_stack("minecraft:dirt")]
        );
        let stone = ferrite_data::blocks::default_state("stone").unwrap();
        // Stone needs a pickaxe.
        assert!(block_drops(stone, &empty, &mut rng).is_empty());
        assert!(block_drops(stone, &tool("minecraft:wooden_shovel"), &mut rng).is_empty());
        assert_eq!(
            block_drops(stone, &tool("minecraft:wooden_pickaxe"), &mut rng),
            [drop_stack("minecraft:cobblestone")]
        );
        // Iron ore needs at least a stone pickaxe.
        let ore = ferrite_data::blocks::default_state("iron_ore").unwrap();
        assert!(block_drops(ore, &tool("minecraft:wooden_pickaxe"), &mut rng).is_empty());
        assert_eq!(
            block_drops(ore, &tool("minecraft:stone_pickaxe"), &mut rng),
            [drop_stack("minecraft:raw_iron")]
        );
        // Enchantment-free silk touch: the loot table's `match_tool` sees the tool's
        // `minecraft:silk_touch` component and keeps the block itself.
        let mut silk = tool("minecraft:stone_pickaxe");
        let mut enchantments = ferrite_item::Enchantments::new();
        enchantments.set("minecraft:silk_touch", 1);
        silk.components.insert(
            ferrite_item::component_ids::ENCHANTMENTS,
            ferrite_item::Component::Enchantments(enchantments),
        );
        assert_eq!(
            block_drops(ore, &silk, &mut rng),
            [drop_stack("minecraft:iron_ore")]
        );
        assert_eq!(
            block_drops(stone, &silk, &mut rng),
            [drop_stack("minecraft:stone")]
        );
        assert!(block_drops(0, &empty, &mut rng).is_empty());
    }

    /// Vanilla `DropExperienceBlock`: ores give experience to a correct tool, Silk Touch and a
    /// wrong tool give none.
    #[test]
    fn mining_an_ore_with_the_right_tool_gives_its_vanilla_experience() {
        let tool = |name: &str| ferrite_item::ItemStack::from_name(name).expect("vanilla item");
        let state = |name: &str| ferrite_data::blocks::default_state(name).expect(name);
        let mut rng = ferrite_entity::Rng::new(8);
        let iron = tool("minecraft:iron_pickaxe");
        let mut seen = |block: &str, low: i32, high: i32| {
            let mut counts = std::collections::BTreeSet::new();
            for _ in 0..400 {
                counts.insert(block_experience(state(block), &iron, &mut rng));
            }
            assert_eq!(counts.first(), Some(&low), "{block} {counts:?}");
            assert_eq!(counts.last(), Some(&high), "{block} {counts:?}");
        };
        seen("coal_ore", 0, 2);
        seen("deepslate_diamond_ore", 3, 7);
        seen("emerald_ore", 3, 7);
        seen("lapis_ore", 2, 5);
        seen("nether_quartz_ore", 2, 5);
        seen("redstone_ore", 1, 5);
        seen("nether_gold_ore", 0, 1);
        let mut rng = ferrite_entity::Rng::new(8);
        let spawner = (0..400)
            .map(|_| block_experience(state("spawner"), &iron, &mut rng))
            .collect::<Vec<_>>();
        assert!(
            spawner.iter().all(|xp| (15..=43).contains(xp)),
            "{spawner:?}"
        );
        assert_eq!(block_experience(state("sculk"), &iron, &mut rng), 1);
        assert_eq!(
            block_experience(state("sculk_shrieker"), &iron, &mut rng),
            5
        );
        // A wooden pickaxe cannot harvest diamond ore, so nothing drops, XP included.
        let wooden = tool("minecraft:wooden_pickaxe");
        assert_eq!(block_experience(state("diamond_ore"), &wooden, &mut rng), 0);
        // Silk Touch sets `block_experience` to 0.
        let mut silk = iron.clone();
        let mut enchantments = ferrite_item::Enchantments::new();
        enchantments.set("minecraft:silk_touch", 1);
        silk.components.insert(
            ferrite_item::component_ids::ENCHANTMENTS,
            ferrite_item::Component::Enchantments(enchantments),
        );
        assert_eq!(block_experience(state("diamond_ore"), &silk, &mut rng), 0);
        // Plain blocks give none.
        assert_eq!(block_experience(state("stone"), &iron, &mut rng), 0);
        assert_eq!(block_experience(0, &iron, &mut rng), 0);
    }

    /// Regression: the cube size was never handed to the loot context, so no slime ever dropped
    /// a slime ball (`entities/slime` needs size 1) nor a magma cube magma cream (size 2+).
    #[test]
    fn slimes_and_magma_cubes_drop_by_size() {
        use ferrite_entity::mob::MobKind;
        if tables().is_none() {
            return;
        }
        let mut rng = ferrite_entity::Rng::new(6);
        let total = |kind: MobKind, size: u8, rng: &mut ferrite_entity::Rng, item: &str| -> i32 {
            let id = item_id(item);
            (0..200)
                .flat_map(|_| mob_drops_with(kind, rng, None, false, &cube_mob_properties(size)))
                .filter(|stack| stack.item_id == id)
                .map(|stack| stack.count)
                .sum()
        };
        assert!(total(MobKind::Slime, 1, &mut rng, "minecraft:slime_ball") > 0);
        assert_eq!(
            total(MobKind::Slime, 2, &mut rng, "minecraft:slime_ball"),
            0
        );
        assert!(total(MobKind::MagmaCube, 2, &mut rng, "minecraft:magma_cream") > 0);
        assert_eq!(
            total(MobKind::MagmaCube, 1, &mut rng, "minecraft:magma_cream"),
            0
        );
    }

    /// Regression: the raider facts were never provided, so a patrol captain (the pillager
    /// wearing the ominous banner) never dropped the ominous bottle `entities/pillager` gives.
    #[test]
    fn a_pillager_captain_drops_an_ominous_bottle() {
        use ferrite_entity::mob::MobKind;
        if tables().is_none() {
            return;
        }
        let mut rng = ferrite_entity::Rng::new(2);
        let bottle = item_id("minecraft:ominous_bottle");
        let drops = mob_drops_with(
            MobKind::Pillager,
            &mut rng,
            None,
            false,
            &raider_properties(true),
        );
        assert!(
            drops.iter().any(|stack| stack.item_id == bottle),
            "{drops:?}"
        );
        let plain = mob_drops_with(
            MobKind::Pillager,
            &mut rng,
            None,
            false,
            &raider_properties(false),
        );
        assert!(plain.iter().all(|stack| stack.item_id != bottle));
    }

    fn cause(damage: &str, attacker: Option<&str>, direct: Option<&str>) -> DeathCause {
        DeathCause {
            damage_type: damage.to_owned(),
            attacker: attacker.map(str::to_owned),
            direct: direct.map(str::to_owned),
            vehicle: None,
        }
    }

    fn drops_of(
        kind: ferrite_entity::mob::MobKind,
        killer: Option<uuid::Uuid>,
        cause: &DeathCause,
    ) -> Vec<ItemStack> {
        let mut rng = ferrite_entity::Rng::new(5);
        mob_drops_caused(kind, &mut rng, killer, false, &[], cause)
    }

    /// Vanilla `entities/creeper`: a creeper whose attacker is in `#minecraft:skeletons`
    /// (skeleton, stray, bogged) drops a `#minecraft:creeper_drop_music_discs` disc; any other
    /// attacker, or none, does not.
    #[test]
    fn a_creeper_killed_by_a_skeleton_drops_a_music_disc() {
        use ferrite_entity::mob::MobKind;
        if tables().is_none() {
            return;
        }
        let is_disc = |drops: &[ItemStack]| {
            drops.iter().any(|stack| {
                ferrite_item::item_name(stack.item_id as u16)
                    .is_some_and(|name| name.contains("music_disc"))
            })
        };
        for shooter in ["skeleton", "stray", "bogged"] {
            let drops = drops_of(
                MobKind::Creeper,
                None,
                &cause("minecraft:arrow", Some(shooter), Some("arrow")),
            );
            assert!(is_disc(&drops), "{shooter}: {drops:?}");
        }
        let zombie = drops_of(
            MobKind::Creeper,
            None,
            &cause("minecraft:mob_attack", Some("zombie"), Some("zombie")),
        );
        assert!(!is_disc(&zombie), "{zombie:?}");
        assert!(!is_disc(&drops_of(
            MobKind::Creeper,
            None,
            &DeathCause::default()
        )));
    }

    /// Vanilla `entities/turtle`: the bowl needs a damage type in `#minecraft:is_lightning`.
    #[test]
    fn a_turtle_killed_by_lightning_drops_a_bowl() {
        use ferrite_entity::mob::MobKind;
        if tables().is_none() {
            return;
        }
        let bowl = item_id("minecraft:bowl");
        let struck = drops_of(
            MobKind::Turtle,
            None,
            &cause("minecraft:lightning_bolt", None, Some("lightning_bolt")),
        );
        assert!(
            struck.iter().any(|stack| stack.item_id == bowl),
            "{struck:?}"
        );
        let other = drops_of(MobKind::Turtle, None, &DeathCause::default());
        assert!(other.iter().all(|stack| stack.item_id != bowl));
    }

    /// Vanilla `entities/ghast`: the tear disc needs a `fireball` direct entity, a projectile
    /// damage type and a player kill, so a ghast killed by anything else never drops it.
    #[test]
    fn a_ghast_killed_by_a_player_fireball_drops_the_tear_disc() {
        use ferrite_entity::mob::MobKind;
        if tables().is_none() {
            return;
        }
        let disc = item_id("minecraft:music_disc_tears");
        let player = Some(uuid::Uuid::from_u128(7));
        let fireball = cause("minecraft:fireball", Some("player"), Some("fireball"));
        let drops = drops_of(MobKind::Ghast, player, &fireball);
        assert!(drops.iter().any(|stack| stack.item_id == disc), "{drops:?}");
        // No player credit: `killed_by_player` fails.
        let unowned = drops_of(MobKind::Ghast, None, &fireball);
        assert!(unowned.iter().all(|stack| stack.item_id != disc));
        // A melee kill has no fireball direct entity.
        let melee = drops_of(MobKind::Ghast, player, &DeathCause::default());
        assert!(melee.iter().all(|stack| stack.item_id != disc));
    }

    /// Vanilla `entities/zombie` and `entities/husk`: a rider of a zombie horse drops a red
    /// mushroom, a husk on a camel husk a rabbit foot; on foot, neither.
    #[test]
    fn zombie_and_husk_riders_drop_by_vehicle() {
        use ferrite_entity::mob::MobKind;
        if tables().is_none() {
            return;
        }
        let ride = |vehicle: &str| DeathCause {
            vehicle: Some(vehicle.to_owned()),
            ..DeathCause::default()
        };
        let mushroom = item_id("minecraft:red_mushroom");
        let foot = item_id("minecraft:rabbit_foot");
        let on_horse = drops_of(MobKind::Zombie, None, &ride("zombie_horse"));
        assert!(
            on_horse.iter().any(|s| s.item_id == mushroom),
            "{on_horse:?}"
        );
        let walking = drops_of(MobKind::Zombie, None, &DeathCause::default());
        assert!(walking.iter().all(|s| s.item_id != mushroom));
        let on_chicken = drops_of(MobKind::Zombie, None, &ride("chicken"));
        assert!(on_chicken.iter().all(|s| s.item_id != mushroom));
        let on_camel = drops_of(MobKind::Husk, None, &ride("camel_husk"));
        assert!(on_camel.iter().any(|s| s.item_id == foot), "{on_camel:?}");
        let husk_walking = drops_of(MobKind::Husk, None, &DeathCause::default());
        assert!(husk_walking.iter().all(|s| s.item_id != foot));
    }

    /// Every mob kind whose entity type has an `entities/<name>` loot table in the data points
    /// at exactly that table, and no kind points at a table the data does not have.
    #[test]
    fn every_mob_kind_uses_its_entity_loot_table() {
        let root = ferrite_protocol::vanilla_generated_dir(Some(std::path::Path::new(env!(
            "CARGO_MANIFEST_DIR"
        ))))
        .join("data/minecraft/loot_table/entities");
        let mut wrong = Vec::new();
        for kind in ferrite_entity::mob::MobKind::ALL_MOBS {
            let name = kind.name();
            let name = name.strip_prefix("minecraft:").unwrap_or(name);
            let exists = root.join(format!("{name}.json")).is_file();
            let table = kind.loot_table();
            if exists {
                let empty = std::fs::read_to_string(root.join(format!("{name}.json")))
                    .is_ok_and(|text| !text.contains("\"pools\""));
                if table != format!("minecraft:entities/{name}") && !(table.is_empty() && empty) {
                    wrong.push(format!("{name}: {table:?}"));
                }
            } else if !table.is_empty() {
                let id = table.strip_prefix("minecraft:entities/").unwrap_or(table);
                assert!(
                    root.join(format!("{id}.json")).is_file(),
                    "{name} points at a missing table {table}"
                );
            }
        }
        assert!(
            wrong.is_empty(),
            "kinds without their data table: {wrong:?}"
        );
    }

    #[test]
    fn cows_drop_leather_and_beef() {
        let leather = drop_stack("minecraft:leather");
        let beef = drop_stack("minecraft:beef");
        let mut rng = ferrite_entity::Rng::new(9);
        let mut saw_leather = false;
        for _ in 0..64 {
            let drops = mob_drops(ferrite_entity::mob::MobKind::Cow, &mut rng);
            assert!(!drops.is_empty(), "a cow always drops beef");
            assert!(
                drops
                    .iter()
                    .all(|stack| stack.item_id == beef.item_id || stack.item_id == leather.item_id),
                "unexpected cow drops: {drops:?}"
            );
            assert!(
                drops
                    .iter()
                    .any(|stack| stack.item_id == beef.item_id && stack.count >= 1)
            );
            saw_leather |= drops.iter().any(|stack| stack.item_id == leather.item_id);
        }
        assert!(saw_leather, "leather drops 2/3 of the time");
    }

    #[test]
    fn equipment_drop_chances_scale_with_looting_and_respect_vanishing_and_zero() {
        let mut store = ferrite_entity::EntityStore::default();
        let mut rng = ferrite_entity::Rng::new(42);
        let zombie = ferrite_entity::mob::new_mob(
            ferrite_entity::mob::MobKind::Zombie,
            ferrite_math::Vec3::new(0.5, 64.0, 0.5),
            &mut rng,
        );
        let key = store.insert(zombie);
        let sword = ferrite_item::ItemStack::from_name("minecraft:iron_sword").unwrap();
        let helmet = ferrite_item::ItemStack::from_name("minecraft:iron_helmet").unwrap();
        let mut cursed =
            ferrite_item::ItemStack::from_name("minecraft:diamond_chestplate").unwrap();
        let mut ench = ferrite_item::Enchantments::new();
        ench.set("minecraft:vanishing_curse", 1);
        cursed.components.insert(
            ferrite_item::component_ids::ENCHANTMENTS,
            ferrite_item::Component::Enchantments(ench),
        );
        assert!(ferrite_entity::mob::set_equipment_stack(
            &mut store,
            key,
            ferrite_entity::EquipmentSlot::MainHand,
            Some(sword.clone()),
        ));
        assert!(ferrite_entity::mob::set_equipment_stack(
            &mut store,
            key,
            ferrite_entity::EquipmentSlot::Head,
            Some(helmet),
        ));
        assert!(ferrite_entity::mob::set_equipment_stack(
            &mut store,
            key,
            ferrite_entity::EquipmentSlot::Chest,
            Some(cursed.clone()),
        ));
        // Head has 0% drop chance; Chest has guaranteed drop chance but Curse of Vanishing.
        assert!(ferrite_entity::mob::set_drop_chance(
            &mut store,
            key,
            ferrite_entity::EquipmentSlot::Head,
            0.0,
        ));
        assert!(ferrite_entity::mob::set_guaranteed_drop(
            &mut store,
            key,
            ferrite_entity::EquipmentSlot::Chest,
        ));

        let killer = Some(uuid::Uuid::from_u128(7));
        let count_sword = |killer: Option<uuid::Uuid>, looting: i32| {
            let mut r = ferrite_entity::Rng::new(12345);
            let mut swords = 0;
            for _ in 0..4000 {
                let dropped = roll_equipment_drops(&store, key, killer, looting, false, &mut r);
                assert!(
                    dropped.iter().all(|s| s.item == sword.item),
                    "zero-chance head and vanishing-curse chest must never drop: {dropped:?}"
                );
                if dropped.iter().any(|s| s.item == sword.item) {
                    swords += 1;
                }
            }
            swords
        };
        assert_eq!(count_sword(None, 0), 0, "non-player kill skips 0.085 drop");
        let base = count_sword(killer, 0);
        let looting3 = count_sword(killer, 3);
        assert!(
            looting3 > base,
            "Looting III should raise equipment drops ({base} -> {looting3})"
        );

        // Saddled pig preserves its saddle even without a player killer.
        let pig = ferrite_entity::mob::new_mob(
            ferrite_entity::mob::MobKind::Pig,
            ferrite_math::Vec3::new(2.5, 64.0, 2.5),
            &mut rng,
        );
        let pig_key = store.insert(pig);
        assert!(ferrite_entity::pig::set_saddled(&mut store, pig_key, true));
        let pig_drops = roll_equipment_drops(&store, pig_key, None, 0, false, &mut rng);
        assert_eq!(pig_drops.len(), 1);
        assert_eq!(pig_drops[0].name(), Some("minecraft:saddle"));
    }

    #[test]
    fn looting_increases_per_type_mob_loot_table_drops() {
        if tables().is_none() {
            return;
        }
        let plain_player = uuid::Uuid::new_v4();
        let looting_player = uuid::Uuid::new_v4();
        let mut sword = ferrite_item::ItemStack::from_name("minecraft:diamond_sword").unwrap();
        let mut ench = ferrite_item::Enchantments::new();
        ench.set("minecraft:looting", 3);
        sword.components.insert(
            ferrite_item::component_ids::ENCHANTMENTS,
            ferrite_item::Component::Enchantments(ench),
        );
        super::super::commands_loot::HELD_TOOLS
            .lock()
            .unwrap()
            .insert(
                looting_player,
                [
                    super::super::commands_loot::HeldTool::from_stack(&sword),
                    None,
                ],
            );

        let skull_id = item_id("minecraft:wither_skeleton_skull");
        let rod_id = item_id("minecraft:blaze_rod");
        let roll_total = |kind, killer, target_item, trials| {
            let mut r = ferrite_entity::Rng::new(9001);
            (0..trials)
                .flat_map(|_| mob_drops_by(kind, &mut r, Some(killer), false))
                .filter(|s| s.item_id == target_item)
                .map(|s| s.count)
                .sum::<i32>()
        };
        let skulls_0 = roll_total(
            ferrite_entity::mob::MobKind::WitherSkeleton,
            plain_player,
            skull_id,
            1000,
        );
        let skulls_3 = roll_total(
            ferrite_entity::mob::MobKind::WitherSkeleton,
            looting_player,
            skull_id,
            1000,
        );
        assert!(
            skulls_3 > skulls_0,
            "Looting III should raise wither skeleton skull drops ({skulls_0} -> {skulls_3})"
        );
        let rods_0 = roll_total(
            ferrite_entity::mob::MobKind::Blaze,
            plain_player,
            rod_id,
            300,
        );
        let rods_3 = roll_total(
            ferrite_entity::mob::MobKind::Blaze,
            looting_player,
            rod_id,
            300,
        );
        assert!(
            rods_3 > rods_0,
            "Looting III should raise blaze rod drops ({rods_0} -> {rods_3})"
        );

        super::super::commands_loot::HELD_TOOLS
            .lock()
            .unwrap()
            .remove(&looting_player);
    }

    #[test]
    fn piglin_barter_rolls_only_valid_entries_from_vanilla_table() {
        if tables().is_none() {
            return;
        }
        let mut rng = ferrite_entity::Rng::new(0xB417);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..300 {
            let stacks = piglin_barter(&mut rng);
            assert_eq!(stacks.len(), 1);
            let stack = &stacks[0];
            let name = stack.name().unwrap();
            seen.insert(name);
            let valid_count = match name {
                "minecraft:enchanted_book" => {
                    assert!(matches!(
                        stack.components.get(ferrite_item::component_ids::STORED_ENCHANTMENTS),
                        Some(ferrite_item::Component::StoredEnchantments(e))
                            if (1..=3).contains(&e.level("minecraft:soul_speed").unwrap_or(0))
                    ));
                    1..=1
                }
                "minecraft:iron_boots" => {
                    assert!(matches!(
                        stack.components.get(ferrite_item::component_ids::ENCHANTMENTS),
                        Some(ferrite_item::Component::Enchantments(e))
                            if (1..=3).contains(&e.level("minecraft:soul_speed").unwrap_or(0))
                    ));
                    1..=1
                }
                "minecraft:potion" => {
                    assert!(matches!(
                        stack.components.get(ferrite_item::component_ids::POTION_CONTENTS),
                        Some(ferrite_item::Component::PotionContents(p))
                            if matches!(
                                p.potion.as_deref(),
                                Some("minecraft:fire_resistance" | "minecraft:water")
                            )
                    ));
                    1..=1
                }
                "minecraft:splash_potion" => {
                    assert!(matches!(
                        stack.components.get(ferrite_item::component_ids::POTION_CONTENTS),
                        Some(ferrite_item::Component::PotionContents(p))
                            if p.potion.as_deref() == Some("minecraft:fire_resistance")
                    ));
                    1..=1
                }
                "minecraft:iron_nugget" => 10..=36,
                "minecraft:ender_pearl" => 2..=4,
                "minecraft:dried_ghast" | "minecraft:obsidian" | "minecraft:fire_charge" => 1..=1,
                "minecraft:string" => 3..=9,
                "minecraft:quartz" => 5..=12,
                "minecraft:crying_obsidian" => 1..=3,
                "minecraft:leather" => 2..=4,
                "minecraft:soul_sand" | "minecraft:nether_brick" => 2..=8,
                "minecraft:spectral_arrow" => 6..=12,
                "minecraft:gravel" | "minecraft:blackstone" => 8..=16,
                other => panic!("unexpected bartering drop: {other}"),
            };
            assert!(
                valid_count.contains(&stack.count),
                "unexpected count {} for {name}",
                stack.count
            );
        }
        assert!(seen.len() >= 10, "expected variety, saw {seen:?}");
    }

    #[test]
    fn hero_gifts_roll_the_profession_table() {
        if tables().is_none() {
            return;
        }
        use ferrite_entity::villager::{Profession, gift_loot_table};
        let mut rng = ferrite_entity::Rng::new(9);
        for _ in 0..40 {
            let stacks = villager_gift(gift_loot_table(Profession::Farmer, false), &mut rng);
            assert_eq!(stacks.len(), 1);
            assert!(matches!(
                stacks[0].name().unwrap(),
                "minecraft:bread" | "minecraft:pumpkin_pie" | "minecraft:cookie"
            ));
        }
        assert!(
            gift_loot_table(Profession::Nitwit, false).ends_with("unemployed_gift")
                && gift_loot_table(Profession::Farmer, true).ends_with("baby_gift")
        );
        assert!(!villager_gift(gift_loot_table(Profession::None, true), &mut rng).is_empty());
    }
}
