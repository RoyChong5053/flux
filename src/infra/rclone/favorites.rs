//! The saved rclone favorites list, persisted as JSON next to the Flux config.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

/// A single saved rclone remote location.
///
/// `remote` and `path` are the two halves of an rclone location (`m64` and
/// `/data/backup` -> `m64:/data/backup`). `label` is the human-facing sidebar
/// name. The mountpoint is derived deterministically from `remote`+`path`
/// (see [`crate::infra::rclone::paths`]) so the same favorite always mounts in
/// the same place.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Favorite {
    pub id: String,
    pub label: String,
    pub remote: String,
    pub path: String,
}

impl Favorite {
    /// The `remote:path` location string passed to `rclone`.
    pub fn remote_uri(&self) -> String {
        if self.path.starts_with(':') {
            // Already stored as `remote:/path`; keep the trailing colon handling.
            format!("{}:{}", self.remote, self.path.trim_start_matches('/'))
        } else if self.path.is_empty() {
            format!("{}:", self.remote)
        } else {
            format!("{}:{}", self.remote, self.path)
        }
    }

    /// The deterministic mountpoint directory for this favorite.
    pub fn mountpoint(&self) -> PathBuf {
        crate::infra::rclone::paths::mountpoint_for(&self.remote, &self.path)
    }

    /// The log file for this favorite's mount.
    pub fn log_path(&self) -> PathBuf {
        crate::infra::rclone::paths::log_for(&self.remote, &self.path)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FavoritesFile {
    version: u32,
    #[serde(default)]
    favorites: Vec<Favorite>,
}

/// Absolute path to the favorites JSON (`~/.config/flux/rclone-favorites.json`).
pub fn favorites_file() -> PathBuf {
    let config_dir = if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME") {
        let dir = PathBuf::from(dir);
        if !dir.as_os_str().is_empty() {
            dir
        } else {
            config_home()
        }
    } else {
        config_home()
    };
    config_dir.join("flux").join("rclone-favorites.json")
}

fn config_home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(".config")
}

/// Load saved favorites, tolerating a missing or corrupt file.
pub fn load_favorites() -> Vec<Favorite> {
    let path = favorites_file();
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
            eprintln!("[rclone] failed to parse {}: {e}", path.display());
            Vec::new()
        }),
        Err(_) => Vec::new(),
    }
}

/// Persist the favorites list as pretty JSON.
pub fn save_favorites(favorites: &[Favorite]) {
    let path = favorites_file();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let file = FavoritesFile {
        version: 1,
        favorites: favorites.to_vec(),
    };
    if let Ok(json) = serde_json::to_string_pretty(&file) {
        let _ = std::fs::write(&path, json);
    }
}

/// A short, process-unique id for a favorite. Not cryptographic; collisions are
/// astronomically unlikely given the nanosecond timestamp + per-process counter.
pub fn new_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("fav_{nanos}_{n}")
}
