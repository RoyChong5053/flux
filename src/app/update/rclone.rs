//! Update handlers for the Rclone sidebar section.

use crate::app::state::FluxApp;
use crate::domain::model::{AppMsg, NavigationMsg, RcloneMsg, WindowMsg};
use gtk::prelude::*;
use relm4::prelude::*;

pub(super) fn handle(
    app: &mut FluxApp,
    msg: AppMsg,
    sender: &AsyncComponentSender<FluxApp>,
) -> Result<(), AppMsg> {
    match msg {
        AppMsg::Rclone(RcloneMsg::FavoriteClicked { id }) => {
            app.handle_rclone_favorite_clicked(&id, sender)
        }
        AppMsg::Rclone(RcloneMsg::UnmountClicked { id }) => {
            app.handle_rclone_unmount(&id, sender)
        }
        AppMsg::Rclone(RcloneMsg::AddFavorite) => {
            let parent = app.root_window.as_ref();
            crate::ui::dialog::rclone::show_add_favorite_dialog(
                parent,
                sender.input_sender().clone(),
            );
        }
        AppMsg::Rclone(RcloneMsg::AddFavoriteDone { label, remote, path }) => {
            app.handle_rclone_add_favorite(label, remote, path, sender)
        }
        AppMsg::Rclone(RcloneMsg::RemoveFavorite(id)) => {
            app.handle_rclone_remove_favorite(&id, sender)
        }
        AppMsg::Rclone(RcloneMsg::MountFinished { id, ok }) => {
            app.handle_rclone_mount_finished(&id, ok, sender)
        }
        AppMsg::Rclone(RcloneMsg::Refresh) => app.handle_rclone_refresh(sender),
        other => return Err(other),
    }
    Ok(())
}

impl FluxApp {
    /// Left-click on a favorite: mount on demand if it is not live yet, then
    /// navigate into the mount point. Mounting happens off the main thread.
    fn handle_rclone_favorite_clicked(&self, id: &str, sender: &AsyncComponentSender<Self>) {
        let favorites = crate::infra::rclone::favorites::load_favorites();
        let Some(fav) = favorites.iter().find(|f| f.id == id) else {
            return;
        };
        if self.rclone_mounted.contains(id) {
            // Already live: just go there.
            sender.input(AppMsg::Navigation(NavigationMsg::Navigate(fav.mountpoint())));
            return;
        }

        let remote_path = fav.remote_uri();
        let mountpoint = fav.mountpoint();
        let log = fav.log_path();
        let id = id.to_string();
        let label = fav.label.clone();
        let s = sender.clone();
        // Give the user feedback the moment they click, so a slow/failed mount is
        // never "just decoration" — they always see something happen.
        sender.input(AppMsg::Window(WindowMsg::ShowToast(format!(
            "Mounting {label}…",
        ))));
        relm4::spawn_blocking(move || {
            match crate::infra::rclone::client::mount_favorite(&remote_path, &mountpoint, &log) {
                Ok(_) => {
                    s.input(AppMsg::Rclone(RcloneMsg::MountFinished {
                        id: id.clone(),
                        ok: true,
                    }));
                }
                Err(msg) => {
                    s.input(AppMsg::Window(
                        crate::domain::model::WindowMsg::ShowToast(msg),
                    ));
                    s.input(AppMsg::Rclone(RcloneMsg::MountFinished { id, ok: false }));
                }
            }
        });
    }

    /// Right-click "Unmount": tear the mount down off-thread.
    fn handle_rclone_unmount(&self, id: &str, sender: &AsyncComponentSender<Self>) {
        let favorites = crate::infra::rclone::favorites::load_favorites();
        let Some(fav) = favorites.iter().find(|f| f.id == id) else {
            return;
        };
        let mountpoint = fav.mountpoint();
        let id = id.to_string();
        let s = sender.clone();
        relm4::spawn_blocking(move || {
            let ok = crate::infra::rclone::client::unmount_favorite(&mountpoint).is_ok();
            s.input(AppMsg::Rclone(RcloneMsg::MountFinished { id, ok }));
        });
    }

    fn handle_rclone_add_favorite(
        &mut self,
        label: String,
        remote: String,
        path: String,
        sender: &AsyncComponentSender<Self>,
    ) {
        let mut favorites = crate::infra::rclone::favorites::load_favorites();
        favorites.push(crate::infra::rclone::Favorite {
            id: crate::infra::rclone::favorites::new_id(),
            label,
            remote,
            path,
        });
        crate::infra::rclone::favorites::save_favorites(&favorites);
        self.handle_rclone_refresh(sender);
    }

    fn handle_rclone_remove_favorite(&mut self, id: &str, sender: &AsyncComponentSender<Self>) {
        let mut favorites = crate::infra::rclone::favorites::load_favorites();
        favorites.retain(|f| f.id != id);
        crate::infra::rclone::favorites::save_favorites(&favorites);
        self.rclone_mounted.remove(id);
        self.handle_rclone_refresh(sender);
    }

    fn handle_rclone_mount_finished(
        &mut self,
        id: &str,
        ok: bool,
        sender: &AsyncComponentSender<Self>,
    ) {
        if ok {
            self.rclone_mounted.insert(id.to_string());
            // Reveal the freshly-mounted folder in a new tab.
            let favorites = crate::infra::rclone::favorites::load_favorites();
            if let Some(fav) = favorites.iter().find(|f| f.id == id) {
                let label = fav.label.clone();
                let mountpoint = fav.mountpoint();
                sender.input(AppMsg::Window(WindowMsg::ShowToast(format!(
                    "Mounted {label}",
                ))));
                sender.input(AppMsg::Navigation(NavigationMsg::Navigate(mountpoint)));
            }
        } else {
            self.rclone_mounted.remove(id);
        }
        self.handle_rclone_refresh(sender);
    }

    fn handle_rclone_refresh(&self, sender: &AsyncComponentSender<Self>) {
        crate::hit!("handle_rclone_refresh");
        sender.input(AppMsg::Sidebar(crate::domain::model::AppSidebarMsg::RefreshSidebar));

        // Rebuild the section in place, exactly like `handle_refresh_network_sidebar`.
        let favorites = crate::infra::rclone::favorites::load_favorites();
        let fresh = crate::ui::sidebar_rclone::build_rclone_section(
            favorites,
            self.rclone_mounted.clone(),
            sender.input_sender().clone(),
        );
        while let Some(child) = fresh.first_child() {
            fresh.remove(&child);
            self.rclone_section.append(&child);
        }
    }
}
