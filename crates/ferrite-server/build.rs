fn main() {
    #[cfg(any(windows, target_os = "linux"))]
    tauri_build::build();
}
