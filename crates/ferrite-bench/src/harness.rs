// Match the real server (`main.rs` uses mimalloc) so bot benchmarks measure what ships. Numbers
// recorded before 2026-11-29 used glibc malloc and read about 12% higher; do not compare across.
use ferrite_net::{ServerConfig, serve};
use ferrite_protocol::{
    Decode, FrameDecoder, FrameEncoder, Packet, VarInt, encode_packet,
    packets::{
        configuration::{
            AcknowledgeFinishConfiguration, ClientInformation, ClientboundKnownPacks,
            ServerboundKnownPacks,
        },
        handshake::{Intent, Intention},
        login::{LoginAcknowledged, LoginStart},
        play::{
            ChunkBatchReceived, ClientKeepAlive, ConfirmTeleport, MovePosition, PlayKeepAlive,
            PositionSync, ServerboundChatCommand, SystemChat,
        },
    },
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
/// Bytes read from the server by every bot in this process (for throughput).
static BYTES_RX: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// `(p50, p90, p99, max)` of an already sorted slice.
fn dist(sorted: &[f64]) -> (f64, f64, f64, f64) {
    let at = |p: f64| sorted[((sorted.len() - 1) as f64 * p) as usize];
    (at(0.5), at(0.9), at(0.99), sorted[sorted.len() - 1])
}

/// Thread count of this process (`Threads:` in `/proc/self/status`); 0 where unavailable.
fn thread_count() -> usize {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("Threads:")?.trim().parse().ok())
        })
        .unwrap_or(0)
}

/// Prints `name: n=.., p50=.., p90=.., p99=.., max=..` for a set of millisecond samples.
fn print_dist(name: &str, mut v: Vec<f64>) {
    if v.is_empty() {
        println!("{name}: n=0");
        return;
    }
    v.sort_by(f64::total_cmp);
    let (p50, p90, p99, max) = dist(&v);
    println!(
        "{name}: n={}, p50={p50:.3} ms, p90={p90:.3} ms, p99={p99:.3} ms, max={max:.3} ms",
        v.len()
    );
}

enum PlayReply {
    Confirm(ConfirmTeleport),
    KeepAlive(ClientKeepAlive),
    ChunkBatch,
}

struct Bot {
    stream: TcpStream,
    encoder: FrameEncoder,
    decoder: FrameDecoder,
    /// The last packet ids received, reported when the server closes the connection.
    recent: std::collections::VecDeque<i32>,
    /// Where the server last placed this bot.
    placed: [f64; 3],
}
impl Bot {
    async fn send<P: Packet>(&mut self, p: &P) {
        let mut body = Vec::new();
        encode_packet(p, &mut body);
        let mut wire = Vec::new();
        self.encoder.encode(&body, &mut wire);
        self.stream.write_all(&wire).await.unwrap();
    }
    async fn read_more(&mut self) {
        tokio::time::timeout(std::time::Duration::from_secs(120), async {
            let mut bytes = [0u8; 8192];
            let n = self.stream.read(&mut bytes).await.unwrap();
            assert_ne!(
                n, 0,
                "server closed the connection; last packet ids {:?}",
                self.recent
            );
            BYTES_RX.fetch_add(n as u64, std::sync::atomic::Ordering::Relaxed);
            self.decoder.feed(&bytes[..n]);
        })
        .await
        .unwrap();
    }
    async fn read(&mut self) -> Vec<u8> {
        loop {
            if let Some(frame) = self.decoder.next_frame().unwrap() {
                return frame;
            }
            self.read_more().await;
        }
    }
    async fn next_play(&mut self) -> (i32, Vec<u8>) {
        loop {
            // Inspect the frame in place. Movement and chunk-batch packets make up nearly all
            // traffic; copying every frame into a fresh `Vec` (and then copying the body again)
            // made the bot clients a large share of the measured CPU at 800 players.
            let Some(frame) = self.decoder.next_frame_ref().unwrap() else {
                self.read_more().await;
                continue;
            };
            let mut body = frame;
            let id = VarInt::decode(&mut body).unwrap().0;
            let rest = if id == 73 || id == 124 {
                body.to_vec()
            } else {
                Vec::new()
            };
            let reply = match id {
                73 => {
                    let p = PositionSync::decode(&mut body).unwrap();
                    self.placed = [p.x, p.y, p.z];
                    Some(PlayReply::Confirm(ConfirmTeleport {
                        id: p.teleport_id,
                        x: p.x,
                        y: p.y,
                        z: p.z,
                        yaw: p.yaw,
                        pitch: p.pitch,
                    }))
                }
                // Other servers kick a client that never answers (Ferrite does not ask).
                45 => {
                    let p = PlayKeepAlive::decode(&mut body).unwrap();
                    Some(PlayReply::KeepAlive(ClientKeepAlive { id: p.id }))
                }
                11 => Some(PlayReply::ChunkBatch),
                _ => None,
            };
            if self.recent.len() == 12 {
                self.recent.pop_front();
            }
            self.recent.push_back(id);
            match reply {
                Some(PlayReply::Confirm(p)) => self.send(&p).await,
                Some(PlayReply::KeepAlive(p)) => self.send(&p).await,
                Some(PlayReply::ChunkBatch) => {
                    self.send(&ChunkBatchReceived {
                        chunks_per_tick: 64.0,
                    })
                    .await;
                }
                None => {}
            }
            return (id, rest);
        }
    }
    async fn until(&mut self, id: i32) -> Vec<u8> {
        loop {
            let (got, body) = self.next_play().await;
            if got == id {
                return body;
            }
        }
    }
    async fn join(addr: std::net::SocketAddr, name: &str) -> Self {
        let stream = TcpStream::connect(addr).await.unwrap();
        // Like a real client: small login/configuration replies must not wait for Nagle's
        // delayed-ACK window, which adds ~40 ms to every join measured by this harness.
        stream.set_nodelay(true).unwrap();
        let mut b = Self {
            stream,
            encoder: FrameEncoder::default(),
            decoder: FrameDecoder::default(),
            recent: Default::default(),
            placed: [0.0; 3],
        };
        b.send(&Intention {
            protocol_version: 777,
            server_address: "localhost".into(),
            server_port: addr.port(),
            intent: Intent::Login,
        })
        .await;
        b.send(&LoginStart {
            name: name.into(),
            uuid: uuid::Uuid::nil(),
        })
        .await;
        let first = b.read().await;
        assert_eq!(VarInt::decode(&mut first.as_slice()).unwrap().0, 3);
        b.encoder.set_compression(Some(256), 6);
        b.decoder.set_compression(Some(256));
        let login = b.read().await;
        assert_eq!(VarInt::decode(&mut login.as_slice()).unwrap().0, 2);
        b.send(&LoginAcknowledged).await;
        // Other servers send only as far as the client says it can see.
        b.send(&ClientInformation {
            locale: "en_us".into(),
            view_distance: std::env::var("BOTS_VIEW")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(8),
            chat_mode: VarInt(0),
            chat_colors: true,
            skin_parts: 0x7f,
            main_hand: VarInt(1),
            text_filtering: false,
            server_listing: true,
            particle_status: VarInt(0),
        })
        .await;
        loop {
            let frame = b.read().await;
            let mut s = frame.as_slice();
            let id = VarInt::decode(&mut s).unwrap().0;
            if id == ClientboundKnownPacks::ID {
                let p = ClientboundKnownPacks::decode(&mut s).unwrap();
                b.send(&ServerboundKnownPacks { packs: p.packs }).await;
            }
            if id == 3 {
                break;
            }
        }
        b.send(&AcknowledgeFinishConfiguration).await;
        b.until(73).await;
        b
    }
}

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
/// Resident set size in bytes and CPU time in 100 ns units, read from `/proc/self`.
#[cfg(target_os = "linux")]
fn process_usage() -> (u64, u64) {
    let rss_pages = std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|s| s.split_whitespace().nth(1)?.parse::<u64>().ok())
        .unwrap_or(0);
    // Fields 14 and 15 (utime, stime) in clock ticks; the command name may contain spaces, so
    // count from the closing parenthesis.
    let cpu_ticks = std::fs::read_to_string("/proc/self/stat")
        .ok()
        .and_then(|s| {
            let rest = s.rsplit_once(')')?.1.to_owned();
            let f: Vec<&str> = rest.split_whitespace().collect();
            Some(f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?)
        })
        .unwrap_or(0);
    // _SC_CLK_TCK is 100 on Linux, so one tick is 10 ms = 100_000 units of 100 ns.
    (rss_pages * 4096, cpu_ticks * 100_000)
}
#[cfg(not(any(windows, target_os = "linux")))]
fn process_usage() -> (u64, u64) {
    (0, 0)
}

/// Peak resident set size in bytes. Linux exposes it as `VmHWM`; elsewhere the final RSS is
/// the best available lower bound.
#[cfg(target_os = "linux")]
fn process_peak_rss() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("VmHWM:"))
                .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
        })
        .map_or(0, |kb| kb * 1024)
}
#[cfg(not(target_os = "linux"))]
fn process_peak_rss() -> u64 {
    0
}

fn copy_dir_all(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let target = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_all(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

async fn run_world(path: Option<std::path::PathBuf>, n: usize) {
    let label = if path.is_some() {
        "fixture"
    } else {
        "superflat"
    };
    let mut initial = [0.5, 65.0, 0.5];
    let _temp_fixture = path.as_ref().map(|src| {
        let dir = tempfile::tempdir().unwrap();
        copy_dir_all(src, dir.path()).unwrap();
        dir
    });
    let world = if let Some(dir) = &_temp_fixture {
        let path = dir.path().to_path_buf();
        let registry =
            ferrite_world::RuntimeRegistry::load(ferrite_protocol::vanilla_generated_dir(None))
                .unwrap();
        let spawn = ferrite_server::game::load_spawn(&path).unwrap();
        initial = [
            spawn[0] as f64 + 0.5,
            spawn[1] as f64,
            spawn[2] as f64 + 0.5,
        ];
        let source = ferrite_server::game::new_anvil_source(path, registry);
        if std::env::var("BOTS_LIGHTING_POOL").is_ok_and(|v| v == "1") {
            source.enable_lighting_pool(true);
        }
        ferrite_server::game::World::start_with(Some(source), spawn)
    } else {
        ferrite_server::game::World::start()
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    // The server's own view distance sets the chunk radius it streams. Client information is
    // recorded per player but does not widen the server radius, so a benchmark that only sets
    // `BOTS_VIEW` is still measuring the `BOTS_SERVER_VIEW` radius below.
    let server_view: u8 = std::env::var("BOTS_SERVER_VIEW")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2);
    // A larger view radius sends the whole area in one burst. The default 2 MiB per-connection
    // budget disconnects a client that cannot drain that burst; high-view scenarios raise it so
    // the run measures tick cost rather than the slow-client policy.
    let send_queue_bytes: usize = std::env::var("BOTS_SEND_QUEUE_BYTES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2 * 1024 * 1024);
    let server = tokio::spawn(serve(
        listener,
        ServerConfig {
            online_mode: false,
            max_players: n as u32 + 2,
            view_distance: server_view,
            send_queue_bytes,
            game: Some(world.sender.clone()),
            ..Default::default()
        },
    ));
    ferrite_server::game::RECORD_COORDINATOR.store(true, std::sync::atomic::Ordering::Relaxed);
    ferrite_server::game::COORDINATOR_MS
        .lock()
        .unwrap()
        .iter_mut()
        .for_each(Vec::clear);
    // Probes (BOTS_PROBES=0 turns them off). Both run on the same runtime as the server and the
    // bots, so they include the bots' own CPU use; they are for comparing runs of this harness.
    //  * lateness: 1 ms timers; how late they fire is the scheduling delay every socket task on
    //    this runtime sees (the question in docs/NET-WRITER-OFFLOAD.md).
    //  * command: one extra bot sends `/list` about once a second and times the reply, a full
    //    serverbound-packet -> game -> clientbound-packet round trip. Rate limits allow 1/s.
    type Timed = std::sync::Arc<std::sync::Mutex<Vec<(std::time::Instant, f64)>>>;
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let lateness: Timed = Default::default();
    let command_rtt: Timed = Default::default();
    if std::env::var("BOTS_PROBES").is_ok_and(|v| v == "0") {
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
    } else {
        for _ in 0..4 {
            let (stop, lateness) = (stop.clone(), lateness.clone());
            tokio::spawn(async move {
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let at = std::time::Instant::now();
                    tokio::time::sleep(std::time::Duration::from_millis(1)).await;
                    let late = at
                        .elapsed()
                        .saturating_sub(std::time::Duration::from_millis(1));
                    lateness
                        .lock()
                        .unwrap()
                        .push((at, late.as_secs_f64() * 1000.0));
                }
            });
        }
        let (stop, command_rtt) = (stop.clone(), command_rtt.clone());
        let mut probe = Bot::join(addr, "Probe").await;
        tokio::spawn(async move {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                let at = std::time::Instant::now();
                probe
                    .send(&ServerboundChatCommand {
                        command: "list".into(),
                    })
                    .await;
                let reply = tokio::time::timeout(std::time::Duration::from_secs(10), async {
                    loop {
                        let body = probe.until(124).await;
                        if let Ok(chat) = SystemChat::decode(&mut body.as_slice())
                            && chat.content.0.contains("players online")
                        {
                            return;
                        }
                    }
                })
                .await;
                if reply.is_ok() {
                    command_rtt
                        .lock()
                        .unwrap()
                        .push((at, at.elapsed().as_secs_f64() * 1000.0));
                }
                tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
            }
        });
        // A few seconds of idle samples before the join storm: the like-for-like floor.
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    }
    let walk_secs: u64 = std::env::var("BOTS_WALK_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(30);
    let still = std::env::var("BOTS_STILL").as_deref() == Ok("1");
    let start = tokio::time::Instant::now();
    let storm_start = std::time::Instant::now();
    // Milliseconds from `storm_start` to the end of the join storm; 0 while joining.
    // The desktop app turns the PROGRESS lines into a two-stage progress bar.
    let progress_walk_start = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let (rss_start, cpu_start) = process_usage();
    BYTES_RX.store(0, std::sync::atomic::Ordering::Relaxed);
    let join_ms: std::sync::Arc<std::sync::Mutex<Vec<f64>>> = Default::default();
    // Bots start playing as soon as they join; the join phase ends when the last one arrives.
    // A barrier would park every client without reading and overflow its outbound queue at
    // larger view distances (and its wait is not cancel-safe inside a read select).
    let joined_count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let all_joined = std::sync::Arc::new(tokio::sync::Notify::new());
    let progress_task = if std::env::var("BOTS_PROGRESS").is_ok_and(|v| v == "1") {
        let joined = joined_count.clone();
        let walk_start_ms = progress_walk_start.clone();
        Some(tokio::spawn(async move {
            let mut ticker = tokio::time::interval(std::time::Duration::from_secs(1));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                ticker.tick().await;
                let joined_now = joined.load(std::sync::atomic::Ordering::Acquire);
                let started = walk_start_ms.load(std::sync::atomic::Ordering::Acquire);
                let elapsed = storm_start.elapsed().as_secs_f64();
                let walk_elapsed = if started == 0 {
                    0.0
                } else {
                    (elapsed - started as f64 / 1000.0).max(0.0)
                };
                let phase = if started == 0 { "join" } else { "walk" };
                println!(
                    "PROGRESS phase={phase} joined={joined_now}/{n} elapsed_s={elapsed:.1} walk_elapsed_s={walk_elapsed:.1}"
                );
                if started != 0 && joined_now >= n && walk_elapsed >= walk_secs as f64 {
                    break;
                }
            }
        }))
    } else {
        None
    };
    let mut tasks = Vec::new();
    for i in 0..n {
        let joined_count = joined_count.clone();
        let all_joined = all_joined.clone();
        let join_ms = join_ms.clone();
        tasks.push(tokio::spawn(async move {
            // `BOTS_STAGGER_MS` spreads the connects: 800 sockets opened in one instant overflow
            // the accept backlog and are reset before the server ever sees them.
            let stagger: u64 = std::env::var("BOTS_STAGGER_MS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            tokio::time::sleep(std::time::Duration::from_millis(i as u64 * stagger)).await;
            let joining = std::time::Instant::now();
            let mut bot = Bot::join(addr, &format!("Bot{i}")).await;
            join_ms
                .lock()
                .unwrap()
                .push(joining.elapsed().as_secs_f64() * 1000.0);
            // A real client starts reading the chunk stream immediately after login. Counting
            // the arrival instead of parking at a barrier keeps every socket draining while the
            // rest of the storm joins.
            let joined_now =
                joined_count.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1;
            if joined_now == n {
                all_joined.notify_waiters();
            }
            let deadline =
                tokio::time::Instant::now() + std::time::Duration::from_secs(walk_secs);
            let mut interval = tokio::time::interval(std::time::Duration::from_millis(250));
            let mut x = initial[0]; let mut z = initial[2]; let mut rng = i as u64 + 1;
            loop {
                tokio::select! {
                    _ = tokio::time::sleep_until(deadline) => break,
                    _ = interval.tick() => if !still { rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1); x += ((rng >> 32) % 3) as f64 - 1.0; z += ((rng >> 40) % 3) as f64 - 1.0; bot.send(&MovePosition {x,y:initial[1],z,flags:1}).await; },
                    _ = bot.next_play() => {},
                }
            }
        }));
    }
    if tokio::time::timeout(std::time::Duration::from_secs(120), async {
        loop {
            let notified = all_joined.notified();
            if joined_count.load(std::sync::atomic::Ordering::Acquire) >= n {
                break;
            }
            notified.await;
        }
    })
    .await
    .is_err()
    {
        println!(
            "{label} JOIN FAILED: only {} of {n} bots joined within 120 s after the storm began",
            joined_count.load(std::sync::atomic::Ordering::Acquire)
        );
        panic!("bots did not all join");
    }
    progress_walk_start.store(
        storm_start.elapsed().as_millis() as u64,
        std::sync::atomic::Ordering::Release,
    );
    let walk_start = std::time::Instant::now();
    // Keepalives go out every 10 s; sample near the end of the walk, before the bots
    // disconnect and the server forgets their pings. The old fixed 27 s sleep made a 5 s
    // benchmark take at least 27 s after its walk had already finished.
    let rtt_sample_secs = walk_secs.saturating_sub(3).clamp(1, 27);
    let rtt_snapshot = tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(rtt_sample_secs)).await;
        ferrite_net::settings::ping_snapshot()
    });
    // Join storm figures first, then restart the samples so the walk is measured on its own.
    {
        let mut samples = world.tick_samples.lock().unwrap();
        let mut joined = samples.clone();
        joined.sort_by(f64::total_cmp);
        if let Some(max) = joined.last() {
            println!(
                "{label} join phase: region ticks={}, p50={:.3} ms, p90={:.3} ms, p99={:.3} ms, max={max:.2} ms",
                joined.len(),
                joined[(joined.len() - 1) / 2],
                joined[((joined.len() - 1) as f64 * 0.90) as usize],
                joined[((joined.len() - 1) as f64 * 0.99) as usize]
            );
        }
        println!(
            "{label} join phase duration: {:.2} s, {:.1} joins/s",
            (walk_start - storm_start).as_secs_f64(),
            join_ms.lock().unwrap().len() as f64 / (walk_start - storm_start).as_secs_f64()
        );
        samples.clear();
    }
    // `BOTS_FORCELOAD=<cycles>` drives the batched holder path end to end while the bots walk:
    // `/forceload add` of 256 chunks (the command maximum) and `remove all` through the
    // console, timing each command from dispatch to its reply.
    if let Some(cycles) = std::env::var("BOTS_FORCELOAD")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
    {
        let mut add_ms = Vec::new();
        let mut remove_ms = Vec::new();
        for cycle in 0..cycles {
            // A distinct 16x16-chunk square per cycle keeps every add a real change.
            let base = (cycle as i32 % 8) * 256;
            let t = std::time::Instant::now();
            world
                .console_command(format!("forceload add {base} 0 {} 255", base + 255))
                .await
                .unwrap();
            add_ms.push(t.elapsed().as_secs_f64() * 1000.0);
            let t = std::time::Instant::now();
            world
                .console_command("forceload remove all".into())
                .await
                .unwrap();
            remove_ms.push(t.elapsed().as_secs_f64() * 1000.0);
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        for (name, mut v) in [("add 256 chunks", add_ms), ("remove all", remove_ms)] {
            v.sort_by(f64::total_cmp);
            println!(
                "{label} forceload {name}: cycles={}, mean={:.3} ms, p99={:.3} ms, max={:.3} ms",
                v.len(),
                v.iter().sum::<f64>() / v.len() as f64,
                v[((v.len() - 1) as f64 * 0.99) as usize],
                v[v.len() - 1]
            );
        }
    }
    let threads_at_peak = thread_count();
    let mut walked = 0;
    for task in tasks {
        if task.await.is_ok() {
            walked += 1;
        }
    }
    if let Some(task) = progress_task {
        task.abort();
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let elapsed = start.elapsed().as_secs_f64();
    let (rss, cpu_end) = process_usage();
    let rss_peak = process_peak_rss().max(rss);
    let cpu_seconds = (cpu_end - cpu_start) as f64 / 10_000_000.0;
    let mut samples = world.tick_samples.lock().unwrap().clone();
    samples.sort_by(f64::total_cmp);
    let avg = samples.iter().sum::<f64>() / samples.len() as f64;
    let over_50 = samples.iter().filter(|&&v| v > 50.0).count();
    let over_100 = samples.iter().filter(|&&v| v > 100.0).count();
    let mut join_sorted = join_ms.lock().unwrap().clone();
    join_sorted.sort_by(f64::total_cmp);
    let join_p90 = join_sorted
        .get(((join_sorted.len().saturating_sub(1)) as f64 * 0.90) as usize)
        .copied()
        .unwrap_or(0.0);
    let join_max = join_sorted.last().copied().unwrap_or(0.0);
    let p50 = samples[((samples.len() - 1) as f64 * 0.50) as usize];
    let p90 = samples[((samples.len() - 1) as f64 * 0.90) as usize];
    let p99 = samples[((samples.len() - 1) as f64 * 0.99) as usize];
    let p999 = samples[((samples.len() - 1) as f64 * 0.999) as usize];
    let cache = world.cache_stats();
    println!(
        "{label} workload: bots={n}, joined={}/{n}, walked_to_deadline={walked}/{n}, host_cpus={}, \
         process_threads={threads_at_peak}, walk_s={walk_secs}, stagger_ms={}, server_view={server_view}, \
         client_view={}, still={}, send_queue_mb={:.1}, elapsed_s={elapsed:.1}",
        join_ms.lock().unwrap().len(),
        std::thread::available_parallelism().map_or(0, |c| c.get()),
        std::env::var("BOTS_STAGGER_MS").unwrap_or_else(|_| "0".into()),
        std::env::var("BOTS_VIEW").unwrap_or_else(|_| "8".into()),
        still,
        send_queue_bytes as f64 / 1048576.0,
    );
    print_dist(
        &format!("{label} bot join time"),
        join_ms.lock().unwrap().clone(),
    );
    {
        let (mspt50, mspt90, _, mspt_max) = dist(&samples);
        println!(
            "{label} mspt distribution: n={}, p50={mspt50:.3}, p90={mspt90:.3}, p99={p99:.3}, p99_9={p999:.3}, max={mspt_max:.3}",
            samples.len()
        );
    }
    let received = BYTES_RX.load(std::sync::atomic::Ordering::Relaxed);
    println!(
        "{label} throughput: {:.1} MiB received by the bots in {elapsed:.1} s = {:.2} MiB/s total, {:.1} KiB/s per bot",
        received as f64 / 1048576.0,
        received as f64 / 1048576.0 / elapsed,
        received as f64 / 1024.0 / elapsed / n as f64,
    );
    if let Ok(pings) = rtt_snapshot.await {
        print_dist(
            &format!("{label} keepalive rtt (smoothed per player, server-measured)"),
            pings.iter().map(|&p| f64::from(p)).collect(),
        );
    }
    {
        // Phases by wall clock: idle (before the storm), join (storm start .. all joined), walk.
        let phase = |v: &Timed, from: std::time::Instant, to: std::time::Instant| {
            v.lock()
                .unwrap()
                .iter()
                .filter(|(at, _)| *at >= from && *at < to)
                .map(|(_, ms)| *ms)
                .collect::<Vec<_>>()
        };
        let long_ago = storm_start - std::time::Duration::from_secs(3600);
        let end = std::time::Instant::now();
        for (name, v) in [
            ("runtime timer lateness", &lateness),
            ("/list round trip", &command_rtt),
        ] {
            print_dist(
                &format!("{label} {name}, idle"),
                phase(v, long_ago, storm_start),
            );
            print_dist(
                &format!("{label} {name}, join storm"),
                phase(v, storm_start, walk_start),
            );
            print_dist(&format!("{label} {name}, walk"), phase(v, walk_start, end));
        }
    }
    let received_mb = received as f64 / 1048576.0;
    println!(
        "{label}: bots={n}, avg_mspt={avg:.3}, p50_mspt={p50:.3}, p90_mspt={p90:.3}, p99_mspt={p99:.3}, p99_9_mspt={p999:.3}, rss_mb={:.1}, rss_peak_mb={:.1}, rss_growth_mb={:.1}, cpu_percent={:.1}, cpu_seconds={cpu_seconds:.1}, cpu_per_bot={:.1}, samples={}, tick_over_50ms={over_50}, tick_over_100ms={over_100}, tick_budget_pct={:.1}, join_p90_ms={join_p90:.3}, join_max_ms={join_max:.3}, cache_hit_rate={:.1}%, encodes={}, lookups={}, received_mb={received_mb:.2}, received_kib_per_bot={:.1}, received_mib_per_bot_s={:.3}, threads={threads_at_peak}",
        rss as f64 / 1048576.0,
        rss_peak as f64 / 1048576.0,
        (rss.saturating_sub(rss_start)) as f64 / 1048576.0,
        cpu_seconds / elapsed * 100.0,
        cpu_seconds / n.max(1) as f64,
        samples.len(),
        avg / 50.0 * 100.0,
        cache.hit_rate() * 100.0,
        cache.encodes,
        cache.lookups,
        received_mb * 1024.0 / n.max(1) as f64,
        received_mb / n.max(1) as f64 / elapsed,
    );
    {
        let arms = ferrite_server::game::COORDINATOR_MS.lock().unwrap();
        for (name, runs) in [
            "events",
            "signals",
            "clock",
            "  head (before game.tick)",
            "  locator",
            "  advancements",
            "  recipes",
            "  scan",
            "  ride",
            "  rest",
        ]
        .iter()
        .zip(arms.iter())
        {
            let mut runs = runs.clone();
            runs.sort_by(f64::total_cmp);
            let total: f64 = runs.iter().sum();
            if let Some(max) = runs.last() {
                println!(
                    "  coordinator {name}: runs={}, total={total:.0} ms ({:.1}% of the run), mean={:.4} ms, p99={:.3} ms, max={max:.2} ms",
                    runs.len(),
                    total / 10.0 / elapsed,
                    total / runs.len() as f64,
                    runs[((runs.len() - 1) as f64 * 0.99) as usize],
                );
            }
        }
    }
    println!("{}", world.profiler().timings().report_all(50.0));
    world.shutdown().await.unwrap();
    server.abort();
}
/// Walks `n` bots on an already running server (`BOTS_ADDR=host:port`)
/// for 40 s so another server can be compared under the same load. The server's own tick figures
/// are read from that server; this prints `WALKING` once everyone has joined.
async fn run_external(addr: std::net::SocketAddr, n: usize) {
    let stagger_ms: u64 = std::env::var("BOTS_STAGGER_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5);
    let walk_secs: u64 = std::env::var("BOTS_WALK_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(30);
    let settle_secs: u64 = std::env::var("BOTS_SETTLE_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10);
    BYTES_RX.store(0, std::sync::atomic::Ordering::Relaxed);
    let join_ms = std::sync::Arc::new(std::sync::Mutex::new(Vec::with_capacity(n)));
    let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(n + 1));
    let mut tasks = Vec::new();
    for i in 0..n {
        let barrier = barrier.clone();
        let join_ms = join_ms.clone();
        tasks.push(tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(i as u64 * stagger_ms)).await;
            let j0 = std::time::Instant::now();
            let mut bot = Bot::join(addr, &format!("Bot{i}")).await;
            join_ms.lock().unwrap().push(j0.elapsed().as_secs_f64() * 1000.0);
            let settle = tokio::time::Instant::now() + std::time::Duration::from_secs(settle_secs);
            loop {
                tokio::select! {
                    _ = tokio::time::sleep_until(settle) => break,
                    _ = bot.next_play() => {},
                }
            }
            barrier.wait().await;
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(walk_secs);
            let mut interval = tokio::time::interval(std::time::Duration::from_millis(1000));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let [orig_x, y, orig_z] = bot.placed;
            let mut rng = i as u64 + 1;
            let still = std::env::var("BOTS_STILL").as_deref() == Ok("1");
            loop {
                tokio::select! {
                    _ = tokio::time::sleep_until(deadline) => break,
                    _ = interval.tick() => if !still { rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1); let x = orig_x + (((rng >> 32) % 3) as f64 - 1.0) * 0.01; let z = orig_z + (((rng >> 40) % 3) as f64 - 1.0) * 0.01; bot.send(&MovePosition {x,y,z,flags:1}).await; },
                    _ = bot.next_play() => {},
                }
            }
        }));
    }
    let start = std::time::Instant::now();
    tokio::time::timeout(std::time::Duration::from_secs(300), barrier.wait())
        .await
        .expect("bots did not all join");
    println!("WALKING");
    for task in tasks {
        task.await.unwrap();
    }
    let elapsed = start.elapsed().as_secs_f64();
    let received = BYTES_RX.load(std::sync::atomic::Ordering::Relaxed);
    print_dist("external bot join time", join_ms.lock().unwrap().clone());
    println!(
        "DONE: bots={n}, elapsed_s={elapsed:.1}, throughput={:.2} MiB/s ({:.1} KiB/s per bot)",
        received as f64 / 1048576.0 / elapsed.max(0.001),
        received as f64 / 1024.0 / elapsed.max(0.001) / n.max(1) as f64
    );
}
/// One bot joins a running server (`BOTS_ADDR`, `BOTS_CHUNKS=1`) and counts the chunks it
/// receives until none arrives for 8 s: how fast the server makes and sends the area around the
/// spawn. Prints `CHUNKS <count> <seconds to the last one> <chunks per second>`.
async fn run_chunks(addr: std::net::SocketAddr) {
    let mut bot = Bot::join(addr, "ChunkBot").await;
    let start = std::time::Instant::now();
    let mut count = 0u32;
    let mut last = start;
    // Other packets (time, entities) keep arriving, so the 8 s of quiet run from the last chunk
    // and are checked on every packet, not only when the socket is idle.
    while last.elapsed() < std::time::Duration::from_secs(8) {
        let Ok((id, _)) =
            tokio::time::timeout(std::time::Duration::from_secs(8), bot.next_play()).await
        else {
            break;
        };
        if id == 46 {
            count += 1;
            last = std::time::Instant::now();
        }
    }
    let seconds = (last - start).as_secs_f64();
    println!(
        "CHUNKS {count} {seconds:.1} {:.1}",
        f64::from(count) / seconds.max(0.001)
    );
}
pub fn run_cli(n: usize) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to build tokio runtime");
    rt.block_on(run_cli_async(n));
}

async fn run_cli_async(n: usize) {
    if let Ok(addr) = std::env::var("BOTS_ADDR") {
        if std::env::var("BOTS_CHUNKS").is_ok() {
            run_chunks(addr.parse().unwrap()).await;
            return;
        }
        run_external(addr.parse().unwrap(), n).await;
        return;
    }
    // The stand-alone release binary must find vanilla data next to itself or in the working
    // directory; a path baked in at build time only works on the build machine. With Java 25
    // installed this extracts the official server jar on the first run, like ferrite-server does.
    // Without a log subscriber the first-run jar download + Java extraction is silent and can
    // take minutes, which the desktop app showed as a permanent "starting worker". Say so, and
    // keep a heartbeat going until the data is ready.
    let progress = std::env::var("BOTS_PROGRESS").is_ok_and(|v| v == "1");
    println!(
        "[ferrite-bench] preparing vanilla 26.3 data (first run downloads the server jar and runs Java extraction; this can take several minutes)..."
    );
    if progress {
        println!("PROGRESS phase=prepare joined=0/{n} elapsed_s=0.0 walk_elapsed_s=0.0");
    }
    let prep_start = std::time::Instant::now();
    let heartbeat = tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(5));
        loop {
            ticker.tick().await;
            let secs = prep_start.elapsed().as_secs_f64();
            if progress {
                println!(
                    "PROGRESS phase=prepare joined=0/{n} elapsed_s={secs:.1} walk_elapsed_s=0.0"
                );
            } else {
                println!("[ferrite-bench] still preparing vanilla data... {secs:.0}s");
            }
        }
    });
    let prepared = ferrite_server::vanilla_setup::ensure_vanilla_generated(None).await;
    heartbeat.abort();
    println!(
        "[ferrite-bench] vanilla data ready ({:.1}s)",
        prep_start.elapsed().as_secs_f64()
    );
    if let Err(err) = prepared {
        eprintln!("ferrite-bench: vanilla 26.3 data is required: {err:#}");
        eprintln!(
            "Place vanilla/26.3/generated next to this binary, set FERRITE_VANILLA_ROOT, \
             or install Java 25 so the official server jar can be extracted on first run."
        );
        std::process::exit(2);
    }
    let fixture = std::env::var_os("BOTS_FIXTURE_WORLD")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("vanilla/26.3/fixture-world/world"));
    let generated = ferrite_protocol::vanilla_generated_dir(None);
    let only_fixture = std::env::var("BOTS_ONLY_FIXTURE").is_ok_and(|v| v == "1");
    let only_superflat = std::env::var("BOTS_ONLY_SUPERFLAT").is_ok_and(|v| v == "1");
    if only_fixture && !fixture.exists() {
        eprintln!(
            "ferrite-bench: fixture world not found at {}; set BOTS_FIXTURE_WORLD to a fixture \
             world root or run a Superflat preset instead",
            fixture.display()
        );
        std::process::exit(2);
    }
    if !only_fixture {
        run_world(None, n).await;
    }
    if !only_superflat && (only_fixture || (fixture.exists() && generated.exists())) {
        run_world(Some(fixture), n).await;
    } else if !only_superflat {
        eprintln!(
            "skipping fixture world benchmark ({} or {} not found)",
            fixture.display(),
            generated.display()
        );
    }
}
