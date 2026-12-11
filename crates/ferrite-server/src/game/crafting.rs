//! Crafting recipes for container menus, matched with `ferrite-recipe`.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use std::collections::{HashMap, HashSet};

use ferrite_inventory::{CookingOutput, Crafter, EnchantRules, FurnaceKind, NoCrafting};
use ferrite_item::{Component, ItemStack, PotionContents, Trim, component_ids};
use ferrite_nbt::{Compound, List, Tag};
use ferrite_recipe::{CookingKind, RecipeBook, RecipeKind};
use serde_json::Value;

/// Vanilla `CraftingMenu.slotChangedCraftingGrid`: the grid's result from the recipe book.
///
/// Special recipes (`crafting_special_*`) keep their data-pack fields in `ferrite-recipe` and
/// are assembled by [`special_craft`]. A transmute recipe (dyeing a shulker box or bundle,
/// cloning a map) keeps the components of its input stack, as `TransmuteRecipe.assemble` does
/// with `transmuteCopy`; every other ordinary result is its item and count.
struct RecipeCrafter(RecipeBook);

/// A matched crafting recipe: its id and its result.
struct Crafted {
    id: String,
    item: String,
    count: u32,
    /// The matched recipe when it is a transmute recipe.
    transmute: Option<ferrite_recipe::CraftingTransmute>,
    /// A special recipe's fully assembled stack.
    assembled: Option<ItemStack>,
}

impl RecipeCrafter {
    /// The recipe a grid crafts, including the `crafting_special_*` recipes whose result is
    /// assembled here (repair, book cloning, banner duplication, map extending, shield
    /// decoration and the three firework recipes).
    fn find(&self, grid: &[ItemStack], width: usize, height: usize) -> Option<Crafted> {
        let names: Vec<Option<&str>> = grid
            .iter()
            .map(|stack| if stack.is_empty() { None } else { stack.name() })
            .collect();
        let Some(recipe) = self.0.match_crafting(&names, width, height) else {
            return self.special(grid);
        };
        if let RecipeKind::CraftingTransmute(transmute) = &recipe.kind {
            // A transmute recipe without a result item (map cloning) keeps the input's item.
            return Some(Crafted {
                id: recipe.id.clone(),
                item: transmute
                    .result
                    .as_ref()
                    .map(|result| result.item.clone())
                    .unwrap_or_default(),
                count: transmute.result.as_ref().map_or(1, |result| result.count),
                transmute: Some(transmute.clone()),
                assembled: None,
            });
        }
        let result = recipe.result()?;
        Some(Crafted {
            id: recipe.id.clone(),
            item: result.item.clone(),
            count: result.count,
            transmute: None,
            assembled: None,
        })
    }

    /// Tries every loaded `crafting_special_*` recipe. Only one can match a grid, so the first
    /// match wins.
    fn special(&self, grid: &[ItemStack]) -> Option<Crafted> {
        let tags = self.0.tags();
        for recipe in self.0.recipes() {
            let RecipeKind::Special(special) = &recipe.kind else {
                continue;
            };
            let Some(assembled) = special_craft(&special.type_name, &special.data, grid, tags)
            else {
                continue;
            };
            return Some(Crafted {
                id: recipe.id.clone(),
                item: String::new(),
                count: 0,
                transmute: None,
                assembled: Some(assembled),
            });
        }
        None
    }
}

impl RecipeCrafter {
    /// `TransmuteRecipe.assemble`: the first input stack with its item replaced by the recipe's
    /// result (or kept, for map cloning) and every component carried over, so a dyed shulker box
    /// keeps its contents. A recipe that adds its material count to the result counts the
    /// material stacks in the grid.
    fn transmute(
        &self,
        grid: &[ItemStack],
        recipe: &ferrite_recipe::CraftingTransmute,
        result_item: &str,
        base_count: i32,
    ) -> Option<ItemStack> {
        let tags = self.0.tags();
        let is_input = |stack: &ItemStack| {
            !stack.is_empty()
                && stack
                    .name()
                    .is_some_and(|name| recipe.input.matches(name, tags))
        };
        let input = grid.iter().find(|stack| is_input(stack))?;
        let materials = if recipe.add_material_count_to_result {
            let counted = grid
                .iter()
                .filter(|stack| {
                    !stack.is_empty()
                        && !is_input(stack)
                        && stack
                            .name()
                            .is_some_and(|name| recipe.material.matches(name, tags))
                })
                .count();
            i32::try_from(counted).ok()?
        } else {
            0
        };
        let mut out = input.clone();
        if !result_item.is_empty() {
            out.item = ferrite_item::item_id(result_item)?;
        }
        out.count = base_count + materials;
        Some(out)
    }

    /// Vanilla `RecipeManager.getRecipeFor(RecipeType, input)` for one furnace family, with the
    /// 26.3 recipe's result, cooking time and experience.
    fn cooking(&self, kind: FurnaceKind, input: &ItemStack) -> Option<CookingOutput> {
        let cooking_kind = match kind {
            FurnaceKind::Furnace => CookingKind::Smelting,
            FurnaceKind::BlastFurnace => CookingKind::Blasting,
            FurnaceKind::Smoker => CookingKind::Smoking,
        };
        let mut output = self.cooking_of(cooking_kind, input)?;
        if matches!(kind, FurnaceKind::BlastFurnace | FurnaceKind::Smoker) {
            // `cooking/speed_default` is 2 in a `block/fast_cooking` block.
            output.cook_time = (output.cook_time / 2).max(1);
        }
        Some(output)
    }

    /// The cooking recipe of any kind (campfires included) for `input`.
    fn cooking_of(&self, kind: CookingKind, input: &ItemStack) -> Option<CookingOutput> {
        let name = input.name()?;
        let recipe = self.0.match_cooking(kind, name)?;
        let RecipeKind::Cooking(cooking) = &recipe.kind else {
            return None;
        };
        let result = ItemStack::from_name(&cooking.result.item)?
            .copy_with_count(i32::try_from(cooking.result.count).ok()?);
        Some(CookingOutput {
            result,
            cook_time: i32::try_from(cooking.cooking_time).ok()?,
            experience: cooking.experience,
        })
    }
}

/// Assembles one `crafting_special_*` recipe, or `None` when the grid does not match.
///
/// The 26.3 data pack describes each special recipe's slots in its JSON (`source`, `material`,
/// `banner`, `shapes`, ...), so the rules here are read from that data instead of hard-coding
/// item lists.
fn special_craft(
    type_name: &str,
    data: &Value,
    grid: &[ItemStack],
    tags: &ferrite_recipe::ItemTags,
) -> Option<ItemStack> {
    match type_name.rsplit(':').next().unwrap_or(type_name) {
        "crafting_special_repairitem" => repair_item(grid),
        "crafting_special_bookcloning" => book_cloning(data, grid, tags),
        "crafting_special_bannerduplicate" => banner_duplicate(data, grid),
        "crafting_special_mapextending" => map_extending(data, grid, tags),
        "crafting_special_shielddecoration" => shield_decoration(data, grid, tags),
        "crafting_special_firework_rocket" => firework_rocket(data, grid),
        "crafting_special_firework_star" => firework_star(data, grid, tags),
        "crafting_special_firework_star_fade" => firework_star_fade(data, grid, tags),
        _ => None,
    }
}

fn non_empty(grid: &[ItemStack]) -> Vec<&ItemStack> {
    grid.iter().filter(|stack| !stack.is_empty()).collect()
}

fn json_str<'a>(data: &'a Value, key: &str) -> Option<&'a str> {
    data.get(key).and_then(Value::as_str)
}

/// Whether `item` satisfies a recipe JSON reference: `#tag` or one item id.
fn reference_matches(tags: &ferrite_recipe::ItemTags, reference: &str, item: &str) -> bool {
    let bare = |name: &str| name.strip_prefix("minecraft:").unwrap_or(name).to_owned();
    match reference.strip_prefix('#') {
        Some(tag) => tags.contains(tag, item),
        None => bare(reference) == bare(item),
    }
}

/// `RepairItemRecipe.canCombine`: two single, damageable copies of one item, each carrying its
/// own `minecraft:damage` component (all vanilla damageable items do, even at zero).
fn repair_item(grid: &[ItemStack]) -> Option<ItemStack> {
    let items = non_empty(grid);
    if items.len() != 2
        || items[0].item != items[1].item
        || items[0].count != 1
        || items[1].count != 1
    {
        return None;
    }
    let max_a = items[0].max_damage()?;
    let max_b = items[1].max_damage()?;
    let first = match items[0].effective_component(component_ids::DAMAGE) {
        Some(Component::Damage(value)) => value.max(0),
        _ => return None,
    };
    let second = match items[1].effective_component(component_ids::DAMAGE) {
        Some(Component::Damage(value)) => value.max(0),
        _ => return None,
    };
    // `RepairItemRecipe.assemble`: a fresh stack of the item, the larger maximum damage, the
    // combined durability plus a five percent bonus, and the higher level of every enchantment
    // either input carried. No other component (name, lore, ...) survives.
    let max_damage = max_a.max(max_b);
    let remaining = (max_a - first) + (max_b - second) + max_damage * 5 / 100;
    let mut out = ItemStack::new(items[0].item);
    out.components
        .insert(component_ids::MAX_DAMAGE, Component::MaxDamage(max_damage));
    out.components.insert(
        component_ids::DAMAGE,
        Component::Damage((max_damage - remaining).max(0)),
    );
    let mut merged = ferrite_item::Enchantments::new();
    for stack in items {
        if let Some(Component::Enchantments(enchantments)) =
            stack.effective_component(component_ids::ENCHANTMENTS)
        {
            for (id, level) in enchantments.levels {
                if level > merged.level(&id).unwrap_or(0) {
                    merged.set(id, level);
                }
            }
        }
    }
    if !merged.is_empty() {
        out.components
            .insert(component_ids::ENCHANTMENTS, Component::Enchantments(merged));
    }
    Some(out)
}

/// `BookCloningRecipe`: one written book plus up to eight `#book_cloning_target` items makes
/// that many copies plus the original. A copy of a copy (generation 2) cannot be cloned again.
fn book_cloning(
    data: &Value,
    grid: &[ItemStack],
    tags: &ferrite_recipe::ItemTags,
) -> Option<ItemStack> {
    let source_item = json_str(data, "source")?;
    let material = json_str(data, "material")?;
    let result_item = data.get("result")?.get("id")?.as_str()?;
    let mut source = None;
    let mut copies = 0;
    for stack in non_empty(grid) {
        let name = stack.name()?;
        if name == source_item {
            if source.is_some() {
                return None;
            }
            source = Some(stack);
        } else if reference_matches(tags, material, name) {
            copies += 1;
        } else {
            return None;
        }
    }
    let source = source?;
    if !(1..=8).contains(&copies) {
        return None;
    }
    let Some(Component::WrittenBookContent(mut content)) =
        source.effective_component(component_ids::WRITTEN_BOOK_CONTENT)
    else {
        return None;
    };
    if content.generation >= 2 {
        return None;
    }
    content.generation += 1;
    // `BookCloningRecipe.assemble` makes one copy per blank book; `getRemainingItems` puts the
    // written source back, so the menu's remainder hook keeps exactly one in its slot.
    let mut out = source.copy_with_count(copies);
    out.item = ferrite_item::item_id(result_item)?;
    out.components.insert(
        component_ids::WRITTEN_BOOK_CONTENT,
        Component::WrittenBookContent(content),
    );
    Some(out)
}

fn banner_layers(stack: &ItemStack) -> Vec<Compound> {
    match stack.effective_component(component_ids::BANNER_PATTERNS) {
        Some(Component::Opaque(Tag::List(List::Compound(layers)))) => layers,
        _ => Vec::new(),
    }
}

/// `BannerDuplicateRecipe`: a patterned banner plus a blank banner of the same colour copies the
/// decorated one's patterns.
fn banner_duplicate(data: &Value, grid: &[ItemStack]) -> Option<ItemStack> {
    let banner = json_str(data, "banner")?;
    let items = non_empty(grid);
    if items.len() != 2 || items.iter().any(|stack| stack.name() != Some(banner)) {
        return None;
    }
    let layers = banner_layers(items[0]);
    let (source, blank) = if layers.is_empty() {
        (items[1], items[0])
    } else {
        (items[0], items[1])
    };
    let source_layers = banner_layers(source);
    if source_layers.is_empty() || source_layers.len() > 6 || !banner_layers(blank).is_empty() {
        return None;
    }
    // `BannerDuplicateRecipe.getRemainingItems` gives the decorated banner back, so one craft
    // leaves the original plus one copy. The two banners are identical (banners have no copy
    // generation), so a stack of two is the same outcome without a remainder slot.
    Some(source.copy_with_count(2))
}

/// `MapExtendingRecipe`: a filled map and eight paper mark the map for a zoom-out. The saved
/// map's new scale is created when the result is taken (`MapAccess::finish`), like the
/// cartography table's zoom-out.
fn map_extending(
    data: &Value,
    grid: &[ItemStack],
    tags: &ferrite_recipe::ItemTags,
) -> Option<ItemStack> {
    let map_reference = json_str(data, "map")?;
    let material = json_str(data, "material")?;
    let items = non_empty(grid);
    if items.len() != 9 {
        return None;
    }
    let mut map = None;
    let mut paper = 0;
    for stack in items {
        let name = stack.name()?;
        if map.is_none() && reference_matches(tags, map_reference, name) {
            map = Some(stack);
        } else if reference_matches(tags, material, name) {
            paper += 1;
        } else {
            return None;
        }
    }
    let map = map?;
    if paper != 8 || ferrite_item::map_id(map).is_none() {
        return None;
    }
    let mut out = map.copy_with_count(1);
    ferrite_item::set_map_post_processing(&mut out, Some(ferrite_item::MapPostProcessing::Scale));
    Some(out)
}

/// `ShieldDecorationRecipe`: an undecorated shield plus a patterned banner copies the banner's
/// patterns and base colour onto the shield.
fn shield_decoration(
    data: &Value,
    grid: &[ItemStack],
    tags: &ferrite_recipe::ItemTags,
) -> Option<ItemStack> {
    let target = json_str(data, "target")?;
    let banner_reference = json_str(data, "banner")?;
    let items = non_empty(grid);
    if items.len() != 2 {
        return None;
    }
    let (shield, banner) = if items[0].name() == Some(target) {
        (items[0], items[1])
    } else {
        (items[1], items[0])
    };
    let banner_name = banner.name()?;
    if shield.name() != Some(target) || !reference_matches(tags, banner_reference, banner_name) {
        return None;
    }
    // `ShieldDecorationRecipe.matches` only requires an undecorated shield; a blank banner is
    // allowed and just sets the base colour.
    if !banner_layers(shield).is_empty() {
        return None;
    }
    let mut out = shield.copy_with_count(1);
    match banner.effective_component(component_ids::BANNER_PATTERNS) {
        Some(patterns) => {
            out.components
                .insert(component_ids::BANNER_PATTERNS, patterns);
        }
        None => {
            out.components.remove(component_ids::BANNER_PATTERNS);
        }
    }
    if let Some(color) = banner_name
        .strip_prefix("minecraft:")
        .unwrap_or(banner_name)
        .strip_suffix("_banner")
    {
        out.components.insert(
            component_ids::BASE_COLOR,
            Component::Opaque(Tag::String(color.to_owned())),
        );
    }
    Some(out)
}

/// `FireworkRocketRecipe`: one paper, one to three gunpowder and up to seven firework stars make
/// three rockets whose flight time is the gunpowder count and whose explosions are the stars'.
fn firework_rocket(data: &Value, grid: &[ItemStack]) -> Option<ItemStack> {
    let shell = json_str(data, "shell")?;
    let fuel = json_str(data, "fuel")?;
    let star = json_str(data, "star")?;
    let result = data.get("result")?;
    let result_item = result.get("id")?.as_str()?;
    let result_count = result.get("count").and_then(Value::as_u64).unwrap_or(1);
    let mut paper = 0;
    let mut gunpowder = 0;
    let mut explosions = Vec::new();
    for stack in non_empty(grid) {
        let name = stack.name()?;
        if name == shell {
            paper += 1;
        } else if name == fuel {
            gunpowder += 1;
        } else if name == star {
            if let Some(Component::Opaque(Tag::Compound(explosion))) =
                stack.effective_component(component_ids::FIREWORK_EXPLOSION)
            {
                explosions.push(explosion);
            }
        } else {
            return None;
        }
    }
    if paper != 1 || !(1..=3).contains(&gunpowder) || explosions.len() > 7 {
        return None;
    }
    let mut fireworks = Compound::new();
    fireworks.insert("flight_duration".into(), Tag::Int(gunpowder));
    if !explosions.is_empty() {
        fireworks.insert("explosions".into(), Tag::List(List::Compound(explosions)));
    }
    let mut out =
        ItemStack::from_name(result_item)?.copy_with_count(i32::try_from(result_count).ok()?);
    out.components.insert(
        component_ids::FIREWORKS,
        Component::Opaque(Tag::Compound(fireworks)),
    );
    Some(out)
}

/// The packed RGB `DyeColor.getFireworkColor()` gives a dye, read from the item's
/// `minecraft:dye` component.
fn firework_color(stack: &ItemStack) -> Option<i32> {
    let Some(Component::Opaque(Tag::String(color))) = stack.effective_component(component_ids::DYE)
    else {
        return None;
    };
    Some(match color.as_str() {
        "white" => 0xF0F0F0,
        "orange" => 0xF9801D,
        "magenta" => 0xC74EBD,
        "light_blue" => 0x3AB3DA,
        "yellow" => 0xFED83D,
        "lime" => 0x80C71F,
        "pink" => 0xF38BAA,
        "gray" => 0x474F52,
        "light_gray" => 0x9D9D97,
        "cyan" => 0x169C9C,
        "purple" => 0x8932B8,
        "blue" => 0x3C44AA,
        "brown" => 0x835432,
        "green" => 0x5E7C16,
        "red" => 0xB02E26,
        "black" => 0x1D1D21,
        _ => return None,
    })
}

/// `FireworkStarRecipe`: one gunpowder, one to eight dyes and optional shape, trail and twinkle
/// items make a firework star.
fn firework_star(
    data: &Value,
    grid: &[ItemStack],
    tags: &ferrite_recipe::ItemTags,
) -> Option<ItemStack> {
    let dye = json_str(data, "dye")?;
    let fuel = json_str(data, "fuel")?;
    let result_item = data.get("result")?.get("id")?.as_str()?;
    let shapes = data.get("shapes")?.as_object()?;
    let trail_item = json_str(data, "trail")?;
    let twinkle_item = json_str(data, "twinkle")?;
    let mut gunpowder = 0;
    let mut shape: Option<&str> = None;
    let mut trail = false;
    let mut twinkle = false;
    let mut colors = Vec::new();
    for stack in non_empty(grid) {
        let name = stack.name()?;
        if name == fuel {
            gunpowder += 1;
        } else if let Some((key, _)) = shapes.iter().find(|(_, value)| {
            value
                .as_str()
                .is_some_and(|reference| reference_matches(tags, reference, name))
        }) {
            if shape.replace(key).is_some() {
                return None;
            }
        } else if name == trail_item {
            if trail {
                return None;
            }
            trail = true;
        } else if name == twinkle_item {
            if twinkle {
                return None;
            }
            twinkle = true;
        } else if reference_matches(tags, dye, name) {
            colors.push(firework_color(stack)?);
        } else {
            return None;
        }
    }
    if gunpowder != 1 || colors.is_empty() || colors.len() > 8 {
        return None;
    }
    let mut explosion = Compound::new();
    // `FireworkExplosion.Shape` serializes as its bare name (`star`, `small_ball`, ...), not a
    // namespaced registry id.
    explosion.insert(
        "shape".into(),
        Tag::String(shape.unwrap_or("small_ball").to_owned()),
    );
    explosion.insert("colors".into(), Tag::IntArray(colors));
    if trail {
        explosion.insert("has_trail".into(), Tag::Byte(1));
    }
    if twinkle {
        explosion.insert("has_twinkle".into(), Tag::Byte(1));
    }
    let mut out = ItemStack::from_name(result_item)?;
    out.components.insert(
        component_ids::FIREWORK_EXPLOSION,
        Component::Opaque(Tag::Compound(explosion)),
    );
    Some(out)
}

/// `FireworkStarFadeRecipe`: a firework star plus up to eight dyes appends the dye colours to
/// the star's fade colours.
fn firework_star_fade(
    data: &Value,
    grid: &[ItemStack],
    tags: &ferrite_recipe::ItemTags,
) -> Option<ItemStack> {
    let target = json_str(data, "target")?;
    let dye = json_str(data, "dye")?;
    let mut star = None;
    let mut fades = Vec::new();
    for stack in non_empty(grid) {
        let name = stack.name()?;
        if name == target {
            if star.is_some() {
                return None;
            }
            star = Some(stack);
        } else if reference_matches(tags, dye, name) {
            fades.push(firework_color(stack)?);
        } else {
            return None;
        }
    }
    let star = star?;
    if fades.is_empty() || fades.len() > 8 {
        return None;
    }
    // `FireworkExplosion.DEFAULT` when the star has no explosion of its own.
    let mut explosion = match star.effective_component(component_ids::FIREWORK_EXPLOSION) {
        Some(Component::Opaque(Tag::Compound(explosion))) => explosion,
        _ => {
            let mut explosion = Compound::new();
            explosion.insert("shape".into(), Tag::String("small_ball".to_owned()));
            explosion
        }
    };
    let mut all = match explosion.get("fade_colors") {
        Some(Tag::IntArray(colors)) => colors.clone(),
        _ => Vec::new(),
    };
    all.extend(fades);
    explosion.insert("fade_colors".into(), Tag::IntArray(all));
    let mut out = star.copy_with_count(1);
    out.components.insert(
        component_ids::FIREWORK_EXPLOSION,
        Component::Opaque(Tag::Compound(explosion)),
    );
    Some(out)
}

/// A [`Crafter`] view that only crafts recipes the player has unlocked, for the
/// `limited_crafting` game rule. Every other operation (cooking, brewing, ...) belongs to the
/// wrapped crafter unchanged; this view is only used for menus with a crafting grid.
pub struct LimitedCrafter<'a> {
    base: &'a dyn Crafter,
    unlocked: std::collections::BTreeSet<String>,
}

impl<'a> LimitedCrafter<'a> {
    pub fn new(base: &'a dyn Crafter, unlocked: std::collections::BTreeSet<String>) -> Self {
        Self { base, unlocked }
    }

    /// The grid's recipe when this player unlocked it.
    fn unlocked_recipe(&self, grid: &[ItemStack], width: usize) -> Option<String> {
        self.base
            .recipe_id(grid, width)
            .filter(|id| self.unlocked.contains(id))
    }
}

impl Crafter for LimitedCrafter<'_> {
    fn craft(&self, grid: &[ItemStack], width: usize) -> ItemStack {
        if self.unlocked_recipe(grid, width).is_some() {
            self.base.craft(grid, width)
        } else {
            ItemStack::empty()
        }
    }

    fn recipe_id(&self, grid: &[ItemStack], width: usize) -> Option<String> {
        self.unlocked_recipe(grid, width)
    }

    fn remainder(&self, grid: &[ItemStack], width: usize) -> Option<usize> {
        self.base.remainder(grid, width)
    }
}

/// One enchantment's anvil data from `data/minecraft/enchantment/*.json`.
struct EnchantEntry {
    max_level: i32,
    anvil_cost: i32,
    /// The `supported_items` reference: an item tag (`#...`) or one item id.
    supported: String,
    /// Enchantments in the `exclusive_set` tag, resolved.
    exclusive: HashSet<String>,
    /// `min_cost`: `Enchantment.getMinCost(level) = base + (level - 1) * per_level_above_first`.
    min_cost: (i32, i32),
    /// Whether the enchantment is in `#minecraft:curse`.
    curse: bool,
}

static ENCHANTMENTS: OnceLock<HashMap<String, EnchantEntry>> = OnceLock::new();

/// Loads every enchantment's maximum level, anvil weight, supported items and exclusive set.
fn enchantments() -> &'static HashMap<String, EnchantEntry> {
    ENCHANTMENTS.get_or_init(|| {
        let Some(dir) = data_dir() else {
            return HashMap::new();
        };
        let mut map = HashMap::new();
        let curses = enchantment_tag(&dir, "#minecraft:curse");
        let Ok(files) = std::fs::read_dir(dir.join("enchantment")) else {
            return map;
        };
        for file in files.flatten() {
            let path = file.path();
            let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
                continue;
            };
            let int = |key: &str| json.get(key).and_then(serde_json::Value::as_i64);
            let (Some(max_level), Some(anvil_cost), Some(supported)) = (
                int("max_level"),
                int("anvil_cost"),
                json.get("supported_items")
                    .and_then(serde_json::Value::as_str),
            ) else {
                continue;
            };
            let exclusive = json
                .get("exclusive_set")
                .and_then(serde_json::Value::as_str)
                .map(|reference| enchantment_tag(&dir, reference))
                .unwrap_or_default();
            let min_cost = {
                let field = |name: &str| {
                    json.get("min_cost")
                        .and_then(|cost| cost.get(name))
                        .and_then(serde_json::Value::as_i64)
                        .and_then(|number| i32::try_from(number).ok())
                        .unwrap_or(0)
                };
                (field("base"), field("per_level_above_first"))
            };
            map.insert(
                format!("minecraft:{stem}"),
                EnchantEntry {
                    min_cost,
                    curse: curses.contains(&format!("minecraft:{stem}")),
                    max_level: i32::try_from(max_level).unwrap_or(1),
                    anvil_cost: i32::try_from(anvil_cost).unwrap_or(1),
                    supported: supported.to_owned(),
                    exclusive,
                },
            );
        }
        map
    })
}

/// The enchantments in an enchantment tag reference such as `#minecraft:exclusive_set/damage`.
fn enchantment_tag(dir: &Path, reference: &str) -> HashSet<String> {
    let Some(tag) = reference.strip_prefix('#') else {
        return HashSet::from([reference.to_owned()]);
    };
    let path = dir.join("tags/enchantment").join(format!(
        "{}.json",
        tag.strip_prefix("minecraft:").unwrap_or(tag)
    ));
    let Some(json) = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
    else {
        return HashSet::new();
    };
    json.get("values")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .flat_map(|value| enchantment_tag(dir, value))
        .collect()
}

impl Crafter for RecipeCrafter {
    fn enchantment_rules(&self, enchantment: &str, item: &ItemStack) -> Option<EnchantRules> {
        let entry = enchantments().get(enchantment)?;
        let name = item.name()?;
        let supported = match entry.supported.strip_prefix('#') {
            Some(tag) => self.0.tags().contains(tag, name),
            None => entry.supported == name,
        };
        Some(EnchantRules {
            max_level: entry.max_level,
            anvil_cost: entry.anvil_cost,
            supported,
        })
    }

    fn enchantments_exclusive(&self, a: &str, b: &str) -> bool {
        enchantments()
            .get(a)
            .is_some_and(|entry| entry.exclusive.contains(b))
    }

    fn grindstone_enchantment(&self, enchantment: &str, level: i32) -> Option<(i32, bool)> {
        let entry = enchantments().get(enchantment)?;
        let (base, per_level) = entry.min_cost;
        Some((base + (level - 1) * per_level, entry.curse))
    }

    fn random_below(&self, bound: i32) -> i32 {
        use std::hash::BuildHasher;
        if bound <= 0 {
            return 0;
        }
        // `RandomState` is seeded from the OS per call, which is all an XP roll needs.
        let roll = std::collections::hash_map::RandomState::new().hash_one(0u8);
        (roll % u64::from(bound.unsigned_abs())) as i32
    }

    fn craft(&self, grid: &[ItemStack], width: usize) -> ItemStack {
        if width == 0 || !grid.len().is_multiple_of(width) {
            return ItemStack::empty();
        }
        self.find(grid, width, grid.len() / width)
            .and_then(|crafted| {
                if let Some(assembled) = crafted.assembled {
                    return Some(assembled);
                }
                let count = i32::try_from(crafted.count).ok()?;
                if let Some(transmute) = &crafted.transmute {
                    return self.transmute(grid, transmute, &crafted.item, count);
                }
                Some(ItemStack::from_name(&crafted.item)?.copy_with_count(count))
            })
            .unwrap_or_default()
    }

    fn recipe_id(&self, grid: &[ItemStack], width: usize) -> Option<String> {
        if width == 0 || !grid.len().is_multiple_of(width) {
            return None;
        }
        self.find(grid, width, grid.len() / width)
            .map(|crafted| crafted.id)
    }

    /// `BookCloningRecipe.getRemainingItems`: the written source book stays in its grid cell.
    fn remainder(&self, grid: &[ItemStack], width: usize) -> Option<usize> {
        if width == 0 || !grid.len().is_multiple_of(width) {
            return None;
        }
        let tags = self.0.tags();
        for recipe in self.0.recipes() {
            let RecipeKind::Special(special) = &recipe.kind else {
                continue;
            };
            if !special.type_name.ends_with("crafting_special_bookcloning") {
                continue;
            }
            let source = json_str(&special.data, "source")?;
            let material = json_str(&special.data, "material")?;
            let mut source_index = None;
            let mut has_material = false;
            for (index, stack) in grid.iter().enumerate() {
                let Some(name) = stack.name() else {
                    continue;
                };
                if name == source {
                    if source_index.is_some() {
                        return None;
                    }
                    source_index = Some(index);
                } else if reference_matches(tags, material, name) {
                    has_material = true;
                }
            }
            let index = source_index?;
            let Some(Component::WrittenBookContent(content)) =
                grid[index].effective_component(component_ids::WRITTEN_BOOK_CONTENT)
            else {
                return None;
            };
            return (has_material && content.generation < 2).then_some(index);
        }
        None
    }

    fn cook(&self, kind: FurnaceKind, input: &ItemStack) -> Option<CookingOutput> {
        self.cooking(kind, input)
    }

    fn brew(&self, ingredient: &ItemStack, bottle: &ItemStack) -> Option<ItemStack> {
        if ingredient.is_empty() || bottle.is_empty() {
            return None;
        }
        let contents = match bottle.effective_component(component_ids::POTION_CONTENTS) {
            Some(Component::PotionContents(contents)) => contents,
            _ => return None,
        };
        let brewed = ferrite_recipe::brewing::mix(
            ingredient.name()?,
            bottle.name()?,
            contents.potion.as_deref(),
        )?;
        let mut out = bottle.clone();
        if let Some(item) = brewed.item {
            out.item = ItemStack::from_name(item)?.item;
        }
        let potion = brewed
            .potion
            .map_or_else(|| contents.potion.clone(), |potion| Some(potion.to_owned()));
        out.components.insert(
            component_ids::POTION_CONTENTS,
            Component::PotionContents(PotionContents { potion, ..contents }),
        );
        Some(out)
    }

    fn is_brewing_ingredient(&self, item: &ItemStack) -> bool {
        item.name()
            .is_some_and(ferrite_recipe::brewing::is_ingredient)
    }

    fn burn_time(&self, item: &ItemStack) -> i32 {
        fuel_burn_time(FurnaceKind::Furnace, item)
    }

    fn furnace_burn_time(&self, kind: FurnaceKind, item: &ItemStack) -> i32 {
        fuel_burn_time(kind, item)
    }

    fn stonecutting(&self, input: &ItemStack) -> Vec<ItemStack> {
        let Some(name) = input.name() else {
            return Vec::new();
        };
        self.0
            .stonecutting_options(name)
            .into_iter()
            .filter_map(|recipe| {
                let result = recipe.result()?;
                let count = i32::try_from(result.count).ok()?;
                Some(ItemStack::from_name(&result.item)?.copy_with_count(count))
            })
            .collect()
    }

    fn smithing(
        &self,
        template: &ItemStack,
        base: &ItemStack,
        addition: &ItemStack,
    ) -> Option<ItemStack> {
        self.smithing_match(template, base, addition)
            .map(|(_, result)| result)
    }

    fn recipe_layout(&self, id: &str, width: usize) -> Option<Vec<Option<Vec<String>>>> {
        let recipe = self.0.recipe(id)?;
        let tags = self.0.tags();
        let items = |ingredient: &ferrite_recipe::Ingredient| ingredient.resolved_items(tags);
        let mut cells = vec![None; width * width];
        match &recipe.kind {
            RecipeKind::CraftingShaped(shaped) => {
                if shaped.width > width || shaped.height > width {
                    return None;
                }
                for (row, line) in shaped.pattern.iter().enumerate() {
                    for (column, cell) in line.iter().enumerate() {
                        cells[row * width + column] = cell.as_ref().map(items);
                    }
                }
            }
            RecipeKind::CraftingShapeless(shapeless) => {
                if shapeless.ingredients.len() > cells.len() {
                    return None;
                }
                for (cell, ingredient) in cells.iter_mut().zip(&shapeless.ingredients) {
                    *cell = Some(items(ingredient));
                }
            }
            _ => return None,
        }
        Some(cells)
    }

    fn smithing_recipe_id(
        &self,
        template: &ItemStack,
        base: &ItemStack,
        addition: &ItemStack,
    ) -> Option<String> {
        self.smithing_match(template, base, addition)
            .map(|(id, _)| id)
    }
}

impl RecipeCrafter {
    /// The smithing recipe that applies, with its id and result.
    fn smithing_match(
        &self,
        template: &ItemStack,
        base: &ItemStack,
        addition: &ItemStack,
    ) -> Option<(String, ItemStack)> {
        let base_stack = base;
        let name_of = |stack: &ItemStack| if stack.is_empty() { None } else { stack.name() };
        let base = name_of(base)?;
        let (template, addition) = (name_of(template), name_of(addition));
        let tags = self.0.tags();
        for recipe in self.0.recipes() {
            if let RecipeKind::SmithingTrim(trim) = &recipe.kind {
                if !slot_matches(&trim.template, template, tags)
                    || !trim.base.matches(base, tags)
                    || !slot_matches(&trim.addition, addition, tags)
                {
                    continue;
                }
                let (Some(material), Some(pattern)) =
                    (addition.and_then(trim_material_of), trim.pattern.as_deref())
                else {
                    continue;
                };
                let trim = Trim {
                    material: format!("minecraft:{material}"),
                    pattern: pattern.to_owned(),
                };
                // Vanilla `SmithingTrimRecipe`: the same trim again does nothing.
                if let Some(Component::Trim(old)) =
                    base_stack.effective_component(component_ids::TRIM)
                    && old == trim
                {
                    return None;
                }
                let mut out = base_stack.copy_with_count(1);
                out.components
                    .insert(component_ids::TRIM, Component::Trim(trim));
                return Some((recipe.id.clone(), out));
            }
            let RecipeKind::SmithingTransform(transform) = &recipe.kind else {
                continue;
            };
            if !slot_matches(&transform.template, template, tags)
                || !transform.base.matches(base, tags)
                || !slot_matches(&transform.addition, addition, tags)
            {
                continue;
            }
            let count = i32::try_from(transform.result.count).ok()?;
            // Vanilla `TransmuteRecipe.createWithOriginalComponents`: the result item keeps the
            // base item's components (enchantments, name, damage), so an enchanted diamond
            // sword upgrades to an enchanted netherite sword.
            let mut out = base_stack.copy_with_count(count);
            out.item = ItemStack::from_name(&transform.result.item)?.item;
            return Some((recipe.id.clone(), out));
        }
        None
    }
}

/// Whether a smithing slot holding `item` satisfies `ingredient`. A smithing recipe's template and
/// addition are optional in vanilla (`Optional<Ingredient>`): an absent one is an ingredient
/// with no alternatives, which only an empty slot satisfies.
fn slot_matches(
    ingredient: &ferrite_recipe::Ingredient,
    item: Option<&str>,
    tags: &ferrite_recipe::ItemTags,
) -> bool {
    match item {
        None => ingredient.is_empty(),
        Some(item) => ingredient.matches(item, tags),
    }
}

/// The trim material an item provides (its `provides_trim_material` component in vanilla).
fn trim_material_of(item: &str) -> Option<&'static str> {
    Some(match item.strip_prefix("minecraft:").unwrap_or(item) {
        "amethyst_shard" => "amethyst",
        "copper_ingot" => "copper",
        "diamond" => "diamond",
        "emerald" => "emerald",
        "gold_ingot" => "gold",
        "iron_ingot" => "iron",
        "lapis_lazuli" => "lapis",
        "netherite_ingot" => "netherite",
        "quartz" => "quartz",
        "redstone" => "redstone",
        "resin_brick" => "resin",
        _ => return None,
    })
}

/// Burn ticks of a fuel in a furnace of `kind` (vanilla `FuelValues.burnDuration`), or 0 when the
/// item is no fuel.
///
/// 26.3 moved the table into data: an item's `minecraft:cooking_fuel` component names a
/// `context_int_provider/cooking/time_*` provider, which divides a base time by the
/// `fast_burn_time_reduction_factor` (2) in a `block/fast_cooking` block (blast furnace and
/// smoker) and by `normal_burn_time_reduction_factor` (1) otherwise.
fn fuel_burn_time(kind: FurnaceKind, item: &ItemStack) -> i32 {
    let Some(Component::Opaque(Tag::Compound(fuel))) =
        item.effective_component(component_ids::COOKING_FUEL)
    else {
        return 0;
    };
    let Some(Tag::String(provider)) = fuel.get("burn_time") else {
        return 0;
    };
    let provider = provider.strip_prefix("minecraft:").unwrap_or(provider);
    let provider = provider.strip_prefix("cooking/").unwrap_or(provider);
    let Some(&base) = fuel_times().get(provider) else {
        return 0;
    };
    match kind {
        FurnaceKind::Furnace => base,
        FurnaceKind::BlastFurnace | FurnaceKind::Smoker => base / 2,
    }
}

/// The base burn ticks of every `context_int_provider/cooking/time_*` provider.
fn fuel_times() -> &'static HashMap<String, i32> {
    static TIMES: OnceLock<HashMap<String, i32>> = OnceLock::new();
    TIMES.get_or_init(|| {
        let mut times = HashMap::new();
        let Some(dir) = data_dir() else {
            return times;
        };
        let Ok(entries) = std::fs::read_dir(dir.join("context_int_provider/cooking")) else {
            return times;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_stem().and_then(|name| name.to_str()) else {
                continue;
            };
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let base = value
                .get("left")
                .and_then(Value::as_i64)
                .and_then(|base| i32::try_from(base).ok());
            if let (true, Some(base)) = (name.starts_with("time_"), base) {
                times.insert(name.to_owned(), base);
            }
        }
        times
    })
}

/// The generated vanilla data pack: `vanilla/26.3/generated` under the working directory, or
/// the repository checkout this binary was built from.
fn data_dir() -> Option<PathBuf> {
    let dir = ferrite_protocol::vanilla_generated_dir(Some(Path::new(env!("CARGO_MANIFEST_DIR"))))
        .join("data/minecraft");
    dir.join("recipe").is_dir().then_some(dir)
}

fn load() -> Option<RecipeCrafter> {
    let Some(dir) = data_dir() else {
        tracing::warn!("no vanilla recipe data found; crafting is disabled");
        return None;
    };
    match RecipeBook::load(&dir) {
        Ok(book) => {
            tracing::info!(recipes = book.len(), "loaded crafting recipes");
            Some(RecipeCrafter(book))
        }
        Err(error) => {
            tracing::error!(%error, "failed to load recipes; crafting is disabled");
            None
        }
    }
}

static BOOK: OnceLock<Option<RecipeCrafter>> = OnceLock::new();

/// Loads the recipe book on a background thread so cold boot is not blocked and the first
/// crafting click does not stall a region tick.
pub fn preload() {
    let _ = std::thread::Builder::new()
        .name("ferrite-crafting-recipes".into())
        .spawn(|| {
            BOOK.get_or_init(load);
        });
}

/// The recipe id a crafting grid matches, for `crafter_recipe_crafted`.
pub fn crafter_recipe(grid: &[ItemStack], width: usize) -> Option<String> {
    if width == 0 || !grid.len().is_multiple_of(width) {
        return None;
    }
    BOOK.get_or_init(load)
        .as_ref()?
        .find(grid, width, grid.len() / width)
        .map(|crafted| crafted.id)
}

/// Campfire cooking for `input`: the vanilla `campfire_cooking` recipe.
pub fn campfire_recipe(input: &ItemStack) -> Option<CookingOutput> {
    BOOK.get_or_init(load)
        .as_ref()?
        .cooking_of(CookingKind::CampfireCooking, input)
}

/// Encodes the vanilla smithing trim recipe book entries at runtime (they have no fixed result
/// item, so their preview is generated from the pattern). `index_of` assigns each recipe id a
/// display id.
pub(super) fn smithing_trim_book_entries(
    index_of: &mut dyn FnMut(&str) -> i32,
) -> Vec<(String, super::recipe_wire::Encoded)> {
    let Some(book) = BOOK.get_or_init(load).as_ref() else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for recipe in book.0.recipes() {
        if matches!(recipe.kind, RecipeKind::SmithingTrim(_)) {
            let index = index_of(&recipe.id);
            if let Some(encoded) = super::recipe_wire::encode_entry(
                recipe,
                book.0.tags(),
                index,
                None,
                &ItemStack::empty(),
            ) {
                entries.push((recipe.id.clone(), encoded));
            }
        }
    }
    entries
}

/// The crafter every menu uses.
pub fn crafter() -> &'static dyn Crafter {
    match BOOK.get_or_init(load) {
        Some(book) => book,
        None => &NoCrafting,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fuel(name: &str, kind: FurnaceKind) -> i32 {
        fuel_burn_time(kind, &ItemStack::from_name(name).expect("vanilla item"))
    }

    #[test]
    fn fuel_burn_times_follow_the_26_3_cooking_fuel_component() {
        // Regression: the hand-written table burnt every `_stairs`, `_slab`, `_door` and
        // `_fence` (stone, iron, nether brick) and the nether woods, gave boats 200 instead of
        // 1200, dried kelp blocks 4000 instead of the data's 4001, and burnt magma cream.
        for name in [
            "stone_stairs",
            "cobblestone_slab",
            "iron_door",
            "nether_brick_fence",
            "crimson_planks",
            "warped_slab",
            "magma_cream",
            "diamond",
        ] {
            assert_eq!(fuel(name, FurnaceKind::Furnace), 0, "{name}");
        }
        assert_eq!(fuel("coal", FurnaceKind::Furnace), 1600);
        assert_eq!(fuel("lava_bucket", FurnaceKind::Furnace), 20000);
        assert_eq!(fuel("oak_boat", FurnaceKind::Furnace), 1200);
        assert_eq!(fuel("oak_hanging_sign", FurnaceKind::Furnace), 800);
        assert_eq!(fuel("oak_trapdoor", FurnaceKind::Furnace), 300);
        assert_eq!(fuel("white_carpet", FurnaceKind::Furnace), 67);
        assert_eq!(fuel("dried_kelp_block", FurnaceKind::Furnace), 4001);
        // `block/fast_cooking` halves the burn time (and doubles the cook speed).
        assert_eq!(fuel("coal", FurnaceKind::BlastFurnace), 800);
        assert_eq!(fuel("coal", FurnaceKind::Smoker), 800);
    }

    #[test]
    fn every_item_with_a_cooking_fuel_component_burns_and_no_other_does() {
        let root =
            ferrite_protocol::vanilla_generated_dir(Some(Path::new(env!("CARGO_MANIFEST_DIR"))))
                .join("reports/minecraft/components/item");
        let mut fuels = 0;
        for entry in std::fs::read_dir(root).expect("item component reports") {
            let path = entry.unwrap().path();
            let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
            let report: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap())
                .expect("item report json");
            let is_fuel = report["components"]["minecraft:cooking_fuel"].is_object();
            let burn = fuel(&name, FurnaceKind::Furnace);
            assert_eq!(burn > 0, is_fuel, "{name} burn {burn}");
            fuels += i32::from(is_fuel);
        }
        assert!(fuels > 300, "{fuels}");
    }

    #[test]
    fn blast_furnaces_and_smokers_cook_twice_as_fast() {
        let crafter =
            RecipeCrafter(RecipeBook::load(data_dir().expect("vanilla data")).expect("recipes"));
        let raw_iron = ItemStack::from_name("minecraft:raw_iron").unwrap();
        let beef = ItemStack::from_name("minecraft:beef").unwrap();
        // The 26.3 recipes say 200 ticks for all three; `cooking/speed_default` is 2 in a
        // `block/fast_cooking` block.
        assert_eq!(
            crafter
                .cooking(FurnaceKind::Furnace, &raw_iron)
                .unwrap()
                .cook_time,
            200
        );
        assert_eq!(
            crafter
                .cooking(FurnaceKind::BlastFurnace, &raw_iron)
                .unwrap()
                .cook_time,
            100
        );
        assert_eq!(
            crafter
                .cooking(FurnaceKind::Smoker, &beef)
                .unwrap()
                .cook_time,
            100
        );
    }

    struct UnlockableCrafter;

    impl Crafter for UnlockableCrafter {
        fn craft(&self, _: &[ItemStack], _: usize) -> ItemStack {
            ItemStack::from_name("minecraft:oak_planks")
                .unwrap()
                .copy_with_count(4)
        }

        fn recipe_id(&self, _: &[ItemStack], _: usize) -> Option<String> {
            Some("minecraft:oak_planks".to_owned())
        }
    }

    #[test]
    fn limited_crafting_hides_only_unlocked_recipes() {
        let base = UnlockableCrafter;
        let grid = [ItemStack::from_name("minecraft:oak_log").unwrap()];
        let locked = LimitedCrafter::new(&base, std::collections::BTreeSet::new());
        assert!(locked.craft(&grid, 1).is_empty());
        assert_eq!(locked.recipe_id(&grid, 1), None);

        let unlocked = LimitedCrafter::new(
            &base,
            std::collections::BTreeSet::from(["minecraft:oak_planks".to_owned()]),
        );
        assert_eq!(
            unlocked.recipe_id(&grid, 1).as_deref(),
            Some("minecraft:oak_planks")
        );
        assert_eq!(
            unlocked.craft(&grid, 1).name(),
            Some("minecraft:oak_planks")
        );
    }

    fn stack(name: &str, count: i32) -> ItemStack {
        ItemStack::from_name(name).unwrap().copy_with_count(count)
    }

    #[test]
    fn dyeing_a_shulker_box_keeps_its_contents() {
        let crafter = crafter();
        let mut shulker = stack("shulker_box", 1);
        shulker.components.insert(
            component_ids::CONTAINER,
            Component::Container(vec![stack("diamond", 3)]),
        );
        let grid = [shulker.clone(), stack("red_dye", 1)];
        let dyed = crafter.craft(&grid, 2);
        assert_eq!(dyed.name(), Some("minecraft:red_shulker_box"));
        assert_eq!(dyed.count, 1);
        assert_eq!(
            dyed.effective_component(component_ids::CONTAINER),
            Some(Component::Container(vec![stack("diamond", 3)])),
            "`TransmuteRecipe.assemble` copies the input's components"
        );
        // The same dye on another colour of box works too, and an empty box stays empty.
        let blue = crafter.craft(&[stack("red_shulker_box", 1), stack("blue_dye", 1)], 2);
        assert_eq!(blue.name(), Some("minecraft:blue_shulker_box"));
    }

    #[test]
    fn cloning_a_map_keeps_the_filled_map_and_counts_the_blank_ones() {
        let crafter = crafter();
        let mut filled = stack("filled_map", 1);
        filled
            .components
            .insert(component_ids::MAP_ID, Component::MapId(7));
        let cloned = crafter.craft(&[filled.clone(), stack("map", 1), stack("map", 1)], 3);
        assert_eq!(cloned.name(), Some("minecraft:filled_map"));
        assert_eq!(cloned.count, 3, "the original and two copies");
        assert_eq!(
            cloned.effective_component(component_ids::MAP_ID),
            Some(Component::MapId(7))
        );
    }

    #[test]
    fn vanilla_enchantment_rules_drive_the_anvil() {
        let crafter = crafter();
        let sword = stack("diamond_sword", 1);
        let sharpness = crafter
            .enchantment_rules("minecraft:sharpness", &sword)
            .expect("sharpness is a vanilla enchantment");
        assert_eq!(
            (
                sharpness.max_level,
                sharpness.anvil_cost,
                sharpness.supported
            ),
            (5, 1, true)
        );
        let protection = crafter
            .enchantment_rules("minecraft:protection", &sword)
            .unwrap();
        assert_eq!((protection.max_level, protection.supported), (4, false));
        assert!(
            crafter
                .enchantment_rules("minecraft:mending", &stack("bow", 1))
                .unwrap()
                .supported
        );
        assert!(
            crafter
                .enchantment_rules("minecraft:nonsense", &sword)
                .is_none()
        );
        assert!(crafter.enchantments_exclusive("minecraft:sharpness", "minecraft:smite"));
        assert!(!crafter.enchantments_exclusive("minecraft:sharpness", "minecraft:unbreaking"));

        // A sharpness V book on a sharpness IV sword in a real anvil menu.
        let mut inventory = ferrite_inventory::PlayerInventory::new();
        let mut menu = ferrite_inventory::Menu::anvil(1);
        let mut applied = ferrite_item::Enchantments::new();
        applied.set("minecraft:sharpness", 4);
        let mut sword = sword;
        sword.components.insert(
            component_ids::ENCHANTMENTS,
            Component::Enchantments(applied),
        );
        let mut stored = ferrite_item::Enchantments::new();
        stored.set("minecraft:sharpness", 4);
        stored.set("minecraft:smite", 2);
        let mut book = stack("enchanted_book", 1);
        book.components.insert(
            component_ids::STORED_ENCHANTMENTS,
            Component::StoredEnchantments(stored),
        );
        menu.set_slot(&mut inventory, crafter, 0, sword);
        menu.set_slot(&mut inventory, crafter, 1, book);
        let Some(Component::Enchantments(result)) = menu
            .result()
            .effective_component(component_ids::ENCHANTMENTS)
        else {
            panic!("the anvil produced no enchanted result");
        };
        assert_eq!(result.level("minecraft:sharpness"), Some(5));
        assert_eq!(
            result.level("minecraft:smite"),
            None,
            "smite excludes sharpness"
        );
        // sharpness V at weight 1 halved to max(1, 0) = 1 per level, plus smite's exclusion level.
        assert_eq!(menu.anvil_cost(), 5 + 1);
    }

    #[test]
    fn a_recipe_lays_out_on_the_grid_it_fits() {
        let crafter = crafter();
        // Sticks: two planks one above the other, in the top-left corner of either grid.
        let two = crafter
            .recipe_layout("minecraft:stick", 2)
            .expect("fits 2x2");
        assert_eq!(two.len(), 4);
        assert!(
            two[0]
                .as_ref()
                .is_some_and(|items| items.contains(&"minecraft:oak_planks".to_owned()))
        );
        assert!(two[2].is_some() && two[1].is_none() && two[3].is_none());
        // A crafting table fits 2x2; a chest (3x3 ring) does not.
        assert!(
            crafter
                .recipe_layout("minecraft:crafting_table", 2)
                .is_some()
        );
        assert!(crafter.recipe_layout("minecraft:chest", 2).is_none());
        assert!(crafter.recipe_layout("minecraft:chest", 3).is_some());
        assert!(
            crafter
                .recipe_layout("minecraft:no_such_recipe", 3)
                .is_none()
        );
    }

    #[test]
    fn a_smithing_table_trims_armor_and_refuses_the_same_trim_twice() {
        let crafter = crafter();
        let template = stack("bolt_armor_trim_smithing_template", 1);
        let armor = stack("iron_chestplate", 1);
        let trimmed = crafter
            .smithing(&template, &armor, &stack("amethyst_shard", 1))
            .expect("amethyst bolt trim");
        assert_eq!(trimmed.name(), armor.name());
        assert_eq!(
            crafter.smithing_recipe_id(&template, &armor, &stack("amethyst_shard", 1)),
            Some("minecraft:bolt_armor_trim_smithing_template_smithing_trim".to_owned())
        );
        assert_eq!(
            trimmed.effective_component(component_ids::TRIM),
            Some(Component::Trim(Trim {
                material: "minecraft:amethyst".to_owned(),
                pattern: "minecraft:bolt".to_owned(),
            }))
        );
        // The same trim again is no recipe; a different material replaces it.
        assert!(
            crafter
                .smithing(&template, &trimmed, &stack("amethyst_shard", 1))
                .is_none()
        );
        let copper = crafter
            .smithing(&template, &trimmed, &stack("copper_ingot", 1))
            .expect("copper bolt trim");
        assert!(matches!(
            copper.effective_component(component_ids::TRIM),
            Some(Component::Trim(trim)) if trim.material == "minecraft:copper"
        ));
        // Not armor, or not a trim material: nothing.
        assert!(
            crafter
                .smithing(&template, &stack("stick", 1), &stack("amethyst_shard", 1))
                .is_none()
        );
    }

    #[test]
    fn crafts_planks_sticks_and_tables_in_both_grids() {
        let crafter = crafter();
        let empty = ItemStack::empty;
        // A log anywhere in the 2x2 grid makes four planks.
        let grid = [empty(), empty(), stack("oak_log", 3), empty()];
        assert_eq!(crafter.craft(&grid, 2), stack("oak_planks", 4));
        // Two planks stacked vertically make four sticks, in any column of the 3x3 grid.
        let mut grid = vec![empty(); 9];
        grid[2] = stack("oak_planks", 1);
        grid[5] = stack("oak_planks", 1);
        assert_eq!(crafter.craft(&grid, 3), stack("stick", 4));
        let grid: [ItemStack; 4] = std::array::from_fn(|_| stack("birch_planks", 1));
        assert_eq!(crafter.craft(&grid, 2), stack("crafting_table", 1));
        // Side by side they are a pressure plate; dirt and stone are no recipe.
        let grid = [
            stack("oak_planks", 1),
            stack("oak_planks", 1),
            empty(),
            empty(),
        ];
        assert_eq!(crafter.craft(&grid, 2), stack("oak_pressure_plate", 1));
        let grid = [stack("dirt", 1), stack("stone", 1), empty(), empty()];
        assert_eq!(crafter.craft(&grid, 2), empty());
        // A three-wide recipe (a chest) needs the 3x3 grid.
        let mut grid: Vec<ItemStack> = (0..9).map(|_| stack("oak_planks", 1)).collect();
        grid[4] = empty();
        assert_eq!(crafter.craft(&grid, 3), stack("chest", 1));
        assert_eq!(crafter.craft(&[], 2), empty());
    }

    #[test]
    fn smithing_trims_get_a_runtime_recipe_book_entry() {
        let mut next = 10_000;
        let entries = smithing_trim_book_entries(&mut |_| {
            next += 1;
            next
        });
        assert!(
            entries
                .iter()
                .any(|(id, encoded)| id.ends_with("_smithing_trim") && !encoded.display.is_empty()),
            "vanilla trims are encoded at runtime"
        );
    }

    #[test]
    fn vanilla_cooking_campfire_stonecutting_and_brewing_match() {
        let crafter = crafter();
        let ore = stack("raw_iron", 1);
        assert!(crafter.cook(FurnaceKind::Furnace, &ore).is_some());
        assert!(crafter.cook(FurnaceKind::BlastFurnace, &ore).is_some());

        let cod = stack("cod", 1);
        let cooked = campfire_recipe(&cod).expect("cod cooks on a campfire");
        assert_eq!(cooked.result.name(), Some("minecraft:cooked_cod"));
        assert!(campfire_recipe(&stack("apple", 1)).is_none());

        let stone = stack("stone", 1);
        assert!(crafter.stonecutting(&stone).len() > 1);
        assert!(crafter.stonecutting(&stack("dirt", 1)).is_empty());

        let mut water = stack("potion", 1);
        water.components.insert(
            component_ids::POTION_CONTENTS,
            Component::PotionContents(PotionContents {
                potion: Some("minecraft:water".into()),
                ..Default::default()
            }),
        );
        let awkward = crafter
            .brew(&stack("nether_wart", 1), &water)
            .expect("nether wart brews water into awkward potion");
        assert!(matches!(
            awkward.effective_component(component_ids::POTION_CONTENTS),
            Some(Component::PotionContents(contents))
                if contents.potion.as_deref() == Some("minecraft:awkward")
        ));
        assert!(crafter.is_brewing_ingredient(&stack("nether_wart", 1)));
        assert!(!crafter.is_brewing_ingredient(&stack("diamond", 1)));
    }

    fn damaged(name: &str, damage: i32) -> ItemStack {
        let mut stack = stack(name, 1);
        stack
            .components
            .insert(component_ids::DAMAGE, Component::Damage(damage));
        stack
    }

    fn written_book(generation: i32) -> ItemStack {
        let mut book = stack("written_book", 1);
        book.components.insert(
            component_ids::WRITTEN_BOOK_CONTENT,
            Component::WrittenBookContent(ferrite_item::WrittenBookContent {
                title: ferrite_item::Filterable::plain("Notes".to_owned()),
                author: "Ferrite".to_owned(),
                generation,
                pages: Vec::new(),
                resolved: false,
            }),
        );
        book
    }

    fn decorated_banner() -> ItemStack {
        let mut banner = stack("white_banner", 1);
        let mut layer = Compound::new();
        layer.insert("pattern".into(), Tag::String("minecraft:stripe_top".into()));
        layer.insert("color".into(), Tag::String("red".into()));
        banner.components.insert(
            component_ids::BANNER_PATTERNS,
            Component::Opaque(Tag::List(List::Compound(vec![layer]))),
        );
        banner
    }

    #[test]
    fn two_damaged_tools_repair_with_the_vanilla_five_percent_bonus() {
        let crafter = crafter();
        let out = crafter.craft(
            &[
                damaged("diamond_sword", 1000),
                damaged("diamond_sword", 1000),
            ],
            2,
        );
        assert_eq!(out.name(), Some("minecraft:diamond_sword"));
        // (1561 - 1000) * 2 + 1561 * 5 / 100 = 1200 left, 361 damage.
        assert_eq!(
            out.effective_component(component_ids::DAMAGE),
            Some(Component::Damage(361))
        );
        // Vanilla only requires both stacks to carry a damage component; two fresh swords also
        // combine (into a fresh sword).
        assert_eq!(
            crafter
                .craft(&[stack("diamond_sword", 1), stack("diamond_sword", 1)], 2)
                .name(),
            Some("minecraft:diamond_sword")
        );
        // Different items or a non-damageable item do not repair.
        assert!(
            crafter
                .craft(
                    &[damaged("diamond_sword", 10), damaged("iron_sword", 10)],
                    2
                )
                .is_empty()
        );
        assert!(
            crafter
                .craft(&[stack("stick", 1), stack("stick", 1)], 2)
                .is_empty()
        );
        // Enchantments merge at the higher level, like vanilla's `updateEnchantments`.
        let mut first = damaged("diamond_sword", 500);
        let mut sharpness = ferrite_item::Enchantments::new();
        sharpness.set("minecraft:sharpness", 2);
        first.components.insert(
            component_ids::ENCHANTMENTS,
            Component::Enchantments(sharpness),
        );
        let mut second = damaged("diamond_sword", 500);
        let mut merged = ferrite_item::Enchantments::new();
        merged.set("minecraft:sharpness", 4);
        merged.set("minecraft:smite", 1);
        second
            .components
            .insert(component_ids::ENCHANTMENTS, Component::Enchantments(merged));
        let repaired = crafter.craft(&[first, second], 2);
        let Some(Component::Enchantments(levels)) =
            repaired.effective_component(component_ids::ENCHANTMENTS)
        else {
            panic!("the repaired tool keeps the merged enchantments");
        };
        assert_eq!(levels.level("minecraft:sharpness"), Some(4));
        assert_eq!(levels.level("minecraft:smite"), Some(1));
    }

    #[test]
    fn written_book_copies_count_the_blank_books_and_bump_generation() {
        let crafter = crafter();
        let grid = [
            written_book(0),
            stack("writable_book", 1),
            stack("writable_book", 1),
        ];
        let out = crafter.craft(&grid, 3);
        assert_eq!(out.name(), Some("minecraft:written_book"));
        assert_eq!(out.count, 2, "one copy per blank book");
        assert_eq!(
            crafter.remainder(&grid, 3),
            Some(0),
            "the written source book stays in the grid"
        );
        let Some(Component::WrittenBookContent(content)) =
            out.effective_component(component_ids::WRITTEN_BOOK_CONTENT)
        else {
            panic!("the copy keeps the written book content");
        };
        assert_eq!(content.generation, 1);
        // A copy of a copy cannot be cloned again.
        assert!(
            crafter
                .craft(&[written_book(2), stack("writable_book", 1)], 2)
                .is_empty()
        );
        // The original must be a written book, and at least one blank book is needed.
        assert!(
            crafter
                .craft(&[stack("writable_book", 1), stack("writable_book", 1)], 2)
                .is_empty()
        );
    }

    #[test]
    fn banner_duplication_needs_one_patterned_and_one_blank_banner() {
        let crafter = crafter();
        let out = crafter.craft(&[stack("white_banner", 1), decorated_banner()], 2);
        assert_eq!(out.name(), Some("minecraft:white_banner"));
        assert_eq!(banner_layers(&out).len(), 1);
        assert_eq!(out.count, 2, "the decorated banner and its copy");
        assert!(
            crafter
                .craft(&[decorated_banner(), decorated_banner()], 2)
                .is_empty()
        );
        assert!(
            crafter
                .craft(&[stack("white_banner", 1), stack("white_banner", 1)], 2)
                .is_empty()
        );
    }

    #[test]
    fn a_shield_takes_the_banner_patterns_and_base_colour() {
        let crafter = crafter();
        let out = crafter.craft(&[stack("shield", 1), decorated_banner()], 2);
        assert_eq!(out.name(), Some("minecraft:shield"));
        assert_eq!(out.count, 1);
        assert_eq!(banner_layers(&out).len(), 1);
        assert_eq!(
            out.effective_component(component_ids::BASE_COLOR),
            Some(Component::Opaque(Tag::String("white".to_owned())))
        );
        // A blank banner still sets the base colour (vanilla's matches does not require layers).
        let plain = crafter.craft(&[stack("shield", 1), stack("white_banner", 1)], 2);
        assert_eq!(plain.name(), Some("minecraft:shield"));
        assert!(banner_layers(&plain).is_empty());
        assert_eq!(
            plain.effective_component(component_ids::BASE_COLOR),
            Some(Component::Opaque(Tag::String("white".to_owned())))
        );
        // An already decorated shield does not take another banner.
        assert!(crafter.craft(&[out, decorated_banner()], 2).is_empty());
    }

    #[test]
    fn map_extending_needs_eight_paper_and_a_saved_map() {
        let crafter = crafter();
        let mut map = stack("filled_map", 1);
        ferrite_item::set_map_id(&mut map, 7);
        let mut grid: Vec<ItemStack> = (0..8).map(|_| stack("paper", 1)).collect();
        grid.push(map);
        let out = crafter.craft(&grid, 3);
        assert_eq!(out.name(), Some("minecraft:filled_map"));
        assert_eq!(ferrite_item::map_id(&out), Some(7));
        assert_eq!(
            ferrite_item::map_post_processing(&out),
            Some(ferrite_item::MapPostProcessing::Scale)
        );
        // Seven paper, or a map without a saved id, do not extend.
        let mut short: Vec<ItemStack> = (0..7).map(|_| stack("paper", 1)).collect();
        short.push(stack("filled_map", 1));
        short.push(stack("paper", 1));
        assert!(crafter.craft(&short, 3).is_empty());
        let mut unsaved: Vec<ItemStack> = (0..8).map(|_| stack("paper", 1)).collect();
        unsaved.push(stack("filled_map", 1));
        assert!(crafter.craft(&unsaved, 3).is_empty());
    }

    #[test]
    fn firework_stars_rockets_and_fades_use_vanilla_colours() {
        let crafter = crafter();
        let mut grid = vec![ItemStack::empty(); 9];
        grid[0] = stack("gunpowder", 1);
        grid[1] = stack("red_dye", 1);
        grid[2] = stack("gold_nugget", 1);
        grid[3] = stack("diamond", 1);
        grid[4] = stack("glowstone_dust", 1);
        let star = crafter.craft(&grid, 3);
        assert_eq!(star.name(), Some("minecraft:firework_star"));
        let Some(Component::Opaque(Tag::Compound(explosion))) =
            star.effective_component(component_ids::FIREWORK_EXPLOSION)
        else {
            panic!("the star gets a firework explosion");
        };
        assert_eq!(
            explosion.get("shape"),
            Some(&Tag::String("star".to_owned()))
        );
        assert_eq!(
            explosion.get("colors"),
            Some(&Tag::IntArray(vec![0xB02E26]))
        );
        assert_eq!(explosion.get("has_trail"), Some(&Tag::Byte(1)));
        assert_eq!(explosion.get("has_twinkle"), Some(&Tag::Byte(1)));

        let mut rocket_grid = vec![ItemStack::empty(); 9];
        rocket_grid[0] = stack("paper", 1);
        rocket_grid[1] = stack("gunpowder", 1);
        rocket_grid[2] = star.clone();
        let rocket = crafter.craft(&rocket_grid, 3);
        assert_eq!(rocket.name(), Some("minecraft:firework_rocket"));
        assert_eq!(rocket.count, 3);
        let Some(Component::Opaque(Tag::Compound(fireworks))) =
            rocket.effective_component(component_ids::FIREWORKS)
        else {
            panic!("the rocket gets fireworks data");
        };
        assert_eq!(fireworks.get("flight_duration"), Some(&Tag::Int(1)));
        assert!(matches!(
            fireworks.get("explosions"),
            Some(Tag::List(List::Compound(explosions))) if explosions.len() == 1
        ));

        let faded = crafter.craft(&[star, stack("blue_dye", 1)], 2);
        let Some(Component::Opaque(Tag::Compound(explosion))) =
            faded.effective_component(component_ids::FIREWORK_EXPLOSION)
        else {
            panic!("the faded star keeps its explosion");
        };
        assert_eq!(
            explosion.get("fade_colors"),
            Some(&Tag::IntArray(vec![0x3C44AA]))
        );
        assert_eq!(
            explosion.get("colors"),
            Some(&Tag::IntArray(vec![0xB02E26])),
            "fading adds colours without replacing the burst colours"
        );
    }

    #[test]
    fn a_netherite_upgrade_keeps_the_enchantments_of_the_diamond_tool() {
        // Regression: the smithing result used to be a fresh stack, so the upgrade dropped them.
        let crafter = crafter();
        let mut sword = stack("diamond_sword", 1);
        let mut enchants = ferrite_item::Enchantments::new();
        enchants.set("minecraft:sharpness", 5);
        sword.components.insert(
            component_ids::ENCHANTMENTS,
            Component::Enchantments(enchants),
        );
        let template = stack("netherite_upgrade_smithing_template", 1);
        let out = crafter
            .smithing(&template, &sword, &stack("netherite_ingot", 1))
            .expect("the vanilla netherite upgrade");
        assert_eq!(out.name(), Some("minecraft:netherite_sword"));
        assert!(matches!(
            out.effective_component(component_ids::ENCHANTMENTS),
            Some(Component::Enchantments(e)) if e.level("minecraft:sharpness") == Some(5)
        ));
    }
}
