//! Native Tauri 2 Liquid Glass desktop UI for `ferrite-bench` on Windows.
//!
//! Each benchmark run executes in an isolated child process (`ferrite-bench --cli <bots>`) with
//! `CREATE_NO_WINDOW` so stopping a run is instant and GUI memory/threads never interfere with
//! benchmark measurements.

use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::Context;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct BenchGuiState {
    running: AtomicBool,
    /// Set by `stop_bench`; the wait thread reports a stop even if the child happened
    /// to exit between the kill and the next `try_wait`.
    stop_requested: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
    /// Serializes spawn/store with stop so a click during startup cannot be lost.
    start_lock: Mutex<()>,
    /// Bumped per run; an old wait thread must not clear a newer run's state.
    generation: Arc<AtomicU64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BenchInfo {
    version: &'static str,
    protocol: i32,
    cpus: usize,
    has_vanilla_data: bool,
    has_fixture_world: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BenchRunConfig {
    bots: usize,
    /// `"superflat"`, `"fixture"`, or `"both"`.
    world_mode: String,
    server_view: u8,
    client_view: u8,
    walk_secs: u64,
    stagger_ms: u64,
    send_queue_mb: usize,
    still: bool,
    forceload_cycles: Option<usize>,
    external_addr: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct BenchFinished {
    ok: bool,
    code: i32,
    stopped: bool,
}

#[tauri::command]
fn bench_info() -> BenchInfo {
    let cpus = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1);
    let cwd = std::env::current_dir().unwrap_or_default();
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
        .unwrap_or_default();
    let has_vanilla_data = cwd.join("vanilla/26.3/generated").is_dir()
        || exe_dir.join("vanilla/26.3/generated").is_dir();
    let has_fixture_world = cwd.join("vanilla/26.3/fixture-world").is_dir()
        || exe_dir.join("vanilla/26.3/fixture-world").is_dir();
    BenchInfo {
        version: env!("CARGO_PKG_VERSION"),
        protocol: ferrite_protocol::PROTOCOL_VERSION,
        cpus,
        has_vanilla_data,
        has_fixture_world,
    }
}

#[tauri::command]
fn start_bench(
    config: BenchRunConfig,
    app: AppHandle,
    state: State<'_, BenchGuiState>,
) -> Result<(), String> {
    // `stop_bench` takes the same lock. Without it, a stop between `swap(true)` and
    // storing the child would clear the flag and leave an orphan benchmark running.
    let _start_guard = state.start_lock.lock().unwrap_or_else(|e| e.into_inner());
    if state.running.swap(true, Ordering::SeqCst) {
        return Err("이미 벤치마크가 실행 중입니다.".to_owned());
    }
    state.stop_requested.store(false, Ordering::SeqCst);
    let generation = state.generation.fetch_add(1, Ordering::SeqCst) + 1;

    let exe = std::env::current_exe().map_err(|e| format!("실행 파일 경로 확인 실패: {e}"))?;
    let mut cmd = Command::new(exe);
    cmd.arg("--cli")
        .arg(config.bots.clamp(1, 5000).to_string())
        .env(
            "BOTS_SERVER_VIEW",
            config.server_view.clamp(2, 32).to_string(),
        )
        .env("BOTS_VIEW", config.client_view.clamp(2, 32).to_string())
        .env("BOTS_WALK_SECS", config.walk_secs.clamp(5, 600).to_string())
        .env("BOTS_STAGGER_MS", config.stagger_ms.to_string())
        .env(
            "BOTS_SEND_QUEUE_BYTES",
            (config.send_queue_mb.clamp(1, 256) * 1024 * 1024).to_string(),
        )
        // Only the desktop app asks for machine-readable progress; CLI output stays
        // unchanged for scripts and the published benchmark logs.
        .env("BOTS_PROGRESS", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);

    if config.still {
        cmd.env("BOTS_STILL", "1");
    }
    match config.world_mode.as_str() {
        "superflat" => {
            cmd.env("BOTS_ONLY_SUPERFLAT", "1");
        }
        "fixture" => {
            cmd.env("BOTS_ONLY_FIXTURE", "1");
        }
        _ => {}
    }
    if let Some(cycles) = config.forceload_cycles.filter(|&c| c > 0) {
        cmd.env("BOTS_FORCELOAD", cycles.to_string());
    }
    if let Some(addr) = config
        .external_addr
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        cmd.env("BOTS_ADDR", addr);
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            state.running.store(false, Ordering::SeqCst);
            return Err(format!("벤치마크 프로세스 시작 실패: {e}"));
        }
    };

    let pid = child.id();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    {
        let mut slot = state.child.lock().unwrap_or_else(|e| e.into_inner());
        *slot = Some(child);
    }
    // A stop can set the flag while the child is spawning; finish the job here
    // instead of leaving a process that the UI already considers stopped.
    if state.stop_requested.load(Ordering::SeqCst) {
        let mut slot = state.child.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut child) = slot.take() {
            terminate_tree(&mut child);
        }
        state.running.store(false, Ordering::SeqCst);
        return Ok(());
    }
    // Confirm the spawn independently of the invoke response. The UI can leave
    // its "starting worker" state even if the command response is delayed, and
    // the pid makes an orphaned process easy to find in Task Manager.
    let _ = app.emit("bench-started", pid);

    let app_out = app.clone();
    if let Some(out) = stdout {
        thread::spawn(move || {
            let reader = BufReader::new(out);
            for line in reader.lines().map_while(Result::ok) {
                let _ = app_out.emit("bench-log", line);
            }
        });
    }
    let app_err = app.clone();
    if let Some(err) = stderr {
        thread::spawn(move || {
            let reader = BufReader::new(err);
            for line in reader.lines().map_while(Result::ok) {
                let _ = app_err.emit("bench-log", line);
            }
        });
    }

    let child_arc = Arc::clone(&state.child);
    let stop_requested = Arc::clone(&state.stop_requested);
    let guard_generation = Arc::clone(&state.generation);
    let app_wait = app.clone();
    thread::spawn(move || {
        let mut code = -1;
        let mut ok = false;
        let mut stopped = false;
        loop {
            let status = {
                let mut slot = child_arc.lock().unwrap_or_else(|e| e.into_inner());
                match slot.as_mut() {
                    Some(c) => match c.try_wait() {
                        Ok(Some(st)) => {
                            *slot = None;
                            Some(st)
                        }
                        Ok(None) => None,
                        Err(_) => {
                            *slot = None;
                            stopped = true;
                            break;
                        }
                    },
                    None => {
                        stopped = true;
                        break;
                    }
                }
            };
            if let Some(st) = status {
                ok = st.success();
                code = st.code().unwrap_or(-1);
                break;
            }
            thread::sleep(std::time::Duration::from_millis(80));
        }
        if stop_requested.load(Ordering::SeqCst) {
            stopped = true;
        }
        // A stopped run is reaped before the next one starts, but its wait thread
        // may still wake up afterwards. Never let it clear or finish the new run.
        if guard_generation.load(Ordering::SeqCst) != generation {
            return;
        }
        if let Some(st) = app_wait.try_state::<BenchGuiState>() {
            st.running.store(false, Ordering::SeqCst);
        }
        let _ = app_wait.emit("bench-done", BenchFinished { ok, code, stopped });
    });

    Ok(())
}

/// Kills the benchmark and every child it spawned. On Windows `Child::kill` only
/// terminates the direct process; `taskkill /T` also stops worldgen/worker children.
fn terminate_tree(child: &mut Child) {
    #[cfg(windows)]
    {
        let pid = child.id().to_string();
        let _ = Command::new("taskkill")
            .args(["/PID", pid.as_str(), "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn stop_child(state: &BenchGuiState) {
    let _guard = state.start_lock.lock().unwrap_or_else(|e| e.into_inner());
    state.stop_requested.store(true, Ordering::SeqCst);
    state.running.store(false, Ordering::SeqCst);
    let mut slot = state.child.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(mut child) = slot.take() {
        terminate_tree(&mut child);
    }
}

#[tauri::command]
fn stop_bench(app: AppHandle, state: State<'_, BenchGuiState>) -> Result<(), String> {
    // Tell the UI immediately; terminating the tree can take a few hundred ms.
    let _ = app.emit("bench-stopping", ());
    stop_child(&state);
    Ok(())
}

#[tauri::command]
fn window_minimize(window: tauri::Window) -> Result<(), String> {
    window.minimize().map_err(|e| e.to_string())
}

#[tauri::command]
fn window_toggle_maximize(window: tauri::Window) -> Result<(), String> {
    if window.is_maximized().unwrap_or(false) {
        window.unmaximize().map_err(|e| e.to_string())
    } else {
        window.maximize().map_err(|e| e.to_string())
    }
}

#[tauri::command]
fn window_close(window: tauri::Window, state: State<'_, BenchGuiState>) -> Result<(), String> {
    stop_child(&state);
    window.close().map_err(|e| e.to_string())
}

pub fn run() -> anyhow::Result<()> {
    tauri::Builder::default()
        .manage(BenchGuiState {
            running: AtomicBool::new(false),
            stop_requested: Arc::new(AtomicBool::new(false)),
            child: Arc::new(Mutex::new(None)),
            start_lock: Mutex::new(()),
            generation: Arc::new(AtomicU64::new(0)),
        })
        .invoke_handler(tauri::generate_handler![
            bench_info,
            start_bench,
            stop_bench,
            window_minimize,
            window_toggle_maximize,
            window_close,
        ])
        // Alt+F4 / taskbar close bypasses the custom title bar command. Reap the
        // benchmark tree there too instead of leaving an orphaned child process.
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::CloseRequested { .. }) {
                let state = window.state::<BenchGuiState>();
                stop_child(&state);
            }
        })
        .run(tauri::generate_context!())
        .context("failed to start Ferrite Bench Tauri window")
}
