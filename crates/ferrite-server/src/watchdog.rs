//! [PATCH NOTE: REGION-WATCHDOG]
//! Background region & coordinator watchdog that detects tick stalls / lag spikes exceeding
//! `spike_threshold_ms` and logs structured diagnostic dumps (region ID, elapsed ms, tick count)
//! without blocking any game thread.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use parking_lot::RwLock;

/// Per-region / coordinator heartbeat tracker.
pub struct Watchdog {
    spike_threshold_ms: u64,
    heartbeats: RwLock<Vec<HeartbeatSlot>>,
}

struct HeartbeatSlot {
    label: String,
    last_tick_start_ms: AtomicU64,
    in_tick: AtomicU64,
    tick_count: AtomicU64,
    spikes_logged: AtomicU64,
}

#[inline]
fn epoch_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

impl Watchdog {
    pub fn new(spike_threshold_ms: u64) -> Arc<Self> {
        Arc::new(Self {
            spike_threshold_ms: spike_threshold_ms.max(25),
            heartbeats: RwLock::new(Vec::new()),
        })
    }

    /// Registers a named tick worker (e.g., `"coordinator"`, `"region-0"`) and returns its slot id.
    pub fn register(&self, label: impl Into<String>) -> usize {
        let mut guard = self.heartbeats.write();
        let id = guard.len();
        guard.push(HeartbeatSlot {
            label: label.into(),
            last_tick_start_ms: AtomicU64::new(epoch_ms()),
            in_tick: AtomicU64::new(0),
            tick_count: AtomicU64::new(0),
            spikes_logged: AtomicU64::new(0),
        });
        id
    }

    #[inline]
    pub fn tick_begin(&self, slot: usize) {
        let guard = self.heartbeats.read();
        if let Some(s) = guard.get(slot) {
            s.last_tick_start_ms.store(epoch_ms(), Ordering::Relaxed);
            s.in_tick.store(1, Ordering::Release);
        }
    }

    #[inline]
    pub fn tick_end(&self, slot: usize) {
        let guard = self.heartbeats.read();
        if let Some(s) = guard.get(slot) {
            s.in_tick.store(0, Ordering::Release);
            s.tick_count.fetch_add(1, Ordering::Relaxed);
            let elapsed = epoch_ms().saturating_sub(s.last_tick_start_ms.load(Ordering::Relaxed));
            if elapsed >= self.spike_threshold_ms {
                let spikes = s.spikes_logged.fetch_add(1, Ordering::Relaxed) + 1;
                tracing::warn!(
                    worker = %s.label,
                    elapsed_ms = elapsed,
                    threshold_ms = self.spike_threshold_ms,
                    total_spikes = spikes,
                    tick = s.tick_count.load(Ordering::Relaxed),
                    "watchdog detected tick lag spike"
                );
            }
        }
    }

    /// Spawns a lightweight background monitor checking for live stalled ticks every 250 ms.
    pub fn spawn_monitor(self: &Arc<Self>) -> tokio::task::JoinHandle<()> {
        let this = Arc::clone(self);
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_millis(250));
            loop {
                interval.tick().await;
                let now = epoch_ms();
                let guard = this.heartbeats.read();
                for s in guard.iter() {
                    if s.in_tick.load(Ordering::Acquire) == 1 {
                        let start = s.last_tick_start_ms.load(Ordering::Relaxed);
                        let elapsed = now.saturating_sub(start);
                        if elapsed >= this.spike_threshold_ms * 4 {
                            tracing::error!(
                                worker = %s.label,
                                stalled_ms = elapsed,
                                tick = s.tick_count.load(Ordering::Relaxed),
                                "watchdog alert: worker tick currently stalled"
                            );
                        }
                    }
                }
            }
        })
    }
}
