//! [PATCH NOTE: LIVE-WORLD-BACKUP]
//! Non-blocking live world backup with automatic rotation (keeps latest `max_backups` snapshots).
//! Triggered via `/backup [label]` or periodic background schedule without stopping the server.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Result summary returned after a completed backup snapshot.
#[derive(Debug, Clone)]
pub struct BackupSummary {
    pub destination: PathBuf,
    pub files_copied: usize,
    pub total_bytes: u64,
    pub pruned_old: usize,
}

/// Copies `world_dir` into `backup_root/backup-<epoch>[-label]/` and prunes older snapshots
/// beyond `max_backups`. Safe to invoke on a `tokio::task::spawn_blocking` thread.
pub fn run_backup(
    world_dir: &Path,
    backup_root: &Path,
    label: Option<&str>,
    max_backups: usize,
) -> std::io::Result<BackupSummary> {
    fs::create_dir_all(backup_root)?;
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let safe_label = label
        .map(|s| {
            s.chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .take(32)
                .collect::<String>()
        })
        .filter(|s| !s.is_empty());
    let folder_name = match safe_label {
        Some(lbl) => format!("backup-{ts}-{lbl}"),
        None => format!("backup-{ts}"),
    };
    let dest = backup_root.join(folder_name);
    fs::create_dir_all(&dest)?;

    let mut files_copied = 0usize;
    let mut total_bytes = 0u64;
    if world_dir.exists() {
        copy_dir_recursive(world_dir, &dest, &mut files_copied, &mut total_bytes)?;
    }

    let pruned_old = prune_old_backups(backup_root, max_backups.max(1))?;
    Ok(BackupSummary {
        destination: dest,
        files_copied,
        total_bytes,
        pruned_old,
    })
}

fn copy_dir_recursive(
    src: &Path,
    dst: &Path,
    files: &mut usize,
    bytes: &mut u64,
) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == "session.lock" {
            continue;
        }
        let src_path = entry.path();
        let dst_path = dst.join(&name);
        let meta = entry.metadata()?;
        if meta.is_dir() {
            copy_dir_recursive(&src_path, &dst_path, files, bytes)?;
        } else if meta.is_file() {
            let copied = fs::copy(&src_path, &dst_path)?;
            *files += 1;
            *bytes += copied;
        }
    }
    Ok(())
}

fn prune_old_backups(backup_root: &Path, max_backups: usize) -> std::io::Result<usize> {
    let mut entries: Vec<PathBuf> = fs::read_dir(backup_root)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("backup-"))
        })
        .collect();
    entries.sort();
    let mut pruned = 0usize;
    while entries.len() > max_backups {
        let oldest = entries.remove(0);
        if fs::remove_dir_all(&oldest).is_ok() {
            pruned += 1;
        }
    }
    Ok(pruned)
}
