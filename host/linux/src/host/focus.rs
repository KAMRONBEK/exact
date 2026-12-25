//! The control that the keys act on, the stops that the focus moves between, and what a
//! control answers to.
use super::*;

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
where
    CoreEngine<DATA, EDITS, ROUTES, SELECT>: DataPath,
{
    pub(super) fn focused_control(&self) -> Option<&Control> {
        let focus = self.focus?;
        let shown = self.presented.as_ref()?;
        shown.controls.iter().find(|c| c.node == focus)
    }

    /// The focus, if the presented frame shows it and it is enabled: the control a key
    /// acts on. A focus behind an open dialog, or one not yet shown, takes no key.
    pub(super) fn live_focus(&self) -> Option<u32> {
        let node = self.focused_control()?.node;
        self.enabled(node).then_some(node)
    }

    pub(super) fn editable(&self, node: u32) -> bool {
        let item = self.snapshot.item(node);
        item.is_some_and(|item| item.node.flags & flag::EDITABLE != 0)
    }

    pub(super) fn enabled(&self, node: u32) -> bool {
        let item = self.snapshot.item(node);
        item.is_some_and(|item| item.node.flags & flag::DISABLED == 0)
    }

    /// The first button presented whose `aria-keyshortcuts` names `key` with the
    /// modifiers `held`, enabled or not: a disabled one still takes its key. Enter and
    /// Space on a focused button are that button's.
    pub(super) fn answers(&self, key: &str, held: Held, typed: bool) -> Option<u32> {
        let shown = self.presented.as_ref()?;
        let presses = matches!(key, "Enter" | " ") && held.types();
        if typed || (presses && self.focus.is_some_and(|focus| self.button(focus))) {
            return None;
        }
        shown.controls.iter().find_map(|c| {
            let meta = self.companion.nodes.get(&c.node)?;
            let mut keys = meta.aria_keyshortcuts.as_ref()?.split_ascii_whitespace();
            (self.button(c.node) && keys.any(|k| chord_matches(k, key, held))).then_some(c.node)
        })
    }

    pub(super) fn kind(&self, node: u32) -> Option<Kind> {
        Kind::of(self.snapshot.item(node)?.node.kind)
    }

    /// A button, or a box an author made pressable.
    pub(super) fn button(&self, node: u32) -> bool {
        matches!(self.kind(node), Some(Kind::Button | Kind::Pressable))
    }

    pub(super) fn pressable(&self, node: u32) -> bool {
        let item = self.snapshot.item(node);
        let flagged = item.is_some_and(|item| item.node.flags & flag::PRESSABLE != 0);
        #[cfg(feature = "toggles")]
        let flagged = flagged || self.kind(node) == Some(Kind::Select);
        flagged || self.companion.nodes.get(&node).is_some_and(|m| m.has_press)
    }

    /// A node that is focusable for its handlers alone: not a control, a field or a
    /// pressable. One that holds a stop is no stop itself.
    pub(super) fn container(&self, node: u32) -> bool {
        let plain = |kind: Kind| !kind.drawn_by_role() && kind != Kind::Pressable;
        self.kind(node).is_some_and(plain) && !self.pressable(node)
    }

    pub(super) fn inside(&self, node: u32, ancestor: u32) -> bool {
        std::iter::successors(self.snapshot.parent(node), |&id| self.snapshot.parent(id))
            .any(|id| id == ancestor)
    }

    /// A control a keypad reaches by a key of its own: its `aria-keyshortcuts` names a
    /// key the keypad has, as a soft key's label does.
    pub(super) fn keyed(&self, chords: Option<&str>) -> bool {
        let Keys::Keypad(keypad) = self.keys else {
            return false;
        };
        let names = keypad.iter().filter_map(|(_, key)| key.name());
        chords.unwrap_or("").split_ascii_whitespace().any(|chord| {
            names
                .clone()
                .any(|name| chord_matches(chord, name, Held::default()))
        })
    }

    /// The presented controls the focus stops at, in paint order, each with its box. On
    /// a keypad a control with a key of its own is reached by that key and is no stop for
    /// the arrows; `keyed` says whether such a control is a stop, as it is for Tab.
    pub(super) fn stops(&self, keyed: bool) -> Vec<(u32, Rect)> {
        let Some(shown) = self.presented.as_ref() else {
            return Vec::new();
        };
        let reachable = |node: u32| {
            let flags = self.snapshot.item(node).map_or(0, |item| item.node.flags);
            let takes =
                flags & flag::DISABLED == 0 && flags & (flag::FOCUSABLE | flag::EDITABLE) != 0;
            takes
                && self.companion.nodes.get(&node).is_none_or(|meta| {
                    !meta.negative_tab_index
                        && (keyed || !self.keyed(meta.aria_keyshortcuts.as_deref()))
                })
        };
        let all: Vec<(u32, Rect)> = shown
            .controls
            .iter()
            .filter(|control| reachable(control.node))
            .map(|control| (control.node, control.rect))
            .collect();
        let holds = |node: u32| all.iter().any(|&(other, _)| self.inside(other, node));
        let stop = |&(node, _): &(u32, Rect)| !(self.container(node) && holds(node));
        all.iter().copied().filter(stop).collect()
    }

    /// An arrow: the focus moves to the nearest stop that way, which is scrolled into
    /// view. From no focus it takes the first stop; from a container, the first stop in
    /// it. With no stop that way the focus stays, and up or down scrolls the page a line.
    pub(super) fn step(&mut self, direction: Direction) {
        let mut stops = self.stops(false);
        let next = if let Some(control) = self.focused_control() {
            let focus = control.node;
            if self.container(focus) {
                if let Some(&(child, _)) = stops.iter().find(|&&(id, _)| self.inside(id, focus)) {
                    return self.focus_by_key(child);
                }
            }
            stops.retain(|stop| stop.0 != focus);
            (self.search)(direction, control.rect, &stops)
        } else {
            stops.first().map(|stop| stop.0)
        };
        match (next, direction) {
            (Some(next), _) => self.focus_by_key(next),
            (None, Direction::Down) => self.scroll_by(|_| font::LINE as f32),
            (None, Direction::Up) => self.scroll_by(|_| -(font::LINE as f32)),
            (None, _) => {}
        }
    }

    /// A key moved the focus to `node`: it is shown there and scrolled into view.
    pub(super) fn focus_by_key(&mut self, node: u32) {
        self.focus = Some(node);
        self.ring = true;
        self.stale = true;
        self.reveal(node);
    }
}
