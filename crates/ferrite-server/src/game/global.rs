use super::fx::FxMap;
use super::{Dimension, WorldId, chat::PlayerChatState};
use ferrite_net::game::{Outbound, OutboundSender, packet, shared_packet};
use ferrite_profiler::Timings;
use ferrite_protocol::{
    Encode, FrameEncoder, Packet, VarInt,
    packets::{login::Property, play::*},
    types::PlainText,
};
use parking_lot::{Condvar, Mutex};
use std::sync::Arc;
use std::thread::JoinHandle;
use uuid::Uuid;
/// What an observer was last told about a target: just the pose, so tracking does not copy a
/// whole player (name, skin properties, channel handle) per observed pair per tick.
#[derive(Clone, Copy, PartialEq)]
struct Pose {
    pos: [f64; 3],
    yaw: f32,
    pitch: f32,
}

/// Dense bitset of target player slots currently visible to one observer.
///
/// 128 bytes for 1,024 players (vs 64 KiB for per-pair pose entries — 500x smaller, fitting in
/// L2 cache even at 1,000+ bots). Because [`GlobalRegion::tick`] delivers every movement delta
/// to every in-range observer and [`GlobalRegion::leave`] clears departed slots, an observer's
/// last-seen pose for any visible target is always `last_poses[target_slot]`.
#[derive(Default)]
struct SeenSet {
    words: Vec<u64>,
    count: usize,
}

impl SeenSet {
    #[inline]
    fn len(&self) -> usize {
        self.count
    }

    #[inline]
    fn clear(&mut self) {
        self.words.fill(0);
        self.count = 0;
    }

    #[inline]
    fn contains(&self, slot: usize) -> bool {
        self.words
            .get(slot >> 6)
            .is_some_and(|&w| (w >> (slot & 63)) & 1 != 0)
    }

    #[inline]
    fn insert(&mut self, slot: usize) -> bool {
        let word = slot >> 6;
        if word >= self.words.len() {
            self.words.resize(word + 1, 0);
        }
        let mask = 1u64 << (slot & 63);
        if (self.words[word] & mask) != 0 {
            return false;
        }
        self.words[word] |= mask;
        self.count += 1;
        true
    }

    #[inline]
    fn remove(&mut self, slot: usize) -> bool {
        let word = slot >> 6;
        let Some(w) = self.words.get_mut(word) else {
            return false;
        };
        let mask = 1u64 << (slot & 63);
        if (*w & mask) != 0 {
            *w &= !mask;
            self.count -= 1;
            true
        } else {
            false
        }
    }
}

/// Minimal per-player snapshot copied for parallel entity tracking ticks.
#[derive(Clone, Copy)]
struct TickPlayer {
    uuid: Uuid,
    slot: u32,
    entity: i32,
    pos: [f64; 3],
    yaw: f32,
    pitch: f32,
    ground: bool,
    dimension: Dimension,
    world_id: WorldId,
}

impl TickPlayer {
    fn from_player(p: &GlobalPlayer, slot: u32) -> Self {
        Self {
            uuid: p.uuid,
            slot,
            entity: p.entity,
            pos: p.pos,
            yaw: p.yaw,
            pitch: p.pitch,
            ground: p.ground,
            dimension: p.dimension,
            world_id: p.world_id,
        }
    }
}

impl From<&TickPlayer> for Pose {
    fn from(p: &TickPlayer) -> Self {
        Self {
            pos: p.pos,
            yaw: p.yaw,
            pitch: p.pitch,
        }
    }
}

impl From<&GlobalPlayer> for Pose {
    fn from(p: &GlobalPlayer) -> Self {
        Self {
            pos: p.pos,
            yaw: p.yaw,
            pitch: p.pitch,
        }
    }
}

/// Pose and world identity of a player at the last tracking pass. Entity tracking only changes
/// when one of these changes: the visible set is a function of the player set and the poses.
#[derive(Clone, Copy, PartialEq)]
struct TrackedPose {
    pose: Pose,
    world_id: WorldId,
    dimension: Dimension,
}

impl From<&GlobalPlayer> for TrackedPose {
    fn from(p: &GlobalPlayer) -> Self {
        Self {
            pose: Pose::from(p),
            world_id: p.world_id,
            dimension: p.dimension,
        }
    }
}

impl From<&TickPlayer> for TrackedPose {
    fn from(p: &TickPlayer) -> Self {
        Self {
            pose: Pose::from(p),
            world_id: p.world_id,
            dimension: p.dimension,
        }
    }
}

#[derive(Clone)]
pub struct GlobalPlayer {
    pub uuid: Uuid,
    pub entity: i32,
    pub name: String,
    /// Optional chat display name set by plugins (`Player#displayName`), falling back to `name`.
    pub display_name: Option<String>,
    pub properties: Vec<Property>,
    pub game_mode: i32,
    pub outbound: OutboundSender,
    pub pos: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub ground: bool,
    /// The dimension the player is in; entity tracking never crosses dimensions.
    pub dimension: Dimension,
    /// Stable world identity; two worlds can share the same dimension type.
    pub world_id: WorldId,
    /// Client `chat_mode`: 0 shown, 1 commands only, 2 hidden.
    pub chat_visibility: u8,
    /// Registry id of `minecraft:chat` used to decorate broadcast messages.
    pub chat_type: i32,
    pub chat: PlayerChatState,
    /// Dense tracking slot, assigned by [`GlobalRegion::join`]. `u32::MAX` until then.
    slot: u32,
}
impl GlobalPlayer {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        uuid: Uuid,
        entity: i32,
        name: String,
        properties: Vec<Property>,
        outbound: OutboundSender,
        secure_chat: bool,
        chat_type: i32,
        chat_visibility: u8,
    ) -> Self {
        Self {
            uuid,
            entity,
            name,
            display_name: None,
            properties,
            game_mode: 0,
            outbound,
            pos: [0.5, 65.0, 0.5],
            yaw: 0.0,
            pitch: 0.0,
            ground: true,
            dimension: Dimension::Overworld,
            world_id: WorldId::Vanilla(Dimension::Overworld),
            chat_visibility,
            chat_type,
            chat: PlayerChatState::new(secure_chat),
            slot: u32::MAX,
        }
    }
    fn info(&self) -> PlayerInfo {
        PlayerInfo {
            uuid: self.uuid,
            name: self.name.clone(),
            properties: self.properties.clone(),
            chat_session: self.chat.session_data().cloned(),
            game_mode: VarInt(self.game_mode),
        }
    }
}
fn tell(player: &GlobalPlayer, text: &str) {
    send(
        player,
        &SystemChat {
            content: PlainText(text.into()),
            overlay: false,
        },
    );
}
fn kick(player: &GlobalPlayer, reason: &str) {
    let _ = player.outbound.send(Outbound::Disconnect(reason.into()));
}
/// Vanilla `StringUtil.isAllowedChatCharacter`: control characters and `§` are illegal.
fn is_illegal_chat(message: &str) -> bool {
    message
        .chars()
        .any(|c| c == '\u{a7}' || (c as u32) < 0x20 || c as u32 == 0x7f)
}
fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}
#[derive(Default)]
struct TickInput {
    players: Vec<TickPlayer>,
    /// Outbound queues indexed by stable player `slot`. Kept out of [`TickPlayer`] so
    /// [`TickPlayer`] is `Copy` and `Vec::clone` / slot churn avoids cloning `OutboundSender`.
    senders: Vec<Option<OutboundSender>>,
    grid: FxMap<(WorldId, i32, i32), Vec<usize>>,
    grid_pool: Vec<Vec<usize>>,
    /// Maps stable player `slot` -> index into `players` (`u32::MAX` if not present).
    slot_to_ti: Vec<u32>,
    /// Observers whose pose or world changed since the previous pass; only they need a full
    /// candidate scan. Other observers only inspect moved targets in their cell neighbourhood.
    observer_dirty: Vec<bool>,
    /// Whether any target moved this tick. A static observer with no movement anywhere has
    /// nothing to add, remove, or re-send and can skip its tracking pass entirely.
    moved_any: bool,
    /// Viewer/target pairs hidden via Bukkit `hidePlayer`.
    hidden: std::collections::HashSet<(Uuid, Uuid)>,
    /// The player count changed, so the old visible maps cannot be updated incrementally.
    full_scan: bool,
    /// Single contiguous pre-framed wire buffer for all moved targets this tick (when
    /// `shared_encoder` is configured). Eliminates ~2,400 `Arc`/heap allocations per tick at
    /// 400 bots and keeps all movement bytes hot in L1 cache (~7 KiB total).
    framed_moves_buf: Vec<u8>,
    /// `(start, len)` byte slice into `framed_moves_buf` per target index `ti` (`len == 0` if
    /// the target did not move this tick).
    framed_moves: Vec<(u32, u32)>,
    /// Scratch buffer reused while encoding each packet into `framed_moves_buf`.
    encode_scratch: Vec<u8>,
    /// Fallback pre-encoded movement packets when `shared_encoder` is `None` (unit tests).
    shared_moves: Vec<Vec<Outbound>>,
    /// All moved targets' wire frames concatenated in target order. When every player is within
    /// tracking range of every other player, a static observer can receive this run as one
    /// message instead of walking every target and copying each frame into its own buffer.
    all_moves: Vec<u8>,
    all_moves_arc: Option<Arc<[u8]>>,
    /// Every pair of players is in the same world and within the 48-block tracking radius.
    all_pairs_in_range: bool,
}

#[derive(Default)]
struct WorkerScratch {
    /// Cached `AddEntity` spawn packets indexed by `ti` (cleared each chunk).
    spawns: Vec<Option<Outbound>>,
    /// Reused per-observer buffer for entities that left tracking range this tick.
    removed_ids: Vec<VarInt>,
    /// Cached 3x3 spatial-cell neighbor list for the last observer cell, avoiding 9 `FxHashMap`
    /// lookups per observer when many players cluster in the same cell.
    last_cell: Option<(WorldId, i32, i32)>,
    cell_near: Vec<usize>,
    /// Per-observer generation stamp marking targets confirmed in-range during an
    /// `observer_dirty` pass so departed slots are pruned in O(words) via `tzcnt`.
    in_range_stamp: Vec<u32>,
    in_range_epoch: u32,
    /// Reused frame buffer for this worker's observer. A fresh `Vec` per observer per tick
    /// meant thousands of reallocations during a 1,000-bot walk.
    framed_buf: Vec<u8>,
}

struct TrackingJob {
    seq: u64,
    input: Arc<TickInput>,
    shared_encoder: Option<Arc<FrameEncoder>>,
    pending_chunks: Vec<(usize, Vec<SeenSet>)>,
    done_chunks: Vec<(usize, Vec<SeenSet>)>,
    /// Pre-allocated chunk buffers recycled across ticks to avoid per-tick `split_off` allocs.
    recycled_chunks: Vec<Vec<SeenSet>>,
    active_workers: usize,
    stopping: bool,
}

struct TrackingWorkers {
    state: Arc<(Mutex<TrackingJob>, Condvar, Condvar)>,
    handles: Vec<JoinHandle<()>>,
}

impl TrackingWorkers {
    fn new(threads: usize) -> Self {
        let state = Arc::new((
            Mutex::new(TrackingJob {
                seq: 0,
                input: Arc::new(TickInput::default()),
                shared_encoder: None,
                pending_chunks: Vec::new(),
                done_chunks: Vec::new(),
                recycled_chunks: Vec::with_capacity(threads),
                active_workers: 0,
                stopping: false,
            }),
            Condvar::new(),
            Condvar::new(),
        ));
        let mut handles = Vec::with_capacity(threads);
        for index in 0..threads {
            let s = Arc::clone(&state);
            let worker = std::thread::Builder::new()
                .name(format!("ferrite-tracking-{index}"))
                .spawn(move || {
                    let (lock, work_cv, done_cv) = &*s;
                    let mut scratch = WorkerScratch::default();
                    loop {
                        let (first, mut chunk, input, shared_encoder) = {
                            let mut job = lock.lock();
                            loop {
                                if let Some((first, chunk)) = job.pending_chunks.pop() {
                                    job.active_workers += 1;
                                    break (
                                        first,
                                        chunk,
                                        Arc::clone(&job.input),
                                        job.shared_encoder.clone(),
                                    );
                                }
                                if job.stopping {
                                    return;
                                }
                                work_cv.wait(&mut job);
                            }
                        };
                        run_tracking_chunk(
                            &input,
                            shared_encoder.as_deref(),
                            first,
                            &mut chunk,
                            &mut scratch,
                        );
                        drop(input);
                        drop(shared_encoder);
                        let mut job = lock.lock();
                        job.done_chunks.push((first, chunk));
                        job.active_workers -= 1;
                        if job.pending_chunks.is_empty() && job.active_workers == 0 {
                            done_cv.notify_one();
                        }
                    }
                })
                .expect("spawning a tracking worker");
            handles.push(worker);
        }
        Self { state, handles }
    }
}

impl Drop for TrackingWorkers {
    fn drop(&mut self) {
        {
            let (lock, work_cv, _) = &*self.state;
            let mut job = lock.lock();
            job.stopping = true;
            work_cv.notify_all();
        }
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}

fn cell_of(p: &TickPlayer) -> (WorldId, i32, i32) {
    const CELL: f64 = 48.0;
    (
        p.world_id,
        (p.pos[0] / CELL).floor() as i32,
        (p.pos[2] / CELL).floor() as i32,
    )
}

#[inline]
fn flush_framed_run(
    input: &TickInput,
    run_start: &mut usize,
    run_end: &mut usize,
    reserve_hint: usize,
    framed_buf: &mut Vec<u8>,
) {
    if *run_end > *run_start {
        if framed_buf.is_empty() && reserve_hint > 0 {
            framed_buf.reserve(reserve_hint.max(*run_end - *run_start));
        }
        framed_buf.extend_from_slice(&input.framed_moves_buf[*run_start..*run_end]);
        *run_start = 0;
        *run_end = 0;
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn emit_move(
    input: &TickInput,
    has_framed: bool,
    ti: usize,
    reserve_hint: usize,
    run_start: &mut usize,
    run_end: &mut usize,
    framed_buf: &mut Vec<u8>,
    observer_outbound: &OutboundSender,
) {
    if has_framed {
        let (start, len) = input.framed_moves[ti];
        if len != 0 {
            let s = start as usize;
            let e = s + len as usize;
            // Coalesce adjacent byte spans in `framed_moves_buf` so dense clusters collapse
            // ~999 tiny 18-byte `extend_from_slice` calls into 1-2 bulk AVX2/ERMS memcpys.
            if *run_end == s {
                *run_end = e;
            } else {
                flush_framed_run(input, run_start, run_end, reserve_hint, framed_buf);
                *run_start = s;
                *run_end = e;
            }
        }
    } else {
        for packet in &input.shared_moves[ti] {
            match packet {
                Outbound::SharedFrame(frame) => {
                    if framed_buf.is_empty() && reserve_hint > 0 {
                        framed_buf.reserve(reserve_hint);
                    }
                    framed_buf.extend_from_slice(&frame.framed);
                }
                other => {
                    let _ = observer_outbound.send(other.clone());
                }
            }
        }
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn emit_spawn(
    input: &TickInput,
    spawns: &mut [Option<Outbound>],
    shared_encoder: Option<&FrameEncoder>,
    ti: usize,
    target: &TickPlayer,
    reserve_hint: usize,
    run_start: &mut usize,
    run_end: &mut usize,
    framed_buf: &mut Vec<u8>,
    observer_outbound: &OutboundSender,
) {
    flush_framed_run(input, run_start, run_end, reserve_hint, framed_buf);
    let spawn_pkt = spawns[ti].get_or_insert_with(|| {
        encode_for_fanout(
            shared_encoder,
            &AddEntity {
                id: VarInt(target.entity),
                uuid: target.uuid,
                entity_type: VarInt(159),
                x: target.pos[0],
                y: target.pos[1],
                z: target.pos[2],
                velocity: ferrite_protocol::types::LpVec3::ZERO,
                pitch: angle(target.pitch),
                yaw: angle(target.yaw),
                head_yaw: angle(target.yaw),
                data: VarInt(0),
            },
        )
    });
    match spawn_pkt {
        Outbound::SharedFrame(frame) => {
            if framed_buf.is_empty() && reserve_hint > 0 {
                framed_buf.reserve(reserve_hint);
            }
            framed_buf.extend_from_slice(&frame.framed);
        }
        other => {
            let _ = observer_outbound.send(other.clone());
        }
    }
}

fn run_tracking_chunk(
    input: &TickInput,
    shared_encoder: Option<&FrameEncoder>,
    first: usize,
    chunk: &mut [SeenSet],
    scratch: &mut WorkerScratch,
) {
    let n_players = input.players.len();
    scratch.spawns.clear();
    scratch.spawns.resize(n_players, None);
    scratch.last_cell = None;
    scratch.cell_near.clear();
    let has_hidden = !input.hidden.is_empty();
    let has_framed = !input.framed_moves.is_empty();
    let full_scan = input.full_scan;
    for (offset, seen) in chunk.iter_mut().enumerate() {
        let observer_index = first + offset;
        let observer = &input.players[observer_index];
        let observer_dirty = full_scan || input.observer_dirty[observer_index];
        if !observer_dirty && !input.moved_any {
            continue;
        }
        scratch.removed_ids.clear();
        let observer_outbound = input.senders[observer.slot as usize]
            .as_ref()
            .expect("active observer slot has outbound sender");
        // Dense-cluster fast path: when every pair is already within tracking range and this
        // observer knows every other player, no target can enter or leave. A static observer
        // can consume the shared movement run as-is instead of walking all targets and copying
        // each frame into its own buffer. At 800 bots this turns ~640 observers x 800 targets
        // into 640 channel sends.
        if !observer_dirty
            && input.all_pairs_in_range
            && input.hidden.is_empty()
            && has_framed
            && seen.count + 1 == n_players
        {
            if let Some(shared) = &input.all_moves_arc {
                let _ = observer_outbound.send(Outbound::SharedFramedBytes(Arc::clone(shared)));
            }
            continue;
        }
        let mut framed_buf = std::mem::take(&mut scratch.framed_buf);
        framed_buf.clear();
        let mut run_start = 0usize;
        let mut run_end = 0usize;
        let obs_uuid = observer.uuid;
        let obs_world = observer.world_id;
        let obs_x = observer.pos[0];
        let obs_y = observer.pos[1];
        let obs_z = observer.pos[2];

        if !observer_dirty {
            // Static observer: only moved targets in the 3x3 cell neighbourhood can enter,
            // leave, or move. Scanning every moving player made each observer check all
            // movers, which is O(players) and reached ~1M distance tests per tick at 1,000
            // bots. The cell neighbourhood is normally ~100 entries.
            let cell_key = cell_of(observer);
            if scratch.last_cell != Some(cell_key) {
                scratch.last_cell = Some(cell_key);
                scratch.cell_near.clear();
                let (world_id, cx, cz) = cell_key;
                for dx in -1..=1 {
                    for dz in -1..=1 {
                        if let Some(near) = input.grid.get(&(world_id, cx + dx, cz + dz)) {
                            scratch.cell_near.extend_from_slice(near);
                        }
                    }
                }
            }
            let reserve_hint = if shared_encoder.is_some() && seen.len() >= 8 {
                seen.len().min(scratch.cell_near.len()) * 18
            } else {
                0
            };
            let epoch = scratch.in_range_epoch.wrapping_add(1);
            if epoch == 0 {
                scratch.in_range_stamp.fill(0);
            }
            scratch.in_range_epoch = if epoch == 0 { 1 } else { epoch };
            let epoch = scratch.in_range_epoch;
            if scratch.in_range_stamp.len() < n_players {
                scratch.in_range_stamp.resize(n_players, 0);
            }
            let stamps = &mut scratch.in_range_stamp;
            for &ti in &scratch.cell_near {
                if observer_index == ti || !input.observer_dirty[ti] {
                    continue;
                }
                stamps[ti] = epoch;
                let target = &input.players[ti];
                let hidden = has_hidden && input.hidden.contains(&(obs_uuid, target.uuid));
                let inside = !hidden && obs_world == target.world_id && {
                    let dx = obs_x - target.pos[0];
                    let dy = obs_y - target.pos[1];
                    let dz = obs_z - target.pos[2];
                    dx * dx + dy * dy + dz * dz <= 48.0 * 48.0
                };
                let target_slot = target.slot as usize;
                if seen.contains(target_slot) {
                    if !inside {
                        seen.remove(target_slot);
                        scratch.removed_ids.push(VarInt(target.entity));
                    } else {
                        emit_move(
                            input,
                            has_framed,
                            ti,
                            reserve_hint,
                            &mut run_start,
                            &mut run_end,
                            &mut framed_buf,
                            observer_outbound,
                        );
                    }
                } else if inside {
                    emit_spawn(
                        input,
                        &mut scratch.spawns,
                        shared_encoder,
                        ti,
                        target,
                        reserve_hint,
                        &mut run_start,
                        &mut run_end,
                        &mut framed_buf,
                        observer_outbound,
                    );
                    seen.insert(target_slot);
                }
            }
            // A moved target that left the 3x3 neighbourhood is still in `seen` but absent
            // from `cell_near`; remove it (or send its move if it is still in range).
            for (w_idx, word) in seen.words.iter_mut().enumerate() {
                let mut bits = *word;
                while bits != 0 {
                    let tz = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let slot = (w_idx << 6) | tz;
                    let ti = input.slot_to_ti.get(slot).copied().unwrap_or(u32::MAX);
                    if ti == u32::MAX || stamps[ti as usize] == epoch {
                        continue;
                    }
                    let ti = ti as usize;
                    if !input.observer_dirty[ti] {
                        continue;
                    }
                    stamps[ti] = epoch;
                    let target = &input.players[ti];
                    let hidden = has_hidden && input.hidden.contains(&(obs_uuid, target.uuid));
                    let inside = !hidden && obs_world == target.world_id && {
                        let dx = obs_x - target.pos[0];
                        let dy = obs_y - target.pos[1];
                        let dz = obs_z - target.pos[2];
                        dx * dx + dy * dy + dz * dz <= 48.0 * 48.0
                    };
                    if inside {
                        emit_move(
                            input,
                            has_framed,
                            ti,
                            reserve_hint,
                            &mut run_start,
                            &mut run_end,
                            &mut framed_buf,
                            observer_outbound,
                        );
                    } else {
                        *word &= !(1u64 << tz);
                        seen.count -= 1;
                        scratch.removed_ids.push(VarInt(target.entity));
                    }
                }
            }
            flush_framed_run(
                input,
                &mut run_start,
                &mut run_end,
                reserve_hint,
                &mut framed_buf,
            );
        } else {
            let cell_key = cell_of(observer);
            if scratch.last_cell != Some(cell_key) {
                scratch.last_cell = Some(cell_key);
                scratch.cell_near.clear();
                let (world_id, cx, cz) = cell_key;
                for dx in -1..=1 {
                    for dz in -1..=1 {
                        if let Some(near) = input.grid.get(&(world_id, cx + dx, cz + dz)) {
                            scratch.cell_near.extend_from_slice(near);
                        }
                    }
                }
            }
            let prev_seen_len = seen.len();
            let mut kept_seen = 0usize;
            let reserve_hint = if shared_encoder.is_some() && prev_seen_len >= 8 {
                prev_seen_len.min(scratch.cell_near.len()) * 18
            } else {
                0
            };
            let epoch = scratch.in_range_epoch.wrapping_add(1);
            if epoch == 0 {
                scratch.in_range_stamp.fill(0);
            }
            scratch.in_range_epoch = if epoch == 0 { 1 } else { epoch };
            let epoch = scratch.in_range_epoch;
            if scratch.in_range_stamp.len() < n_players {
                scratch.in_range_stamp.resize(n_players, 0);
            }
            let stamps = &mut scratch.in_range_stamp;
            for &ti in &scratch.cell_near {
                if observer_index == ti {
                    continue;
                }
                let target = &input.players[ti];
                let hidden = has_hidden && input.hidden.contains(&(obs_uuid, target.uuid));
                let inside = !hidden && obs_world == target.world_id && {
                    let dx = obs_x - target.pos[0];
                    let dy = obs_y - target.pos[1];
                    let dz = obs_z - target.pos[2];
                    dx * dx + dy * dy + dz * dz <= 48.0 * 48.0
                };
                if !inside {
                    continue;
                }
                stamps[ti] = epoch;
                let target_slot = target.slot as usize;
                if seen.contains(target_slot) {
                    kept_seen += 1;
                    emit_move(
                        input,
                        has_framed,
                        ti,
                        reserve_hint,
                        &mut run_start,
                        &mut run_end,
                        &mut framed_buf,
                        observer_outbound,
                    );
                } else {
                    emit_spawn(
                        input,
                        &mut scratch.spawns,
                        shared_encoder,
                        ti,
                        target,
                        reserve_hint,
                        &mut run_start,
                        &mut run_end,
                        &mut framed_buf,
                        observer_outbound,
                    );
                    seen.insert(target_slot);
                }
            }
            flush_framed_run(
                input,
                &mut run_start,
                &mut run_end,
                reserve_hint,
                &mut framed_buf,
            );
            // If every previously-seen target was confirmed in-range above, zero targets left
            // range and we can skip the entire `seen.words` departure scan.
            if kept_seen < prev_seen_len {
                for (w_idx, word) in seen.words.iter_mut().enumerate() {
                    let mut bits = *word;
                    while bits != 0 {
                        let tz = bits.trailing_zeros() as usize;
                        bits &= bits - 1;
                        let slot = (w_idx << 6) | tz;
                        let ti = input.slot_to_ti.get(slot).copied().unwrap_or(u32::MAX);
                        if ti == u32::MAX || stamps[ti as usize] != epoch {
                            *word &= !(1u64 << tz);
                            seen.count -= 1;
                            if ti != u32::MAX {
                                scratch
                                    .removed_ids
                                    .push(VarInt(input.players[ti as usize].entity));
                            }
                        }
                    }
                }
            }
        }

        if !framed_buf.is_empty() {
            let _ = observer_outbound.send(Outbound::FramedBytes(std::mem::take(&mut framed_buf)));
        }
        scratch.framed_buf = framed_buf;
        if !scratch.removed_ids.is_empty() {
            let mut body = Vec::with_capacity(4 + scratch.removed_ids.len() * 3);
            VarInt(RemoveEntities::ID).encode(&mut body);
            VarInt(scratch.removed_ids.len() as i32).encode(&mut body);
            for id in &scratch.removed_ids {
                id.encode(&mut body);
            }
            let _ = observer_outbound.send(Outbound::Packet(body.into()));
        }
    }
}

pub struct GlobalRegion {
    players: FxMap<Uuid, GlobalPlayer>,
    /// Stable dense slot per connected player UUID (allocated on join, reused on leave).
    player_slots: FxMap<Uuid, u32>,
    free_slots: Vec<u32>,
    next_slot: u32,
    /// Per observer slot, the targets it was told about and the pose it last saw them in.
    visible: Vec<SeenSet>,
    /// Scope tree attached by the game loop; `None` until the first tick.
    pub timings: Option<Arc<Timings>>,
    /// Shared encoder matching server compression config so multi-viewer movement and chat
    /// broadcasts compress wire frames once per message instead of once per recipient.
    shared_encoder: Option<Arc<FrameEncoder>>,
    tick_input: Arc<TickInput>,
    single_scratch: WorkerScratch,
    observed_buf: Vec<SeenSet>,
    workers: Option<TrackingWorkers>,
    /// Poses and world identities seen by the last tracking pass. A tick with no change to any
    /// of them cannot add, remove or move a tracked target, so it can skip the 800x800 scan
    /// entirely while keeping the previous visible sets.
    ///
    /// Indexed by the player's dense slot, so a tick never hashes a UUID to find a pose.
    last_poses: Vec<Option<TrackedPose>>,
    /// Number of `Some` entries in `last_poses`.
    last_pose_count: usize,
    /// Viewer/target pairs hidden via Bukkit `hidePlayer`.
    hidden: std::collections::HashSet<(Uuid, Uuid)>,
    hidden_dirty: bool,
    #[cfg(test)]
    tracking_passes: u64,
}
impl Default for GlobalRegion {
    fn default() -> Self {
        Self {
            players: FxMap::default(),
            player_slots: FxMap::default(),
            free_slots: Vec::new(),
            next_slot: 0,
            visible: Vec::new(),
            timings: None,
            shared_encoder: None,
            tick_input: Arc::new(TickInput::default()),
            single_scratch: WorkerScratch::default(),
            observed_buf: Vec::new(),
            workers: None,
            last_poses: Vec::new(),
            last_pose_count: 0,
            hidden: std::collections::HashSet::new(),
            hidden_dirty: false,
            #[cfg(test)]
            tracking_passes: 0,
        }
    }
}
impl GlobalRegion {
    /// Configures pre-compressed fan-out encoding matching `ServerConfig`.
    pub fn set_shared_compression(
        &mut self,
        threshold: Option<usize>,
        level: u32,
        skip_incompressible: bool,
    ) {
        self.shared_encoder = Some(Arc::new(FrameEncoder::new_compressed(
            threshold,
            level,
            skip_incompressible,
        )));
    }
}
fn encode_for_fanout<P: ferrite_protocol::Packet>(
    encoder: Option<&FrameEncoder>,
    p: &P,
) -> Outbound {
    match encoder {
        Some(enc) => shared_packet(enc, p),
        None => packet(p),
    }
}
fn send<P: ferrite_protocol::Packet>(to: &GlobalPlayer, p: &P) {
    let _ = to.outbound.send(packet(p));
}
fn angle(v: f32) -> u8 {
    (v * 256.0 / 360.0).floor() as i32 as u8
}
/// Appends wire-framed movement packets for `old -> target` directly into `out` without
/// allocating per-packet `Arc<SharedFrame>` wrappers.
fn encode_movement_framed(
    raw: &mut Vec<u8>,
    out: &mut Vec<u8>,
    encoder: &FrameEncoder,
    target: &TickPlayer,
    old: &Pose,
) {
    #[inline]
    fn push_pkt<P: ferrite_protocol::Packet>(
        raw: &mut Vec<u8>,
        out: &mut Vec<u8>,
        encoder: &FrameEncoder,
        p: &P,
    ) {
        raw.clear();
        ferrite_protocol::Encode::encode(&VarInt(P::ID), raw);
        ferrite_protocol::Encode::encode(p, raw);
        encoder.encode(raw, out);
    }

    let delta = [
        (target.pos[0] * 4096.0).floor() as i64 - (old.pos[0] * 4096.0).floor() as i64,
        (target.pos[1] * 4096.0).floor() as i64 - (old.pos[1] * 4096.0).floor() as i64,
        (target.pos[2] * 4096.0).floor() as i64 - (old.pos[2] * 4096.0).floor() as i64,
    ];
    let moved = delta.iter().any(|v| *v != 0);
    let rotated = old.yaw != target.yaw || old.pitch != target.pitch;
    if moved {
        if delta.iter().all(|d| i16::try_from(*d).is_ok()) {
            let (dx, dy, dz) = (delta[0] as i16, delta[1] as i16, delta[2] as i16);
            let properties = VarInt(i32::from(target.ground));
            if rotated {
                push_pkt(
                    raw,
                    out,
                    encoder,
                    &EntityMoveRotation {
                        id: VarInt(target.entity),
                        properties,
                        dx,
                        dy,
                        dz,
                        yaw: angle(target.yaw),
                        pitch: angle(target.pitch),
                    },
                );
            } else {
                push_pkt(
                    raw,
                    out,
                    encoder,
                    &EntityMove {
                        id: VarInt(target.entity),
                        properties,
                        dx,
                        dy,
                        dz,
                    },
                );
            }
        } else {
            push_pkt(
                raw,
                out,
                encoder,
                &EntityTeleport {
                    id: VarInt(target.entity),
                    path_type: VarInt(0),
                    x: target.pos[0],
                    y: target.pos[1],
                    z: target.pos[2],
                    yaw: target.yaw,
                    pitch: target.pitch,
                    on_ground: target.ground,
                },
            );
        }
    } else if rotated {
        push_pkt(
            raw,
            out,
            encoder,
            &EntityRotation {
                id: VarInt(target.entity),
                on_ground: target.ground,
                yaw: angle(target.yaw),
                pitch: angle(target.pitch),
            },
        );
    }
    if rotated {
        push_pkt(
            raw,
            out,
            encoder,
            &EntityHeadRotation {
                id: VarInt(target.entity),
                yaw: angle(target.yaw),
            },
        );
    }
}

/// The packets that move `old` to `target`'s pose: a relative move (with rotation if it turned),
/// a teleport when the step does not fit, a rotation, and the head rotation when it turned.
fn movement_packets(
    out: &mut Vec<Outbound>,
    encoder: Option<&FrameEncoder>,
    target: &TickPlayer,
    old: &Pose,
) {
    out.clear();
    let delta = [
        (target.pos[0] * 4096.0).floor() as i64 - (old.pos[0] * 4096.0).floor() as i64,
        (target.pos[1] * 4096.0).floor() as i64 - (old.pos[1] * 4096.0).floor() as i64,
        (target.pos[2] * 4096.0).floor() as i64 - (old.pos[2] * 4096.0).floor() as i64,
    ];
    let moved = delta.iter().any(|v| *v != 0);
    let rotated = old.yaw != target.yaw || old.pitch != target.pitch;
    if moved {
        if delta.iter().all(|d| i16::try_from(*d).is_ok()) {
            let (dx, dy, dz) = (delta[0] as i16, delta[1] as i16, delta[2] as i16);
            let properties = VarInt(i32::from(target.ground));
            if rotated {
                out.push(encode_for_fanout(
                    encoder,
                    &EntityMoveRotation {
                        id: VarInt(target.entity),
                        properties,
                        dx,
                        dy,
                        dz,
                        yaw: angle(target.yaw),
                        pitch: angle(target.pitch),
                    },
                ));
            } else {
                out.push(encode_for_fanout(
                    encoder,
                    &EntityMove {
                        id: VarInt(target.entity),
                        properties,
                        dx,
                        dy,
                        dz,
                    },
                ));
            }
        } else {
            out.push(encode_for_fanout(
                encoder,
                &EntityTeleport {
                    id: VarInt(target.entity),
                    path_type: VarInt(0),
                    x: target.pos[0],
                    y: target.pos[1],
                    z: target.pos[2],
                    yaw: target.yaw,
                    pitch: target.pitch,
                    on_ground: target.ground,
                },
            ));
        }
    } else if rotated {
        out.push(encode_for_fanout(
            encoder,
            &EntityRotation {
                id: VarInt(target.entity),
                on_ground: target.ground,
                yaw: angle(target.yaw),
                pitch: angle(target.pitch),
            },
        ));
    }
    if rotated {
        out.push(encode_for_fanout(
            encoder,
            &EntityHeadRotation {
                id: VarInt(target.entity),
                yaw: angle(target.yaw),
            },
        ));
    }
}

impl GlobalRegion {
    pub fn join(&mut self, mut p: GlobalPlayer) {
        let joined = encode_for_fanout(self.shared_encoder.as_deref(), &p.info());
        let mut all_entries = Vec::with_capacity(self.players.len() + 1);
        for old in self.players.values() {
            let _ = old.outbound.send(joined.clone());
            all_entries.push(old.info());
        }
        all_entries.push(p.info());
        let _ = p.outbound.send(packet(&PlayerInfoBatch(all_entries)));
        let join_fallback = format!("{} joined the game", p.name);
        let join_msg = PlainText::translatable(
            "multiplayer.player.joined",
            std::slice::from_ref(&p.name),
            Some("yellow"),
            Some(&join_fallback),
        );
        self.broadcast(&join_msg.0);
        let slot = *self.player_slots.entry(p.uuid).or_insert_with(|| {
            if let Some(reused) = self.free_slots.pop() {
                reused
            } else {
                let s = self.next_slot;
                self.next_slot += 1;
                s
            }
        });
        let slot_idx = slot as usize;
        p.slot = slot;
        // A reused slot must not inherit the previous occupant's remembered pose, or a new
        // player standing exactly where the old one did would look unchanged.
        if let Some(last) = self.last_poses.get_mut(slot_idx)
            && last.take().is_some()
        {
            self.last_pose_count -= 1;
        }
        if slot_idx >= self.visible.len() {
            self.visible.resize_with(slot_idx + 1, SeenSet::default);
        } else {
            self.visible[slot_idx].clear();
        }
        if let Some(input) = Arc::get_mut(&mut self.tick_input) {
            if slot_idx >= input.senders.len() {
                input.senders.resize(slot_idx + 1, None);
            }
            input.senders[slot_idx] = Some(p.outbound.clone());
        }
        self.players.insert(p.uuid, p);
    }
    /// Vanilla `ServerLevel.globalLevelEvent`. With `global` on, every player on the server gets
    /// the event: same-dimension players inside 32 blocks hear it at the event, farther ones 32
    /// blocks toward it, and players in other dimensions at their own position. With it off this
    /// is the local `levelEvent` broadcast: same dimension, within 64 blocks.
    pub fn level_event(
        &self,
        dimension: Dimension,
        event: i32,
        at: [i32; 3],
        data: i32,
        global: bool,
    ) {
        let center = [
            f64::from(at[0]) + 0.5,
            f64::from(at[1]) + 0.5,
            f64::from(at[2]) + 0.5,
        ];
        for player in self.players.values() {
            let pos = if !global {
                if player.dimension != dimension {
                    continue;
                }
                // `PlayerList.broadcast` measures from the block position's corner.
                let dx = player.pos[0] - f64::from(at[0]);
                let dy = player.pos[1] - f64::from(at[1]);
                let dz = player.pos[2] - f64::from(at[2]);
                if dx * dx + dy * dy + dz * dz > 64.0 * 64.0 {
                    continue;
                }
                at
            } else if player.dimension != dimension {
                [
                    player.pos[0].floor() as i32,
                    player.pos[1].floor() as i32,
                    player.pos[2].floor() as i32,
                ]
            } else {
                let dx = center[0] - player.pos[0];
                let dy = center[1] - player.pos[1];
                let dz = center[2] - player.pos[2];
                let distance = (dx * dx + dy * dy + dz * dz).sqrt();
                if distance < 32.0 {
                    at
                } else {
                    let scale = 32.0 / distance;
                    [
                        (player.pos[0] + dx * scale).floor() as i32,
                        (player.pos[1] + dy * scale).floor() as i32,
                        (player.pos[2] + dz * scale).floor() as i32,
                    ]
                }
            };
            send(
                player,
                &LevelEvent {
                    event,
                    location: ferrite_protocol::types::BlockPos::new(pos[0], pos[1], pos[2]).pack(),
                    data,
                    // A global packet makes the client play the sound relative to its own
                    // camera at full volume; a local one is the ordinary attenuated event.
                    global,
                },
            );
        }
    }

    /// Update both the dimension rules and the world's independent identity.
    pub fn set_world(&mut self, id: Uuid, dimension: Dimension, world_id: WorldId) {
        if let Some(player) = self.players.get_mut(&id) {
            player.dimension = dimension;
            player.world_id = world_id;
        }
    }
    pub fn update(&mut self, id: Uuid, pos: [f64; 3], yaw: f32, pitch: f32, ground: bool) {
        if let Some(p) = self.players.get_mut(&id) {
            p.pos = pos;
            p.yaw = yaw;
            p.pitch = pitch;
            p.ground = ground;
        }
    }
    pub fn set_mode(&mut self, id: Uuid, mode: i32) {
        if let Some(player) = self.players.get_mut(&id) {
            player.game_mode = mode;
        }
        let update = packet(&PlayerGameMode {
            uuid: id,
            game_mode: VarInt(mode),
        });
        for player in self.players.values() {
            let _ = player.outbound.send(update.clone());
        }
    }
    pub fn broadcast_text(&self, message: &str) {
        self.broadcast(message);
    }
    /// Registers or replaces a player's chat session and tells every client about it, so they
    /// can verify that player's message signatures (`INITIALIZE_CHAT`).
    pub fn chat_session(&mut self, id: Uuid, data: RemoteChatSessionData) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        match player.chat.update_session(id, data.clone()) {
            Ok(true) => {
                let update = encode_for_fanout(
                    self.shared_encoder.as_deref(),
                    &PlayerInfoChatSession {
                        uuid: id,
                        chat_session: Some(data),
                    },
                );
                for other in self.players.values() {
                    let _ = other.outbound.send(update.clone());
                }
            }
            Ok(false) => {}
            Err(error) => kick(player, error.disconnect_reason()),
        }
    }
    /// Applies a client's acknowledgement offset (`chat_ack`).
    pub fn chat_ack(&mut self, id: Uuid, offset: i32) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        if let Err(error) = player.chat.apply_ack(offset) {
            tracing::error!(%id, %error, "invalid chat acknowledgement offset");
            kick(player, "Chat message validation failed");
        }
    }
    /// Applies the last-seen update carried by a signed chat command. The command's own signed
    /// arguments are not verified yet, but the acknowledgement state must stay in sync.
    pub fn apply_chat_update(&mut self, id: Uuid, update: &LastSeenUpdate) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        if let Err(error) = player.chat.unpack_last_seen(update) {
            tracing::error!(%id, %error, "invalid chat last-seen update");
            kick(player, "Chat message validation failed");
        }
    }
    /// Sets (or with `None` resets) the name a player's chat is attributed to.
    pub fn set_display_name(&mut self, id: Uuid, name: Option<String>) {
        if let Some(player) = self.players.get_mut(&id) {
            player.display_name = name;
        }
    }
    /// Validates a `serverbound_chat` message and broadcasts it as `player_chat`.
    pub fn chat(&mut self, id: Uuid, packet: &ServerboundChat) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        // Vanilla `tryHandleChat`: hidden chat is rejected before the signature is even checked.
        if player.chat_visibility == 2 {
            tell(player, "Chat is disabled in your client settings");
            return;
        }
        if is_illegal_chat(&packet.message) {
            kick(player, "Illegal characters in chat");
            return;
        }
        let last_seen = match player.chat.unpack_last_seen(&packet.last_seen) {
            Ok(last_seen) => last_seen,
            Err(error) => {
                tracing::error!(%id, %error, "invalid chat last-seen update");
                kick(player, "Chat message validation failed");
                return;
            }
        };
        let message = match player.chat.decode(packet, last_seen, now_millis()) {
            Ok(message) => message,
            Err(error) => {
                tell(player, error.message());
                return;
            }
        };
        let name = player
            .display_name
            .clone()
            .unwrap_or_else(|| player.name.clone());
        let chat_type = player.chat_type;
        let bound = ChatTypeBound {
            chat_type: VarInt(chat_type),
            name: PlainText(name),
            target_name: None,
        };
        for recipient in self.players.values_mut() {
            // Vanilla `ServerPlayer.acceptsChatMessages`: only clients with chat "Shown" receive
            // player chat, and a skipped client must not advance the acknowledgement index.
            if recipient.chat_visibility != 0 {
                continue;
            }
            let global_index = recipient.chat.next_global_index();
            send(
                recipient,
                &ClientboundPlayerChat {
                    global_index: VarInt(global_index),
                    sender: id,
                    index: VarInt(message.index),
                    signature: message.signature,
                    body: SignedMessageBody {
                        content: message.content.clone(),
                        timestamp: message.timestamp,
                        salt: message.salt,
                        last_seen: message.last_seen.clone(),
                    },
                    unsigned_content: None,
                    filter_mask: VarInt(0),
                    chat_type: bound.clone(),
                },
            );
            if let Some(signature) = message.signature {
                recipient.chat.add_pending(signature);
            }
        }
    }
    fn broadcast(&self, text: &str) {
        // Compress wire frame once and share across all online players.
        let message = encode_for_fanout(
            self.shared_encoder.as_deref(),
            &SystemChat {
                content: PlainText(text.into()),
                overlay: false,
            },
        );
        for p in self.players.values() {
            let _ = p.outbound.send(message.clone());
        }
    }
    pub fn leave(&mut self, id: Uuid) {
        if let Some(p) = self.players.remove(&id) {
            let removed_slot = self.player_slots.remove(&id);
            if let Some(last) = removed_slot.and_then(|s| self.last_poses.get_mut(s as usize))
                && last.take().is_some()
            {
                self.last_pose_count -= 1;
            }
            let info_remove = encode_for_fanout(
                self.shared_encoder.as_deref(),
                &PlayerInfoRemove { uuids: vec![id] },
            );
            let mut entity_remove = None;
            for other in self.players.values() {
                let _ = other.outbound.send(info_remove.clone());
                if let Some(target_slot) = removed_slot
                    && let Some(&other_slot) = self.player_slots.get(&other.uuid)
                    && self
                        .visible
                        .get_mut(other_slot as usize)
                        .is_some_and(|seen| seen.remove(target_slot as usize))
                {
                    let pkt = entity_remove.get_or_insert_with(|| {
                        encode_for_fanout(
                            self.shared_encoder.as_deref(),
                            &RemoveEntities {
                                ids: vec![VarInt(p.entity)],
                            },
                        )
                    });
                    let _ = other.outbound.send(pkt.clone());
                }
            }
            if let Some(slot) = removed_slot {
                if let Some(seen) = self.visible.get_mut(slot as usize) {
                    seen.clear();
                }
                if let Some(input) = Arc::get_mut(&mut self.tick_input)
                    && let Some(entry) = input.senders.get_mut(slot as usize)
                {
                    *entry = None;
                }
                self.free_slots.push(slot);
            }
            self.hidden.retain(|(v, t)| *v != id && *t != id);
            let leave_fallback = format!("{} left the game", p.name);
            let leave_msg = PlainText::translatable(
                "multiplayer.player.left",
                std::slice::from_ref(&p.name),
                Some("yellow"),
                Some(&leave_fallback),
            );
            self.broadcast(&leave_msg.0);
        }
    }
    /// `World#strikeLightning`: a lightning bolt entity and its thunder for the overworld players
    /// within sight. The client removes the bolt itself after its flashes; nothing is burnt.
    pub fn plugin_lightning(&mut self, center: [f64; 3]) {
        use std::sync::atomic::{AtomicI32, Ordering};
        static NEXT: AtomicI32 = AtomicI32::new(1_900_000_000);
        if !center
            .iter()
            .all(|v| v.is_finite() && v.abs() <= 30_000_000.0)
        {
            return;
        }
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let sound =
            |name: &str| ferrite_data::registries::id("minecraft:sound_event", name).unwrap_or(0);
        for p in self.players.values() {
            if p.world_id != WorldId::Vanilla(Dimension::Overworld) {
                continue;
            }
            let dx = p.pos[0] - center[0];
            let dz = p.pos[2] - center[2];
            let distance = dx * dx + dz * dz;
            if distance <= 256.0 * 256.0 {
                send(
                    p,
                    &AddEntity {
                        id: VarInt(id),
                        uuid: Uuid::from_u128(u128::from(id as u32)),
                        entity_type: VarInt(78),
                        x: center[0],
                        y: center[1],
                        z: center[2],
                        velocity: ferrite_protocol::types::LpVec3::ZERO,
                        pitch: 0,
                        yaw: 0,
                        head_yaw: 0,
                        data: VarInt(0),
                    },
                );
            }
            if distance <= 512.0 * 512.0 {
                // Vanilla plays the thunder very loud (distance fades it) and a short impact.
                for (name, volume, pitch) in [
                    ("minecraft:entity.lightning_bolt.thunder", 10_000.0, 0.9),
                    ("minecraft:entity.lightning_bolt.impact", 2.0, 0.7),
                ] {
                    send(
                        p,
                        &SoundEffect {
                            sound: super::commands_extras::sound_holder(sound(name)),
                            source: VarInt(3),
                            x: (center[0] * 8.0) as i32,
                            y: (center[1] * 8.0) as i32,
                            z: (center[2] * 8.0) as i32,
                            volume,
                            pitch,
                            seed: 0,
                        },
                    );
                }
            }
        }
    }
    /// Bukkit `hidePlayer`/`showPlayer`. Hiding removes the entity and the tab entry at once;
    /// the next tick no longer tracks it. Showing re-lists the player, and the next tick adds
    /// the entity again when it is in range.
    pub fn set_hidden(&mut self, viewer: Uuid, target: Uuid, hidden: bool) {
        let key = (viewer, target);
        let changed = if hidden {
            self.hidden.insert(key)
        } else {
            self.hidden.remove(&key)
        };
        if changed {
            self.hidden_dirty = true;
        }
        let (Some(observer), Some(subject)) =
            (self.players.get(&viewer), self.players.get(&target))
        else {
            return;
        };
        if !changed {
            return;
        }
        if hidden {
            if let (Some(&viewer_slot), Some(&target_slot)) =
                (self.player_slots.get(&key.0), self.player_slots.get(&key.1))
                && self
                    .visible
                    .get_mut(viewer_slot as usize)
                    .is_some_and(|seen| seen.remove(target_slot as usize))
            {
                send(
                    observer,
                    &RemoveEntities {
                        ids: vec![VarInt(subject.entity)],
                    },
                );
            }
            send(
                observer,
                &PlayerInfoRemove {
                    uuids: vec![target],
                },
            );
        } else {
            send(observer, &subject.info());
        }
    }
    pub fn shutdown(&mut self) {
        for p in self.players.values() {
            let _ = p
                .outbound
                .send(Outbound::Disconnect("Server shutting down".into()));
        }
    }
    /// Whether any tracked input changed since the last pass. A different length catches a pure
    /// join or leave; the per-player comparison also catches a same-size replacement and direct
    /// position/world edits made outside [`GlobalRegion::update`].
    fn tracking_changed(&self) -> bool {
        if self.hidden_dirty || self.players.len() != self.last_pose_count {
            return true;
        }
        self.players.values().any(|p| {
            self.last_poses
                .get(p.slot as usize)
                .copied()
                .flatten()
                .is_none_or(|last| last != TrackedPose::from(p))
        })
    }

    /// Replaces the remembered pose set with the live players. The map keeps its capacity, so
    /// this is allocation-free after the first full pass.
    fn remember_poses(&mut self) {
        self.last_poses.fill(None);
        if self.last_poses.len() < self.next_slot as usize {
            self.last_poses.resize(self.next_slot as usize, None);
        }
        for p in self.players.values() {
            self.last_poses[p.slot as usize] = Some(TrackedPose::from(p));
        }
        self.last_pose_count = self.players.len();
    }

    pub fn tick(&mut self) {
        let timings = self.timings.clone();
        let _tick = timings.as_ref().map(|t| t.scope("global-tick"));
        let _tracking = timings.as_ref().map(|t| t.scope("entity-tracking"));
        if !self.tracking_changed() {
            return;
        }
        #[cfg(test)]
        {
            self.tracking_passes += 1;
        }
        {
            let input = Arc::get_mut(&mut self.tick_input)
                .expect("global tracking workers hold no lingering input reference");
            input.players.clear();
            input.players.extend(
                self.players
                    .values()
                    .map(|p| TickPlayer::from_player(p, p.slot)),
            );
            for (_, mut bucket) in input.grid.drain() {
                bucket.clear();
                input.grid_pool.push(bucket);
            }
            let slot_cap = self.next_slot as usize;
            input.slot_to_ti.clear();
            input.slot_to_ti.resize(slot_cap, u32::MAX);
            for (i, p) in input.players.iter().enumerate() {
                let key = cell_of(p);
                let bucket = input
                    .grid
                    .entry(key)
                    .or_insert_with(|| input.grid_pool.pop().unwrap_or_default());
                bucket.push(i);
                input.slot_to_ti[p.slot as usize] = i as u32;
            }
            input.full_scan = self.hidden_dirty || self.last_pose_count != input.players.len();
            let mut min = [f64::INFINITY; 3];
            let mut max = [f64::NEG_INFINITY; 3];
            let mut first_world = None;
            input.all_pairs_in_range = true;
            for p in &input.players {
                let pos = [p.pos[0], p.pos[1], p.pos[2]];
                for axis in 0..3 {
                    min[axis] = min[axis].min(pos[axis]);
                    max[axis] = max[axis].max(pos[axis]);
                }
                match first_world {
                    Some(world) if world != p.world_id => input.all_pairs_in_range = false,
                    None => first_world = Some(p.world_id),
                    _ => {}
                }
            }
            input.all_pairs_in_range &= min
                .iter()
                .zip(max.iter())
                .map(|(lo, hi)| (hi - lo) * (hi - lo))
                .sum::<f64>()
                <= 48.0 * 48.0;
            input.hidden.clear();
            if !self.hidden.is_empty() {
                input.hidden.extend(self.hidden.iter().copied());
            }
            self.hidden_dirty = false;
            // Every index is assigned in the loop below, so only the length has to be right;
            // clearing first made this a second full pass over the dirty flags each tick.
            input.observer_dirty.resize(input.players.len(), false);
            input.moved_any = false;
            input.framed_moves_buf.clear();
            input.framed_moves.clear();
            let enc = self.shared_encoder.as_deref();
            if enc.is_some() {
                input.framed_moves.resize(input.players.len(), (0, 0));
                input.shared_moves.clear();
            } else {
                input.shared_moves.truncate(input.players.len());
                input
                    .shared_moves
                    .resize_with(input.players.len(), Vec::new);
                for slot in &mut input.shared_moves {
                    slot.clear();
                }
            }
            for (i, p) in input.players.iter().enumerate() {
                let prev = self
                    .last_poses
                    .get(p.slot as usize)
                    .and_then(Option::as_ref);
                let cur_tracked = TrackedPose::from(p);
                let changed = input.full_scan || prev.is_none_or(|last| *last != cur_tracked);
                input.observer_dirty[i] = changed;
                if changed {
                    input.moved_any = true;
                    if let Some(last) = prev
                        && last.pose != cur_tracked.pose
                    {
                        if let Some(enc) = enc {
                            let start = input.framed_moves_buf.len();
                            encode_movement_framed(
                                &mut input.encode_scratch,
                                &mut input.framed_moves_buf,
                                enc,
                                p,
                                &last.pose,
                            );
                            let len = input.framed_moves_buf.len() - start;
                            input.framed_moves[i] = (start as u32, len as u32);
                        } else {
                            movement_packets(&mut input.shared_moves[i], None, p, &last.pose);
                        }
                    }
                }
            }
            input.all_moves.clear();
            input.all_moves_arc = None;
            if input.all_pairs_in_range && !input.framed_moves_buf.is_empty() {
                input.all_moves_arc = Some(Arc::from(input.framed_moves_buf.as_slice()));
            }
        }
        self.remember_poses();
        self.observed_buf.clear();
        let n_players = self.tick_input.players.len();
        self.observed_buf.reserve(n_players);
        for p in &self.tick_input.players {
            self.observed_buf
                .push(std::mem::take(&mut self.visible[p.slot as usize]));
        }
        static AVAIL_THREADS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        let avail = *AVAIL_THREADS
            .get_or_init(|| std::thread::available_parallelism().map_or(1, |n| n.get()));
        // Leave two cores for the region ticks, network I/O and tokio timers. Saturation at all
        // 12 cores made the 1.1.1 walk tail 226 ms late even though average MSPT was fine.
        let max_threads = avail.saturating_sub(2).clamp(1, 12);
        // Scale threads to ~80 observers/thread so 400 bots use 5 threads and 1,000 bots saturate
        // the budget without waking unnecessary workers at low player counts.
        let threads = if n_players < 96 {
            1
        } else {
            n_players.div_ceil(80).clamp(2, max_threads)
        };
        if threads == 1 {
            run_tracking_chunk(
                &self.tick_input,
                self.shared_encoder.as_deref(),
                0,
                &mut self.observed_buf,
                &mut self.single_scratch,
            );
            for (i, seen) in self.observed_buf.drain(..).enumerate() {
                let slot = self.tick_input.players[i].slot as usize;
                self.visible[slot] = seen;
            }
        } else {
            let max_workers = max_threads.saturating_sub(1).max(1);
            let pool = self
                .workers
                .get_or_insert_with(|| TrackingWorkers::new(max_workers));
            let per = n_players.div_ceil(threads);
            let (lock, work_cv, done_cv) = &*pool.state;
            {
                let mut job = lock.lock();
                job.seq = job.seq.wrapping_add(1);
                job.input = Arc::clone(&self.tick_input);
                job.shared_encoder = self.shared_encoder.clone();
                job.pending_chunks.clear();
                job.done_chunks.clear();
                // Leave the first chunk (`0..per`) on the already-running main thread and wake
                // only as many workers as there are pending chunks.
                while self.observed_buf.len() > per {
                    let len = self.observed_buf.len();
                    let split_at = len.saturating_sub(per).max(per);
                    let mut chunk = job
                        .recycled_chunks
                        .pop()
                        .unwrap_or_else(|| Vec::with_capacity(len - split_at));
                    chunk.clear();
                    chunk.extend(self.observed_buf.drain(split_at..));
                    job.pending_chunks.push((split_at, chunk));
                }
                for _ in 0..job.pending_chunks.len() {
                    work_cv.notify_one();
                }
            }
            // Main thread processes `0..self.observed_buf.len()` concurrently with workers.
            run_tracking_chunk(
                &self.tick_input,
                self.shared_encoder.as_deref(),
                0,
                &mut self.observed_buf,
                &mut self.single_scratch,
            );
            for (i, seen) in self.observed_buf.drain(..).enumerate() {
                let slot = self.tick_input.players[i].slot as usize;
                self.visible[slot] = seen;
            }
            {
                let mut job = lock.lock();
                while !job.pending_chunks.is_empty() || job.active_workers > 0 {
                    done_cv.wait(&mut job);
                }
                static EMPTY_INPUT: std::sync::OnceLock<Arc<TickInput>> =
                    std::sync::OnceLock::new();
                job.input = Arc::clone(EMPTY_INPUT.get_or_init(|| Arc::new(TickInput::default())));
                job.shared_encoder = None;
                let mut completed = std::mem::take(&mut job.done_chunks);
                for (first, mut chunk) in completed.drain(..) {
                    for (local_i, seen) in chunk.drain(..).enumerate() {
                        let slot = self.tick_input.players[first + local_i].slot as usize;
                        self.visible[slot] = seen;
                    }
                    job.recycled_chunks.push(chunk);
                }
                job.done_chunks = completed;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use ferrite_protocol::Packet;

    fn tracked(ar: &mut ferrite_net::game::OutboundReceiver, id: i32) -> bool {
        std::iter::from_fn(|| ar.try_recv()).any(|p| {
            p.raw_bytes()
                .is_some_and(|b| b.first().copied() == Some(id as u8))
        })
    }

    #[test]
    fn lightning_reaches_only_overworld_players_in_range() {
        let mut g = GlobalRegion::default();
        let (a, mut ar) = OutboundSender::channel(1 << 20);
        let (b, mut br) = OutboundSender::channel(1 << 20);
        let mut near = GlobalPlayer::new(Uuid::from_u128(1), 1, "A".into(), vec![], a, false, 1, 0);
        near.pos = [10.0, 64.0, 10.0];
        let mut far = GlobalPlayer::new(Uuid::from_u128(2), 2, "B".into(), vec![], b, false, 1, 0);
        far.pos = [900.0, 64.0, 0.0];
        g.join(near);
        g.join(far);
        while ar.try_recv().is_some() {}
        while br.try_recv().is_some() {}
        g.plugin_lightning([0.0, 64.0, 0.0]);
        assert!(tracked(&mut ar, AddEntity::ID));
        assert!(!tracked(&mut br, AddEntity::ID));
    }

    fn level_events(ar: &mut ferrite_net::game::OutboundReceiver) -> Vec<(i32, i64, i32, bool)> {
        use ferrite_protocol::Decode;
        std::iter::from_fn(|| ar.try_recv())
            .filter_map(|p| {
                let bytes = p.raw_bytes()?;
                if bytes.first().copied() != Some(LevelEvent::ID as u8) {
                    return None;
                }
                let packet = LevelEvent::decode(&mut &bytes[1..]).ok()?;
                Some((packet.event, packet.location, packet.data, packet.global))
            })
            .collect()
    }

    #[test]
    fn global_sound_events_reach_every_dimension_with_vanilla_positions() {
        use ferrite_protocol::types::BlockPos;
        let mut g = GlobalRegion::default();
        let (a, mut ar) = OutboundSender::channel(1 << 20);
        let (b, mut br) = OutboundSender::channel(1 << 20);
        let (c, mut cr) = OutboundSender::channel(1 << 20);
        let mut near = GlobalPlayer::new(Uuid::from_u128(1), 1, "A".into(), vec![], a, false, 1, 0);
        near.pos = [0.5, 64.5, 0.5];
        let mut far = GlobalPlayer::new(Uuid::from_u128(2), 2, "B".into(), vec![], b, false, 1, 0);
        far.pos = [900.5, 64.5, 0.5];
        let mut nether =
            GlobalPlayer::new(Uuid::from_u128(3), 3, "C".into(), vec![], c, false, 1, 0);
        nether.pos = [5.5, 70.5, 5.5];
        nether.dimension = Dimension::Nether;
        nether.world_id = WorldId::Vanilla(Dimension::Nether);
        g.join(near);
        g.join(far);
        g.join(nether);
        while ar.try_recv().is_some() {}
        while br.try_recv().is_some() {}
        while cr.try_recv().is_some() {}

        // Wither spawn (1023) at [0, 64, 0], global rule on.
        g.level_event(Dimension::Overworld, 1023, [0, 64, 0], 0, true);
        assert_eq!(
            level_events(&mut ar),
            vec![(1023, BlockPos::new(0, 64, 0).pack(), 0, true)]
        );
        assert_eq!(
            level_events(&mut br),
            vec![(1023, BlockPos::new(868, 64, 0).pack(), 0, true)],
            "a far player hears it 32 blocks toward the event"
        );
        assert_eq!(
            level_events(&mut cr),
            vec![(1023, BlockPos::new(5, 70, 5).pack(), 0, true)],
            "another dimension hears it at its own position"
        );

        // Rule off: the local 64-block broadcast only.
        g.level_event(Dimension::Overworld, 1028, [0, 64, 0], 0, false);
        assert_eq!(
            level_events(&mut ar),
            vec![(1028, BlockPos::new(0, 64, 0).pack(), 0, false)]
        );
        assert!(level_events(&mut br).is_empty());
        assert!(level_events(&mut cr).is_empty());
    }

    #[test]
    fn hidden_players_are_removed_unlisted_and_untracked_until_shown() {
        let mut g = GlobalRegion::default();
        let (a, mut ar) = OutboundSender::channel(1 << 20);
        let (b, _br) = OutboundSender::channel(1 << 20);
        let (alice, bob) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut pa = GlobalPlayer::new(alice, 1, "A".into(), vec![], a, false, 1, 0);
        pa.pos = [0.5, 64.0, 0.5];
        let mut pb = GlobalPlayer::new(bob, 2, "B".into(), vec![], b, false, 1, 0);
        pb.pos = [1.5, 64.0, 0.5];
        g.join(pa);
        g.join(pb);
        g.tick();
        while ar.try_recv().is_some() {}

        g.set_hidden(alice, bob, true);
        let sent: Vec<_> = std::iter::from_fn(|| ar.try_recv()).collect();
        let has = |id: i32| {
            sent.iter().any(|p| {
                p.raw_bytes()
                    .is_some_and(|b| b.first().copied() == Some(id as u8))
            })
        };
        assert!(has(RemoveEntities::ID), "the entity disappears at once");
        assert!(has(PlayerInfoRemove::ID), "and so does the tab entry");
        g.tick();
        assert!(
            !tracked(&mut ar, AddEntity::ID),
            "a hidden player is not tracked again"
        );

        g.set_hidden(alice, bob, false);
        assert!(
            tracked(&mut ar, PlayerInfo::ID),
            "showing lists the player again"
        );
        g.tick();
        assert!(
            tracked(&mut ar, AddEntity::ID),
            "and the next tick spawns the entity"
        );
    }

    #[test]
    fn chat_uses_the_plugin_display_name() {
        use ferrite_protocol::Decode;
        let mut g = GlobalRegion::default();
        let (a, mut ar) = OutboundSender::channel(1 << 20);
        let alice = Uuid::from_u128(1);
        g.join(GlobalPlayer::new(
            alice,
            1,
            "A".into(),
            vec![],
            a,
            false,
            1,
            0,
        ));
        let chat = |g: &mut GlobalRegion| {
            g.chat(
                alice,
                &ServerboundChat {
                    message: "hi".into(),
                    timestamp: 0,
                    salt: i64::default(),
                    signature: None,
                    last_seen: LastSeenUpdate::new(0, &[], 0),
                },
            )
        };
        let sender = |ar: &mut ferrite_net::game::OutboundReceiver| {
            std::iter::from_fn(|| ar.try_recv())
                .find_map(|p| {
                    let b = p.raw_bytes()?;
                    if b.first().copied() == Some(ClientboundPlayerChat::ID as u8) {
                        Some(ClientboundPlayerChat::decode(&mut &b[1..]).unwrap())
                    } else {
                        None
                    }
                })
                .expect("player chat")
                .chat_type
                .name
                .0
        };
        g.set_display_name(alice, Some("Captain".into()));
        chat(&mut g);
        assert_eq!(sender(&mut ar), "Captain");
        g.set_display_name(alice, None);
        chat(&mut g);
        assert_eq!(sender(&mut ar), "A");
    }

    #[test]
    fn entity_tracking_follows_the_48_block_range_across_grid_cells() {
        let mut g = GlobalRegion::default();
        let (a, mut ar) = OutboundSender::channel(1 << 20);
        let (b, _br) = OutboundSender::channel(1 << 20);
        let (alice, bob) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut pa = GlobalPlayer::new(alice, 1, "A".into(), vec![], a, false, 1, 0);
        pa.pos = [47.0, 64.0, 0.5];
        let mut pb = GlobalPlayer::new(bob, 2, "B".into(), vec![], b, false, 1, 0);
        pb.pos = [49.0, 64.0, 0.5];
        g.join(pa);
        g.join(pb);
        while ar.try_recv().is_some() {}
        // 2 blocks apart but in different 48-block cells: still tracked.
        g.tick();
        assert!(tracked(&mut ar, AddEntity::ID));
        // Far beyond the grid neighbourhood: the old pair is found through the visible set.
        g.players.get_mut(&bob).unwrap().pos = [5000.0, 64.0, 5000.0];
        g.tick();
        assert!(tracked(&mut ar, RemoveEntities::ID));
        // Exactly out of range inside neighbouring cells is not tracked.
        g.players.get_mut(&bob).unwrap().pos = [47.0 + 48.5, 64.0, 0.5];
        g.tick();
        assert!(!tracked(&mut ar, AddEntity::ID));
    }

    #[test]
    fn entity_tracking_does_not_cross_dimensions() {
        let mut g = GlobalRegion::default();
        let (a, mut ar) = OutboundSender::channel(1 << 20);
        let (b, _br) = OutboundSender::channel(1 << 20);
        let alice = Uuid::from_u128(1);
        let bob = Uuid::from_u128(2);
        let mut pa = GlobalPlayer::new(alice, 1, "A".into(), vec![], a, false, 1, 0);
        pa.pos = [0.5, 64.0, 0.5];
        let mut pb = GlobalPlayer::new(bob, 2, "B".into(), vec![], b, false, 1, 0);
        pb.pos = [1.5, 64.0, 0.5];
        pb.dimension = Dimension::Nether;
        pb.world_id = WorldId::Vanilla(Dimension::Nether);
        g.join(pa);
        g.join(pb);
        // Drop the join packets so only the tracking sends remain.
        while ar.try_recv().is_some() {}

        g.tick();
        assert!(
            !tracked(&mut ar, AddEntity::ID),
            "a nether player must not be spawned in the overworld"
        );

        g.set_world(
            bob,
            Dimension::Overworld,
            WorldId::Vanilla(Dimension::Overworld),
        );
        g.tick();
        assert!(
            tracked(&mut ar, AddEntity::ID),
            "the entity is re-added when the player enters the observer's dimension"
        );

        g.set_world(bob, Dimension::Nether, WorldId::Vanilla(Dimension::Nether));
        g.tick();
        assert!(
            tracked(&mut ar, RemoveEntities::ID),
            "the entity is removed when the player leaves the observer's dimension"
        );
    }

    #[test]
    fn players_in_distinct_worlds_with_same_dimension_are_not_tracked() {
        let mut global = GlobalRegion::default();
        let (outbound, mut packets) = OutboundSender::channel(1 << 20);
        let (other, _) = OutboundSender::channel(1 << 20);
        let alice = Uuid::from_u128(1);
        let bob = Uuid::from_u128(2);
        let mut a = GlobalPlayer::new(alice, 1, "A".into(), vec![], outbound, false, 1, 0);
        let mut b = GlobalPlayer::new(bob, 2, "B".into(), vec![], other, false, 1, 0);
        a.pos = [0.5, 64.0, 0.5];
        b.pos = [1.5, 64.0, 0.5];
        b.world_id = WorldId::Runtime(Uuid::from_u128(3));
        global.join(a);
        global.join(b);
        while packets.try_recv().is_some() {}
        global.tick();
        assert!(!tracked(&mut packets, AddEntity::ID));
        global.set_world(
            bob,
            Dimension::Overworld,
            WorldId::Vanilla(Dimension::Overworld),
        );
        global.tick();
        assert!(tracked(&mut packets, AddEntity::ID));
    }

    #[test]
    fn unchanged_ticks_skip_the_tracking_pass() {
        let mut g = GlobalRegion::default();
        let (a, _ar) = OutboundSender::channel(1 << 20);
        let (b, _br) = OutboundSender::channel(1 << 20);
        let mut pa = GlobalPlayer::new(Uuid::from_u128(1), 1, "A".into(), vec![], a, false, 1, 0);
        pa.pos = [0.5, 64.0, 0.5];
        let mut pb = GlobalPlayer::new(Uuid::from_u128(2), 2, "B".into(), vec![], b, false, 1, 0);
        pb.pos = [1.5, 64.0, 0.5];
        g.join(pa);
        g.join(pb);

        g.tick();
        let passes = g.tracking_passes;
        assert_eq!(passes, 1);
        g.tick();
        assert_eq!(
            g.tracking_passes, passes,
            "a tick with no pose/world change must not rescan every pair"
        );

        // Direct edits (not only `GlobalRegion::update`) are part of the input too.
        g.players.get_mut(&Uuid::from_u128(2)).unwrap().pos = [2.5, 64.0, 0.5];
        g.tick();
        assert_eq!(g.tracking_passes, passes + 1);
    }

    #[test]
    fn dense_static_observers_share_one_movement_run() {
        let mut g = GlobalRegion::default();
        g.set_shared_compression(None, 6, false);
        let (a, mut ar) = OutboundSender::channel(1 << 20);
        let (b, _br) = OutboundSender::channel(1 << 20);
        let (c, _cr) = OutboundSender::channel(1 << 20);
        let mut pa = GlobalPlayer::new(Uuid::from_u128(1), 1, "A".into(), vec![], a, false, 1, 0);
        pa.pos = [0.5, 64.0, 0.5];
        let mut pb = GlobalPlayer::new(Uuid::from_u128(2), 2, "B".into(), vec![], b, false, 1, 0);
        pb.pos = [1.5, 64.0, 0.5];
        let mut pc = GlobalPlayer::new(Uuid::from_u128(3), 3, "C".into(), vec![], c, false, 1, 0);
        pc.pos = [2.5, 64.0, 0.5];
        g.join(pa);
        g.join(pb);
        g.join(pc);
        g.tick();
        while ar.try_recv().is_some() {}

        g.players.get_mut(&Uuid::from_u128(2)).unwrap().pos = [3.0, 64.0, 0.5];
        g.tick();

        assert!(g.tick_input.all_pairs_in_range);
        assert!(
            g.tick_input
                .all_moves_arc
                .as_ref()
                .is_some_and(|b| !b.is_empty())
        );
        let framed = std::iter::from_fn(|| ar.try_recv())
            .filter(|msg| {
                matches!(
                    msg,
                    Outbound::FramedBytes(_) | Outbound::SharedFramedBytes(_)
                )
            })
            .count();
        assert_eq!(
            framed, 1,
            "a static observer in a fully connected cluster gets one shared run"
        );
    }

    /// What every observer was told in one tick: the entity ids it was shown and told to drop.
    fn tracking_deltas(
        receivers: &mut [ferrite_net::game::OutboundReceiver],
    ) -> Vec<(Vec<i32>, Vec<i32>)> {
        use ferrite_protocol::Decode;
        receivers
            .iter_mut()
            .map(|receiver| {
                let (mut added, mut removed) = (Vec::new(), Vec::new());
                while let Some(message) = receiver.try_recv() {
                    let Some(bytes) = message.raw_bytes() else {
                        continue;
                    };
                    if bytes.first().copied() == Some(AddEntity::ID as u8) {
                        added.push(AddEntity::decode(&mut &bytes[1..]).unwrap().id.0);
                    } else if bytes.first().copied() == Some(RemoveEntities::ID as u8) {
                        let packet = RemoveEntities::decode(&mut &bytes[1..]).unwrap();
                        removed.extend(packet.ids.iter().map(|id| id.0));
                    }
                }
                added.sort_unstable();
                removed.sort_unstable();
                (added, removed)
            })
            .collect()
    }

    /// A crowd large enough to use the chunked, multi-threaded observer pass must tell every
    /// observer exactly what the 48-block distance rule says, spawn once and drop once.
    #[test]
    fn a_crowded_parallel_pass_spawns_and_removes_exactly_the_players_in_range() {
        const PLAYERS: usize = 260;
        let mut g = GlobalRegion::default();
        let mut receivers = Vec::new();
        let ids: Vec<Uuid> = (1..=PLAYERS as u128).map(Uuid::from_u128).collect();
        for (i, id) in ids.iter().enumerate() {
            let (sender, receiver) = OutboundSender::channel(1 << 24);
            let mut player = GlobalPlayer::new(
                *id,
                1000 + i as i32,
                format!("P{i}"),
                vec![],
                sender,
                false,
                1,
                0,
            );
            // A 20-wide grid, 9 blocks apart: every observer sees a few dozen neighbours.
            player.pos = [(i % 20) as f64 * 9.0, 64.0, (i / 20) as f64 * 9.0];
            g.join(player);
            receivers.push(receiver);
        }
        let positions = |g: &GlobalRegion| -> Vec<[f64; 3]> {
            ids.iter().map(|id| g.players[id].pos).collect()
        };
        let in_range = |positions: &[[f64; 3]], a: usize, b: usize| {
            let d: f64 = (0..3)
                .map(|k| (positions[a][k] - positions[b][k]).powi(2))
                .sum();
            a != b && d <= 48.0 * 48.0
        };
        let entity = |i: usize| 1000 + i as i32;
        // The join packets are not tracking traffic.
        tracking_deltas(&mut receivers);

        g.tick();
        let before = positions(&g);
        for (observer, (added, removed)) in tracking_deltas(&mut receivers).iter().enumerate() {
            let expected: Vec<i32> = (0..PLAYERS)
                .filter(|&t| in_range(&before, observer, t))
                .map(entity)
                .collect();
            assert_eq!(added, &expected, "observer {observer} first pass");
            assert!(removed.is_empty());
        }

        // Every third player jumps 100 blocks away, every fifth one steps a little.
        for (i, id) in ids.iter().enumerate() {
            let player = g.players.get_mut(id).unwrap();
            if i % 3 == 0 {
                player.pos[0] += 100.0;
            } else if i % 5 == 0 {
                player.pos[2] += 1.5;
            }
        }
        g.tick();
        let after = positions(&g);
        for (observer, (added, removed)) in tracking_deltas(&mut receivers).iter().enumerate() {
            let expect_added: Vec<i32> = (0..PLAYERS)
                .filter(|&t| in_range(&after, observer, t) && !in_range(&before, observer, t))
                .map(entity)
                .collect();
            let expect_removed: Vec<i32> = (0..PLAYERS)
                .filter(|&t| !in_range(&after, observer, t) && in_range(&before, observer, t))
                .map(entity)
                .collect();
            assert_eq!(added, &expect_added, "observer {observer} second pass");
            assert_eq!(removed, &expect_removed, "observer {observer} second pass");
        }
    }

    #[test]
    fn an_unchanged_pose_does_not_resend_movement() {
        let mut g = GlobalRegion::default();
        let (a, mut ar) = OutboundSender::channel(1 << 20);
        let (b, mut br) = OutboundSender::channel(1 << 20);
        let mut pa = GlobalPlayer::new(Uuid::from_u128(1), 1, "A".into(), vec![], a, false, 1, 0);
        pa.pos = [0.5, 64.0, 0.5];
        let mut pb = GlobalPlayer::new(Uuid::from_u128(2), 2, "B".into(), vec![], b, false, 1, 0);
        pb.pos = [1.5, 64.0, 0.5];
        g.join(pa);
        g.join(pb);
        g.tick();
        while ar.try_recv().is_some() {}
        while br.try_recv().is_some() {}

        g.tick();
        assert!(
            ar.try_recv().is_none() && br.try_recv().is_none(),
            "an unchanged pose must not allocate or send a movement packet"
        );
    }

    #[test]
    fn tick_records_global_and_tracking_scopes_when_timings_are_attached() {
        let mut g = GlobalRegion::default();
        let timings = Arc::new(Timings::new());
        g.timings = Some(timings.clone());

        g.tick();

        let report = timings.report_all(50.0);
        assert!(
            report.rows.iter().any(|row| row.path == "global-tick"),
            "{report}"
        );
        assert!(
            report
                .rows
                .iter()
                .any(|row| row.path == "global-tick/entity-tracking"),
            "{report}"
        );
    }

    #[test]
    fn visibility_and_chat_follow_positions() {
        let mut g = GlobalRegion::default();
        let (a, mut ar) = OutboundSender::channel(1 << 20);
        let (b, mut br) = OutboundSender::channel(1 << 20);
        let pa = GlobalPlayer::new(
            uuid::Uuid::from_u128(1),
            1,
            "A".into(),
            vec![],
            a,
            false,
            1,
            0,
        );
        let pb = GlobalPlayer::new(
            uuid::Uuid::from_u128(2),
            2,
            "B".into(),
            vec![],
            b,
            false,
            1,
            0,
        );
        g.join(pa);
        g.join(pb);
        g.tick();
        assert!(
            std::iter::from_fn(|| br.try_recv())
                .any(|p| matches!(p,Outbound::Packet(ref b) if b[0]==1))
        );
        g.chat(
            uuid::Uuid::from_u128(1),
            &ServerboundChat {
                message: "hello".into(),
                timestamp: 0,
                salt: i64::default(),
                signature: None,
                last_seen: LastSeenUpdate::new(0, &[], 0),
            },
        );
        assert!(
            std::iter::from_fn(|| br.try_recv())
                .any(|p| matches!(p,Outbound::Packet(ref b) if b[0]==66))
        );
        g.leave(uuid::Uuid::from_u128(1));
        assert!(
            std::iter::from_fn(|| br.try_recv())
                .any(|p| matches!(p,Outbound::Packet(ref b) if b[0]==78))
        );
        let _ = &mut ar;
    }
}
