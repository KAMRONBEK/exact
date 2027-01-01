//! The control that the keys act on, the stops that the focus moves between, and what a
//! control answers to.
use super::*;
use exact_scene::{state, Authored};
use std::hash::BuildHasherDefault;

pub(super) type NodeSet =
    std::collections::HashSet<u32, BuildHasherDefault<exact_schema::IdHasher>>;

/// A node and its generation.
#[cfg(any(
    feature = "dialogs",
    feature = "focus-groups",
    feature = "popover-actions",
    feature = "status-item"
))]
pub(super) type Mount = (u32, u32);

pub(crate) fn displayed(scene: &exact_scene::Snapshot, node: u32) -> bool {
    !std::iter::successors(Some(node), |&id| scene.parent(id)).any(|id| scene.display_none(id))
}

/// Whether `showPicker` can open a control that nothing covers or makes inert. The engine has
/// refused a disabled one. `gtk` is false for the window that paints its own controls.
#[cfg(all(
    feature = "status-item",
    feature = "kept-window",
    any(feature = "commands", feature = "toggles")
))]
pub(crate) fn opens_picker<const D: bool, const E: bool, const R: bool, const S: u32>(
    scene: &exact_scene::Snapshot,
    companion: &TerminalCompanion,
    engine: &exact_core_engine::CoreEngine<D, E, R, S>,
    node: u32,
    gtk: bool,
) -> bool {
    let kind = scene.item(node).map(|item| item.node.kind);
    let [file, list] = [Kind::File, Kind::Select].map(|k| kind == Some(k as u32));
    // GTK opens no picker behind a dialog, and a list has no place there. The companion can still
    // hold the dialogs from before the action.
    let open = engine.open_modals();
    let top = open.last().and_then(|id| companion.dialog(id));
    let within = |top| std::iter::successors(Some(node), |&n| scene.parent(n)).any(|n| n == top);
    let covered = (gtk || list) && top.is_some_and(|top| !within(top));
    // Only a file input opens while the page does not show it.
    let shown = file || displayed(scene, node) && !companion.unseen(scene, node);
    shown && !covered && !engine.picker(node).is_some_and(|p| p.read_only)
}

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    pub(crate) fn native_aim(&mut self) -> &mut Vec<(u32, Aimed)> {
        self.native_aim.get_or_insert_with(Vec::new)
    }

    /// Transfer ordered focus, reveal and editor requests to the native presenter.
    pub fn take_native_aim(&mut self) -> Vec<(u32, Aimed)> {
        std::mem::take(self.native_aim())
    }

    #[cfg(any(
        feature = "dialogs",
        feature = "focus-groups",
        feature = "popover-actions",
        feature = "status-item"
    ))]
    pub(super) fn mount(&self, node: u32) -> Option<Mount> {
        Some((node, self.snapshot.item(node)?.node.generation))
    }

    pub(super) fn focused_control(&self) -> Option<&Control> {
        self.control(self.focus?)
    }

    fn control(&self, node: u32) -> Option<&Control> {
        let shown = self.presented.as_ref()?;
        shown.controls.iter().find(|c| c.node == node)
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

    /// Whether a control of the page starts at its right edge.
    #[cfg(any(feature = "slider", feature = "toggles"))]
    pub fn reads_leftward(&self, node: u32) -> bool {
        let item = self.snapshot.item(node);
        item.is_some_and(|i| i.node.flags & flag::LAYOUTRTL != 0)
    }

    /// A text or box that takes input through its own press handler or link.
    pub fn text_action(&self, node: u32) -> bool {
        self.kind(node)
            .is_some_and(|kind| crate::paint::text_action(kind, self.companion.node(node)))
    }

    /// A button, or a box an author made pressable.
    pub(super) fn button(&self, node: u32) -> bool {
        self.text_action(node)
            || matches!(
                self.kind(node),
                Some(Kind::Button | Kind::Pressable | Kind::File | Kind::Color)
            )
    }

    pub(super) fn pressable(&self, node: u32) -> bool {
        let item = self.snapshot.item(node);
        let flagged = item.is_some_and(|item| item.node.flags & flag::PRESSABLE != 0);
        #[cfg(feature = "toggles")]
        let flagged = flagged || self.kind(node) == Some(Kind::Select);
        flagged
            || self
                .companion
                .node(node)
                .is_some_and(|m| m.has_press || (m.href.is_some() && self.text_action(node)))
    }

    /// An element that only takes focus, such as a box or progress bar with `tabindex`.
    /// One that holds a stop is no stop for the arrows.
    pub(super) fn container(&self, node: u32) -> bool {
        let plain = |kind: Kind| kind.flags() & flag::FOCUSABLE == 0;
        self.kind(node).is_some_and(plain) && !self.pressable(node)
    }

    pub(super) fn tab_index(&self, node: u32) -> Option<i64> {
        self.companion.node(node)?.tab_index
    }

    pub(super) fn inside(&self, node: u32, ancestor: u32) -> bool {
        std::iter::successors(self.snapshot.parent(node), |&id| self.snapshot.parent(id))
            .any(|id| id == ancestor)
    }

    /// Whether neither `node` nor a container around it is `display: none`.
    pub fn displayed(&self, node: u32) -> bool {
        super::displayed(&self.snapshot, node)
    }

    /// Whether the page can put the focus on `node` now.
    #[cfg(feature = "native-fields")]
    pub fn takes_focus(&self, node: u32) -> bool {
        let flags = self.snapshot.item(node).map_or(0, |item| item.node.flags);
        (flags & (flag::FOCUSABLE | flag::EDITABLE) != 0 || self.text_action(node))
            && self.enabled(node)
            && !self.inert(node)
            && self.displayed(node)
    }

    /// A section that closes over the focus gives it to its summary, or to nothing while the
    /// summary is disabled.
    pub fn leave_closed(&mut self) {
        if let Some(button) = self.focus.and_then(|node| self.opener(node)) {
            self.set_focus(Some(button).filter(|&button| self.enabled(button)));
        }
    }

    /// The button that opens the closed section `node` is in: the one right before the content.
    /// Of sections inside each other, the outermost closed one still shows its button.
    pub fn opener(&self, node: u32) -> Option<u32> {
        let scene = &self.snapshot;
        let path = std::iter::successors(Some(node), |&id| scene.parent(id));
        let content = path.filter(|&id| scene.display_none(id)).last()?;
        let rows = &scene.item(scene.parent(content)?)?.children;
        let at = rows.iter().position(|&id| id == content)?;
        let button = *rows.get(at.checked_sub(1)?)?;
        let (row, _) = scene.row::<Authored>(button)?;
        (row.state & state::COLLAPSED != 0).then_some(button)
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
    /// the arrows; `keyed` says whether such a control is a stop, as it is for Tab. Tab
    /// also stops at a container with a `tabindex` before it goes to the stops inside.
    pub(super) fn stops(&self, keyed: bool) -> Vec<(u32, Rect)> {
        let Some(shown) = self.presented.as_ref() else {
            return Vec::new();
        };
        let reachable = |node: u32| {
            let Some(item) = self.snapshot.item(node) else {
                return false;
            };
            // Only the document inside the border is a stop. with_pages adds it below.
            #[cfg(feature = "pages")]
            if Kind::of(item.node.kind) == Some(Kind::WebView) {
                return false;
            }
            let flags = item.node.flags;
            let takes = flags & flag::DISABLED == 0
                && (flags & (flag::FOCUSABLE | flag::EDITABLE) != 0 || self.text_action(node));
            takes
                && self.companion.nodes.get(&node).is_none_or(|meta| {
                    !meta.negative_tab_index()
                        && (keyed || !self.keyed(meta.aria_keyshortcuts.as_deref()))
                })
        };
        let mut stops: Vec<_> = shown
            .controls
            .iter()
            .filter(|control| reachable(control.node))
            .map(|control| (control.node, control.rect))
            .collect();
        #[cfg(feature = "pages")]
        {
            stops = self.with_pages(stops);
        }
        let container = |node| !(keyed && self.tab_index(node).is_some()) && self.container(node);
        if stops.iter().any(|&(node, _)| container(node)) {
            // Mark each ancestor once, independent of paint order.
            let mut parents = NodeSet::default();
            for &(node, _) in &stops {
                let mut at = self.snapshot.parent(node);
                while let Some(id) = at {
                    if !parents.insert(id) {
                        break;
                    }
                    at = self.snapshot.parent(id);
                }
            }
            stops.retain(|&(node, _)| !parents.contains(&node) || !container(node));
        }
        stops
    }

    /// An arrow: the focus moves to the nearest stop that way, which is scrolled into
    /// view. From no focus it goes on from where the last one was, with `dialogs`, or takes
    /// the first stop; from a container, the first stop in it. With no stop that way the focus stays, and up or down scrolls the page a line.
    pub(super) fn step(&mut self, direction: Direction) {
        let mut stops = self.stops(false);
        let from = self.focus;
        #[cfg(feature = "dialogs")]
        let from = from.or_else(|| Some(self.tab_start()?.0));
        let next = if let Some(control) = from.and_then(|node| self.control(node)) {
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
        #[cfg(feature = "focus-groups")]
        self.leave_stop();
        self.focus = Some(node);
        self.ring = true;
        self.stale = true;
        self.reveal(node);
    }
}
