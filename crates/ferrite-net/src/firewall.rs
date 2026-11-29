//! [PATCH NOTE: PACKET-EXPLOIT-FIREWALL]
//! Inbound network firewall guarding `ferrite-net` before packets reach the game loop:
//! - Rejects NaN / Infinity / extreme out-of-world coordinates (anti-crasher)
//! - Caps single-packet byte length and NBT payload size (anti-book-ban / anti-chunk-ban)
//! - Enforces a zero-allocation per-connection token-bucket packet-rate limiter (anti-flood)

use std::time::Instant;

/// Maximum valid coordinate magnitude (vanilla world border is +-30,000,000).
const MAX_COORD: f64 = 30_000_000.0;
/// Maximum allowed single inbound client packet bytes (2 MiB).
pub const MAX_INBOUND_PACKET_BYTES: usize = 2 * 1024 * 1024;
/// Maximum allowed single inbound NBT payload (e.g. written book / creative slot, 128 KiB).
pub const MAX_INBOUND_NBT_BYTES: usize = 128 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirewallViolation {
    PacketTooLarge,
    NbtPayloadTooLarge,
    InvalidCoordinates,
    PacketFlood,
}

impl std::fmt::Display for FirewallViolation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PacketTooLarge => write!(f, "inbound packet exceeded size limit"),
            Self::NbtPayloadTooLarge => {
                write!(f, "inbound NBT payload exceeded book/chunk-ban limit")
            }
            Self::InvalidCoordinates => write!(f, "invalid NaN/Inf/out-of-bounds coordinates"),
            Self::PacketFlood => write!(f, "inbound packet rate limit exceeded"),
        }
    }
}

/// Validates player/entity coordinates against NaN, Infinity, and out-of-world crash exploits.
#[inline]
pub fn validate_coords(x: f64, y: f64, z: f64) -> Result<(), FirewallViolation> {
    if !x.is_finite()
        || !y.is_finite()
        || !z.is_finite()
        || x.abs() > MAX_COORD
        || z.abs() > MAX_COORD
        || y.abs() > MAX_COORD
    {
        return Err(FirewallViolation::InvalidCoordinates);
    }
    Ok(())
}

/// Validates inbound packet frame and optional NBT payload sizes.
#[inline]
pub fn validate_packet_size(packet_len: usize, nbt_len: usize) -> Result<(), FirewallViolation> {
    if packet_len > MAX_INBOUND_PACKET_BYTES {
        return Err(FirewallViolation::PacketTooLarge);
    }
    if nbt_len > MAX_INBOUND_NBT_BYTES {
        return Err(FirewallViolation::NbtPayloadTooLarge);
    }
    Ok(())
}

/// Lightweight per-connection sliding-window packet flood guard.
pub struct ConnectionFirewall {
    window_start: Instant,
    packets_in_window: u32,
    max_packets_per_sec: u32,
}

impl ConnectionFirewall {
    pub fn new(max_packets_per_sec: u32) -> Self {
        Self {
            window_start: Instant::now(),
            packets_in_window: 0,
            max_packets_per_sec: max_packets_per_sec.max(50),
        }
    }

    /// Records one inbound packet and returns `Err(PacketFlood)` if the connection exceeded its budget.
    #[inline]
    pub fn check_packet(&mut self, packet_len: usize) -> Result<(), FirewallViolation> {
        if packet_len > MAX_INBOUND_PACKET_BYTES {
            return Err(FirewallViolation::PacketTooLarge);
        }
        let now = Instant::now();
        if now.duration_since(self.window_start).as_secs() >= 1 {
            self.window_start = now;
            self.packets_in_window = 0;
        }
        self.packets_in_window += 1;
        if self.packets_in_window > self.max_packets_per_sec {
            return Err(FirewallViolation::PacketFlood);
        }
        Ok(())
    }
}
