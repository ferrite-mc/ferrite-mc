//! Tauri desktop shell for the Windows build.
//!
//! The server runtime stays in a dedicated thread. The webview only sends start/stop/command
//! actions and receives log and lifecycle events, so the game loop never depends on the UI.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use anyhow::Context;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::io::AsyncBufReadExt;
use tokio::sync::oneshot;
use tracing_subscriber::fmt::MakeWriter;

use super::{CompressionMode, LaunchOptions, StorageMode, run_server};

enum Action {
    Start(LaunchOptions),
    Stop,
    Command(String),
    Exit,
}

enum UiMessage {
    Log(String),
    ServerStarted,
    /// The server task returned an error before or while running; carries the mapped message.
    ServerFailed(ferrite_server::gui_errors::StartFailure),
    ServerStopped,
}

struct GuiState {
    actions: Mutex<Option<Sender<Action>>>,
    active: AtomicBool,
    stopping: AtomicBool,
    closing: AtomicBool,
    /// The language picked in the GUI; forwarded on the next start so `ferrite.toml`
    /// cannot silently revert an explicit runtime choice.
    log_lang: Mutex<Option<super::log_i18n::LogLang>>,
}

impl GuiState {
    fn sender(&self) -> Result<Sender<Action>, String> {
        self.actions
            .lock()
            .map_err(|_| "서버 관리자 상태를 읽을 수 없습니다.".to_owned())?
            .clone()
            .ok_or_else(|| "서버 관리자가 아직 준비되지 않았습니다.".to_owned())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServerInfo {
    version: &'static str,
    protocol: i32,
    address: String,
    storage: StorageMode,
    compression: CompressionMode,
    threads: usize,
    lighting_pool: bool,
    compression_threshold: i32,
    compression_level: u32,
    skip_incompressible: bool,
    writer_offload_bytes: usize,
    batch_linger_ms: u64,
    max_connections: usize,
    available_threads: usize,
    log_language: String,
}

#[tauri::command]
fn server_info(state: State<'_, GuiState>) -> ServerInfo {
    let defaults = super::configured_gui_defaults();
    let available_threads = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1);
    let log_language = state
        .log_lang
        .lock()
        .ok()
        .and_then(|lang| *lang)
        .map_or_else(
            || defaults.log_language.clone(),
            |lang| lang.code().to_owned(),
        );
    ServerInfo {
        version: env!("CARGO_PKG_VERSION"),
        protocol: ferrite_protocol::PROTOCOL_VERSION,
        address: defaults.address,
        storage: defaults.storage,
        compression: defaults.compression,
        threads: defaults.threads.unwrap_or(0),
        lighting_pool: defaults.lighting_pool,
        compression_threshold: defaults.compression_threshold,
        compression_level: defaults.compression_level,
        skip_incompressible: defaults.skip_incompressible,
        writer_offload_bytes: defaults.writer_offload_bytes,
        batch_linger_ms: defaults.batch_linger_ms,
        max_connections: defaults.max_connections,
        available_threads,
        log_language,
    }
}

#[tauri::command]
fn start_server(options: Option<LaunchOptions>, state: State<'_, GuiState>) -> Result<(), String> {
    if state.active.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    state.stopping.store(false, Ordering::SeqCst);

    let mut options = options.unwrap_or_default();
    if options.lang.is_none() {
        let stored = state
            .log_lang
            .lock()
            .map_err(|_| "로그 언어 상태를 읽을 수 없습니다.".to_owned())?;
        options.lang = *stored;
    }

    let result = state.sender().and_then(|sender| {
        sender
            .send(Action::Start(options))
            .map_err(|_| "서버 시작 요청을 전달하지 못했습니다.".to_owned())
    });
    if result.is_err() {
        state.active.store(false, Ordering::SeqCst);
    }
    result
}

#[tauri::command]
fn stop_server(state: State<'_, GuiState>) -> Result<(), String> {
    if !state.active.load(Ordering::SeqCst) {
        return Ok(());
    }
    state.stopping.store(true, Ordering::SeqCst);
    let result = state.sender().and_then(|sender| {
        sender
            .send(Action::Stop)
            .map_err(|_| "서버 종료 요청을 전달하지 못했습니다.".to_owned())
    });
    if result.is_err() {
        // The manager thread is gone; without this the UI would stay disabled forever
        // waiting for a `server-stopped` event that can never arrive.
        state.active.store(false, Ordering::SeqCst);
        state.stopping.store(false, Ordering::SeqCst);
    }
    result
}

#[tauri::command]
fn send_command(command: String, state: State<'_, GuiState>) -> Result<(), String> {
    let command = command.trim();
    if command.is_empty() {
        return Ok(());
    }
    if !state.active.load(Ordering::SeqCst) {
        return Err("서버가 실행 중일 때만 명령을 보낼 수 있습니다.".to_owned());
    }
    state
        .sender()?
        .send(Action::Command(command.to_owned()))
        .map_err(|_| "서버에 명령을 전달하지 못했습니다.".to_owned())
}

/// Switches the live GUI and server log language without restarting the server.
#[tauri::command]
fn set_log_language(lang: String, state: State<'_, GuiState>) -> Result<String, String> {
    let parsed = super::log_i18n::LogLang::parse(&lang)
        .ok_or_else(|| format!("지원하지 않는 언어 코드입니다: {lang}"))?;
    *state
        .log_lang
        .lock()
        .map_err(|_| "로그 언어 상태를 저장할 수 없습니다.".to_owned())? = Some(parsed);
    super::log_i18n::set_active_lang(parsed);
    Ok(lang)
}

/// Persists Settings-tab options into `ferrite.toml` (creating `.bak` when overwriting).
#[tauri::command]
fn save_settings(options: LaunchOptions, state: State<'_, GuiState>) -> Result<(), String> {
    if state.active.load(Ordering::SeqCst) {
        return Err("서버가 실행 중일 때는 설정 파일을 저장할 수 없습니다.".to_owned());
    }
    let raw = std::fs::read_to_string("ferrite.toml")
        .unwrap_or_else(|_| super::DEFAULT_CONFIG.to_owned());
    let mut table: toml::Table =
        toml::from_str(&raw).map_err(|e| format!("ferrite.toml 파싱 오류: {e}"))?;

    if let Some(storage) = options.storage {
        let s = match storage {
            StorageMode::Fworld => "fworld",
            StorageMode::Anvil => "anvil",
        };
        table.insert("storage".into(), toml::Value::String(s.into()));
    }
    if let Some(comp) = options.compression {
        let s = match comp {
            CompressionMode::Auto => "auto",
            CompressionMode::Zstd => "zstd",
            CompressionMode::Lz4 => "lz4",
            CompressionMode::Zlib => "zlib",
            CompressionMode::Gzip => "gzip",
            CompressionMode::None => "none",
        };
        table.insert("compression".into(), toml::Value::String(s.into()));
    }
    if let Some(threads) = options.threads {
        table.insert("threads".into(), toml::Value::Integer(threads as i64));
    }
    if let Some(lp) = options.lighting_pool {
        table.insert("lighting-pool".into(), toml::Value::Boolean(lp));
    }
    if let Some(thr) = options.compression_threshold {
        table.insert(
            "compression-threshold".into(),
            toml::Value::Integer(i64::from(thr)),
        );
    }

    let net_entry = table
        .entry("network")
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    if let Some(net) = net_entry.as_table_mut() {
        if let Some(lvl) = options.compression_level {
            net.insert(
                "compression-level".into(),
                toml::Value::Integer(i64::from(lvl)),
            );
        }
        if let Some(skip) = options.skip_incompressible {
            net.insert("skip-incompressible".into(), toml::Value::Boolean(skip));
        }
        if let Some(offload) = options.writer_offload_bytes {
            net.insert(
                "writer-offload-bytes".into(),
                toml::Value::Integer(offload as i64),
            );
        }
        if let Some(linger) = options.batch_linger_ms {
            net.insert(
                "batch-linger-ms".into(),
                toml::Value::Integer(linger as i64),
            );
        }
        if let Some(max_c) = options.max_connections {
            net.insert("max-connections".into(), toml::Value::Integer(max_c as i64));
        }
    }

    let rendered = toml::to_string_pretty(&table).map_err(|e| format!("TOML 직렬화 오류: {e}"))?;
    toml::from_str::<super::Config>(&rendered).map_err(|e| format!("설정 검증 오류: {e}"))?;
    if std::path::Path::new("ferrite.toml").exists() {
        let _ = std::fs::copy("ferrite.toml", "ferrite.toml.bak");
    }
    std::fs::write("ferrite.toml", rendered).map_err(|e| format!("저장 실패: {e}"))
}

/// Creates a one-click timestamped `.fworld` snapshot in `backups/`.
#[tauri::command]
fn create_snapshot() -> Result<String, String> {
    let config: super::Config = std::fs::read_to_string("ferrite.toml")
        .ok()
        .and_then(|s| toml::from_str(&s).ok())
        .unwrap_or_default();
    let world_path = config
        .world
        .unwrap_or_else(|| std::path::PathBuf::from("world"));
    let fworld = ferrite_server::backup::resolve_fworld_path(&world_path);
    let created = ferrite_server::backup::create_fworld_snapshot(
        &fworld,
        std::path::Path::new("backups"),
        config.backup_keep.max(6),
    )
    .map_err(|e| format!("스냅샷 생성 실패: {e}"))?;
    Ok(created.display().to_string())
}

#[tauri::command]
fn dashboard_snapshot() -> ferrite_server::metrics::Dashboard {
    ferrite_server::metrics::dashboard()
}

/// The raw `ferrite.toml` for the advanced editor (empty when it does not exist yet).
#[tauri::command]
fn read_config_file() -> Result<String, String> {
    match std::fs::read_to_string("ferrite.toml") {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(format!("ferrite.toml을 읽을 수 없습니다: {error}")),
    }
}

/// Validates `text` as a `Config` before replacing `ferrite.toml`, keeping a `.bak` copy.
#[tauri::command]
fn write_config_file(text: String, state: State<'_, GuiState>) -> Result<(), String> {
    if state.active.load(Ordering::SeqCst) {
        return Err("서버가 실행 중일 때는 설정 파일을 저장할 수 없습니다.".to_owned());
    }
    toml::from_str::<super::Config>(&text).map_err(|error| format!("설정 형식 오류: {error}"))?;
    if std::path::Path::new("ferrite.toml").exists() {
        let _ = std::fs::copy("ferrite.toml", "ferrite.toml.bak");
    }
    std::fs::write("ferrite.toml", text).map_err(|error| format!("저장 실패: {error}"))
}

#[tauri::command]
fn plugins_snapshot() -> ferrite_server::gui_plugins::PluginSnapshot {
    ferrite_server::gui_plugins::snapshot()
}

#[tauri::command]
fn set_plugin_enabled(file: String, enabled: bool) -> Result<String, String> {
    ferrite_server::gui_plugins::set_enabled(&file, enabled)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PluginConfigFile {
    path: String,
    text: String,
}

#[tauri::command]
fn plugin_config_read(name: String) -> Result<PluginConfigFile, String> {
    let (path, text) = ferrite_server::gui_plugins::read_config(&name)?;
    Ok(PluginConfigFile { path, text })
}

#[tauri::command]
fn plugin_config_write(name: String, text: String) -> Result<String, String> {
    ferrite_server::gui_plugins::write_config(&name, &text)
}

#[tauri::command]
fn plugin_convert(file: String) -> Result<(), String> {
    ferrite_server::gui_plugins::start_conversion(&file)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ToolOutput {
    tool: String,
    line: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ToolFinished {
    tool: String,
    code: Option<i32>,
    success: bool,
}

/// Runs one of the command-line tools bundled next to the launcher and streams its output to
/// the UI, so fetch/convert/plugin-convert no longer need a separate terminal.
#[tauri::command]
async fn run_tool(app: AppHandle, tool: String, args: Vec<String>) -> Result<(), String> {
    let name = match tool.as_str() {
        "fetch" => "ferrite-fetch",
        "convert" => "ferrite-convert",
        "plugin-convert" => "ferrite-plugin-convert",
        other => return Err(format!("알 수 없는 도구입니다: {other}")),
    };
    let exe = std::env::current_exe()
        .map_err(|error| format!("실행 경로를 찾을 수 없습니다: {error}"))?;
    let dir = exe
        .parent()
        .ok_or_else(|| "실행 폴더를 찾을 수 없습니다.".to_owned())?;
    let path = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if !path.is_file() {
        return Err(format!(
            "{name} 이(가) 실행기 옆에 없습니다: {}",
            path.display()
        ));
    }
    let mut command = tokio::process::Command::new(&path);
    command
        .args(&args)
        .current_dir(dir)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    // CREATE_NO_WINDOW: a GUI launcher must not flash a console for every tool run.
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let mut child = command
        .spawn()
        .map_err(|error| format!("{name} 실행 실패: {error}"))?;
    let mut readers = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        let app = app.clone();
        let tool = tool.clone();
        readers.push(tokio::spawn(async move {
            let mut lines = tokio::io::BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = app.emit(
                    "tool-output",
                    ToolOutput {
                        tool: tool.clone(),
                        line,
                    },
                );
            }
        }));
    }
    if let Some(stderr) = child.stderr.take() {
        let app = app.clone();
        let tool = tool.clone();
        readers.push(tokio::spawn(async move {
            let mut lines = tokio::io::BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = app.emit(
                    "tool-output",
                    ToolOutput {
                        tool: tool.clone(),
                        line,
                    },
                );
            }
        }));
    }
    let status = child
        .wait()
        .await
        .map_err(|error| format!("{name} 종료 대기 실패: {error}"))?;
    for reader in readers {
        let _ = reader.await;
    }
    let _ = app.emit(
        "tool-finished",
        ToolFinished {
            tool,
            code: status.code(),
            success: status.success(),
        },
    );
    Ok(())
}

#[tauri::command]
fn item_catalog() -> Vec<ferrite_server::gui_items::ItemEntry> {
    ferrite_server::gui_items::catalog()
}

#[tauri::command]
fn players_snapshot() -> Vec<ferrite_server::metrics::LivePlayer> {
    ferrite_server::metrics::players()
}

/// Every value currently in `ferrite.toml`, so the GUI can edit the whole file without a
/// hand-written field for each key.
#[tauri::command]
fn read_config_values() -> Result<toml::Value, String> {
    let raw = std::fs::read_to_string("ferrite.toml")
        .unwrap_or_else(|_| super::DEFAULT_CONFIG.to_owned());
    toml::from_str(&raw).map_err(|error| format!("ferrite.toml 파싱 오류: {error}"))
}

fn json_to_toml(value: serde_json::Value) -> Result<toml::Value, String> {
    Ok(match value {
        serde_json::Value::Null => return Err("null 값은 설정할 수 없습니다.".into()),
        serde_json::Value::Bool(value) => toml::Value::Boolean(value),
        serde_json::Value::Number(value) => {
            if let Some(integer) = value.as_i64() {
                toml::Value::Integer(integer)
            } else if let Some(float) = value.as_f64() {
                toml::Value::Float(float)
            } else {
                return Err("숫자 범위를 벗어났습니다.".into());
            }
        }
        serde_json::Value::String(value) => toml::Value::String(value),
        serde_json::Value::Array(values) => toml::Value::Array(
            values
                .into_iter()
                .map(json_to_toml)
                .collect::<Result<_, _>>()?,
        ),
        serde_json::Value::Object(values) => {
            let mut table = toml::Table::new();
            for (key, value) in values {
                table.insert(key, json_to_toml(value)?);
            }
            toml::Value::Table(table)
        }
    })
}

fn merge_config(
    table: &mut toml::Table,
    updates: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), String> {
    for (key, value) in updates {
        if key.contains('.') {
            let mut parts = key.split('.');
            let Some(first) = parts.next() else { continue };
            let rest: Vec<&str> = parts.collect();
            let entry = table
                .entry(first.to_owned())
                .or_insert_with(|| toml::Value::Table(toml::Table::new()));
            let Some(child) = entry.as_table_mut() else {
                return Err(format!("{first}은(는) 테이블이 아닙니다."));
            };
            let nested = rest.join(".");
            merge_config(
                child,
                &serde_json::Map::from_iter([(nested, value.clone())]),
            )?;
            continue;
        }
        if let serde_json::Value::Object(children) = value {
            let entry = table
                .entry(key.clone())
                .or_insert_with(|| toml::Value::Table(toml::Table::new()));
            let Some(child) = entry.as_table_mut() else {
                return Err(format!("{key}은(는) 테이블이 아닙니다."));
            };
            merge_config(child, children)?;
        } else {
            table.insert(key.clone(), json_to_toml(value.clone())?);
        }
    }
    Ok(())
}

/// Merges GUI edits into `ferrite.toml` and validates the result as the real `Config`.
#[tauri::command]
fn save_config_values(
    updates: serde_json::Value,
    state: State<'_, GuiState>,
) -> Result<(), String> {
    if state.active.load(Ordering::SeqCst) {
        return Err("서버가 실행 중일 때는 설정 파일을 저장할 수 없습니다.".to_owned());
    }
    let raw = std::fs::read_to_string("ferrite.toml")
        .unwrap_or_else(|_| super::DEFAULT_CONFIG.to_owned());
    let mut table: toml::Table =
        toml::from_str(&raw).map_err(|error| format!("ferrite.toml 파싱 오류: {error}"))?;
    let object = updates
        .as_object()
        .ok_or_else(|| "설정 업데이트는 객체여야 합니다.".to_owned())?;
    merge_config(&mut table, object)?;
    let rendered =
        toml::to_string_pretty(&table).map_err(|error| format!("TOML 직렬화 오류: {error}"))?;
    toml::from_str::<super::Config>(&rendered)
        .map_err(|error| format!("설정 검증 오류: {error}"))?;
    if std::path::Path::new("ferrite.toml").exists() {
        let _ = std::fs::copy("ferrite.toml", "ferrite.toml.bak");
    }
    std::fs::write("ferrite.toml", rendered).map_err(|error| format!("저장 실패: {error}"))
}

#[tauri::command]
fn request_close(app: AppHandle) {
    begin_shutdown(&app);
}

fn begin_shutdown(app: &AppHandle) {
    let state = app.state::<GuiState>();
    if state.closing.swap(true, Ordering::SeqCst) {
        return;
    }
    if !state.active.load(Ordering::SeqCst) {
        app.exit(0);
        return;
    }
    if !state.stopping.load(Ordering::SeqCst) && !confirm_shutdown() {
        state.closing.store(false, Ordering::SeqCst);
        return;
    }

    let sent = state
        .sender()
        .ok()
        .is_some_and(|sender| sender.send(Action::Exit).is_ok());
    if !sent {
        app.exit(0);
        return;
    }

    // A wedged server must not leave an invisible window behind forever.
    let timeout_app = app.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(30));
        timeout_app.exit(0);
    });
}

#[derive(Clone)]
struct GuiLogWriter(Sender<UiMessage>);

struct GuiLogBuffer {
    sender: Sender<UiMessage>,
    bytes: Vec<u8>,
}

impl<'a> MakeWriter<'a> for GuiLogWriter {
    type Writer = GuiLogBuffer;

    fn make_writer(&'a self) -> Self::Writer {
        GuiLogBuffer {
            sender: self.0.clone(),
            bytes: Vec::with_capacity(256),
        }
    }
}

impl Write for GuiLogBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if !self.bytes.is_empty() {
            let line = String::from_utf8_lossy(&self.bytes).trim_end().to_owned();
            self.bytes.clear();
            if !line.is_empty() {
                let _ = self.sender.send(UiMessage::Log(line));
            }
        }
        Ok(())
    }
}

impl Drop for GuiLogBuffer {
    fn drop(&mut self) {
        let _ = self.flush();
    }
}

struct RunningServer {
    commands: tokio::sync::mpsc::UnboundedSender<String>,
    thread: thread::JoinHandle<()>,
    started: Option<oneshot::Receiver<()>>,
    cancelled: Arc<AtomicBool>,
}

fn server_manager(actions: Receiver<Action>, messages: Sender<UiMessage>) {
    let mut running: Option<RunningServer> = None;
    let mut exiting = false;

    while !exiting || running.is_some() {
        match actions.recv_timeout(Duration::from_millis(100)) {
            Ok(Action::Start(options)) if running.is_none() => {
                let (command_tx, command_rx) = tokio::sync::mpsc::unbounded_channel();
                let (started_tx, started_rx) = oneshot::channel();
                let cancelled = Arc::new(AtomicBool::new(false));
                let startup_cancelled = Arc::clone(&cancelled);
                let failure_tx = messages.clone();
                let server_thread = thread::Builder::new()
                    .name("ferrite-server-runtime".into())
                    .spawn(move || {
                        let requested_threads = options.threads.filter(|&n| n > 0);
                        let mut builder = tokio::runtime::Builder::new_multi_thread();
                        builder.enable_all();
                        if let Some(threads) = requested_threads {
                            builder.worker_threads(threads);
                        }
                        let result = builder.build().map(|runtime| {
                            runtime.block_on(run_server(
                                command_rx,
                                Some(started_tx),
                                Some(startup_cancelled),
                                options,
                            ))
                        });
                        match result {
                            Ok(Ok(())) => {}
                            Ok(Err(error)) => {
                                let chain = format!("{error:#}");
                                tracing::error!(error = %chain, "server stopped with an error");
                                let _ = failure_tx.send(UiMessage::ServerFailed(
                                    ferrite_server::gui_errors::classify_start_error(&chain),
                                ));
                            }
                            Err(error) => {
                                tracing::error!(%error, "could not create the server runtime");
                                let _ = failure_tx.send(UiMessage::ServerFailed(
                                    ferrite_server::gui_errors::classify_start_error(&format!(
                                        "could not create the server runtime: {error}"
                                    )),
                                ));
                            }
                        }
                    });

                match server_thread {
                    Ok(server_thread) => {
                        running = Some(RunningServer {
                            commands: command_tx,
                            thread: server_thread,
                            started: Some(started_rx),
                            cancelled,
                        });
                    }
                    Err(error) => {
                        tracing::error!(%error, "could not start the server thread");
                        let _ = messages.send(UiMessage::ServerStopped);
                    }
                }
            }
            Ok(Action::Stop) => {
                if let Some(server) = &running {
                    server.cancelled.store(true, Ordering::SeqCst);
                    let _ = server.commands.send("stop".into());
                }
            }
            Ok(Action::Command(command)) => {
                if let Some(server) = &running {
                    let _ = server.commands.send(command);
                }
            }
            Ok(Action::Exit) => {
                exiting = true;
                if let Some(server) = &running {
                    server.cancelled.store(true, Ordering::SeqCst);
                    let _ = server.commands.send("stop".into());
                }
            }
            Ok(Action::Start(_)) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                exiting = true;
                if let Some(server) = &running {
                    let _ = server.commands.send("stop".into());
                }
            }
        }

        if let Some(server) = &mut running {
            let started = server.started.as_mut().map(oneshot::Receiver::try_recv);
            match started {
                Some(Ok(())) => {
                    server.started = None;
                    let _ = messages.send(UiMessage::ServerStarted);
                }
                Some(Err(oneshot::error::TryRecvError::Closed)) => {
                    server.started = None;
                }
                _ => {}
            }
        }

        if running
            .as_ref()
            .is_some_and(|server| server.thread.is_finished())
            && let Some(server) = running.take()
        {
            let _ = server.thread.join();
            let _ = messages.send(UiMessage::ServerStopped);
        }
    }
}

fn forward_messages(app: AppHandle, messages: Receiver<UiMessage>) {
    // The dashboard chip and graphs refresh once a second while the app is open.
    let metrics_app = app.clone();
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_secs(1));
            let dashboard = ferrite_server::metrics::dashboard();
            if dashboard.running {
                let _ = metrics_app.emit(
                    "server-metrics",
                    serde_json::json!({ "tps": dashboard.tps_5s, "mspt": dashboard.mspt_avg }),
                );
                let _ = metrics_app.emit("server-players", ferrite_server::metrics::players());
            }
            let _ = metrics_app.emit("server-dashboard", dashboard);
        }
    });
    while let Ok(message) = messages.recv() {
        match message {
            UiMessage::Log(line) => {
                let _ = app.emit("server-log", line);
            }
            UiMessage::ServerStarted => {
                let _ = app.emit("server-started", ());
            }
            UiMessage::ServerFailed(failure) => {
                let _ = app.emit("server-error", failure);
            }
            UiMessage::ServerStopped => {
                let state = app.state::<GuiState>();
                state.active.store(false, Ordering::SeqCst);
                state.stopping.store(false, Ordering::SeqCst);
                let closing = state.closing.load(Ordering::SeqCst);
                let _ = app.emit("server-stopped", ());
                if closing {
                    app.exit(0);
                }
            }
        }
    }
}

pub(super) fn run() -> anyhow::Result<()> {
    let executable = std::env::current_exe().context("locating ferrite-server.exe")?;
    if let Some(directory) = executable.parent() {
        std::env::set_current_dir(directory)
            .with_context(|| format!("using server directory {}", directory.display()))?;
    }

    let (actions_tx, actions_rx) = mpsc::channel();
    let (messages_tx, messages_rx) = mpsc::channel();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_ansi(false)
        .with_writer(GuiLogWriter(messages_tx.clone()))
        .try_init()
        .map_err(|error| anyhow::anyhow!("initializing GUI log capture: {error}"))?;

    tauri::Builder::default()
        .manage(GuiState {
            actions: Mutex::new(Some(actions_tx)),
            active: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            closing: AtomicBool::new(false),
            log_lang: Mutex::new(None),
        })
        .invoke_handler(tauri::generate_handler![
            server_info,
            start_server,
            stop_server,
            send_command,
            set_log_language,
            save_settings,
            create_snapshot,
            dashboard_snapshot,
            read_config_file,
            write_config_file,
            plugins_snapshot,
            set_plugin_enabled,
            plugin_config_read,
            plugin_config_write,
            plugin_convert,
            run_tool,
            item_catalog,
            players_snapshot,
            read_config_values,
            save_config_values,
            request_close
        ])
        .setup(move |app| {
            let manager_handle = app.handle().clone();
            thread::Builder::new()
                .name("ferrite-server-manager".into())
                .spawn(move || server_manager(actions_rx, messages_tx))?;
            thread::Builder::new()
                .name("ferrite-ui-events".into())
                .spawn(move || forward_messages(manager_handle, messages_rx))?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                begin_shutdown(window.app_handle());
            }
        })
        .run(tauri::generate_context!())
        .map_err(|error| anyhow::anyhow!("running the Ferrite window: {error}"))
}

#[cfg(not(windows))]
fn confirm_shutdown() -> bool {
    // GTK has no blocking native prompt here; the window close button is the confirmation.
    true
}

#[cfg(windows)]
fn confirm_shutdown() -> bool {
    let title: Vec<u16> = "Ferrite 서버 종료\0".encode_utf16().collect();
    let body: Vec<u16> = "서버를 저장하고 종료할까요?\n\n저장이 끝날 때까지 창이 열려 있습니다.\0"
        .encode_utf16()
        .collect();
    // MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2: closing must not save by accident.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            body.as_ptr(),
            title.as_ptr(),
            0x0000_0004 | 0x0000_0020 | 0x0000_0100,
        ) == 6
    }
}

#[cfg(not(windows))]
pub(super) fn fatal_error(message: &str) {
    eprintln!("{message}");
}

#[cfg(windows)]
pub(super) fn fatal_error(message: &str) {
    let title: Vec<u16> = "Ferrite Server\0".encode_utf16().collect();
    let body: Vec<u16> = format!("{message}\0").encode_utf16().collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            body.as_ptr(),
            title.as_ptr(),
            0x0000_0010,
        );
    }
}

#[cfg(windows)]
#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBoxW(
        hwnd: *mut std::ffi::c_void,
        text: *const u16,
        caption: *const u16,
        kind: u32,
    ) -> i32;
}
