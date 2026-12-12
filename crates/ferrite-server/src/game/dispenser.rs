//! Droppers and dispensers (vanilla `DropperBlockEntity`/`DispenserBlockEntity`).
//!
//! Both are nine-slot block entities that fire one item when a redstone signal rises. A dropper
//! moves the item into the container it faces (or drops it on the ground); a dispenser uses the
//! item's own behaviour: arrows fly, eggs and snowballs are thrown, splash potions burst, fire
//! charges light the facing block, and everything else is dropped like a dropper.

use ferrite_data::blocks;
use ferrite_entity::Rng;
use ferrite_item::ItemStack;
use ferrite_math::Vec3;
use ferrite_nbt::Tag;
use std::collections::HashMap;
use uuid::Uuid;

use super::anvil::AnvilChunkSource;
use super::block_container;
use super::redstone::{Redstone, RedstoneWorld};
use ferrite_region::ChunkPos;

/// Slots of one dropper or dispenser.
pub const SIZE: usize = 9;

/// Which of the three redstone-triggered blocks this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dropper,
    Dispenser,
    Crafter,
}

impl Kind {
    pub fn block(self) -> &'static str {
        match self {
            Self::Dropper => "minecraft:dropper",
            Self::Dispenser => "minecraft:dispenser",
            Self::Crafter => "minecraft:crafter",
        }
    }
}

/// The block entity state of a dropper or dispenser, or of a crafter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DispenserData {
    pub items: Vec<ItemStack>,
    /// Vanilla `CrafterBlockEntity.disabledSlots`: one bit per crafter input. Always 0 for a
    /// dropper or dispenser.
    pub disabled: u16,
    /// The player who placed a crafter, for `crafter_recipe_crafted`.
    pub owner: Option<Uuid>,
}

fn uuid_words(uuid: Uuid) -> Vec<i32> {
    let value = uuid.as_u128();
    vec![
        (value >> 96) as u32 as i32,
        (value >> 64) as u32 as i32,
        (value >> 32) as u32 as i32,
        value as u32 as i32,
    ]
}

fn uuid_from_words(words: &[i32]) -> Option<Uuid> {
    let [a, b, c, d] = words else {
        return None;
    };
    Some(Uuid::from_u128(
        (u128::from(*a as u32) << 96)
            | (u128::from(*b as u32) << 64)
            | (u128::from(*c as u32) << 32)
            | u128::from(*d as u32),
    ))
}

/// What a trigger did with one item.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// A dispenser arrow, with its spawn position and velocity.
    Arrow { pos: [f64; 3], velocity: [f64; 3] },
    /// An egg or snowball (`ProjectileDispenseBehavior`): the dedicated projectile leaves the
    /// dispenser; `direction` is the facing step that [`shoot_velocity`] turns into a velocity.
    Throw {
        kind: ferrite_entity::arrow::Kind,
        /// The chicken variant of a brown or blue egg.
        egg_variant: Option<u8>,
        pos: [f64; 3],
        direction: [f64; 3],
    },
    /// A splash or lingering potion to burst at the facing block.
    Splash { pos: [f64; 3], stack: ItemStack },
    /// A fire charge: a small fireball leaves the dispenser face (`DispenserBlock` fire charge).
    Fire { pos: [f64; 3], velocity: [f64; 3] },
    /// A block placed directly into air by a specialized dispense behaviour (`CarvedPumpkin`, etc.).
    PlaceBlock { pos: [i32; 3], state: u16 },
    /// A dropper (or an ordinary dispenser item) to eject.
    Drop {
        pos: [f64; 3],
        velocity: [f64; 3],
        stack: ItemStack,
    },
    /// Several effects of one dispense (a bucket placed and its empty remainder ejected).
    Many(Vec<Action>),
    /// A TNT block or item lit at the block: it becomes a primed TNT entity.
    PrimeTnt { pos: [i32; 3] },
    /// Bone meal grew something at `at`: the blocks that changed, and a stage-1 sapling the region
    /// has to grow into a tree.
    BoneMeal {
        at: [i32; 3],
        changed: Vec<[i32; 3]>,
        tree: Option<[i32; 3]>,
    },
    /// A boat or minecart entity placed by its dispense behaviour.
    Vehicle {
        name: String,
        pos: [f64; 3],
        yaw: f32,
    },
    /// A spawn egg's mob, placed at the facing block.
    SpawnMob {
        kind: ferrite_entity::mob::MobKind,
        pos: [f64; 3],
    },
    /// Armor or another wearable dispensed at the facing block: the region puts it on the first
    /// player or mob there that has the slot free, else ejects it (`EquipmentDispenseItemBehavior`).
    Equip {
        at: [i32; 3],
        stack: ItemStack,
        slot: ferrite_entity::EquipmentSlot,
        eject: [f64; 3],
        velocity: [f64; 3],
    },
    /// A firework rocket launched along `direction` (`FireworkRocketItem` dispense config:
    /// power 0.5, uncertainty 1.0).
    Firework {
        pos: [f64; 3],
        direction: [f64; 3],
        flight: u8,
        explosions: u8,
    },
    /// Shears used on whatever stands in the facing block (`ShearsDispenseItemBehavior`): the
    /// region shears the first shearable entity and wears the shears, else plays the failure click.
    Shear { at: [i32; 3] },
    /// A chest for a tame donkey, mule or llama in the facing block (`ChestedHorse`); ejected
    /// like a plain item when none stands there.
    HorseChest {
        at: [i32; 3],
        stack: ItemStack,
        eject: [f64; 3],
        velocity: [f64; 3],
    },
    /// A brush on whatever stands in the facing block (`BrushItem` dispense): an adult
    /// armadillo sheds a scute and the brush wears by sixteen.
    Brush { at: [i32; 3] },
    /// A level event with no block change of its own (honeycomb's wax-on `3003`).
    Event { event: i32, at: [i32; 3], data: i32 },
    /// The behaviour had nothing to act on (the failure click, `DispenserBlock` `1001`).
    Failed,
    /// The dispenser had no item to give (vanilla plays only the failure click).
    Empty,
    /// Nothing could move (a blocked facing side).
    Nothing,
}

fn name_at(source: &AnvilChunkSource, [x, y, z]: [i32; 3]) -> Option<&'static str> {
    source
        .block(x, y, z)
        .and_then(|state| u16::try_from(state).ok())
        .and_then(blocks::state)
        .map(|(name, _)| name)
}

fn property_at<'a>(source: &AnvilChunkSource, [x, y, z]: [i32; 3], key: &str) -> Option<&'a str> {
    let state = u16::try_from(source.block(x, y, z)?).ok()?;
    let (_, props) = blocks::state(state)?;
    props
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, value)| *value)
}

/// The block a dropper, dispenser, or crafter faces, as an offset.
pub fn facing(source: &AnvilChunkSource, [x, y, z]: [i32; 3]) -> Option<[i32; 3]> {
    if let Some(dir) = property_at(source, [x, y, z], "facing") {
        return Some(match dir {
            "down" => [0, -1, 0],
            "up" => [0, 1, 0],
            "north" => [0, 0, -1],
            "south" => [0, 0, 1],
            "west" => [-1, 0, 0],
            "east" => [1, 0, 0],
            _ => return None,
        });
    }
    // Crafter uses `orientation` (`front_top`, e.g. `north_up`, `down_north`).
    let front = property_at(source, [x, y, z], "orientation")?
        .split('_')
        .next()?;
    Some(match front {
        "down" => [0, -1, 0],
        "up" => [0, 1, 0],
        "north" => [0, 0, -1],
        "south" => [0, 0, 1],
        "west" => [-1, 0, 0],
        "east" => [1, 0, 0],
        _ => return None,
    })
}

/// The dropper, dispenser, or crafter at a block name.
pub fn kind(name: &str) -> Option<Kind> {
    match name {
        "minecraft:dropper" => Some(Kind::Dropper),
        "minecraft:dispenser" => Some(Kind::Dispenser),
        "minecraft:crafter" => Some(Kind::Crafter),
        _ => None,
    }
}

/// Reads a dropper's, dispenser's or crafter's items and disabled slots.
pub fn load(source: &AnvilChunkSource, [x, y, z]: [i32; 3]) -> DispenserData {
    let disabled = match source
        .block_entity(x, y, z)
        .and_then(|entity| entity.data.get("disabled_slots").cloned())
    {
        Some(Tag::IntArray(indices)) => {
            indices
                .into_iter()
                .fold(0, |mask, slot| match usize::try_from(slot) {
                    Ok(slot) if slot < ferrite_inventory::CRAFTER_SLOTS => mask | (1 << slot),
                    _ => mask,
                })
        }
        _ => 0,
    };
    let owner = match source
        .block_entity(x, y, z)
        .and_then(|entity| entity.data.get("owner").cloned())
    {
        Some(Tag::IntArray(words)) => uuid_from_words(&words),
        _ => None,
    };
    DispenserData {
        items: block_container::load_slots(source, [x, y, z], SIZE),
        disabled,
        owner,
    }
}

/// Records the player who placed a crafter, so its crafts complete `crafter_recipe_crafted`.
pub fn set_owner(source: &AnvilChunkSource, [x, y, z]: [i32; 3], owner: Uuid) {
    super::block_entities_extra::ensure_by_block(source, [x, y, z], "minecraft:crafter");
    let words = uuid_words(owner);
    let result = source.update_block_entity(x, y, z, |entity| {
        let Some(entity) = entity else {
            return (false, ());
        };
        entity.data.insert("owner".into(), Tag::IntArray(words));
        (true, ())
    });
    if let Err(error) = result {
        tracing::warn!(x, y, z, %error, "could not store crafter owner");
    }
}

/// Writes the items back, keeping the block entity's other NBT. A crafter also stores its
/// disabled slots as vanilla's `disabled_slots` int array.
pub fn store(source: &AnvilChunkSource, [x, y, z]: [i32; 3], kind: Kind, data: &DispenserData) {
    block_container::store_slots(source, [x, y, z], kind.block(), &data.items);
    if kind != Kind::Crafter {
        return;
    }
    let indices: Vec<i32> = (0..ferrite_inventory::CRAFTER_SLOTS)
        .filter(|slot| data.disabled & (1 << slot) != 0)
        .map(|slot| slot as i32)
        .collect();
    let result = source.update_block_entity(x, y, z, |entity| {
        let Some(entity) = entity else {
            return (false, ());
        };
        entity
            .data
            .insert("disabled_slots".into(), Tag::IntArray(indices));
        (true, ())
    });
    if let Err(error) = result {
        tracing::warn!(x, y, z, %error, "could not store crafter disabled slots");
    }
}

/// Vanilla `DispenserBlockEntity.getRandomSlot`: the first non-empty slot (the vanilla random
/// choice only changes which of several stacks fires).
fn first_slot(items: &[ItemStack]) -> Option<usize> {
    items.iter().position(|stack| !stack.is_empty())
}

fn center([x, y, z]: [i32; 3], offset: [i32; 3]) -> [f64; 3] {
    [
        f64::from(x) + 0.5 + f64::from(offset[0]) * 0.6,
        f64::from(y) + 0.5 + f64::from(offset[1]) * 0.6,
        f64::from(z) + 0.5 + f64::from(offset[2]) * 0.6,
    ]
}

/// `ProjectileItem.DispenseConfig.DEFAULT` position: the block centre moved 0.7 along the facing
/// and 0.1 up (`DispenserBlock.getDispensePosition(source, 0.7, (0, 0.1, 0))`).
fn projectile_position([x, y, z]: [i32; 3], offset: [i32; 3]) -> [f64; 3] {
    [
        f64::from(x) + 0.5 + f64::from(offset[0]) * 0.7,
        f64::from(y) + 0.5 + f64::from(offset[1]) * 0.7 + 0.1,
        f64::from(z) + 0.5 + f64::from(offset[2]) * 0.7,
    ]
}

/// `ProjectileItem.DispenseConfig.DEFAULT` power.
pub const PROJECTILE_POWER: f64 = 1.1;
/// `ProjectileItem.DispenseConfig.DEFAULT` uncertainty.
pub const PROJECTILE_UNCERTAINTY: f64 = 6.0;

/// `Projectile.getMovementToShoot`: the normalized direction plus a triangular deviation of
/// `0.0172275 * uncertainty` on every axis, scaled by `power`.
pub fn shoot_velocity(
    direction: [f64; 3],
    power: f64,
    uncertainty: f64,
    rng: &mut Rng,
) -> [f64; 3] {
    let length = direction.iter().map(|c| c * c).sum::<f64>().sqrt();
    let spread = 0.017_227_5 * uncertainty;
    let mut out = [0.0; 3];
    for (axis, value) in out.iter_mut().enumerate() {
        let unit = if length < 1.0e-5 {
            0.0
        } else {
            direction[axis] / length
        };
        *value = (unit + rng.triangle(0.0, spread)) * power;
    }
    out
}

/// Vanilla `DispenserBlock.dispenseFrom`: consumes one item and reports what the region must
/// spawn or apply. `dropper` containers receive the item through [`hopper`](super::hopper)'s
/// insertion rules.
pub fn dispense(source: &AnvilChunkSource, pos: [i32; 3], kind: Kind, peaceful: bool) -> Action {
    let Some(offset) = facing(source, pos) else {
        return Action::Nothing;
    };
    let target = [pos[0] + offset[0], pos[1] + offset[1], pos[2] + offset[2]];
    let mut data = load(source, pos);
    let Some(slot) = first_slot(&data.items) else {
        return if kind == Kind::Crafter {
            Action::Nothing
        } else {
            Action::Empty
        };
    };
    let name = data.items[slot]
        .name()
        .map(|name| name.strip_prefix("minecraft:").unwrap_or(name).to_owned())
        .unwrap_or_default();

    // Vanilla `CrafterBlock.dispenseFrom`: match the 3x3 grid against crafting recipes, consume 1
    // from each occupied slot, and insert the output into the facing container or eject it.
    if kind == Kind::Crafter {
        // Disabled inputs neither craft nor get consumed (vanilla `CrafterBlockEntity`
        // `getNonEmptyItems` skips them).
        let grid: Vec<ItemStack> = data
            .items
            .iter()
            .enumerate()
            .map(|(slot, item)| {
                if data.disabled & (1 << slot) != 0 {
                    ItemStack::empty()
                } else {
                    item.clone()
                }
            })
            .collect();
        let output = super::crafting::crafter().craft(&grid, 3);
        if output.is_empty() {
            return Action::Nothing;
        }
        if let Some(owner) = data.owner
            && let Some(recipe) = super::crafting::crafter_recipe(&grid, 3)
        {
            super::recipe_unlock::push_plain(
                owner,
                super::recipe_unlock::PlainEvent {
                    trigger: "minecraft:crafter_recipe_crafted",
                    table: Some(recipe),
                    item: output.name().map(str::to_owned),
                    ..Default::default()
                },
            );
        }
        for (slot, item) in data.items.iter_mut().enumerate() {
            if data.disabled & (1 << slot) != 0 {
                continue;
            }
            if !item.is_empty() {
                item.count -= 1;
                if item.count <= 0 {
                    *item = ItemStack::empty();
                }
            }
        }
        store(source, pos, kind, &data);
        if let Some(target_name) = name_at(source, target)
            && let Some(size) = block_container::inventory_slots(target_name)
        {
            let mut target_items = block_container::load_slots(source, target, size);
            if block_container::accepts(target_name, &output) {
                match super::hopper::insert(&mut target_items, output.clone()) {
                    None => {
                        block_container::store_slots(source, target, target_name, &target_items);
                        return Action::Nothing;
                    }
                    Some(rem) if rem.count < output.count => {
                        block_container::store_slots(source, target, target_name, &target_items);
                        return Action::Drop {
                            pos: center(pos, offset),
                            velocity: [
                                f64::from(offset[0]) * 0.25,
                                f64::from(offset[1]) * 0.25 + 0.1,
                                f64::from(offset[2]) * 0.25,
                            ],
                            stack: rem,
                        };
                    }
                    _ => {}
                }
            }
        }
        return Action::Drop {
            pos: center(pos, offset),
            velocity: [
                f64::from(offset[0]) * 0.25,
                f64::from(offset[1]) * 0.25 + 0.1,
                f64::from(offset[2]) * 0.25,
            ],
            stack: output,
        };
    }

    // A dropper always tries the facing container first, and drops the item when that fails.
    if kind == Kind::Dropper {
        if let Some(target_name) = name_at(source, target)
            && let Some(size) = block_container::inventory_slots(target_name)
        {
            let mut target_items = block_container::load_slots(source, target, size);
            let mut one = data.items[slot].clone();
            one.count = 1;
            if block_container::accepts(target_name, &one)
                && super::hopper::insert(&mut target_items, one).is_none()
            {
                data.items[slot].count -= 1;
                if data.items[slot].count <= 0 {
                    data.items[slot] = ItemStack::empty();
                }
                block_container::store_slots(source, target, target_name, &target_items);
                store(source, pos, kind, &data);
                return Action::Nothing;
            }
        }
        return eject(&mut data, source, pos, kind, slot, offset);
    }

    if kind == Kind::Dispenser && name == "chest" {
        let single = one(data.items[slot].clone());
        data.items[slot].count -= 1;
        if data.items[slot].count <= 0 {
            data.items[slot] = ItemStack::empty();
        }
        store(source, pos, kind, &data);
        return Action::HorseChest {
            at: target,
            stack: single,
            eject: center(pos, offset),
            velocity: [
                f64::from(offset[0]) * 0.2,
                f64::from(offset[1]) * 0.2,
                f64::from(offset[2]) * 0.2,
            ],
        };
    }
    if kind == Kind::Dispenser
        && name != "carved_pumpkin"
        && !(name == "wither_skeleton_skull" && block_is_air(source, target))
        && let Some(worn) = match ferrite_inventory::equipment_slot(&data.items[slot]) {
            "feet" => Some(ferrite_entity::EquipmentSlot::Feet),
            "legs" => Some(ferrite_entity::EquipmentSlot::Legs),
            "chest" => Some(ferrite_entity::EquipmentSlot::Chest),
            "head" => Some(ferrite_entity::EquipmentSlot::Head),
            "body" => Some(ferrite_entity::EquipmentSlot::Body),
            "saddle" => Some(ferrite_entity::EquipmentSlot::Saddle),
            _ => None,
        }
    {
        let single = one(data.items[slot].clone());
        data.items[slot].count -= 1;
        if data.items[slot].count <= 0 {
            data.items[slot] = ItemStack::empty();
        }
        store(source, pos, kind, &data);
        return Action::Equip {
            at: target,
            stack: single,
            slot: worn,
            eject: center(pos, offset),
            velocity: [
                f64::from(offset[0]) * 0.2,
                f64::from(offset[1]) * 0.2,
                f64::from(offset[2]) * 0.2,
            ],
        };
    }
    if kind == Kind::Dispenser
        && name == "wither_skeleton_skull"
        && let Some(action) = wither_skull(source, pos, kind, &mut data, slot, target, peaceful)
    {
        return action;
    }
    if let Some(action) = special(source, pos, kind, &mut data, slot, &name, target) {
        return action;
    }

    let action = match name.as_str() {
        "arrow" => Action::Arrow {
            pos: center(pos, offset),
            velocity: [
                f64::from(offset[0]) * 1.1,
                f64::from(offset[1]) * 1.1,
                f64::from(offset[2]) * 1.1,
            ],
        },
        "egg" | "brown_egg" | "blue_egg" | "snowball" => Action::Throw {
            kind: if name == "snowball" {
                ferrite_entity::arrow::Kind::Snowball
            } else {
                ferrite_entity::arrow::Kind::Egg
            },
            egg_variant: ferrite_entity::arrow::egg_variant_of(&format!("minecraft:{name}")),
            pos: projectile_position(pos, offset),
            direction: [
                f64::from(offset[0]),
                f64::from(offset[1]),
                f64::from(offset[2]),
            ],
        },
        "splash_potion" | "lingering_potion" => Action::Splash {
            pos: center(pos, offset),
            stack: one(data.items[slot].clone()),
        },
        "fire_charge" => Action::Fire {
            pos: center(pos, offset),
            velocity: [
                f64::from(offset[0]) * 0.3,
                f64::from(offset[1]) * 0.3,
                f64::from(offset[2]) * 0.3,
            ],
        },
        "carved_pumpkin" | "jack_o_lantern" => {
            if name_at(source, target) != Some("minecraft:air") {
                return Action::Nothing;
            }
            let facing_name = property_at(source, pos, "facing").unwrap_or("north");
            let horiz_facing = match facing_name {
                "south" | "west" | "east" => facing_name,
                _ => "north",
            };
            let pumpkin_id = format!("minecraft:{name}");
            let Some(pumpkin_state) = blocks::state_id(&pumpkin_id, &[("facing", horiz_facing)])
                .or_else(|| blocks::default_state(&pumpkin_id))
            else {
                return eject(&mut data, source, pos, kind, slot, offset);
            };
            if super::golem::can_spawn_with_pumpkin(target, pumpkin_state, |x, y, z| {
                source.block(x, y, z).and_then(|s| u16::try_from(s).ok())
            }) {
                Action::PlaceBlock {
                    pos: target,
                    state: pumpkin_state,
                }
            } else {
                return eject(&mut data, source, pos, kind, slot, offset);
            }
        }
        _ => return eject(&mut data, source, pos, kind, slot, offset),
    };
    data.items[slot].count -= 1;
    if data.items[slot].count <= 0 {
        data.items[slot] = ItemStack::empty();
    }
    store(source, pos, kind, &data);
    action
}

fn block_is_air(source: &AnvilChunkSource, pos: [i32; 3]) -> bool {
    state_at(source, pos).is_some_and(|s| ferrite_data::block_props::get(s).is_air)
}

/// `ItemStack.hurtAndBreak(1)`: one point of damage, and the last point breaks the item.
fn hurt_and_break(item: &mut ItemStack) {
    hurt_and_break_by(item, 1);
}

fn hurt_and_break_by(item: &mut ItemStack, amount: i32) {
    let worn = item.damage() + amount;
    if item.max_damage().is_some_and(|max| worn >= max) {
        *item = ItemStack::empty();
    } else {
        item.components.insert(
            ferrite_item::component_ids::DAMAGE,
            ferrite_item::Component::Damage(worn),
        );
    }
}

/// Wears the dispenser's first pair of shears by one (a successful `ShearsDispenseItemBehavior`).
pub fn wear_shears(source: &AnvilChunkSource, pos: [i32; 3]) {
    wear_item(source, pos, "minecraft:shears", 1);
}

/// Wears the dispenser's first `name` item by `amount` points.
pub fn wear_item(source: &AnvilChunkSource, pos: [i32; 3], name: &str, amount: i32) {
    let mut data = load(source, pos);
    if let Some(slot) = data
        .items
        .iter()
        .position(|stack| stack.name() == Some(name))
    {
        hurt_and_break_by(&mut data.items[slot], amount);
        store(source, pos, Kind::Dispenser, &data);
    }
}

/// Reads the facing block's state.
fn state_at(source: &AnvilChunkSource, pos: [i32; 3]) -> Option<u16> {
    source
        .block(pos[0], pos[1], pos[2])
        .and_then(|state| u16::try_from(state).ok())
}

/// Fire placement checks over a bare chunk source.
struct SourceFire<'a>(&'a AnvilChunkSource);

impl super::fire::FireWorld for SourceFire<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> Option<u16> {
        state_at(self.0, [x, y, z])
    }
    fn set_block(&mut self, x: i32, y: i32, z: i32, state: u16) {
        let _ = self.0.set_block(x, y, z, u32::from(state));
    }
    fn owns(&self, _x: i32, _z: i32) -> bool {
        true
    }
}

/// Vanilla `DefaultDispenseItemBehavior.consumeWithRemainder`: one item is used up and its
/// remainder (an empty bucket) takes its place, joins another stack, or is ejected.
fn consume_with_remainder(
    data: &mut DispenserData,
    slot: usize,
    remainder: ItemStack,
    pos: [i32; 3],
    offset: [i32; 3],
) -> Option<Action> {
    data.items[slot].count -= 1;
    if data.items[slot].count <= 0 {
        data.items[slot] = remainder;
        return None;
    }
    let left = super::hopper::insert(&mut data.items, remainder)?;
    Some(Action::Drop {
        pos: center(pos, offset),
        velocity: [
            f64::from(offset[0]) * 0.2,
            f64::from(offset[1]) * 0.2,
            f64::from(offset[2]) * 0.2,
        ],
        stack: left,
    })
}

fn with_remainder(
    source: &AnvilChunkSource,
    pos: [i32; 3],
    kind: Kind,
    data: &mut DispenserData,
    slot: usize,
    remainder: &str,
    first: Action,
) -> Action {
    let offset = facing(source, pos).unwrap_or([0, 1, 0]);
    let leftover = ItemStack::from_name(remainder)
        .and_then(|bucket| consume_with_remainder(data, slot, bucket, pos, offset));
    store(source, pos, kind, data);
    match leftover {
        Some(drop) => Action::Many(vec![first, drop]),
        None => first,
    }
}

/// Vanilla `DispenseItemBehavior` entries that act on the facing block: buckets, flint and
/// steel, bone meal, TNT and glowstone. `None` means the item has no such behaviour here (or it
/// does not apply), so the caller falls back to the default: the item is ejected.
/// `WitherSkullBlock` dispense behaviour: a skull is placed only where it would complete the
/// wither pattern and the world allows the summon (`canSpawnMob`: the soul sand T below, at least
/// two blocks above the bottom of the world, never in Peaceful). Otherwise it is worn like any
/// other head equipment.
fn wither_skull(
    source: &AnvilChunkSource,
    pos: [i32; 3],
    kind: Kind,
    data: &mut DispenserData,
    slot: usize,
    target: [i32; 3],
    peaceful: bool,
) -> Option<Action> {
    let state = state_at(source, target)?;
    let flags = ferrite_data::block_props::get(state);
    let base = super::golem::can_spawn_wither(target, |x, y, z| state_at(source, [x, y, z]));
    let d = [target[0] - pos[0], target[1] - pos[1], target[2] - pos[2]];
    if !flags.is_air || peaceful || target[1] < source.dimension().min_y() + 2 || !base {
        let single = one(data.items[slot].clone());
        data.items[slot].count -= 1;
        if data.items[slot].count <= 0 {
            data.items[slot] = ItemStack::empty();
        }
        store(source, pos, kind, data);
        return Some(Action::Equip {
            at: target,
            stack: single,
            slot: ferrite_entity::EquipmentSlot::Head,
            eject: center(pos, d),
            velocity: [
                f64::from(d[0]) * 0.2,
                f64::from(d[1]) * 0.2,
                f64::from(d[2]) * 0.2,
            ],
        });
    }
    // `Direction.getOpposite().get2DDataValue() * 4` (south 0, west 1, north 2, east 3).
    let rotation = match d {
        [0, 0, -1] => 0,
        [1, 0, 0] => 4,
        [0, 0, 1] => 8,
        [-1, 0, 0] => 12,
        _ => 0,
    }
    .to_string();
    let skull = blocks::state_id("wither_skeleton_skull", &[("rotation", rotation.as_str())])?;
    data.items[slot].count -= 1;
    if data.items[slot].count <= 0 {
        data.items[slot] = ItemStack::empty();
    }
    store(source, pos, kind, data);
    Some(Action::PlaceBlock {
        pos: target,
        state: skull,
    })
}

fn special(
    source: &AnvilChunkSource,
    pos: [i32; 3],
    kind: Kind,
    data: &mut DispenserData,
    slot: usize,
    name: &str,
    target: [i32; 3],
) -> Option<Action> {
    let state = state_at(source, target)?;
    let (block, props) = blocks::state(state)?;
    let block_flags = ferrite_data::block_props::get(state);
    match name {
        // `BucketItem.emptyContents`: fluid goes into air or a replaceable block.
        "water_bucket" | "lava_bucket" | "powder_snow_bucket" => {
            if !(block_flags.is_air || block_flags.replaceable) {
                return None;
            }
            let placed = blocks::default_state(match name {
                "water_bucket" => "water",
                "lava_bucket" => "lava",
                _ => "powder_snow",
            })?;
            Some(with_remainder(
                source,
                pos,
                kind,
                data,
                slot,
                "minecraft:bucket",
                Action::PlaceBlock {
                    pos: target,
                    state: placed,
                },
            ))
        }
        // `BucketPickup.pickupBlock`: a source block of water or lava, or powder snow.
        "bucket" => {
            let source_block = props.iter().any(|(k, v)| *k == "level" && *v == "0");
            let filled = match block {
                "minecraft:water" if source_block => "minecraft:water_bucket",
                "minecraft:lava" if source_block => "minecraft:lava_bucket",
                "minecraft:powder_snow" => "minecraft:powder_snow_bucket",
                _ => return None,
            };
            let air = blocks::default_state("air")?;
            Some(with_remainder(
                source,
                pos,
                kind,
                data,
                slot,
                filled,
                Action::PlaceBlock {
                    pos: target,
                    state: air,
                },
            ))
        }
        // `FlintAndSteelItem` behaviour: fire on a valid spot, a candle or campfire lit, TNT primed.
        "flint_and_steel" => {
            let fire = SourceFire(source);
            let action = if super::fire::can_be_placed_at(&fire, target) {
                let soul_base =
                    blocks::state(state_at(source, [target[0], target[1] - 1, target[2]])?)
                        .is_some_and(|(below, _)| {
                            matches!(below, "minecraft:soul_sand" | "minecraft:soul_soil")
                        });
                let fire_state =
                    blocks::default_state(if soul_base { "soul_fire" } else { "fire" })?;
                Action::PlaceBlock {
                    pos: target,
                    state: fire_state,
                }
            } else if (block.ends_with("campfire") || block.ends_with("candle"))
                && props.iter().any(|(k, v)| *k == "lit" && *v == "false")
                && !props
                    .iter()
                    .any(|(k, v)| *k == "waterlogged" && *v == "true")
            {
                let mut wanted: Vec<(&str, &str)> = props.to_vec();
                for entry in &mut wanted {
                    if entry.0 == "lit" {
                        entry.1 = "true";
                    }
                }
                Action::PlaceBlock {
                    pos: target,
                    state: blocks::state_id(block, &wanted)?,
                }
            } else if block == "minecraft:tnt" {
                Action::Many(vec![
                    Action::PlaceBlock {
                        pos: target,
                        state: blocks::default_state("air")?,
                    },
                    Action::PrimeTnt { pos: target },
                ])
            } else {
                return Some(Action::Failed);
            };
            hurt_and_break(&mut data.items[slot]);
            store(source, pos, kind, data);
            Some(action)
        }
        // `BoneMealItem.growCrop`; a failure keeps the item.
        "bone_meal" => {
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos() as u64)
                ^ (pos[0] as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
                ^ (pos[2] as u64);
            let mut rng = Rng::new(seed);
            let Some(outcome) =
                super::special_items::apply_bone_meal(source, target, state, &mut rng)
            else {
                return Some(Action::Failed);
            };
            data.items[slot].count -= 1;
            if data.items[slot].count <= 0 {
                data.items[slot] = ItemStack::empty();
            }
            store(source, pos, kind, data);
            Some(Action::BoneMeal {
                at: target,
                changed: outcome.changes.iter().map(|(at, _)| *at).collect(),
                tree: outcome.grow_tree,
            })
        }
        // `TNT`: a primed TNT appears at the facing block, whatever is there.
        "tnt" => {
            data.items[slot].count -= 1;
            if data.items[slot].count <= 0 {
                data.items[slot] = ItemStack::empty();
            }
            store(source, pos, kind, data);
            Some(Action::PrimeTnt { pos: target })
        }
        // `BoatDispenseItemBehavior`: onto water in front, or onto air above water.
        _ if ferrite_entity::vehicle::is_boat_name(name) => {
            let d = [target[0] - pos[0], target[1] - pos[1], target[2] - pos[2]];
            let is_water = |s: u16| {
                ferrite_data::block_props::get(s)
                    .fluid
                    .is_some_and(|(kind, _, _)| {
                        matches!(
                            kind,
                            ferrite_data::block_props::FluidKind::Water
                                | ferrite_data::block_props::FluidKind::FlowingWater
                        )
                    })
            };
            let lift = if is_water(state) {
                1.0
            } else {
                let below = state_at(source, [target[0], target[1] - 1, target[2]])?;
                if !block_flags.is_air || !is_water(below) {
                    return None;
                }
                0.0
            };
            let width = ferrite_data::entity_props::by_name(name)?.width;
            let reach = 1.125 + f64::from(width) / 2.0;
            let at = [
                f64::from(pos[0]) + 0.5 + f64::from(d[0]) * reach,
                f64::from(pos[1]) + 0.5 + f64::from(d[1]) * 1.125 + lift,
                f64::from(pos[2]) + 0.5 + f64::from(d[2]) * reach,
            ];
            let yaw = match d {
                [0, _, -1] => 180.0,
                [-1, _, 0] => 90.0,
                [1, _, 0] => 270.0,
                _ => 0.0,
            };
            data.items[slot].count -= 1;
            if data.items[slot].count <= 0 {
                data.items[slot] = ItemStack::empty();
            }
            store(source, pos, kind, data);
            Some(Action::Vehicle {
                name: name.to_owned(),
                pos: at,
                yaw,
            })
        }
        // `MinecartDispenseItemBehavior`: onto a rail in front or the rail below an air cell.
        _ if ferrite_entity::vehicle::is_minecart_name(name) => {
            let d = [target[0] - pos[0], target[1] - pos[1], target[2] - pos[2]];
            let is_rail = |b: &str| {
                matches!(
                    b,
                    "minecraft:rail"
                        | "minecraft:powered_rail"
                        | "minecraft:detector_rail"
                        | "minecraft:activator_rail"
                )
            };
            let ascending = |props: &[(&str, &str)]| {
                props
                    .iter()
                    .any(|(k, v)| *k == "shape" && v.starts_with("ascending"))
            };
            let lift = if is_rail(block) {
                if ascending(props) { 0.6 } else { 0.1 }
            } else if block_flags.is_air {
                let (below, below_props) =
                    blocks::state(state_at(source, [target[0], target[1] - 1, target[2]])?)?;
                if !is_rail(below) {
                    return None;
                }
                if d[1] != -1 && ascending(below_props) {
                    -0.4
                } else {
                    -0.9
                }
            } else {
                return None;
            };
            let at = [
                f64::from(pos[0]) + 0.5 + f64::from(d[0]) * 1.125,
                f64::from(pos[1]) + 0.5 + f64::from(d[1]) * 1.125 + lift,
                f64::from(pos[2]) + 0.5 + f64::from(d[2]) * 1.125,
            ];
            data.items[slot].count -= 1;
            if data.items[slot].count <= 0 {
                data.items[slot] = ItemStack::empty();
            }
            store(source, pos, kind, data);
            Some(Action::Vehicle {
                name: name.to_owned(),
                pos: at,
                yaw: 0.0,
            })
        }
        // `SpawnEggItem` dispense behaviour: the mob appears at the facing block.
        _ if name.ends_with("_spawn_egg") => {
            let mob = ferrite_entity::mob::MobKind::from_name(name.strip_suffix("_spawn_egg")?)?;
            data.items[slot].count -= 1;
            if data.items[slot].count <= 0 {
                data.items[slot] = ItemStack::empty();
            }
            store(source, pos, kind, data);
            Some(Action::SpawnMob {
                kind: mob,
                pos: [
                    f64::from(target[0]) + 0.5,
                    f64::from(target[1]),
                    f64::from(target[2]) + 0.5,
                ],
            })
        }
        // `HoneycombItem` dispense: wax a copper block (wax-on event `3003`).
        "honeycomb" => {
            let short = block.strip_prefix("minecraft:")?;
            if short.starts_with("waxed_")
                || !(short.contains("copper") || short == "lightning_rod")
            {
                return None;
            }
            let waxed = blocks::state_id(&format!("waxed_{short}"), props)?;
            data.items[slot].count -= 1;
            if data.items[slot].count <= 0 {
                data.items[slot] = ItemStack::empty();
            }
            store(source, pos, kind, data);
            Some(Action::Many(vec![
                Action::PlaceBlock {
                    pos: target,
                    state: waxed,
                },
                Action::Event {
                    event: 3003,
                    at: target,
                    data: 0,
                },
            ]))
        }
        // `DispenseItemBehavior` for glass bottles: water at the facing block fills the bottle.
        "glass_bottle" => {
            // A full beehive gives honey instead: `honey_level` resets and a honey bottle remains.
            let full_hive = (block == "minecraft:beehive" || block == "minecraft:bee_nest")
                && props.iter().any(|(k, v)| *k == "honey_level" && *v == "5");
            if full_hive {
                let emptied = super::blocks::with_props(state, &[("honey_level", "0")])?;
                let honey = ItemStack::from_name("minecraft:honey_bottle")?;
                let offset = facing(source, pos).unwrap_or([0, 1, 0]);
                let leftover = consume_with_remainder(data, slot, honey, pos, offset);
                store(source, pos, kind, data);
                let mut actions = vec![Action::PlaceBlock {
                    pos: target,
                    state: emptied,
                }];
                actions.extend(leftover);
                return Some(Action::Many(actions));
            }
            let in_water = block_flags.fluid.is_some_and(|(kind, _, _)| {
                matches!(
                    kind,
                    ferrite_data::block_props::FluidKind::Water
                        | ferrite_data::block_props::FluidKind::FlowingWater
                )
            });
            if !in_water {
                return None;
            }
            let mut bottle = ItemStack::from_name("minecraft:potion")?;
            bottle.components.insert(
                ferrite_item::component_ids::POTION_CONTENTS,
                ferrite_item::Component::PotionContents(ferrite_item::PotionContents {
                    potion: Some("minecraft:water".into()),
                    ..Default::default()
                }),
            );
            let offset = facing(source, pos).unwrap_or([0, 1, 0]);
            let leftover = consume_with_remainder(data, slot, bottle, pos, offset);
            store(source, pos, kind, data);
            Some(leftover.unwrap_or(Action::Many(Vec::new())))
        }
        // `FireworkRocketItem` dispense config.
        "firework_rocket" => {
            let (flight, explosions) = match data.items[slot]
                .effective_component(ferrite_item::component_ids::FIREWORKS)
            {
                Some(ferrite_item::Component::Opaque(Tag::Compound(fireworks))) => (
                    match fireworks.get("flight_duration") {
                        Some(Tag::Int(n)) => (*n).clamp(0, 255) as u8,
                        Some(Tag::Byte(n)) => (*n).max(0) as u8,
                        _ => 1,
                    },
                    match fireworks.get("explosions") {
                        Some(Tag::List(ferrite_nbt::List::Compound(list))) => {
                            list.len().min(255) as u8
                        }
                        _ => 0,
                    },
                ),
                _ => (1, 0),
            };
            let offset = [target[0] - pos[0], target[1] - pos[1], target[2] - pos[2]];
            data.items[slot].count -= 1;
            if data.items[slot].count <= 0 {
                data.items[slot] = ItemStack::empty();
            }
            store(source, pos, kind, data);
            Some(Action::Firework {
                pos: [
                    f64::from(pos[0]) + 0.5 + f64::from(offset[0]) * 0.5,
                    f64::from(pos[1]) + 0.5 + f64::from(offset[1]) * 0.5 + 0.5,
                    f64::from(pos[2]) + 0.5 + f64::from(offset[2]) * 0.5,
                ],
                direction: [
                    f64::from(offset[0]),
                    f64::from(offset[1]),
                    f64::from(offset[2]),
                ],
                flight,
                explosions,
            })
        }
        // `ShulkerBoxDispenseBehavior`: the box is placed with its contents, facing the dispense
        // direction (up when the cell below the target is solid).
        _ if block_container::is_shulker_box(name) => {
            if !(block_flags.is_air || block_flags.replaceable) {
                return None;
            }
            let d = [target[0] - pos[0], target[1] - pos[1], target[2] - pos[2]];
            let below_empty = state_at(source, [target[0], target[1] - 1, target[2]])
                .is_some_and(|s| ferrite_data::block_props::get(s).is_air);
            let facing = if below_empty {
                match d {
                    [0, -1, 0] => "down",
                    [0, 1, 0] => "up",
                    [0, 0, -1] => "north",
                    [0, 0, 1] => "south",
                    [-1, 0, 0] => "west",
                    _ => "east",
                }
            } else {
                "up"
            };
            let placed = blocks::state_id(name, &[("facing", facing)])?;
            let contents: Vec<ItemStack> = match data.items[slot]
                .components
                .get(ferrite_item::component_ids::CONTAINER)
            {
                Some(ferrite_item::Component::Container(slots)) => slots.clone(),
                _ => Vec::new(),
            };
            data.items[slot].count -= 1;
            if data.items[slot].count <= 0 {
                data.items[slot] = ItemStack::empty();
            }
            store(source, pos, kind, data);
            let _ = source.set_block(target[0], target[1], target[2], u32::from(placed));
            if !contents.is_empty() {
                let mut slots = vec![ItemStack::empty(); 27];
                for (index, stack) in contents.into_iter().take(27).enumerate() {
                    slots[index] = stack;
                }
                block_container::store_slots(source, target, name, &slots);
            }
            Some(Action::Many(vec![Action::PlaceBlock {
                pos: target,
                state: placed,
            }]))
        }
        "brush" => Some(Action::Brush { at: target }),
        // `ShearsDispenseItemBehavior`: a full beehive is harvested here; entities are the region's.
        "shears" => {
            let honey = props.iter().any(|(k, v)| *k == "honey_level" && *v == "5");
            if (block == "minecraft:beehive" || block == "minecraft:bee_nest") && honey {
                let emptied = super::blocks::with_props(state, &[("honey_level", "0")])?;
                hurt_and_break(&mut data.items[slot]);
                store(source, pos, kind, data);
                let comb = ItemStack::from_name("minecraft:honeycomb")?.copy_with_count(3);
                return Some(Action::Many(vec![
                    Action::PlaceBlock {
                        pos: target,
                        state: emptied,
                    },
                    Action::Drop {
                        pos: [
                            f64::from(target[0]) + 0.5,
                            f64::from(target[1]) + 0.5,
                            f64::from(target[2]) + 0.5,
                        ],
                        velocity: [0.0, 0.1, 0.0],
                        stack: comb,
                    },
                ]));
            }
            Some(Action::Shear { at: target })
        }
        // A respawn anchor takes the glowstone as a charge; anything else ejects it.
        "glowstone" => {
            if block != "minecraft:respawn_anchor" {
                return None;
            }
            let charges: u8 = props
                .iter()
                .find(|(k, _)| *k == "charges")
                .and_then(|(_, v)| v.parse().ok())?;
            if charges >= 4 {
                return None;
            }
            let next = (charges + 1).to_string();
            let charged = super::blocks::with_props(state, &[("charges", next.as_str())])?;
            data.items[slot].count -= 1;
            if data.items[slot].count <= 0 {
                data.items[slot] = ItemStack::empty();
            }
            store(source, pos, kind, data);
            Some(Action::PlaceBlock {
                pos: target,
                state: charged,
            })
        }
        _ => None,
    }
}

fn one(stack: ItemStack) -> ItemStack {
    stack.copy_with_count(1)
}

/// Vanilla `DispenserBlock`/`DropperBlock` eject path: the item leaves towards the facing
/// direction (an occupied, non-container block suppresses the drop).
fn eject(
    data: &mut DispenserData,
    source: &AnvilChunkSource,
    pos: [i32; 3],
    kind: Kind,
    slot: usize,
    offset: [i32; 3],
) -> Action {
    let target = [pos[0] + offset[0], pos[1] + offset[1], pos[2] + offset[2]];
    match name_at(source, target) {
        Some("minecraft:air") => {}
        Some(_) => return Action::Nothing,
        None => return Action::Nothing,
    }
    let stack = data.items[slot].clone();
    data.items[slot].count -= 1;
    if data.items[slot].count <= 0 {
        data.items[slot] = ItemStack::empty();
    }
    store(source, pos, kind, data);
    Action::Drop {
        pos: center(pos, offset),
        velocity: [
            f64::from(offset[0]) * 0.2,
            f64::from(offset[1]) * 0.2,
            f64::from(offset[2]) * 0.2,
        ],
        stack: one(stack),
    }
}

/// One item entity for an action that ejects or throws a stack, for the region to insert.
pub fn item_entity(action: &Action, rng: &mut Rng) -> Option<ferrite_entity::EntityRecord> {
    let (pos, velocity, stack) = match action {
        Action::Drop {
            pos,
            velocity,
            stack,
        } => (pos, velocity, stack),
        _ => return None,
    };
    Some(ferrite_entity::item::new_item_stack(
        Vec3::new(pos[0], pos[1], pos[2]),
        Vec3::new(velocity[0], velocity[1], velocity[2]),
        stack,
        rng,
    ))
}

/// The droppers and dispensers a region watches, with their last powered state (the rising
/// edge is what fires them, vanilla `DispenserBlock.neighborChanged`).
#[derive(Debug, Default)]
pub struct Dispensers {
    powered: HashMap<[i32; 3], bool>,
}

impl Dispensers {
    pub fn observe(&mut self, source: &AnvilChunkSource, pos: [i32; 3]) {
        if name_at(source, pos).and_then(kind).is_some() {
            self.powered.entry(pos).or_insert(false);
        } else if name_at(source, pos).is_some() {
            self.powered.remove(&pos);
        }
    }

    pub fn blocks_changed(&mut self, source: &AnvilChunkSource, positions: &[[i32; 3]]) {
        for &[x, y, z] in positions {
            self.observe(source, [x, y, z]);
            for offset in [
                [0, 1, 0],
                [0, -1, 0],
                [1, 0, 0],
                [-1, 0, 0],
                [0, 0, 1],
                [0, 0, -1],
            ] {
                self.observe(source, [x + offset[0], y + offset[1], z + offset[2]]);
            }
        }
    }

    /// Whether no dispensers/droppers are currently tracked in this region.
    pub fn is_empty(&self) -> bool {
        self.powered.is_empty()
    }

    /// Fires every dropper or dispenser in a block-ticking chunk whose redstone input rose.
    pub fn tick_in(
        &mut self,
        source: &AnvilChunkSource,
        redstone: &Redstone,
        world: &impl RedstoneWorld,
        ticking: &super::chunk_level::TickingChunks,
        peaceful: bool,
    ) -> Vec<([i32; 3], Action)> {
        if self.powered.is_empty() {
            return Vec::new();
        }
        let mut positions: Vec<[i32; 3]> = self.powered.keys().copied().collect();
        positions.sort_unstable();
        let mut actions = Vec::new();
        for pos in positions {
            // The dispense tick waits in a chunk outside the simulation distance; a rising edge
            // seen while frozen fires once the chunk ticks again.
            if !ticking.block_ticking(ChunkPos(pos[0].div_euclid(16), pos[2].div_euclid(16))) {
                continue;
            }
            let Some(kind) = name_at(source, pos).and_then(kind) else {
                self.powered.remove(&pos);
                continue;
            };
            let powered = redstone.power_at(world, pos) > 0;
            let previous = self.powered.insert(pos, powered).unwrap_or(false);
            if powered && !previous {
                let action = dispense(source, pos, kind, peaceful);
                if action != Action::Nothing {
                    actions.push((pos, action));
                }
            }
        }
        actions
    }

    pub fn split(&mut self, keep: impl Fn(i32, i32) -> bool) -> Self {
        let mut out = Self::default();
        let moving: Vec<_> = self
            .powered
            .keys()
            .copied()
            .filter(|pos| keep(pos[0], pos[2]))
            .collect();
        for pos in moving {
            if let Some(powered) = self.powered.remove(&pos) {
                out.powered.insert(pos, powered);
            }
        }
        out
    }

    pub fn merge(&mut self, other: Self) {
        self.powered.extend(other.powered);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn loaded() -> std::sync::Arc<AnvilChunkSource> {
        let source = AnvilChunkSource::new_memory();
        while source.get(0, 0, 0).is_none() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        source
    }

    fn state(name: &str, facing: &str) -> u32 {
        u32::from(blocks::state_id(name, &[("facing", facing), ("triggered", "false")]).unwrap())
    }

    fn put(source: &AnvilChunkSource, pos: [i32; 3], kind: Kind, item: &str) {
        let mut items = vec![ItemStack::empty(); SIZE];
        items[0] = ItemStack::from_name(item).unwrap();
        store(
            source,
            pos,
            kind,
            &DispenserData {
                items,
                ..Default::default()
            },
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn dropper_moves_an_item_into_the_container_below() {
        let source = loaded().await;
        source
            .set_block(4, 66, 4, state("dropper", "down"))
            .unwrap();
        source
            .set_block(
                4,
                65,
                4,
                u32::from(blocks::state_id("chest", &[("facing", "north")]).unwrap()),
            )
            .unwrap();
        put(&source, [4, 66, 4], Kind::Dropper, "stone");
        assert_eq!(
            dispense(&source, [4, 66, 4], Kind::Dropper, false),
            Action::Nothing
        );
        assert!(load(&source, [4, 66, 4]).items.iter().all(|s| s.is_empty()));
        let target = block_container::load_slots(&source, [4, 65, 4], 27);
        assert_eq!(target[0].name(), Some("minecraft:stone"));
        // Empty droppers click (1001) and move nothing.
        assert_eq!(
            dispense(&source, [4, 66, 4], Kind::Dropper, false),
            Action::Empty
        );
    }

    /// A dropper outside the simulation distance ignores its rising redstone edge; the pulse
    /// still fires it once a player comes close.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_dropper_outside_the_simulation_distance_waits_for_a_player() {
        let source = loaded().await;
        source
            .set_block(4, 66, 4, state("dropper", "down"))
            .unwrap();
        source
            .set_block(
                4,
                65,
                4,
                u32::from(blocks::state_id("chest", &[("facing", "north")]).unwrap()),
            )
            .unwrap();
        put(&source, [4, 66, 4], Kind::Dropper, "stone");
        let mut dispensers = Dispensers::default();
        dispensers.blocks_changed(&source, &[[4, 66, 4]]);
        // Power arrives while nobody is near.
        source
            .set_block(
                5,
                66,
                4,
                u32::from(blocks::default_state("redstone_block").unwrap()),
            )
            .unwrap();
        let redstone = Redstone::default();
        let held = HashMap::from([(ferrite_region::ChunkPos(0, 0), 1)]);
        let tracking = Default::default();
        let world = super::super::fluid::RegionFluidWorld::new(&source, &held, &tracking);
        let far = super::super::chunk_level::TickingChunks::around(&held, &[(40, 40)]);
        for _ in 0..10 {
            dispensers.tick_in(&source, &redstone, &world, &far, false);
        }
        let chest = block_container::load_slots(&source, [4, 65, 4], 27);
        assert!(chest[0].is_empty(), "a frozen dropper does not fire");
        let near = super::super::chunk_level::TickingChunks::around(&held, &[(0, 0)]);
        dispensers.tick_in(&source, &redstone, &world, &near, false);
        let chest = block_container::load_slots(&source, [4, 65, 4], 27);
        assert_eq!(chest[0].name(), Some("minecraft:stone"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn dispenser_throws_dedicated_eggs_and_snowballs() {
        use ferrite_entity::arrow::Kind as Thrown;
        let source = loaded().await;
        source
            .set_block(7, 72, 7, state("dispenser", "east"))
            .unwrap();
        for (item, expect) in [("egg", Thrown::Egg), ("snowball", Thrown::Snowball)] {
            put(&source, [7, 72, 7], Kind::Dispenser, item);
            let action = dispense(&source, [7, 72, 7], Kind::Dispenser, false);
            let Action::Throw {
                kind,
                pos,
                direction,
                ..
            } = action
            else {
                panic!("{item} must be a Throw, got {action:?}");
            };
            assert_eq!(kind, expect);
            // Block centre + 0.7 along the facing + 0.1 up.
            assert_eq!(pos, [7.0 + 0.5 + 0.7, 72.0 + 0.5 + 0.1, 7.0 + 0.5]);
            assert_eq!(direction, [1.0, 0.0, 0.0]);
        }
    }

    #[test]
    fn shoot_velocity_is_unit_direction_plus_bounded_noise_scaled_by_power() {
        let mut rng = Rng::default();
        let bound = 0.017_227_5 * PROJECTILE_UNCERTAINTY;
        for _ in 0..200 {
            let v = shoot_velocity(
                [1.0, 0.0, 0.0],
                PROJECTILE_POWER,
                PROJECTILE_UNCERTAINTY,
                &mut rng,
            );
            assert!((v[0] / PROJECTILE_POWER - 1.0).abs() <= bound);
            assert!((v[1] / PROJECTILE_POWER).abs() <= bound);
            assert!((v[2] / PROJECTILE_POWER).abs() <= bound);
        }
        // No uncertainty: exactly direction * power.
        assert_eq!(
            shoot_velocity([0.0, -1.0, 0.0], 1.1, 0.0, &mut rng),
            [0.0, -1.1, 0.0]
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn dispenser_shoots_arrows_and_handles_fire_charges() {
        let source = loaded().await;
        source
            .set_block(7, 70, 7, state("dispenser", "east"))
            .unwrap();
        put(&source, [7, 70, 7], Kind::Dispenser, "arrow");
        let action = dispense(&source, [7, 70, 7], Kind::Dispenser, false);
        assert!(matches!(action, Action::Arrow { velocity, .. } if velocity[0] > 1.0));
        assert!(load(&source, [7, 70, 7]).items.iter().all(|s| s.is_empty()));

        put(&source, [7, 70, 7], Kind::Dispenser, "fire_charge");
        assert!(matches!(
            dispense(&source, [7, 70, 7], Kind::Dispenser, false),
            Action::Fire { velocity, .. } if velocity[0] > 0.0 && velocity[1] == 0.0
        ));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn buckets_place_and_pick_up_fluids_and_the_empty_one_remains() {
        let source = loaded().await;
        source
            .set_block(7, 70, 7, state("dispenser", "east"))
            .unwrap();
        put(&source, [7, 70, 7], Kind::Dispenser, "water_bucket");
        let action = dispense(&source, [7, 70, 7], Kind::Dispenser, false);
        assert!(matches!(
            action,
            Action::PlaceBlock {
                pos: [8, 70, 7],
                ..
            }
        ));
        let items = load(&source, [7, 70, 7]).items;
        assert_eq!(items[0].name(), Some("minecraft:bucket"));

        // A source of water goes into an empty bucket.
        let water = blocks::default_state("water").unwrap();
        source.set_block(8, 70, 7, u32::from(water)).unwrap();
        let action = dispense(&source, [7, 70, 7], Kind::Dispenser, false);
        assert!(matches!(
            action,
            Action::PlaceBlock {
                pos: [8, 70, 7],
                ..
            }
        ));
        assert_eq!(
            load(&source, [7, 70, 7]).items[0].name(),
            Some("minecraft:water_bucket")
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn tnt_flint_and_glowstone_follow_their_dispense_behaviours() {
        let source = loaded().await;
        source
            .set_block(7, 70, 7, state("dispenser", "east"))
            .unwrap();
        put(&source, [7, 70, 7], Kind::Dispenser, "tnt");
        assert_eq!(
            dispense(&source, [7, 70, 7], Kind::Dispenser, false),
            Action::PrimeTnt { pos: [8, 70, 7] }
        );
        assert!(load(&source, [7, 70, 7]).items.iter().all(|s| s.is_empty()));

        // Flint and steel against stone has nothing to light: the failure click, item kept.
        source
            .set_block(8, 70, 7, u32::from(blocks::state_id("stone", &[]).unwrap()))
            .unwrap();
        put(&source, [7, 70, 7], Kind::Dispenser, "flint_and_steel");
        assert_eq!(
            dispense(&source, [7, 70, 7], Kind::Dispenser, false),
            Action::Failed
        );
        assert_eq!(load(&source, [7, 70, 7]).items[0].count, 1);

        // An empty dispenser clicks too.
        put(&source, [7, 70, 7], Kind::Dispenser, "stone");
        let mut data = load(&source, [7, 70, 7]);
        data.items = vec![ItemStack::empty(); data.items.len()];
        store(&source, [7, 70, 7], Kind::Dispenser, &data);
        assert_eq!(
            dispense(&source, [7, 70, 7], Kind::Dispenser, false),
            Action::Empty
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn boats_minecarts_spawn_eggs_and_honeycomb_use_their_dispense_behaviours() {
        let source = loaded().await;
        source
            .set_block(7, 70, 7, state("dispenser", "east"))
            .unwrap();
        // A boat needs water (or air above water) in front: air over land ejects it instead.
        put(&source, [7, 70, 7], Kind::Dispenser, "oak_boat");
        assert!(matches!(
            dispense(&source, [7, 70, 7], Kind::Dispenser, false),
            Action::Drop { .. }
        ));
        put(&source, [7, 70, 7], Kind::Dispenser, "oak_boat");
        let water = blocks::default_state("water").unwrap();
        source.set_block(8, 70, 7, u32::from(water)).unwrap();
        let action = dispense(&source, [7, 70, 7], Kind::Dispenser, false);
        assert!(
            matches!(&action, Action::Vehicle { name, pos, yaw } if name == "oak_boat" && pos[0] > 8.5 && pos[1] > 70.9 && *yaw == 270.0),
            "{action:?}"
        );

        // A minecart goes on the rail in front.
        source
            .set_block(8, 70, 7, u32::from(blocks::state_id("rail", &[]).unwrap()))
            .unwrap();
        put(&source, [7, 70, 7], Kind::Dispenser, "minecart");
        assert!(matches!(
            dispense(&source, [7, 70, 7], Kind::Dispenser, false),
            Action::Vehicle { name, .. } if name == "minecart"
        ));

        // A spawn egg places its mob at the facing block.
        put(&source, [7, 70, 7], Kind::Dispenser, "cow_spawn_egg");
        assert!(matches!(
            dispense(&source, [7, 70, 7], Kind::Dispenser, false),
            Action::SpawnMob { pos, .. } if pos == [8.5, 70.0, 7.5]
        ));

        // Honeycomb waxes copper and plays event 3003.
        source
            .set_block(
                8,
                70,
                7,
                u32::from(blocks::state_id("copper_block", &[]).unwrap()),
            )
            .unwrap();
        put(&source, [7, 70, 7], Kind::Dispenser, "honeycomb");
        let action = dispense(&source, [7, 70, 7], Kind::Dispenser, false);
        let waxed = blocks::state_id("waxed_copper_block", &[]).unwrap();
        assert!(matches!(&action, Action::Many(list)
            if list.contains(&Action::PlaceBlock { pos: [8, 70, 7], state: waxed })
                && list.iter().any(|a| matches!(a, Action::Event { event: 3003, .. }))));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn armor_is_dispensed_as_an_equip_request_for_the_facing_block() {
        let source = loaded().await;
        source
            .set_block(7, 70, 7, state("dispenser", "east"))
            .unwrap();
        put(&source, [7, 70, 7], Kind::Dispenser, "iron_helmet");
        let action = dispense(&source, [7, 70, 7], Kind::Dispenser, false);
        assert!(
            matches!(
                &action,
                Action::Equip { at: [8, 70, 7], slot: ferrite_entity::EquipmentSlot::Head, stack, .. }
                    if stack.count == 1
            ),
            "{action:?}"
        );
        assert!(load(&source, [7, 70, 7]).items.iter().all(|s| s.is_empty()));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_glass_bottle_is_filled_from_water_in_front() {
        let source = loaded().await;
        source
            .set_block(7, 70, 7, state("dispenser", "east"))
            .unwrap();
        put(&source, [7, 70, 7], Kind::Dispenser, "glass_bottle");
        assert!(matches!(
            dispense(&source, [7, 70, 7], Kind::Dispenser, false),
            Action::Drop { .. }
        ));
        put(&source, [7, 70, 7], Kind::Dispenser, "glass_bottle");
        let water = blocks::default_state("water").unwrap();
        source.set_block(8, 70, 7, u32::from(water)).unwrap();
        dispense(&source, [7, 70, 7], Kind::Dispenser, false);
        assert_eq!(
            load(&source, [7, 70, 7]).items[0].name(),
            Some("minecraft:potion")
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn rockets_fly_along_the_facing_and_wither_skulls_stand_rotated_on_air() {
        let source = loaded().await;
        source
            .set_block(7, 70, 7, state("dispenser", "east"))
            .unwrap();
        put(&source, [7, 70, 7], Kind::Dispenser, "firework_rocket");
        let action = dispense(&source, [7, 70, 7], Kind::Dispenser, false);
        assert!(
            matches!(&action, Action::Firework { direction, pos, .. } if *direction == [1.0, 0.0, 0.0] && pos[1] > 70.9),
            "{action:?}"
        );
        // A skull on plain air does not complete the wither pattern, so it is worn instead; see
        // `a_wither_skull_is_dispensed_only_where_it_would_summon_the_wither`.
        put(
            &source,
            [7, 70, 7],
            Kind::Dispenser,
            "wither_skeleton_skull",
        );
        assert!(matches!(
            dispense(&source, [7, 70, 7], Kind::Dispenser, false),
            Action::Equip { .. }
        ));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_wither_skull_is_dispensed_only_where_it_would_summon_the_wither() {
        let source = loaded().await;
        source
            .set_block(7, 70, 7, state("dispenser", "east"))
            .unwrap();
        let soul_sand = u32::from(blocks::default_state("soul_sand").unwrap());
        // The T of soul sand under the skull cell, with air under both arms.
        for (x, y, z) in [(7, 69, 7), (8, 69, 7), (9, 69, 7), (8, 68, 7)] {
            source.set_block(x, y, z, soul_sand).unwrap();
        }
        put(
            &source,
            [7, 70, 7],
            Kind::Dispenser,
            "wither_skeleton_skull",
        );
        let expected = blocks::state_id("wither_skeleton_skull", &[("rotation", "4")]).unwrap();
        assert_eq!(
            dispense(&source, [7, 70, 7], Kind::Dispenser, false),
            Action::PlaceBlock {
                pos: [8, 70, 7],
                state: expected
            }
        );
        // `canSpawnMob` refuses in Peaceful, so the skull is worn rather than placed.
        put(
            &source,
            [7, 70, 7],
            Kind::Dispenser,
            "wither_skeleton_skull",
        );
        assert!(matches!(
            dispense(&source, [7, 70, 7], Kind::Dispenser, true),
            Action::Equip {
                at: [8, 70, 7],
                slot: ferrite_entity::EquipmentSlot::Head,
                ..
            }
        ));
        // An incomplete pattern is refused the same way.
        source.set_block(8, 68, 7, 0).unwrap();
        put(
            &source,
            [7, 70, 7],
            Kind::Dispenser,
            "wither_skeleton_skull",
        );
        assert!(matches!(
            dispense(&source, [7, 70, 7], Kind::Dispenser, false),
            Action::Equip { .. }
        ));
        // The skull cell itself has to be air.
        source.set_block(8, 68, 7, soul_sand).unwrap();
        source
            .set_block(8, 70, 7, u32::from(blocks::state_id("stone", &[]).unwrap()))
            .unwrap();
        put(
            &source,
            [7, 70, 7],
            Kind::Dispenser,
            "wither_skeleton_skull",
        );
        assert!(matches!(
            dispense(&source, [7, 70, 7], Kind::Dispenser, false),
            Action::Equip { .. }
        ));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_shulker_box_is_placed_with_its_contents() {
        let source = loaded().await;
        source
            .set_block(7, 70, 7, state("dispenser", "east"))
            .unwrap();
        let mut shulker = ItemStack::from_name("purple_shulker_box").unwrap();
        let stone = ItemStack::from_name("stone").unwrap().copy_with_count(5);
        shulker.components.insert(
            ferrite_item::component_ids::CONTAINER,
            ferrite_item::Component::Container(vec![stone.clone()]),
        );
        let mut data = load(&source, [7, 70, 7]);
        data.items[0] = shulker;
        store(&source, [7, 70, 7], Kind::Dispenser, &data);
        let action = dispense(&source, [7, 70, 7], Kind::Dispenser, false);
        assert!(
            matches!(&action, Action::Many(list) if matches!(list[0], Action::PlaceBlock { pos: [8, 70, 7], .. })),
            "{action:?}"
        );
        let placed = block_container::load_slots(&source, [8, 70, 7], 27);
        assert_eq!(placed[0].count, 5);
        assert_eq!(placed[0].name(), Some("minecraft:stone"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn shears_harvest_a_full_beehive_and_otherwise_leave_the_shearing_to_the_region() {
        let source = loaded().await;
        source
            .set_block(7, 70, 7, state("dispenser", "east"))
            .unwrap();
        put(&source, [7, 70, 7], Kind::Dispenser, "shears");
        assert_eq!(
            dispense(&source, [7, 70, 7], Kind::Dispenser, false),
            Action::Shear { at: [8, 70, 7] }
        );
        assert_eq!(
            load(&source, [7, 70, 7]).items[0].count,
            1,
            "kept until it shears"
        );
        let hive = blocks::state_id("beehive", &[("honey_level", "5")]).unwrap();
        source.set_block(8, 70, 7, u32::from(hive)).unwrap();
        let action = dispense(&source, [7, 70, 7], Kind::Dispenser, false);
        assert!(
            matches!(&action, Action::Many(list) if matches!(
            &list[1], Action::Drop { stack, .. } if stack.count == 3)),
            "{action:?}"
        );
        assert_eq!(load(&source, [7, 70, 7]).items[0].damage(), 1);
        wear_shears(&source, [7, 70, 7]);
        assert_eq!(load(&source, [7, 70, 7]).items[0].damage(), 2);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_glass_bottle_takes_honey_from_a_full_beehive() {
        let source = loaded().await;
        source
            .set_block(7, 70, 7, state("dispenser", "east"))
            .unwrap();
        let hive = blocks::state_id("beehive", &[("honey_level", "5")]).unwrap();
        source.set_block(8, 70, 7, u32::from(hive)).unwrap();
        put(&source, [7, 70, 7], Kind::Dispenser, "glass_bottle");
        let action = dispense(&source, [7, 70, 7], Kind::Dispenser, false);
        let emptied = blocks::state_id("beehive", &[("honey_level", "0")]).unwrap();
        assert!(
            matches!(&action, Action::Many(list) if list[0] == Action::PlaceBlock { pos: [8, 70, 7], state: emptied }),
            "{action:?}"
        );
        assert_eq!(
            load(&source, [7, 70, 7]).items[0].name(),
            Some("minecraft:honey_bottle")
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_brush_is_left_to_the_region_to_use_on_an_armadillo() {
        let source = loaded().await;
        source
            .set_block(7, 70, 7, state("dispenser", "east"))
            .unwrap();
        put(&source, [7, 70, 7], Kind::Dispenser, "brush");
        assert_eq!(
            dispense(&source, [7, 70, 7], Kind::Dispenser, false),
            Action::Brush { at: [8, 70, 7] }
        );
        wear_item(&source, [7, 70, 7], "minecraft:brush", 16);
        assert_eq!(load(&source, [7, 70, 7]).items[0].damage(), 16);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn blocked_dispensers_keep_their_item() {
        let source = loaded().await;
        source
            .set_block(10, 70, 10, state("dispenser", "south"))
            .unwrap();
        // A solid stone block in front blocks the ejection.
        source
            .set_block(
                10,
                70,
                11,
                u32::from(blocks::state_id("stone", &[]).unwrap()),
            )
            .unwrap();
        put(&source, [10, 70, 10], Kind::Dispenser, "stone");
        assert_eq!(
            dispense(&source, [10, 70, 10], Kind::Dispenser, false),
            Action::Nothing
        );
        assert_eq!(load(&source, [10, 70, 10]).items[0].count, 1);
    }

    #[test]
    fn item_entities_are_produced_for_throws_and_drops() {
        let mut rng = Rng::default();
        let action = Action::Drop {
            pos: [0.5, 65.5, 0.5],
            velocity: [0.0, -0.2, 0.0],
            stack: ItemStack::from_name("stone").unwrap(),
        };
        let record = item_entity(&action, &mut rng).unwrap();
        assert_eq!(record.pos.y, 65.5);
        assert!(
            item_entity(
                &Action::Fire {
                    pos: [0.0; 3],
                    velocity: [0.0; 3]
                },
                &mut rng
            )
            .is_none()
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn crafter_auto_crafts_on_pulse_and_consumes_ingredients() {
        let source = AnvilChunkSource::new_memory();
        while source.get(0, 0, 0).is_none() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        let crafter_state = ferrite_data::blocks::default_state("crafter").unwrap();
        source
            .set_block(6, 65, 6, u32::from(crafter_state))
            .unwrap();
        let mut items = vec![ItemStack::empty(); SIZE];
        items[0] = ItemStack::from_name("minecraft:oak_log").unwrap();
        store(
            &source,
            [6, 65, 6],
            Kind::Crafter,
            &DispenserData {
                items,
                ..Default::default()
            },
        );
        let action = dispense(&source, [6, 65, 6], Kind::Crafter, false);
        match action {
            Action::Drop { stack, .. } => {
                assert_eq!(stack.name(), Some("minecraft:oak_planks"));
                assert_eq!(stack.count, 4);
            }
            other => panic!("expected crafted oak planks drop, got {other:?}"),
        }
        assert!(load(&source, [6, 65, 6]).items[0].is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn crafter_owner_round_trips_through_the_block_entity() {
        let source = loaded().await;
        source
            .set_block(
                9,
                65,
                9,
                u32::from(blocks::default_state("crafter").unwrap()),
            )
            .unwrap();
        let owner = Uuid::from_u128(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef);
        set_owner(&source, [9, 65, 9], owner);
        assert_eq!(load(&source, [9, 65, 9]).owner, Some(owner));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn crafter_disabled_slots_persist_and_are_skipped_by_auto_craft() {
        let source = loaded().await;
        source
            .set_block(
                8,
                65,
                8,
                u32::from(blocks::default_state("crafter").unwrap()),
            )
            .unwrap();
        let mut items = vec![ItemStack::empty(); SIZE];
        items[0] = ItemStack::from_name("minecraft:oak_log").unwrap();
        let data = DispenserData {
            items,
            disabled: 1,
            owner: None,
        };
        store(&source, [8, 65, 8], Kind::Crafter, &data);
        assert_eq!(load(&source, [8, 65, 8]).disabled, 1);
        assert_eq!(
            source
                .block_entity(8, 65, 8)
                .unwrap()
                .data
                .get("disabled_slots"),
            Some(&Tag::IntArray(vec![0]))
        );
        assert_eq!(
            dispense(&source, [8, 65, 8], Kind::Crafter, false),
            Action::Nothing,
            "a disabled input does not craft"
        );
        assert_eq!(load(&source, [8, 65, 8]).items[0].count, 1);
        store(
            &source,
            [8, 65, 8],
            Kind::Crafter,
            &DispenserData {
                items: load(&source, [8, 65, 8]).items,
                disabled: 0,
                owner: None,
            },
        );
        assert!(matches!(
            dispense(&source, [8, 65, 8], Kind::Crafter, false),
            Action::Drop { ref stack, .. } if stack.name() == Some("minecraft:oak_planks")
        ));
    }
}
