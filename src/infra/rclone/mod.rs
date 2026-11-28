//! rclone remote integration: favorites, on-demand mount, and browsing.
//!
//! Flux shells out to the external `rclone` binary (exactly like the Nemo fork
//! did) rather than embedding rclone's Go code. This keeps Flux's surface tiny
//! and means every rclone backend (SFTP, S3, PikPak, ...) works for free
//! because rclone already supports it; adding a backend is a config line, not
//! Rust.
//!
//! The three moving parts:
//! - [`favorites`]: the saved `favorite` list on disk.
//! - [`client`]: the `rclone` subprocess commands (list/remotes, mount, unmount).
//! - [`paths`]: where mounts live and how a `remote:path` becomes a directory.

mod paths;

pub mod client;
pub mod favorites;

pub use client::{list_remotes, mount_favorite, unmount_favorite};
pub use favorites::{load_favorites, new_id, save_favorites, Favorite};
