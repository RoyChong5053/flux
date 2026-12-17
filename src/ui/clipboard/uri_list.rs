use crate::app::state::FluxApp;
use crate::domain::model::{AppMsg, FileOpsMsg, WindowMsg};
use adw::prelude::*;
use gtk::gdk;
use gtk::gio;
use relm4::prelude::*;
use std::path::PathBuf;

impl FluxApp {
    /// Handles paste of clipboard contents that carry a `text/uri-list`.
    ///
    /// The copy side (`handle_clipboard_action`) and other file managers
    /// populate several representations of the same selection:
    ///
    /// - `text/uri-list`: canonical `file://` URIs (industry standard).
    /// - `text/plain`: one plain filesystem path per line (Flux's format, so
    ///   terminals can paste paths directly), or — from older Flux versions
    ///   and the legacy GNOME protocol — a first line of `copy`/`cut`
    ///   followed by URI lines.
    /// - `x-special/gnome-copied-files`: operation line + URI list that other
    ///   GTK apps read to tell cut from copy; GDK exposes no per-MIME reader
    ///   here, so the paste side never needs it.
    ///
    /// Downstream paste logic works on URI strings, so plain paths are
    /// converted with `gio::File::for_path`.
    pub(super) fn paste_uri_list(
        &self,
        clipboard: gdk::Clipboard,
        sender: &AsyncComponentSender<Self>,
    ) {
        crate::hit!("paste_uri_list");
        let s = sender.clone();
        let paste_toast = self
            .menu_actions
            .iter()
            .find(|a| a.command == "builtin::paste")
            .and_then(|a| a.toast.clone());

        // Flux's own cut state: `text/plain` no longer carries a `cut`/`copy`
        // marker, so fall back to the per-item flags `handle_copy_or_cut`
        // sets on the selection (cleared by the next copy/cut, or by the move
        // itself once the source items are gone).
        let mut internal_cut = false;
        for tab in &self.tabs {
            for i in 0..tab.files.len() {
                if let Some(wrapper) = tab.files.get(i) {
                    if wrapper.borrow().is_cut {
                        internal_cut = true;
                        break;
                    }
                }
            }
            if internal_cut {
                break;
            }
        }

        clipboard.read_text_async(None::<&gio::Cancellable>, move |res| {
            let Ok(Some(text)) = res else {
                return;
            };

            let lines: Vec<&str> = text
                .lines()
                .filter(|l| !l.trim().is_empty())
                .collect();

            // Legacy GNOME protocol: first line `copy`/`cut`, rest are URIs.
            // Only treat the first line as a marker when a URI follows, so a
            // selection that literally contains a file named `copy` survives.
            let mut is_cut = internal_cut;
            let mut start = 0;
            if matches!(lines.first(), Some(line) if *line == "cut" || *line == "copy")
                && lines.get(1).is_some_and(|l| l.contains("://"))
            {
                is_cut = lines[0] == "cut";
                start = 1;
            }

            let files: Vec<String> = lines[start..]
                .iter()
                .map(|line| {
                    let line = line.trim_end_matches('\r');
                    if line.contains("://") {
                        line.to_string()
                    } else {
                        // Plain filesystem path: convert to a file:// URI.
                        gio::File::for_path(PathBuf::from(line))
                            .uri()
                            .to_string()
                    }
                })
                .collect();

            if !files.is_empty() {
                s.input(AppMsg::FileOps(FileOpsMsg::PerformPaste { files, is_cut }));
                if let Some(toast) = paste_toast {
                    s.input(AppMsg::Window(WindowMsg::ShowToast(toast)));
                }
            }
        });
    }
}