//! Hoppers (vanilla `HopperBlockEntity`).
//!
//! A hopper is a five-slot block entity that pulls one item per eight game ticks from the
//! container above it, pushes one item into the container it faces (or ejects it into the
//! world), and sucks item entities lying on top of it into its own slots. A hopper that a
//! redstone signal disables (`enabled=false`) does nothing while it is powered.
//!
//! The items live in the block entity's `Items` list and the transfer cooldown in
//! `TransferCooldown`, exactly like vanilla, so the contents are saved with the chunk and
//! shared with every menu that views the hopper.

use super::fx::FxMap;
use ferrite_data::blocks;
use ferrite_entity::{EntityStore, Flags, Rng};
use ferrite_item::ItemStack;
use ferrite_math::{AABB, Vec3};
use ferrite_nbt::{Compound, Tag};
use ferrite_world::BlockEntity;

use super::anvil::AnvilChunkSource;
use super::block_container;
use ferrite_region::ChunkPos;

/// Slots of one hopper.
pub const SIZE: usize = 5;
/// Vanilla `HopperBlockEntity.MOVE_ITEM_SPEED`: the transfer cooldown after a move.
pub const COOLDOWN: i32 = 8;

/// The block entity state of a hopper.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HopperData {
    pub items: Vec<ItemStack>,
    pub cooldown: i32,
}

/// Which side of a container an item enters, from the hopper's point of view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Top,
    Side,
    Bottom,
}

/// What a push did with a hopper's item.
#[derive(Clone, Debug, PartialEq)]
pub enum Push {
    /// The item went into a container.
    Moved,
    /// The facing block is air or replaceable: the item must be dropped there.
    Ejected(ItemStack),
    /// The facing block is solid: the hopper keeps its item.
    Blocked,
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

/// The block a hopper pushes towards (vanilla `direction`), as an offset.
pub fn facing(source: &AnvilChunkSource, [x, y, z]: [i32; 3]) -> Option<[i32; 3]> {
    Some(match property_at(source, [x, y, z], "facing")? {
        "down" => [0, -1, 0],
        "north" => [0, 0, -1],
        "south" => [0, 0, 1],
        "west" => [-1, 0, 0],
        "east" => [1, 0, 0],
        _ => return None,
    })
}

/// Vanilla `HopperBlock.ENABLED`: redstone power locks the hopper.
pub fn enabled(source: &AnvilChunkSource, pos: [i32; 3]) -> bool {
    property_at(source, pos, "enabled") != Some("false")
}

fn number(entity: Option<&BlockEntity>, key: &str) -> i32 {
    match entity.and_then(|entity| entity.data.get(key)) {
        Some(Tag::Short(value)) => i32::from(*value),
        Some(Tag::Int(value)) => *value,
        _ => 0,
    }
}

/// A hopper's items and cooldown from its block entity.
pub fn load(source: &AnvilChunkSource, [x, y, z]: [i32; 3]) -> HopperData {
    let entity = source.block_entity(x, y, z);
    HopperData {
        items: block_container::load_slots(source, [x, y, z], SIZE),
        cooldown: number(entity.as_ref(), "TransferCooldown"),
    }
}

/// Writes a hopper's items and cooldown back, keeping unrelated NBT.
pub fn store(source: &AnvilChunkSource, [x, y, z]: [i32; 3], data: &HopperData) {
    block_container::store_slots(source, [x, y, z], "minecraft:hopper", &data.items);
    store_cooldown(source, [x, y, z], data.cooldown);
}

/// Updates only `TransferCooldown` on the hopper block entity without re-encoding `Items`.
fn store_cooldown(source: &AnvilChunkSource, [x, y, z]: [i32; 3], cooldown: i32) {
    let Some(type_id) =
        ferrite_data::registries::id("minecraft:block_entity_type", "minecraft:hopper")
            .and_then(|id| u32::try_from(id).ok())
    else {
        return;
    };
    let result = source.update_block_entity(x, y, z, |entity| {
        if entity.is_none() && cooldown == 0 {
            return (false, ());
        }
        let entity = entity.get_or_insert_with(|| {
            let mut nbt = Compound::new();
            nbt.insert("id".into(), Tag::String("minecraft:hopper".into()));
            nbt.insert("x".into(), Tag::Int(x));
            nbt.insert("y".into(), Tag::Int(y));
            nbt.insert("z".into(), Tag::Int(z));
            BlockEntity { type_id, data: nbt }
        });
        if number(Some(entity), "TransferCooldown") == cooldown {
            return (false, ());
        }
        entity
            .data
            .insert("TransferCooldown".into(), Tag::Int(cooldown));
        (true, ())
    });
    if let Err(error) = result {
        tracing::warn!(x, y, z, %error, "could not store hopper state");
    }
}

/// Zero-allocation slot list for hopper extraction and insertion checks.
#[derive(Clone, Copy)]
enum SlotRange {
    Slice(&'static [usize]),
    Range(usize),
    Masked { size: usize, disabled: u16 },
}

impl SlotRange {
    #[inline]
    fn iter(self) -> impl Iterator<Item = usize> {
        let (slice, limit, disabled) = match self {
            Self::Slice(s) => (Some(s), s.len(), 0u16),
            Self::Range(n) => (None, n, 0u16),
            Self::Masked { size, disabled } => (None, size, disabled),
        };
        (0..limit).filter_map(move |i| {
            let slot = match slice {
                Some(s) => s[i],
                None => i,
            };
            if disabled != 0 && slot < 16 && (disabled & (1u16 << slot)) != 0 {
                None
            } else {
                Some(slot)
            }
        })
    }

    #[inline]
    fn with_disabled_mask(self, disabled: u16) -> Self {
        match self {
            Self::Range(size) => Self::Masked { size, disabled },
            other => other,
        }
    }
}

/// The slots a hopper may pull from, given the face of the container it reaches.
fn extract_slots(name: &str, size: usize) -> SlotRange {
    match name.strip_prefix("minecraft:").unwrap_or(name) {
        // Vanilla `AbstractFurnaceBlockEntity.getSlotsForFace(DOWN)`: the result slot.
        "furnace" | "blast_furnace" | "smoker" => SlotRange::Slice(&[2]),
        // Vanilla `BrewingStandBlockEntity.getSlotsForFace(DOWN)`: the bottle slots.
        "brewing_stand" => SlotRange::Slice(&[0, 1, 2]),
        _ => SlotRange::Range(size),
    }
}

/// The slots a hopper may insert into, given the face of the container it enters.
fn insert_slots(name: &str, face: Face, size: usize) -> SlotRange {
    match name.strip_prefix("minecraft:").unwrap_or(name) {
        "furnace" | "blast_furnace" | "smoker" => match face {
            Face::Top => SlotRange::Slice(&[0]),
            Face::Side => SlotRange::Slice(&[1]),
            Face::Bottom => SlotRange::Slice(&[]),
        },
        "brewing_stand" => match face {
            Face::Top => SlotRange::Slice(&[3]),
            Face::Side => SlotRange::Slice(&[0, 1, 2, 4]),
            Face::Bottom => SlotRange::Slice(&[]),
        },
        _ => SlotRange::Range(size),
    }
}

fn same_stack(a: &ItemStack, b: &ItemStack) -> bool {
    a.item == b.item && a.is_same_item_same_components(b)
}

/// Vanilla `Container.addItem`/`HopperBlockEntity.addItem`: fills matching stacks first, then
/// empty slots. Returns the part of `stack` that did not fit.
pub fn insert(items: &mut [ItemStack], mut stack: ItemStack) -> Option<ItemStack> {
    if stack.is_empty() {
        return None;
    }
    for existing in items.iter_mut() {
        if stack.is_empty() {
            break;
        }
        if existing.is_empty() || !same_stack(existing, &stack) {
            continue;
        }
        let room = existing.max_stack_size() - existing.count;
        let moved = room.min(stack.count);
        if moved > 0 {
            existing.count += moved;
            stack.count -= moved;
        }
    }
    for empty in items.iter_mut() {
        if stack.is_empty() {
            break;
        }
        if !empty.is_empty() {
            continue;
        }
        let moved = stack.count.min(stack.max_stack_size());
        let mut placed = stack.clone();
        placed.count = moved;
        *empty = placed;
        stack.count -= moved;
    }
    (!stack.is_empty()).then_some(stack)
}

/// Vanilla `HopperBlockEntity.addItem` restricted to a container's allowed face slots.
fn insert_into_slots(
    items: &mut [ItemStack],
    allowed: SlotRange,
    mut stack: ItemStack,
) -> Option<ItemStack> {
    if stack.is_empty() {
        return None;
    }
    for slot in allowed.iter() {
        if stack.is_empty() {
            break;
        }
        let Some(existing) = items.get_mut(slot) else {
            continue;
        };
        if existing.is_empty() || !same_stack(existing, &stack) {
            continue;
        }
        let room = existing.max_stack_size() - existing.count;
        let moved = room.min(stack.count);
        if moved > 0 {
            existing.count += moved;
            stack.count -= moved;
        }
    }
    for slot in allowed.iter() {
        if stack.is_empty() {
            break;
        }
        let Some(empty) = items.get_mut(slot) else {
            continue;
        };
        if !empty.is_empty() {
            continue;
        }
        let moved = stack.count.min(stack.max_stack_size());
        let mut placed = stack.clone();
        placed.count = moved;
        *empty = placed;
        stack.count -= moved;
    }
    (!stack.is_empty()).then_some(stack)
}

/// Vanilla `HopperBlockEntity.tryTakeInItemFromSlot`: one item from the container above.
pub fn pull(source: &AnvilChunkSource, [x, y, z]: [i32; 3], items: &mut [ItemStack]) -> bool {
    let above = [x, y + 1, z];
    let Some(name) = name_at(source, above) else {
        return false;
    };
    let Some(size) = block_container::inventory_slots(name) else {
        return false;
    };
    let allowed = extract_slots(name, size);
    // Only the slot that gets pulled is decoded, not the whole inventory.
    let Some((index, mut stack)) =
        block_container::first_filled_slot(source, above, size, allowed.iter())
    else {
        return false;
    };
    let mut one = stack.clone();
    one.count = 1;
    if insert(items, one).is_some() {
        return false;
    }
    stack.count -= 1;
    if stack.count <= 0 {
        stack = ItemStack::empty();
    }
    block_container::set_slot(source, above, index, &stack);
    true
}

/// Vanilla `HopperBlockEntity.tryMoveItems`: one item into the facing container, or out into
/// the world when the facing block is empty.
pub fn push(source: &AnvilChunkSource, [x, y, z]: [i32; 3], items: &mut [ItemStack]) -> Push {
    let Some(offset) = facing(source, [x, y, z]) else {
        return Push::Blocked;
    };
    let Some(index) = items.iter().position(|stack| !stack.is_empty()) else {
        return Push::Blocked;
    };
    let target = [x + offset[0], y + offset[1], z + offset[2]];
    if let Some(name) = name_at(source, target)
        && let Some(size) = block_container::inventory_slots(name)
    {
        let face = match offset {
            [0, -1, 0] => Face::Top,
            [0, 1, 0] => Face::Bottom,
            _ => Face::Side,
        };
        let mut allowed = insert_slots(name, face, size);
        // Vanilla `CrafterBlockEntity.canPlaceItem`: a disabled input refuses items, so a
        // hopper above or beside a crafter skips those slots.
        if name == "minecraft:crafter" {
            let disabled = super::dispenser::load(source, target).disabled;
            allowed = allowed.with_disabled_mask(disabled);
        }
        let mut target_items = block_container::load_slots(source, target, size);
        let mut one = items[index].clone();
        one.count = 1;
        if block_container::accepts(name, &one)
            && insert_into_slots(&mut target_items, allowed, one).is_none()
        {
            items[index].count -= 1;
            if items[index].count <= 0 {
                items[index] = ItemStack::empty();
            }
            block_container::store_slots(source, target, name, &target_items);
            return Push::Moved;
        }
    }
    if name_at(source, target).is_none_or(|name| name == "minecraft:air") {
        let stack = items[index].clone();
        items[index] = ItemStack::empty();
        return Push::Ejected(stack);
    }
    Push::Blocked
}

/// The comparator strength of a hopper's contents (vanilla
/// `AbstractContainerMenu.getRedstoneSignalFromContainer`): one per filled slot scaled to 15.
pub fn comparator_signal(items: &[ItemStack]) -> u8 {
    if items.is_empty() {
        return 0;
    }
    let filled = items.iter().filter(|stack| !stack.is_empty()).count();
    if filled == 0 {
        return 0;
    }
    let strength = 1 + 14 * filled / items.len();
    u8::try_from(strength).unwrap_or(15).min(15)
}

/// Vanilla `HopperBlockEntity.suckInItems`: moves one item from every item entity resting on
/// the hopper's top into its slots.
pub fn suck_up(
    store: &mut EntityStore,
    [x, y, z]: [i32; 3],
    items: &mut [ItemStack],
    rng: &mut Rng,
) -> bool {
    let area = AABB::new(
        f64::from(x),
        f64::from(y) + 1.0,
        f64::from(z),
        f64::from(x) + 1.0,
        f64::from(y) + 2.0,
        f64::from(z) + 1.0,
    );
    let keys = store.query_vec(area);
    let mut moved = false;
    for key in keys {
        if store
            .flags(key)
            .is_some_and(|flags| flags.has(Flags::REMOVED))
        {
            continue;
        }
        // One item of the entity's stack, with its components.
        let stack = match store.data(key) {
            Some(data) if data.item.is_some() => {
                ferrite_entity::item::full_stack(data).copy_with_count(1)
            }
            _ => continue,
        };
        if stack.item == ferrite_item::AIR {
            continue;
        }
        if insert(items, stack).is_some() {
            continue;
        }
        moved = true;
        let left = {
            let data = store.data_mut(key).unwrap();
            let mut left = ferrite_entity::item::stack(data);
            left.count -= 1;
            if left.count <= 0 {
                None
            } else {
                ferrite_entity::item::set_stack(data, left);
                Some(())
            }
        };
        if left.is_none() {
            if let Some(flags) = store.flags_mut(key) {
                flags.set(Flags::REMOVED, true);
            }
            continue;
        }
        // A little jitter so the item visibly slides into the hopper.
        store.set_vel(
            key,
            Vec3::new(rng.range(-0.02, 0.02), -0.03, rng.range(-0.02, 0.02)),
        );
    }
    moved
}

/// Whether any entity overlaps the pickup box above a hopper (the idle cache must not skip then).
fn entities_near(store: &EntityStore, [x, y, z]: [i32; 3]) -> bool {
    let area = AABB::new(
        f64::from(x),
        f64::from(y) + 1.0,
        f64::from(z),
        f64::from(x) + 1.0,
        f64::from(y) + 2.0,
        f64::from(z) + 1.0,
    );
    !store.query_vec(area).is_empty()
}

/// The in-memory transfer cooldown of a hopper.
///
/// The cooldown counts down here instead of rewriting the block entity (and with it the whole
/// chunk packet) eight times per move. `persisted` is the `TransferCooldown` value this hopper
/// last read from or wrote to the block entity: while the NBT still holds it nobody else touched
/// the block entity, so `cooldown` is authoritative; any other NBT value (the hopper was
/// replaced, edited by a command, or this is the first tick) is adopted instead. The block
/// entity is written when a move starts the cooldown and when it reaches zero.
#[derive(Clone, Copy, Debug)]
struct Known {
    cooldown: i32,
    persisted: i32,
}

impl Known {
    /// A hopper nothing is known about yet: its first tick reads the block entity.
    const UNSYNCED: Self = Self {
        cooldown: 0,
        persisted: i32::MIN,
    };

    /// The cooldown to use given the `TransferCooldown` currently stored.
    fn current(self, stored: i32) -> i32 {
        if self.persisted == stored {
            self.cooldown
        } else {
            stored
        }
    }
}

/// The hoppers a region ticks, with their transfer cooldown.
#[derive(Debug, Default)]
pub struct Hoppers {
    // [PATCH NOTE: HOPPER-FXMAP-SORT-CACHE] FxMap + cached sorted position list avoids
    // per-tick Vec allocation & O(H log H) sorting when hopper membership is unchanged.
    known: FxMap<[i32; 3], Known>,
    /// Lithium-style idle cache: the combined write epoch of the hopper, the container above
    /// and the facing block when a scan found nothing to move. While it is unchanged (and no
    /// item entity is near) the slot scans are skipped.
    idle: FxMap<[i32; 3], u64>,
    sorted_positions: Vec<[i32; 3]>,
    sorted_dirty: bool,
}

/// The write epochs of the chunks a hopper reads: its own, the one above and the facing one.
fn scan_epoch(source: &AnvilChunkSource, pos: [i32; 3]) -> u64 {
    let target = facing(source, pos).map_or(pos, |o| [pos[0] + o[0], pos[1] + o[1], pos[2] + o[2]]);
    [pos, [pos[0], pos[1] + 1, pos[2]], target]
        .iter()
        .fold(0u64, |sum, p| {
            sum.wrapping_add(source.mutation_epoch(p[0].div_euclid(16), p[2].div_euclid(16)))
        })
}

impl Hoppers {
    /// Registers the hopper at a position if there is one, drops it otherwise.
    pub fn observe(&mut self, source: &AnvilChunkSource, pos: [i32; 3]) {
        match name_at(source, pos) {
            Some("minecraft:hopper") => {
                if let std::collections::hash_map::Entry::Vacant(slot) = self.known.entry(pos) {
                    slot.insert(Known::UNSYNCED);
                    self.sorted_dirty = true;
                }
            }
            Some(_) if self.known.remove(&pos).is_some() => self.sorted_dirty = true,
            Some(_) => {}
            // An unloaded chunk tells us nothing; keep what we had.
            None => {}
        }
    }

    /// Notices hoppers placed next to a changed block, so a hopper that was just built (or
    /// uncovered) starts ticking without a chunk scan.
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

    /// Ticks every known hopper once (vanilla `HopperBlockEntity.pushItems`).
    #[cfg(test)]
    pub fn tick(&mut self, source: &AnvilChunkSource, entities: &mut EntityStore, rng: &mut Rng) {
        self.tick_in(
            source,
            entities,
            rng,
            &super::chunk_level::TickingChunks::default(),
        );
    }

    /// [`Self::tick`] for the hoppers in block-ticking chunks only.
    pub fn tick_in(
        &mut self,
        source: &AnvilChunkSource,
        entities: &mut EntityStore,
        rng: &mut Rng,
        ticking: &super::chunk_level::TickingChunks,
    ) {
        if self.known.is_empty() {
            return;
        }
        if self.sorted_dirty || self.sorted_positions.len() != self.known.len() {
            self.sorted_positions.clear();
            self.sorted_positions.extend(self.known.keys().copied());
            self.sorted_positions.sort_unstable();
            self.sorted_dirty = false;
        }
        let positions = std::mem::take(&mut self.sorted_positions);
        for &pos in &positions {
            // A block entity ticks at block-ticking level: a hopper outside the simulation
            // distance keeps its cooldown and contents until a player comes close.
            if !ticking.block_ticking(ChunkPos(pos[0].div_euclid(16), pos[2].div_euclid(16))) {
                continue;
            }
            if name_at(source, pos) != Some("minecraft:hopper") {
                self.known.remove(&pos);
                self.idle.remove(&pos);
                self.sorted_dirty = true;
                continue;
            }
            // A borrowed read of the stored cooldown: no NBT clone, no write lock.
            let stored = source
                .with_block_entity(pos[0], pos[1], pos[2], |entity| {
                    number(entity, "TransferCooldown")
                })
                .unwrap_or(0);
            let known = self.known.get(&pos).copied().unwrap_or(Known::UNSYNCED);
            let cooldown = known.current(stored);
            if cooldown > 0 {
                let next = cooldown - 1;
                let persisted = if next == 0 {
                    store_cooldown(source, pos, 0);
                    0
                } else {
                    stored
                };
                self.known.insert(
                    pos,
                    Known {
                        cooldown: next,
                        persisted,
                    },
                );
                continue;
            }
            let idle_known = Known {
                cooldown: 0,
                persisted: stored,
            };
            if !enabled(source, pos) {
                self.known.insert(pos, idle_known);
                continue;
            }
            let epoch = scan_epoch(source, pos);
            let idle = self.idle.get(&pos) == Some(&epoch);
            if idle && !entities_near(entities, pos) {
                continue;
            }
            let mut data = load(source, pos);
            if data.items.len() != SIZE {
                data.items.resize(SIZE, ItemStack::empty());
            }
            let mut moved = false;
            moved |= pull(source, pos, &mut data.items);
            match push(source, pos, &mut data.items) {
                Push::Moved => moved = true,
                Push::Ejected(stack) => {
                    let offset = facing(source, pos).unwrap_or([0, 0, 0]);
                    let [dx, dy, dz] = offset.map(f64::from);
                    let center = Vec3::new(
                        f64::from(pos[0]) + 0.5 + dx * 0.6,
                        f64::from(pos[1]) + 0.5 + dy * 0.6,
                        f64::from(pos[2]) + 0.5 + dz * 0.6,
                    );
                    let velocity = Vec3::new(dx * 0.12, dy * 0.12, dz * 0.12);
                    entities.insert(ferrite_entity::item::new_item_stack(
                        center, velocity, &stack, rng,
                    ));
                    moved = true;
                }
                Push::Blocked => {}
            }
            moved |= suck_up(entities, pos, &mut data.items, rng);
            if moved {
                data.cooldown = COOLDOWN;
                store(source, pos, &data);
                self.idle.remove(&pos);
            } else {
                // Taken after the (unchanged) scan; any later write bumps the epoch.
                self.idle.insert(pos, scan_epoch(source, pos));
            }
            self.known.insert(
                pos,
                if moved {
                    Known {
                        cooldown: data.cooldown,
                        persisted: data.cooldown,
                    }
                } else {
                    idle_known
                },
            );
        }
        self.sorted_positions = positions;
    }

    /// Moves hoppers along with the half of a split region that owns them.
    pub fn split(&mut self, keep: impl Fn(i32, i32) -> bool) -> Self {
        let mut out = Self::default();
        let moving: Vec<_> = self
            .known
            .keys()
            .copied()
            .filter(|pos| keep(pos[0], pos[2]))
            .collect();
        for pos in moving {
            if let Some(cooldown) = self.known.remove(&pos) {
                self.idle.remove(&pos);
                out.known.insert(pos, cooldown);
            }
        }
        out
    }

    pub fn merge(&mut self, other: Self) {
        self.known.extend(other.known);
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

    #[test]
    fn a_hopper_takes_one_item_with_its_components_from_an_item_entity() {
        let mut rng = Rng::new(4);
        let mut named = ItemStack::from_name("stone").unwrap().copy_with_count(3);
        named.components.insert(
            ferrite_item::component_ids::REPAIR_COST,
            ferrite_item::Component::RepairCost(6),
        );
        let mut store = EntityStore::default();
        let key = store.insert(ferrite_entity::item::new_item_stack(
            Vec3::new(0.5, 65.2, 0.5),
            Vec3::ZERO,
            &named,
            &mut rng,
        ));
        let mut items = vec![ItemStack::empty(); SIZE];
        assert!(suck_up(&mut store, [0, 64, 0], &mut items, &mut rng));
        assert_eq!(items[0], named.copy_with_count(1));
        // The two left on the ground still carry the component.
        assert_eq!(
            ferrite_entity::item::full_stack(store.data(key).unwrap()),
            named.copy_with_count(2)
        );
    }

    fn state(name: &str, props: &[(&str, &str)]) -> u32 {
        u32::from(blocks::state_id(name, props).unwrap())
    }

    fn hopper_state(facing: &str, enabled: &str) -> u32 {
        state("hopper", &[("facing", facing), ("enabled", enabled)])
    }

    fn chest(source: &AnvilChunkSource, pos: [i32; 3]) {
        source
            .set_block(
                pos[0],
                pos[1],
                pos[2],
                state("chest", &[("facing", "north")]),
            )
            .unwrap();
    }

    fn fill_chest(source: &AnvilChunkSource, pos: [i32; 3], stack: ItemStack) {
        let mut items = vec![ItemStack::empty(); 27];
        items[0] = stack;
        block_container::store_slots(source, pos, "minecraft:chest", &items);
    }

    #[test]
    fn insert_fills_matching_stacks_then_empty_slots() {
        let mut items = vec![ItemStack::empty(); SIZE];
        let stone = ItemStack::from_name("stone").unwrap().copy_with_count(64);
        items[0] = stone.clone();
        // A full matching stack takes nothing, so the second stack goes in the next slot.
        assert_eq!(insert(&mut items, stone.clone()), None);
        assert_eq!(items[1].count, 64);
        // Two more stacks fill the middle slots, one more fills the last slot.
        assert_eq!(insert(&mut items, stone.copy_with_count(128)), None);
        assert_eq!(items[3].count, 64);
        assert_eq!(insert(&mut items, stone.clone()), None);
        assert_eq!(items[4].count, 64);
        // A full hopper keeps the whole stack.
        let left = insert(&mut items, stone).unwrap();
        assert_eq!(left.count, 64);
    }

    #[test]
    fn comparator_signal_scales_with_filled_slots() {
        let mut items = vec![ItemStack::empty(); SIZE];
        assert_eq!(comparator_signal(&items), 0);
        items[0] = ItemStack::from_name("stone").unwrap();
        assert_eq!(comparator_signal(&items), 3);
        for item in &mut items {
            *item = ItemStack::from_name("stone").unwrap();
        }
        assert_eq!(comparator_signal(&items), 15);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn hopper_chain_moves_one_item_per_eight_ticks() {
        let source = loaded().await;
        // Source chest at y=66, two hoppers at y=65 and y=64, destination chest at y=63.
        chest(&source, [8, 66, 8]);
        source
            .set_block(8, 65, 8, hopper_state("down", "true"))
            .unwrap();
        source
            .set_block(8, 64, 8, hopper_state("down", "true"))
            .unwrap();
        chest(&source, [8, 63, 8]);
        fill_chest(
            &source,
            [8, 66, 8],
            ItemStack::from_name("stone").unwrap().copy_with_count(64),
        );

        let mut hoppers = Hoppers::default();
        hoppers.blocks_changed(&source, &[[8, 65, 8], [8, 64, 8]]);
        let mut entities = EntityStore::default();
        let mut rng = Rng::default();
        for _ in 0..8 {
            hoppers.tick(&source, &mut entities, &mut rng);
        }
        let source_items = block_container::load_slots(&source, [8, 66, 8], 27);
        assert_eq!(source_items[0].count, 63);
        assert_eq!(
            block_container::load_slots(&source, [8, 63, 8], 27)[0].count,
            1
        );
        for _ in 0..8 {
            hoppers.tick(&source, &mut entities, &mut rng);
        }
        assert_eq!(
            block_container::load_slots(&source, [8, 63, 8], 27)[0].count,
            2
        );
    }

    /// A hopper is a block entity: outside the simulation distance it moves nothing and keeps
    /// its state, and it starts moving again when a player comes close.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_hopper_outside_the_simulation_distance_waits_for_a_player() {
        let source = loaded().await;
        chest(&source, [6, 66, 6]);
        source
            .set_block(6, 65, 6, hopper_state("down", "true"))
            .unwrap();
        chest(&source, [6, 64, 6]);
        fill_chest(
            &source,
            [6, 66, 6],
            ItemStack::from_name("stone").unwrap().copy_with_count(8),
        );
        let mut hoppers = Hoppers::default();
        hoppers.blocks_changed(&source, &[[6, 65, 6]]);
        let mut entities = EntityStore::default();
        let mut rng = Rng::default();
        let held = std::collections::HashMap::from([(ferrite_region::ChunkPos(0, 0), 1)]);
        let far = crate::game::chunk_level::TickingChunks::around(&held, &[(40, 40)]);
        for _ in 0..20 {
            hoppers.tick_in(&source, &mut entities, &mut rng, &far);
        }
        assert_eq!(
            block_container::load_slots(&source, [6, 64, 6], 27)[0].count,
            0,
            "a frozen hopper moves nothing"
        );
        let near = crate::game::chunk_level::TickingChunks::around(&held, &[(0, 0)]);
        for _ in 0..20 {
            hoppers.tick_in(&source, &mut entities, &mut rng, &near);
        }
        assert!(
            block_container::load_slots(&source, [6, 64, 6], 27)[0].count > 0,
            "it resumes once a player is close"
        );
    }

    /// The cooldown counts down in memory: no block entity write (so no chunk re-encode) between
    /// the move that starts it and the tick it reaches zero, and the stored value ends at zero.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_cooldown_counts_down_without_writing_the_block_entity() {
        let source = loaded().await;
        chest(&source, [6, 66, 6]);
        source
            .set_block(6, 65, 6, hopper_state("down", "true"))
            .unwrap();
        chest(&source, [6, 64, 6]);
        fill_chest(
            &source,
            [6, 66, 6],
            ItemStack::from_name("stone").unwrap().copy_with_count(8),
        );
        let mut hoppers = Hoppers::default();
        hoppers.blocks_changed(&source, &[[6, 65, 6]]);
        let mut entities = EntityStore::default();
        let mut rng = Rng::default();
        hoppers.tick(&source, &mut entities, &mut rng);
        assert_eq!(load(&source, [6, 65, 6]).cooldown, COOLDOWN);
        let epoch = source.mutation_epoch(0, 0);
        for _ in 0..(COOLDOWN - 1) {
            hoppers.tick(&source, &mut entities, &mut rng);
        }
        assert_eq!(
            source.mutation_epoch(0, 0),
            epoch,
            "no write while counting"
        );
        assert_eq!(load(&source, [6, 65, 6]).cooldown, COOLDOWN);
        // The last tick of the cooldown stores zero; the next one moves again.
        hoppers.tick(&source, &mut entities, &mut rng);
        assert_eq!(load(&source, [6, 65, 6]).cooldown, 0);
        hoppers.tick(&source, &mut entities, &mut rng);
        assert_eq!(load(&source, [6, 65, 6]).cooldown, COOLDOWN);
        assert_eq!(
            block_container::load_slots(&source, [6, 64, 6], 27)[0].count,
            2
        );
    }

    /// A hopper replaced mid-cooldown is a new block entity with no cooldown, as before.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_replaced_hopper_forgets_the_in_memory_cooldown() {
        let source = loaded().await;
        chest(&source, [10, 66, 10]);
        source
            .set_block(10, 65, 10, hopper_state("down", "true"))
            .unwrap();
        chest(&source, [10, 64, 10]);
        fill_chest(
            &source,
            [10, 66, 10],
            ItemStack::from_name("stone").unwrap().copy_with_count(8),
        );
        let mut hoppers = Hoppers::default();
        hoppers.blocks_changed(&source, &[[10, 65, 10]]);
        let mut entities = EntityStore::default();
        let mut rng = Rng::default();
        hoppers.tick(&source, &mut entities, &mut rng);
        hoppers.tick(&source, &mut entities, &mut rng);
        // Drop the block entity as breaking and re-placing the hopper does.
        source
            .update_block_entity(10, 65, 10, |entity| {
                *entity = None;
                (true, ())
            })
            .unwrap();
        hoppers.tick(&source, &mut entities, &mut rng);
        assert_eq!(
            block_container::load_slots(&source, [10, 64, 10], 27)[0].count,
            2,
            "a fresh hopper moves on its first tick"
        );
    }

    /// Timing probe (`cargo test --release -p ferrite-server --lib hopper_tick_cost -- --ignored --nocapture`):
    /// one hopper moving items from a full chest to an empty one for 4000 ticks.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "timing probe"]
    async fn hopper_tick_cost() {
        let source = loaded().await;
        chest(&source, [6, 66, 6]);
        source
            .set_block(6, 65, 6, hopper_state("down", "true"))
            .unwrap();
        chest(&source, [6, 64, 6]);
        let mut items = vec![ItemStack::empty(); 27];
        for (i, slot) in items.iter_mut().enumerate() {
            let mut stack = ItemStack::from_name(if i % 2 == 0 { "stone" } else { "dirt" })
                .unwrap()
                .copy_with_count(64);
            stack.components.insert(
                ferrite_item::component_ids::REPAIR_COST,
                ferrite_item::Component::RepairCost(i as i32),
            );
            *slot = stack;
        }
        block_container::store_slots(&source, [6, 66, 6], "minecraft:chest", &items);
        let mut hoppers = Hoppers::default();
        hoppers.blocks_changed(&source, &[[6, 65, 6]]);
        let mut entities = EntityStore::default();
        let mut rng = Rng::default();
        let start = std::time::Instant::now();
        for _ in 0..4000 {
            hoppers.tick(&source, &mut entities, &mut rng);
        }
        let elapsed = start.elapsed();
        eprintln!("HOPPER 4000 ticks: {elapsed:?} ({:?}/tick)", elapsed / 4000);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_idle_hopper_resumes_when_its_container_is_filled_later() {
        let source = loaded().await;
        chest(&source, [12, 66, 12]);
        source
            .set_block(12, 65, 12, hopper_state("down", "true"))
            .unwrap();
        chest(&source, [12, 64, 12]);
        let mut hoppers = Hoppers::default();
        hoppers.blocks_changed(&source, &[[12, 65, 12]]);
        let mut entities = EntityStore::default();
        let mut rng = Rng::default();
        // Nothing to move: the scan is cached as idle.
        for _ in 0..20 {
            hoppers.tick(&source, &mut entities, &mut rng);
        }
        assert!(hoppers.idle.contains_key(&[12, 65, 12]));
        fill_chest(
            &source,
            [12, 66, 12],
            ItemStack::from_name("stone").unwrap().copy_with_count(2),
        );
        for _ in 0..2 {
            hoppers.tick(&source, &mut entities, &mut rng);
        }
        assert_eq!(
            block_container::load_slots(&source, [12, 64, 12], 27)[0].count,
            1
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn powered_hopper_stops_and_data_round_trips() {
        let source = loaded().await;
        chest(&source, [2, 70, 2]);
        source
            .set_block(2, 69, 2, hopper_state("down", "false"))
            .unwrap();
        fill_chest(
            &source,
            [2, 70, 2],
            ItemStack::from_name("stone").unwrap().copy_with_count(3),
        );
        let mut hoppers = Hoppers::default();
        hoppers.blocks_changed(&source, &[[2, 69, 2]]);
        let mut entities = EntityStore::default();
        let mut rng = Rng::default();
        for _ in 0..20 {
            hoppers.tick(&source, &mut entities, &mut rng);
        }
        assert_eq!(
            block_container::load_slots(&source, [2, 70, 2], 27)[0].count,
            3
        );
        assert!(load(&source, [2, 69, 2]).items.iter().all(|s| s.is_empty()));

        // Unlocking it moves items again, and the cooldown is persisted.
        source
            .set_block(2, 69, 2, hopper_state("down", "true"))
            .unwrap();
        for _ in 0..8 {
            hoppers.tick(&source, &mut entities, &mut rng);
        }
        assert_eq!(
            block_container::load_slots(&source, [2, 70, 2], 27)[0].count,
            2
        );
        assert!(load(&source, [2, 69, 2]).cooldown > 0);
        let entity = source.block_entity(2, 69, 2).unwrap();
        assert!(entity.data.get("Items").is_some());
        assert!(entity.data.get("TransferCooldown").is_some());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_hopper_skips_disabled_crafter_inputs() {
        let source = loaded().await;
        let crafter = u32::from(ferrite_data::blocks::default_state("crafter").unwrap());
        source.set_block(3, 69, 3, crafter).unwrap();
        crate::game::dispenser::store(
            &source,
            [3, 69, 3],
            crate::game::dispenser::Kind::Crafter,
            &crate::game::dispenser::DispenserData {
                items: vec![ItemStack::empty(); 9],
                disabled: 1,
                owner: None,
            },
        );
        source
            .set_block(3, 70, 3, hopper_state("down", "true"))
            .unwrap();
        let mut hopper = load(&source, [3, 70, 3]);
        hopper.items[0] = ItemStack::from_name("stone").unwrap().copy_with_count(2);
        store(&source, [3, 70, 3], &hopper);

        let mut hoppers = Hoppers::default();
        hoppers.blocks_changed(&source, &[[3, 70, 3]]);
        let mut entities = EntityStore::default();
        let mut rng = Rng::default();
        for _ in 0..8 {
            hoppers.tick(&source, &mut entities, &mut rng);
        }
        let grid = block_container::load_slots(&source, [3, 69, 3], 9);
        assert!(grid[0].is_empty(), "slot 0 is disabled");
        assert_eq!(grid[1].count, 1, "the first enabled slot takes the item");
    }

    #[test]
    fn insert_rules_respect_container_faces() {
        assert_eq!(
            insert_slots("furnace", Face::Top, 3)
                .iter()
                .collect::<Vec<_>>(),
            vec![0]
        );
        assert_eq!(
            insert_slots("furnace", Face::Side, 3)
                .iter()
                .collect::<Vec<_>>(),
            vec![1]
        );
        assert!(
            insert_slots("furnace", Face::Bottom, 3)
                .iter()
                .next()
                .is_none()
        );
        assert_eq!(
            insert_slots("brewing_stand", Face::Top, 5)
                .iter()
                .collect::<Vec<_>>(),
            vec![3]
        );
        assert_eq!(
            extract_slots("furnace", 3).iter().collect::<Vec<_>>(),
            vec![2]
        );
        assert_eq!(
            extract_slots("hopper", SIZE).iter().collect::<Vec<_>>(),
            (0..SIZE).collect::<Vec<_>>()
        );
        assert_eq!(
            insert_slots("crafter", Face::Top, 9)
                .with_disabled_mask(0b10)
                .iter()
                .collect::<Vec<_>>(),
            vec![0, 2, 3, 4, 5, 6, 7, 8]
        );
    }
}
