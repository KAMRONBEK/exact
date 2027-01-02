//! Tab into the page of an `iframe` and out of it (LLP 1231.000 D3). The window has the order.
use super::*;
use gtk4::{
    gdk::{Event, Key, ModifierType},
    prelude::GtkWindowExt,
    subclass::prelude::*,
    DirectionType, Window,
};

glib::wrapper! {
    /// The box of a page. The size of the page does not count for that of the box.
    pub(super) struct Frame(ObjectSubclass<FrameData>)
        @extends Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

impl Frame {
    pub(super) fn new() -> Self {
        glib::Object::new()
    }

    pub(super) fn show(&self, page: &impl IsA<Widget>) {
        self.clear();
        page.set_parent(self);
    }

    pub(super) fn clear(&self) {
        if let Some(page) = self.first_child() {
            page.unparent();
        }
    }
}

#[derive(Default)]
pub(super) struct FrameData {
    leaves: Cell<bool>,
    /// The last Tab that the page got. The page answers later that the focus leaves it, and can
    /// have got other keys by then.
    key: RefCell<Option<Event>>,
}

#[glib::object_subclass]
impl ObjectSubclass for FrameData {
    const NAME: &'static str = "ExactDesktopFrame";
    type Type = Frame;
    type ParentType = Widget;
}
impl ObjectImpl for FrameData {
    fn dispose(&self) {
        self.obj().clear();
    }
}
impl WidgetImpl for FrameData {
    fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
        if let Some(page) = self.obj().first_child() {
            // GTK warns of a widget that gets less than it needs, and the box cuts off the rest.
            let width = width.max(page.measure(gtk4::Orientation::Horizontal, -1).0);
            let needs = page.measure(gtk4::Orientation::Vertical, width).0;
            page.allocate(width, height.max(needs), -1, None);
        }
    }

    /// After the last field of its page, WebKit moves the focus from here by position, without
    /// the signal by which the window follows its own order.
    fn focus(&self, direction: DirectionType) -> bool {
        let window = self.obj().root().and_downcast::<Window>();
        let Some(window) = window.filter(|window| self.holds_focus(window)) else {
            return self.parent_focus(direction);
        };
        if self.leaves.replace(true) {
            return false;
        }
        let tab = matches!(
            direction,
            DirectionType::TabForward | DirectionType::TabBackward
        );
        let key = self.key.take().filter(|_| tab);
        window.emit_by_name::<()>("move-focus", &[&direction]);
        self.leaves.set(false);
        // Another page needs the key to reach its first or last field.
        if let Some(key) = key.filter(|_| page(&window).is_some() && !self.holds_focus(&window)) {
            #[allow(deprecated)] // GTK has no other call for this.
            WidgetExt::display(&window).put_event(&key);
        }
        true
    }
}

impl FrameData {
    fn holds_focus(&self, window: &Window) -> bool {
        GtkWindowExt::focus(window).is_some_and(|w| w.is_ancestor(&*self.obj()))
    }
}

/// The page that has the focus.
fn page(window: &Window) -> Option<Widget> {
    GtkWindowExt::focus(window).filter(|w| w.parent().is_some_and(|w| w.is::<Frame>()))
}

/// Keep the Tab that `page` gets.
fn keep(page: &Widget, tab: Option<Event>) {
    if let Some((frame, tab)) = page.parent().and_downcast::<Frame>().zip(tab) {
        frame.imp().key.replace(Some(tab));
    }
}

/// The direction of a key that moves the focus.
fn direction(key: Key, modifiers: ModifierType) -> Option<DirectionType> {
    let others = ModifierType::ALT_MASK | ModifierType::CONTROL_MASK | ModifierType::SUPER_MASK;
    if modifiers.intersects(others) {
        return None;
    }
    match key {
        Key::Tab | Key::KP_Tab if !modifiers.contains(ModifierType::SHIFT_MASK) => {
            Some(DirectionType::TabForward)
        }
        Key::Tab | Key::KP_Tab | Key::ISO_Left_Tab => Some(DirectionType::TabBackward),
        _ => None,
    }
}

/// Give a page the key that brings the focus to it, which then goes to its first or last field.
pub(super) fn traversal(window: &Window) {
    // Below the window, so that an action of the app that hears the key can cancel it, even when
    // the first page appears after the window opens.
    if let Some(content) = window.child() {
        let keys = gtk4::EventControllerKey::new();
        keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
        keys.connect_key_pressed(|keys, key, _, modifiers| {
            let window = keys.widget().and_then(|w| w.root().and_downcast());
            if let Some(page) = window.as_ref().and_then(page) {
                // WebKit also moves the focus while Alt is down.
                let tab = direction(key, modifiers - ModifierType::ALT_MASK);
                keep(&page, tab.and(keys.current_event()));
            }
            glib::Propagation::Proceed
        });
        content.add_controller(keys);
    }
    // In place of the binding of GtkWindow, which does not tell a page of its key.
    let keys = gtk4::EventControllerKey::new();
    keys.connect_key_pressed(|keys, key, _, modifiers| {
        let window = keys.widget().and_downcast::<Window>();
        let Some((window, direction)) = window.zip(direction(key, modifiers)) else {
            return glib::Propagation::Proceed;
        };
        let before = page(&window);
        window.emit_by_name::<()>("move-focus", &[&direction]);
        if let Some(page) = page(&window).filter(|page| Some(page) != before.as_ref()) {
            keep(&page, keys.current_event());
            keys.forward(&page);
        }
        glib::Propagation::Stop
    });
    window.add_controller(keys);
}
