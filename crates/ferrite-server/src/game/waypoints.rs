//! The locator bar: every player is a waypoint transmitter and every other player in the same
//! dimension receives it, the way `ServerWaypointManager` connects them. The kind of connection
//! follows vanilla: beyond 332 blocks an azimuth, inside the receiver's view distance an exact
//! position, otherwise the chunk. `/waypoint modify` styles and colors are applied to the icon.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use super::fx::{FxMap, FxSet};
use ferrite_protocol::packets::play::{TrackedWaypoint, WaypointData};
use ferrite_protocol::{Encode, Packet, VarInt};
use uuid::Uuid;

use super::commands::OnlinePlayer;
use super::commands_more::WaypointStyle;

const FAR: f64 = 332.0;
/// Vanilla re-sends an azimuth only after it moved by half a degree.
const AZIMUTH_STEP: f32 = 0.008_726_646;
const DEFAULT_STYLE: &str = "minecraft:default";

#[derive(Debug, Clone)]
struct Sent {
    data: WaypointData,
    style: Cow<'static, str>,
    color: Option<u32>,
}

struct ReceiverInfo {
    uuid: Uuid,
    pos: [f64; 3],
    dimension: super::Dimension,
    view: i32,
    home: [i32; 2],
    spectator: bool,
    receive_range: f64,
}

impl PartialEq for Sent {
    fn eq(&self, other: &Self) -> bool {
        self.data == other.data && self.style == other.style && self.color == other.color
    }
}

struct Source {
    uuid: Uuid,
    pos: [f64; 3],
    dimension: super::Dimension,
    transmit: Option<f64>,
    block: [i32; 3],
    chunk: [i32; 2],
    style: Cow<'static, str>,
    color: Option<u32>,
    /// The part of a track/update packet that depends only on this source, already encoded:
    /// the `has_uuid` flag, the uuid, the icon style and the icon color. Every receiver's packet
    /// for this source reuses it, so a pair only encodes its position data.
    header: Vec<u8>,
    /// Dense index of this source in every receiver's `sent` vector; assigned per sync.
    slot: usize,
}

/// Encodes what `TrackedWaypoint` writes between its operation and its position data.
fn source_header(uuid: Uuid, style: &str, color: Option<u32>) -> Vec<u8> {
    let mut header = Vec::with_capacity(16 + 1 + 1 + style.len() + 1 + 3 + 1);
    true.encode(&mut header);
    uuid.encode(&mut header);
    style.to_owned().encode(&mut header);
    match color {
        Some(rgb) => {
            true.encode(&mut header);
            header.extend_from_slice(&rgb.to_be_bytes()[1..]);
        }
        None => false.encode(&mut header),
    }
    header
}

impl Source {
    fn new(
        uuid: Uuid,
        pos: [f64; 3],
        dimension: super::Dimension,
        transmit: Option<f64>,
        styles: &BTreeMap<Uuid, WaypointStyle>,
    ) -> Self {
        let custom = styles.get(&uuid);
        let style = custom
            .and_then(|s| s.style.as_deref())
            .map_or(Cow::Borrowed(DEFAULT_STYLE), |s| Cow::Owned(s.to_owned()));
        let color = custom.and_then(|s| s.color.as_deref()).and_then(color_of);
        let block = [
            pos[0].floor() as i32,
            pos[1].floor() as i32,
            pos[2].floor() as i32,
        ];
        let header = source_header(uuid, &style, color);
        Self {
            uuid,
            pos,
            dimension,
            transmit,
            block,
            chunk: [block[0] >> 4, block[2] >> 4],
            style,
            color,
            header,
            slot: 0,
        }
    }
}

pub struct Locator {
    /// Per receiver, what it was last told about each source, indexed by the source's slot.
    sent: [FxMap<Uuid, Vec<Option<Sent>>>; LOCATOR_SHARDS],
    /// Stable dense slot per source uuid, reused after the source goes away.
    slots: FxMap<Uuid, usize>,
    free_slots: Vec<usize>,
    next_slot: usize,
    /// `(waypoint_transmit_range, waypoint_receive_range)` per player; a player missing here has
    /// no limit.
    pub ranges: HashMap<Uuid, (f64, f64)>,
    /// `locator_bar=false`: keep the receivers but stop advertising sources, which makes the
    /// next sync send the removal packet for everything already tracked.
    pub disabled: bool,
    sources_buf: Vec<Source>,
    receivers_buf: [Vec<ReceiverInfo>; LOCATOR_SHARDS],
    active_sources: FxSet<Uuid>,
    dead_sources_buf: Vec<(Uuid, usize)>,
}

/// Players the locator bar hides: wearing a carved pumpkin or a mob head, sneaking (vanilla's
/// `waypoint_transmit_range_crouch` modifier on `ServerPlayer`) or under the invisibility effect
/// (`effect.waypoint_transmit_range_hide`); each is a -1 `add_multiplied_total` modifier on
/// `waypoint_transmit_range`. The region threads refresh it on `Command::ScanInventory`.
pub static HEAD_HIDDEN: std::sync::Mutex<std::collections::BTreeSet<Uuid>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Items whose `waypoint_transmit_range_hide` modifier sits on the head slot (26.3 item data).
pub const HIDING_HEAD_ITEMS: [&str; 8] = [
    "minecraft:carved_pumpkin",
    "minecraft:creeper_head",
    "minecraft:dragon_head",
    "minecraft:piglin_head",
    "minecraft:player_head",
    "minecraft:skeleton_skull",
    "minecraft:wither_skeleton_skull",
    "minecraft:zombie_head",
];

/// Whether a player transmits nothing: a hiding head item, sneaking or invisibility.
pub fn hides(head_item: Option<&str>, sneaking: bool, invisible: bool) -> bool {
    sneaking || invisible || head_item.is_some_and(|name| HIDING_HEAD_ITEMS.contains(&name))
}

/// The `(transmit, receive)` ranges of one player: the attribute with its stored modifiers, plus
/// the head item's hide modifier (`add_multiplied_total` of -1) when it is worn.
pub fn player_ranges(
    attributes: &BTreeMap<(Uuid, String), super::attributes::Stored>,
    uuid: Uuid,
    hidden: bool,
) -> (f64, f64) {
    let value = |path: &str, hide: bool| {
        let limits = super::attributes::default_for(path, true).expect("known attribute");
        let mut stored = attributes
            .get(&(uuid, path.to_owned()))
            .cloned()
            .unwrap_or_default();
        if hide {
            stored.modifiers.insert(
                "minecraft:waypoint_transmit_range_hide".to_owned(),
                (-1.0, super::attributes::Operation::AddMultipliedTotal),
            );
        }
        stored.value(limits, limits.default)
    };
    (
        value("waypoint_transmit_range", hidden),
        value("waypoint_receive_range", false),
    )
}

/// A transmitter that is not a player: a mob (or any living entity) whose
/// `waypoint_transmit_range` attribute was raised above its default of 0 with `/attribute`
/// (`LivingEntity.isTransmittingWaypoint`).
#[derive(Debug, Clone, PartialEq)]
pub struct Extra {
    pub uuid: Uuid,
    pub pos: [f64; 3],
    pub dimension: super::Dimension,
    pub range: f64,
}

/// The non-player transmitters among the entities the command view knows. Players (`is_player`)
/// are the locator's own sources; an entity without a stored attribute has the vanilla default
/// of 0 and does not transmit.
pub fn non_player_transmitters(
    attributes: &BTreeMap<(Uuid, String), super::attributes::Stored>,
    entities: &super::entity_index::EntityIndex,
    is_player: impl Fn(&Uuid) -> bool,
) -> Vec<Extra> {
    let limits = super::attributes::range_of("waypoint_transmit_range").expect("known attribute");
    attributes
        .iter()
        .filter(|((_, path), _)| path == "waypoint_transmit_range")
        .filter(|((uuid, _), _)| !is_player(uuid))
        .filter_map(|((uuid, _), stored)| {
            let entity = entities.get(*uuid)?;
            let default =
                super::attributes::default_for_kind("waypoint_transmit_range", entity.kind)
                    .map_or(0.0, |range| range.default);
            let range = stored.value(limits, default);
            (range > 0.0).then_some(Extra {
                uuid: *uuid,
                pos: entity.pos,
                dimension: entity.dimension,
                range,
            })
        })
        .collect()
}

const NAMED: [(&str, u32); 16] = [
    ("black", 0x000000),
    ("dark_blue", 0x0000AA),
    ("dark_green", 0x00AA00),
    ("dark_aqua", 0x00AAAA),
    ("dark_red", 0xAA0000),
    ("dark_purple", 0xAA00AA),
    ("gold", 0xFFAA00),
    ("gray", 0xAAAAAA),
    ("dark_gray", 0x555555),
    ("blue", 0x5555FF),
    ("green", 0x55FF55),
    ("aqua", 0x55FFFF),
    ("red", 0xFF5555),
    ("light_purple", 0xFF55FF),
    ("yellow", 0xFFFF55),
    ("white", 0xFFFFFF),
];

fn color_of(text: &str) -> Option<u32> {
    if let Some((_, rgb)) = NAMED.iter().find(|(name, _)| *name == text) {
        return Some(*rgb);
    }
    u32::from_str_radix(text.trim_start_matches('#'), 16)
        .ok()
        .filter(|rgb| *rgb <= 0xFF_FFFF)
}

/// The azimuth vanilla sends: the receiver's offset from the source rotated a quarter turn.
fn azimuth(receiver: [f64; 3], source: [f64; 3]) -> f32 {
    let (dx, dz) = (receiver[0] - source[0], receiver[2] - source[2]);
    f64::atan2(dx, -dz) as f32
}

#[allow(dead_code)]
fn desired(
    receiver: &OnlinePlayer,
    receiver_home: [i32; 2],
    source: &Source,
    range: f64,
) -> Option<WaypointData> {
    if receiver.dimension != source.dimension {
        return None;
    }
    let dx = receiver.pos[0] - source.pos[0];
    let dy = receiver.pos[1] - source.pos[1];
    let dz = receiver.pos[2] - source.pos[2];
    let dist_sq = dx * dx + dy * dy + dz * dz;
    // `doesSourceIgnoreReceiver`: ignored once the distance reaches the range.
    if dist_sq >= range * range {
        return None;
    }
    if dist_sq > FAR * FAR {
        return Some(WaypointData::Azimuth(azimuth(receiver.pos, source.pos)));
    }
    if (source.chunk[0] - receiver_home[0]).abs() <= receiver.view
        && (source.chunk[1] - receiver_home[1]).abs() <= receiver.view
    {
        Some(WaypointData::Position(source.block))
    } else {
        Some(WaypointData::Chunk(source.chunk))
    }
}

fn frame_with(packet: &TrackedWaypoint) -> Arc<[u8]> {
    thread_local! {
        static SCRATCH: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    SCRATCH.with(|cell| {
        let mut out = cell.borrow_mut();
        out.clear();
        VarInt(TrackedWaypoint::ID).encode(&mut out);
        packet.encode(&mut out);
        Arc::from(out.as_slice())
    })
}

/// A track (`0`) or update (`2`) packet for a source whose header was encoded by
/// [`source_header`]. Byte-for-byte the same as [`frame_with`] on the equivalent
/// `TrackedWaypoint`, without building one: no style `String` and no field-by-field encode per
/// receiver.
fn frame_tracked(operation: i32, header: &[u8], data: &WaypointData) -> Arc<[u8]> {
    thread_local! {
        static SCRATCH: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    SCRATCH.with(|cell| {
        let mut out = cell.borrow_mut();
        out.clear();
        VarInt(TrackedWaypoint::ID).encode(&mut out);
        VarInt(operation).encode(&mut out);
        out.extend_from_slice(header);
        match data {
            WaypointData::Empty => VarInt(0).encode(&mut out),
            WaypointData::Position(p) => {
                VarInt(1).encode(&mut out);
                for v in p {
                    VarInt(*v).encode(&mut out);
                }
            }
            WaypointData::Chunk(c) => {
                VarInt(2).encode(&mut out);
                for v in c {
                    VarInt(*v).encode(&mut out);
                }
            }
            WaypointData::Azimuth(angle) => {
                VarInt(3).encode(&mut out);
                angle.encode(&mut out);
            }
        }
        Arc::from(out.as_slice())
    })
}

/// Receivers are sharded by UUID. Each shard owns its `sent` map, so the O(players²) pair loop
/// takes no locks; below 512 players the shards sync in parallel, above that the packet burst
/// dominates and the shards run on the locator thread.
const LOCATOR_SHARDS: usize = 4;

/// Ticks between locator syncs. Mid-sized servers cap the bar at 10 Hz to bound its O(players²)
/// cost; at 512+ keeping 20 Hz is cheaper overall, because halving the rate only doubles the
/// changed-packet burst without reducing the bandwidth the writers must drain.
pub fn update_interval(players: usize) -> u64 {
    if (256..512).contains(&players) { 2 } else { 1 }
}

/// Groups sender-ordered locator packets by their receiver, preserving each receiver's order.
pub fn group_by_receiver(
    packets: impl IntoIterator<Item = (Uuid, Arc<[u8]>)>,
) -> FxMap<Uuid, Vec<Arc<[u8]>>> {
    let mut batches: FxMap<Uuid, Vec<Arc<[u8]>>> = FxMap::default();
    for (receiver, bytes) in packets {
        batches.entry(receiver).or_default().push(bytes);
    }
    batches
}

fn shard_of(uuid: Uuid) -> usize {
    let value = uuid.as_u128();
    ((value as usize) ^ ((value >> 64) as usize)) % LOCATOR_SHARDS
}

impl Default for Locator {
    fn default() -> Self {
        Self {
            sent: std::array::from_fn(|_| FxMap::default()),
            slots: FxMap::default(),
            free_slots: Vec::new(),
            next_slot: 0,
            ranges: HashMap::new(),
            disabled: false,
            sources_buf: Vec::new(),
            receivers_buf: std::array::from_fn(|_| Vec::new()),
            active_sources: FxSet::default(),
            dead_sources_buf: Vec::new(),
        }
    }
}

impl Locator {
    /// Brings every receiver in line with the players around it; returns the packets to send.
    pub fn sync(
        &mut self,
        online: &HashMap<Uuid, OnlinePlayer>,
        styles: &BTreeMap<Uuid, WaypointStyle>,
        spectators: &std::collections::BTreeSet<Uuid>,
        extra: &[Extra],
    ) -> Vec<(Uuid, Arc<[u8]>)> {
        self.sources_buf.clear();
        if !self.disabled {
            self.sources_buf.extend(
                online
                    .iter()
                    .filter(|(sid, _)| !spectators.contains(sid))
                    .map(|(sid, p)| {
                        Source::new(
                            *sid,
                            p.pos,
                            p.dimension,
                            self.ranges.get(sid).map(|(transmit, _)| *transmit),
                            styles,
                        )
                    })
                    .chain(
                        extra.iter().map(|e| {
                            Source::new(e.uuid, e.pos, e.dimension, Some(e.range), styles)
                        }),
                    ),
            );
        }

        // Detect sources that disappeared since last tick so steady ticks skip cleanup scans.
        self.dead_sources_buf.clear();
        if !self.active_sources.is_empty() {
            let mut present: FxSet<Uuid> = FxSet::default();
            present.reserve(self.sources_buf.len());
            for s in &self.sources_buf {
                present.insert(s.uuid);
            }
            for &prev_sid in &self.active_sources {
                if !present.contains(&prev_sid)
                    && let Some(&slot) = self.slots.get(&prev_sid)
                {
                    self.dead_sources_buf.push((prev_sid, slot));
                }
            }
            self.active_sources = present;
        } else if !self.sources_buf.is_empty() {
            self.active_sources.reserve(self.sources_buf.len());
            for s in &self.sources_buf {
                self.active_sources.insert(s.uuid);
            }
        }

        // Give every source a dense slot. Slots of sources that just went away are freed only
        // after the shards ran, so a slot is never reused within the sync that clears it.
        for source in &mut self.sources_buf {
            source.slot = match self.slots.get(&source.uuid) {
                Some(&slot) => slot,
                None => {
                    let slot = self.free_slots.pop().unwrap_or_else(|| {
                        self.next_slot += 1;
                        self.next_slot - 1
                    });
                    self.slots.insert(source.uuid, slot);
                    slot
                }
            };
        }

        for buf in &mut self.receivers_buf {
            buf.clear();
        }
        for (rid, receiver) in online {
            let shard = shard_of(*rid);
            self.receivers_buf[shard].push(ReceiverInfo {
                uuid: *rid,
                pos: receiver.pos,
                dimension: receiver.dimension,
                view: receiver.view,
                home: [
                    (receiver.pos[0].floor() as i32) >> 4,
                    (receiver.pos[2].floor() as i32) >> 4,
                ],
                spectator: spectators.contains(rid),
                receive_range: self
                    .ranges
                    .get(rid)
                    .map_or(f64::INFINITY, |(_, receive)| *receive),
            });
        }

        let sources: &[Source] = &self.sources_buf;
        let dead_sources: &[(Uuid, usize)] = &self.dead_sources_buf;
        let slot_count = self.next_slot;
        let mut out = Vec::new();
        for (shard_index, shard) in self.sent.iter_mut().enumerate() {
            sync_shard(
                shard,
                &self.receivers_buf[shard_index],
                online,
                sources,
                dead_sources,
                slot_count,
                &mut out,
            );
        }
        for &(uuid, slot) in &self.dead_sources_buf {
            self.slots.remove(&uuid);
            self.free_slots.push(slot);
        }
        out
    }
}

#[inline]
fn desired_info(receiver: &ReceiverInfo, source: &Source, range: f64) -> Option<WaypointData> {
    if receiver.dimension != source.dimension {
        return None;
    }
    let dx = receiver.pos[0] - source.pos[0];
    let dy = receiver.pos[1] - source.pos[1];
    let dz = receiver.pos[2] - source.pos[2];
    let dist_sq = dx * dx + dy * dy + dz * dz;
    // `doesSourceIgnoreReceiver`: ignored once the distance reaches the range.
    if dist_sq >= range * range {
        return None;
    }
    if dist_sq > FAR * FAR {
        return Some(WaypointData::Azimuth(azimuth(receiver.pos, source.pos)));
    }
    let d_cx = (source.chunk[0] - receiver.home[0]).abs();
    let d_cz = (source.chunk[1] - receiver.home[1]).abs();
    if d_cx.max(d_cz) <= receiver.view {
        Some(WaypointData::Position(source.block))
    } else {
        Some(WaypointData::Chunk(source.chunk))
    }
}

fn sync_shard(
    shard: &mut FxMap<Uuid, Vec<Option<Sent>>>,
    receivers: &[ReceiverInfo],
    online: &HashMap<Uuid, OnlinePlayer>,
    sources: &[Source],
    dead_sources: &[(Uuid, usize)],
    slot_count: usize,
    out: &mut Vec<(Uuid, Arc<[u8]>)>,
) {
    // Drop offline receivers in O(receivers), not O(players^2). Always: a receiver that left
    // and a new one that joined in the same shard leave the sizes equal, and a stale vector
    // would be read against slots that now belong to other sources.
    shard.retain(|rid, _| online.contains_key(rid));

    for receiver in receivers {
        let rid = receiver.uuid;
        let rec_map = shard.entry(rid).or_default();
        if rec_map.len() < slot_count {
            rec_map.resize_with(slot_count, || None);
        }

        for &(dead_sid, dead_slot) in dead_sources {
            if rec_map[dead_slot].take().is_some() {
                out.push((
                    rid,
                    frame_with(&TrackedWaypoint {
                        operation: VarInt(1),
                        uuid: dead_sid,
                        style: DEFAULT_STYLE.to_owned(),
                        color: None,
                        data: WaypointData::Empty,
                    }),
                ));
            }
        }

        for source in sources {
            if rid == source.uuid {
                continue;
            }
            let range = if receiver.spectator {
                f64::INFINITY
            } else {
                source
                    .transmit
                    .unwrap_or(f64::INFINITY)
                    .min(receiver.receive_range)
            };
            let Some(data) = desired_info(receiver, source, range) else {
                if rec_map[source.slot].take().is_some() {
                    out.push((
                        rid,
                        frame_with(&TrackedWaypoint {
                            operation: VarInt(1),
                            uuid: source.uuid,
                            style: DEFAULT_STYLE.to_owned(),
                            color: None,
                            data: WaypointData::Empty,
                        }),
                    ));
                }
                continue;
            };

            let op = match rec_map[source.slot].as_ref() {
                None => 0,
                Some(old)
                    if old.data == data
                        && old.style == source.style
                        && old.color == source.color =>
                {
                    // Unchanged: zero memory writes to `Sent`, preserving L1 cache lines.
                    continue;
                }
                Some(old) => match (&old.data, &data) {
                    (WaypointData::Azimuth(a), WaypointData::Azimuth(b))
                        if (a - b).abs() <= AZIMUTH_STEP
                            && old.style == source.style
                            && old.color == source.color =>
                    {
                        continue;
                    }
                    (a, b) if std::mem::discriminant(a) == std::mem::discriminant(b) => 2,
                    _ => {
                        out.push((
                            rid,
                            frame_with(&TrackedWaypoint {
                                operation: VarInt(1),
                                uuid: source.uuid,
                                style: DEFAULT_STYLE.to_owned(),
                                color: None,
                                data: WaypointData::Empty,
                            }),
                        ));
                        0
                    }
                },
            };
            out.push((rid, frame_tracked(op, &source.header, &data)));
            rec_map[source.slot] = Some(Sent {
                data,
                style: source.style.clone(),
                color: source.color,
            });
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Dimension;
    use ferrite_protocol::Decode;

    fn player(pos: [f64; 3], dimension: Dimension) -> OnlinePlayer {
        let (outbound, _) = ferrite_net::game::OutboundSender::channel(1 << 10);
        OnlinePlayer {
            name: String::new(),
            entity: 0,
            outbound,
            pos,
            yaw: 0.0,
            pitch: 0.0,
            dimension,
            view: 10,
        }
    }

    /// Microbenchmark of the O(players²) pair loop at the 800-bot scale:
    /// `CARGO_PROFILE_TEST_OPT_LEVEL=3 cargo test -p ferrite-server --lib bench_locator_sync
    /// -- --ignored --nocapture`.
    #[test]
    #[ignore = "benchmark; run explicitly with --ignored --nocapture"]
    fn bench_locator_sync_800_players() {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = move || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) as f64 / f64::from(1_u32 << 31)
        };
        let mut online = HashMap::new();
        for i in 0..800_u128 {
            let pos = [next() * 80.0, 64.0, next() * 80.0];
            online.insert(Uuid::from_u128(i + 1), player(pos, Dimension::Overworld));
        }
        let mut locator = Locator::default();
        let styles = BTreeMap::new();
        let spectators = Default::default();
        let first = locator.sync(&online, &styles, &spectators, &[]);
        let mut packets = first.len();
        let rounds = 40;
        let start = std::time::Instant::now();
        for _ in 0..rounds {
            for player in online.values_mut() {
                player.pos[0] += next() - 0.5;
                player.pos[2] += next() - 0.5;
            }
            packets += locator.sync(&online, &styles, &spectators, &[]).len();
        }
        let per = start.elapsed().as_secs_f64() * 1000.0 / f64::from(rounds);
        println!("locator sync, 800 players: {per:.3} ms per sync, {packets} packets total");
    }

    /// The pre-encoded fast path must produce exactly the bytes the generic encoder does.
    #[test]
    fn tracked_frames_match_the_generic_encoder_byte_for_byte() {
        let uuid = Uuid::from_u128(0xAB_CDEF);
        let datas = [
            WaypointData::Empty,
            WaypointData::Position([1, -64, 300_000]),
            WaypointData::Chunk([-5, 70_000]),
            WaypointData::Azimuth(-1.25),
        ];
        let icons = [
            ("minecraft:default", None),
            ("minecraft:default", Some(0x00FF_8800)),
            ("ferrite:custom_long_style_name", Some(0x0000_0001)),
        ];
        for (style, color) in icons {
            let header = source_header(uuid, style, color);
            for data in &datas {
                for operation in [0, 2] {
                    let generic = frame_with(&TrackedWaypoint {
                        operation: VarInt(operation),
                        uuid,
                        style: style.to_owned(),
                        color,
                        data: data.clone(),
                    });
                    let fast = frame_tracked(operation, &header, data);
                    assert_eq!(fast[..], generic[..], "{style} {color:?} {data:?}");
                }
            }
        }
    }

    fn decode(bytes: &[u8]) -> TrackedWaypoint {
        let mut buf = bytes;
        assert_eq!(VarInt::decode(&mut buf).unwrap().0, TrackedWaypoint::ID);
        TrackedWaypoint::decode(&mut buf).unwrap()
    }

    #[test]
    fn locator_tracks_updates_changes_kind_and_untracks() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut online = HashMap::new();
        online.insert(a, player([0.0, 64.0, 0.0], Dimension::Overworld));
        online.insert(b, player([40.0, 70.0, -5.0], Dimension::Overworld));
        let mut locator = Locator::default();
        let styles = BTreeMap::new();

        let first = locator.sync(&online, &styles, &Default::default(), &[]);
        assert_eq!(first.len(), 2);
        let seen = decode(&first.iter().find(|(r, _)| *r == a).unwrap().1);
        assert_eq!((seen.operation.0, seen.uuid), (0, b));
        assert_eq!(seen.data, WaypointData::Position([40, 70, -5]));
        assert!(
            locator
                .sync(&online, &styles, &Default::default(), &[])
                .is_empty()
        );

        online.get_mut(&b).unwrap().pos = [41.0, 70.0, -5.0];
        let moved = locator.sync(&online, &styles, &Default::default(), &[]);
        assert_eq!(decode(&moved[0].1).operation.0, 2);

        online.get_mut(&b).unwrap().pos = [900.0, 70.0, 0.0];
        let far = locator.sync(&online, &styles, &Default::default(), &[]);
        let ops: Vec<i32> = far.iter().map(|(_, p)| decode(p).operation.0).collect();
        assert_eq!(ops.iter().filter(|op| **op == 1).count(), 2);
        assert!(
            far.iter()
                .any(|(_, p)| matches!(decode(p).data, WaypointData::Azimuth(_)))
        );

        online.get_mut(&b).unwrap().dimension = Dimension::Nether;
        let apart = locator.sync(&online, &styles, &Default::default(), &[]);
        assert!(apart.iter().all(|(_, p)| decode(p).operation.0 == 1));
        assert!(
            locator
                .sync(&online, &styles, &Default::default(), &[])
                .is_empty()
        );
    }

    #[test]
    fn disabling_the_locator_bar_removes_tracked_waypoints() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut online = HashMap::new();
        online.insert(a, player([0.0, 64.0, 0.0], Dimension::Overworld));
        online.insert(b, player([40.0, 70.0, -5.0], Dimension::Overworld));
        let mut locator = Locator::default();
        let styles = BTreeMap::new();
        assert_eq!(
            locator
                .sync(&online, &styles, &Default::default(), &[])
                .len(),
            2
        );

        locator.disabled = true;
        let cleared = locator.sync(&online, &styles, &Default::default(), &[]);
        assert_eq!(cleared.len(), 2);
        assert!(cleared.iter().all(|(_, bytes)| {
            let packet = decode(bytes);
            packet.operation.0 == 1 && packet.data == WaypointData::Empty
        }));
        assert!(
            locator
                .sync(&online, &styles, &Default::default(), &[])
                .is_empty()
        );
    }

    #[test]
    fn transmit_and_receive_ranges_limit_the_locator() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut online = HashMap::new();
        online.insert(a, player([0.0; 3], Dimension::Overworld));
        online.insert(b, player([50.0, 0.0, 0.0], Dimension::Overworld));
        let mut locator = Locator::default();
        // b transmits 10 blocks only: a is out of reach.
        locator.ranges.insert(a, (6e7, 6e7));
        locator.ranges.insert(b, (10.0, 6e7));
        let sent = locator.sync(&online, &BTreeMap::new(), &Default::default(), &[]);
        assert!(sent.iter().all(|(r, _)| *r != a), "a sees nobody");
        assert_eq!(sent.len(), 1, "b still sees a");
        // A carved pumpkin on b zeroes its range through the hide modifier.
        let (transmit, _) = player_ranges(&BTreeMap::new(), b, true);
        assert_eq!(transmit, 0.0);
        assert_eq!(player_ranges(&BTreeMap::new(), b, false), (6e7, 6e7));
    }

    #[test]
    fn sneaking_invisibility_and_hiding_heads_hide_a_transmitter() {
        assert!(!hides(None, false, false));
        assert!(!hides(Some("minecraft:diamond_helmet"), false, false));
        assert!(hides(Some("minecraft:carved_pumpkin"), false, false));
        assert!(hides(Some("minecraft:zombie_head"), false, false));
        assert!(hides(None, true, false), "sneaking");
        assert!(hides(None, false, true), "invisibility effect");
        let b = Uuid::from_u128(2);
        assert_eq!(
            player_ranges(&BTreeMap::new(), b, hides(None, true, false)).0,
            0.0
        );
        // A range of exactly zero reaches nobody, even someone standing in the same spot.
        let (a, b) = (Uuid::from_u128(1), b);
        let mut online = HashMap::new();
        online.insert(a, player([0.0; 3], Dimension::Overworld));
        online.insert(b, player([0.0; 3], Dimension::Overworld));
        let mut locator = Locator::default();
        locator.ranges.insert(a, (6e7, 6e7));
        locator.ranges.insert(b, (0.0, 6e7));
        let sent = locator.sync(&online, &BTreeMap::new(), &Default::default(), &[]);
        assert!(
            sent.iter().all(|(r, _)| *r != a),
            "hidden b is not shown to a"
        );
    }

    #[test]
    fn a_mob_with_a_transmit_range_shows_up_on_the_locator_bar() {
        let a = Uuid::from_u128(1);
        let mob = Uuid::from_u128(0x30b);
        let mut online = HashMap::new();
        online.insert(a, player([0.0; 3], Dimension::Overworld));
        let mut locator = Locator::default();
        locator.ranges.insert(a, (6e7, 6e7));
        let extra = [Extra {
            uuid: mob,
            pos: [30.0, 64.0, 0.0],
            dimension: Dimension::Overworld,
            range: 100.0,
        }];
        let sent = locator.sync(&online, &BTreeMap::new(), &Default::default(), &extra);
        assert_eq!(sent.len(), 1);
        let packet = decode(&sent[0].1);
        assert_eq!((packet.operation.0, packet.uuid), (0, mob));
        assert_eq!(packet.data, WaypointData::Position([30, 64, 0]));
        // Out of its own range, or in another dimension, it is removed again.
        let far = [Extra {
            pos: [500.0, 64.0, 0.0],
            ..extra[0].clone()
        }];
        let gone = locator.sync(&online, &BTreeMap::new(), &Default::default(), &far);
        assert_eq!(decode(&gone[0].1).operation.0, 1);
        let other = [Extra {
            dimension: Dimension::Nether,
            ..extra[0].clone()
        }];
        assert!(
            locator
                .sync(&online, &BTreeMap::new(), &Default::default(), &other)
                .is_empty()
        );
    }

    #[test]
    fn only_entities_with_a_raised_transmit_range_transmit() {
        let mob = Uuid::from_u128(0x30b);
        let (idle, steve) = (Uuid::from_u128(0x30c), Uuid::from_u128(1));
        let mut index = super::super::entity_index::EntityIndex::default();
        let zombie = ferrite_data::entity_props::by_name("minecraft:zombie")
            .unwrap()
            .id;
        for uuid in [mob, idle, steve] {
            index.insert(super::super::entity_index::CommandEntity {
                uuid,
                network_id: 1,
                kind: zombie,
                pos: [1.0, 2.0, 3.0],
                yaw: 0.0,
                pitch: 0.0,
                dimension: Dimension::Overworld,
                tags: Default::default(),
                custom_name: None,
                health: None,
                attacker: None,
                owner: None,
                leasher: None,
                target: None,
            });
        }
        let mut attributes = BTreeMap::new();
        let set = |base| super::super::attributes::Stored {
            base: Some(base),
            ..Default::default()
        };
        attributes.insert((mob, "waypoint_transmit_range".to_owned()), set(80.0));
        attributes.insert((idle, "waypoint_transmit_range".to_owned()), set(0.0));
        attributes.insert((steve, "waypoint_transmit_range".to_owned()), set(80.0));
        attributes.insert((mob, "armor".to_owned()), set(5.0));
        let found = non_player_transmitters(&attributes, &index, |uuid| *uuid == steve);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(
            (found[0].uuid, found[0].range, found[0].pos),
            (mob, 80.0, [1.0, 2.0, 3.0])
        );
    }

    #[test]
    fn a_spectator_receiver_ignores_the_ranges() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut online = HashMap::new();
        online.insert(a, player([0.0; 3], Dimension::Overworld));
        online.insert(b, player([50.0, 0.0, 0.0], Dimension::Overworld));
        let mut locator = Locator::default();
        locator.ranges.insert(a, (6e7, 6e7));
        locator.ranges.insert(b, (10.0, 6e7));
        let spectators = std::collections::BTreeSet::from([a]);
        let sent = locator.sync(&online, &BTreeMap::new(), &spectators, &[]);
        assert!(
            sent.iter().any(|(r, _)| *r == a),
            "spectator a sees out-of-range b"
        );
    }

    #[test]
    fn waypoint_modify_style_and_color_reach_the_icon() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut online = HashMap::new();
        online.insert(a, player([0.0; 3], Dimension::Overworld));
        online.insert(b, player([5.0, 0.0, 0.0], Dimension::Overworld));
        let mut locator = Locator::default();
        let mut styles = BTreeMap::new();
        styles.insert(
            b,
            WaypointStyle {
                color: Some("#ff8800".into()),
                style: Some("minecraft:bowtie".into()),
            },
        );
        let sent = locator.sync(&online, &styles, &Default::default(), &[]);
        let packet = decode(&sent.iter().find(|(r, _)| *r == a).unwrap().1);
        assert_eq!(packet.style, "minecraft:bowtie");
        assert_eq!(packet.color, Some(0xff8800));
        assert_eq!(color_of("red"), Some(0xFF5555));
        assert_eq!(color_of("nope"), None);
    }

    #[test]
    fn spectators_do_not_transmit_and_are_removed_when_they_become_one() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut online = HashMap::new();
        online.insert(a, player([0.0; 3], Dimension::Overworld));
        online.insert(b, player([5.0, 0.0, 0.0], Dimension::Overworld));
        let mut locator = Locator::default();
        let styles = BTreeMap::new();
        let none = std::collections::BTreeSet::new();
        assert_eq!(locator.sync(&online, &styles, &none, &[]).len(), 2);
        let spectators = std::collections::BTreeSet::from([b]);
        let after = locator.sync(&online, &styles, &spectators, &[]);
        assert_eq!(after.len(), 1, "only a is told that b is gone");
        assert_eq!(after[0].0, a);
        assert_eq!(decode(&after[0].1).operation.0, 1);
    }

    #[test]
    fn large_servers_take_the_serial_shard_path() {
        let mut online = HashMap::new();
        for i in 0..512u128 {
            online.insert(
                Uuid::from_u128(i + 1),
                player([i as f64 * 3.0, 64.0, 0.0], Dimension::Overworld),
            );
        }
        let mut locator = Locator::default();
        let packets = locator.sync(&online, &BTreeMap::new(), &Default::default(), &[]);
        assert!(!packets.is_empty());
        // A second sync with unmoved players only refreshes epochs.
        assert!(
            locator
                .sync(&online, &BTreeMap::new(), &Default::default(), &[])
                .is_empty()
        );
    }

    #[test]
    fn interleaved_packets_are_grouped_per_receiver() {
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        let packet = |byte: u8| Arc::<[u8]>::from([byte]);
        let batches = group_by_receiver(vec![
            (a, packet(1)),
            (b, packet(2)),
            (a, packet(3)),
            (b, packet(4)),
            (a, packet(5)),
        ]);
        assert_eq!(batches.len(), 2);
        assert_eq!(batches[&a].len(), 3);
        assert_eq!(batches[&b].len(), 2);
        assert_eq!(&*batches[&a][2], &[5]);
    }

    #[test]
    fn crowded_servers_sample_the_locator_less_often() {
        assert_eq!(update_interval(0), 1);
        assert_eq!(update_interval(255), 1);
        assert_eq!(update_interval(256), 2);
        assert_eq!(update_interval(511), 2);
        assert_eq!(update_interval(512), 1);
        assert_eq!(update_interval(2_000), 1);
    }

    /// A source's slot is recycled by the next newcomer; receivers must get the removal for the
    /// old source and a fresh track for the new one, and a receiver that left and came back
    /// (possibly while another one took its place in the shard) must be told everything again.
    #[test]
    fn recycled_source_slots_and_rejoining_receivers_are_resent_correctly() {
        let (a, b, c, d) = (
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
            Uuid::from_u128(4),
        );
        let at = |x: f64| player([x, 64.0, 0.0], Dimension::Overworld);
        let mut online = HashMap::new();
        online.insert(a, at(0.0));
        online.insert(b, at(10.0));
        online.insert(c, at(20.0));
        let mut locator = Locator::default();
        let styles = BTreeMap::new();
        let none = Default::default();
        assert_eq!(locator.sync(&online, &styles, &none, &[]).len(), 6);

        // `c` leaves and `d` joins in the same sync: d reuses c's slot only after this sync.
        online.remove(&c);
        online.insert(d, at(30.0));
        let swap = locator.sync(&online, &styles, &none, &[]);
        let summary = |packets: &[(Uuid, Arc<[u8]>)], receiver: Uuid| {
            let mut ops: Vec<(i32, Uuid)> = packets
                .iter()
                .filter(|(r, _)| *r == receiver)
                .map(|(_, p)| {
                    let w = decode(p);
                    (w.operation.0, w.uuid)
                })
                .collect();
            ops.sort();
            ops
        };
        // a and b: remove c, track d. d: track a, b (nothing to remove).
        assert_eq!(summary(&swap, a), vec![(0, d), (1, c)]);
        assert_eq!(summary(&swap, b), vec![(0, d), (1, c)]);
        assert_eq!(summary(&swap, d), vec![(0, a), (0, b)]);
        assert!(locator.sync(&online, &styles, &none, &[]).is_empty());

        // Another newcomer takes the next free slot while nothing else changes.
        let e = Uuid::from_u128(5);
        online.insert(e, at(40.0));
        let join = locator.sync(&online, &styles, &none, &[]);
        assert_eq!(summary(&join, a), vec![(0, e)]);
        assert_eq!(summary(&join, e).len(), 3);

        // `a` leaves, a same-shard stranger `s` joins in the same sync, then `a` returns.
        online.remove(&a);
        let stranger = (100_u128..)
            .map(Uuid::from_u128)
            .find(|u| shard_of(*u) == shard_of(a))
            .unwrap();
        online.insert(stranger, at(5.0));
        let swap = locator.sync(&online, &styles, &none, &[]);
        assert!(
            swap.iter()
                .any(|(r, p)| { *r == b && decode(p).operation.0 == 1 && decode(p).uuid == a })
        );
        assert_eq!(summary(&swap, stranger).len(), 3);
        online.insert(a, at(0.0));
        let back = locator.sync(&online, &styles, &none, &[]);
        let told: Vec<Uuid> = summary(&back, a).into_iter().map(|(_, u)| u).collect();
        assert_eq!(summary(&back, a).len(), 4, "{told:?}");
        assert!(summary(&back, a).iter().all(|(op, _)| *op == 0));
        assert!(locator.sync(&online, &styles, &none, &[]).is_empty());
    }

    #[test]
    fn azimuth_matches_the_quarter_turn_formula() {
        assert!((azimuth([10.0, 0.0, 0.0], [0.0; 3]) - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert!((azimuth([0.0, 0.0, 10.0], [0.0; 3]) - std::f32::consts::PI).abs() < 1e-6);
        assert!(azimuth([0.0, 0.0, -10.0], [0.0; 3]).abs() < 1e-6);
    }
}
