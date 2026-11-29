//! [PATCH NOTE: ASYNC-CHUNK-IO-POOL]
//! Dedicated bounded async chunk disk I/O worker pool so bulk `/pregen` and high-speed
//! exploration write compressed `.mca`/`.fworld` chunk payloads off the region & generator
//! threads with backpressure and clean shutdown drain.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::sync::mpsc;

type IoTask = Box<dyn FnOnce() + Send + 'static>;

/// Bounded multi-worker background I/O pool for chunk persistence.
pub struct ChunkIoPool {
    tx: mpsc::Sender<IoTask>,
    pending: Arc<AtomicUsize>,
}

impl ChunkIoPool {
    /// Spawns `workers` dedicated blocking I/O threads with a bounded `queue_capacity`.
    pub fn spawn(workers: usize, queue_capacity: usize) -> Self {
        let (tx, rx) = mpsc::channel::<IoTask>(queue_capacity.max(64));
        let rx = Arc::new(tokio::sync::Mutex::new(rx));
        let pending = Arc::new(AtomicUsize::new(0));
        let count = workers.clamp(1, 8);
        for idx in 0..count {
            let rx = Arc::clone(&rx);
            let pending = Arc::clone(&pending);
            let _ = std::thread::Builder::new()
                .name(format!("ferrite-chunk-io-{idx}"))
                .spawn(move || {
                    loop {
                        let task = {
                            let mut guard = rx.blocking_lock();
                            guard.blocking_recv()
                        };
                        let Some(job) = task else {
                            break;
                        };
                        job();
                        pending.fetch_sub(1, Ordering::Relaxed);
                    }
                });
        }
        Self { tx, pending }
    }

    /// Submits a chunk disk write closure to the background I/O pool (falls back inline if full).
    pub fn submit(&self, job: impl FnOnce() + Send + 'static) {
        self.pending.fetch_add(1, Ordering::Relaxed);
        if let Err(mpsc::error::TrySendError::Full(returned))
        | Err(mpsc::error::TrySendError::Closed(returned)) = self.tx.try_send(Box::new(job))
        {
            returned();
            self.pending.fetch_sub(1, Ordering::Relaxed);
        }
    }

    /// Number of currently queued or in-flight disk I/O tasks.
    pub fn pending_count(&self) -> usize {
        self.pending.load(Ordering::Relaxed)
    }
}
