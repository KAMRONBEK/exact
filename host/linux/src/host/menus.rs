//! Open menus and hints, and how a menu or a dialog closes.
#[cfg(feature = "status-item")]
use super::focus::Mount;
#[cfg(feature = "popover-actions")]
use super::popovers::{Page, Step};
use super::*;
#[cfg(feature = "popover-actions")]
use exact_core_engine::terminal_menus::Command;
use exact_core_engine::terminal_menus::{Binding, Panel};

/// The page of a host. It borrows only these fields, so the host can write to the others.
#[cfg(feature = "popover-actions")]
macro_rules! popover_page {
    ($host:expr) => {
        Page {
            scene: &$host.snapshot,
            companion: &$host.companion,
            navigation: &$host.navigation,
            menus: &$host.menus,
        }
    };
}

/// The part of its source beside which an action opens a popover.
#[cfg(feature = "popover-actions")]
enum Part<'a> {
    /// The fields of a `DOMRect`.
    Area(&'a [Value]),
    /// UTF-16 offsets into the text of a field.
    #[cfg(feature = "field-ranges")]
    Range([f64; 2]),
}

/// The rectangle of a `DOMRect` that has a place and a size.
#[cfg(feature = "popover-actions")]
fn record_area(fields: &[Value]) -> Option<[f32; 4]> {
    let mut area = [0.; 4];
    for (side, value) in area.iter_mut().zip(fields) {
        *side = value.as_number()? as f32;
    }
    let [_, _, w, h] = area;
    (w > 0. && h > 0. && area.iter().all(|side| side.is_finite())).then_some(area)
}

/// What `root` is as a panel. A GTK window without context menus admits none.
fn panel(companion: &TerminalCompanion, root: u32) -> Option<&Panel> {
    let none = cfg!(all(feature = "desktop", not(feature = "context-menus")));
    (!none).then(|| companion.panel(root)).flatten()
}

/// Where a press of the pointer began. Its release can close a panel.
#[cfg(feature = "status-item")]
pub(super) struct LightPress {
    /// The automatic panel that the press began in, or on whose button.
    panel: Option<Mount>,
    /// What had the focus before the press.
    focus: Option<Mount>,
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
        if let Some(depth) = self.menus.open(&binding) {
            if self.companion.only_shows(binding.opener.node) {
                return;
            }
            return self.dismiss_menu(depth);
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
        let (part, arguments) = match arguments {
            [Value::Record(area), rest @ ..] => (Some(Part::Area(area)), rest),
            #[cfg(feature = "field-ranges")]
            [Value::Number(start), Value::Number(end), rest @ ..] => {
                (Some(Part::Range([*start, *end])), rest)
            }
            _ => (None, arguments),
        };
        // The same action can have opened the dialog that holds the popover. The dialog takes
        // the focus first, so that the popover returns it there.
        self.show_dialogs();
        #[cfg(feature = "dialogs")]
        self.follow_dialogs();
        let (root, source) = match self.popover_page().read(name, arguments) {
            Some(Step::Show(root, source)) => (root, source),
            Some(Step::Close(depth)) => return self.dismiss_menu(depth),
            None => return,
        };
        let mut range = None;
        let part = part.map(|part| {
            let source = source?;
            let area = match part {
                Part::Area(area) => record_area(area)?,
                #[cfg(feature = "field-ranges")]
                Part::Range(offsets) => {
                    let whole = |at: f64| (at as u32 as f64 == at).then_some(at as u32);
                    let [start, end] = offsets.map(whole);
                    let offsets = [start?, end?];
                    range = Some(offsets);
                    self.range_part(source, offsets)?
                }
            };
            self.area(source, area)
        });
        if part == Some(None) {
            return;
        }
        let Some(mut binding) = self.popover_page().binding(root, source) else {
            return;
        };
        if let Some(command) = &mut binding.command {
            (command.part, command.range) = (part.flatten(), range);
        }
        let around = self.focused_panel();
        let manual = |id| panel(&self.companion, id).is_some_and(|p| p.manual);
        let before = self.focus.and_then(|node| self.mount(node));
        if self.menus.show(binding, before, manual) {
            self.panels_changed(around);
        }
    }

    /// Run the command with this number, and keep what it opens and closes.
    #[cfg(feature = "popover-actions")]
    pub(super) fn moving(&mut self, at: usize, run: impl FnOnce(&mut Self)) {
        let open = self.menus.stack.iter().map(|b| b.root.node);
        let before: Vec<_> = open.collect();
        run(self);
        let page = popover_page!(self);
        self.told.ran(at, &before, &page);
    }

    /// `part` if some of it shows in `source`, by the painter's rounding.
    #[cfg(feature = "popover-actions")]
    fn area(&self, source: u32, part: [f32; 4]) -> Option<[f32; 4]> {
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

    /// Whether a popover opened or closed since the app was last told.
    #[cfg(any(feature = "status-item", feature = "popover-actions"))]
    fn popovers_changed(&self) -> bool {
        #[cfg(feature = "popover-actions")]
        {
            self.told.behind(&self.popover_page())
        }
        #[cfg(not(feature = "popover-actions"))]
        false
    }

    #[cfg(feature = "popover-actions")]
    fn popover_page(&self) -> Page<'_> {
        popover_page!(self)
    }

    /// Send `toggle` to each popover that opened or closed since the last call. Returns whether
    /// there was one.
    #[cfg(feature = "popover-actions")]
    pub(super) fn tell_popovers(&mut self) -> Result<bool, String> {
        // A command that waits for a frame has yet to say what it did.
        let waits = |aim: &stage::Aim| matches!(aim, stage::Aim::Popover(..));
        let waits = self.aimed.iter().any(waits);
        let changes = self.told.changes(&popover_page!(self), waits);
        for &(popover, open) in &changes {
            self.engine.terminal_popover_event(popover, open)?;
        }
        Ok(!changes.is_empty())
    }

    /// Let the app hear at once that an input opened or closed a popover.
    #[cfg(feature = "popover-commands")]
    pub(crate) fn settle_popovers(&mut self) -> Result<(), String> {
        match self.popovers_changed() {
            true => self.settle(),
            false => Ok(()),
        }
    }

    pub(super) fn last_automatic(&self) -> Option<usize> {
        (0..self.menus.stack.len()).rfind(|&depth| self.automatic(depth))
    }

    fn automatic(&self, depth: usize) -> bool {
        let root = self.menus.stack[depth].root.node;
        panel(&self.companion, root).is_none_or(|p| !p.manual)
    }

    /// Note where a press begins. `before` had the focus until then.
    #[cfg(feature = "status-item")]
    pub(super) fn begin_light_press(&mut self, x: f32, y: f32, before: Option<u32>) {
        self.light_press = Some(Box::new(LightPress {
            panel: self.pressed_panel(x, y),
            focus: before.and_then(|node| self.mount(node)),
        }));
    }

    /// Close the automatic panels that the whole press was outside of, and say whether any
    /// closed. This is [light dismissal] as HTML has it, so a press from a panel to the page, or the
    /// other way round, closes nothing, and a panel that the press itself opened closes.
    ///
    /// [light dismissal]: https://html.spec.whatwg.org/multipage/popover.html#popover-light-dismiss
    #[cfg(feature = "status-item")]
    pub(super) fn end_light_press(&mut self, x: f32, y: f32) -> bool {
        let Some(press) = self.light_press.take() else {
            return false;
        };
        let on = self.pressed_panel(x, y);
        if on != press.panel {
            return false;
        }
        let stack = &self.menus.stack;
        // The system closes its own menus.
        if stack
            .iter()
            .any(|b| panel(&self.companion, b.root.node).is_none())
        {
            return false;
        }
        let leads = |depth| on.is_some_and(|(root, _)| self.menus.in_branch(depth, root));
        let Some(depth) = (0..stack.len()).find(|&i| self.automatic(i) && !leads(i)) else {
            return false;
        };
        let open = stack[depth].clone();
        self.dismiss_menu(depth);
        if self.focus.is_none() {
            let live = (press.focus).filter(|&(node, _)| self.mount(node) == press.focus);
            self.return_panel_focus(live.map(|(node, _)| node), &open);
        }
        true
    }

    /// The innermost automatic panel that holds this point, or the button there that toggles it.
    #[cfg(feature = "status-item")]
    fn pressed_panel(&self, x: f32, y: f32) -> Option<Mount> {
        let stack = &self.menus.stack;
        if stack.is_empty() {
            return None;
        }
        let button = self.hit(x, y);
        let named = button.and_then(|node| stack.iter().rposition(|b| self.toggles(b, node)));
        let (x, y) = (x.floor() as i32, y.floor() as i32);
        let holds = || {
            let controls = self.presented()?.controls.iter().rev();
            let mut roots = controls.filter(|c| c.covers(x, y));
            roots.find_map(|c| stack.iter().position(|b| b.root.node == c.node))
        };
        let on = stack[named.max(holds())?].root.node;
        // A manual panel counts as the automatic one that it opened from.
        let depth =
            (0..stack.len()).rfind(|&i| self.automatic(i) && self.menus.in_branch(i, on))?;
        let root = stack[depth].root;
        Some((root.node, root.generation))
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
    /// it. That is each button whose `popovertarget` is this popover, and the one whose action
    /// opened it.
    #[cfg(feature = "status-item")]
    fn toggles(&self, open: &Binding, node: u32) -> bool {
        let by = open.command.and_then(|c| c.by);
        by.is_some_and(|by| by.0 == node && self.mount(node) == Some(by))
            || self.names_popover(node, open)
    }

    #[cfg(feature = "status-item")]
    fn names_popover(&self, node: u32, open: &Binding) -> bool {
        let covered = |n| self.navigation.covered(&self.snapshot, n);
        let stack = &self.menus.stack;
        (self.companion).names_popover(&self.snapshot, node, open, stack, covered)
    }

    /// For a button that opens the current system menu, whether a press leaves it open.
    #[cfg(feature = "status-item")]
    pub fn keeps_menu(&self, node: u32) -> Option<bool> {
        let popover = self.companion.node(node).and_then(|m| m.popover.as_ref());
        let open = self.menus.stack.last()?;
        if popover.is_some_and(|p| p.hide) || !self.toggles(open, node) {
            return None;
        }
        Some(popover.is_some_and(|p| p.show))
    }

    /// A show button still runs its action while the system tracks the same menu.
    #[cfg(feature = "status-item")]
    pub fn press_menu_show(&mut self, serial: u64, button: u32) -> Result<(), String> {
        if self.menus.serial == serial && self.keeps_menu(button) == Some(true) {
            self.focus_by_press(button);
            self.press(button)?;
        }
        Ok(())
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
        opens.then(|| self.menus.stack.iter().any(|b| self.names_popover(node, b)))
    }

    /// Close the menu of this button, if it is open.
    #[cfg(feature = "status-item")]
    pub fn fold(&mut self, node: u32) {
        let mut open = self.menus.stack.iter();
        if let Some(depth) = open.position(|b| self.names_popover(node, b)) {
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
