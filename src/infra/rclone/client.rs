//! The `rclone` subprocess commands Flux needs.
//!
//! Everything here is deliberately synchronous and short so it can run inside
//! a `relm4::spawn_blocking` worker without touching the GTK main loop.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Default mount options (borrowed from the tuned Nemo fork template). Tuned for
/// latency on slow remotes; a good starting point for SFTP and S3 alike.
fn mount_opts() -> Vec<String> {
    vec![
        "--vfs-cache-mode".into(),
        "full".into(),
        "--vfs-read-ahead".into(),
        "128M".into(),
        "--vfs-read-chunk-streams".into(),
        "8".into(),
        "--dir-cache-time".into(),
        "10m".into(),
        "--attr-timeout".into(),
        "1m".into(),
        "--poll-interval".into(),
        "0".into(),
        "--timeout".into(),
        "30s".into(),
        "--contimeout".into(),
        "10s".into(),
        // /etc/fuse.conf enables user_allow_other on this box, so this is safe
        // and lets the integrated terminal read the same mount.
        "--allow-other".into(),
    ]
}

fn rclone_bin() -> &'static str {
    "rclone"
}

/// List the configured rclone remotes, falling back to parsing `rclone.conf`.
pub fn list_remotes() -> Vec<String> {
    if let Some(remotes) = try_listremotes() {
        if !remotes.is_empty() {
            return remotes;
        }
    }
    parse_conf_remotes()
}

fn try_listremotes() -> Option<Vec<String>> {
    let out = Command::new(rclone_bin())
        .arg("listremotes")
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let remotes: Vec<String> = text
        .lines()
        .map(|l| l.trim().trim_end_matches(':').to_string())
        .filter(|l| !l.is_empty())
        .collect();
    Some(remotes)
}

/// Read remote names from `rclone.conf` `[name]` sections (never prints secrets).
fn parse_conf_remotes() -> Vec<String> {
    let conf = rclone_conf();
    let text = match std::fs::read_to_string(&conf) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let remotes: Vec<String> = text
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            let name = trimmed.strip_prefix('[')?.strip_suffix(']')?;
            if name.trim().is_empty() {
                None
            } else {
                Some(name.trim().to_string())
            }
        })
        .collect();
    remotes
}

fn rclone_conf() -> PathBuf {
    if let Some(p) = std::env::var_os("RCLONE_CONFIG") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(".config")
        .join("rclone")
        .join("rclone.conf")
}

/// Mount `remote_path` (e.g. `m64:/data`) at `mountpoint`, detached.
///
/// Returns `Ok(mountpoint)` once FUSE reports the mount live, or `Err` with the
/// tail of the rclone log on failure so the caller can show something useful.
pub fn mount_favorite(
    remote_path: &str,
    mountpoint: &Path,
    log: &Path,
) -> Result<PathBuf, String> {
    if let Err(e) = std::fs::create_dir_all(mountpoint) {
        return Err(format!("cannot create mount point: {e}"));
    }
    if let Some(parent) = log.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    // Open the log for append and duplicate the fd for stdout and stderr.
    let log_file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .map_err(|e| format!("cannot open log: {e}"))?;
    let dup_stdio = |f: &std::fs::File| match f.try_clone() {
        Ok(fd) => Ok(Stdio::from(fd)),
        Err(e) => Err(e),
    };
    let stdout = dup_stdio(&log_file).unwrap_or_else(|_| Stdio::null());
    let stderr = dup_stdio(&log_file).unwrap_or_else(|_| Stdio::null());

    let mut cmd = Command::new(rclone_bin());
    cmd.arg("mount")
        .arg(remote_path)
        .arg(mountpoint)
        .args(&mount_opts())
        .stdout(stdout)
        .stderr(stderr)
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed to launch `rclone mount`: {e}"))?;

    // The child is intentionally not waited on: it keeps running until the user
    // unmounts it. Redirecting all three stdio fds away from our pipes detaches
    // it, so dropping the handle here leaves rclone running under init.
    //
    // Wait (with a timeout) for the mount to actually come live before we tell
    // the UI it is ready.
    if wait_mounted(mountpoint) {
        Ok(mountpoint.to_path_buf())
    } else {
        Err(log_tail(log))
    }
}

/// Unmount a FUSE mountpoint, trying the available tools in order.
pub fn unmount_favorite(mountpoint: &Path) -> Result<(), String> {
    for bin in ["fusermount", "fusermount3", "rcloneUnmount", "umount"] {
        // Ignore errors from a missing binary and keep trying the next one.
        let status = Command::new(bin)
            .arg("-u")
            .arg(mountpoint)
            .status();
        if let Ok(status) = status {
            if status.success() {
                return Ok(());
            }
        }
    }
    Err(format!("failed to unmount {}", mountpoint.display()))
}

/// Poll `/proc/self/mountinfo` until `target` shows up as a mount point.
fn wait_mounted(target: &Path) -> bool {
    let target = match target.canonicalize() {
        Ok(p) => p,
        Err(_) => target.to_path_buf(),
    };
    let target_str = target.to_string_lossy();
    for _ in 0..60 {
        if is_mounted_now(&target_str) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    is_mounted_now(&target_str)
}

/// True when `target` is the mount_point (last field after ` - `) of any entry
/// in /proc/self/mountinfo.
fn is_mounted_now(target: &str) -> bool {
    let Ok(text) = std::fs::read_to_string("/proc/self/mountinfo") else {
        return false;
    };
    text.lines().any(|line| {
        line.split(" - ")
            .nth(1)
            .and_then(|rest| rest.split_whitespace().next_back())
            .map(|mount_point| mount_point == target)
            .unwrap_or(false)
    })
}

/// Last 15 lines of the rclone log, for surfacing a mount failure.
fn log_tail(log: &Path) -> String {
    match std::fs::read_to_string(log) {
        Ok(text) => {
            let lines: Vec<&str> = text.lines().collect();
            let start = lines.len().saturating_sub(15);
            format!("rclone mount failed.\n{}", lines[start..].join("\n"))
        }
        Err(_) => "rclone mount failed (no log captured)".to_string(),
    }
}
