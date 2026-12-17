use super::naming::{resolve_luks_loop_name, resolve_mount_name};
use super::parse::{
    is_fuse_fs, is_fuse_noise, parse_mountinfo_records, parse_proc_mounts_records, under_mnt,
    MountRecord,
};
use gtk::gio;
use gtk::gio::prelude::*;
use std::fs;
use std::path::PathBuf;

/// Returns `(display_name, path)` pairs for every mount point the sidebar
/// should show: removable media under `/media` and `/run/media`, `/mnt/*`
/// entries, **FUSE mounts under `/mnt`** (e.g. `rclone`/`sshfs`, including
/// `mount_disk`'s `/mnt/*`; FUSE mounts in `$HOME` are *not* listed, to
/// keep huge remote filesystems out of home scans), LUKS loop images, and any
/// active network mounts reported by [`crate::infra::network`].
///
/// The kernel mount table is read from `/proc/self/mountinfo` (falling back to
/// `/proc/self/mounts`, then `/etc/mtab`), with kernel octal-escapes decoded;
/// **stale FUSE mounts** (transport endpoint not connected) are filtered out.
pub fn get_system_mounts() -> Vec<(String, PathBuf)> {
    crate::hit!("mounts::get_system_mounts");
    let mut mounts = Vec::new();
    let home_dir = dirs::home_dir().unwrap_or_default();

    let mut media_roots = vec![PathBuf::from("/media")];
    if let Ok(user) = std::env::var("USER") {
        media_roots.push(PathBuf::from(format!("/run/media/{}", user)));
    }
    if let Ok(entries) = fs::read_dir("/run/media") {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() && !media_roots.contains(&p) {
                media_roots.push(p);
            }
        }
    }

    for root in media_roots {
        if let Ok(entries) = fs::read_dir(&root) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() && path != home_dir {
                    let name = resolve_mount_name(&path, None, None);
                    if !mounts.iter().any(|(_, p)| p == &path) {
                        mounts.push((name, path));
                    }
                }
            }
        }
    }

    for rec in read_mount_records() {
        let path = canonical_or_self(&rec.mountpoint);
        let path_str = path.to_string_lossy();
        let dev_node = rec.device.as_str();
        let fs_type = rec.fs_type.as_str();

        if path_str == "/"
            || path_str == "/home"
            || path_str == "/var/home"
            || path == home_dir
            || (path_str.starts_with("/home/") && path.components().count() <= 3)
            || path_str.starts_with("/app")
            || path_str.starts_with("/run/flatpak")
        {
            continue;
        }

        // FUSE mounts are scoped to `/mnt` (e.g. `/mnt/R2`, `/mnt/win11`, `/mnt/union/*`):
        // `$HOME` is intentionally NOT scanned so global `grep`/`find` cannot
        // accidentally enumerate multi-TB remotes. `/mnt` itself is excluded.
        let is_mnt = under_mnt(&path);
        // `is_user_fuse` (FUSE in `$HOME`) intentionally removed.
        let is_fuse = is_fuse_fs(fs_type) && is_mnt;

        let is_luks_image = resolve_luks_loop_name(dev_node).is_some();

        if (is_mnt || is_luks_image) && !is_fuse_noise(&path, fs_type) {
            // Drop dead FUSE mounts (e.g. `rclone` killed, remote gone): they
            // linger in `/proc/self/mountinfo` with `ENOTCONN`.
            if is_fuse && is_stale_mount(&path) {
                continue;
            }
            let name = resolve_mount_name(&path, Some(dev_node), Some(fs_type));
            if !mounts.iter().any(|(_, p)| p == &path) {
                mounts.push((name, path));
            }
        }
    }

    for (uri, name, _icon) in crate::infra::network::active_mounts() {
        let path = PathBuf::from(uri);
        if path.is_absolute() && !mounts.iter().any(|(_, p)| p == &path) {
            mounts.push((name, path));
        }
    }

    mounts
}

/// Reads the kernel mount table, most-reliable source first:
/// `/proc/self/mountinfo` → `/proc/self/mounts` → `/etc/mtab`.
fn read_mount_records() -> Vec<MountRecord> {
    if let Ok(content) = fs::read_to_string("/proc/self/mountinfo") {
        let recs = parse_mountinfo_records(&content);
        if !recs.is_empty() {
            return recs;
        }
    }
    if let Ok(content) = fs::read_to_string("/proc/self/mounts") {
        let recs = parse_proc_mounts_records(&content);
        if !recs.is_empty() {
            return recs;
        }
    }
    if let Ok(content) = fs::read_to_string("/etc/mtab") {
        let recs = parse_proc_mounts_records(&content);
        if !recs.is_empty() {
            return recs;
        }
    }
    Vec::new()
}

/// `path.canonicalize()`, falling back to `path` unchanged (e.g. stale FUSE
/// mounts whose target cannot be resolved). `/proc` paths are already
/// octal-unescaped by the parser.
fn canonical_or_self(path: &std::path::Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// A stale/dead FUSE mount: it still appears in `/proc/self/mountinfo`, but
/// `stat`ing its root returns `ENOTCONN` ("Transport endpoint is not
/// connected") once the FUSE daemon is gone. Uses a single `metadata` call on
/// the mountpoint root — it does **not** `read_dir`/enumerate, so a huge
/// remote is never scanned. Only called for FUSE mounts on a blocking thread.
fn is_stale_mount(path: &std::path::Path) -> bool {
    matches!(
        fs::metadata(path),
        Err(e) if e.raw_os_error() == Some(libc::ENOTCONN) /* NotConnected */
    )
}

/// A volume that is present but not mounted, as the sidebar lists it when
/// `ui.show_unmounted_volumes` is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnmountedVolume {
    /// Lookup key for [`find_unmounted_volume`]: the `unix-device` identifier,
    /// else the UUID, else the display name.
    pub id: String,
    pub name: String,
    pub icon: String,
}

fn volume_id(volume: &gio::Volume) -> String {
    volume
        .identifier("unix-device")
        .or_else(|| volume.uuid())
        .map(|s| s.to_string())
        .unwrap_or_else(|| volume.name().to_string())
}

/// Lists the volumes the volume monitor knows about that have no mount and can
/// be mounted. Reads the monitor's cached state, so it does no I/O, call it on
/// the GTK main thread because `gio::Volume` is not `Send`.
pub fn unmounted_volumes() -> Vec<UnmountedVolume> {
    crate::hit!("mounts::unmounted_volumes");
    gio::VolumeMonitor::get()
        .volumes()
        .into_iter()
        .filter(|v| v.get_mount().is_none() && v.can_mount())
        .filter_map(|v| {
            let name = v.name().to_string();
            if name.is_empty() {
                return None;
            }
            let icon = v
                .icon()
                .downcast::<gio::ThemedIcon>()
                .ok()
                .and_then(|themed| themed.names().first().map(|s| s.to_string()))
                .unwrap_or_else(|| "drive-harddisk-symbolic".to_owned());
            Some(UnmountedVolume {
                id: volume_id(&v),
                name,
                icon,
            })
        })
        .collect()
}

/// Finds the volume that [`unmounted_volumes`] reported under `id`.
pub fn find_unmounted_volume(id: &str) -> Option<gio::Volume> {
    crate::hit!("mounts::find_unmounted_volume");
    gio::VolumeMonitor::get()
        .volumes()
        .into_iter()
        .find(|v| volume_id(v) == id)
}
