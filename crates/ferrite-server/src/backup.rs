//! Automatic and on-demand rolling `.fworld` snapshot backups.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Resolves the `.fworld` file path from a configured world path (e.g. `"world"` -> `"world.fworld"`).
pub fn resolve_fworld_path(world: &Path) -> PathBuf {
    if world.extension().is_some_and(|ext| ext == "fworld") {
        world.to_path_buf()
    } else {
        let mut os = world.as_os_str().to_os_string();
        os.push(".fworld");
        PathBuf::from(os)
    }
}

/// Atomically copies `fworld_path` into `backup_dir/<stem>-<unix_secs>.fworld` and prunes
/// older snapshots beyond `keep` (when `keep > 0`).
pub fn create_fworld_snapshot(
    fworld_path: &Path,
    backup_dir: &Path,
    keep: usize,
) -> std::io::Result<PathBuf> {
    if !fworld_path.exists() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("world blob not found: {}", fworld_path.display()),
        ));
    }
    std::fs::create_dir_all(backup_dir)?;
    let stem = fworld_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("world");
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let dest = backup_dir.join(format!("{stem}-{ts}.fworld"));
    let tmp = backup_dir.join(format!(".{stem}-{ts}.fworld.tmp"));
    std::fs::copy(fworld_path, &tmp)?;
    std::fs::rename(&tmp, &dest)?;

    if keep > 0 {
        prune_old_snapshots(backup_dir, stem, keep);
    }
    Ok(dest)
}

fn prune_old_snapshots(backup_dir: &Path, stem: &str, keep: usize) {
    let prefix = format!("{stem}-");
    let Ok(entries) = std::fs::read_dir(backup_dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|ext| ext == "fworld")
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(&prefix))
        })
        .collect();
    files.sort();
    while files.len() > keep {
        let oldest = files.remove(0);
        let _ = std::fs::remove_file(oldest);
    }
}

/// Spawns a background Tokio task taking rolling `.fworld` snapshots every `interval_mins` minutes.
pub fn spawn_rolling_snapshots(
    fworld_path: PathBuf,
    backup_dir: PathBuf,
    interval_mins: u64,
    keep: usize,
) -> Option<tokio::task::JoinHandle<()>> {
    if interval_mins == 0 {
        return None;
    }
    let period = Duration::from_secs(interval_mins.saturating_mul(60));
    Some(tokio::spawn(async move {
        let mut interval = tokio::time::interval(period);
        interval.tick().await; // skip immediate tick at boot
        loop {
            interval.tick().await;
            let src = fworld_path.clone();
            let dst = backup_dir.clone();
            match tokio::task::spawn_blocking(move || create_fworld_snapshot(&src, &dst, keep))
                .await
            {
                Ok(Ok(path)) => {
                    tracing::info!(snapshot = %path.display(), keep, "created rolling .fworld snapshot");
                }
                Ok(Err(err)) if err.kind() == std::io::ErrorKind::NotFound => {
                    tracing::debug!(%err, "skipping rolling snapshot: .fworld not yet written");
                }
                Ok(Err(err)) => {
                    tracing::warn!(%err, "rolling .fworld snapshot failed");
                }
                Err(err) => {
                    tracing::warn!(%err, "rolling snapshot worker join error");
                }
            }
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_fworld_appends_extension_once() {
        assert_eq!(
            resolve_fworld_path(Path::new("world")),
            PathBuf::from("world.fworld")
        );
        assert_eq!(
            resolve_fworld_path(Path::new("world.fworld")),
            PathBuf::from("world.fworld")
        );
    }

    #[test]
    fn snapshot_copies_and_prunes_oldest() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("world.fworld");
        let backups = dir.path().join("backups");
        std::fs::write(&src, b"FWRD-test").unwrap();
        std::fs::create_dir_all(&backups).unwrap();
        std::fs::write(backups.join("world-1.fworld"), b"old1").unwrap();
        std::fs::write(backups.join("world-2.fworld"), b"old2").unwrap();
        let created = create_fworld_snapshot(&src, &backups, 2).unwrap();
        assert!(created.exists());
        assert!(!backups.join("world-1.fworld").exists());
    }
}
