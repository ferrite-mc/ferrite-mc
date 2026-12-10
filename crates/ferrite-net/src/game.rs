use ferrite_protocol::{
    Decode, DecodeError, Packet, VarInt, encode_packet,
    packets::{login::Property, play::*},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use tokio::sync::mpsc;
use uuid::Uuid;
/// Messages decoded from a play connection, with no world state in the transport.
#[derive(Debug, Clone)]
pub enum ServerboundPlay {
    PlayerAction(PlayerAction),
    UseItemOn(UseItemOn),
    PlayerCommand(ServerboundPlayerCommand),
    /// Vanilla `ServerboundPlayerInputPacket`: the movement keys currently held.
    PlayerInput(PlayerInput),
    /// Vanilla `ServerboundMoveVehiclePacket`: the vehicle a rider steers moved.
    MoveVehicle(ferrite_protocol::packets::play::ServerboundMoveVehicle),
    /// Vanilla `ServerboundResourcePackPacket`: how the client is doing with a pushed pack.
    ResourcePackResponse(ResourcePackResponse),
    /// Vanilla `ServerboundCookieResponsePacket`: the answer to a cookie request.
    CookieResponse(CookieResponse),
    /// Vanilla `ServerboundCustomPayloadPacket`: a custom channel payload from the client.
    CustomPayload(ServerboundCustomPayload),
    SignUpdate(SignUpdate),
    SetHeldItem(SetHeldItem),
    CreativeSlot(CreativeSlot<ferrite_item::ItemStack>),
    ContainerClick(ContainerClick<ferrite_item::HashedSlot>),
    ContainerClose(i32),
    /// Vanilla `ServerboundContainerButtonClickPacket` (enchant choice, stonecutter recipe).
    ContainerButtonClick(ContainerButtonClick),
    /// Vanilla `ServerboundRenameItemPacket` (anvil).
    RenameItem(RenameItem),
    /// Vanilla `ServerboundPlaceRecipePacket`: fill the crafting grid from the recipe book.
    PlaceRecipe(ferrite_protocol::packets::play::PlaceRecipe),
    /// Vanilla `ServerboundSetBeaconPacket`: the two effects chosen in a beacon screen.
    SetBeacon(SetBeacon),
    /// Vanilla `ServerboundSelectTradePacket`: the offer picked in a merchant screen.
    SelectTrade(SelectTrade),
    Position(MovePosition),
    PositionRotation(MovePositionRotation),
    Rotation(MoveRotation),
    Flags(MoveFlags),
    Confirm(ConfirmTeleport),
    Loaded,
    ChunkBatchReceived(f32),
    /// Boxed: `ServerboundChat` carries the 256-byte signature, which would otherwise dominate
    /// every `GameMessage::Input`.
    Chat(Box<ServerboundChat>),
    ChatAck(ServerboundChatAck),
    ChatCommand(ServerboundChatCommand),
    ChatCommandSigned(ServerboundChatCommandSigned),
    ChatSessionUpdate(ServerboundChatSessionUpdate),
    /// Vanilla `ServerboundClientCommandPacket`: 0 respawns, 1 requests stats.
    ClientCommand(ferrite_protocol::packets::play::ServerboundClientCommand),
    /// Vanilla `ServerboundUseItemPacket`: right-click in the air (eating, throwing, ...).
    UseItem(Box<ferrite_protocol::packets::play::ServerboundUseItem>),
    /// Vanilla `ServerboundAttackPacket`: left-click on an entity.
    Attack(ferrite_protocol::packets::play::ServerboundAttack),
    /// Vanilla `ServerboundInteractPacket`: use or attack an entity at a point in its box.
    Interact(ferrite_protocol::packets::play::ServerboundInteract),
    /// Vanilla `ServerboundSetCommandBlockPacket`: a command block editor's changes.
    SetCommandBlock(ferrite_protocol::packets::play::SetCommandBlock),
    /// Vanilla `ServerboundRecipeBookChangeSettingsPacket`: book type (0 crafting, 1 furnace,
    /// 2 blast furnace, 3 smoker), open, filtering.
    RecipeBookSettings {
        book: i32,
        open: bool,
        filtering: bool,
    },
    /// Vanilla `ServerboundRecipeBookSeenRecipePacket` (id 48): the player looked at the recipe
    /// with this display id, which ends its "new" highlight.
    RecipeSeen {
        display: i32,
    },
    /// Vanilla `ServerboundPunchPacket` (id 46): client arm swing.
    Punch,
    /// Vanilla `ServerboundClientTickEndPacket` (id 13): end of client tick boundary.
    ClientTickEnd,
    /// Vanilla `ServerboundPlayerAbilitiesPacket` (id 40): client flying flag toggle.
    PlayerAbilities(ServerboundPlayerAbilities),
    /// Vanilla `ServerboundChangeGameModePacket` (id 5): quick game mode switcher.
    ChangeGameMode(ServerboundChangeGameMode),
    /// Vanilla `ServerboundPickItemFromBlockPacket` (id 36): Creative pick-block.
    PickItemFromBlock(ServerboundPickItemFromBlock),
    /// Vanilla `ServerboundPickItemFromEntityPacket` (id 37): Creative pick-entity.
    PickItemFromEntity(ServerboundPickItemFromEntity),
    /// Vanilla `ServerboundSelectBundleItemPacket` (id 3): selected item inside a bundle.
    BundleItemSelected(ServerboundBundleItemSelected),
    /// Vanilla `ServerboundEditBookPacket` (id 24): edited or signed writable book.
    EditBook(Box<ServerboundEditBook>),
    /// Vanilla `ServerboundClientInformationPacket` (id 14, play state): updated settings.
    ClientInfo(Box<ServerboundClientInfoPlay>),
    /// Vanilla `ServerboundSetJigsawBlockPacket` (id 59): creative jigsaw configuration.
    SetJigsawBlock(Box<ServerboundSetJigsawBlock>),
    /// Vanilla `ServerboundChangeDifficultyPacket` (id 4).
    ChangeDifficulty(ServerboundChangeDifficulty),
    /// Vanilla `ServerboundCommandSuggestionPacket` (id 15): tab-completion request.
    CommandSuggestion(ServerboundCommandSuggestion),
    /// Vanilla `ServerboundContainerSlotStateChangedPacket` (id 20): crafter slot toggle.
    ContainerSlotStateChanged(ServerboundContainerSlotStateChanged),
    /// Vanilla `ServerboundLockDifficultyPacket` (id 29).
    LockDifficulty(ServerboundLockDifficulty),
    /// Vanilla `ServerboundPaddleBoatPacket` (id 35).
    PaddleBoat(ServerboundPaddleBoat),
    /// Vanilla `ServerboundTeleportToEntityPacket` (id 64): spectator teleport.
    TeleportToEntity(ServerboundTeleportToEntity),
    /// Vanilla `ServerboundPingRequestPacket` (id 38).
    PingRequest(PlayPingRequest),
    /// Vanilla `ServerboundPongPacket` (id 45).
    Pong(ServerboundPong),
    /// Vanilla `ServerboundSetGameRulePacket` (id 58).
    SetGameRule(SetGameRule),
}
/// `(id, name, spawn, seed)` of the opened world; the seed is the effective one, which for an
/// existing world is the seed stored on disk rather than the requested one.
pub type RuntimeWorldCreateResult = Result<(Uuid, String, [i32; 3], i64, String), String>;

pub enum GameMessage {
    Joined {
        session: u64,
        uuid: Uuid,
        name: String,
        properties: Vec<Property>,
        /// The forwarded address behind a proxy, otherwise the peer's address.
        address: Option<std::net::IpAddr>,
        dimension_type: i32,
        biome: i32,
        view_distance: u8,
        online_mode: bool,
        /// Whether the client must prove chat messages with profile-key signatures
        /// (`enforce-secure-profile` on an authenticated server).
        secure_chat: bool,
        /// The registry id of `minecraft:chat` in the synchronized `chat_type` registry.
        chat_type: i32,
        /// Client chat visibility: 0 = shown, 1 = commands only, 2 = hidden.
        chat_visibility: u8,
        max_players: u32,
        outbound: OutboundSender,
    },
    Input {
        session: u64,
        uuid: Uuid,
        packet: ServerboundPlay,
    },
    Left {
        session: u64,
        uuid: Uuid,
    },
    Console {
        command: String,
        complete: tokio::sync::oneshot::Sender<Result<bool, String>>,
    },
    CreateRuntimeWorld {
        name: String,
        dimension: String,
        spawn: [i32; 3],
        seed: i64,
        complete: tokio::sync::oneshot::Sender<RuntimeWorldCreateResult>,
    },
    UnloadRuntimeWorld {
        id: Uuid,
        save: bool,
        complete: tokio::sync::oneshot::Sender<Result<bool, String>>,
    },
    Shutdown {
        complete: tokio::sync::oneshot::Sender<Result<(), String>>,
    },
}
/// A packet is already encoded (or `Arc`-shared when one encoding goes to many players);
/// compression and encryption happen later, in the connection's writer task.
/// Pre-encoded and pre-compressed wire frame shared across multi-viewer broadcasts so `N`
/// recipients reuse one zlib compression pass instead of re-compressing per socket.
#[derive(Debug, Clone)]
pub struct SharedFrame {
    pub raw: Arc<[u8]>,
    pub framed: Arc<[u8]>,
    pub threshold: Option<usize>,
    pub level: u32,
    pub skip_incompressible: bool,
}

#[derive(Debug, Clone)]
pub enum Outbound {
    Packet(Arc<[u8]>),
    /// Several encoded packets queued as one channel message. The tracker produces a batch per
    /// viewer, so a crowded region does not pay one channel send per entity per player.
    Batch(Vec<Arc<[u8]>>),
    /// Wire-framed & compressed once for broadcast fan-out; connections matching `(threshold,
    /// level, skip_incompressible)` write `framed` directly without re-running `libdeflate`.
    SharedFrame(Arc<SharedFrame>),
    /// Multiple pre-compressed [`SharedFrame`]s queued as one channel message.
    /// [PATCH NOTE] Eliminates per-target `Budget` atomic `fetch_add` and `mpsc` heap-node pushes
    /// during crowded fan-out (e.g. 800-bot `GlobalRegion::tick` drops ~400k sends/tick to 800/tick).
    SharedBatch(Vec<Arc<SharedFrame>>),
    /// Pre-framed wire bytes already concatenated for the server's compression config.
    /// Eliminates per-frame `Arc<SharedFrame>` atomic refcount contention across worker threads
    /// during crowded fan-out and lets the writer flush the entire batch in one slice copy.
    FramedBytes(Vec<u8>),
    /// Zero-copy shared pre-framed wire bytes for crowded broadcast fan-out.
    SharedFramedBytes(Arc<[u8]>),
    Disconnect(String),
    /// Sentinel queued when the byte budget overflows, so the writer wakes on the queue itself
    /// instead of a second `watch` channel (and its per-wait waker registration).
    Overflow,
}
impl Outbound {
    /// Returns the uncompressed packet body bytes regardless of whether this message carries a
    /// pre-compressed wire frame. A batch has no single body, so it returns `None`.
    pub fn raw_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Packet(body) => Some(body),
            Self::Batch(_) => None,
            Self::SharedFrame(shared) => Some(&shared.raw),
            Self::SharedBatch(_) => None,
            Self::FramedBytes(_) | Self::SharedFramedBytes(_) => None,
            Self::Disconnect(_) | Self::Overflow => None,
        }
    }
}
thread_local! {
    static PACKET_SCRATCH: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn encode_packet_arc<P: Packet>(p: &P) -> Arc<[u8]> {
    PACKET_SCRATCH.with(|cell| {
        if let Ok(mut bytes) = cell.try_borrow_mut() {
            bytes.clear();
            encode_packet(p, &mut bytes);
            Arc::from(bytes.as_slice())
        } else {
            let mut bytes = Vec::new();
            encode_packet(p, &mut bytes);
            bytes.into()
        }
    })
}

pub fn packet<P: Packet>(p: &P) -> Outbound {
    Outbound::Packet(encode_packet_arc(p))
}
/// Encodes and compresses `raw` once with `encoder` into an `Arc<SharedFrame>`.
pub fn shared_frame_arc(
    encoder: &ferrite_protocol::FrameEncoder,
    raw: Arc<[u8]>,
) -> Arc<SharedFrame> {
    let framed: Arc<[u8]> = encoder.encode_to_arc(&raw);
    let (threshold, level, skip_incompressible) = encoder.compression_config();
    Arc::new(SharedFrame {
        raw,
        framed,
        threshold,
        level,
        skip_incompressible,
    })
}
/// Encodes and compresses `raw` once with `encoder` into an [`Outbound::SharedFrame`].
pub fn shared_frame(encoder: &ferrite_protocol::FrameEncoder, raw: Arc<[u8]>) -> Outbound {
    Outbound::SharedFrame(shared_frame_arc(encoder, raw))
}
/// Encodes and compresses packet `p` once with `encoder` for multi-viewer fan-out.
pub fn shared_packet<P: Packet>(encoder: &ferrite_protocol::FrameEncoder, p: &P) -> Outbound {
    shared_frame(encoder, encode_packet_arc(p))
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendError {
    /// The connection's byte budget is exhausted; the client is being disconnected.
    Full,
    /// The writer task has already stopped.
    Closed,
}
#[repr(align(64))]
#[derive(Debug)]
struct PaddedAtomicUsize(AtomicUsize);

#[repr(align(64))]
#[derive(Debug)]
struct PaddedAtomicBool(AtomicBool);

/// Bytes-based budget shared by the game side (producer) and the writer task (consumer).
/// Producer/consumer atomics sit on separate 64-byte cache lines to avoid false sharing.
#[derive(Debug)]
struct Budget {
    limit: usize,
    bytes: PaddedAtomicUsize,
    overflow: PaddedAtomicBool,
}
impl Budget {
    fn mark_overflow(&self) -> bool {
        !self.overflow.0.swap(true, Ordering::AcqRel)
    }
    fn release(&self, size: usize) {
        self.bytes.0.fetch_sub(size, Ordering::AcqRel);
    }
    fn overflowed(&self) -> bool {
        self.overflow.0.load(Ordering::Acquire)
    }
}
/// Per-connection outbound queue. `send` never blocks: ticks push bytes and move on, and a
/// client that stops reading gets its queue capped instead of growing without bound.
#[derive(Debug, Clone)]
pub struct OutboundSender {
    tx: mpsc::UnboundedSender<Outbound>,
    budget: Arc<Budget>,
}
/// Receiving end owned by the connection's writer task.
#[derive(Debug)]
pub struct OutboundReceiver {
    rx: mpsc::UnboundedReceiver<Outbound>,
    budget: Arc<Budget>,
}
impl OutboundSender {
    /// `limit` is the maximum number of still-uncompressed packet bytes queued for this
    /// connection.
    pub fn channel(limit: usize) -> (Self, OutboundReceiver) {
        let (tx, rx) = mpsc::unbounded_channel();
        let budget = Arc::new(Budget {
            limit,
            bytes: PaddedAtomicUsize(AtomicUsize::new(0)),
            overflow: PaddedAtomicBool(AtomicBool::new(false)),
        });
        (
            Self {
                tx,
                budget: budget.clone(),
            },
            OutboundReceiver { rx, budget },
        )
    }
    /// Queue a packet without blocking. A full queue latches the connection into the
    /// "Timed out" path and drops this packet.
    pub fn send(&self, msg: Outbound) -> Result<(), SendError> {
        if self.budget.overflowed() {
            return Err(SendError::Closed);
        }
        let size = match &msg {
            Outbound::Packet(body) => body.len(),
            Outbound::Batch(packets) => packets.iter().map(|body| body.len()).sum(),
            Outbound::SharedFrame(shared) => shared.raw.len(),
            Outbound::SharedBatch(frames) => frames.iter().map(|f| f.raw.len()).sum(),
            Outbound::FramedBytes(bytes) => bytes.len(),
            Outbound::SharedFramedBytes(bytes) => bytes.len(),
            Outbound::Disconnect(_) | Outbound::Overflow => 0,
        };
        let previous = self.budget.bytes.0.fetch_add(size, Ordering::AcqRel);
        if previous + size > self.budget.limit {
            self.budget.bytes.0.fetch_sub(size, Ordering::AcqRel);
            if self.budget.mark_overflow() {
                // Wake the writer through the queue it already awaits; the sentinel carries no
                // bytes, so it never affects the budget accounting.
                let _ = self.tx.send(Outbound::Overflow);
            }
            return Err(SendError::Full);
        }
        if self.tx.send(msg).is_err() {
            self.budget.bytes.0.fetch_sub(size, Ordering::AcqRel);
            return Err(SendError::Closed);
        }
        Ok(())
    }
    pub fn is_overflowed(&self) -> bool {
        self.budget.overflowed()
    }
}
/// One step of the writer task: a queued packet, a latched overflow, or a closed queue.
#[derive(Debug)]
pub enum Incoming {
    Message(Outbound),
    Overflow,
    Closed,
}
impl OutboundReceiver {
    pub async fn recv(&mut self) -> Option<Outbound> {
        let msg = self.rx.recv().await?;
        if matches!(msg, Outbound::Overflow) {
            return None;
        }
        self.release(&msg);
        Some(msg)
    }
    pub fn try_recv(&mut self) -> Option<Outbound> {
        let msg = self.rx.try_recv().ok()?;
        if matches!(msg, Outbound::Overflow) {
            return None;
        }
        self.release(&msg);
        Some(msg)
    }
    fn release(&self, msg: &Outbound) {
        match msg {
            Outbound::Packet(body) => self.budget.release(body.len()),
            Outbound::Batch(packets) => {
                self.budget
                    .release(packets.iter().map(|body| body.len()).sum());
            }
            Outbound::SharedFrame(shared) => self.budget.release(shared.raw.len()),
            Outbound::SharedBatch(frames) => {
                self.budget
                    .release(frames.iter().map(|f| f.raw.len()).sum());
            }
            Outbound::FramedBytes(bytes) => self.budget.release(bytes.len()),
            Outbound::SharedFramedBytes(bytes) => self.budget.release(bytes.len()),
            Outbound::Disconnect(_) | Outbound::Overflow => {}
        }
    }
    /// Wait for the next packet. Cancel-safe: used directly inside the writer's `select!`.
    /// A latched overflow wakes `next` even when packets are still queued, so the writer can
    /// drop the backlog and deliver the disconnect promptly.
    pub async fn next(&mut self) -> Incoming {
        if self.budget.overflowed() {
            return Incoming::Overflow;
        }
        if let Ok(msg) = self.rx.try_recv() {
            if matches!(msg, Outbound::Overflow) {
                return Incoming::Overflow;
            }
            self.release(&msg);
            return Incoming::Message(msg);
        }
        match self.rx.recv().await {
            Some(Outbound::Overflow) => Incoming::Overflow,
            Some(msg) => {
                self.release(&msg);
                Incoming::Message(msg)
            }
            // All senders are gone and the queue is empty.
            None => Incoming::Closed,
        }
    }
    pub fn overflowed(&self) -> bool {
        self.budget.overflowed()
    }
    /// Drop every queued packet and refund its budget. Used once the connection is closing.
    pub fn discard(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            self.release(&msg);
        }
    }
}
pub fn decode_play(data: &[u8]) -> Result<Option<ServerboundPlay>, DecodeError> {
    let mut b = data;
    let id = VarInt::decode(&mut b)?.0;
    Ok(match id {
        0 => Some(ServerboundPlay::Confirm(ConfirmTeleport::decode(&mut b)?)),
        6 => Some(ServerboundPlay::ChatAck(ServerboundChatAck::decode(
            &mut b,
        )?)),
        47 => Some(ServerboundPlay::RecipeBookSettings {
            book: VarInt::decode(&mut b)?.0,
            open: bool::decode(&mut b)?,
            filtering: bool::decode(&mut b)?,
        }),
        48 => Some(ServerboundPlay::RecipeSeen {
            display: VarInt::decode(&mut b)?.0,
        }),
        7 => Some(ServerboundPlay::ChatCommand(
            ServerboundChatCommand::decode(&mut b)?,
        )),
        8 => Some(ServerboundPlay::ChatCommandSigned(
            ServerboundChatCommandSigned::decode(&mut b)?,
        )),
        9 => Some(ServerboundPlay::Chat(Box::new(ServerboundChat::decode(
            &mut b,
        )?))),
        10 => Some(ServerboundPlay::ChatSessionUpdate(
            ServerboundChatSessionUpdate::decode(&mut b)?,
        )),
        11 => Some(ServerboundPlay::ChunkBatchReceived(
            ChunkBatchReceived::decode(&mut b)?.chunks_per_tick,
        )),
        30 => Some(ServerboundPlay::Position(MovePosition::decode(&mut b)?)),
        31 => Some(ServerboundPlay::PositionRotation(
            MovePositionRotation::decode(&mut b)?,
        )),
        32 => Some(ServerboundPlay::Rotation(MoveRotation::decode(&mut b)?)),
        33 => Some(ServerboundPlay::Flags(MoveFlags::decode(&mut b)?)),
        18 => Some(ServerboundPlay::ContainerClick(ContainerClick::decode(
            &mut b,
        )?)),
        17 => Some(ServerboundPlay::ContainerButtonClick(
            ContainerButtonClick::decode(&mut b)?,
        )),
        19 => Some(ServerboundPlay::ContainerClose(
            ServerboundContainerClose::decode(&mut b)?.window.0,
        )),
        1 => Some(ServerboundPlay::Attack(
            ferrite_protocol::packets::play::ServerboundAttack::decode(&mut b)?,
        )),
        26 => Some(ServerboundPlay::Interact(
            ferrite_protocol::packets::play::ServerboundInteract::decode(&mut b)?,
        )),
        49 => Some(ServerboundPlay::RenameItem(RenameItem::decode(&mut b)?)),
        39 => Some(ServerboundPlay::PlaceRecipe(
            ferrite_protocol::packets::play::PlaceRecipe::decode(&mut b)?,
        )),
        53 => Some(ServerboundPlay::SetBeacon(SetBeacon::decode(&mut b)?)),
        52 => Some(ServerboundPlay::SelectTrade(SelectTrade::decode(&mut b)?)),
        41 => Some(ServerboundPlay::PlayerAction(PlayerAction::decode(&mut b)?)),
        43 => Some(ServerboundPlay::PlayerInput(PlayerInput::decode(&mut b)?)),
        34 => Some(ServerboundPlay::MoveVehicle(
            ferrite_protocol::packets::play::ServerboundMoveVehicle::decode(&mut b)?,
        )),
        21 => Some(ServerboundPlay::CookieResponse(CookieResponse::decode(
            &mut b,
        )?)),
        22 => Some(ServerboundPlay::CustomPayload(
            ServerboundCustomPayload::decode(&mut b)?,
        )),
        50 => Some(ServerboundPlay::ResourcePackResponse(
            ResourcePackResponse::decode(&mut b)?,
        )),
        42 => Some(ServerboundPlay::PlayerCommand(
            ServerboundPlayerCommand::decode(&mut b)?,
        )),
        62 => Some(ServerboundPlay::SignUpdate(SignUpdate::decode(&mut b)?)),
        54 => Some(ServerboundPlay::SetHeldItem(SetHeldItem::decode(&mut b)?)),
        55 => Some(ServerboundPlay::SetCommandBlock(
            ferrite_protocol::packets::play::SetCommandBlock::decode(&mut b)?,
        )),
        57 => Some(ServerboundPlay::CreativeSlot(CreativeSlot::decode(&mut b)?)),
        66 => Some(ServerboundPlay::UseItemOn(UseItemOn::decode(&mut b)?)),
        67 => Some(ServerboundPlay::UseItem(Box::new(
            ferrite_protocol::packets::play::ServerboundUseItem::decode(&mut b)?,
        ))),
        12 => Some(ServerboundPlay::ClientCommand(
            ferrite_protocol::packets::play::ServerboundClientCommand::decode(&mut b)?,
        )),
        44 => {
            PlayerLoaded::decode(&mut b)?;
            Some(ServerboundPlay::Loaded)
        }
        3 => Some(ServerboundPlay::BundleItemSelected(
            ServerboundBundleItemSelected::decode(&mut b)?,
        )),
        5 => Some(ServerboundPlay::ChangeGameMode(
            ServerboundChangeGameMode::decode(&mut b)?,
        )),
        13 => {
            ServerboundClientTickEnd::decode(&mut b)?;
            Some(ServerboundPlay::ClientTickEnd)
        }
        14 => Some(ServerboundPlay::ClientInfo(Box::new(
            ServerboundClientInfoPlay::decode(&mut b)?,
        ))),
        24 => Some(ServerboundPlay::EditBook(Box::new(
            ServerboundEditBook::decode(&mut b)?,
        ))),
        36 => Some(ServerboundPlay::PickItemFromBlock(
            ServerboundPickItemFromBlock::decode(&mut b)?,
        )),
        37 => Some(ServerboundPlay::PickItemFromEntity(
            ServerboundPickItemFromEntity::decode(&mut b)?,
        )),
        40 => Some(ServerboundPlay::PlayerAbilities(
            ServerboundPlayerAbilities::decode(&mut b)?,
        )),
        46 => {
            ServerboundPunch::decode(&mut b)?;
            Some(ServerboundPlay::Punch)
        }
        59 => Some(ServerboundPlay::SetJigsawBlock(Box::new(
            ServerboundSetJigsawBlock::decode(&mut b)?,
        ))),
        4 => Some(ServerboundPlay::ChangeDifficulty(
            ServerboundChangeDifficulty::decode(&mut b)?,
        )),
        15 => Some(ServerboundPlay::CommandSuggestion(
            ServerboundCommandSuggestion::decode(&mut b)?,
        )),
        20 => Some(ServerboundPlay::ContainerSlotStateChanged(
            ServerboundContainerSlotStateChanged::decode(&mut b)?,
        )),
        29 => Some(ServerboundPlay::LockDifficulty(
            ServerboundLockDifficulty::decode(&mut b)?,
        )),
        35 => Some(ServerboundPlay::PaddleBoat(ServerboundPaddleBoat::decode(
            &mut b,
        )?)),
        38 => Some(ServerboundPlay::PingRequest(PlayPingRequest::decode(
            &mut b,
        )?)),
        45 => Some(ServerboundPlay::Pong(ServerboundPong::decode(&mut b)?)),
        58 => Some(ServerboundPlay::SetGameRule(SetGameRule::decode(&mut b)?)),
        64 => Some(ServerboundPlay::TeleportToEntity(
            ServerboundTeleportToEntity::decode(&mut b)?,
        )),
        _ => None,
    })
}

#[cfg(test)]
mod recipe_book_tests {
    use super::*;
    #[test]
    fn seen_recipe_decodes_the_display_id() {
        // Display id 300 is the VarInt `ac 02`.
        let packet = decode_play(&[48, 0xac, 0x02]).unwrap().unwrap();
        assert!(matches!(
            packet,
            ServerboundPlay::RecipeSeen { display: 300 }
        ));
        assert!(decode_play(&[48]).is_err());
    }

    #[test]
    fn change_settings_decodes() {
        let packet = decode_play(&[47, 2, 1, 0]).unwrap().unwrap();
        assert!(matches!(
            packet,
            ServerboundPlay::RecipeBookSettings {
                book: 2,
                open: true,
                filtering: false
            }
        ));
    }
}
#[cfg(test)]
mod queue_tests {
    use super::*;

    #[tokio::test]
    async fn a_batch_is_one_message_and_releases_its_full_byte_budget() {
        let (tx, mut rx) = OutboundSender::channel(10);
        let batch = Outbound::Batch(vec![
            Arc::from([1u8, 2, 3].as_slice()),
            Arc::from([4u8, 5].as_slice()),
        ]);
        tx.send(batch).unwrap();
        let received = rx.recv().await.unwrap();
        let Outbound::Batch(packets) = received else {
            panic!("expected a batch");
        };
        assert_eq!(packets.len(), 2);
        assert_eq!(&*packets[0], &[1, 2, 3]);
        assert_eq!(&*packets[1], &[4, 5]);
        // The whole batch's five bytes were refunded when the writer took it.
        tx.send(Outbound::Packet(Arc::from([6u8; 5].as_slice())))
            .unwrap();
    }

    #[tokio::test]
    async fn a_shared_batch_is_one_message_and_releases_its_full_byte_budget() {
        let frame = |raw: &[u8]| {
            Arc::new(SharedFrame {
                raw: Arc::from(raw),
                framed: Arc::from(raw),
                threshold: None,
                level: 0,
                skip_incompressible: false,
            })
        };
        let (tx, mut rx) = OutboundSender::channel(10);
        tx.send(Outbound::SharedBatch(vec![
            frame(&[1, 2, 3]),
            frame(&[4, 5]),
        ]))
        .unwrap();
        let Outbound::SharedBatch(frames) = rx.recv().await.unwrap() else {
            panic!("expected a shared batch");
        };
        assert_eq!(frames.len(), 2);
        assert_eq!(&*frames[1].raw, &[4, 5]);
        tx.send(Outbound::Packet(Arc::from([6u8; 5].as_slice())))
            .unwrap();
    }

    #[tokio::test]
    async fn queue_rejects_when_byte_budget_is_exhausted() {
        let (tx, mut rx) = OutboundSender::channel(8);
        let packet = || Outbound::Packet(Arc::from([0u8; 4].as_slice()));
        tx.send(packet()).unwrap();
        tx.send(packet()).unwrap();
        assert_eq!(tx.send(packet()).unwrap_err(), SendError::Full);
        assert!(rx.overflowed());
        let incoming = tokio::time::timeout(std::time::Duration::from_secs(1), rx.next())
            .await
            .expect("overflow must wake the writer");
        assert!(matches!(incoming, Incoming::Overflow));
        // Overflow is latched: the connection is being torn down, so later packets are dropped.
        assert_eq!(tx.send(packet()).unwrap_err(), SendError::Closed);
        let first = rx.recv().await.unwrap();
        assert!(matches!(first, Outbound::Packet(_)));
        rx.discard();
    }
}
#[cfg(test)]
mod interaction_tests {
    use super::*;
    #[test]
    fn routes_interaction_packets() {
        let mut bytes = Vec::new();
        encode_packet(
            &PlayerAction {
                status: VarInt(0),
                location: 0,
                face: 1,
                sequence: VarInt(3),
            },
            &mut bytes,
        );
        assert!(matches!(
            decode_play(&bytes).unwrap(),
            Some(ServerboundPlay::PlayerAction(_))
        ));
    }
    #[test]
    fn routes_survival_input_packets() {
        use ferrite_protocol::packets::play::{
            ServerboundClientCommand, ServerboundPlayerCommand, ServerboundUseItem,
        };
        let mut bytes = Vec::new();
        encode_packet(&ServerboundClientCommand { action: VarInt(0) }, &mut bytes);
        assert!(matches!(
            decode_play(&bytes).unwrap(),
            Some(ServerboundPlay::ClientCommand(ServerboundClientCommand {
                action: VarInt(0)
            }))
        ));
        let mut bytes = Vec::new();
        encode_packet(
            &ServerboundUseItem {
                hand: VarInt(0),
                sequence: VarInt(7),
                yaw: 0.0,
                pitch: 0.0,
            },
            &mut bytes,
        );
        assert!(matches!(
            decode_play(&bytes).unwrap(),
            Some(ServerboundPlay::UseItem(_))
        ));
        let mut bytes = Vec::new();
        encode_packet(
            &ServerboundPlayerCommand {
                entity_id: VarInt(3),
                action: VarInt(3),
                data: VarInt(0),
            },
            &mut bytes,
        );
        assert!(matches!(
            decode_play(&bytes).unwrap(),
            Some(ServerboundPlay::PlayerCommand(_))
        ));
    }

    #[test]
    fn routes_signed_chat_and_acknowledgements() {
        use ferrite_protocol::packets::play::{LastSeenUpdate, MessageSignature};
        let mut bytes = Vec::new();
        encode_packet(
            &ServerboundChat {
                message: "hello".into(),
                timestamp: 1,
                salt: 2,
                signature: Some(MessageSignature([7; 256])),
                last_seen: LastSeenUpdate::new(0, &[1], 0),
            },
            &mut bytes,
        );
        let Some(ServerboundPlay::Chat(chat)) = decode_play(&bytes).unwrap() else {
            panic!("expected chat");
        };
        assert_eq!(chat.message, "hello");
        assert!(chat.signature.is_some());

        let mut bytes = Vec::new();
        encode_packet(&ServerboundChatAck { offset: VarInt(4) }, &mut bytes);
        assert!(matches!(
            decode_play(&bytes).unwrap(),
            Some(ServerboundPlay::ChatAck(ServerboundChatAck {
                offset: VarInt(4)
            }))
        ));

        bytes.clear();
        encode_packet(&PlayPingRequest { time: 42_000 }, &mut bytes);
        assert!(matches!(
            decode_play(&bytes).unwrap(),
            Some(ServerboundPlay::PingRequest(PlayPingRequest {
                time: 42_000
            }))
        ));

        bytes.clear();
        encode_packet(&ServerboundPong { id: 9 }, &mut bytes);
        assert!(matches!(
            decode_play(&bytes).unwrap(),
            Some(ServerboundPlay::Pong(ServerboundPong { id: 9 }))
        ));

        bytes.clear();
        encode_packet(
            &SetGameRule {
                entries: vec![("minecraft:keep_inventory".into(), "true".into())],
            },
            &mut bytes,
        );
        assert!(matches!(
            decode_play(&bytes).unwrap(),
            Some(ServerboundPlay::SetGameRule(SetGameRule { entries }))
                if entries == vec![("minecraft:keep_inventory".to_owned(), "true".to_owned())]
        ));
    }
}
