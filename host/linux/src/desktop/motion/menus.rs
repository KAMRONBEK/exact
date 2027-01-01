//! Menus that the window lifts out of the boxes around them, and the `visibility` they keep.
use super::*;

/// An open menu. The window lifts it out of the boxes around it, which can still hide it.
pub(in crate::desktop) struct Lifted {
    pub(super) root: Target,
    /// Each of these boxes, and whether its style shows it.
    pub(super) around: Vec<(u64, Option<bool>)>,
}

impl Lifted {
    pub fn read(surface: &backend::Surface<'_>, visit: u64) -> Vec<Self> {
        let (scene, companion) = (surface.view.snapshot, surface.view.companion);
        let menus = surface.view.menus.into_iter();
        let open = menus.flat_map(|m| m.stack.iter().chain(m.hint.as_deref()));
        open.filter_map(|b| {
            let around = companion.hiders(scene, b.root.node).filter_map(|id| {
                let style = companion.node(id)?.motion.as_ref()?;
                let generation = scene.item(id)?.node.generation;
                Some((numbered(generation, id), style.visible))
            });
            let around: Vec<_> = around.collect();
            let root = Target {
                visit,
                node: b.root.node,
                generation: b.root.generation,
            };
            (!around.is_empty()).then_some(Self { root, around })
        })
        .collect()
    }
}

/// The widget of a menu that its `visibility` or a box around it can hide.
pub(super) struct Veiled {
    pub(super) key: u64,
    pub(super) widget: Widget,
    /// The GTK popover around a hint, which draws a surface of its own.
    pub(super) surface: Option<Widget>,
    pub(super) around: Vec<(u64, Option<bool>)>,
    /// The app keeps it from a screen reader, also while it is visible.
    pub(super) unread: bool,
}

impl Veiled {
    /// A frame gives the widget its state again, so what is hidden hides again after each.
    pub(super) fn hide(&self, hidden: bool) {
        // A menu that its keyframes hid while it was hidden here gets no focus back from them.
        if hidden || !self.widget.is_child_visible() || !self.widget.can_focus() {
            self.widget.set_child_visible(!hidden);
            self.widget.set_can_focus(!hidden);
            let state = gtk4::accessible::State::Hidden(hidden || self.unread);
            native::spoken(&self.widget).update_state(&[state]);
        }
        self.surface(hidden);
    }

    pub(super) fn surface(&self, hidden: bool) {
        if let Some(surface) = &self.surface {
            surface.set_opacity(if hidden { 0. } else { 1. });
            surface.update_state(&[gtk4::accessible::State::Hidden(hidden)]);
        }
    }
}
