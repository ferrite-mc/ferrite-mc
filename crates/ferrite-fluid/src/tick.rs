//! Scheduled fluid simulation, based on `FlowingFluid.java#tick`, `#spread`,
//! `#getSpread` and `#getSlopeDistance`.
use crate::{
    Direction, FluidKind, FluidState, FluidWorld, block_for, can_hold_fluid_as, can_pass_at,
    fluid_state, get_new_liquid_with_rules, tick_delay,
};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::hash::{BuildHasherDefault, Hasher};

#[derive(Default)]
struct FluidFxHasher(u64);

impl Hasher for FluidFxHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut h = self.0;
        for &b in bytes {
            h = (h.rotate_left(5) ^ u64::from(b)).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        self.0 = h;
    }
    #[inline]
    fn write_i32(&mut self, i: i32) {
        self.0 = (self.0.rotate_left(5) ^ u64::from(i as u32)).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

type FastPosMap<V> = HashMap<Position, V, BuildHasherDefault<FluidFxHasher>>;

pub type Position = (i32, i32, i32);
const SIDES: [(i32, i32, i32); 4] = [(0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0)];
const NEIGHBORS: [(i32, i32, i32); 6] = [
    (0, 0, -1),
    (0, 0, 1),
    (-1, 0, 0),
    (1, 0, 0),
    (0, -1, 0),
    (0, 1, 0),
];
fn offset(p: Position, d: Position) -> Option<Position> {
    Some((
        p.0.checked_add(d.0)?,
        p.1.checked_add(d.1)?,
        p.2.checked_add(d.2)?,
    ))
}
fn direction(from: Position, to: Position) -> Direction {
    if to.0 < from.0 {
        Direction::West
    } else if to.0 > from.0 {
        Direction::East
    } else if to.1 < from.1 {
        Direction::Down
    } else if to.1 > from.1 {
        Direction::Up
    } else if to.2 < from.2 {
        Direction::North
    } else {
        Direction::South
    }
}
fn block(w: &impl FluidWorld, p: Position) -> u32 {
    w.block(p.0, p.1, p.2)
}
fn is_source_water(state: u32) -> bool {
    let fluid = fluid_state(state);
    fluid.kind == FluidKind::Water && fluid.source && crate::is_liquid_block(state)
}

/// A tick-ordered queue; duplicate positions retain the first due tick.
/// [PATCH NOTE: FLUID-TIMING-WHEEL] 64-slot fixed timing wheel handles >99% of water (5t)
/// and lava (30t) ticks in O(1) without BinaryHeap sift-up/sift-down; ticks >=64 ahead overflow
/// cleanly into `queue`.
pub struct FluidTicks {
    now: u64,
    seq: u64,
    wheel: [Vec<(u64, u64, Position)>; 64],
    wheel_mask: u64,
    queue: BinaryHeap<Reverse<(u64, u64, Position)>>,
    pending: FastPosMap<(u64, u64)>,
    /// Entries of the slot being drained that are not due yet. Swapped with the slot's own
    /// buffer afterwards, so the two keep their capacity and no slot allocates per tick.
    scratch: Vec<(u64, u64, Position)>,
    /// State of the generator behind `LavaFluid.getSpreadDelay`'s one-in-four roll.
    rolls: u64,
    /// Due ticks held back because their chunk was not block ticking, by chunk. Each entry
    /// keeps its `pending` slot (so it is not scheduled twice) but sits in no wheel or queue.
    parked: HashMap<(i32, i32), Vec<Position>, BuildHasherDefault<FluidFxHasher>>,
}
impl Default for FluidTicks {
    fn default() -> Self {
        Self {
            now: 0,
            seq: 0,
            wheel: std::array::from_fn(|_| Vec::new()),
            wheel_mask: 0,
            queue: BinaryHeap::new(),
            pending: FastPosMap::default(),
            scratch: Vec::new(),
            rolls: 0,
            parked: HashMap::default(),
        }
    }
}
impl FluidTicks {
    /// `RandomSource.nextInt(4)`: a splitmix64 step, since only the odds matter here.
    fn roll_four(&mut self) -> u64 {
        self.rolls = self.rolls.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rolls;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) % 4
    }

    /// Whether a tick is already queued for `pos`.
    pub fn contains(&self, pos: Position) -> bool {
        self.pending.contains_key(&pos)
    }
    pub fn schedule(&mut self, pos: Position, delay: u64) {
        let due = self.now.saturating_add(delay);
        let seq = self.seq;
        match self.pending.entry(pos) {
            std::collections::hash_map::Entry::Occupied(_) => return,
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert((due, seq));
            }
        }
        self.seq += 1;
        if delay < 64 {
            let slot = (due & 63) as usize;
            self.wheel[slot].push((due, seq, pos));
            self.wheel_mask |= 1u64 << slot;
        } else {
            self.queue.push(Reverse((due, seq, pos)));
        }
    }
    /// Transfer selected positions while preserving remaining delay and order.
    /// Existing destination entries retain their original due time.
    pub fn transfer_to(&mut self, destination: &mut Self, select: impl Fn(Position) -> bool) {
        let mut entries: Vec<_> = self
            .pending
            .iter()
            .filter(|(pos, _)| select(**pos))
            .map(|(&pos, &(due, seq))| (due, seq, pos))
            .collect();
        entries.sort_unstable();
        if !self.parked.is_empty() {
            for chunk in self.parked.values_mut() {
                chunk.retain(|&pos| !select(pos));
            }
            self.parked.retain(|_, chunk| !chunk.is_empty());
        }
        for (due, _, pos) in entries {
            self.pending.remove(&pos);
            destination.schedule(pos, due.saturating_sub(self.now));
        }
    }
    /// Number of ticks parked because their chunk was not block ticking.
    pub fn parked_len(&self) -> usize {
        self.parked.values().map(Vec::len).sum()
    }
    /// Re-queues the parked ticks of every chunk for which `ticking` now holds. Cost is one
    /// call per parked chunk, not per tick.
    pub fn unpark(&mut self, ticking: impl Fn(i32, i32) -> bool) {
        if self.parked.is_empty() {
            return;
        }
        let ready: Vec<(i32, i32)> = self
            .parked
            .keys()
            .copied()
            .filter(|&(cx, cz)| ticking(cx, cz))
            .collect();
        for chunk in ready {
            let mut positions = self.parked.remove(&chunk).unwrap_or_default();
            positions.sort_unstable();
            for pos in positions {
                if self.pending.remove(&pos).is_some() {
                    self.schedule(pos, 1);
                }
            }
        }
    }
    /// Advance this region's clock by one game tick.
    pub fn advance(&mut self, world: &mut impl FluidWorld) {
        self.run_until(world, self.now.saturating_add(1));
    }
    /// Processes due work in due-time then insertion order; later work remains queued.
    pub fn run_until(&mut self, world: &mut impl FluidWorld, tick: u64) {
        assert!(tick >= self.now, "cannot rewind fluid ticks");
        // Drain timing wheel slots & overflow heap in exact due-tick then insertion order.
        let mut cursor = self.now;
        while cursor <= tick {
            // Fast-skip empty ticks when wheel is empty and heap head is further ahead.
            if self.wheel_mask == 0 {
                if let Some(&Reverse((next_due, _, _))) = self.queue.peek() {
                    if next_due > tick {
                        break;
                    }
                    cursor = cursor.max(next_due);
                } else {
                    break;
                }
            }
            let slot = (cursor & 63) as usize;
            if self.wheel_mask & (1u64 << slot) != 0 {
                let mut entries = std::mem::take(&mut self.wheel[slot]);
                let mut remaining = std::mem::take(&mut self.scratch);
                remaining.clear();
                for (due, seq, pos) in entries.drain(..) {
                    if due <= cursor {
                        if self.pending.get(&pos) == Some(&(due, seq)) {
                            self.pending.remove(&pos);
                            self.now = due;
                            self.tick(world, pos);
                        }
                    } else {
                        remaining.push((due, seq, pos));
                    }
                }
                if remaining.is_empty() {
                    self.wheel_mask &= !(1u64 << slot);
                }
                self.wheel[slot] = remaining;
                self.scratch = entries;
            }
            while let Some(&Reverse((due, seq, pos))) = self.queue.peek() {
                if due > cursor {
                    break;
                }
                self.queue.pop();
                if self.pending.get(&pos) != Some(&(due, seq)) {
                    continue;
                }
                self.pending.remove(&pos);
                self.now = due;
                self.tick(world, pos);
            }
            cursor = match cursor.checked_add(1) {
                Some(next) => next,
                None => break,
            };
        }
        self.now = tick;
    }
    /// Notify the scheduler after a block placement, removal or neighbor change.
    pub fn on_block_change(&mut self, world: &mut impl FluidWorld, pos: Position) {
        let kind = fluid_state(block(world, pos)).kind;
        self.changed(world, pos, kind);
    }
    fn changed(&mut self, world: &mut impl FluidWorld, pos: Position, kind: FluidKind) {
        // Waterlogged blocks also schedule fluid ticks (SimpleWaterloggedBlock.placeLiquid).
        // Their source water spreads while the containing block remains intact.
        let delay = u64::from(tick_delay(kind, world.ultrawarm()));
        if delay > 0 && world.owns(pos.0, pos.2) {
            self.schedule(pos, delay);
        }
        for d in NEIGHBORS {
            if let Some(n) = offset(pos, d) {
                let state = block(world, n);
                if world.owns(n.0, n.2) && fluid_state(state).kind != FluidKind::Empty {
                    let f = fluid_state(state);
                    self.schedule(n, u64::from(tick_delay(f.kind, world.ultrawarm())));
                }
            }
        }
        for n in std::iter::once(Some(pos))
            .chain(NEIGHBORS.into_iter().map(|d| offset(pos, d)))
            .flatten()
        {
            let f = fluid_state(block(world, n));
            if f.kind == FluidKind::Lava {
                self.lava_reaction(world, n, f);
            }
        }
    }
    /// Whether `LavaFluid.getSpreadDelay` stretches the delay: both states hold lava, neither is
    /// falling, the new level is higher, and the one-in-four roll misses.
    fn lava_grew(
        &mut self,
        world: &impl FluidWorld,
        pos: Position,
        old: FluidState,
        new: FluidState,
    ) -> bool {
        let both_lava = old.kind == FluidKind::Lava && new.kind == FluidKind::Lava;
        if !both_lava || old.falling || new.falling {
            return false;
        }
        // `FluidState.getHeight`: a full block when the same fluid is above, else amount / 9.
        let above = offset(pos, (0, 1, 0)).map(|up| fluid_state(block(world, up)).kind);
        let height = |state: FluidState| {
            if above == Some(state.kind) {
                1.0
            } else {
                f32::from(state.amount) / 9.0
            }
        };
        height(new) > height(old) && self.roll_four() != 0
    }
    fn put(&mut self, world: &mut impl FluidWorld, pos: Position, state: FluidState) {
        let old = block(world, pos);
        // `SimpleWaterloggedBlock.placeLiquid` accepts source water only.
        let new = if state.kind == FluidKind::Water && fluid_state(old).kind == FluidKind::Empty {
            if let Some(wet) = crate::waterlogged_variant(old, true) {
                if !state.source {
                    return;
                }
                wet
            } else {
                block_for(state)
            }
        } else {
            block_for(state)
        };
        if old != new {
            world.set_block(pos.0, pos.1, pos.2, new);
            self.changed(world, pos, state.kind);
        }
    }
    fn tick(&mut self, world: &mut impl FluidWorld, pos: Position) {
        // Entries transferred by a region split are selected by section; an entry left behind
        // for a chunk this region no longer owns must not simulate it.
        if !world.owns(pos.0, pos.2) {
            return;
        }
        // Vanilla only ticks fluids in block-ticking chunks: the tick waits for a player.
        if !world.ticking(pos.0, pos.2) {
            let seq = self.seq;
            self.seq += 1;
            self.pending.insert(pos, (self.now, seq));
            self.parked
                .entry((pos.0.div_euclid(16), pos.2.div_euclid(16)))
                .or_default()
                .push(pos);
            return;
        }
        let state = block(world, pos);
        let mut current = fluid_state(state);
        if current.kind == FluidKind::Empty {
            return;
        }
        // `LiquidBlock.java#shouldSpreadLiquid` reacts on the lava block.
        if current.kind == FluidKind::Lava && self.lava_reaction(world, pos, current) {
            return;
        }
        // An interior source surrounded by standalone source water cannot flow: water does
        // not move upward and every horizontal neighbour is already full. This is the common
        // state of a loaded ocean, where running the full neighbour/slope search per tick is
        // pure overhead.
        if current.source
            && current.kind == FluidKind::Water
            && offset(pos, (0, -1, 0)).is_some_and(|below| is_source_water(block(world, below)))
            && SIDES
                .iter()
                .all(|&d| offset(pos, d).is_some_and(|n| is_source_water(block(world, n))))
        {
            return;
        }
        if !current.source {
            let next = get_new_liquid_with_rules(
                world,
                pos.0,
                pos.1,
                pos.2,
                current.kind,
                world.water_conversion(),
                world.lava_conversion(),
            );
            if next != current {
                let grew = self.lava_grew(world, pos, current, next);
                self.put(world, pos, next);
                if grew {
                    // `LavaFluid.getSpreadDelay`: a rising lava level reacts four times slower
                    // three times out of four.
                    self.pending.remove(&pos);
                    let slow = u64::from(tick_delay(FluidKind::Lava, world.ultrawarm())) * 4;
                    self.schedule(pos, slow);
                }
                current = next;
            }
        }
        if current.kind == FluidKind::Empty {
            return;
        }
        let Some(down) = offset(pos, (0, -1, 0)) else {
            return;
        };
        // `LavaFluid.java#spreadTo` creates stone when flowing downward into
        // a standalone water block (waterlogged containers are not replaced).
        if current.kind == FluidKind::Lava
            && fluid_state(block(world, down)).kind == FluidKind::Water
            && can_pass_at(world, pos, down, Direction::Down)
        {
            let target = block(world, down);
            let standalone = u16::try_from(target)
                .ok()
                .and_then(ferrite_data::blocks::state)
                .is_some_and(|(name, _)| name == "minecraft:water" || name == "water");
            if standalone {
                static STONE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
                let stone = *STONE.get_or_init(|| {
                    u32::from(ferrite_data::blocks::default_state("stone").unwrap())
                });
                world.set_block(down.0, down.1, down.2, stone);
                self.changed(world, down, FluidKind::Empty);
            }
            return;
        }
        let mut spread_down = false;
        // `FlowingFluid.spread`: the liquid the cell below would become decides whether the
        // block there can take it (a waterlogged block only takes the source type).
        let below_next = get_new_liquid_with_rules(
            world,
            down.0,
            down.1,
            down.2,
            current.kind,
            world.water_conversion(),
            world.lava_conversion(),
        );
        if below_next.kind != FluidKind::Empty
            && self.can_enter(world, pos, down, current.kind, below_next.source)
        {
            self.put(world, down, below_next);
            spread_down = true;
        }
        if spread_down {
            let sources = SIDES
                .iter()
                .filter_map(|&d| offset(pos, d))
                .filter(|&n| {
                    let f = fluid_state(block(world, n));
                    f.kind == current.kind && f.source
                })
                .count();
            if sources < 3 {
                return;
            }
        } else if !current.source && self.hole(world, pos, current.kind) {
            return;
        }
        let drop = if current.kind == FluidKind::Lava && !world.ultrawarm() {
            2
        } else {
            1
        };
        if !current.falling && current.amount <= drop {
            return;
        }
        let limit = if current.kind == FluidKind::Water || world.ultrawarm() {
            4
        } else {
            2
        };
        let mut choices = [(0i32, 0i32, 0i32); 4];
        let mut spreads = [FluidState {
            kind: FluidKind::Empty,
            amount: 0,
            falling: false,
            source: false,
        }; 4];
        let mut choice_len = 0usize;
        let mut best = u32::MAX;
        for d in SIDES {
            let Some(n) = offset(pos, d) else { continue };
            let next = get_new_liquid_with_rules(
                world,
                n.0,
                n.1,
                n.2,
                current.kind,
                world.water_conversion(),
                world.lava_conversion(),
            );
            // `FlowingFluid.getSpread`: a neighbor that cannot take the liquid it would
            // become is not a candidate at all, so it cannot set the best slope either.
            if !self.can_explore(world, pos, n, current.kind, next.source) {
                continue;
            }
            let score = if self.hole(world, n, current.kind) {
                0
            } else if best == 0 {
                // A depth-0 hole already won; any slope search returns >= 1 and cannot tie or beat 0.
                continue;
            } else {
                // Any slope distance > `best` cannot tie or beat `best`, so cap DFS at `limit.min(best)`.
                self.slope(world, n, pos, current.kind, 1, limit.min(best))
            };
            if score < best {
                choice_len = 0;
                best = score;
            }
            if score == best
                && next.kind != FluidKind::Empty
                && self.can_enter(world, pos, n, current.kind, next.source)
            {
                choices[choice_len] = n;
                spreads[choice_len] = next;
                choice_len += 1;
            }
        }
        for i in 0..choice_len {
            self.put(world, choices[i], spreads[i]);
        }
    }
    fn lava_reaction(
        &mut self,
        w: &mut impl FluidWorld,
        pos: Position,
        current: FluidState,
    ) -> bool {
        static LAVA_BLOCKS: std::sync::OnceLock<(u32, u32, u32, u32, u32)> =
            std::sync::OnceLock::new();
        let &(soul_soil, blue_ice, obsidian, cobblestone, basalt) = LAVA_BLOCKS.get_or_init(|| {
            (
                u32::from(ferrite_data::blocks::default_state("soul_soil").unwrap()),
                u32::from(ferrite_data::blocks::default_state("blue_ice").unwrap()),
                u32::from(ferrite_data::blocks::default_state("obsidian").unwrap()),
                u32::from(ferrite_data::blocks::default_state("cobblestone").unwrap()),
                u32::from(ferrite_data::blocks::default_state("basalt").unwrap()),
            )
        });
        let soul = offset(pos, (0, -1, 0)).is_some_and(|p| block(w, p) == soul_soil);
        for d in [(0, 1, 0), (0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0)] {
            let Some(n) = offset(pos, d) else { continue };
            let neighbor = block(w, n);
            let result = if fluid_state(neighbor).kind == FluidKind::Water {
                Some(if current.source {
                    obsidian
                } else {
                    cobblestone
                })
            } else if soul && neighbor == blue_ice {
                Some(basalt)
            } else {
                None
            };
            if let Some(result) = result {
                w.set_block(pos.0, pos.1, pos.2, result);
                self.changed(w, pos, FluidKind::Empty);
                return true;
            }
        }
        false
    }
    /// Whether the cell `to` takes the liquid `from` pushes into it; `source` is whether that
    /// liquid is the source type.
    fn can_enter(
        &self,
        w: &impl FluidWorld,
        from: Position,
        to: Position,
        kind: FluidKind,
        source: bool,
    ) -> bool {
        let target = block(w, to);
        fluid_state(target).kind == FluidKind::Empty
            && can_hold_fluid_as(target, kind, source)
            && can_pass_at(w, from, to, direction(from, to))
    }
    /// `FlowingFluid.canMaybePassThrough` plus `canHoldSpecificFluid`.
    fn can_explore(
        &self,
        w: &impl FluidWorld,
        from: Position,
        to: Position,
        kind: FluidKind,
        source: bool,
    ) -> bool {
        let target = block(w, to);
        let fluid = fluid_state(target);
        (fluid.kind == FluidKind::Empty || (fluid.kind == kind && !fluid.source))
            && can_hold_fluid_as(target, kind, source)
            && can_pass_at(w, from, to, direction(from, to))
    }
    fn hole(&self, w: &impl FluidWorld, pos: Position, kind: FluidKind) -> bool {
        let Some(below) = offset(pos, (0, -1, 0)) else {
            return false;
        };
        let target = block(w, below);
        can_pass_at(w, pos, below, Direction::Down)
            && (fluid_state(target).kind == kind || can_hold_fluid_as(target, kind, false))
    }
    fn slope(
        &self,
        w: &impl FluidWorld,
        pos: Position,
        prev: Position,
        kind: FluidKind,
        depth: u32,
        limit: u32,
    ) -> u32 {
        let mut best = u32::MAX;
        let mut max_depth = limit;
        for d in SIDES {
            let Some(n) = offset(pos, d) else { continue };
            // The slope search asks `canPassThrough` with the flowing type.
            if n == prev || !self.can_explore(w, pos, n, kind, false) {
                continue;
            }
            if self.hole(w, n, kind) {
                return depth;
            }
            if depth < max_depth {
                let candidate = self.slope(w, n, pos, kind, depth + 1, max_depth);
                if candidate < best {
                    best = candidate;
                    max_depth = max_depth.min(best.saturating_sub(1));
                }
            }
        }
        best
    }
}

#[cfg(test)]
mod lava_delay_tests {
    use super::*;

    #[test]
    fn the_one_in_four_roll_covers_all_four_outcomes() {
        let mut ticks = FluidTicks::default();
        let mut seen = [0u32; 4];
        for _ in 0..4000 {
            seen[ticks.roll_four() as usize] += 1;
        }
        assert!(seen.iter().all(|&n| n > 800), "{seen:?}");
    }
}
