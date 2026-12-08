//! Live TPS/MSPT numbers for the dashboard and an optional Prometheus `/metrics` endpoint.
//!
//! The running world publishes its [`Profiler`](crate::game::profile::Profiler) here; readers
//! never touch the game loop.

use crate::game::profile::Profiler;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Instant;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

static CURRENT: Mutex<Option<Weak<Profiler>>> = Mutex::new(None);
static STARTED: Mutex<Option<Instant>> = Mutex::new(None);
static CPU_SAMPLE: Mutex<Option<(Instant, u64)>> = Mutex::new(None);

/// Makes `profiler` the source of the published metrics (the latest world wins).
pub fn publish(profiler: &Arc<Profiler>) {
    if let Ok(mut current) = CURRENT.lock() {
        *current = Some(Arc::downgrade(profiler));
    }
    if let Ok(mut started) = STARTED.lock() {
        if started.is_none() {
            *started = Some(Instant::now());
        }
    }
}

fn current() -> Option<Arc<Profiler>> {
    CURRENT.lock().ok()?.as_ref()?.upgrade()
}

/// `(tps over 5s, mean mspt over 10s)` of the running world, for the dashboard chip.
pub fn snapshot() -> Option<(f64, f64)> {
    let profiler = current()?;
    let monitor = profiler.monitor();
    Some((monitor.tps().last_5s, monitor.mspt().last_10s.avg))
}

static CHUNKS_GENERATED: AtomicU64 = AtomicU64::new(0);
static CHUNK_GEN_NANOS: AtomicU64 = AtomicU64::new(0);
static CHUNK_GEN_LAST_NANOS: AtomicU64 = AtomicU64::new(0);
static CHUNK_GEN_MAX_NANOS: AtomicU64 = AtomicU64::new(0);

/// Records one freshly generated chunk's wall time (called by the chunk workers).
pub fn record_chunk_gen(elapsed: std::time::Duration) {
    let nanos = u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX);
    CHUNKS_GENERATED.fetch_add(1, Ordering::Relaxed);
    CHUNK_GEN_NANOS.fetch_add(nanos, Ordering::Relaxed);
    CHUNK_GEN_LAST_NANOS.store(nanos, Ordering::Relaxed);
    CHUNK_GEN_MAX_NANOS.fetch_max(nanos, Ordering::Relaxed);
}

/// Everything the desktop dashboard graphs, sampled once per call.
#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dashboard {
    pub running: bool,
    pub tps_5s: f64,
    pub tps_1m: f64,
    pub tps_5m: f64,
    pub mspt_avg: f64,
    pub mspt_p50: f64,
    pub mspt_p95: f64,
    pub mspt_p99: f64,
    pub mspt_max: f64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub connections: u64,
    pub accepted: u64,
    pub dropped: u64,
    pub chunks_generated: u64,
    pub chunk_gen_total_ms: f64,
    pub chunk_gen_last_ms: f64,
    pub chunk_gen_max_ms: f64,
    /// Process-level telemetry, so the dashboard can distinguish a slow tick from
    /// a machine that is out of memory or CPU.
    pub uptime_secs: u64,
    pub rss_mb: f64,
    pub cpu_pct: f64,
    pub threads: u64,
    /// Slowest tick scopes by self time, refreshed at the dashboard cadence.
    pub stage_rows: Vec<StageMetric>,
}

/// One row of the live tick-scope breakdown.
#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StageMetric {
    pub name: String,
    pub self_ms: f64,
    pub calls: u64,
    pub pct_of_tick: f64,
}

pub fn dashboard() -> Dashboard {
    let net = ferrite_net::stats::snapshot();
    let now = Instant::now();
    let (rss_bytes, cpu_100ns) = process_usage();
    let cpu_pct = {
        let mut sample = CPU_SAMPLE.lock().unwrap_or_else(|e| e.into_inner());
        let pct = sample
            .map(|(at, previous)| {
                let elapsed = now.duration_since(at).as_secs_f64();
                if elapsed <= 0.0 {
                    0.0
                } else {
                    (cpu_100ns.saturating_sub(previous) as f64 / 10_000_000.0 / elapsed) * 100.0
                }
            })
            .unwrap_or(0.0);
        *sample = Some((now, cpu_100ns));
        pct
    };
    let uptime_secs = STARTED
        .lock()
        .ok()
        .and_then(|started| *started)
        .map(|started| started.elapsed().as_secs())
        .unwrap_or(0);
    let mut out = Dashboard {
        uptime_secs,
        rss_mb: rss_bytes as f64 / 1_048_576.0,
        cpu_pct,
        threads: thread_count(),
        bytes_in: net.bytes_in,
        bytes_out: net.bytes_out,
        connections: net.connections,
        accepted: net.accepted,
        dropped: net.dropped,
        chunks_generated: CHUNKS_GENERATED.load(Ordering::Relaxed),
        chunk_gen_total_ms: CHUNK_GEN_NANOS.load(Ordering::Relaxed) as f64 / 1.0e6,
        chunk_gen_last_ms: CHUNK_GEN_LAST_NANOS.load(Ordering::Relaxed) as f64 / 1.0e6,
        chunk_gen_max_ms: CHUNK_GEN_MAX_NANOS.load(Ordering::Relaxed) as f64 / 1.0e6,
        ..Dashboard::default()
    };
    if let Some(profiler) = current() {
        let monitor = profiler.monitor();
        let tps = monitor.tps();
        let mspt = monitor.mspt().last_10s;
        out.running = true;
        out.tps_5s = tps.last_5s;
        out.tps_1m = tps.last_1m;
        out.tps_5m = tps.last_5m;
        out.mspt_avg = mspt.avg;
        out.mspt_p50 = mspt.p50;
        out.mspt_p95 = mspt.p95;
        out.mspt_p99 = mspt.p99;
        out.mspt_max = mspt.max;
        let report = profiler.timings().report_all(50.0);
        out.stage_rows = report
            .rows
            .into_iter()
            .filter(|row| row.self_ms >= 0.05)
            .map(|row| StageMetric {
                name: row.path,
                self_ms: row.self_ms,
                calls: row.calls,
                pct_of_tick: row.pct_of_tick,
            })
            .collect();
        out.stage_rows
            .sort_by(|left, right| right.self_ms.total_cmp(&left.self_ms));
        out.stage_rows.truncate(10);
    }
    out
}

/// Resident set size in bytes and CPU time in 100 ns units.
#[cfg(windows)]
fn process_usage() -> (u64, u64) {
    #[repr(C)]
    struct Memory {
        cb: u32,
        page_faults: u32,
        peak_working_set: usize,
        working_set: usize,
        quota_peak_paged: usize,
        quota_paged: usize,
        quota_peak_nonpaged: usize,
        quota_nonpaged: usize,
        pagefile: usize,
        peak_pagefile: usize,
    }
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn GetProcessTimes(
            p: *mut std::ffi::c_void,
            created: *mut FileTime,
            exited: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
    }
    #[link(name = "psapi")]
    unsafe extern "system" {
        fn GetProcessMemoryInfo(p: *mut std::ffi::c_void, info: *mut Memory, size: u32) -> i32;
    }
    let mut mem: Memory = unsafe { std::mem::zeroed() };
    mem.cb = std::mem::size_of::<Memory>() as u32;
    let (mut created, mut exited, mut kernel, mut user) = (
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
    );
    unsafe {
        let p = GetCurrentProcess();
        GetProcessMemoryInfo(p, &mut mem, std::mem::size_of::<Memory>() as u32);
        GetProcessTimes(p, &mut created, &mut exited, &mut kernel, &mut user);
    }
    let ticks = |t: FileTime| (u64::from(t.high) << 32) | u64::from(t.low);
    (mem.working_set as u64, ticks(kernel) + ticks(user))
}

#[cfg(target_os = "linux")]
fn process_usage() -> (u64, u64) {
    let rss_pages = std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|s| s.split_whitespace().nth(1)?.parse::<u64>().ok())
        .unwrap_or(0);
    let cpu_ticks = std::fs::read_to_string("/proc/self/stat")
        .ok()
        .and_then(|s| {
            let rest = s.rsplit_once(')')?.1.to_owned();
            let f: Vec<&str> = rest.split_whitespace().collect();
            Some(f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?)
        })
        .unwrap_or(0);
    (rss_pages * 4096, cpu_ticks * 100_000)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn process_usage() -> (u64, u64) {
    (0, 0)
}

#[cfg(target_os = "linux")]
fn thread_count() -> u64 {
    std::fs::read_dir("/proc/self/task")
        .map(|entries| entries.count() as u64)
        .unwrap_or(0)
}

#[cfg(not(target_os = "linux"))]
fn thread_count() -> u64 {
    0
}

/// The Prometheus text of the running world, or `None` when no world is up.
pub fn render() -> Option<String> {
    Some(ferrite_profiler::prometheus::render_metrics(
        current()?.monitor(),
    ))
}

/// The HTTP response for a raw request head: `/metrics` serves the gauges, other paths 404.
fn respond(request: &str) -> String {
    let mut parts = request.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let path = path.split('?').next().unwrap_or("");
    let (status, body) = if method != "GET" {
        ("405 Method Not Allowed", String::new())
    } else if path != "/metrics" {
        ("404 Not Found", String::new())
    } else if let Some(text) = render() {
        ("200 OK", text)
    } else {
        ("503 Service Unavailable", String::new())
    };
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; version=0.0.4; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// Serves `/metrics` on `listener` until the returned task is aborted.
pub fn serve(listener: TcpListener) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                continue;
            };
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let read =
                    tokio::time::timeout(std::time::Duration::from_secs(5), stream.read(&mut buf))
                        .await;
                let Ok(Ok(n)) = read else {
                    return;
                };
                let head = String::from_utf8_lossy(&buf[..n]);
                let _ = stream.write_all(respond(&head).as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_get_metrics_is_served() {
        assert!(respond("POST /metrics HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 405"));
        assert!(respond("GET /other HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 404"));
    }

    #[tokio::test]
    async fn metrics_endpoint_serves_the_published_gauges_over_tcp() {
        let profiler = Arc::new(Profiler::new());
        publish(&profiler);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = serve(listener);
        let mut client = tokio::net::TcpStream::connect(addr).await.unwrap();
        client
            .write_all(b"GET /metrics HTTP/1.1\r\nHost: x\r\n\r\n")
            .await
            .unwrap();
        let mut out = String::new();
        client.read_to_string(&mut out).await.unwrap();
        task.abort();
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
        assert!(out.contains("ferrite_tps{window=\"1m\"}"), "{out}");
        assert!(snapshot().is_some());
    }
}
