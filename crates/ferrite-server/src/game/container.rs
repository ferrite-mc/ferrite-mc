//! A player's inventory and open container menu on the server (vanilla `ServerPlayer`'s
//! `inventoryMenu`/`containerMenu` and the container handlers of
//! `ServerGamePacketListenerImpl`).

use ferrite_inventory::{ClickInput, Clicker, Crafter, Menu, PlayerInventory, Sync};
use ferrite_item::{HashedSlot, ItemStack};
use ferrite_protocol::VarInt;
use ferrite_protocol::packets::play::{
    BlockEvent, ClientboundContainerClose, ContainerButtonClick, ContainerClick, ContainerContent,
    ContainerSetData, ContainerSlot, CreativeSlot, OpenScreen, ServerboundBundleItemSelected,
    ServerboundContainerSlotStateChanged, SetBeacon, SetCursorItem, SoundEffect,
};

use super::anvil::AnvilChunkSource;
use super::beacon;
use super::block_container::{self, Opened};
use super::brewing;
use super::dispenser;
use super::furnace;
use super::region::{Player, send};

/// The player's menus: the inventory menu (container 0) and the open container, if any.
#[derive(Debug)]
pub struct Containers {
    /// Vanilla `inventoryMenu`.
    pub inventory: Menu,
    /// Vanilla `containerMenu` when it is not the inventory menu.
    pub open: Option<Menu>,
    /// Vanilla `containerCounter`, the id of the last opened container (1..=100).
    counter: i32,
    /// Stacks the player dropped, spawned as item entities by the region this tick.
    pub thrown: Vec<ItemStack>,
    /// Experience a station click spawned as orbs: `(block, points)`, spawned at the block's
    /// centre by the region this tick.
    pub orbs: Vec<([i32; 3], i32)>,
    /// Snowballs, eggs and ender pearls the player threw, launched by the region this tick.
    pub launched: Vec<(ferrite_entity::arrow::Kind, Option<ItemStack>)>,
    /// Inventory slots of fishing rods the player used this tick: the region casts or reels.
    pub fishing: Vec<usize>,
    /// Plugin shoulder changes (`Player#setShoulderEntity*`, `release*ShoulderEntity`) the region applies this tick.
    pub shoulders: Vec<(
        ferrite_entity::shoulder::ShoulderSide,
        crate::game::plugin_types::ShoulderOp,
    )>,
    /// The block the open menu belongs to, for vanilla `stillValid` and shared contents.
    pub open_at: Option<OpenAt>,
    /// Contents of broken inventory blocks, spilled as item entities by the region this tick.
    pub spilled: Vec<([i32; 3], ItemStack)>,
    /// Blocks the player used bone meal on: the region broadcasts the growth particles.
    pub bone_meal_used: Vec<[i32; 3]>,
    /// Item frames and armor stands this player just placed: kind, position, clicked face, yaw.
    pub placed_entities: Vec<(&'static str, [f64; 3], i32, f32)>,
    /// Diameter of a random teleport a consumed item asked for (chorus fruit).
    pub random_teleport: Option<f64>,
    /// Stage-1 saplings bone meal grew: the region asks the worldgen host for the tree.
    pub tree_growth: Vec<[i32; 3]>,
    /// What the shulker boxes this player just broke wrote onto their items, by position, until
    /// the drop is rolled (or, in creative mode, dropped) this tick.
    pub broken_entities:
        std::collections::HashMap<[i32; 3], std::collections::BTreeMap<String, ferrite_nbt::Tag>>,
    /// State from the start of a drag, kept only long enough to give a listener the chance to
    /// cancel the finished drag.
    drag: Option<DragStart>,
    /// Per-player 27-slot Ender Chest inventory (`Player.enderChestInventory`).
    pub ender_chest: [ItemStack; 27],
    /// Mobs poured out of their buckets this tick, spawned by the region: kind, position and
    /// the bucket that held them.
    pub released: Vec<(ferrite_entity::mob::MobKind, [f64; 3], ItemStack)>,
    /// Paintings used on a wall this tick: the cell in front, the facing and the hand slot.
    pub hung: Vec<([i32; 3], i32, usize)>,
    /// Fences clicked with a lead or an empty hand: led mobs are tied to them.
    pub tied: Vec<[i32; 3]>,
}

/// The menu and inventory as they were when a client started a QuickCraft drag. A cancelled
/// `InventoryDragEvent` restores this, so the client is sent the whole menu again.
#[derive(Debug)]
struct DragStart {
    container_id: i32,
    menu: Menu,
    inventory: PlayerInventory,
}

/// What an open menu is attached to.
#[derive(Clone, Debug, PartialEq)]
pub enum OpenAt {
    /// A crafting table, whose grid belongs to the menu.
    Table([i32; 3]),
    /// A chest, trapped chest or barrel, whose items live in its block entities.
    Inventory(Opened),
    /// A furnace, blast furnace or smoker, whose items and timers live in its block entity.
    Furnace([i32; 3]),
    /// A brewing stand, whose items and timers live in its block entity.
    BrewingStand([i32; 3]),
    /// A beacon, whose pyramid level and effects live in its block entity.
    Beacon([i32; 3]),
    /// An anvil, which has no block entity.
    Anvil([i32; 3]),
    /// A crafter, whose nine inputs and disabled bits live in its block entity.
    Crafter([i32; 3]),
    /// Any other station block: the position and the block name it must still be.
    Block([i32; 3], &'static str),
    /// The chest of a donkey or mule, by entity uuid.
    Animal(uuid::Uuid),
    /// A villager or wandering trader, by entity uuid; its offers' uses are copied back.
    Trader(uuid::Uuid),
    /// An ender chest block; its 27 slots live on the player (`Containers::ender_chest`).
    EnderChest([i32; 3]),
    /// A chest minecart or chest boat/raft; its 27 slots live in `ENTITY_CHESTS` by entity uuid.
    EntityChest(uuid::Uuid),
}

static ENTITY_CHESTS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<uuid::Uuid, [ItemStack; 27]>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

pub(crate) fn load_entity_chest(id: uuid::Uuid) -> [ItemStack; 27] {
    ENTITY_CHESTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id)
        .cloned()
        .unwrap_or_else(|| std::array::from_fn(|_| ItemStack::empty()))
}

pub(crate) fn store_entity_chest(id: uuid::Uuid, slots: &[ItemStack]) {
    if slots.len() != 27 {
        return;
    }
    let mut map = ENTITY_CHESTS.lock().unwrap_or_else(|e| e.into_inner());
    let entry = map
        .entry(id)
        .or_insert_with(|| std::array::from_fn(|_| ItemStack::empty()));
    entry.clone_from_slice(slots);
}

/// Bukkit's `ClickType` and `InventoryAction` names for a vanilla click. The action is the
/// common outcome of the click, not a replay of the cursor and slot contents, so a listener
/// should rely on the click type and slot.
fn click_names(input: ClickInput, button: i8) -> (&'static str, &'static str) {
    match (input, button) {
        (ClickInput::Pickup, 1) => ("RIGHT", "PICKUP_HALF"),
        (ClickInput::Pickup, _) => ("LEFT", "PICKUP_ALL"),
        (ClickInput::QuickMove, 1) => ("SHIFT_RIGHT", "MOVE_TO_OTHER_INVENTORY"),
        (ClickInput::QuickMove, _) => ("SHIFT_LEFT", "MOVE_TO_OTHER_INVENTORY"),
        (ClickInput::Swap, 40) => ("SWAP_OFFHAND", "HOTBAR_SWAP"),
        (ClickInput::Swap, _) => ("NUMBER_KEY", "HOTBAR_SWAP"),
        (ClickInput::Clone, _) => ("MIDDLE", "CLONE_STACK"),
        (ClickInput::Throw, 1) => ("CONTROL_DROP", "DROP_ALL_SLOT"),
        (ClickInput::Throw, _) => ("DROP", "DROP_ONE_SLOT"),
        (ClickInput::PickupAll, _) => ("DOUBLE_CLICK", "COLLECT_TO_CURSOR"),
        (ClickInput::QuickCraft, _) => ("UNKNOWN", "UNKNOWN"),
    }
}

/// The plugin-facing form of a stack, for `InventoryDragEvent`'s cursors and slot map.
fn item_snapshot(stack: &ItemStack) -> crate::game::plugin_types::ItemSnapshot {
    crate::game::plugin_types::ItemSnapshot {
        material: ferrite_item::item_name(stack.item)
            .unwrap_or("minecraft:air")
            .to_owned(),
        amount: u8::try_from(stack.count).unwrap_or(u8::MAX),
    }
}

/// The block name at a position (vanilla `Level.getBlockState`).
fn block_name(source: &AnvilChunkSource, [x, y, z]: [i32; 3]) -> Option<&'static str> {
    source
        .block(x, y, z)
        .and_then(|state| u16::try_from(state).ok())
        .and_then(ferrite_data::blocks::state)
        .map(|(name, _)| name)
}

impl Default for Containers {
    fn default() -> Self {
        Self {
            inventory: Menu::inventory(),
            open: None,
            counter: 0,
            thrown: Vec::new(),
            orbs: Vec::new(),
            launched: Vec::new(),
            released: Vec::new(),
            hung: Vec::new(),
            tied: Vec::new(),
            shoulders: Vec::new(),
            fishing: Vec::new(),
            open_at: None,
            spilled: Vec::new(),
            bone_meal_used: Vec::new(),
            random_teleport: None,
            placed_entities: Vec::new(),
            tree_growth: Vec::new(),
            broken_entities: Default::default(),
            drag: None,
            ender_chest: std::array::from_fn(|_| ItemStack::empty()),
        }
    }
}

impl Containers {
    /// Vanilla `containerMenu`.
    pub fn current(&mut self) -> &mut Menu {
        self.open.as_mut().unwrap_or(&mut self.inventory)
    }

    /// Vanilla `nextContainerCounter`.
    fn next_id(&mut self) -> i32 {
        self.counter = self.counter % 100 + 1;
        self.counter
    }
}

/// The crafting recipes in effect for every menu.
pub fn crafter() -> &'static dyn Crafter {
    super::crafting::crafter()
}

/// Sends menu sync packets to a player.
pub(super) fn emit(player: &Player, out: Vec<Sync>) {
    for sync in out {
        match sync {
            Sync::Content {
                container_id,
                state_id,
                items,
                carried,
            } => send(
                player,
                &ContainerContent {
                    window: VarInt(container_id),
                    state: VarInt(state_id),
                    slots: items,
                    carried,
                },
            ),
            Sync::Slot {
                container_id,
                state_id,
                slot,
                item,
            } => send(
                player,
                &ContainerSlot {
                    window: VarInt(container_id),
                    state: VarInt(state_id),
                    slot,
                    item,
                },
            ),
            Sync::Carried(item) => send(player, &SetCursorItem { item }),
            Sync::Data {
                container_id,
                id,
                value,
            } => send(
                player,
                &ContainerSetData {
                    window: VarInt(container_id),
                    id,
                    value,
                },
            ),
        }
    }
}

/// Vanilla `BundleItem.overrideStackedOnOther`: a bundle in the clicked slot takes the carried
/// item, as many as fit (one on a right click). Returns the clicker's drops when it handled the
/// click; the slot is rewritten and the cursor keeps only what did not fit.
fn bundle_pickup(
    survival: &mut super::survival::Survival,
    inventory: &mut PlayerInventory,
    menu: &mut Menu,
    slot: usize,
    primary: bool,
    crafter: &dyn Crafter,
) -> Option<Vec<ItemStack>> {
    if slot >= menu.len() {
        return None;
    }
    let target = menu.slot(inventory, slot).clone();
    let carried = menu.carried().clone();
    if target.name() != Some("minecraft:bundle")
        || carried.is_empty()
        || !menu.can_place(slot, &target)
    {
        return None;
    }
    let mut bundle = target;
    let offered = if primary {
        carried.clone()
    } else {
        carried.copy_with_count(1)
    };
    let offered_count = offered.count;
    let remainder = survival.bundle_insert(&mut bundle, offered);
    let moved = offered_count - remainder.count;
    if moved == 0 {
        return None;
    }
    menu.set_carried(carried.copy_with_count(carried.count - moved));
    menu.set_slot(inventory, crafter, slot, bundle);
    Some(Vec::new())
}

/// Vanilla `BundleItem.overrideOtherStackedOnMe`: a bundle held on the cursor takes the clicked
/// slot's stack (one item on a right click) as far as its weight allows. Returns the clicker's
/// drops when it handled the click.
fn bundle_from_slot(
    survival: &mut super::survival::Survival,
    inventory: &mut PlayerInventory,
    menu: &mut Menu,
    slot: usize,
    primary: bool,
    crafter: &dyn Crafter,
) -> Option<Vec<ItemStack>> {
    if slot >= menu.len() {
        return None;
    }
    let mut bundle = menu.carried().clone();
    let target = menu.slot(inventory, slot).clone();
    if bundle.name() != Some("minecraft:bundle") || target.is_empty() {
        return None;
    }
    let offered = if primary {
        target.clone()
    } else {
        target.copy_with_count(1)
    };
    let offered_count = offered.count;
    let remainder = survival.bundle_insert(&mut bundle, offered);
    let moved = offered_count - remainder.count;
    if moved == 0 {
        return None;
    }
    let mut left = target;
    left.count -= moved;
    if left.count <= 0 {
        left = ItemStack::empty();
    }
    menu.set_slot(inventory, crafter, slot, left);
    menu.set_carried(bundle);
    Some(Vec::new())
}

/// Writes a crafter menu's grid and disabled bits back to its block entity, so every other
/// viewer (and a later reopen) sees the same state.
fn store_crafter(source: &AnvilChunkSource, at: [i32; 3], menu: &Menu) {
    let data = dispenser::DispenserData {
        items: menu.grid().to_vec(),
        disabled: menu.crafter_disabled_mask(),
        owner: None,
    };
    dispenser::store(source, at, dispenser::Kind::Crafter, &data);
}

impl Player {
    pub(super) fn infinite_materials(&self) -> bool {
        self.gamemode == 1
    }

    /// The `limited_crafting` game rule.
    fn limited_crafting(&self) -> bool {
        self.rules
            .lock()
            .map(|rules| rules.get_bool("limited_crafting").unwrap_or(false))
            .unwrap_or(false)
    }

    /// The crafting recipes this player has unlocked, empty when nothing is recorded yet.
    fn unlocked_recipes(&self) -> std::collections::BTreeSet<String> {
        self.recipe_state
            .lock()
            .ok()
            .and_then(|state| state.more.recipes.get(&self.uuid).cloned())
            .unwrap_or_default()
    }

    /// Vanilla `ServerboundSelectBundleItemPacket`: remembers the item selected inside the
    /// bundle in `slot`, resyncing the menu when the index does not name one.
    pub fn handle_bundle_select(&mut self, p: ServerboundBundleItemSelected) {
        if self.gamemode == 3 {
            return;
        }
        let Ok(slot) = usize::try_from(p.slot.0) else {
            return;
        };
        let stack = {
            let menu = self.menus.open.as_ref().unwrap_or(&self.menus.inventory);
            if slot >= menu.len() {
                return;
            }
            menu.slot(&self.inventory, slot).clone()
        };
        if self.survival.bundle_select(&stack, p.selected_index.0) {
            return;
        }
        // A bad index (or a stack that is not a bundle) is corrected by resending the menu.
        let menu = self
            .menus
            .open
            .as_mut()
            .unwrap_or(&mut self.menus.inventory);
        let full = menu.broadcast_full_state(&self.inventory);
        emit(self, vec![full]);
    }

    /// Sends the whole inventory menu (vanilla `initInventoryMenu`), on join.
    pub fn init_inventory_menu(&mut self) {
        let full = self.menus.inventory.broadcast_full_state(&self.inventory);
        emit(self, vec![full]);
    }

    /// Broadcasts the current menu's changed slots (vanilla `broadcastChanges`).
    pub fn sync_containers(&mut self) {
        let out = self.menus.current().broadcast_changes(&self.inventory);
        emit(self, out);
    }

    /// Replaces this player's inventory from a host-queued `player.inventory_set_async` write on
    /// the owning region thread and syncs the client menu/held slot.
    pub fn apply_host_inventory(&mut self, inventory: PlayerInventory) {
        let selected_changed = self.inventory.selected != inventory.selected;
        self.inventory = inventory;
        if selected_changed {
            send(
                self,
                &ferrite_protocol::packets::play::SetHeldSlot {
                    slot: VarInt(self.inventory.selected_slot() as i32),
                },
            );
        }
        self.sync_containers();
    }

    /// Once per tick, like `ServerPlayer.tick`: `containerMenu.broadcastChanges()`, then the
    /// open menu closes if it is no longer valid.
    pub fn tick_containers(&mut self) {
        self.load_shared_contents();
        // Vanilla ticks the furnace block entity even without a viewer; this server advances the
        // open menu, which owns the same items and timers while it is open.
        self.menus.current().tick(crafter());
        let out = self.menus.current().broadcast_changes(&self.inventory);
        emit(self, out);
        if !self.container_still_valid() {
            self.close_open_container();
        }
    }

    /// Vanilla `AbstractContainerMenu.stillValid` for a block menu: the block is still there
    /// and within the player's block interaction range plus 4 (`canInteractWithBlock(pos, 4)`).
    fn container_still_valid(&self) -> bool {
        let Some(source) = self.source.as_ref() else {
            return true;
        };
        match &self.menus.open_at {
            None => true,
            Some(OpenAt::Table([x, y, z])) => {
                let table = ferrite_data::blocks::default_state("crafting_table").map(u32::from);
                let present = source.block(*x, *y, *z);
                present.is_some() && present == table && self.within_reach([*x, *y, *z])
            }
            // A double chest stays usable while both halves are there and in reach.
            Some(OpenAt::Inventory(opened)) => {
                block_container::still_there(source, opened)
                    && opened.parts.iter().all(|&pos| self.within_reach(pos))
            }
            Some(OpenAt::Furnace([x, y, z])) => {
                block_name(source, [*x, *y, *z])
                    .and_then(furnace::kind)
                    .is_some()
                    && self.within_reach([*x, *y, *z])
            }
            Some(OpenAt::BrewingStand([x, y, z])) => {
                block_name(source, [*x, *y, *z]) == Some("minecraft:brewing_stand")
                    && self.within_reach([*x, *y, *z])
            }
            Some(OpenAt::Beacon([x, y, z])) => {
                block_name(source, [*x, *y, *z]) == Some("minecraft:beacon")
                    && self.within_reach([*x, *y, *z])
            }
            Some(OpenAt::Anvil([x, y, z])) => {
                block_name(source, [*x, *y, *z]) == Some("minecraft:anvil")
                    && self.within_reach([*x, *y, *z])
            }
            Some(OpenAt::Crafter([x, y, z])) => {
                block_name(source, [*x, *y, *z]) == Some("minecraft:crafter")
                    && self.within_reach([*x, *y, *z])
            }
            Some(OpenAt::EnderChest([x, y, z])) => {
                block_name(source, [*x, *y, *z]) == Some("minecraft:ender_chest")
                    && self.within_reach([*x, *y, *z])
            }
            // shortcut: the animal is not checked for reach or for still being there.
            Some(OpenAt::Animal(_) | OpenAt::Trader(_) | OpenAt::EntityChest(_)) => true,
            Some(OpenAt::Block([x, y, z], block)) => {
                block_name(source, [*x, *y, *z]) == Some(*block) && self.within_reach([*x, *y, *z])
            }
        }
    }

    /// Vanilla `Player.canInteractWithBlock(pos, 4.0)`: the block box is closer to the eyes
    /// than the block interaction range plus 4.
    fn within_reach(&self, [x, y, z]: [i32; 3]) -> bool {
        let eye = [self.pos[0], self.pos[1] + 1.62, self.pos[2]];
        let distance_sq: f64 = [x, y, z]
            .iter()
            .zip(eye)
            .map(|(&min, e)| {
                let min = f64::from(min);
                let d = (min - e).max(e - (min + 1.0)).max(0.0);
                d * d
            })
            .sum();
        let range = if self.gamemode == 1 { 5.0 } else { 4.5 } + 4.0;
        distance_sq < range * range
    }

    /// Vanilla `closeContainer`: tells the client, then closes on the server.
    fn close_open_container(&mut self) {
        if let Some(window) = self.menus.open.as_ref().map(Menu::container_id) {
            send(
                self,
                &ClientboundContainerClose {
                    window: VarInt(window),
                },
            );
            self.close_container();
        }
    }

    /// Closes the open menu and tells the client. Used when a trade menu's merchant is no
    /// longer owned by this region, so its snapshot cannot be used across a hand-off.
    pub fn close_open_menu(&mut self) {
        self.close_open_container();
    }

    /// Vanilla `handleContainerClick`.
    pub fn handle_container_click(&mut self, p: ContainerClick<HashedSlot>) {
        let infinite = self.infinite_materials();
        // With `limited_crafting` on, crafting grids only produce recipes this player has
        // unlocked. Other station menus keep their own crafter untouched.
        let limited = self.limited_crafting();
        let unlocked = if limited {
            self.unlocked_recipes()
        } else {
            std::collections::BTreeSet::new()
        };
        if !self.container_still_valid() {
            return;
        }
        let menu = self
            .menus
            .open
            .as_mut()
            .unwrap_or(&mut self.menus.inventory);
        if menu.container_id() != p.window.0 {
            return;
        }
        if self.gamemode == 3 {
            let full = menu.broadcast_full_state(&self.inventory);
            emit(self, vec![full]);
            return;
        }
        // Vanilla `ArmorSlot.mayPickup`: `minecraft:binding_curse` prevents removing worn armor
        // in non-creative modes (player inventory menu slots 5=HEAD, 6=CHEST, 7=LEGS, 8=FEET).
        if menu.container_id() == 0 && !infinite && (5..=8).contains(&p.slot) {
            let inv_slot = match p.slot {
                5 => ferrite_inventory::HEAD,
                6 => ferrite_inventory::CHEST,
                7 => ferrite_inventory::LEGS,
                _ => ferrite_inventory::FEET,
            };
            if ferrite_entity::combat::has_binding_curse(self.inventory.get(inv_slot)) {
                let full = menu.broadcast_full_state(&self.inventory);
                emit(self, vec![full]);
                return;
            }
        }
        let Some(input) = ClickInput::from_id(p.input.0) else {
            return;
        };
        let clicked_before = usize::try_from(p.slot)
            .ok()
            .filter(|&slot| slot < menu.len())
            .map(|slot| menu.slot(&self.inventory, slot).clone());
        let carried_before = menu.carried().clone();
        // Bukkit's `InventoryClickEvent`: a listener that cancels it leaves the menu as it was
        // and the client is shown the real contents again.
        if input != ClickInput::QuickCraft
            && let Some(plugins) = self.plugins.clone()
        {
            let (click, action) = click_names(input, p.button);
            let allowed = plugins
                .inventory_clicked(self.uuid, &self.name, i32::from(p.slot), click, action)
                .unwrap_or(true);
            if !allowed {
                let menu = self
                    .menus
                    .open
                    .as_mut()
                    .unwrap_or(&mut self.menus.inventory);
                let full = menu.broadcast_full_state(&self.inventory);
                emit(self, vec![full]);
                return;
            }
        }
        // Bukkit's `InventoryDragEvent`: a QuickCraft drag starts with status 0, adds slots
        // with status 1 and applies with status 2. Remember the menu before the drag applies
        // so a listener that cancels gets the pre-drag state back; the drag math itself stays
        // in `ferrite-inventory`.
        let drag_status = (input == ClickInput::QuickCraft).then(|| i32::from(p.button) & 3);
        if drag_status == Some(0) {
            let snapshot = self.plugins.as_ref().map(|_| {
                let menu = self.menus.open.as_ref().unwrap_or(&self.menus.inventory);
                DragStart {
                    container_id: menu.container_id(),
                    menu: menu.clone(),
                    inventory: self.inventory.clone(),
                }
            });
            self.menus.drag = snapshot;
        } else if !matches!(drag_status, Some(1) | Some(2)) {
            self.menus.drag = None;
        }
        // Take the start state before the mutable menu borrow; it is only used after the
        // existing drag math has run, to describe and possibly undo the drag.
        let finished_drag = (drag_status == Some(2))
            .then(|| self.menus.drag.take())
            .flatten();
        // Vanilla `AnvilMenu.stillValid` cost check: a player without enough levels cannot take
        // the result (creative may).
        if p.slot == 2
            && self.gamemode != 1
            && self.menus.open.as_ref().is_some_and(|menu| {
                menu.kind() == ferrite_inventory::MenuKind::Anvil
                    && menu.anvil_cost() > self.experience_level
            })
        {
            let full = self
                .menus
                .open
                .as_mut()
                .map(|menu| menu.broadcast_full_state(&self.inventory));
            if let Some(full) = full {
                emit(self, vec![full]);
            }
            return;
        }
        let maps = self.map_access();
        let menu = self
            .menus
            .open
            .as_mut()
            .unwrap_or(&mut self.menus.inventory);
        let limited = limited
            && matches!(
                menu.kind(),
                ferrite_inventory::MenuKind::Inventory
                    | ferrite_inventory::MenuKind::Crafting
                    | ferrite_inventory::MenuKind::Crafter
            );
        let limited_crafter = super::crafting::LimitedCrafter::new(crafter(), unlocked);
        let menu_crafter: &dyn Crafter = if limited { &limited_crafter } else { crafter() };
        // Vanilla `BundleItem.overrideStackedOnOther`: clicking a bundle with items on the
        // cursor puts them in, instead of picking the bundle up.
        if input == ClickInput::Pickup
            && matches!(p.button, 0 | 1)
            && let Ok(slot) = usize::try_from(p.slot)
            && let Some(drops) = bundle_pickup(
                &mut self.survival,
                &mut self.inventory,
                menu,
                slot,
                p.button == 0,
                menu_crafter,
            )
        {
            self.menus.thrown.extend(drops);
            if let (Some(OpenAt::Crafter(pos)), Some(source)) = (&self.menus.open_at, &self.source)
            {
                store_crafter(source, *pos, menu);
            }
            let out = menu.broadcast_changes(&self.inventory);
            emit(self, out);
            return;
        }
        // Vanilla `BundleItem.overrideOtherStackedOnMe`: a bundle carried on the cursor takes
        // the clicked slot's stack as far as its weight allows.
        if input == ClickInput::Pickup
            && matches!(p.button, 0 | 1)
            && let Ok(slot) = usize::try_from(p.slot)
            && let Some(drops) = bundle_from_slot(
                &mut self.survival,
                &mut self.inventory,
                menu,
                slot,
                p.button == 0,
                menu_crafter,
            )
        {
            self.menus.thrown.extend(drops);
            if let (Some(OpenAt::Crafter(pos)), Some(source)) = (&self.menus.open_at, &self.source)
            {
                store_crafter(source, *pos, menu);
            }
            let out = menu.broadcast_changes(&self.inventory);
            emit(self, out);
            return;
        }
        // Another viewer may have changed a shared container since this player last saw it.
        if let (Some(OpenAt::Inventory(opened)), Some(source)) = (&self.menus.open_at, &self.source)
        {
            let items = block_container::load(source, opened);
            menu.container_mut().clone_from_slice(&items);
        }
        if let Some(OpenAt::Animal(animal)) = &self.menus.open_at {
            // Slots 0 and 1 are the saddle and armour; the chest follows.
            let chest = menu.container_mut();
            let len = chest.len();
            chest[2..].clone_from_slice(&super::equine_chest::load(*animal, len - 2));
        }
        // `EnchantmentMenu.slotsChanged` counts the shelves again every time the slots change.
        if let (Some(OpenAt::Block(at, "minecraft:enchanting_table")), Some(source)) =
            (&self.menus.open_at, &self.source)
            && menu.kind() == ferrite_inventory::MenuKind::Enchanting
        {
            menu.set_bookshelves(super::enchant_table::bookshelves(source, *at));
        }
        // `BrewingStandMenu.PotionSlot.onTake` -> `BREWED_POTION`: a potion leaving one of the
        // three bottle slots.
        let bottles: Vec<ItemStack> = if menu.kind() == ferrite_inventory::MenuKind::BrewingStand {
            menu.container().iter().take(3).cloned().collect()
        } else {
            Vec::new()
        };
        let mut clicker = Clicker::new(&mut self.inventory, infinite, menu_crafter);
        if let Some(maps) = &maps {
            clicker = clicker.with_maps(maps);
        }
        let out = menu.handle_click(
            &mut clicker,
            p.state.0,
            p.slot,
            p.button,
            input,
            &p.changed,
            p.carried,
        );
        // Read the clicker out before touching `self.inventory` again: it holds the only
        // mutable borrow of the player inventory.
        let drops = clicker.drops;
        let taken_potions = bottles
            .iter()
            .zip(menu.container())
            .filter(|(before, after)| *before != *after && holds_potion(before))
            .count();
        let xp = clicker.xp;
        let block_xp = clicker.block_xp;
        let levels = clicker.levels;
        let crafted = clicker.crafted;
        // A bundle that left the clicked slot or the cursor no longer has a selectable
        // sub-item; reset the single selection index vanilla keeps per player.
        let is_bundle = |stack: &ItemStack| stack.name() == Some("minecraft:bundle");
        let clicked_after = usize::try_from(p.slot)
            .ok()
            .filter(|&slot| slot < menu.len())
            .map(|slot| menu.slot(&self.inventory, slot).clone());
        let removed_from_slot = clicked_before
            .as_ref()
            .zip(clicked_after.as_ref())
            .is_some_and(|(before, after)| is_bundle(before) && !is_bundle(after));
        if removed_from_slot || (is_bundle(&carried_before) && !is_bundle(menu.carried())) {
            self.survival.bundle_selected = -1;
        }
        if let (Some(OpenAt::Inventory(opened)), Some(source)) = (&self.menus.open_at, &self.source)
        {
            block_container::store(source, opened, menu.container());
        }
        if let (Some(OpenAt::Crafter(pos)), Some(source)) = (&self.menus.open_at, &self.source) {
            store_crafter(source, *pos, menu);
        }
        if let Some(OpenAt::Animal(animal)) = &self.menus.open_at {
            super::equine_chest::store(*animal, &menu.container()[2..]);
        }
        if matches!(&self.menus.open_at, Some(OpenAt::EnderChest(_)))
            && menu.container().len() == self.menus.ender_chest.len()
        {
            self.menus.ender_chest.clone_from_slice(menu.container());
        }
        if let Some(OpenAt::EntityChest(entity_id)) = &self.menus.open_at {
            store_entity_chest(*entity_id, menu.container());
        }
        // One `InventoryDragEvent` for the slots whose contents the drag changed. Cancelling
        // restores the menu from the start of the drag and resends its whole state.
        if let Some(start) = finished_drag
            && start.container_id == menu.container_id()
            && let Some(plugins) = self.plugins.clone()
        {
            let before = start.menu.items(&start.inventory);
            let after = menu.items(&self.inventory);
            let changed: Vec<(i32, crate::game::plugin_types::ItemSnapshot)> = after
                .iter()
                .enumerate()
                .filter(|(slot, item)| before.get(*slot) != Some(*item))
                .map(|(slot, item)| (slot as i32, item_snapshot(item)))
                .collect();
            if !changed.is_empty() {
                let old_cursor = item_snapshot(start.menu.carried());
                let new_cursor = item_snapshot(menu.carried());
                let allowed = plugins
                    .inventory_dragged(self.uuid, &self.name, &old_cursor, &new_cursor, &changed)
                    .unwrap_or(true);
                if !allowed {
                    // The click was already persisted for chests and animal inventories;
                    // restore the start-of-drag container as well as the menu.
                    if let (Some(OpenAt::Inventory(opened)), Some(source)) =
                        (&self.menus.open_at, &self.source)
                    {
                        block_container::store(source, opened, start.menu.container());
                    }
                    if let (Some(OpenAt::Crafter(pos)), Some(source)) =
                        (&self.menus.open_at, &self.source)
                    {
                        store_crafter(source, *pos, &start.menu);
                    }
                    if let Some(OpenAt::Animal(animal)) = &self.menus.open_at {
                        super::equine_chest::store(*animal, &start.menu.container()[2..]);
                    }
                    if matches!(&self.menus.open_at, Some(OpenAt::EnderChest(_)))
                        && start.menu.container().len() == self.menus.ender_chest.len()
                    {
                        self.menus
                            .ender_chest
                            .clone_from_slice(start.menu.container());
                    }
                    *menu = start.menu;
                    self.inventory = start.inventory;
                    let full = menu.broadcast_full_state(&self.inventory);
                    emit(self, vec![full]);
                    return;
                }
            }
        }
        self.menus.thrown.extend(drops);
        // `GrindstoneMenu$4.onTake` awards through `ContainerLevelAccess`: only a grindstone
        // block spawns the orbs; one opened without a block pays nothing.
        if block_xp > 0
            && let Some(OpenAt::Block(at, "minecraft:grindstone")) = self.menus.open_at
        {
            self.menus.orbs.push((at, block_xp));
        }
        for _ in 0..taken_potions {
            super::recipe_unlock::push_plain(
                self.uuid,
                super::recipe_unlock::PlainEvent {
                    trigger: "minecraft:brewed_potion",
                    ..Default::default()
                },
            );
        }
        if !crafted.is_empty() {
            let uuid = self.uuid;
            super::recipe_unlock::CRAFTED
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .extend(crafted.into_iter().map(|id| (uuid, id)));
        }
        emit(self, out);
        if xp > 0.0 {
            let points = whole_points(xp, &mut self.rng);
            self.add_experience(points);
        }
        if levels > 0 {
            self.spend_levels(levels);
        }
    }

    /// Vanilla `ServerPlayer.handleRenameItem`: only an anvil menu accepts a rename, and the name
    /// is limited to 50 characters.
    pub fn rename_item(&mut self, name: String) {
        let Some(menu) = self.menus.open.as_mut() else {
            return;
        };
        menu.rename(name.chars().take(50).collect(), crafter());
        let out = self.menus.current().broadcast_changes(&self.inventory);
        emit(self, out);
    }

    /// Vanilla `ServerPlayer.handleContainerButtonClick`: enchant choices, stonecutter recipes
    /// and loom patterns all arrive as button clicks on the open menu.
    pub fn handle_container_button(&mut self, p: ContainerButtonClick) {
        let Some(menu) = self
            .menus
            .open
            .as_mut()
            .filter(|menu| menu.container_id() == p.window.0)
        else {
            return;
        };
        // Vanilla `EnchantmentMenu.doClick` refuses a choice the player cannot pay for.
        if self.gamemode != 1 {
            let cost = menu.enchant_cost(p.button.0);
            if cost > self.experience_level {
                let full = menu.broadcast_full_state(&self.inventory);
                emit(self, vec![full]);
                return;
            }
        }
        let fresh = uuid::Uuid::new_v4().as_u128() as i32;
        let spent = menu.button_click(p.button.0, fresh);
        if spent.is_some() && menu.kind() == ferrite_inventory::MenuKind::Enchanting {
            self.enchant_seed = menu.enchanting_seed();
        }
        let out = menu.broadcast_changes(&self.inventory);
        emit(self, out);
        if let Some(spent) = spent {
            self.spend_levels(spent);
            // `EnchantmentMenu.clickMenuButton` -> `CriteriaTriggers.ENCHANTED_ITEM`.
            if self.menus.open.as_ref().map(Menu::kind)
                == Some(ferrite_inventory::MenuKind::Enchanting)
            {
                super::recipe_unlock::push_plain(
                    self.uuid,
                    super::recipe_unlock::PlainEvent {
                        trigger: "minecraft:enchanted_item",
                        ..Default::default()
                    },
                );
            }
        }
    }

    /// `Player#openMerchant`: a trading screen for offers a plugin defined. The open menu tracks
    /// the uses; the plugin's recipes do not see them back.
    pub fn open_plugin_merchant(
        &mut self,
        title: &str,
        trades: &[crate::game::plugin_types::MerchantTrade],
    ) {
        use ferrite_inventory::Trade;
        let stack = |item: &crate::game::plugin_types::ItemSnapshot| {
            ferrite_item::item_id(&item.material)
                .map(|id| ItemStack::with_count(id, i32::from(item.amount)))
        };
        let mut offers = Vec::new();
        for trade in trades {
            let (Some(wants), Some(gives)) = (stack(&trade.wants), stack(&trade.gives)) else {
                continue;
            };
            let mut offer = Trade::new(wants, gives, trade.max_uses, trade.xp);
            offer.second_wants = trade.second_wants.as_ref().and_then(stack);
            offer.uses = trade.uses.min(trade.max_uses);
            offer.price_multiplier = trade.price_multiplier;
            offers.push(offer);
        }
        if offers.is_empty() {
            return;
        }
        self.open_merchant_offers(title, offers, 1, 0, false, false, None);
    }

    /// The trading screen for `offers`, with the merchant's level and experience bar.
    #[allow(clippy::too_many_arguments)]
    pub fn open_merchant_offers(
        &mut self,
        title: &str,
        offers: Vec<ferrite_inventory::Trade>,
        level: i32,
        xp: i32,
        show_progress: bool,
        can_restock: bool,
        at: Option<OpenAt>,
    ) {
        let menu_offers = offers.clone();
        self.open_menu(|id| Menu::merchant(id, menu_offers), title, at);
        let Some(window) = self
            .menus
            .open
            .as_ref()
            .filter(|menu| menu.kind() == ferrite_inventory::MenuKind::Merchant)
            .map(Menu::container_id)
        else {
            return;
        };
        let cost = |stack: &ItemStack, count: i32| ferrite_protocol::packets::play::ItemCost {
            item: VarInt(i32::from(stack.item)),
            count: VarInt(count),
        };
        send(
            self,
            &ferrite_protocol::packets::play::MerchantOffers {
                window: VarInt(window),
                offers: offers
                    .iter()
                    .map(|offer| ferrite_protocol::packets::play::MerchantOffer {
                        wants: cost(&offer.wants, offer.price()),
                        gives: offer.gives.clone(),
                        second_wants: offer
                            .second_wants
                            .as_ref()
                            .map(|second| cost(second, second.count)),
                        out_of_stock: offer.is_out_of_stock(),
                        uses: offer.uses,
                        max_uses: offer.max_uses,
                        xp: offer.xp,
                        special_price: offer.special_price,
                        price_multiplier: offer.price_multiplier,
                        demand: offer.demand,
                    })
                    .collect(),
                level: VarInt(level),
                xp: VarInt(xp),
                show_progress,
                can_restock,
            },
        );
    }

    /// The offers of the villager or trader whose trading screen is open, with its uuid.
    pub fn open_trader(&self) -> Option<(uuid::Uuid, Vec<ferrite_inventory::Trade>)> {
        let Some(OpenAt::Trader(trader)) = &self.menus.open_at else {
            return None;
        };
        let menu = self.menus.open.as_ref()?;
        (menu.kind() == ferrite_inventory::MenuKind::Merchant)
            .then(|| (*trader, menu.trades().to_vec()))
    }

    /// Takes the villager XP accumulated by the open merchant menu, if it is a villager trade.
    pub fn take_trader_xp(&mut self) -> i32 {
        if !matches!(&self.menus.open_at, Some(OpenAt::Trader(_))) {
            return 0;
        }
        let Some(menu) = self.menus.open.as_mut() else {
            return 0;
        };
        if menu.kind() != ferrite_inventory::MenuKind::Merchant {
            return 0;
        }
        menu.take_villager_xp()
    }

    /// Replaces an open merchant screen's offers with the merchant's current state, so a click
    /// made after another viewer's purchase validates against newer uses and prices.
    pub fn set_trader_offers(&mut self, offers: Vec<ferrite_inventory::Trade>) {
        let Some(menu) = self.menus.open.as_mut() else {
            return;
        };
        if menu.kind() != ferrite_inventory::MenuKind::Merchant {
            return;
        }
        menu.set_trades(offers);
    }

    /// The offer picked in a merchant screen (vanilla `MerchantMenu.setSelectionHint`).
    pub fn handle_select_trade(&mut self, p: ferrite_protocol::packets::play::SelectTrade) {
        let Some(menu) = self
            .menus
            .open
            .as_mut()
            .filter(|menu| menu.kind() == ferrite_inventory::MenuKind::Merchant)
        else {
            return;
        };
        let Ok(index) = usize::try_from(p.slot.0) else {
            return;
        };
        if !menu.select_trade(index) {
            return;
        }
        let out = menu.broadcast_changes(&self.inventory);
        emit(self, out);
    }

    /// A click on a recipe in the recipe book (vanilla `ServerPlaceRecipe`): fills the open
    /// crafting grid from the inventory. A recipe that cannot be filled leaves the grid as it was
    /// and shows the recipe as a ghost. The coordinator has already checked it is unlocked.
    pub fn handle_place_recipe(&mut self, p: ferrite_protocol::packets::play::PlaceRecipe) {
        if self.gamemode == 3 {
            return;
        }
        if self.limited_crafting()
            && !super::recipe_packets::display_is_unlocked(&self.unlocked_recipes(), p.display_id.0)
        {
            return;
        }
        let menu = self
            .menus
            .open
            .as_mut()
            .unwrap_or(&mut self.menus.inventory);
        if menu.container_id() != p.window.0 {
            return;
        }
        let width = menu.grid().len().isqrt();
        let Some(layout) = super::recipe_packets::recipe_of_display(p.display_id.0)
            .and_then(|id| crafter().recipe_layout(&id, width))
        else {
            return;
        };
        if menu.place_recipe(&mut self.inventory, crafter(), &layout, p.use_max) {
            let full = menu.broadcast_full_state(&self.inventory);
            emit(self, vec![full]);
        } else if let Some(ghost) = super::recipe_packets::ghost_packet(p.window.0, p.display_id.0)
        {
            // Missing ingredients: vanilla shows the recipe as a ghost in the grid instead.
            let _ = self
                .outbound
                .send(ferrite_net::game::Outbound::Packet(ghost.into()));
        }
    }

    /// Vanilla `ServerGamePacketListenerImpl.handleContainerSlotStateChanged`: a crafter input's
    /// enable/disable toggle. Only the crafter menu the player has open may be changed, and only
    /// while the block is still there and in reach.
    pub fn handle_container_slot_state(&mut self, p: ServerboundContainerSlotStateChanged) {
        if self.gamemode == 3 {
            return;
        }
        let Some(menu) = self.menus.open.as_ref() else {
            return;
        };
        if menu.kind() != ferrite_inventory::MenuKind::Crafter
            || menu.container_id() != p.container_id.0
            || !matches!(self.menus.open_at, Some(OpenAt::Crafter(_)))
            || !self.container_still_valid()
        {
            return;
        }
        let Ok(slot) = usize::try_from(p.slot_id.0) else {
            return;
        };
        if slot >= ferrite_inventory::CRAFTER_SLOTS {
            return;
        }
        let Some(menu) = self.menus.open.as_mut() else {
            return;
        };
        if let Some(mut displaced) = menu.set_crafter_slot_enabled(crafter(), slot, p.new_state) {
            self.inventory.add(&mut displaced, self.gamemode == 1);
            if !displaced.is_empty() {
                self.menus.thrown.push(displaced);
            }
        }
        // The block entity owns the grid and the bits; persist the toggle immediately so a
        // reopen (or a save before close) sees it.
        if let (Some(OpenAt::Crafter(pos)), Some(source)) =
            (self.menus.open_at.clone(), self.source.as_ref())
        {
            let data = dispenser::DispenserData {
                items: menu.grid().to_vec(),
                disabled: menu.crafter_disabled_mask(),
                owner: None,
            };
            dispenser::store(source, pos, dispenser::Kind::Crafter, &data);
        }
        let out = menu.broadcast_changes(&self.inventory);
        emit(self, out);
    }

    pub fn handle_set_beacon(&mut self, p: SetBeacon) {
        let Some(menu) = self
            .menus
            .open
            .as_mut()
            .filter(|menu| menu.kind() == ferrite_inventory::MenuKind::Beacon)
        else {
            return;
        };
        let levels = menu.beacon_state().map_or(0, |state| state.levels);
        let primary = p.primary.map(|effect| effect.0);
        let secondary = p.secondary.map(|effect| effect.0);
        if primary.is_some_and(|effect| !beacon::valid_primary(levels, effect))
            || secondary.is_some_and(|effect| !beacon::valid_secondary(levels, effect))
        {
            return;
        }
        if !menu.confirm_beacon(primary, secondary) {
            return;
        }
        if let (Some(OpenAt::Beacon(pos)), Some(source)) =
            (self.menus.open_at.clone(), self.source.as_ref())
        {
            let mut data = beacon::load(source, pos);
            data.levels = levels;
            data.primary_effect = primary.and_then(beacon::effect_name).map(str::to_owned);
            data.secondary_effect = secondary.and_then(beacon::effect_name).map(str::to_owned);
            beacon::store(source, pos, &data);
        }
        let out = self
            .menus
            .open
            .as_mut()
            .map(|menu| menu.broadcast_changes(&self.inventory))
            .unwrap_or_default();
        emit(self, out);
    }

    /// Writes an open station menu's items and timers back to its block entity.
    fn save_station(&mut self) {
        let Some(at) = self.menus.open_at.clone() else {
            return;
        };
        let (Some(menu), Some(source)) = (self.menus.open.as_ref(), self.source.as_ref()) else {
            return;
        };
        if let OpenAt::Furnace(pos) = &at
            && let Some(kind) = block_name(source, *pos).and_then(furnace::kind)
        {
            let data = furnace::FurnaceData {
                items: menu.container().to_vec(),
                state: menu.furnace_state().cloned().unwrap_or_default(),
            };
            furnace::store(source, *pos, kind, &data);
        }
        if let OpenAt::BrewingStand(pos) = &at
            && block_name(source, *pos) == Some("minecraft:brewing_stand")
        {
            let data = brewing::BrewingData {
                items: menu.container().to_vec(),
                state: menu.brewing_state().cloned().unwrap_or_default(),
            };
            brewing::store(source, *pos, &data);
        }
        if let OpenAt::Crafter(pos) = &at {
            let data = dispenser::DispenserData {
                items: menu.grid().to_vec(),
                disabled: menu.crafter_disabled_mask(),
                owner: None,
            };
            dispenser::store(source, *pos, dispenser::Kind::Crafter, &data);
        }
        if let OpenAt::Beacon(pos) = &at
            && let Some(state) = menu.beacon_state()
        {
            let mut data = beacon::load(source, *pos);
            data.levels = state.levels;
            data.primary_effect = state
                .primary
                .and_then(beacon::effect_name)
                .map(str::to_owned);
            data.secondary_effect = state
                .secondary
                .and_then(beacon::effect_name)
                .map(str::to_owned);
            beacon::store(source, *pos, &data);
        }
        if matches!(at, OpenAt::EnderChest(_))
            && menu.container().len() == self.menus.ender_chest.len()
        {
            self.menus.ender_chest.clone_from_slice(menu.container());
        }
        if let OpenAt::EntityChest(entity_id) = at {
            store_entity_chest(entity_id, menu.container());
        }
    }

    /// Opens a 27-slot chest screen for a `chest_minecart` or `*_chest_boat` / `*_chest_raft`.
    pub fn open_entity_chest(&mut self, entity_id: uuid::Uuid, title: &str) {
        let items = load_entity_chest(entity_id);
        self.open_menu(
            |id| {
                let mut menu = Menu::generic(id, 3);
                menu.container_mut().clone_from_slice(&items);
                menu
            },
            title,
            Some(OpenAt::EntityChest(entity_id)),
        );
    }

    /// Copies a shared container's current items into the open menu. Chests, hoppers and every
    /// other block inventory share their block entity; a crafter also shares its disabled bits.
    fn load_shared_contents(&mut self) {
        let mut displaced = Vec::new();
        match (&self.menus.open_at, &self.source, self.menus.open.as_mut()) {
            (Some(OpenAt::Inventory(opened)), Some(source), Some(menu)) => {
                let items = block_container::load(source, opened);
                if items.len() == menu.container().len() {
                    menu.container_mut().clone_from_slice(&items);
                }
            }
            (Some(OpenAt::Crafter(pos)), Some(source), Some(menu)) => {
                let data = dispenser::load(source, *pos);
                displaced = menu.set_crafter_contents(&data.items, data.disabled);
                menu.refresh_result(crafter());
            }
            _ => {}
        }
        for mut item in displaced {
            self.inventory.add(&mut item, self.gamemode == 1);
            if !item.is_empty() {
                self.menus.thrown.push(item);
            }
        }
    }

    /// Opens the inventory screen of a horse, donkey, mule or llama (`mount_screen_open`): saddle,
    /// body armour and the chest columns.
    pub fn open_mount(
        &mut self,
        animal: uuid::Uuid,
        entity_id: i32,
        columns: u8,
        llama: bool,
        saddle: ItemStack,
        armor: ItemStack,
    ) {
        self.close_open_container();
        let id = self.menus.next_id();
        let mut menu = Menu::horse(id, columns, llama);
        let chest = menu.container_mut();
        let len = chest.len();
        chest[0] = saddle;
        chest[1] = armor;
        chest[2..].clone_from_slice(&super::equine_chest::load(animal, len - 2));
        send(
            self,
            &ferrite_protocol::packets::play::MountScreenOpen {
                window: VarInt(id),
                columns: VarInt(i32::from(columns)),
                entity: entity_id,
            },
        );
        let full = menu.broadcast_full_state(&self.inventory);
        let data = menu.broadcast_changes(&self.inventory);
        self.menus.open = Some(menu);
        self.menus.open_at = Some(OpenAt::Animal(animal));
        emit(self, std::iter::once(full).chain(data).collect());
    }

    /// The saddle and armour slots of the mount screen this player has open, with the animal.
    pub fn mount_gear(&self) -> Option<(uuid::Uuid, ItemStack, ItemStack)> {
        let Some(OpenAt::Animal(animal)) = &self.menus.open_at else {
            return None;
        };
        let menu = self.menus.open.as_ref()?;
        let c = menu.container();
        Some((*animal, c.first()?.clone(), c.get(1)?.clone()))
    }

    /// Vanilla `doCloseContainer`: the open menu (or the inventory screen's grid and cursor)
    /// returns its items, and the inventory menu takes over what the client was shown.
    /// Closes the open menu and writes the player's data file. Used when the player leaves and
    /// when the server stops with the player still in a region or in flight between two
    /// (a pending transfer is completed at its destination position).
    pub fn save_on_exit(&mut self) {
        self.close_container();
        self.save_player_data();
    }

    /// Persists the current player snapshot while they remain online. Unlike `save_on_exit`, this
    /// does not close menus or fire container events.
    pub fn save_player_data(&self) {
        if let Some(dir) = &self.playerdata
            && let Err(error) = super::playerdata::save_to(
                dir,
                &self.uuid,
                &super::playerdata::Saved::capture(
                    self.pos,
                    self.yaw,
                    self.pitch,
                    self.gamemode,
                    self.dimension,
                    self.seen_credits,
                    &self.inventory,
                )
                .in_world(match self.world_id {
                    super::WorldId::Runtime(id) => Some(id),
                    super::WorldId::Vanilla(_) => None,
                })
                .riding(super::ride::vehicle_of(self.uuid))
                .with_spawn(self.spawn)
                .with_spawn_forced(self.spawn_forced)
                .with_effects(self.effects.iter())
                .with_enchant_seed(self.enchant_seed)
                .with_last_death(self.last_death.clone())
                .with_ender_chest(&self.menus.ender_chest)
                .with_vitals(self.vitals()),
            )
        {
            tracing::error!(%error, "failed to save player data");
        }
    }

    pub fn close_container(&mut self) {
        self.menus.drag = None;
        if let Some(plugins) = self.plugins.clone() {
            let _ = plugins.inventory_closed(self.uuid, &self.name);
        }
        self.save_station();
        if let Some(prev) = self.menus.open_at.take() {
            self.notify_container_lid(&prev, false);
        }
        let infinite = self.infinite_materials();
        let maps = self.map_access();
        let mut clicker = Clicker::new(&mut self.inventory, infinite, crafter());
        if let Some(maps) = &maps {
            clicker = clicker.with_maps(maps);
        }
        match self.menus.open.take() {
            Some(mut open) => {
                open.close(&mut clicker);
                self.menus.inventory.transfer_state(&open);
            }
            None => self.menus.inventory.close(&mut clicker),
        }
        let drops = clicker.drops;
        self.menus.thrown.extend(drops);
    }

    /// Opens a container screen (vanilla `ServerPlayer.openMenu`): any open menu closes first,
    /// then the client gets `open_screen` and the menu's full contents. `at` is the block the
    /// menu belongs to.
    pub fn open_menu(&mut self, make: impl FnOnce(i32) -> Menu, title: &str, at: Option<OpenAt>) {
        self.close_open_container();
        let id = self.menus.next_id();
        let mut menu = make(id);
        let Some(kind) = menu.kind().menu_type() else {
            return;
        };
        let Some(menu_type) = ferrite_data::registries::id("minecraft:menu", &kind) else {
            tracing::warn!(kind, "unknown menu type");
            return;
        };
        send(
            self,
            &OpenScreen {
                window: VarInt(id),
                menu: VarInt(menu_type),
                title: ferrite_protocol::types::Translatable(title.into()),
            },
        );
        let full = menu.broadcast_full_state(&self.inventory);
        // Container data (furnace lit/progress, anvil cost, ...) follows the contents.
        let data = menu.broadcast_changes(&self.inventory);
        self.menus.open = Some(menu);
        if let Some(ref open_at) = at {
            self.notify_container_lid(open_at, true);
        }
        self.menus.open_at = at;
        emit(self, std::iter::once(full).chain(data).collect());
    }

    /// Broadcasts the vanilla lid animation (`BlockEvent` action 1) and open/close sound
    /// (`block.chest.open/close`, `block.ender_chest.open/close`, `block.barrel.open/close`,
    /// `block.shulker_box.open/close`) to all viewers tracking the container's chunk.
    fn notify_container_lid(&self, at: &OpenAt, open: bool) {
        let (positions, block_name, sound_name): (Vec<[i32; 3]>, Option<&str>, Option<&str>) =
            match at {
                OpenAt::Inventory(opened) => match opened.block {
                    "minecraft:chest" | "minecraft:trapped_chest" => (
                        opened.parts.clone(),
                        Some(opened.block),
                        Some(if open {
                            "minecraft:block.chest.open"
                        } else {
                            "minecraft:block.chest.close"
                        }),
                    ),
                    "minecraft:barrel" => (
                        opened.parts.clone(),
                        None,
                        Some(if open {
                            "minecraft:block.barrel.open"
                        } else {
                            "minecraft:block.barrel.close"
                        }),
                    ),
                    b if b.ends_with("shulker_box") => (
                        opened.parts.clone(),
                        Some(b),
                        Some(if open {
                            "minecraft:block.shulker_box.open"
                        } else {
                            "minecraft:block.shulker_box.close"
                        }),
                    ),
                    _ => return,
                },
                OpenAt::EnderChest(pos) => (
                    vec![*pos],
                    Some("minecraft:ender_chest"),
                    Some(if open {
                        "minecraft:block.ender_chest.open"
                    } else {
                        "minecraft:block.ender_chest.close"
                    }),
                ),
                _ => return,
            };
        let Some(&anchor) = positions.first() else {
            return;
        };
        let chunk = (anchor[0].div_euclid(16), anchor[2].div_euclid(16));
        let block_id =
            block_name.and_then(|name| ferrite_data::registries::id("minecraft:block", name));
        let sound_id =
            sound_name.and_then(|name| ferrite_data::registries::id("minecraft:sound_event", name));
        let mut packets: Vec<ferrite_net::game::Outbound> = Vec::new();
        if let Some(block) = block_id {
            for pos in &positions {
                let mut buf = Vec::new();
                ferrite_protocol::encode_packet(
                    &BlockEvent {
                        pos: ferrite_protocol::types::BlockPos::new(pos[0], pos[1], pos[2]),
                        block: VarInt(block),
                        param_a: 1,
                        param_b: u8::from(open),
                    },
                    &mut buf,
                );
                packets.push(ferrite_net::game::Outbound::Packet(buf.into()));
            }
        }
        if let Some(sound) = sound_id {
            let mut buf = Vec::new();
            ferrite_protocol::encode_packet(
                &SoundEffect {
                    sound: super::commands_extras::sound_holder(sound),
                    source: VarInt(4),
                    x: ((anchor[0] as f64 + 0.5) * 8.0) as i32,
                    y: ((anchor[1] as f64 + 0.5) * 8.0) as i32,
                    z: ((anchor[2] as f64 + 0.5) * 8.0) as i32,
                    volume: 0.5,
                    pitch: 0.95,
                    seed: 0,
                },
                &mut buf,
            );
            packets.push(ferrite_net::game::Outbound::Packet(buf.into()));
        }
        if packets.is_empty() {
            return;
        }
        let tracking = self.tracking.lock().unwrap();
        let mut sent_self = false;
        for (viewer, (world, loaded, outbound)) in tracking.iter() {
            if *world == self.world_id && loaded.contains(&chunk) {
                if *viewer == self.uuid {
                    sent_self = true;
                }
                for pkt in &packets {
                    let _ = outbound.send(pkt.clone());
                }
            }
        }
        drop(tracking);
        if !sent_self {
            for pkt in packets {
                let _ = self.outbound.send(pkt);
            }
        }
    }

    /// A plugin's `Player#openInventory`: a chest screen over `items` that belongs to no block,
    /// so it stays open until the player or the plugin closes it. Unknown materials show as
    /// empty slots rather than failing the whole menu.
    pub fn open_plugin_inventory(
        &mut self,
        title: &str,
        rows: u8,
        shulker: bool,
        items: &[Option<crate::game::plugin_types::ItemSnapshot>],
    ) {
        let stacks: Vec<ItemStack> = items
            .iter()
            .map(|item| {
                item.as_ref()
                    .and_then(|item| {
                        let id = ferrite_item::item_id(&item.material)?;
                        Some(ItemStack::with_count(id, i32::from(item.amount)))
                    })
                    .unwrap_or_else(ItemStack::empty)
            })
            .collect();
        self.open_menu(
            |id| {
                let mut menu = if shulker {
                    Menu::shulker_box(id)
                } else {
                    Menu::generic(id, rows)
                };
                let slots = menu.container_mut();
                let count = slots.len().min(stacks.len());
                slots[..count].clone_from_slice(&stacks[..count]);
                menu
            },
            title,
            None,
        );
    }

    /// A plugin's `Player#openWorkbench`, `openAnvil`, ...: the vanilla station menu with no
    /// block behind it, so it stays open until closed. Unknown names are ignored.
    pub fn open_plugin_station(&mut self, station: &str) {
        let (make, title): (fn(i32) -> Menu, &str) = match station {
            "workbench" => (Menu::crafting, "container.crafting"),
            "anvil" => (Menu::anvil, "container.anvil"),
            "enchanting" => {
                self.open_enchanting(0, "minecraft:enchanting_table", None);
                self.grant_infinite_materials();
                return;
            }
            "grindstone" => (Menu::grindstone, "container.grindstone_title"),
            "stonecutter" => (Menu::stonecutter, "container.stonecutter"),
            "smithing" => (Menu::smithing, "container.upgrade"),
            "loom" => (Menu::loom, "container.loom"),
            "cartography" => (Menu::cartography, "container.cartography_table"),
            _ => return,
        };
        self.open_menu(make, title, None);
        self.grant_infinite_materials();
    }

    /// Opens an enchanting table's menu with the buttons the player's seed and the `shelves`
    /// around the table give (`at` is the table; a command-opened table has none).
    fn open_enchanting(&mut self, shelves: i32, block: &'static str, at: Option<[i32; 3]>) {
        let seed = self.enchant_seed;
        let table: std::sync::Arc<dyn ferrite_inventory::EnchantTable> =
            std::sync::Arc::new(super::enchant_table::VanillaEnchantTable);
        self.open_menu(
            move |id| {
                let mut menu = Menu::enchanting(id);
                menu.set_enchanting(table, shelves, seed);
                menu
            },
            "container.enchant",
            at.map(|at| OpenAt::Block(at, block)),
        );
        self.grant_infinite_materials();
    }

    /// A creative viewer's anvil has no 40-level cap.
    fn grant_infinite_materials(&mut self) {
        let creative = self.gamemode == 1;
        if let Some(menu) = self.menus.open.as_mut() {
            menu.set_infinite_materials(creative);
        }
    }

    /// Builds and sends one packet a plugin asked for (see `plugins/network.rs`).
    pub fn send_plugin_packet(&mut self, packet: crate::game::plugin_types::PluginPacket) {
        use crate::game::plugin_types::PluginPacket;
        use ferrite_protocol::{codec::RestBytes, types::BlockPos};
        match packet {
            PluginPacket::BlockChange { pos, state } => send(
                self,
                &ferrite_protocol::packets::play::BlockUpdate {
                    location: BlockPos::new(pos[0], pos[1], pos[2]).pack(),
                    block_state: VarInt(state as i32),
                },
            ),
            PluginPacket::PluginMessage { channel, data } => send(
                self,
                &ferrite_protocol::packets::play::CustomPayload {
                    channel,
                    data: RestBytes(data),
                },
            ),
            PluginPacket::Transfer { host, port } => send(
                self,
                &ferrite_protocol::packets::play::Transfer {
                    host,
                    port: VarInt(i32::from(port)),
                },
            ),
            PluginPacket::ResourcePackPush {
                id,
                url,
                hash,
                required,
                prompt,
            } => send(
                self,
                &ferrite_protocol::packets::play::ResourcePackPush {
                    id,
                    url,
                    hash,
                    required,
                    // `ClientboundResourcePackPushPacket.prompt`: an optional network component.
                    prompt: prompt
                        .and_then(|json| ferrite_text::Component::from_json(&json).ok())
                        .map(|text| ferrite_protocol::types::NetworkText::Rich(text.to_nbt())),
                },
            ),
            PluginPacket::Particle {
                particle,
                options,
                force,
                pos,
                spread,
                speed,
                count,
                randomization,
            } => send(
                self,
                &ferrite_protocol::packets::play::LevelParticles {
                    particle: ferrite_protocol::types::ParticleOptions::with_data(
                        particle, options,
                    ),
                    long_distance: force,
                    always_show: force,
                    x: pos[0],
                    y: pos[1],
                    z: pos[2],
                    velocity_x: spread[0],
                    velocity_y: spread[1],
                    velocity_z: spread[2],
                    speed: speed[0],
                    speed_y: speed[1],
                    speed_z: speed[2],
                    count: VarInt(count),
                    randomization: VarInt(randomization),
                },
            ),
            PluginPacket::WorldBorder {
                x,
                z,
                diameter,
                warning_blocks,
                warning_time,
            } => send(
                self,
                &ferrite_protocol::packets::play::InitializeBorder {
                    x,
                    z,
                    old_diameter: diameter,
                    new_diameter: diameter,
                    speed: ferrite_protocol::VarLong(0),
                    portal_teleport_boundary: VarInt(29_999_984),
                    warning_blocks: VarInt(warning_blocks),
                    warning_time: VarInt(warning_time),
                },
            ),
            PluginPacket::ResourcePackPop { id } => send(
                self,
                &ferrite_protocol::packets::play::ResourcePackPop { id },
            ),
            PluginPacket::Animation { action } => {
                let update = ferrite_net::game::packet(&ferrite_protocol::packets::play::Animate {
                    id: VarInt(self.entity),
                    action,
                });
                let tracking = self.tracking.lock().unwrap();
                super::region::broadcast_tracked_chunk(
                    &tracking,
                    self.world_id,
                    (self.chunk.0, self.chunk.1),
                    &update,
                );
            }
            PluginPacket::WindowProperty { id, value } => {
                if self.menus.open.is_some() {
                    let window = self.menus.current().container_id();
                    send(
                        self,
                        &ContainerSetData {
                            window: VarInt(window),
                            id,
                            value,
                        },
                    );
                }
            }
            PluginPacket::StoreCookie { key, payload } => send(
                self,
                &ferrite_protocol::packets::play::StoreCookie { key, payload },
            ),
            PluginPacket::OpenSign { pos, front } => {
                super::blocks::open_sign_editor(self, pos, front);
            }
            PluginPacket::OpenMerchant { title, trades } => {
                self.open_plugin_merchant(&title, &trades)
            }
            PluginPacket::WakeUp => super::blocks::wake(self),
            PluginPacket::RetrieveCookie { key } => {
                send(
                    self,
                    &ferrite_protocol::packets::play::CookieRequest { key },
                );
            }
            PluginPacket::DropSelected { all } => {
                self.drop_selected(all);
                // The client did not take the item out itself, so show it the new contents.
                let full = self.menus.current().broadcast_full_state(&self.inventory);
                emit(self, vec![full]);
            }
            PluginPacket::DropStack { item } => {
                if let Some(id) = ferrite_item::item_id(&item.material) {
                    self.menus
                        .thrown
                        .push(ItemStack::with_count(id, i32::from(item.amount)));
                }
            }
            PluginPacket::Scoreboard(step) => {
                use crate::game::plugin_types::ScoreboardStep as S;
                use ferrite_protocol::packets::play as p;
                use ferrite_protocol::types::PlainText;
                match step {
                    S::Objective {
                        name,
                        method,
                        display,
                        hearts,
                    } => send(
                        self,
                        &p::SetObjective {
                            name,
                            mode: method,
                            display_name: (method != 1).then_some(PlainText(display)),
                            render_type: (method != 1).then(|| VarInt(i32::from(hearts))),
                            number_format: None,
                        },
                    ),
                    S::Display { slot, name } => send(
                        self,
                        &p::SetDisplayObjective {
                            slot: VarInt(slot),
                            objective: name,
                        },
                    ),
                    S::Score {
                        owner,
                        objective,
                        score,
                    } => send(
                        self,
                        &p::SetScore {
                            entity: owner,
                            objective,
                            value: VarInt(score),
                            display_name: None,
                            number_format: None,
                        },
                    ),
                    S::Team {
                        name,
                        method,
                        params: p_params,
                        players,
                    } => {
                        use ferrite_protocol::packets::play::{TeamAction, TeamParams};
                        let params = |params: Vec<String>| {
                            let [display, options, tag, collision, color, prefix, suffix] =
                                <[String; 7]>::try_from(params).unwrap_or_default();
                            TeamParams {
                                display_name: PlainText(display),
                                prefix: PlainText(prefix),
                                suffix: PlainText(suffix),
                                nametag_visibility: VarInt(tag.parse().unwrap_or(0)),
                                collision_rule: VarInt(collision.parse().unwrap_or(0)),
                                color: color
                                    .parse::<i32>()
                                    .ok()
                                    .filter(|c| (0..=15).contains(c))
                                    .map(VarInt),
                                options: options.parse().unwrap_or(0),
                            }
                        };
                        let action = match method {
                            0 => TeamAction::Add {
                                params: params(p_params),
                                players,
                            },
                            1 => TeamAction::Remove,
                            2 => TeamAction::Change(params(p_params)),
                            3 => TeamAction::Join(players),
                            _ => TeamAction::Leave(players),
                        };
                        send(self, &p::PlayerTeam { name, action });
                    }
                    S::Reset { owner, objective } => send(
                        self,
                        &p::ResetScore {
                            entity: owner,
                            objective: (!objective.is_empty()).then_some(objective),
                        },
                    ),
                }
            }
            PluginPacket::BossBar(change) => {
                use crate::game::plugin_types::BossBarChange as C;
                use ferrite_protocol::packets::play::{BossBar, BossBarAction as A};
                use ferrite_protocol::types::PlainText;
                let (uuid, action) = match change {
                    C::Add {
                        id,
                        name,
                        progress,
                        color,
                        overlay,
                        flags,
                    } => (
                        id,
                        A::Add {
                            name: PlainText(name),
                            progress,
                            color: VarInt(color),
                            overlay: overlay as u8,
                            flags,
                        },
                    ),
                    C::Remove { id } => (id, A::Remove),
                    C::Progress { id, progress } => (id, A::UpdateProgress(progress)),
                    C::Name { id, name } => (id, A::UpdateName(PlainText(name))),
                    C::Style { id, color, overlay } => (
                        id,
                        A::UpdateStyle {
                            color: VarInt(color),
                            overlay: overlay as u8,
                        },
                    ),
                    C::Flags { id, flags } => (id, A::UpdateProperties(flags)),
                };
                send(self, &BossBar { uuid, action });
            }
            PluginPacket::ResyncInventory => {
                let full = self.menus.current().broadcast_full_state(&self.inventory);
                emit(self, vec![full]);
            }
            PluginPacket::PotionEffect {
                entity_id,
                effect,
                amplifier,
                duration,
                flags,
            } => send(
                self,
                &ferrite_protocol::packets::play::UpdateMobEffect {
                    entity_id: VarInt(entity_id),
                    effect: VarInt(effect),
                    amplifier: VarInt(amplifier),
                    duration: VarInt(duration),
                    flags,
                },
            ),
            PluginPacket::Equipment {
                entity_id,
                slot,
                item,
            } => {
                let stack = match item.and_then(|i| {
                    ferrite_item::item_id(&i.material)
                        .map(|id| ferrite_item::ItemStack::with_count(id, i32::from(i.amount)))
                }) {
                    Some(stack) => stack,
                    None => ferrite_item::ItemStack::empty(),
                };
                send(
                    self,
                    &ferrite_protocol::packets::play::SetEquipment {
                        entity_id: VarInt(entity_id),
                        slots: vec![(slot, stack)],
                    },
                );
            }
            PluginPacket::SignText {
                pos,
                lines,
                color,
                glowing,
            } => {
                let Some(type_id) =
                    ferrite_data::registries::id("minecraft:block_entity_type", "minecraft:sign")
                else {
                    return;
                };
                let mut front = ferrite_nbt::Compound::new();
                front.insert(
                    "messages".into(),
                    ferrite_nbt::Tag::List(ferrite_nbt::List::String(lines.to_vec())),
                );
                front.insert("color".into(), ferrite_nbt::Tag::String(color));
                front.insert(
                    "has_glowing_text".into(),
                    ferrite_nbt::Tag::Byte(i8::from(glowing)),
                );
                let mut data = ferrite_nbt::Compound::new();
                data.insert("front_text".into(), ferrite_nbt::Tag::Compound(front));
                send(
                    self,
                    &ferrite_protocol::packets::play::BlockEntityData {
                        location: BlockPos::new(pos[0], pos[1], pos[2]).pack(),
                        block_type: VarInt(type_id),
                        nbt: data,
                    },
                );
            }
            PluginPacket::TileUpdate { .. } => {}
            PluginPacket::ServerLinks(links) => send(
                self,
                &ferrite_protocol::packets::play::ServerLinks {
                    links: links
                        .into_iter()
                        .map(|(known, label, url)| {
                            ferrite_protocol::packets::play::ServerLinkEntry { known, label, url }
                        })
                        .collect(),
                },
            ),
            PluginPacket::PotionRemove { entity_id, effect } => send(
                self,
                &ferrite_protocol::packets::play::RemoveMobEffect {
                    entity_id: VarInt(entity_id),
                    effect: VarInt(effect),
                },
            ),
            PluginPacket::EntityEvent { entity_id, status } => send(
                self,
                &ferrite_protocol::packets::play::EntityEvent { entity_id, status },
            ),
            PluginPacket::LevelEvent { event, pos, data } => send(
                self,
                &ferrite_protocol::packets::play::LevelEvent {
                    event,
                    location: BlockPos::new(pos[0], pos[1], pos[2]).pack(),
                    data,
                    global: false,
                },
            ),
            PluginPacket::EntityHurt { entity_id, yaw } => send(
                self,
                &ferrite_protocol::packets::play::HurtAnimation {
                    id: VarInt(entity_id),
                    yaw,
                },
            ),
            PluginPacket::PickupAnimation { item, amount } => {
                let update =
                    ferrite_net::game::packet(&ferrite_protocol::packets::play::TakeItemEntity {
                        item: VarInt(item),
                        collector: VarInt(self.entity),
                        amount: VarInt(amount),
                    });
                let tracking = self.tracking.lock().unwrap();
                super::region::broadcast_tracked_chunk(
                    &tracking,
                    self.world_id,
                    (self.chunk.0, self.chunk.1),
                    &update,
                );
            }
            PluginPacket::HurtAnimation { yaw } => {
                let update =
                    ferrite_net::game::packet(&ferrite_protocol::packets::play::HurtAnimation {
                        id: VarInt(self.entity),
                        yaw,
                    });
                let tracking = self.tracking.lock().unwrap();
                super::region::broadcast_tracked_chunk(
                    &tracking,
                    self.world_id,
                    (self.chunk.0, self.chunk.1),
                    &update,
                );
            }
            PluginPacket::CompassTarget { pos } => send(
                self,
                &ferrite_protocol::packets::play::DefaultSpawn {
                    dimension: self.dimension.key().into(),
                    position: BlockPos::new(pos[0], pos[1], pos[2]).pack(),
                    yaw: 0.0,
                    pitch: 0.0,
                },
            ),
        }
    }

    /// A plugin's `Player#closeInventory`; the client gets `container_close` first.
    pub fn close_plugin_inventory(&mut self) {
        self.close_open_container();
    }

    /// Vanilla `useWithoutItem` of blocks with a menu: a crafting table opens `CraftingMenu`
    /// (`CraftingTableBlock`), a chest or barrel a `ChestMenu` over its items (`ChestBlock`,
    /// `BarrelBlock`). Using them opens the menu instead of placing the held item; returns
    /// whether the block was used.
    pub fn use_block(&mut self, location: i64, hand: i32) -> bool {
        // Doors, buttons, beds, signs, buckets and cauldrons first; menus follow.
        let before = self.inventory.get(self.hand_slot(hand)).name();
        if super::blocks::use_block(self, location, hand) {
            super::blocks::record_use(self, location, before);
            return true;
        }
        let pos = ferrite_protocol::types::BlockPos::unpack(location);
        let Some(source) = self.source.clone() else {
            return false;
        };
        let table = ferrite_data::blocks::default_state("crafting_table").map(u32::from);
        let state = source.block(pos.x, pos.y, pos.z);
        if state.is_some() && state == table {
            self.open_menu(
                Menu::crafting,
                "container.crafting",
                Some(OpenAt::Table([pos.x, pos.y, pos.z])),
            );
            return true;
        }
        if block_name(&source, [pos.x, pos.y, pos.z]) == Some("minecraft:enchanting_table") {
            let shelves = super::enchant_table::bookshelves(&source, [pos.x, pos.y, pos.z]);
            self.open_enchanting(
                shelves,
                "minecraft:enchanting_table",
                Some([pos.x, pos.y, pos.z]),
            );
            return true;
        }
        let station = match block_name(&source, [pos.x, pos.y, pos.z]) {
            Some("minecraft:grindstone") => Some((
                Menu::grindstone as fn(i32) -> Menu,
                "container.grindstone_title",
                "minecraft:grindstone",
            )),
            Some("minecraft:stonecutter") => Some((
                Menu::stonecutter as fn(i32) -> Menu,
                "container.stonecutter",
                "minecraft:stonecutter",
            )),
            Some("minecraft:smithing_table") => Some((
                Menu::smithing as fn(i32) -> Menu,
                "container.upgrade",
                "minecraft:smithing_table",
            )),
            Some("minecraft:loom") => Some((
                Menu::loom as fn(i32) -> Menu,
                "container.loom",
                "minecraft:loom",
            )),
            Some("minecraft:cartography_table") => Some((
                Menu::cartography as fn(i32) -> Menu,
                "container.cartography_table",
                "minecraft:cartography_table",
            )),
            _ => None,
        };
        if let Some((make, title, block)) = station {
            self.open_menu(
                make,
                title,
                Some(OpenAt::Block([pos.x, pos.y, pos.z], block)),
            );
            return true;
        }
        if block_name(&source, [pos.x, pos.y, pos.z]) == Some("minecraft:crafter") {
            let data = dispenser::load(&source, [pos.x, pos.y, pos.z]);
            let mut displaced = Vec::new();
            self.open_menu(
                |id| {
                    let mut menu = Menu::crafter(id);
                    displaced = menu.set_crafter_contents(&data.items, data.disabled);
                    menu.refresh_result(crafter());
                    menu
                },
                "container.crafter",
                Some(OpenAt::Crafter([pos.x, pos.y, pos.z])),
            );
            for mut item in displaced {
                self.inventory.add(&mut item, false);
                if !item.is_empty() {
                    self.menus.thrown.push(item);
                }
            }
            return true;
        }
        if block_name(&source, [pos.x, pos.y, pos.z]) == Some("minecraft:anvil") {
            self.open_menu(
                Menu::anvil,
                "container.anvil",
                Some(OpenAt::Anvil([pos.x, pos.y, pos.z])),
            );
            self.grant_infinite_materials();
            return true;
        }
        if let Some(kind) = block_name(&source, [pos.x, pos.y, pos.z]).and_then(furnace::kind) {
            let furnace::FurnaceData { items, state } =
                furnace::load(&source, [pos.x, pos.y, pos.z]);
            self.open_menu(
                |id| {
                    let mut menu = Menu::furnace(id, kind);
                    menu.container_mut().clone_from_slice(&items);
                    menu.set_furnace_state(state);
                    menu
                },
                kind.title(),
                Some(OpenAt::Furnace([pos.x, pos.y, pos.z])),
            );
            return true;
        }
        if block_name(&source, [pos.x, pos.y, pos.z]) == Some("minecraft:beacon") {
            let levels = beacon::scan_levels(&source, [pos.x, pos.y, pos.z]);
            let mut data = beacon::load(&source, [pos.x, pos.y, pos.z]);
            if data.levels != levels {
                data.levels = levels;
                beacon::store(&source, [pos.x, pos.y, pos.z], &data);
            }
            let state = ferrite_inventory::BeaconState {
                levels,
                primary: data.primary_effect.as_deref().and_then(beacon::effect_id),
                secondary: data.secondary_effect.as_deref().and_then(beacon::effect_id),
            };
            self.open_menu(
                |id| {
                    let mut menu = Menu::beacon(id);
                    menu.set_beacon_state(state);
                    menu
                },
                "container.beacon",
                Some(OpenAt::Beacon([pos.x, pos.y, pos.z])),
            );
            return true;
        }
        if block_name(&source, [pos.x, pos.y, pos.z]) == Some("minecraft:brewing_stand") {
            let brewing::BrewingData { items, state } =
                brewing::load(&source, [pos.x, pos.y, pos.z]);
            self.open_menu(
                |id| {
                    let mut menu = Menu::brewing_stand(id);
                    menu.container_mut().clone_from_slice(&items);
                    menu.set_brewing_state(state);
                    menu
                },
                "container.brewing",
                Some(OpenAt::BrewingStand([pos.x, pos.y, pos.z])),
            );
            return true;
        }
        if block_name(&source, [pos.x, pos.y, pos.z]) == Some("minecraft:ender_chest") {
            let items = self.menus.ender_chest.clone();
            self.open_menu(
                |id| {
                    let mut menu = Menu::generic(id, 3);
                    menu.container_mut().clone_from_slice(&items);
                    menu
                },
                "container.enderchest",
                Some(OpenAt::EnderChest([pos.x, pos.y, pos.z])),
            );
            return true;
        }
        if block_name(&source, [pos.x, pos.y, pos.z]) == Some("minecraft:chiseled_bookshelf")
            && let Some(cur_state) = state.and_then(|s| u16::try_from(s).ok())
        {
            let hand_slot = self.hand_slot(hand);
            let held = self.inventory.get(hand_slot).clone();
            let creative = self.gamemode == 1;
            if let Some(action) = super::bookshelf::interact(
                &source,
                [pos.x, pos.y, pos.z],
                cur_state,
                &held,
                creative,
            ) {
                self.change_block(location, state, u32::from(action.new_state));
                self.changed_blocks.push([pos.x, pos.y, pos.z]);
                if action.consumed_held {
                    self.inventory.remove(hand_slot, 1);
                }
                if let Some(mut book) = action.extracted {
                    if self.inventory.get(hand_slot).is_empty() {
                        self.inventory.set(hand_slot, book);
                    } else {
                        self.inventory.add(&mut book, false);
                        if !book.is_empty() {
                            self.menus.thrown.push(book);
                        }
                    }
                }
                return true;
            }
        }
        if matches!(
            block_name(&source, [pos.x, pos.y, pos.z]),
            Some("minecraft:suspicious_sand" | "minecraft:suspicious_gravel")
        ) && let Some(cur_state) = state.and_then(|s| u16::try_from(s).ok())
            && self.inventory.get(self.hand_slot(hand)).name() == Some("minecraft:brush")
            && let Some((next_state, loot)) =
                super::block_entities_extra::brush_block(&source, [pos.x, pos.y, pos.z], cur_state)
        {
            self.change_block(location, state, u32::from(next_state));
            self.changed_blocks.push([pos.x, pos.y, pos.z]);
            if let Some(stack) = loot
                && !stack.is_empty()
            {
                self.menus.thrown.push(stack);
            }
            return true;
        }
        if block_name(&source, [pos.x, pos.y, pos.z]) == Some("minecraft:lectern")
            && let Some(cur_state) = state.and_then(|s| u16::try_from(s).ok())
        {
            let hand_slot = self.hand_slot(hand);
            let held = self.inventory.get(hand_slot).clone();
            if let Some((next_state, taken, consumed)) =
                super::block_entities_extra::interact_lectern(
                    &source,
                    [pos.x, pos.y, pos.z],
                    cur_state,
                    &held,
                    self.sneaking,
                )
            {
                if next_state != cur_state {
                    self.change_block(location, state, u32::from(next_state));
                    self.changed_blocks.push([pos.x, pos.y, pos.z]);
                }
                if consumed && self.gamemode != 1 {
                    self.inventory.remove(hand_slot, 1);
                }
                if let Some(mut book) = taken {
                    if self.inventory.get(hand_slot).is_empty() {
                        self.inventory.set(hand_slot, book);
                    } else {
                        self.inventory.add(&mut book, false);
                        if !book.is_empty() {
                            self.menus.thrown.push(book);
                        }
                    }
                }
                return true;
            }
        }
        if block_name(&source, [pos.x, pos.y, pos.z]) == Some("minecraft:decorated_pot") {
            let hand_slot = self.hand_slot(hand);
            let held = self.inventory.get(hand_slot).clone();
            if super::block_entities_extra::insert_decorated_pot(
                &source,
                [pos.x, pos.y, pos.z],
                &held,
            ) == Some(true)
            {
                if self.gamemode != 1 {
                    self.inventory.remove(hand_slot, 1);
                }
                return true;
            }
        }
        if let Some(cur_state) = state.and_then(|s| u16::try_from(s).ok()) {
            let hand_slot = self.hand_slot(hand);
            if self.inventory.get(hand_slot).name() == Some("minecraft:bone_meal")
                && let Some(outcome) = super::special_items::apply_bone_meal(
                    &source,
                    [pos.x, pos.y, pos.z],
                    cur_state,
                    &mut self.rng,
                )
            {
                // `BoneMealItem.useOn`: the growth particles (level event 1505), then the tree
                // of a stage-1 sapling, which the region grows.
                self.menus.bone_meal_used.push([pos.x, pos.y, pos.z]);
                if let Some(tree) = outcome.grow_tree {
                    self.menus.tree_growth.push(tree);
                }
                for (upos, ustate) in outcome.changes {
                    let uloc =
                        ferrite_protocol::types::BlockPos::new(upos[0], upos[1], upos[2]).pack();
                    self.change_block(uloc, None, u32::from(ustate));
                    self.changed_blocks.push(upos);
                }
                if self.gamemode != 1 {
                    self.inventory.remove(hand_slot, 1);
                }
                return true;
            }
            if block_name(&source, [pos.x, pos.y, pos.z]) == Some("minecraft:respawn_anchor") {
                let glowstone = self.inventory.get(hand_slot).name() == Some("minecraft:glowstone");
                if let Some(outcome) = super::special_items::interact_respawn_anchor(
                    &source,
                    [pos.x, pos.y, pos.z],
                    cur_state,
                    glowstone,
                    self.dimension,
                ) {
                    match outcome {
                        super::special_items::RespawnAnchorOutcome::Charged(next) => {
                            self.change_block(location, state, u32::from(next));
                            self.changed_blocks.push([pos.x, pos.y, pos.z]);
                            if self.gamemode != 1 {
                                self.inventory.remove(hand_slot, 1);
                            }
                        }
                        super::special_items::RespawnAnchorOutcome::SetRespawn => {
                            self.spawn = Some((self.dimension, [pos.x, pos.y + 1, pos.z]));
                            self.spawn_forced = false;
                        }
                        super::special_items::RespawnAnchorOutcome::Explode(air) => {
                            self.change_block(location, state, u32::from(air));
                            self.changed_blocks.push([pos.x, pos.y, pos.z]);
                            self.explosions.push((
                                [
                                    f64::from(pos.x) + 0.5,
                                    f64::from(pos.y) + 0.5,
                                    f64::from(pos.z) + 0.5,
                                ],
                                5.0,
                                true,
                            ));
                        }
                    }
                    return true;
                }
            }
            if let Some(next_bulb) = super::special_items::toggle_copper_bulb(cur_state) {
                self.change_block(location, state, u32::from(next_bulb));
                self.changed_blocks.push([pos.x, pos.y, pos.z]);
                return true;
            }
            if block_name(&source, [pos.x, pos.y, pos.z]) == Some("minecraft:bell") {
                self.survival.rung_bells.push([pos.x, pos.y, pos.z]);
                return true;
            }
        }
        let Some(opened) = block_container::at(&source, [pos.x, pos.y, pos.z]) else {
            return false;
        };
        // `RandomizableContainer.unpackLootTable`, then `PLAYER_GENERATES_CONTAINER_LOOT`.
        for table in block_container::unpack_loot_tables(
            &source,
            &opened,
            self.uuid.as_u128() as u64 ^ 0x9e37_79b9_7f4a_7c15,
        ) {
            super::recipe_unlock::push_plain(
                self.uuid,
                super::recipe_unlock::PlainEvent {
                    trigger: "minecraft:player_generates_container_loot",
                    table: Some(table),
                    ..Default::default()
                },
            );
        }
        let items = block_container::load(&source, &opened);
        let (rows, title) = (opened.rows, opened.title);
        let shulker = block_container::is_shulker_box(opened.block);
        if !super::targeting::is_untargetable_mode(self.gamemode)
            && ferrite_data::tags::contains("block", "guarded_by_piglins", opened.block)
        {
            self.piglin_alerts.push(true);
        }
        self.open_menu(
            |id| {
                let mut menu = if shulker {
                    Menu::shulker_box(id)
                } else {
                    Menu::generic(id, rows)
                };
                menu.container_mut().clone_from_slice(&items);
                menu
            },
            title,
            Some(OpenAt::Inventory(opened)),
        );
        true
    }

    /// Vanilla `handleSetCreativeModeSlot`: slots 1..=45 of the inventory menu, or a drop for a
    /// negative slot.
    pub fn handle_creative_slot(&mut self, p: CreativeSlot<ItemStack>) {
        if !self.infinite_materials() {
            return;
        }
        let stack = p.item;
        let valid = stack.is_empty() || stack.count <= stack.max_stack_size();
        if !valid {
            return;
        }
        if (1..=45).contains(&p.slot) {
            let slot = p.slot as usize;
            self.menus
                .inventory
                .set_slot(&mut self.inventory, crafter(), slot, stack.clone());
            self.menus.inventory.set_remote_slot(slot, &stack);
            let out = self.menus.inventory.broadcast_changes(&self.inventory);
            emit(self, out);
        } else if p.slot < 0 && !stack.is_empty() {
            self.menus.thrown.push(stack);
        }
    }

    /// Vanilla `ServerPlayer.drop(all)` for the Q key: drops one or all of the selected stack.
    /// The client already removed it, so the slot is not sent back.
    pub fn drop_selected(&mut self, all: bool) {
        if self.gamemode == 3 {
            return;
        }
        let selected = self.inventory.selected_slot();
        let held = self.inventory.get(selected).count;
        if held <= 0 {
            return;
        }
        let dropped = self.inventory.remove(selected, if all { held } else { 1 });
        let left = self.inventory.get(selected).clone();
        let menu = self.menus.current();
        if let Some(slot) = menu.menu_slot_of(selected) {
            menu.set_remote_slot(slot, &left);
        }
        self.menus.thrown.push(dropped);
    }

    /// Vanilla `SWAP_ITEM_WITH_OFFHAND`.
    pub fn swap_hands(&mut self) {
        if self.gamemode == 3 {
            return;
        }
        self.survival.eating = None;
        let selected = self.inventory.selected_slot();
        let main = self.inventory.get(selected).clone();
        let off = self.inventory.get(ferrite_inventory::OFFHAND).clone();
        self.inventory.set(selected, off);
        self.inventory.set(ferrite_inventory::OFFHAND, main);
    }

    /// The stack in a hand: 0 the main hand, 1 the offhand.
    pub fn hand_slot(&self, hand: i32) -> usize {
        if hand == 0 {
            self.inventory.selected_slot()
        } else {
            ferrite_inventory::OFFHAND
        }
    }
}

/// The player's inventory as stored and restored by [`super::playerdata`].
pub fn restore(saved: Option<&super::playerdata::Saved>) -> PlayerInventory {
    saved.map_or_else(PlayerInventory::new, super::playerdata::Saved::inventory)
}

/// Whether a stack carries a potion (`PotionContents.potion` is set), as `PotionSlot.onTake`
/// requires before it triggers `brewed_potion`.
fn holds_potion(stack: &ItemStack) -> bool {
    matches!(
        stack.effective_component(ferrite_item::component_ids::POTION_CONTENTS),
        Some(ferrite_item::Component::PotionContents(contents)) if contents.potion.is_some()
    )
}

/// `AbstractFurnaceBlockEntity.createExperience`: the whole points of `xp`, plus one more with
/// the fraction as its chance, so 0.7 per iron ingot is not rounded away.
fn whole_points(xp: f32, rng: &mut ferrite_entity::Rng) -> f32 {
    let whole = xp.floor();
    let fraction = xp - whole;
    if fraction > 0.0 && rng.next_f32() < fraction {
        whole + 1.0
    } else {
        whole
    }
}

#[cfg(test)]
mod click_name_tests {
    use super::*;

    #[test]
    fn a_fractional_smelting_reward_rounds_up_with_its_fraction_as_the_chance() {
        // Regression: the fraction was always dropped, so a lone iron ingot (0.7) gave nothing.
        let mut rng = ferrite_entity::Rng::new(12);
        let total: f32 = (0..2000).map(|_| whole_points(0.7, &mut rng)).sum();
        assert!((1300.0..1500.0).contains(&total), "{total}");
        assert_eq!(whole_points(2.0, &mut rng), 2.0);
        let five_six: Vec<f32> = (0..200).map(|_| whole_points(5.6, &mut rng)).collect();
        assert!(
            five_six
                .iter()
                .all(|points| *points == 5.0 || *points == 6.0)
        );
        assert!(five_six.contains(&5.0) && five_six.contains(&6.0));
    }

    #[test]
    fn clicks_map_to_bukkit_names() {
        assert_eq!(click_names(ClickInput::Pickup, 0), ("LEFT", "PICKUP_ALL"));
        assert_eq!(click_names(ClickInput::Pickup, 1), ("RIGHT", "PICKUP_HALF"));
        assert_eq!(
            click_names(ClickInput::QuickMove, 0),
            ("SHIFT_LEFT", "MOVE_TO_OTHER_INVENTORY")
        );
        assert_eq!(click_names(ClickInput::Swap, 40).0, "SWAP_OFFHAND");
        assert_eq!(click_names(ClickInput::Swap, 3).0, "NUMBER_KEY");
        assert_eq!(click_names(ClickInput::Throw, 1).0, "CONTROL_DROP");
    }

    #[test]
    fn playerdata_inventory_round_trips_armor_offhand_and_held_slot() {
        let mut inv = PlayerInventory::new();
        let sword = ItemStack::from_name("minecraft:diamond_sword").unwrap();
        let boots = ItemStack::from_name("minecraft:diamond_boots").unwrap();
        let shield = ItemStack::from_name("minecraft:shield").unwrap();
        inv.set(0, sword.clone());
        inv.set(ferrite_inventory::FEET, boots.clone());
        inv.set(ferrite_inventory::OFFHAND, shield.clone());
        inv.selected = 5;

        let saved = super::super::playerdata::Saved::capture(
            [0.0, 64.0, 0.0],
            0.0,
            0.0,
            0,
            super::super::Dimension::Overworld,
            false,
            &inv,
        );
        let restored = restore(Some(&saved));
        assert_eq!(restored.selected, 5);
        assert_eq!(restored.get(0), &sword);
        assert_eq!(restored.get(ferrite_inventory::FEET), &boots);
        assert_eq!(restored.get(ferrite_inventory::OFFHAND), &shield);
    }

    #[test]
    fn a_bundle_on_the_cursor_takes_the_clicked_stack() {
        let mut inventory = PlayerInventory::new();
        let mut menu = ferrite_inventory::Menu::generic(1, 1);
        menu.container_mut()[0] = ItemStack::from_name("minecraft:stone")
            .unwrap()
            .copy_with_count(10);
        menu.set_carried(ItemStack::from_name("minecraft:bundle").unwrap());
        let mut survival = super::super::survival::Survival::new();
        let drops = bundle_from_slot(&mut survival, &mut inventory, &mut menu, 0, true, crafter());
        assert!(drops.is_some());
        assert!(menu.slot(&inventory, 0).is_empty());
        let Some(ferrite_item::Component::BundleContents(contents)) = menu
            .carried()
            .effective_component(ferrite_item::component_ids::BUNDLE_CONTENTS)
        else {
            panic!("the carried bundle keeps typed contents");
        };
        assert_eq!(contents.items.len(), 1);
        assert_eq!(contents.items[0].count, 10);

        // A right click takes one item from the clicked slot.
        menu.container_mut()[0] = ItemStack::from_name("minecraft:dirt")
            .unwrap()
            .copy_with_count(5);
        assert!(
            bundle_from_slot(
                &mut survival,
                &mut inventory,
                &mut menu,
                0,
                false,
                crafter()
            )
            .is_some()
        );
        assert_eq!(menu.slot(&inventory, 0).count, 4);
    }
}
