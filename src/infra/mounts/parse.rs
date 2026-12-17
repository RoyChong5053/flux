//! Pure parsers for `/proc/self/mountinfo` and `/etc/fstab` fields.

use std::path::{Path, PathBuf};

/// Decodes octal escapes (`\040` etc.) that the kernel and fstab use to
/// encode spaces and other special characters in path fields.
pub fn unescape_mount_field(field: &str) -> String {
    crate::hit!("unescape_mount_field");
    let bytes = field.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && bytes[i + 1..i + 4]
                .iter()
                .all(|b| (b'0'..=b'7').contains(b))
        {
            let v = (bytes[i + 1] - b'0') as u32 * 64
                + (bytes[i + 2] - b'0') as u32 * 8
                + (bytes[i + 3] - b'0') as u32;
            if v <= 0xFF {
                out.push(v as u8);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Extracts the mount-point field (5th whitespace-separated column) from
/// `/proc/self/mountinfo`.
pub fn parse_mountinfo(content: &str) -> Vec<String> {
    content
        .lines()
        .filter_map(|line| line.split_whitespace().nth(4))
        .map(unescape_mount_field)
        .collect()
}

/// Extracts mount points from `/etc/fstab`, skipping comments and blank lines.
pub fn parse_fstab(content: &str) -> Vec<String> {
    crate::hit!("parse_fstab");
    content
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_whitespace().nth(1))
        .filter(|mp| mp.starts_with('/'))
        .map(unescape_mount_field)
        .collect()
}

/// A single kernel mount-table entry, normalized from either
/// `/proc/self/mountinfo` or `/proc/self/mounts`. Path fields are already
/// octal-unescaped (`\040` → space, `\011`, `\012`, `\134`, ...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountRecord {
    /// Source device (`/dev/sda1`, `mate10:`, `rclonefs`, `fuse-overlayfs`, `-`, ...).
    pub device: String,
    /// Mount point (octal-unescaped).
    pub mountpoint: PathBuf,
    /// Kernel filesystem type: `ext4`, `fuse.rclone`, `fuse.sshfs`, `fuseblk`,
    /// `fusectl`, `fuse.portal`, `fuse.gvfsd-fuse`, `fuse-overlayfs`, ...
    pub fs_type: String,
    /// Per-mount options (the 6th field / superblock-split per source).
    pub options: String,
    /// Root of the mount within the source filesystem (`/proc/self/mountinfo`
    /// field 4); `/` for `/proc/self/mounts`.
    pub root: String,
    /// `major:minor` device numbers (`/proc/self/mountinfo` field 3); empty for
    /// `/proc/self/mounts`.
    pub major_minor: String,
}

/// Parses `/proc/self/mountinfo` into [`MountRecord`]s.
///
/// Layout: `id parent major:minor root mountpoint options [optional...] - fstype source superopts`.
/// The ` - ` separator is literal; fields are octal-escaped by the kernel, so
/// no field can contain an unescaped space. Mountpoints are unescaped.
pub fn parse_mountinfo_records(content: &str) -> Vec<MountRecord> {
    content
        .lines()
        .filter_map(|line| {
            let (pre, post) = line.split_once(" - ")?;
            let pre: Vec<&str> = pre.split_whitespace().collect();
            let post: Vec<&str> = post.split_whitespace().collect();
            if pre.len() < 6 || post.len() < 3 {
                return None;
            }
            Some(MountRecord {
                device: unescape_mount_field(post[1]),
                mountpoint: PathBuf::from(unescape_mount_field(pre[4])),
                fs_type: post[0].to_string(),
                options: pre[5].to_string(),
                root: unescape_mount_field(pre[3]),
                major_minor: pre[2].to_string(),
            })
        })
        .collect()
}

/// Parses `/proc/self/mounts` / `/etc/mtab` style lines
/// (`source mountpoint fstype options dump pass`) into [`MountRecord`]s.
pub fn parse_proc_mounts_records(content: &str) -> Vec<MountRecord> {
    content
        .lines()
        .filter_map(|line| {
            let p: Vec<&str> = line.split_whitespace().collect();
            if p.len() < 4 {
                return None;
            }
            Some(MountRecord {
                device: unescape_mount_field(p[0]),
                mountpoint: PathBuf::from(unescape_mount_field(p[1])),
                fs_type: p[2].to_string(),
                options: p[3].to_string(),
                root: "/".to_string(),
                major_minor: String::new(),
            })
        })
        .collect()
}

/// True for any kernel FUSE filesystem type.
///
/// Real FUSE mounts report `fuse`, `fuseblk` (e.g. ntfs-3g), or a subtype
/// `fuse.<name>` / `fuse-<name>`: `fuse.rclone`, `fuse.sshfs`, `fuse.gvfsd-fuse`,
/// `fuse.portal`, `fuse-overlayfs`, `fuse.fuse-overlayfs`, `fuse.helium-...`.
/// **`fusectl`** (`/sys/fs/fuse/connections`) is the FUSE control pseudo-fs,
/// *not* a user mount, and is excluded. Replaces a loose `contains("fuse")`.
///
/// Note: `fuseblk` is a genuine block-backed FUSE mount and returns true; noise
/// fuse types are filtered separately by [`is_fuse_noise`].
pub fn is_fuse_fs(fs_type: &str) -> bool {
    let fs = fs_type.to_ascii_lowercase();
    if fs == "fusectl" {
        return false;
    }
    fs == "fuse" || fs == "fuseblk" || fs.starts_with("fuse.") || fs.starts_with("fuse-")
}

/// Mountpoint under `/mnt` (`/mnt/union/GT20`, `/mnt/win11`, ...). `/mnt`
/// itself is not counted. Prefer `/mnt` for FUSE mounts (e.g. `mount_disk`
/// uses `/mnt/union/*`): it keeps huge remote filesystems out of `$HOME` so a
/// global `grep`/`find` cannot accidentally enumerate them.
pub fn under_mnt(mountpoint: &Path) -> bool {
    let s = mountpoint.to_string_lossy();
    s.starts_with("/mnt/") && s != "/mnt"
}

/// System/synthetic noise that is technically FUSE but should not be listed as
/// a user mount. `fuseblk`, `fuse.rclone`, `fuse.sshfs`, ... are NOT noise.
pub fn is_fuse_noise(mountpoint: &Path, fs_type: &str) -> bool {
    let fs = fs_type.to_ascii_lowercase();
    // Synthetic FUSE pseudo-mounts / sandbox overlays, not user data mounts.
    if matches!(
        fs.as_str(),
        "fusectl" | "fuse.portal" | "fuse.gvfsd-fuse" | "fuse-overlayfs" | "fuse.fuse-overlayfs"
    ) {
        return true;
    }
    let s = mountpoint.to_string_lossy();
    // System roots, sandboxes, flatpak, appimage, gvfs, document portal, ...
    const NOISE_PREFIXES: &[&str] = &[
        "/sys",
        "/proc",
        "/dev",
        "/app",
        "/usr",
        "/nix",
        "/snap",
        "/run/flatpak",
        "/var/lib/flatpak",
        "/run/host",
        "/run/user",
    ];
    if NOISE_PREFIXES
        .iter()
        .any(|p| s == *p || s.starts_with(&format!("{p}/")))
    {
        return true;
    }
    // AppImage runtimes mount a read-only image at `.mount_*`.
    s.contains("/.mount_")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn fuse_fs_classification() {
        // genuine user FUSE mounts
        for t in [
            "fuse",
            "fuseblk",
            "fuse.rclone",
            "fuse.sshfs",
            "fuse.s3fs",
            "fuse.helium-0.14.7.1-x86_64.AppImage",
            "FUSE.RCLONE",
        ] {
            assert!(is_fuse_fs(t), "expected FUSE: {t}");
        }
        // not FUSE / noise handled separately
        for t in [
            "fusectl", "ext4", "ntfs3", "nfs4", "cifs", "tmpfs", "overlay", "",
        ] {
            assert!(!is_fuse_fs(t), "expected not FUSE: {t}");
        }
    }

    #[test]
    fn fuse_noise_filtering() {
        let n = |mp: &str, fs: &str| is_fuse_noise(Path::new(mp), fs);
        // real user mounts are kept
        assert!(!n("/mnt/union/GT20", "fuse.rclone"));
        assert!(!n("/mnt/win11", "fuseblk"));
        assert!(!n("/mnt/union/pikpak", "fuse.rclone"));
        // synthetic fuse pseudo-mounts / sandbox overlays
        assert!(n("/sys/fs/fuse/connections", "fusectl"));
        assert!(n("/run/user/1000/doc", "fuse.portal"));
        assert!(n("/run/user/1000/gvfs", "fuse.gvfsd-fuse"));
        assert!(n("/run/user/1000/psd/chromium", "fuse.fuse-overlayfs"));
        assert!(n("/app", "fuse-overlayfs"));
        assert!(n("/", "fuse-overlayfs"));
        // system roots + appimage
        assert!(n("/sys/kernel", "fuse"));
        assert!(n("/proc/sys", "fuse"));
        assert!(n("/dev/fuse", "fuse"));
        assert!(n("/usr/lib", "fuse"));
        assert!(n("/tmp/.mount_heliumnOkbhk", "fuse.helium-x"));
        assert!(n("/run/user/1000/app", "fuse"));
    }

    #[test]
    fn under_mnt_scope() {
        assert!(under_mnt(Path::new("/mnt/union/GT20")));
        assert!(under_mnt(Path::new("/mnt/R2")));
        assert!(under_mnt(Path::new("/mnt/GT20")));
        assert!(under_mnt(Path::new("/mnt/win11")));
        assert!(under_mnt(Path::new("/mnt/union")));
        assert!(!under_mnt(Path::new("/mnt")));
        assert!(!under_mnt(Path::new("/home/user/mnt-x")));
        assert!(!under_mnt(Path::new("/media/usb")));
        assert!(!under_mnt(Path::new("/mntx/foo")));
    }

    #[test]
    fn parse_mountinfo_records_full() {
        // `Arknights Endfield` is a real dir on this box; space => \040 on the wire.
        let line = "267 231 0:72 / /mnt/union/GT20 rw,nosuid,nodev,relatime shared:277 - fuse.rclone mate10: rw,user_id=1000,group_id=1000";
        let recs = parse_mountinfo_records(line);
        assert_eq!(recs.len(), 1);
        let r = &recs[0];
        assert_eq!(r.mountpoint, PathBuf::from("/mnt/union/GT20"));
        assert_eq!(r.fs_type, "fuse.rclone");
        assert_eq!(r.device, "mate10:");
        assert_eq!(r.root, "/");
        assert_eq!(r.major_minor, "0:72");
        assert_eq!(r.options, "rw,nosuid,nodev,relatime");
    }

    #[test]
    fn parse_mountinfo_records_unescapes_and_optional_fields() {
        let line = r"36 25 0:32 / /mnt/my\040dir rw,relatime shared:1 - fuse.rclone my\040src rw";
        let recs = parse_mountinfo_records(line);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].mountpoint, PathBuf::from("/mnt/my dir"));
        assert_eq!(recs[0].device, "my src");
    }

    #[test]
    fn parse_proc_mounts_records_basic() {
        let line = r"mate10: /mnt/union/Mate-10 fuse.rclone rw,nosuid,nodev,relatime,user_id=1000,group_id=1000 0 0";
        let recs = parse_proc_mounts_records(line);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].mountpoint, PathBuf::from("/mnt/union/Mate-10"));
        assert_eq!(recs[0].fs_type, "fuse.rclone");
        assert_eq!(recs[0].device, "mate10:");
        assert_eq!(recs[0].root, "/");
    }

    #[test]
    fn parse_records_skips_garbage() {
        assert!(parse_mountinfo_records("not a mountinfo line").is_empty());
        assert!(parse_mountinfo_records("1 1 0:1 / /mnt/x rw - fuse.rclone").is_empty()); // missing superopts
        assert!(parse_proc_mounts_records("").is_empty());
    }
}
