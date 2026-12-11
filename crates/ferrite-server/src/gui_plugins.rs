//! Desktop plugin catalog for the Tauri UI.
//!
//! The GUI never guesses whether a jar is running: it asks the embedded
//! [`ferrite_plugin_host::PluginHost`] for its loaded plugins and pairs that with the jars and
//! native libraries on disk. Hot enable/disable uses the host's runtime loader, so no server
//! restart is needed when the JVM host is up.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde::Serialize;

/// One card in the plugin tab.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginCard {
    /// Plugin name from `plugin.yml`, or the native library stem.
    pub name: String,
    pub version: String,
    pub description: String,
    pub authors: String,
    /// `jvm`, `native`, or `unknown`.
    pub runtime: String,
    /// Absolute jar/library path.
    pub file: String,
    pub enabled: bool,
    pub loaded: bool,
    /// `running`, `ready`, `disabled`, `failed`, or `native`.
    pub status: String,
    pub error: Option<String>,
    /// Single-letter avatar shown when the jar has no icon.
    pub icon: String,
    /// `data:` URL for `icon.png` from the jar or its data folder.
    pub image: Option<String>,
    /// HSL hue used for the avatar background.
    pub hue: u16,
    /// `plugins/<name>/config.yml` when one exists (or can be created).
    pub config_path: Option<String>,
    pub conversion: Option<Conversion>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversion {
    /// `queued`, `running`, `built`, `fallback`, or `failed`.
    pub state: String,
    pub detail: String,
    pub output: Option<String>,
    /// Coarse completion percentage (0, 5, 20, 100) so the card can show a progress bar.
    #[serde(default)]
    pub progress: u8,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSnapshot {
    pub dir: String,
    pub enabled: bool,
    pub host_running: bool,
    pub auto_convert: bool,
    pub plugins: Vec<PluginCard>,
}

static CONVERSIONS: OnceLock<Mutex<HashMap<String, Conversion>>> = OnceLock::new();

/// Coarse completion percentage for a conversion state, so the card can draw a progress bar.
/// Terminal states (`built`, `fallback`, `failed`) are always complete.
pub fn conversion_progress(state: &str) -> u8 {
    match state {
        "queued" => 5,
        "running" => 20,
        "built" | "fallback" | "failed" => 100,
        _ => 0,
    }
}

fn conversions() -> &'static Mutex<HashMap<String, Conversion>> {
    CONVERSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Reads `[plugins]` from `ferrite.toml` without requiring the binary's private `Config`.
fn plugin_settings(root: &Path) -> (PathBuf, bool, bool) {
    let raw = std::fs::read_to_string(root.join("ferrite.toml")).unwrap_or_default();
    let table: toml::Value = toml::from_str(&raw).unwrap_or(toml::Value::Table(Default::default()));
    let plugins = table.get("plugins");
    let dir = plugins
        .and_then(|value| value.get("dir"))
        .and_then(toml::Value::as_str)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("plugins"));
    let enabled = plugins
        .and_then(|value| value.get("enabled"))
        .and_then(toml::Value::as_bool)
        .unwrap_or(false);
    let auto_convert = plugins
        .and_then(|value| value.get("auto-convert-native"))
        .and_then(toml::Value::as_bool)
        .unwrap_or(true);
    (root.join(dir), enabled, auto_convert)
}

fn hue(name: &str) -> u16 {
    let mut hash = 0u32;
    for byte in name.bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(u32::from(byte));
    }
    (hash % 360) as u16
}

/// Reads a plugin icon from `icon.png` inside the jar, falling back to `plugins/<name>/icon.png`.
/// The dashboard shows a letter avatar when neither exists.
fn plugin_image(jar: &Path, name: &str) -> Option<String> {
    use base64::Engine;
    let encode = |bytes: Vec<u8>| {
        Some(format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        ))
    };
    if let Ok(file) = std::fs::File::open(jar)
        && let Ok(mut zip) = zip::ZipArchive::new(file)
        && let Ok(mut entry) = zip.by_name("icon.png")
        && entry.size() <= 512 * 1024
    {
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        if std::io::Read::read_to_end(&mut entry, &mut bytes).is_ok() {
            return encode(bytes);
        }
    }
    let data_icon = plugin_settings(Path::new("."))
        .0
        .join(name)
        .join("icon.png");
    let bytes = std::fs::read(data_icon).ok()?;
    (bytes.len() <= 512 * 1024).then(|| encode(bytes)).flatten()
}

fn avatar(name: &str) -> String {
    name.chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".into())
}

/// Finds `plugins/<name>/config.yml` (or yaml/settings variants), case-insensitively.
fn plugin_config(name: &str) -> Option<PathBuf> {
    let safe = Path::new(name).file_name()?.to_str()? == name && !name.contains("..");
    if !safe {
        return None;
    }
    let root = plugin_settings(Path::new(".")).0;
    let dir = std::fs::read_dir(&root)
        .ok()
        .and_then(|entries| {
            entries
                .flatten()
                .find(|entry| {
                    entry.file_type().is_ok_and(|kind| kind.is_dir())
                        && entry
                            .file_name()
                            .to_string_lossy()
                            .eq_ignore_ascii_case(name)
                })
                .map(|entry| entry.path())
        })
        // A plugin without a data folder still gets an editable default; `write_config` creates
        // the directory. Without this the editor would refuse every plugin that never wrote one.
        .unwrap_or_else(|| root.join(name));
    ["config.yml", "config.yaml", "settings.yml", "settings.yaml"]
        .iter()
        .map(|file| dir.join(file))
        .find(|path| path.is_file())
        .or_else(|| Some(dir.join("config.yml")))
}

fn cards(dir: &Path, enabled: bool) -> Vec<PluginCard> {
    let host = ferrite_plugin_host::PluginHost::get();
    let loaded = host.as_ref().map(|host| host.loaded()).unwrap_or_default();
    let failures = host
        .as_ref()
        .map(|host| host.failures())
        .unwrap_or_default();
    let loaded_name = |name: &str| {
        loaded
            .iter()
            .find(|plugin| plugin.name.eq_ignore_ascii_case(name))
            .cloned()
    };
    let failure = |name: &str| {
        failures
            .iter()
            .find(|failure| {
                failure
                    .plugin
                    .as_deref()
                    .is_some_and(|plugin| plugin.eq_ignore_ascii_case(name))
            })
            .map(|failure| failure.error.clone())
    };
    let conversion_of = |file: &Path| {
        // `start_conversion` keys by canonical path; the catalog walks `./plugins`, so
        // canonicalize here or the card would never see its own conversion state.
        let key = file
            .canonicalize()
            .unwrap_or_else(|_| file.to_path_buf())
            .to_string_lossy()
            .to_string();
        conversions()
            .lock()
            .ok()
            .and_then(|map| map.get(&key).cloned())
    };

    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().to_string();
        let is_jar = file_name.to_ascii_lowercase().ends_with(".jar");
        let is_disabled = file_name.to_ascii_lowercase().ends_with(".jar.disabled");
        if !is_jar && !is_disabled {
            continue;
        }
        let meta = ferrite_plugin_meta::read_plugin_meta(&path).ok();
        let name = meta
            .as_ref()
            .map(|meta| meta.name.clone())
            .unwrap_or_else(|| {
                file_name
                    .trim_end_matches(".disabled")
                    .trim_end_matches(".jar")
                    .to_owned()
            });
        let running = loaded_name(&name);
        let error = failure(&name);
        let status = if is_disabled {
            "disabled"
        } else if running.is_some() {
            "running"
        } else if let Some(error) = &error {
            if error.is_empty() { "ready" } else { "failed" }
        } else if enabled {
            "ready"
        } else {
            "disabled"
        };
        out.push(PluginCard {
            version: meta
                .as_ref()
                .map(|meta| meta.version.clone())
                .unwrap_or_default(),
            description: meta
                .as_ref()
                .and_then(|meta| meta.description.clone())
                .unwrap_or_default(),
            authors: meta
                .as_ref()
                .map(|meta| meta.authors.join(", "))
                .unwrap_or_default(),
            runtime: "jvm".into(),
            enabled: !is_disabled && enabled,
            loaded: running.is_some(),
            status: status.into(),
            error,
            icon: avatar(&name),
            image: plugin_image(&path, &name),
            hue: hue(&name),
            config_path: plugin_config(&name).map(|path| path.display().to_string()),
            conversion: conversion_of(&path),
            file: path.display().to_string(),
            name,
        });
    }

    // Native libraries built by `ferrite-plugin-convert` live in `plugins/native/`.
    let native_dir = dir.join("native");
    if let Ok(entries) = std::fs::read_dir(&native_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let extension = path
                .extension()
                .and_then(|extension| extension.to_str())
                .unwrap_or_default();
            if !matches!(extension, "dll" | "so" | "dylib") {
                continue;
            }
            let name = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().to_string())
                .unwrap_or_else(|| "native".into());
            let native_loaded = loaded_name(&name);
            out.push(PluginCard {
                name: name.clone(),
                version: "native".into(),
                description: "zero-JNI C-ABI v2 Rust plugin".into(),
                authors: "ferrite-plugin-convert".into(),
                runtime: "native".into(),
                file: path.display().to_string(),
                enabled: true,
                loaded: native_loaded.is_some(),
                status: if native_loaded.is_some() {
                    "native"
                } else {
                    "ready"
                }
                .into(),
                error: None,
                icon: avatar(&name),
                image: plugin_image(&path, &name),
                hue: hue(&name),
                config_path: plugin_config(&name).map(|path| path.display().to_string()),
                conversion: None,
            });
        }
    }
    out.sort_by_key(|left| left.name.to_lowercase());
    out
}

/// The plugin catalog for the GUI.
pub fn snapshot() -> PluginSnapshot {
    let (dir, enabled, auto_convert) = plugin_settings(Path::new("."));
    PluginSnapshot {
        dir: dir.display().to_string(),
        enabled,
        host_running: ferrite_plugin_host::PluginHost::get().is_some_and(|host| host.is_running()),
        auto_convert,
        plugins: cards(&dir, enabled),
    }
}

/// Resolves a GUI-supplied file inside the configured plugin directory.
fn plugin_file(file: &str) -> Result<PathBuf, String> {
    let (dir, _, _) = plugin_settings(Path::new("."));
    let path = PathBuf::from(file);
    // The catalog hands the UI `plugins/foo.jar` (a path relative to the server root), so
    // joining `plugins` again produced `plugins/plugins/foo.jar` and every hot-swap and
    // conversion failed with "file not found". Use an existing relative path as-is.
    let path = if path.is_absolute() || path.exists() {
        path
    } else {
        dir.join(path)
    };
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("플러그인 파일을 찾을 수 없습니다: {error}"))?;
    let root = dir
        .canonicalize()
        .map_err(|error| format!("플러그인 폴더를 찾을 수 없습니다: {error}"))?;
    if !canonical.starts_with(&root) {
        return Err("플러그인 폴더 밖의 파일은 다룰 수 없습니다.".into());
    }
    Ok(canonical)
}

/// Turns on the `[plugins] enabled` switch so a plugin enabled from the GUI is scanned on the
/// next start even when the host was off.
fn ensure_host_enabled() -> Result<(), String> {
    let path = Path::new("ferrite.toml");
    let raw = std::fs::read_to_string(path).unwrap_or_default();
    let mut table: toml::Table =
        toml::from_str(&raw).map_err(|error| format!("ferrite.toml 파싱 오류: {error}"))?;
    let plugins = table
        .entry("plugins".to_owned())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    let Some(plugins) = plugins.as_table_mut() else {
        return Err("plugins 설정이 테이블이 아닙니다.".into());
    };
    if plugins.get("enabled").and_then(toml::Value::as_bool) != Some(true) {
        plugins.insert("enabled".to_owned(), toml::Value::Boolean(true));
        let rendered =
            toml::to_string_pretty(&table).map_err(|error| format!("TOML 직렬화 오류: {error}"))?;
        if path.exists() {
            let _ = std::fs::copy(path, "ferrite.toml.bak");
        }
        std::fs::write(path, rendered).map_err(|error| format!("설정 저장 실패: {error}"))?;
    }
    Ok(())
}

/// Enables or disables one jar. A running JVM host is hot-unloaded/hot-loaded; otherwise the
/// `.jar` / `.jar.disabled` rename decides whether the next start loads it.
pub fn set_enabled(file: &str, enable: bool) -> Result<String, String> {
    let path = plugin_file(file)?;
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .ok_or_else(|| "플러그인 파일 이름이 없습니다.".to_owned())?;
    let meta = ferrite_plugin_meta::read_plugin_meta(&path).ok();
    let name = meta.as_ref().map(|meta| meta.name.clone());

    if enable {
        ensure_host_enabled()?;
        let jar = if file_name.ends_with(".disabled") {
            let jar = path.with_file_name(file_name.trim_end_matches(".disabled"));
            std::fs::rename(&path, &jar).map_err(|error| format!("이름 변경 실패: {error}"))?;
            jar
        } else {
            path
        };
        if let Some(host) = ferrite_plugin_host::PluginHost::get()
            && host.is_running()
        {
            let info = host
                .load_jar_at_runtime(&jar)
                .map_err(|error| format!("핫 로드 실패: {error}"))?;
            return Ok(format!(
                "{} v{} 플러그인을 활성화했습니다.",
                info.name, info.version
            ));
        }
        return Ok("다음 서버 시작 때 플러그인을 불러옵니다.".into());
    }

    if let (Some(host), Some(name)) = (ferrite_plugin_host::PluginHost::get(), name.as_deref())
        && host.is_running()
    {
        host.unload_plugin(name)
            .map_err(|error| format!("핫 언로드 실패: {error}"))?;
    }
    if !file_name.ends_with(".disabled") {
        let disabled = path.with_file_name(format!("{file_name}.disabled"));
        std::fs::rename(&path, &disabled).map_err(|error| format!("이름 변경 실패: {error}"))?;
    }
    Ok("플러그인을 비활성화했습니다.".into())
}

/// Reads a plugin's `config.yml`; a missing file returns an empty editable default.
pub fn read_config(name: &str) -> Result<(String, String), String> {
    let path = plugin_config(name)
        .ok_or_else(|| "플러그인 이름에서 설정 경로를 만들 수 없습니다.".to_owned())?;
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("설정을 읽을 수 없습니다: {error}")),
    };
    Ok((path.display().to_string(), text))
}

/// Replaces a plugin's `config.yml`, keeping one `.bak` copy.
pub fn write_config(name: &str, text: &str) -> Result<String, String> {
    let path = plugin_config(name)
        .ok_or_else(|| "플러그인 이름에서 설정 경로를 만들 수 없습니다.".to_owned())?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| format!("폴더 생성 실패: {error}"))?;
    }
    if path.exists() {
        let _ = std::fs::copy(&path, path.with_extension("yml.bak"));
    }
    std::fs::write(&path, text).map_err(|error| format!("설정 저장 실패: {error}"))?;
    Ok(path.display().to_string())
}

/// Starts a background `ferrite-plugin-convert auto-build`. The UI polls [`snapshot`] for the
/// result, so a large plugin never blocks the Tauri command thread.
pub fn start_conversion(file: &str) -> Result<(), String> {
    let jar = plugin_file(file)?;
    let key = jar.to_string_lossy().to_string();
    {
        let mut map = conversions()
            .lock()
            .map_err(|_| "변환 상태를 잠글 수 없습니다.".to_owned())?;
        if map
            .get(&key)
            .is_some_and(|state| matches!(state.state.as_str(), "queued" | "running"))
        {
            return Err("이미 변환 중입니다.".into());
        }
        map.insert(
            key.clone(),
            Conversion {
                state: "queued".into(),
                detail: "변환 대기 중".into(),
                output: None,
                progress: conversion_progress("queued"),
            },
        );
    }
    let out_dir = jar
        .parent()
        .unwrap_or_else(|| Path::new("plugins"))
        .join("native");
    std::thread::spawn(move || {
        if let Ok(mut map) = conversions().lock()
            && let Some(state) = map.get_mut(&key)
        {
            state.state = "running".into();
            state.detail = "바이트코드를 분석하고 Rust 네이티브 플러그인을 빌드하는 중".into();
            state.progress = conversion_progress("running");
        }
        let result = ferrite_plugin_convert::auto_build_native_plugin(&jar, &out_dir);
        if let Ok(mut map) = conversions().lock()
            && let Some(state) = map.get_mut(&key)
        {
            match result {
                Ok(ferrite_plugin_convert::AutoBuildOutcome::Built(path)) => {
                    state.state = "built".into();
                    state.detail = "Rust 네이티브 플러그인 생성 완료".into();
                    state.output = Some(path.display().to_string());
                    state.progress = conversion_progress(&state.state);
                }
                Ok(ferrite_plugin_convert::AutoBuildOutcome::FallbackToJvm(reason)) => {
                    state.state = "fallback".into();
                    state.detail = format!("JVM 호스트로 폴백: {reason}");
                    state.progress = conversion_progress(&state.state);
                }
                Err(error) => {
                    state.state = "failed".into();
                    state.detail = format!("변환 실패: {error}");
                    state.progress = conversion_progress(&state.state);
                }
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversion_progress_is_monotonic_and_terminal_states_are_complete() {
        let stages = ["queued", "running", "built"].map(conversion_progress);
        assert!(stages.windows(2).all(|pair| pair[0] < pair[1]));
        for terminal in ["built", "fallback", "failed"] {
            assert_eq!(conversion_progress(terminal), 100);
        }
        assert_eq!(conversion_progress("unknown-state"), 0);
    }
}
