//! The Rclone sidebar section: a section header (right-click to add) plus one
//! row per saved favorite.
//!
//! UX (kept intentionally simple for v1):
//! - Left-click a favorite: mount it on demand (if not live yet) and navigate
//!   into the mount point.
//! - The eject button unmounts a live favorite.
//! - The trash button removes the favorite.
//! - Right-click the section title adds a favorite.

use crate::domain::model::{AppMsg, RcloneMsg};
use crate::infra::rclone::Favorite;
use gtk::prelude::*;
use relm4::prelude::*;
use std::collections::HashSet;

/// Build (or rebuild) the Rclone section box from the saved favorites and the
/// set of favorite ids currently mounted. Children are owned by the caller,
/// which re-parents them on refresh.
#[allow(clippy::needless_pass_by_value)]
pub fn build_rclone_section(
    favorites: Vec<Favorite>,
    mounted: HashSet<String>,
    sender: relm4::Sender<AppMsg>,
) -> gtk::Box {
    crate::hit!("build_rclone_section");
    let container = gtk::Box::new(gtk::Orientation::Vertical, 0);

    add_section_header(&container, &sender);

    for fav in favorites {
        add_favorite_row(&container, &fav, mounted.contains(&fav.id), &sender);
    }

    container
}

/// The "Rclone" section title, with an add button and a right-click menu.
fn add_section_header(container: &gtk::Box, sender: &relm4::Sender<AppMsg>) {
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    header.add_css_class("sidebar-section-label-row");
    header.add_css_class("rclone-section-header");
    header.set_halign(gtk::Align::Start);
    header.set_valign(gtk::Align::Center);

    let title = gtk::Label::builder()
        .label("Rclone")
        .halign(gtk::Align::Start)
        .build();

    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);

    let add_btn = gtk::Button::builder()
        .icon_name("list-add-symbolic")
        .tooltip_text("Add Rclone Favorite")
        .css_classes(["sidebar-section-add"])
        .build();
    {
        let s = sender.clone();
        add_btn.connect_clicked(move |_| {
            let _ = s.send(AppMsg::Rclone(RcloneMsg::AddFavorite));
        });
    }

    // Right-click the header opens the add dialog too.
    {
        let s = sender.clone();
        let gesture = gtk::GestureClick::new();
        gesture.set_button(3);
        gesture.connect_released(move |gesture, _, _, _| {
            if gesture.current_button() == 3 {
                let _ = s.send(AppMsg::Rclone(RcloneMsg::AddFavorite));
            }
        });
        header.add_controller(gesture);
    }

    header.append(&title);
    header.append(&spacer);
    header.append(&add_btn);
    container.append(&header);
}

/// One favorite row.
fn add_favorite_row(
    container: &gtk::Box,
    fav: &Favorite,
    is_mounted: bool,
    sender: &relm4::Sender<AppMsg>,
) {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    row.add_css_class("sidebar-row");
    row.add_css_class("rclone-favorite-row");
    if is_mounted {
        row.add_css_class("sidebar-mounted");
    }
    row.set_halign(gtk::Align::Start);

    // The clickable name area (icon + label). Kept separate from the action
    // buttons so clicking a button never navigates.
    let nav_area = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    nav_area.add_css_class("rclone-favorite-nav");

    let icon_name = if is_mounted {
        "drive-harddisk-network-symbolic"
    } else {
        "folder-remote-symbolic"
    };
    let icon = gtk::Image::from_icon_name(icon_name);
    let label = gtk::Label::builder()
        .label(&fav.label)
        .halign(gtk::Align::Start)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    nav_area.append(&icon);
    nav_area.append(&label);

    // Left click the name: mount (if needed) + navigate.
    {
        let id = fav.id.clone();
        let s = sender.clone();
        let gesture = gtk::GestureClick::new();
        gesture.connect_released(move |gesture, _, _, _| {
            if gesture.current_button() == 1 {
                let _ = s.send(AppMsg::Rclone(RcloneMsg::FavoriteClicked { id: id.clone() }));
            }
        });
        nav_area.add_controller(gesture);
    }

    row.append(&nav_area);

    // Spacer pushes the action buttons to the right.
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    row.append(&spacer);

    // Unmount button (eject).
    {
        let id = fav.id.clone();
        let btn = gtk::Button::builder()
            .icon_name("media-eject")
            .tooltip_text("Unmount")
            .css_classes(["flat", "sidebar-action-btn"])
            .build();
        let s = sender.clone();
        btn.connect_clicked(move |_| {
            let _ = s.send(AppMsg::Rclone(RcloneMsg::UnmountClicked { id: id.clone() }));
        });
        row.append(&btn);
    }

    // Remove button (trash).
    {
        let id = fav.id.clone();
        let btn = gtk::Button::builder()
            .icon_name("edit-delete-symbolic")
            .tooltip_text("Remove Favorite")
            .css_classes(["flat", "sidebar-action-btn", "danger-action"])
            .build();
        let s = sender.clone();
        btn.connect_clicked(move |_| {
            let _ = s.send(AppMsg::Rclone(RcloneMsg::RemoveFavorite(id.clone())));
        });
        row.append(&btn);
    }

    container.append(&row);
}
