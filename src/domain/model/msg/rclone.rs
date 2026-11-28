//! Rclone remote integration messages: the sidebar favorites and the
//! on-demand mount flow.

/// Messages for the Rclone sidebar section.
///
/// The sidebar holds a list of saved favorites. Clicking one mounts it on
/// demand (off the main thread) and then navigates into the mount point; a
/// right-click on a favorite mounts/unmounts/removes it; the section header's
/// right-click adds one.
#[derive(Debug, Clone)]
pub enum RcloneMsg {
    /// User clicked a favorite. Mount it (if needed) and navigate into it.
    FavoriteClicked { id: String },
    /// User chose "Unmount" for a favorite (right-click).
    UnmountClicked { id: String },
    /// User chose to add a favorite (right-click the section header).
    AddFavorite,
    /// The add-favorite dialog was confirmed with these fields.
    AddFavoriteDone {
        label: String,
        remote: String,
        path: String,
    },
    /// Remove a favorite by id.
    RemoveFavorite(String),
    /// A mount/unmount finished. `ok` means the favorite is now mounted; the
    /// main thread updates the live status and refreshes the sidebar.
    MountFinished { id: String, ok: bool },
    /// Rebuild the sidebar section from the saved favorites + live mount state.
    Refresh,
}
