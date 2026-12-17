use crate::domain::model::{AppMsg, NavigationMsg, NetworkBookmark, NetworkMsg};
use crate::infra::network;
use gtk::gio::prelude::*;
use gtk::prelude::*;
use relm4::Sender;

pub fn build_network_section(bookmarks: &[NetworkBookmark], sender: Sender<AppMsg>) -> gtk::Box {
    crate::hit!("build_network_section");
    let container = gtk::Box::new(gtk::Orientation::Vertical, 2);
    container.set_hexpand(false);
    container.set_halign(gtk::Align::Start);

    let add_row = |name: &str, icon_name: &str, uri: &str, is_mount: bool| {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 18);
        row.add_css_class("sidebar-row");
        if is_mount {
            row.add_css_class("sidebar-mount");
        }
        row.set_hexpand(false);
        row.set_halign(gtk::Align::Start);

        let img = gtk::Image::from_icon_name(icon_name);
        let lbl = gtk::Label::builder()
            .label(name)
            .halign(gtk::Align::Start)
            .hexpand(false)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();

        row.append(&img);
        row.append(&lbl);

        if is_mount {
            let eject_btn = gtk::Button::builder()
                .icon_name("media-eject")
                .valign(gtk::Align::Center)
                .css_classes(["eject-button"])
                .build();

            let uri_unmount = uri.to_string();
            let s_unmount = sender.clone();
            eject_btn.connect_clicked(move |_| {
                let _ = s_unmount.send(AppMsg::Network(NetworkMsg::UnmountNetwork(
                    uri_unmount.clone(),
                )));
            });
            row.append(&eject_btn);
        }

        let uri_nav = uri.to_string();
        let s_nav = sender.clone();
        let click = gtk::GestureClick::new();
        click.connect_released(move |gesture, _, _, _| {
            if gesture.current_button() == 1 {
                let _ = s_nav.send(AppMsg::Navigation(NavigationMsg::Navigate(
                    std::path::PathBuf::from(&uri_nav),
                )));
            }
        });
        row.add_controller(click);
        container.append(&row);
    };

    for bookmark in bookmarks {
        add_row(&bookmark.name, &bookmark.icon, &bookmark.uri, false);
    }

    let active = network::active_mounts();
    if !active.is_empty() {
        let label = gtk::Label::builder()
            .label(crate::i18n::tr("Connected Servers"))
            .halign(gtk::Align::Start)
            .margin_start(2)
            .margin_top(6)
            .margin_bottom(2)
            .css_classes(["sidebar-section-label"])
            .build();
        container.append(&label);

        for (uri, name, icon) in active {
            add_row(&name, &icon, &uri, true);
        }
    }

    container
}

pub fn connect_volume_monitor_signals(sender: Sender<AppMsg>) {
    crate::hit!("connect_volume_monitor_signals");
    let monitor = gtk::gio::VolumeMonitor::get();

    // NOTE: raw FUSE mounts created by external tools (e.g. rclone mount via
    // `mount_disk`, sshfs, ...) are NOT reliably surfaced by `GVolumeMonitor`
    // above. See [`connect_mount_monitor`] for the `/proc`-table watcher.

    let s = sender.clone();
    monitor.connect_mount_added(move |_, _| {
        let _ = s.send(AppMsg::Network(NetworkMsg::RefreshNetworkSidebar));
    });

    let s = sender.clone();
    monitor.connect_mount_removed(move |_, _| {
        let _ = s.send(AppMsg::Network(NetworkMsg::RefreshNetworkSidebar));
    });

    let s = sender.clone();
    monitor.connect_mount_changed(move |_, _| {
        let _ = s.send(AppMsg::Network(NetworkMsg::RefreshNetworkSidebar));
    });

    let s = sender.clone();
    monitor.connect_volume_added(move |_, _| refresh_if_listing_volumes(&s));

    let s = sender.clone();
    monitor.connect_volume_removed(move |_, _| refresh_if_listing_volumes(&s));

    let s = sender.clone();
    monitor.connect_volume_changed(move |_, _| refresh_if_listing_volumes(&s));
}

/// Watch the kernel mount table for *any* mount change, not just GIO volumes.
///
/// `GUnixMountMonitor` watches `/proc/self/mounts` (and `/etc/mtab`) and emits
/// `mounts-changed` / `mountpoints-changed`. Unlike `GVolumeMonitor`, it fires
/// for raw FUSE mounts created by *external* tools — e.g. `rclone mount` /
/// sshfs, or the `mount_disk` script mounting `/mnt/*` (e.g. `/mnt/R2`, `/mnt/GT20`, ...) — which
/// `GVolumeMonitor` does not reliably surface. On each change we re-read the
/// table via `AppSidebarMsg::RefreshSidebar` (off the main thread in
/// `refresh_sidebar`).
///
/// Returns the monitor so the caller can keep it alive; dropping it would
/// disconnect the handlers.
pub fn connect_mount_monitor(sender: Sender<AppMsg>) -> gio_unix::MountMonitor {
    crate::hit!("connect_mount_monitor");
    let monitor = gio_unix::MountMonitor::get();

    let refresh = move |_: &gio_unix::MountMonitor| {
        let _ = sender.send(AppMsg::Sidebar(
            crate::domain::model::AppSidebarMsg::RefreshSidebar,
        ));
    };

    monitor.connect_mounts_changed(refresh.clone());
    monitor.connect_mountpoints_changed(refresh);
    monitor
}

/// Volumes appearing, disappearing or changing only matter to the sidebar
/// while it lists unmounted volumes.
fn refresh_if_listing_volumes(sender: &Sender<AppMsg>) {
    if crate::utils::config_snapshot().ui.show_unmounted_volumes {
        let _ = sender.send(AppMsg::Network(NetworkMsg::RefreshNetworkSidebar));
    }
}
