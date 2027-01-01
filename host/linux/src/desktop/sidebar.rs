//! Native GTK 4 split sidebar (`gtk4::Paned` + `.navigation-sidebar`) for
//! `aside toolbarPlacement="sidebar"`.
use super::*;
use crate::paint::SidebarHost;

pub(super) const DEFAULT_WIDTH: i32 = 220;
pub(super) const MIN_WIDTH: i32 = 160;
pub(super) const MAX_WIDTH: i32 = 320;

pub(super) struct SidebarPane {
    pub paned: gtk4::Paned,
    pub scroll: gtk4::ScrolledWindow,
    pub ground: Ground,
    pub fixed: Fixed,
    pub face: RefCell<native::Background>,
}

impl SidebarPane {
    pub(super) fn new(main_scroll: &gtk4::ScrolledWindow) -> Self {
        let ground: Ground = glib::Object::new();
        ground.set_size_request(MIN_WIDTH, 1);
        let fixed = Fixed::new();
        let overlay = gtk4::Overlay::new();
        overlay.set_child(Some(&ground));
        overlay.add_overlay(&fixed);

        let scroll = gtk4::ScrolledWindow::builder()
            .child(&overlay)
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .vscrollbar_policy(gtk4::PolicyType::Automatic)
            .width_request(MIN_WIDTH)
            .build();
        scroll.add_css_class("sidebar");
        scroll.add_css_class("navigation-sidebar");

        let paned = gtk4::Paned::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .start_child(&scroll)
            .end_child(main_scroll)
            .resize_start_child(false)
            .shrink_start_child(false)
            .resize_end_child(true)
            .shrink_end_child(true)
            .position(DEFAULT_WIDTH)
            .build();

        paned.connect_position_notify(move |p| {
            if !p.start_child().is_some_and(|c| c.is_visible()) {
                return;
            }
            let pos = p.position();
            let clamped = pos.clamp(MIN_WIDTH, MAX_WIDTH);
            if pos != clamped {
                p.set_position(clamped);
            }
        });

        Self {
            paned,
            scroll,
            ground,
            fixed,
            face: Default::default(),
        }
    }
}

/// What `report` sends once a window that opens hidden shows. GTK allocates no hidden pane.
#[cfg(feature = "tray")]
pub(super) fn foretell(tx: &Sender<Action>) {
    const DIVIDER: i32 = 1;
    let _ = tx.send(Action::Sidebar(SidebarHost {
        width: (DEFAULT_WIDTH + DIVIDER) as u32,
        height: 0,
        separated: true,
    }));
}

// Read both widths in the same allocation. The page excludes the divider too. The pane goes
// first, so that the size opens the session with both. It is as high as the window, also when
// the window changes while the pane is hidden, so it sends no height of its own.
pub(super) fn report(paned: &gtk4::Paned, tx: &Sender<Action>, page: i32, height: i32) {
    let width = paned.width();
    if width <= 0 {
        return;
    }
    if width > page && paned.start_child().is_some_and(|c| c.is_visible()) {
        let _ = tx.send(Action::Sidebar(SidebarHost {
            width: (width - page) as u32,
            height: 0,
            separated: true,
        }));
    }
    let _ = tx.send(Action::Size(width, height));
}

#[cfg(all(test, feature = "context-menus"))]
#[path = "sidebar_tests.rs"]
mod tests;
