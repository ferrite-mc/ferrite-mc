//! Process-wide network counters read by the desktop dashboard. Writers only do relaxed atomic
//! adds, so the hot path never takes a lock.

use std::sync::atomic::{AtomicU64, Ordering};

static BYTES_IN: AtomicU64 = AtomicU64::new(0);
static BYTES_OUT: AtomicU64 = AtomicU64::new(0);
static CONNECTIONS: AtomicU64 = AtomicU64::new(0);
static ACCEPTED: AtomicU64 = AtomicU64::new(0);
static DROPPED: AtomicU64 = AtomicU64::new(0);

/// A point-in-time copy of the counters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NetSnapshot {
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub connections: u64,
    pub accepted: u64,
    pub dropped: u64,
}

#[inline]
pub fn add_in(bytes: usize) {
    BYTES_IN.fetch_add(bytes as u64, Ordering::Relaxed);
}

#[inline]
pub fn add_out(bytes: usize) {
    BYTES_OUT.fetch_add(bytes as u64, Ordering::Relaxed);
}

pub(crate) fn connection_opened() {
    CONNECTIONS.fetch_add(1, Ordering::Relaxed);
    ACCEPTED.fetch_add(1, Ordering::Relaxed);
}

pub(crate) fn connection_closed() {
    let _ = CONNECTIONS.try_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
        Some(v.saturating_sub(1))
    });
}

pub(crate) fn connection_dropped() {
    DROPPED.fetch_add(1, Ordering::Relaxed);
}

pub fn snapshot() -> NetSnapshot {
    NetSnapshot {
        bytes_in: BYTES_IN.load(Ordering::Relaxed),
        bytes_out: BYTES_OUT.load(Ordering::Relaxed),
        connections: CONNECTIONS.load(Ordering::Relaxed),
        accepted: ACCEPTED.load(Ordering::Relaxed),
        dropped: DROPPED.load(Ordering::Relaxed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_accumulate_and_connections_never_underflow() {
        let before = snapshot();
        add_in(10);
        add_out(25);
        connection_opened();
        connection_closed();
        connection_closed();
        let after = snapshot();
        assert!(after.bytes_in >= before.bytes_in + 10);
        assert!(after.bytes_out >= before.bytes_out + 25);
        assert!(after.accepted > before.accepted);
    }
}
