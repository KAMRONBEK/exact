//! Keeps the path bar of a file dialog that closes early.
use gtk4::{glib, prelude::*, Widget, Window};
use std::{cell::Cell, time::Duration};

/// GTK reads the folder of a file dialog and those around it while the dialog is open, and then
/// puts them in the path bar. It does not hold the path bar for that, so a dialog that closes
/// first would crash the app (`gtk_path_bar_set_file_finish`). Nothing tells when GTK has read the
/// last folder. A minute also covers a slow drive.
const READS: Duration = Duration::from_secs(60);

/// Keep the path bars of the dialogs that are open until GTK has read their folders. A portal
/// shows its dialog in another process.
pub(super) fn keep() {
    for dialog in Window::list_toplevels() {
        if dialog.type_().name() != "GtkFileChooserDialog" {
            continue;
        }
        let bar = Cell::new(find(&dialog, "GtkPathBar"));
        dialog.connect_destroy(move |_| {
            let bar = bar.take();
            glib::timeout_add_local_once(READS, move || drop(bar));
        });
    }
}

pub(super) fn find(widget: &Widget, class: &str) -> Option<Widget> {
    if widget.type_().name() == class {
        return Some(widget.clone());
    }
    let mut children = std::iter::successors(widget.first_child(), |w| w.next_sibling());
    children.find_map(|child| find(&child, class))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk4::gio;
    use std::rc::Rc;

    #[gtk4::test]
    #[ignore = "requires a GTK display"]
    fn the_path_bar_of_a_file_dialog_outlives_it() {
        let bar = || {
            let dialogs = Window::list_toplevels();
            dialogs.iter().find_map(|w| find(w, "GtkPathBar"))
        };
        let stop = gio::Cancellable::new();
        let ended = Rc::new(Cell::new(false));
        let end = ended.clone();
        let dialog = gtk4::FileDialog::new();
        dialog.open(None::<&Window>, Some(&stop), move |_| end.set(true));
        let kept = bar().expect("GTK shows its own dialog").downgrade();
        keep();
        stop.cancel();
        while !ended.get() || bar().is_some() {
            glib::MainContext::default().iteration(true);
        }
        // GTK adds the folders to the box inside it.
        let kept = kept.upgrade().expect("the path bar has gone");
        assert!(kept.first_child().is_some());
    }
}
