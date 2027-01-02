//! A keyboard to type on (LLP 1231 D10). A key is its Linux key code, named by the key
//! map copied from exact2 (`keymap.rs`) with Shift as held. What a key then does is what
//! exact2's keyboard does (`host/painted/src/presenter/shortcuts.rs` and
//! `keyboard_tests.rs`), which is what the web does.

use super::{field_value, After, Calls, Editing, Editor, Host, Http};
use crate::answer::Typed;
use crate::font;
use crate::keymap;
use crate::keys::{Held, Keys};
use exact_core_engine::TerminalNodeMeta;
use exact_engine_api::{Engine, Event};
use exact_scene::{Kind, Role};

/// What the system's keyboard was asked for, until its text is typed or dropped.
pub(super) struct Asked {
    pub field: u32,
    pub generation: u32,
    /// The field's text when the keyboard opened.
    pub text: String,
    pub reply: Option<String>,
}

/// What became of a key that a native editor offered to the page.
#[cfg(feature = "native-fields")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offered {
    /// No action has heard it. The editor can take it, and what it leaves is a new key.
    Unheard,
    /// The actions heard it, and the editor can take it.
    Heard,
    /// An action kept it from the editor.
    Taken,
}

fn steps_back(name: &str, held: Held) -> bool {
    name == "BrowserBack" || (name == "ArrowLeft" && held.alt && !held.control)
}

fn refreshes(name: &str, held: Held) -> bool {
    cfg!(feature = "pull-refresh") && name == "F5" && held == Held::default()
}

/// Whether a focused field keeps this key from the shortcuts.
fn types_in_field(name: &str, held: Held) -> bool {
    name != "Escape" && !refreshes(name, held) && !(held.control || held.meta)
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
    /// A native editor sees the same outstanding draft as a painted field.
    pub fn field_text(&self, node: u32) -> &str {
        field_value(&self.snapshot, &self.companion, &self.typed, node)
    }

    /// Show the host's draft or file selection until the app supplies a value.
    #[cfg(any(feature = "native-fields", feature = "toggles"))]
    pub fn show_draft(&mut self, node: u32, text: &str) {
        if self.field_text(node) != text {
            self.typed.insert(node, text.to_owned());
            self.stale = true;
        }
    }

    /// Give the field `node` the text `text`, as typing it would. A native editor calls this
    /// after it has applied `maxlength`, so that Undo can restore a longer text.
    pub fn enter(&mut self, node: u32, text: String) -> Result<(), String> {
        self.type_text(node, text);
        self.settle()
    }

    pub(super) fn type_text(&mut self, field: u32, text: String) {
        if self.record_text(field, &text) {
            self.posted = true;
            self.engine.post(Event::Text { node: field, text });
        }
    }

    /// Whether a person can change the text of `field` now.
    pub fn accepts_text(&self, field: u32) -> bool {
        let read_only = |m: &TerminalNodeMeta| m.preferences.as_ref().is_some_and(|p| p.read_only);
        self.enabled(field)
            && !self.inert(field)
            && !self.companion.node(field).is_some_and(read_only)
    }

    pub(super) fn record_text(&mut self, field: u32, text: &str) -> bool {
        if !self.accepts_text(field) {
            return false;
        }
        if let Some(e) = self
            .editor
            .as_mut()
            .filter(|e| e.field.node == field && e.initial.is_some())
        {
            e.changed = Some(text.to_owned());
        }
        self.typed.insert(field, text.to_owned());
        self.stale = true;
        true
    }

    /// Ok on the field `field`: put the system's keyboard up for it, titled with the
    /// field's name. The keys are the keyboard's until it gives its text.
    pub(super) fn ask_keyboard(&mut self, field: u32) {
        let Some(keyboard) = self.keyboard.as_mut().filter(|_| self.typing.is_none()) else {
            return;
        };
        let Some(item) = self.snapshot.item(field) else {
            return;
        };
        let title = self.snapshot.name(field).unwrap_or_default();
        let text = field_value(&self.snapshot, &self.companion, &self.typed, field);
        self.typing = Some(Box::new(Asked {
            field,
            generation: item.node.generation,
            text: text.to_string(),
            reply: None,
        }));
        keyboard(&title, text, Typed::into(self.mailbox.clone()));
    }

    /// Focus events share the input queue with text changes. A blur
    /// belongs to the edit that started it, even if the field survives.
    /// `other` is the node and generation of the other element of the move.
    pub fn editor_focus(
        &mut self,
        field: Editor,
        entered: bool,
        other: Option<(u32, u32)>,
    ) -> Result<(), String> {
        let node = field.node;
        if self.inert(node)
            || !self.snapshot.item(node).is_some_and(|i| {
                i.node.generation == field.generation && Kind::of(i.node.kind) == Some(Kind::Field)
            })
        {
            return Ok(());
        }
        if entered {
            if !self.enabled(node)
                || self
                    .editor
                    .as_ref()
                    .is_some_and(|e| e.field.serial >= field.serial)
            {
                return Ok(());
            }
            let initial = self
                .engine
                .terminal_needs_commit(node)
                .then(|| self.field_text(node).to_owned());
            self.editor = Some(Box::new(Editing {
                field,
                initial,
                changed: None,
            }));
        } else {
            let Some(edit) = self.editor.as_mut().filter(|e| e.field == field) else {
                return Ok(());
            };
            if let Some(text) = edit
                .changed
                .take()
                .filter(|v| Some(v) != edit.initial.as_ref())
            {
                self.engine.terminal_change(node, &text)?;
                self.settle()?;
                if self.editor.is_none() {
                    return Ok(());
                }
            }
            self.editor = None;
        }
        self.engine.terminal_focus(node, entered, other)?;
        self.settle()
    }

    pub fn take_native_blur(&mut self) -> Option<Editor> {
        self.blur
            .take()
            .filter(|field| self.editor.as_ref().is_some_and(|e| e.field == *field))
    }

    /// Say which keys the display's keyboard is. A session boots with a keyboard to type on.
    pub fn keys_are(&mut self, keys: Keys) {
        self.keys = keys;
        self.stale = true;
    }

    /// The keys held as the keyboard arrives at the app, by Linux key code, or none as it
    /// leaves: the modifiers among them are held for the keys that follow.
    pub fn keys_held(&mut self, codes: &[u32]) {
        let bits = codes.iter().filter_map(|&code| Held::bit(code));
        self.modifiers = bits.fold(0, |held, bit| held | bit);
    }

    /// A key of the display's keyboard went down, by its Linux key code, or repeats while
    /// it is held. On a keypad the code is the key its table gives ([`Host::key`]); on a
    /// keyboard it is the key a US keyboard has there ([`Host::stroke`]).
    pub fn key_down(&mut self, code: u32, repeat: bool) -> Result<After, String> {
        if let Keys::Keypad(keypad) = self.keys {
            let key = keypad
                .iter()
                .find(|&&(at, _)| at == code)
                .map(|&(_, key)| key);
            return match (key, repeat) {
                (Some(key), false) => self.key(key),
                (Some(key), true) => self.repeat(key),
                (None, _) => Ok(After::Stay),
            };
        }
        let modifier = Held::bit(code);
        self.modifiers |= modifier.unwrap_or(0);
        let held = Held::of(self.modifiers);
        match keymap::key(code, held.shift) {
            Some((_, name)) if !(repeat && modifier.is_some()) => self.stroke(name, held, repeat),
            _ => Ok(After::Stay),
        }
    }

    /// A key of the display's keyboard came up.
    pub fn key_up(&mut self, code: u32) {
        self.modifiers &= !Held::bit(code).unwrap_or(0);
    }

    #[cfg(feature = "paired-arrows")]
    fn arrow_owner(&self, name: &str, grid: Option<&str>) -> Option<(u32, u32, u64)> {
        let node = self.live_focus()?;
        if grid.is_none() {
            let mut at = node;
            while let Some(parent) = self.snapshot.parent(at) {
                if self.companion.nodes.get(&at).is_some_and(|m| m.has_key) {
                    return None;
                }
                at = parent;
            }
        }
        self.arrow_target(name, grid, node)
    }

    #[cfg(feature = "paired-arrows")]
    fn arrow_target(&self, name: &str, grid: Option<&str>, node: u32) -> Option<(u32, u32, u64)> {
        if let Some(id) = grid {
            let target = self.companion.nodes.get(&node)?;
            if target.id.as_deref() != Some(id) && target.test_id.as_deref() != Some(id) {
                return None;
            }
            if self.has_arrow_shortcut(name) {
                return None;
            }
        }
        if !self.enabled(node)
            || self.editable(node)
            || self.inert(node)
            || !self.companion.open_modals.is_empty()
            || self.answers(name, Held::default(), false).is_some()
        {
            return None;
        }
        Some((
            node,
            self.snapshot.item(node)?.node.generation,
            self.deliveries,
        ))
    }

    // A shortcut may mount before the next frame's controls exist.
    #[cfg(feature = "paired-arrows")]
    fn has_arrow_shortcut(&self, name: &str) -> bool {
        self.companion
            .nodes
            .values()
            .filter_map(|m| m.aria_keyshortcuts.as_deref())
            .flat_map(str::split_ascii_whitespace)
            .any(|key| crate::keys::chord_matches(key, name, Held::default()))
    }

    #[cfg(feature = "paired-arrows")]
    fn horizontal_owner(&self, name: &str) -> Option<impl Eq> {
        if !matches!(name, "ArrowLeft" | "ArrowRight") || self.has_arrow_shortcut(name) {
            return None;
        }
        let &[root] = self.snapshot.roots() else {
            return None;
        };
        let root = self.arrow_target(name, None, root)?;
        let focus = match self.focus {
            None => None,
            Some(node) if self.kind(node) == Some(Kind::Range) => return None,
            Some(_) => Some(self.arrow_owner(name, None)?),
        };
        let header = &self.snapshot.header;
        Some((header.session, header.generation, root, focus))
    }

    /// Group plain horizontal steps while one permanent root retains ownership.
    #[cfg(feature = "paired-arrows")]
    pub fn sample_horizontal<'a>(
        &mut self,
        name: &str,
        held: Held,
        next: impl FnMut() -> Option<&'a str>,
    ) -> Result<Option<(After, bool)>, String> {
        if self.stale() || !self.ready_for_moves() {
            return Ok(None);
        }
        let Some(owner) = self.horizontal_owner(name) else {
            return Ok(None);
        };
        self.sample_steps(name, held, next, |host, key| {
            host.horizontal_owner(key).as_ref() == Some(&owner)
        })
    }

    #[cfg(feature = "paired-arrows")]
    fn ready_for_moves(&mut self) -> bool {
        self.deadline().is_none() && self.unanswered() == 0 && !self.pointer_pressed()
    }

    /// Poll after each accepted grid arrow. The caller holds only the last
    /// message polled. Return whether that message was consumed.
    #[cfg(feature = "paired-arrows")]
    pub fn sample_moves<'a>(
        &mut self,
        name: &str,
        held: Held,
        grid: Option<&str>,
        next: impl FnMut() -> Option<&'a str>,
    ) -> Result<Option<(After, bool)>, String> {
        const ARROWS: [&str; 4] = ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"];
        let is_arrow = ARROWS.contains(&name);
        let jump = grid.is_some() && matches!(name, "Home" | "End");
        if !(jump || is_arrow) || self.stale() || !self.ready_for_moves() {
            return Ok(None);
        }
        if grid.is_some() && is_arrow {
            let owner = if self.focus.is_none() {
                let Some(frame) = self.presented() else {
                    return Ok(None);
                };
                let mut matches = frame
                    .controls
                    .iter()
                    .filter_map(|c| self.arrow_target(name, grid, c.node));
                match (matches.next(), matches.next()) {
                    (Some(owner), None) => owner,
                    _ => return Ok(None),
                }
            } else if let Some(owner) = self.arrow_owner(name, grid) {
                owner
            } else {
                return Ok(None);
            };
            return self.sample_steps(name, held, next, |host, key| {
                ARROWS.contains(&key) && host.arrow_owner(key, grid) == Some(owner)
            });
        }
        let Some(owner) = self.arrow_owner(name, grid) else {
            return Ok(None);
        };
        if jump
            && ARROWS
                .iter()
                .any(|k| self.answers(k, Held::default(), false).is_some())
        {
            return Ok(None);
        }
        // A fast reply to this step must not overtake a key already
        // ahead of its wake in the window queue.
        self.defer_replies = true;
        let first = self.stroke(name, held, false);
        self.defer_replies = false;
        let after = first?;
        let second = (after == After::Stay && self.prevented)
            .then(next)
            .flatten()
            .filter(|key| *key == name && !jump || jump && ARROWS.contains(key));
        if let Some(key) = second {
            if self.deadline().is_none()
                && (grid.is_none() || self.unanswered() == 0)
                && Some(owner) == self.arrow_owner(key, grid)
            {
                return Ok(Some((self.stroke(key, held, false)?, true)));
            }
        }
        self.settle()?;
        // Matching arrows in a collection retire together on focus loss.
        // A rejected grid key keeps its original frame for normal dispatch.
        Ok(Some((after, grid.is_none() && second.is_some())))
    }

    #[cfg(feature = "paired-arrows")]
    fn sample_steps<'a>(
        &mut self,
        name: &str,
        held: Held,
        mut next: impl FnMut() -> Option<&'a str>,
        accepts: impl Fn(&Self, &str) -> bool,
    ) -> Result<Option<(After, bool)>, String> {
        use exact_engine_api::{Engine, Verdict};
        let mut key = name;
        let mut remaining = 4;
        let (after, consumed) = loop {
            self.defer_replies = true;
            let step = self.stroke(key, held, false);
            self.defer_replies = false;
            let after = step?;
            remaining -= 1;
            if remaining == 0 || after != After::Stay || !self.prevented || !self.ready_for_moves()
            {
                break (after, true);
            }
            let Some(candidate) = next() else {
                break (after, false);
            };
            if !accepts(self, candidate) {
                break (after, false);
            }
            // A held revision would defer the next focus command until
            // presentation. Retire it without claiming it was displayed.
            if let Some(revision) = self.unshown.take() {
                if self.engine.refuse(self.acknowledgement(revision)) != Verdict::Accepted {
                    return Err("Cannot retire an intermediate navigation revision".into());
                }
            }
            key = candidate;
        };
        self.settle()?;
        Ok(Some((after, consumed)))
    }

    #[cfg(feature = "reorder-steps")]
    fn move_row(&self, down: bool) -> Option<(u32, u32, exact_motion::gesture::GestureCommitKind)> {
        use exact_core_engine::ReorderPart as Part;
        use exact_motion::gesture::{ReorderSlot, ReorderStepAction};

        if self.stale() || self.pointer_pressed() || !self.companion.open_modals.is_empty() {
            return None;
        }
        let control = self.focused_control()?;
        let grip = self.live_focus()?;
        if self.inert(grip) || self.editable(grip) || control.pointer_ignored {
            return None;
        }
        let parts = self.reorders();
        let (list, row) = parts.iter().find_map(|part| match part {
            Part::Handle {
                node,
                list,
                row,
                disabled: false,
                ..
            } if *node == grip => Some((*list, *row)),
            _ => None,
        })?;
        let (id, count) = parts.iter().find_map(|part| match part {
            Part::List {
                node,
                id,
                count,
                group,
                ..
            } if *node == list && group.is_empty() => Some((id.clone(), *count)),
            _ => None,
        })?;
        let scroll = self
            .presented()?
            .scrollers
            .iter()
            .find(|p| p.node == list)?;
        let port = scroll.port;
        if control
            .rect
            .intersect(control.clip)
            .intersect(port)
            .is_empty()
        {
            return None;
        }
        let mut slots = Vec::new();
        for part in parts {
            if let Part::Row {
                list: owner,
                node,
                index,
                key,
            } = part
            {
                if owner == list {
                    let layout = &self.snapshot.item(node)?.node;
                    slots.push(ReorderSlot {
                        row_node: node.into(),
                        logical_index: index as usize,
                        key,
                        y: layout.y.into(),
                        height: layout.height.into(),
                        selected: false,
                    });
                }
            }
        }
        slots.sort_unstable_by_key(|slot| slot.logical_index);
        let action = if down {
            ReorderStepAction::MoveDown
        } else {
            ReorderStepAction::MoveUp
        };
        let kind = action.in_list(&id, count as usize, &slots, row.into())?;
        Some((list, self.snapshot.item(list)?.node.generation, kind))
    }

    /// A shortcut takes priority over keydown unless the focused field is typing.
    pub(super) fn heard(
        &mut self,
        name: &str,
        held: Held,
        repeat: bool,
        typed: bool,
        locks: u8,
    ) -> Result<bool, String> {
        if let Some(button) = self.answers(name, held, typed) {
            if !repeat && self.enabled(button) {
                self.press(button)?;
            }
            return Ok(true);
        }
        self.dispatch_key(self.live_focus(), name, held, repeat, locks)
    }

    /// GTK supplies its own focus and runs the default only if the action allows it.
    pub(crate) fn dispatch_key(
        &mut self,
        focus: Option<u32>,
        name: &str,
        held: Held,
        repeat: bool,
        locks: u8,
    ) -> Result<bool, String> {
        #[cfg(feature = "key-releases")]
        let focus = self.note_press(focus, name, held, repeat, locks)?;
        // The release before a repeat can close the window.
        #[cfg(feature = "key-releases")]
        if self.closed {
            return Ok(true);
        }
        self.prevented = false;
        let dialog = self.top_dialog();
        self.engine.dispatch_display_key(
            focus,
            dialog,
            name,
            Some((held.modifiers(), repeat)),
            locks,
        )?;
        self.settle()?;
        Ok(self.prevented || self.closed)
    }

    /// Assistive technology asks for what this key does. The key goes down and comes up.
    #[cfg(feature = "places")]
    pub(super) fn tap_key(&mut self, node: u32, name: &str) -> Result<(), String> {
        #[cfg(feature = "key-releases")]
        let generation = self.engine.node_generation(node);
        self.dispatch_key(Some(node), name, Held::NONE, false, 0)?;
        #[cfg(feature = "key-releases")]
        if let Some(generation) = generation {
            self.release_tap((node, generation), name)?;
        }
        Ok(())
    }

    pub(super) fn top_dialog(&self) -> Option<u32> {
        let top = self.companion.open_modals.last();
        top.and_then(|id| self.companion.dialog(id))
    }

    /// Whether an action on the field or around it hears a key before the field does.
    #[cfg(feature = "native-fields")]
    pub fn captures_keys(&self, field: u32) -> bool {
        self.engine.captures_keys(field, self.top_dialog())
    }

    /// A native editor asks before it takes a key. `keycapture` and `keydown` hear the key now,
    /// so a key that the editor then leaves goes to [`Host::stroke_offered`]. A key that an open
    /// menu or a shortcut takes goes to [`Host::stroke`] as before.
    #[cfg(feature = "native-fields")]
    pub fn offer_key(
        &mut self,
        name: &str,
        mut held: Held,
        repeat: bool,
    ) -> Result<Offered, String> {
        let locks = std::mem::take(&mut held.locks);
        let typed = types_in_field(name, held);
        let menu = (name == "Escape" || steps_back(name, held)) && self.last_automatic().is_some();
        if menu || self.answers(name, held, typed).is_some() {
            return Ok(Offered::Unheard);
        }
        let taken = self.dispatch_key(self.live_focus(), name, held, repeat, locks)?;
        Ok(if taken {
            Offered::Taken
        } else {
            Offered::Heard
        })
    }

    /// A key that the page heard through [`Host::offer_key`] and that the editor left does what it
    /// does by itself.
    #[cfg(feature = "native-fields")]
    pub fn stroke_offered(
        &mut self,
        name: &str,
        held: Held,
        repeat: bool,
    ) -> Result<After, String> {
        self.stroke_from(name, held, repeat, true)
    }

    /// A keyboard key (`KeyboardEvent.key`) and its modifiers act on the presented frame.
    /// An open menu takes Escape, Browser Back and Alt+Left before these steps.
    ///
    /// 1. A shown button whose `aria-keyshortcuts` names the chord takes it, and is
    ///    pressed unless it is disabled or the key is a repeat. While a field has focus,
    ///    shortcuts still work for Escape, the refresh key and chords with Control or Meta.
    /// 2. The page's `keydown` handlers hear it, and one that calls `preventDefault()`
    ///    keeps it.
    /// 3. With reorder steps enabled, Ctrl+Up or Ctrl+Down moves a focused handle's row.
    /// 4. With `focus-groups`, an arrow, Home or End moves the focus within its toolbar, grid,
    ///    listbox or tree, and a letter to a label in the last two. An arrow in a radio group
    ///    focuses and presses the next button.
    /// 5. The key does what it does on the web. Tab moves the focus to the next stop and
    ///    Shift+Tab to the one before. A key that types joins a focused field's text, and
    ///    Backspace takes its last character. Enter and Space press a focused control.
    ///    Escape dismisses an open dialog. The Back key, and Alt with the left arrow, go
    ///    one step back. The arrows, Page Up, Page Down, Home and End scroll.
    pub fn stroke(&mut self, name: &str, held: Held, repeat: bool) -> Result<After, String> {
        self.stroke_from(name, held, repeat, false)
    }

    fn stroke_from(
        &mut self,
        name: &str,
        mut held: Held,
        repeat: bool,
        offered: bool,
    ) -> Result<After, String> {
        // Lock keys belong to the record but do not change a shortcut or a navigation key.
        let locks = std::mem::take(&mut held.locks);
        #[cfg(feature = "pointer-events")]
        if name == "Escape" && held == Held::default() && self.escape_pan()? {
            return Ok(self.after());
        }
        #[cfg(feature = "slider")]
        if self.slider_key(name, held, repeat)? {
            return Ok(self.after());
        }
        #[cfg(feature = "toggles")]
        if self.choice_key(name, held)? {
            return Ok(self.after());
        }
        let back = steps_back(name, held);
        if (back || name == "Escape") && self.menu_back(repeat) {
            self.settle()?;
            return Ok(self.after());
        }
        let field = |host: &Self| host.live_focus().filter(|&focus| host.editable(focus));
        let typed = field(self).is_some() && types_in_field(name, held);
        let modifier = matches!(name, "Shift" | "Control" | "Alt" | "AltGraph" | "Meta");
        // Reordering checks the displayed frame before we request a focus repaint.
        let reveal = !modifier && !std::mem::replace(&mut self.ring, true);
        #[cfg(feature = "app-surfaces")]
        let canvas = self.live_focus().and_then(|node| self.kind(node)) == Some(Kind::Canvas);
        if !offered && self.heard(name, held, repeat, typed, locks)? || modifier {
            self.stale |= reveal;
            return Ok(self.after());
        }
        #[cfg(feature = "reorder-steps")]
        if held.control
            && !held.alt
            && !held.shift
            && !held.meta
            && !repeat
            && matches!(name, "ArrowUp" | "ArrowDown")
        {
            if let Some((list, generation, step)) = self.move_row(name == "ArrowDown") {
                self.gesture(list, generation, step)?;
                return Ok(self.after());
            }
        }
        self.stale |= reveal;
        // A terminal needs plain Tab and the arrows. The page still hears keydown.
        #[cfg(feature = "app-surfaces")]
        if canvas && !held.alt && !held.meta {
            if name == "Tab" && held.control {
                self.tab(held.shift);
                self.settle()?;
            }
            return Ok(self.after());
        }
        #[cfg(feature = "focus-groups")]
        if self.group_key(name, held, repeat)? {
            self.settle()?;
            return Ok(self.after());
        }
        #[cfg(feature = "pull-refresh")]
        if refreshes(name, held) && !repeat {
            self.refresh_by_key()?;
            self.settle()?;
            return Ok(self.after());
        }
        if name == "Tab" && held.types() {
            self.tab(held.shift);
        } else if back || name == "Escape" {
            // Escape is an open dialog's. Back at the first screen has no step to take,
            // and a window stays open: only a keypad's Back asks the system to leave.
            if !repeat && (back || !self.companion.open_modals.is_empty()) {
                self.back()?;
            }
        } else if let Some(field) = field(self).filter(|_| held.types()) {
            self.edit(field, name);
        } else if matches!(name, "Enter" | " ") && held.types() {
            // As in a browser, Space presses a `button` with the role of a link but no other link. The
            // links of Windows itself press only on Enter:
            // https://learn.microsoft.com/en-us/windows/win32/controls/syslink-overview#link-states
            let link = |node| {
                self.companion.node(node).is_some_and(|m| m.href.is_some())
                    || matches!(self.kind(node), Some(Kind::Box | Kind::Text))
                        && self.snapshot.role(node) == Some(Role::Link)
            };
            let skips = |node| name == " " && link(node);
            let focus = self.live_focus();
            if let Some(focus) = focus.filter(|&node| !repeat && !skips(node)) {
                self.press(focus)?;
            }
        } else if held.types() && !held.shift {
            #[cfg(feature = "toggles")]
            if self.radio_key(name)? {
                return Ok(self.after());
            }
            let line = font::LINE as f32;
            match name {
                "ArrowDown" => self.scroll_by(|_| line),
                #[cfg(feature = "pointing")]
                "ArrowRight" => self.pan_by(line),
                #[cfg(feature = "pointing")]
                "ArrowLeft" => self.pan_by(-line),
                "ArrowUp" => self.scroll_by(|_| -line),
                "PageDown" => self.scroll_by(|port| (port - line).max(line)),
                "PageUp" => self.scroll_by(|port| -(port - line).max(line)),
                "End" => self.scroll_by(|_| f32::INFINITY),
                "Home" => self.scroll_by(|_| f32::NEG_INFINITY),
                _ => {}
            }
        }
        self.settle()?;
        Ok(self.after())
    }

    /// Tab: the focus moves to the next stop, or with `back` to the one before, and from
    /// the last around to the first. The stops with a positive `tabindex` come first, from
    /// the lowest, and the others follow in the page's order. From a focus that is no stop
    /// it goes on from that node's place in the page. With `dialogs`, Tab resumes from
    /// that place even after the focused node is gone. With `focus-groups`, a toolbar,
    /// a grid, a radio group, a listbox and a tree are one stop each.
    pub fn tab(&mut self, back: bool) {
        let order = self.snapshot.all_reading_order();
        #[cfg_attr(not(feature = "focus-groups"), expect(unused_mut))]
        let mut nodes: Vec<u32> = self.stops(true).iter().map(|stop| stop.0).collect();
        #[cfg(feature = "focus-groups")]
        let [members, unmounted] = self.group_stops(&order, &mut nodes);
        let targets: super::focus::NodeSet = nodes.into_iter().collect();
        let mut stops = Vec::with_capacity(targets.len());
        let mut from = None;
        // Where Tab starts, and whether the element that had the focus still stands there.
        let start = self.focus.map(|node| (node, true));
        #[cfg(feature = "dialogs")]
        let start = start.or_else(|| self.tab_start());
        let stands = start.is_none_or(|start| start.1);
        let start = start.map(|start| start.0);
        for (at, node) in order.into_iter().enumerate() {
            let stop = targets.contains(&node);
            if stop || start == Some(node) {
                let rank = self.tab_index(node).filter(|&index| index > 0);
                #[cfg(feature = "focus-groups")]
                let rank = rank.filter(|_| !members.contains(&node));
                let place = (rank.unwrap_or(i64::MAX), at);
                if stop {
                    stops.push((place, node));
                }
                if start == Some(node) {
                    from = Some(if stands { place } else { (i64::MAX, at) });
                }
            }
        }
        stops.sort_unstable();
        #[cfg(feature = "toggles")]
        self.radio_stops(&mut stops, back);
        let next = |stops: &[((i64, usize), u32)]| {
            match (from, back) {
                (Some(from), false) => stops.iter().find(|stop| stop.0 > from).or(stops.first()),
                (Some(from), true) => stops
                    .iter()
                    .rfind(|stop| stop.0 < from || !stands && stop.0 == from)
                    .or(stops.last()),
                (None, false) => stops.first(),
                (None, true) => stops.last(),
            }
            .map(|stop| stop.1)
        };
        #[cfg(feature = "focus-groups")]
        while let Some(owner) = next(&stops).filter(|next| unmounted.contains(next)) {
            if self.enter_rows(owner) {
                return;
            }
            stops.retain(|stop| stop.1 != owner);
        }
        if let Some(next) = next(&stops) {
            self.focus_by_key(next);
            #[cfg(feature = "pages")]
            self.focus_moved(if back {
                super::pages::At::End
            } else {
                super::pages::At::Start
            });
        }
    }

    /// Type a key into `field`, at the end of its text: a key that types a character adds
    /// it, and Backspace takes the last away.
    fn edit(&mut self, field: u32, name: &str) {
        let old = self.field_text(field);
        let mut kept = old.chars();
        let text = match name {
            "Backspace" if kept.next_back().is_some() => kept.as_str().to_owned(),
            key if key.chars().count() == 1 => {
                let limit = self.companion.node(field).and_then(|m| m.maxlength());
                if exact_core_engine::fit_field(limit, [old, ""], key).is_empty() {
                    return;
                }
                [old, key].concat()
            }
            _ => return,
        };
        self.type_text(field, text);
    }

    /// Type the text the system's keyboard gave. It was made of the text the keyboard opened
    /// on, so it is dropped if the field has another text since then or is gone.
    pub(super) fn type_reply(&mut self) {
        let Some(asked) = self.typing.take_if(|asked| asked.reply.is_some()) else {
            return;
        };
        let item = self.snapshot.item(asked.field);
        let mounted = item.is_some_and(|item| item.node.generation == asked.generation);
        if let Some(text) = asked.reply {
            if mounted && self.field_text(asked.field) == asked.text {
                self.type_within_limit(asked.field, &asked.text, text);
            }
        }
    }

    /// Type `text`, which a keyboard made of `old`, into `field`, within the field's
    /// `maxlength` in UTF-16 units. Only what was inserted is cut, so a longer text that
    /// the app set can still be shortened (LLP 1172.015). A text the field already has
    /// sends no input.
    pub(super) fn type_within_limit(&mut self, field: u32, old: &str, mut text: String) {
        let limit = self.companion.node(field).and_then(|m| m.maxlength());
        let same = |(a, b): (char, char)| (a == b).then_some(a.len_utf8());
        let start: usize = old.chars().zip(text.chars()).map_while(same).sum();
        let (was, now) = (old[start..].chars().rev(), text[start..].chars().rev());
        let tail = text.len() - was.zip(now).map_while(same).sum::<usize>();
        let kept = [&text[..start], &text[tail..]];
        let fits = exact_core_engine::fit_field(limit, kept, &text[start..tail]).len();
        text.replace_range(start + fits..tail, "");
        if text != self.field_text(field) {
            self.type_text(field, text);
        }
    }
}
