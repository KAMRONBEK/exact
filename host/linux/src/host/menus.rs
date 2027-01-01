//! Open menus and hints, and how a menu or a dialog closes.
use super::*;
#[cfg(feature = "popover-actions")]
use exact_core_engine::terminal_menus::Command;
use exact_core_engine::terminal_menus::{Binding, Panel};

/// What `root` is as a panel. A GTK window without context menus admits none.
fn panel(companion: &TerminalCompanion, root: u32) -> Option<&Panel> {
    let none = cfg!(all(feature = "desktop", not(feature = "context-menus")));
    (!none).then(|| companion.panel(root)).flatten()
}

/// A menu that a button of the page opened, for a window that shows it in a menu of the system.
#[cfg(feature = "status-item")]
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    /// Each opening has another number.
    pub serial: u64,
    pub binding: Binding,
    /// `None` is a line between two rows.
    pub rows: Vec<Option<status::Row>>,
    pub children: Vec<Opened>,
}

#[cfg(feature = "status-item")]
impl Opened {
    pub fn child(&self, opener: u32) -> Option<&Self> {
        self.children
            .iter()
            .find(|c| c.binding.opener.node == opener)
    }

    fn command(&self, node: u32, generation: u32) -> Option<&Self> {
        if self
            .rows
            .iter()
            .flatten()
            .any(|r| r.takes(node, generation))
            && self.child(node).is_none()
        {
            return Some(self);
        }
        self.children
            .iter()
            .find_map(|c| c.command(node, generation))
    }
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
    pub(super) fn menu_binding(&self, node: u32) -> Option<Binding> {
        self.companion
            .menu_binding(&self.snapshot, node, &self.menus.stack, |n| {
                self.navigation.covered(&self.snapshot, n)
            })
    }

    #[cfg(any(feature = "shortcut-menu", feature = "context-popovers"))]
    pub(super) fn context_binding(&self, node: u32, anchor: [i32; 4]) -> Option<Binding> {
        let scene = &self.snapshot;
        let covered = |id| self.navigation.covered(scene, id);
        self.companion.context_binding(scene, node, anchor, covered)
    }

    /// Open the context menu that was asked for, unless the action renamed it or took it or its
    /// opener away.
    #[cfg(any(feature = "shortcut-menu", feature = "context-popovers"))]
    pub(super) fn open_context(&mut self, asked: &Binding) -> bool {
        let shown = (asked.anchor).and_then(|at| self.context_binding(asked.opener.node, at));
        let Some(menu) = shown.filter(|menu| menu.same_menu(asked)) else {
            return false;
        };
        self.menus.replace_context(&menu);
        self.activate_menu(menu);
        true
    }

    pub(super) fn activate_menu(&mut self, binding: Binding) {
        #[cfg(feature = "popover-commands")]
        if let Some(depth) = self.menus.stack.iter().position(|b| b.root == binding.root) {
            let button = binding.opener.node;
            if self.companion.only_shows(button) {
                return;
            }
            if self.companion.toggles(button, &self.menus.stack[depth]) {
                self.dismiss_menu(depth);
                return;
            }
        }
        let closes =
            panel(&self.companion, binding.root.node).and_then(|_| self.menus.closes(&binding));
        if let Some(depth) = closes {
            self.dismiss_menu(depth);
            return;
        }
        let around = self.focused_panel();
        let manual = |id| panel(&self.companion, id).is_some_and(|p| p.manual);
        if self.menus.activate_with(binding, manual) {
            self.panels_changed(around);
        }
    }

    /// The innermost open panel that has the focus.
    fn focused_panel(&self) -> Option<Binding> {
        let id = self.focus?;
        let mut panels = self.menus.stack.iter().rev();
        let holds = |b: &&Binding| {
            panel(&self.companion, b.root.node).is_some() && self.inside(id, b.root.node)
        };
        panels.find(holds).cloned()
    }

    /// An opening can close the panel that had the focus.
    fn panels_changed(&mut self, around: Option<Binding>) {
        if let Some(panel) = around {
            self.return_panel_focus(self.focus, &panel);
        }
        self.project_panes();
        self.stale = true;
    }

    /// Run `showPopover`, `hidePopover` or `togglePopover`.
    #[cfg(feature = "popover-actions")]
    pub(super) fn run_popover_command(&mut self, name: &str, arguments: &[Value]) {
        let (area, arguments) = match arguments {
            [Value::Record(area), rest @ ..] => (Some(area), rest),
            _ => (None, arguments),
        };
        // The same action can have opened the dialog that holds the popover. The dialog takes
        // the focus first, so that the popover returns it there.
        self.show_dialogs();
        #[cfg(feature = "dialogs")]
        self.follow_dialogs();
        // A page or a dialog under the open one stays mounted and can have the same ids. A closed
        // popover is hidden, so only a source has to be seen.
        let named = |at: usize| {
            let id = arguments.get(at)?.as_str()?;
            let nodes = self.companion.nodes.iter();
            let named = nodes.filter(|(_, m)| m.id.as_deref() == Some(id));
            let front = named.map(|(&node, _)| node).filter(|&node| {
                !self.navigation.covered(&self.snapshot, node)
                    && self.companion.mounted(&self.snapshot, node).is_some()
            });
            Some(front.min_by_key(|&node| (at == 1 && self.inert(node), node)))
        };
        let Some(root) = named(0).flatten() else {
            return;
        };
        // The build refuses these by their literal names. A computed name can still be theirs.
        #[cfg(feature = "popover-commands")]
        if !self.companion.opens_from_action(root) {
            return;
        }
        let open = self.menus.stack.iter().position(|b| b.root.node == root);
        if name == "hidePopover" || name == "togglePopover" && open.is_some() {
            if let Some(depth) = open {
                self.dismiss_menu(depth);
            }
            return;
        }
        let source = named(1);
        // A source that is gone opens nothing.
        if source == Some(None) {
            return;
        }
        let source = source.flatten();
        let part = area.map(|area| self.area(source?, area));
        if part == Some(None) {
            return;
        }
        let covered = |n| self.navigation.covered(&self.snapshot, n);
        let stack = &self.menus.stack;
        let scene = &self.snapshot;
        let binding = (self.companion).command_binding(scene, root, source, stack, covered);
        let Some(mut binding) = binding else {
            return;
        };
        if let Some(command) = &mut binding.command {
            command.part = part.flatten();
        }
        let around = self.focused_panel();
        let manual = |id| panel(&self.companion, id).is_some_and(|p| p.manual);
        let before = self.focus.and_then(|node| self.mount(node));
        if self.menus.show(binding, before, manual) {
            self.panels_changed(around);
        }
    }

    /// Keep the place of a command among those that open and close popovers and dialogs. What a
    /// popover's command changes is known once it has run.
    #[cfg(feature = "popover-actions")]
    pub(super) fn note_moved(&mut self, name: &str, arguments: &[Value]) {
        let opens = match name {
            "showModal" => Some(true),
            "close" => Some(false),
            "showPopover" | "hidePopover" | "togglePopover" => None,
            _ => return,
        };
        let id = arguments.first().and_then(Value::as_str).zip(opens);
        let change = id.map(|(id, opens)| (id.to_owned(), opens));
        self.moved.push(change.into_iter().collect());
    }

    /// Keep what `run` opened and closed as the work of the command that is number `at` in `moved`.
    #[cfg(feature = "popover-actions")]
    pub(super) fn moving(&mut self, at: usize, run: impl FnOnce(&mut Self)) {
        let open = |host: &Self| -> Vec<_> {
            let stack = host.menus.stack.iter();
            stack.map(|b| b.root.node).collect()
        };
        let before = open(self);
        run(self);
        let after = open(self);
        let closed = before.iter().filter(|n| !after.contains(n));
        let opened = after.iter().filter(|n| !before.contains(n));
        let changes = closed.map(|n| (n, false)).chain(opened.map(|n| (n, true)));
        let named = |(&node, opens): (&u32, bool)| {
            let id = self.companion.node(node)?.id.clone()?;
            Some((id, opens))
        };
        let changes: Vec<_> = changes.filter_map(named).collect();
        if let Some(moved) = self.moved.get_mut(at) {
            moved.extend(changes);
        }
    }

    /// The rectangle of a `DOMRect` if some of it shows in `source`, by the painter's rounding.
    #[cfg(feature = "popover-actions")]
    fn area(&self, source: u32, area: &[Value]) -> Option<[f32; 4]> {
        let mut part = [0.; 4];
        for (side, value) in part.iter_mut().zip(area) {
            *side = value.as_number()? as f32;
        }
        let [_, _, w, h] = part;
        if !(w > 0. && h > 0. && part.iter().all(|side| side.is_finite())) {
            return None;
        }
        let (mut x, mut y) = (0., 0.);
        #[cfg(feature = "custom-sidebar")]
        let (w, h) = self.page_size();
        #[cfg(not(feature = "custom-sidebar"))]
        let (w, h) = self.size;
        let mut clip = crate::Rect::new(0, 0, w as i32, h as i32);
        // The top of the scroll port, and where the content of the box around ends.
        let (mut top, mut bottom) = (None, 0.);
        let path = std::iter::successors(Some(source), |&id| self.snapshot.parent(id));
        for id in path.collect::<Vec<_>>().into_iter().rev() {
            let node = &self.snapshot.item(id)?.node;
            (x, y) = (x + node.x, y + node.y);
            let meta = self.companion.node(id);
            // Only the next frame knows where these show. What they clip themselves is known.
            let elsewhere = meta.is_some_and(|meta| {
                meta.motion.as_ref().is_some_and(|m| m.moves())
                    || meta.popover.is_some()
                    || meta.semantic_tag.as_deref() == Some("dialog")
            });
            if elsewhere
                || self.navigation.fixed.iter().any(|f| f.node == id)
                || self.companion.custom_sidebar() == Some(id)
            {
                clip = crate::Rect::new(i32::MIN / 2, i32::MIN / 2, i32::MAX, i32::MAX);
                top = None;
            } else if let Some(top) = top.filter(|_| meta.is_some_and(|meta| meta.sticky)) {
                y = (bottom - node.height).min(top).max(y);
            }
            if id == source {
                let source = crate::Rect::snap(x, y, node.width, node.height);
                let command = Command {
                    part: Some(part),
                    ..Command::default()
                };
                let shown = crate::paint::part_of_source(&command, source, source.intersect(clip));
                return shown.map(|_| part);
            }
            if let Some((port, _)) = self.snapshot.row::<ClipRect>(id) {
                let port = crate::Rect::snap(x + port.x, y + port.y, port.width, port.height);
                clip = clip.intersect(port);
            }
            bottom = y + node.height;
            if node.flags & flag::SCROLLS != 0 {
                #[cfg(feature = "pointing")]
                {
                    x -= self.offset_across(id).round();
                }
                let down = self.offset(id).round();
                top = Some(y);
                bottom += crate::paint::scroll_limit(&self.snapshot, node) - down;
                y -= down;
            }
        }
        None
    }

    /// Keep what was pressed with each popover that its action opened since `serial`.
    #[cfg(feature = "popover-actions")]
    pub(super) fn note_presser(&mut self, presser: Option<(u32, u32)>, serial: u64) {
        let commands = self.menus.stack.iter_mut().flat_map(|b| &mut b.command);
        for command in commands.filter(|c| c.serial > serial) {
            command.by = presser;
        }
    }

    /// The open popovers, and then the dialogs with `popover` that are open as modal dialogs.
    #[cfg(feature = "popover-actions")]
    fn open_popovers(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        let menus = self.menus.stack.iter();
        let menus = menus.map(|b| (b.root.node, b.root.generation));
        let modals = self.companion.open_modals.iter().filter_map(|id| {
            let dialog = self.companion.dialog(id)?;
            self.companion.node(dialog)?.popover.as_ref()?;
            self.mount(dialog)
        });
        menus.chain(modals)
    }

    /// Whether a popover opened or closed since the app was last told.
    #[cfg(any(feature = "status-item", feature = "popover-actions"))]
    fn popovers_changed(&self) -> bool {
        #[cfg(feature = "popover-actions")]
        {
            !self.open_popovers().eq(self.popovers.iter().copied())
        }
        #[cfg(not(feature = "popover-actions"))]
        false
    }

    /// Send `toggle` to each popover that opened or closed since the last call, in the order of
    /// the commands that did it. Returns whether there was one.
    #[cfg(feature = "popover-actions")]
    pub(super) fn tell_popovers(&mut self) -> Result<bool, String> {
        // A command that waits for a frame has yet to say what it did.
        let waits = |aim: &stage::Aim| matches!(aim, stage::Aim::Popover(..));
        let moved = match self.aimed.iter().any(waits) {
            true => self.moved.clone(),
            false => std::mem::take(&mut self.moved),
        };
        if !self.popovers_changed() {
            return Ok(false);
        }
        let now: Vec<_> = self.open_popovers().collect();
        let told = std::mem::replace(&mut self.popovers, now.clone());
        let closed = told.iter().rev().filter(|p| !now.contains(p));
        let opened = now.iter().filter(|p| !told.contains(p));
        let changes = closed
            .map(|p| (*p, false))
            .chain(opened.map(|p| (*p, true)));
        let mut changes: Vec<_> = changes.collect();
        // A modal dialog closes the popovers that it makes inert, after it opened.
        let modals = &self.companion.open_modals;
        let opens = |(id, opens): &(String, bool)| *opens && modals.contains(id);
        let modal = moved.iter().position(|m| m.iter().any(opens));
        changes.sort_by_key(|&((node, _), open)| {
            let id = self.companion.node(node)?.id.as_ref()?;
            // The last command that changed it. One that found it so already does not count.
            let (mut shown, mut by) = (!open, None);
            let all = moved.iter().enumerate();
            let all = all.flat_map(|(i, changes)| changes.iter().map(move |c| (i, c)));
            for (i, (_, opens)) in all.filter(|(_, c)| c.0 == *id) {
                if *opens != shown {
                    (shown, by) = (*opens, Some(i));
                }
            }
            by.map(|i| (i, false))
                .or(modal.filter(|_| !open).map(|i| (i, true)))
        });
        for (popover, open) in changes {
            self.engine.terminal_popover_event(popover, open)?;
        }
        Ok(true)
    }

    /// Let the app hear at once that an input opened or closed a popover.
    #[cfg(feature = "popover-commands")]
    pub(crate) fn settle_popovers(&mut self) -> Result<(), String> {
        match self.popovers_changed() {
            true => self.settle(),
            false => Ok(()),
        }
    }

    fn last_automatic(&self) -> Option<usize> {
        self.menus
            .stack
            .iter()
            .rposition(|b| panel(&self.companion, b.root.node).is_none_or(|p| !p.manual))
    }

    /// A press outside keeps its own target. A button that toggles the panel does so on release.
    #[cfg(feature = "status-item")]
    pub(super) fn dismiss_outside_panel(&mut self, x: f32, y: f32, before: Option<u32>) {
        let Some(depth) = self.last_automatic() else {
            return;
        };
        let open = self.menus.stack[depth].clone();
        let toggles = |node| self.toggles(&open, node);
        if panel(&self.companion, open.root.node).is_none() || self.pressed.is_some_and(toggles) {
            return;
        }
        let inside = self.presented().is_some_and(|p| {
            p.controls.iter().any(|c| {
                c.covers(x.floor() as i32, y.floor() as i32) && self.menus.in_branch(depth, c.node)
            })
        });
        if !inside {
            self.dismiss_menu(depth);
            if self.focus.is_none() {
                self.return_panel_focus(before, &open);
            }
        }
    }

    /// Retire a panel when its anchor leaves view, even while the panel is display:none.
    /// Returns whether the app has yet to hear that a popover opened or closed, for which the
    /// window settles.
    #[cfg(feature = "status-item")]
    pub fn settle_panel(&mut self) -> bool {
        let mut depth = 0;
        while let Some(open) = self.menus.stack.get(depth) {
            let follows =
                panel(&self.companion, open.root.node).is_some() && !self.companion.centred(open);
            if let Some(shown) = self.presented().filter(|_| follows) {
                let Some(at) = shown.menu_anchor(&self.companion, open) else {
                    self.dismiss_menu(depth);
                    continue;
                };
                let command = self.menus.stack[depth].command.as_mut();
                if let Some(command) = command.filter(|c| c.part.is_some()) {
                    command.shown = Some([at.x, at.y, at.w, at.h]);
                }
            }
            depth += 1;
        }
        self.popovers_changed()
    }

    /// Whether a press on `node` leaves this popover to what the press does, which can then close
    /// it. That is the button that opened it, or whose action did. The source that an action names
    /// counts only if its own `popovertarget` is this popover.
    #[cfg(feature = "status-item")]
    fn toggles(&self, open: &Binding, node: u32) -> bool {
        let Some(command) = open.command else {
            return open.from_button(node);
        };
        let pressed = |(by, _)| by == node && self.mount(by) == command.by;
        command.by.is_some_and(pressed)
            || node == open.opener.node
                && self.menu_binding(node).is_some_and(|b| b.root == open.root)
    }

    /// The button that opened the menu, for a window that drops the press on it that closed the
    /// menu.
    #[cfg(feature = "status-item")]
    pub fn menu_button(&self) -> Option<u32> {
        let open = self.menus.stack.last()?;
        let by = open.command.and_then(|c| c.by).map(|(node, _)| node);
        let mut buttons = by.into_iter().chain([open.opener.node]);
        buttons.find(|&node| self.toggles(open, node))
    }

    /// The box beside which the open system menu asks to stand. An action can name one.
    #[cfg(feature = "status-item")]
    pub fn menu_anchor(&self) -> Option<u32> {
        let open = self.menus.stack.last()?;
        if !self.companion.system_menu(open.root.node) {
            return None;
        }
        let source = open.command.map(|_| open.opener.node);
        self.companion.anchor(open.root.node).or(source)
    }

    /// Whether the open menu stands in the middle of the window.
    #[cfg(feature = "status-item")]
    pub fn centres_menu(&self) -> bool {
        let open = self.menus.stack.last();
        open.is_some_and(|open| self.companion.centred(open))
    }

    /// Whether the menu of this button is open. `None` for an element that opens no menu.
    #[cfg(feature = "status-item")]
    pub fn unfolds(&self, node: u32) -> Option<bool> {
        let popover = self.companion.node(node)?.popover.as_ref()?;
        let opens = popover.target.is_some() && !popover.hide && self.engine.windows_forms();
        opens.then(|| self.menus.stack.iter().any(|b| b.from_button(node)))
    }

    /// Close the menu of this button, if it is open.
    #[cfg(feature = "status-item")]
    pub fn fold(&mut self, node: u32) {
        let mut open = self.menus.stack.iter();
        if let Some(depth) = open.position(|b| b.from_button(node)) {
            self.dismiss_menu(depth);
        }
    }

    /// The menu for the system to show now.
    #[cfg(feature = "status-item")]
    pub fn opened_menu(&self) -> Option<Opened> {
        let binding = self
            .menus
            .stack
            .last()
            .filter(|b| self.companion.system_menu(b.root.node))?;
        self.read_menu(
            binding.clone(),
            &mut Vec::new(),
            &mut self.snapshot.node_count(),
        )
    }

    /// A row can name the same menu as another row, or even an ancestor. Bound the
    /// native tree by the size of the mounted page and stop at a repeated ancestor.
    #[cfg(feature = "status-item")]
    fn read_menu(
        &self,
        binding: Binding,
        path: &mut Vec<u32>,
        remaining: &mut usize,
    ) -> Option<Opened> {
        let root = binding.root.node;
        if path.contains(&root) || path.len() >= 32 {
            return None;
        }
        let page = status::Page {
            snapshot: &self.snapshot,
            companion: &self.companion,
        };
        let mut rows = Vec::new();
        if self.displayed(root) {
            page.rows(root, &mut rows);
        }
        *remaining = remaining.checked_sub(rows.len())?;
        path.push(root);
        let mut children = Vec::new();
        for row in rows.iter_mut().flatten().filter(|r| r.enabled) {
            let target = self
                .companion
                .node(row.node)
                .and_then(|m| m.popover.as_ref());
            if !target.is_some_and(|p| p.target.is_some() && !p.hide) {
                continue;
            }
            let child = self
                .menu_binding(row.node)
                .filter(|b| self.companion.system_menu(b.root.node))
                .and_then(|b| self.read_menu(b, path, remaining));
            match child {
                Some(menu) if menu.rows.iter().any(Option::is_some) => children.push(menu),
                _ => row.enabled = false,
            }
        }
        path.pop();
        Some(Opened {
            serial: self.menus.serial,
            binding,
            rows,
            children,
        })
    }

    /// The system closed the menu with this number. Press the row that the person picked, by its
    /// node and generation, unless it changed after the system showed it.
    #[cfg(feature = "status-item")]
    pub fn close_menu(&mut self, serial: u64, picked: Option<(u32, u32)>) -> Result<(), String> {
        let Some(menu) = self.opened_menu().filter(|menu| menu.serial == serial) else {
            return Ok(());
        };
        if let Some((node, owner)) = picked.and_then(|(node, generation)| {
            menu.command(node, generation).map(|owner| (node, owner))
        }) {
            // Only the system opens a submenu. Its live rows, like those of a status
            // item, are never pressable on the page.
            if owner.binding.root != menu.binding.root {
                self.press_command(node, Event::Press { node })?;
            } else {
                self.press(node)?;
            }
        }
        // The action or the row can have closed it.
        if self.menus.serial == serial {
            self.dismiss_menu(self.menus.stack.len() - 1);
        }
        // A minimized window shows no frame, after which the menu would hear that it closed.
        self.settle()
    }

    /// The hint of `opener`, while both can be shown.
    #[cfg(any(feature = "desktop", feature = "hints"))]
    pub fn hint(&self, opener: u32) -> Option<Binding> {
        self.companion.hint_binding(&self.snapshot, opener, |n| {
            self.navigation.covered(&self.snapshot, n)
        })
    }

    /// Show the hint of `opener`, or none. The presenter owns the delay.
    #[cfg(feature = "desktop")]
    pub(crate) fn show_hint(&mut self, opener: Option<u32>) {
        let hint = opener.and_then(|node| self.hint(node)).map(Box::new);
        if self.menus.hint != hint {
            self.menus.hint = hint;
            self.project_panes();
            self.stale = true;
        }
    }

    pub(super) fn menu_back(&mut self, repeat: bool) -> bool {
        let Some(depth) = self.last_automatic() else {
            return false;
        };
        if !repeat {
            self.dismiss_menu(depth);
        }
        true
    }

    pub(crate) fn dismiss_menu(&mut self, depth: usize) {
        let Some(open) = self.menus.stack.get(depth) else {
            return;
        };
        let panel = panel(&self.companion, open.root.node).is_some();
        let open = open.clone();
        self.menus.dismiss_branch(depth);
        if panel {
            self.return_panel_focus(self.focus, &open);
        }
        self.project_panes();
        self.stale = true;
    }

    fn return_panel_focus(&mut self, from: Option<u32>, closed: &Binding) {
        let hidden = |id| self.menus.hidden(&self.snapshot, &self.companion, id);
        if from.is_some_and(hidden) {
            let live = |&(id, generation): &(u32, u32)| {
                let item = self.snapshot.item(id);
                item.is_some_and(|i| i.node.generation == generation) && !hidden(id)
            };
            self.set_focus(closed.returns().filter(live).map(|(id, _)| id));
        }
    }

    pub(super) fn close_dialog(&mut self, id: &str, request: bool) -> Result<(), String> {
        let Some(node) = self.companion.dialog(id) else {
            return Ok(());
        };
        if !self.companion.open_modals.iter().any(|s| s == id) {
            return Ok(());
        }
        if request {
            #[cfg(feature = "dialogs")]
            let opening = self.dialog_opening(id);
            self.prevented = false;
            self.engine.terminal_dialog_event(node, true)?;
            self.settle()?;
            if self.prevented {
                return Ok(());
            }
            // The cancel handler can replace the opening before dismissal.
            #[cfg(feature = "dialogs")]
            if self.dialog_opening(id) != opening {
                return Ok(());
            }
        }
        if self.engine.close_terminal_modal_silently(id) {
            // The close handler can reopen the same dialog before the next frame.
            #[cfg(feature = "dialogs")]
            self.note_closed(id);
            self.engine.terminal_dialog_event(node, false)?;
            self.settle()?;
        }
        Ok(())
    }
}
