//! The "Add Rclone Favorite" dialog.
//!
//! A small `adw::Dialog` with Remote, Path and Label fields. On confirm it
//! dispatches `RcloneMsg::AddFavoriteDone`; the Add button stays disabled until
//! a remote is entered.

use crate::domain::model::{AppMsg, RcloneMsg};
use adw::prelude::*;

/// Show the add-favorite dialog, parented on `parent` (if any).
pub fn show_add_favorite_dialog(
    parent: Option<&impl IsA<gtk::Widget>>,
    sender: relm4::Sender<AppMsg>,
) {
    crate::hit!("show_add_favorite_dialog");
    let dialog = adw::Dialog::builder()
        .title("Add Rclone Favorite")
        .content_width(380)
        .content_height(240)
        .build();

    let remote = gtk::Entry::builder()
        .placeholder_text("m64")
        .build();
    let path = gtk::Entry::builder()
        .placeholder_text("/data/backup")
        .build();
    let label = gtk::Entry::builder()
        .placeholder_text("m64 backup")
        .build();

    // Label + control rows.
    let form = gtk::Box::new(gtk::Orientation::Vertical, 12);
    form.add_css_class("group");
    form.set_margin_top(16);
    form.set_margin_bottom(16);
    form.set_margin_start(16);
    form.set_margin_end(16);
    form.append(&row("Remote", &remote));
    form.append(&row("Path", &path));
    form.append(&row("Label", &label));

    let spacer = gtk::Box::new(gtk::Orientation::Vertical, 12);
    form.append(&spacer);

    // Buttons live in the content (libadwaita 0.9 has no dialog footer API).
    let ok_button = gtk::Button::with_label("Add");
    ok_button.add_css_class("suggested-action");
    ok_button.set_sensitive(false);
    let cancel_button = gtk::Button::with_label("Cancel");
    cancel_button.add_css_class("flat");

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.set_valign(gtk::Align::Center);
    buttons.set_halign(gtk::Align::End);
    buttons.append(&cancel_button);
    buttons.append(&ok_button);
    form.append(&buttons);

    dialog.set_child(Some(&form));

    // Enable "Add" only once a remote has been typed.
    let ok_for_validation = ok_button.clone();
    remote.connect_changed(move |r| {
        ok_for_validation.set_sensitive(!r.text().trim().is_empty());
    });

    let ok_to_confirm = ok_button.clone();
    let dialog_close = dialog.clone();
    ok_to_confirm.connect_clicked(move |_| {
        let remote_text = remote.text();
        if remote_text.trim().is_empty() {
            return;
        }
        let (remote_name, remote_path) = split_location(remote_text.trim());
        let _ = sender.send(AppMsg::Rclone(RcloneMsg::AddFavoriteDone {
            label: label.text().trim().to_string(),
            remote: remote_name,
            path: remote_path,
        }));
        dialog_close.close();
    });

    let dialog_cancel = dialog.clone();
    cancel_button.connect_clicked(move |_| {
        dialog_cancel.close();
    });

    dialog.present(parent);
}

/// Split a possibly-`remote:path` string into its two halves.
fn split_location(input: &str) -> (String, String) {
    match input.find(':') {
        Some(idx) if idx > 0 && input[idx..].starts_with('/') => {
            // `remote:/path`
            (input[..idx].to_string(), input[idx + 1..].to_string())
        }
        Some(_) => {
            // `remote:foo` is ambiguous (could be a Windows drive); treat the
            // whole thing as the remote name with an empty path.
            (input.to_string(), String::new())
        }
        None => (input.to_string(), String::new()),
    }
}

/// A labelled row: a left-aligned label followed by the control.
fn row(label: &str, widget: &impl IsA<gtk::Widget>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.set_valign(gtk::Align::Center);
    row.set_margin_end(12);
    let l = gtk::Label::builder()
        .label(label)
        .halign(gtk::Align::End)
        .css_classes(["dim-label"])
        .build();
    row.append(&l);
    row.append(widget);
    row
}
