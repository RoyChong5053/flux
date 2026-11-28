//! Where on-demand rclone mounts live and how a `remote:path` becomes a
//! filesystem path.

use std::path::{Path, PathBuf};

/// Base directory for on-demand mounts.
///
/// Mirrors the Nemo fork: use `/mnt/flux-rclone` when `/mnt` is writable by
/// the user, otherwise fall back to `<XDG_DATA_HOME>/flux-rclone/mounts`
/// (`~/.local/share/flux-rclone/mounts`). Override with `FLUX_RCLONE_MOUNT_BASE`.
pub fn mount_base() -> PathBuf {
    if let Ok(base) = std::env::var("FLUX_RCLONE_MOUNT_BASE") {
        if !base.trim().is_empty() {
            return PathBuf::from(base);
        }
    }
    if is_writable("/mnt") {
        PathBuf::from("/mnt/flux-rclone")
    } else {
        share_dir().join("flux-rclone").join("mounts")
    }
}

fn share_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_DATA_HOME") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(".local/share")
}

/// True when we can create a throwaway subdirectory under `p`.
fn is_writable(p: &str) -> bool {
    let base = Path::new(p);
    let test = base.join(".flux-rclone-write-test");
    match std::fs::create_dir_all(&test) {
        Ok(()) => {
            let _ = std::fs::remove_dir(&test);
            true
        }
        Err(_) => false,
    }
}

/// A filesystem-safe slug for a `remote:path`, used as the mountpoint subdir.
///
/// Two different remotes can never collide because the remote name is part of
/// the slug; two paths on the same remote are disambiguated by the path.
pub fn slug(remote: &str, path: &str) -> String {
    let mut out: String = remote
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(24)
        .collect();
    out.push('_');

    let trimmed = path.trim_matches('/');
    if trimmed.is_empty() {
        out.push_str("root");
    } else {
        let mut saw_char = false;
        for c in trimmed.chars() {
            if c == '/' {
                if saw_char {
                    out.push('_');
                    saw_char = false;
                }
            } else if c.is_alphanumeric() {
                out.push(c);
                saw_char = true;
            }
        }
        if !saw_char {
            out.push('_');
        }
    }
    out
}

/// The mountpoint directory for a `remote:path`.
pub fn mountpoint_for(remote: &str, path: &str) -> PathBuf {
    mount_base().join(slug(remote, path))
}

/// The log file for a `remote:path` mount (its stderr/stdout goes there).
pub fn log_for(remote: &str, path: &str) -> PathBuf {
    let cache = if let Some(dir) = std::env::var_os("XDG_CACHE_HOME") {
        let dir = PathBuf::from(dir);
        if !dir.as_os_str().is_empty() {
            dir
        } else {
            cache_home()
        }
    } else {
        cache_home()
    };
    cache.join("flux-rclone").join(format!("{}.log", slug(remote, path)))
}

fn cache_home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(".cache")
}
