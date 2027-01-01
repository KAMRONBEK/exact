//! The arrow keys between the tabs or the radio buttons of one element: each takes the focus and is pressed.
use super::*;

pub(super) fn selection_keys(tab: &Widget) {
    let keys = gtk4::EventControllerKey::new();
    keys.connect_key_pressed(|keys, key, _, mods| {
        let forward = match key {
            gdk::Key::Left | gdk::Key::Up => false,
            gdk::Key::Right | gdk::Key::Down => true,
            _ => return glib::Propagation::Proceed,
        };
        if mods.intersects(gtk4::accelerator_get_default_mod_mask()) {
            return glib::Propagation::Proceed;
        }
        let current = keys.widget().unwrap();
        if pressed(&current) && !current.is_focus() {
            // The key is that of a control inside the box.
            return glib::Propagation::Proceed;
        }
        let parent = current.parent().unwrap();
        if current.accessible_role() == Ar::Radio
            && std::iter::successors(Some(parent.clone()), WidgetExt::parent)
                .any(|w| w.accessible_role() == Ar::RadioGroup)
        {
            return glib::Propagation::Proceed;
        }
        let mut next = current.clone();
        loop {
            let sibling = if forward {
                next.next_sibling().or_else(|| parent.first_child())
            } else {
                next.prev_sibling().or_else(|| parent.last_child())
            };
            let Some(widget) = sibling else { break };
            if widget == current {
                break;
            }
            // A button on its way out takes no focus.
            if widget.accessible_role() == current.accessible_role()
                && widget.is_sensitive()
                && widget.can_focus()
                && (button(&widget).is_some() || pressed(&widget))
            {
                widget.grab_focus();
                pressed::press(&widget);
                return glib::Propagation::Stop;
            }
            next = widget;
        }
        glib::Propagation::Proceed
    });
    tab.add_controller(keys);
}
