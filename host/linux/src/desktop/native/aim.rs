//! Bind a command to the mounted control before GTK allocates its frame.
use super::*;
use crate::host::reveal::{Align, RowAim};
use crate::host::Aimed;
use exact_engine_api::MouseRelease;

pub(in crate::desktop) fn bind(
    requests: Vec<(u32, Aimed)>,
    controls: &[Control],
    _modal: bool,
    _input: &Sender<Action>,
) -> Vec<(Target, Aimed)> {
    requests
        .into_iter()
        .filter_map(|(node, action)| {
            let c = controls.iter().find(|c| c.target.node == node);
            #[cfg(feature = "commands")]
            if let Aimed::Edit(command) = &action {
                let open = |c: &&Control| {
                    c.kind == Kind::Field && c.modal == _modal && c.enabled && !c.hidden
                };
                if c.filter(open).is_none() {
                    Answer::to(command, _input);
                    unformatted(command, NO_MARKDOWN);
                    return None;
                }
            }
            #[cfg(feature = "commands")]
            if matches!(action, Aimed::Picker) {
                // GTK opens the list of a `select` behind a dialog too.
                c.filter(|c| c.modal == _modal && c.enabled && !c.hidden)?;
            }
            let word = || controls.iter().find_map(|c| inline::word(c, node));
            let target = c.map(|c| c.target);
            Some((target.or_else(|| Some(word()?.0))?, action))
        })
        .collect()
}

/// Whether a `focus` names an element that can take the focus. A text without a tab stop and a
/// disabled control cannot.
pub(in crate::desktop) fn focuses(
    aims: &[(Target, Aimed)],
    widgets: &HashMap<Target, Native>,
) -> bool {
    let mut aims = aims.iter().filter(|(_, how)| matches!(how, Aimed::Focus));
    aims.any(|(target, _)| {
        let own = || Some(widgets.get(target)?.widget.clone());
        let widget = own().or_else(|| shown_word(widgets, *target));
        widget.is_some_and(|w| stop(&w).is_some())
    })
}

/// The widget of a word with a press, which its text holds.
pub(in crate::desktop) fn shown_word(
    widgets: &HashMap<Target, Native>,
    target: Target,
) -> Option<Widget> {
    widgets.values().find_map(|n| {
        let paragraph = n.widget.downcast_ref::<inline::Paragraph>()?;
        paragraph.word(target)
    })
}

pub(in crate::desktop) enum Request {
    Focus(Widget),
    ScrollBy(ScrolledWindow, Rc<scroll::Snap>, [f32; 2]),
    Align(Widget, Align),
    ScrollWithin(ScrolledWindow, RowAim),
    #[cfg(feature = "commands")]
    Open(Widget, Option<forms::picker::Field>),
    #[cfg(feature = "commands")]
    Edit(Box<Write>),
}

pub(in crate::desktop) fn mount(
    widgets: &HashMap<Target, Native>,
    _editors: &Rc<Editors>,
    aims: Vec<(Target, Aimed)>,
    _ack: u64,
    _input: &Sender<Action>,
) -> Vec<Request> {
    aims.into_iter()
        .filter_map(|(target, action)| {
            #[cfg(feature = "commands")]
            let answer = match &action {
                Aimed::Edit(command) => Answer::to(command, _input),
                _ => None,
            };
            let native = widgets.get(&target);
            #[cfg(feature = "commands")]
            if let (None, Aimed::Edit(command)) = (native, &action) {
                unformatted(command, NO_MARKDOWN);
            }
            let Some(native) = native else {
                let word = shown_word(widgets, target)?;
                return match action {
                    Aimed::Focus => Some(Request::Focus(word)),
                    Aimed::Reveal(align) => Some(Request::Align(word, align)),
                    _ => None,
                };
            };
            Some(match action {
                Aimed::ScrollBy(delta) => {
                    let scroll = native.scroll.as_ref()?;
                    let (port, snap) = (scroll.window.clone(), scroll.snap.clone());
                    Request::ScrollBy(port, snap, delta.map(f32::from_bits))
                }
                Aimed::ScrollWithin(aim) => {
                    let port = native.scroll.as_ref()?.window.clone();
                    Request::ScrollWithin(port, aim)
                }
                Aimed::Focus => Request::Focus(native.widget.clone()),
                // `Groups::tab_on` has done it.
                Aimed::TabOn(_) => return None,
                Aimed::Reveal(align) => Request::Align(native.widget.clone(), align),
                #[cfg(feature = "commands")]
                Aimed::Picker => Request::Open(native.widget.clone(), native.picker.clone()),
                #[cfg(feature = "commands")]
                Aimed::Edit(command) => Request::Edit(Box::new(Write {
                    command,
                    widget: native.widget.clone(),
                    edit: Rc::downgrade(native.edit.as_ref()?),
                    applying: native.applying.clone(),
                    editors: _editors.clone(),
                    ack: _ack,
                    answer,
                    selected: None,
                })),
            })
        })
        .collect()
}

pub(in crate::desktop) fn run(batch: Vec<Request>) {
    #[cfg(feature = "commands")]
    let mut batch = batch;
    // Test the whole batch against its input watermark before the first
    // replacement advances the serial for the next one. A `format` works
    // on the text and the selection that the field has when it runs.
    #[cfg(feature = "commands")]
    batch.retain(|request| match request {
        Request::Edit(write) => {
            let edit = write.edit.upgrade();
            write.formats() || edit.is_some_and(|e| e.sent.get() <= write.ack)
        }
        _ => true,
    });
    #[cfg(feature = "commands")]
    let mut writes = Vec::new();
    for request in batch {
        match request {
            Request::Focus(widget) => scroll::reveal(&widget, true),
            Request::Align(widget, how) => scroll::align(&widget, how),
            Request::ScrollBy(port, snap, delta) => scroll::scroll_by(&port, &snap, delta),
            Request::ScrollWithin(port, aim) => scroll::scroll_within(&port, aim),
            #[cfg(feature = "commands")]
            Request::Open(_, Some(field)) => field.open(),
            // A `GtkDropDown` opens its list.
            #[cfg(feature = "commands")]
            Request::Open(select, None) => {
                select.activate();
            }
            #[cfg(feature = "commands")]
            Request::Edit(mut write) => {
                if let Some(edit) = write.waits() {
                    edit.waiting.borrow_mut().push(Request::Edit(write));
                    continue;
                }
                write.apply();
                writes.push(write);
            }
        }
    }
    #[cfg(feature = "commands")]
    for mut write in writes {
        write.confirm();
    }
}

#[cfg(feature = "commands")]
use {
    crate::host::{unformatted, NO_MARKDOWN},
    exact_core_engine::EditorCommand,
    field::{Answer, Write},
};

#[cfg(feature = "commands")]
mod field {
    use super::*;
    use exact_core_engine::{ReplacementSelection, TextReplacement};
    use exact_markdown as md;
    use std::borrow::Cow;

    pub(in crate::desktop) struct Write {
        pub(super) command: EditorCommand,
        pub(super) widget: Widget,
        pub(super) edit: std::rc::Weak<FieldEdit>,
        pub(super) applying: Rc<Cell<bool>>,
        pub(super) editors: Rc<Editors>,
        pub(super) ack: u64,
        pub(super) answer: Option<Answer>,
        /// The text and the range that the command left in the field.
        pub(super) selected: Option<(glib::GString, [i32; 2])>,
    }

    /// Says once what became of a `setSelectionRange` with `then=` (LLP 1258.001 D3.3). A
    /// command that is dropped on its way answers `unavailable`.
    pub(super) struct Answer {
        ticket: u32,
        outcome: String,
        input: Sender<Action>,
    }

    impl Answer {
        pub(super) fn to(command: &EditorCommand, input: &Sender<Action>) -> Option<Self> {
            let &EditorCommand::Range { ticket, .. } = command else {
                return None;
            };
            (ticket != 0).then(|| Self {
                ticket,
                outcome: "unavailable".into(),
                input: input.clone(),
            })
        }
    }

    impl Drop for Answer {
        fn drop(&mut self) {
            let outcome = std::mem::take(&mut self.outcome);
            let _ = self.input.send(Action::Selected(self.ticket, outcome));
        }
    }

    enum Field {
        Line(gtk4::Text),
        Body(TextView),
    }

    impl Field {
        fn from(widget: &Widget) -> Option<Self> {
            if let Some(entry) = widget.downcast_ref::<Entry>() {
                Some(Self::Line(entry.delegate()?.downcast().ok()?))
            } else {
                editor(widget).map(Self::Body)
            }
        }

        fn usable(&self) -> bool {
            match self {
                Self::Line(text) => text.is_editable() && text.is_sensitive() && text.is_mapped(),
                Self::Body(view) => view.is_editable() && view.is_sensitive() && view.is_mapped(),
            }
        }

        fn focus(&self) -> bool {
            match self {
                Self::Line(text) => text.is_focus() || text.grab_focus_without_selecting(),
                Self::Body(view) => view.is_focus() || view.grab_focus(),
            }
        }

        /// On Wayland only the active window can own the primary selection. A text view drops
        /// its range when the compositor refuses it, so it does not ask before then.
        fn defer_primary(&self, window: &Window, edit: &Rc<FieldEdit>) {
            let Self::Body(view) = self else { return };
            if window.is_active() || view.display().backend().is_x11() || edit.apart.replace(true) {
                return;
            }
            let (buffer, primary) = (view.buffer(), view.primary_clipboard());
            buffer.remove_selection_clipboard(&primary);
            let watched: Rc<RefCell<Option<_>>> = Rc::default();
            let (weak, handlers) = (Rc::downgrade(edit), watched.clone());
            let restore = Rc::new(move || {
                let Some((window, active, view, unrealize)) = handlers.take() else {
                    return;
                };
                Window::disconnect(&window, active);
                TextView::disconnect(&view, unrealize);
                buffer.add_selection_clipboard(&primary);
                if let Some(edit) = weak.upgrade() {
                    edit.apart.set(false);
                }
            });
            let again = restore.clone();
            // An unrealized view releases the clipboard, so it must have it again.
            watched.replace(Some((
                window.clone(),
                window.connect_is_active_notify(move |_| restore()),
                view.clone(),
                view.connect_unrealize(move |_| again()),
            )));
        }

        fn source(&self) -> glib::GString {
            match self {
                Self::Line(text) => text.text(),
                Self::Body(view) => {
                    let b = view.buffer();
                    let (a, z) = b.bounds();
                    b.text(&a, &z, true)
                }
            }
        }

        fn selection(&self) -> [i32; 2] {
            match self {
                Self::Line(text) => [text.selection_bound(), text.position()],
                Self::Body(view) => {
                    let b = view.buffer();
                    [
                        b.iter_at_mark(&b.selection_bound()).offset(),
                        b.cursor_position(),
                    ]
                }
            }
        }

        fn select(&self, [anchor, cursor]: [i32; 2]) {
            match self {
                Self::Line(text) => text.select_region(anchor, cursor),
                Self::Body(view) => {
                    let b = view.buffer();
                    b.select_range(&b.iter_at_offset(cursor), &b.iter_at_offset(anchor));
                    view.scroll_mark_onscreen(&b.get_insert());
                }
            }
        }

        fn replace(&self, [a, z]: [i32; 2], value: &str) {
            match self {
                Self::Line(text) => {
                    if history::commit(text, [a, z], value) {
                        return;
                    }
                    // Keep PRIMARY on X11 by moving a live selection onto the
                    // inserted text before removing the original characters.
                    let max = text.max_length();
                    let fits = text.buffer().bytes() + value.len() <= u16::MAX as usize
                        && (max == 0
                            || i32::from(text.buffer().length()) + value.chars().count() as i32
                                <= max);
                    if fits && !value.is_empty() && text.selection_bounds().is_some() {
                        let mut end = z;
                        text.insert_text(value, &mut end);
                        text.select_region(z, end);
                        text.delete_text(a, z);
                    } else {
                        text.delete_text(a, z);
                        if !value.is_empty() {
                            let mut at = a;
                            text.insert_text(value, &mut at);
                        }
                    }
                }
                Self::Body(view) => {
                    let b = view.buffer();
                    b.begin_user_action();
                    let mut end = b.iter_at_offset(z);
                    b.insert(&mut end, value);
                    if !value.is_empty() && b.has_selection() {
                        b.select_range(&end, &b.iter_at_offset(z));
                    }
                    b.delete(&mut b.iter_at_offset(a), &mut b.iter_at_offset(z));
                    b.end_user_action();
                }
            }
        }
    }

    impl Write {
        pub(super) fn formats(&self) -> bool {
            matches!(self.command, EditorCommand::Format(_))
        }

        /// The field whose composition has to end before this `format` runs.
        pub(super) fn waits(&self) -> Option<Rc<FieldEdit>> {
            let edit = self.edit.upgrade().filter(|_| self.formats())?;
            if history::composing(&edit) {
                return Some(edit);
            }
            let window = self.widget.root().and_downcast::<Window>()?;
            self.editors
                .focused(&window)
                .filter(|edit| history::composing(edit))
        }

        fn composing(&self, edit: &FieldEdit) -> bool {
            let window = self.widget.root().and_downcast::<Window>();
            edit.marked.get()
                || edit.settling.get()
                || window.is_some_and(|w| self.editors.composing(&w))
        }

        /// Read the field again after the batch, in which a later command can have changed it.
        pub(super) fn confirm(&mut self) {
            let Some(mut answer) = self.answer.take() else {
                return;
            };
            let (Some(edit), Some(field)) = (self.edit.upgrade(), Field::from(&self.widget)) else {
                return;
            };
            if !field.usable() {
                return;
            }
            // Marked text in another field keeps the focus there, and its end is not heard here.
            if edit.marked.get() || edit.settling.get() {
                answer.outcome = "composing".into();
            } else if let Some((text, ends)) = self.selected.take() {
                if field.source() == text && field.selection() == ends {
                    let [a, z] = ends.map(|at| units(&text, at));
                    answer.outcome = format!("selected {} {}", a.min(z), a.max(z));
                }
            }
        }

        pub(super) fn apply(&mut self) {
            if let Err(why) = self.write() {
                unformatted(&self.command, why);
            }
        }

        fn write(&mut self) -> Result<(), &'static str> {
            let edit = self.edit.upgrade().ok_or(NO_MARKDOWN)?;
            let window = self.widget.root().and_downcast::<Window>();
            let window = window.ok_or(NO_MARKDOWN)?;
            let field = Field::from(&self.widget).ok_or(NO_MARKDOWN)?;
            let before = edit.sent.get();
            // A field can stop being Markdown while the command waits for a composition.
            let valid = || {
                field.usable()
                    && (edit.markdown.get() || !self.formats())
                    && !self.composing(&edit)
                    && edit.sent.get() == before
            };
            if !valid() {
                return Err(NO_MARKDOWN);
            }
            let source = field.source();
            let selection = field.selection();
            let limit = edit.limit.get();
            let change = Change::read(&self.command, &source, selection, &field, limit)
                .ok_or("It does not apply to this text or selection.")?;
            if !field.focus()
                || !valid()
                || field.source() != source
                || !self
                    .editors
                    .focused(&window)
                    .is_some_and(|f| Rc::ptr_eq(&edit, &f))
            {
                return Err("The field did not take the focus.");
            }
            field.defer_primary(&window, &edit);
            if let Some(replace) = change.replace {
                self.applying.set(true);
                field.replace(replace.range, &replace.value);
                self.applying.set(false);
                let current = field.source();
                let matched = replace.matches(&source, &current);
                if current != source {
                    let ends = [selection, change.selection];
                    let ends = (matched && self.formats()).then_some(ends);
                    edit.steps.borrow_mut().add(&source, &current, ends);
                    edit.publish(current.into());
                }
                // Native filters can change the result. Never retry an edit
                // or select offsets computed for a different string.
                if !matched {
                    return Ok(());
                }
            }
            field.select(change.selection);
            if let (Some(said), Field::Body(view)) = (change.said, &field) {
                announce(view, &said, gtk4::AccessibleAnnouncementPriority::Medium);
            }
            if self.answer.is_some() {
                self.selected = Some((field.source(), change.selection));
            }
            if let Field::Line(text) = &field {
                history::selection(text, &edit);
            }
            scroll::reveal(&self.widget, false);
            Ok(())
        }
    }

    // Offsets outside the text clamp to its end. A UTF-16 offset between
    // a surrogate pair has no GTK character boundary.
    fn offset(source: &str, mut units: u32) -> Option<i32> {
        let mut count = 0;
        for c in source.chars() {
            if units == 0 {
                break;
            }
            units = units.checked_sub(c.len_utf16() as u32)?;
            count += 1;
        }
        Some(count)
    }

    fn byte(source: &str, chars: i32) -> usize {
        let mut chars = source.char_indices().skip(chars as usize);
        chars.next().map_or(source.len(), |(at, _)| at)
    }

    fn units(source: &str, chars: i32) -> usize {
        let chars = source.chars().take(chars as usize);
        chars.map(char::len_utf16).sum()
    }

    struct Replacement<'a> {
        range: [i32; 2],
        bytes: std::ops::Range<usize>,
        value: Cow<'a, str>,
    }

    impl Replacement<'_> {
        fn matches(&self, source: &str, actual: &str) -> bool {
            actual
                .strip_prefix(&source[..self.bytes.start])
                .and_then(|s| s.strip_suffix(&source[self.bytes.end..]))
                == Some(&*self.value)
        }
    }

    struct Change<'a> {
        replace: Option<Replacement<'a>>,
        selection: [i32; 2],
        /// What a screen reader says after the edit.
        said: Option<String>,
    }

    impl<'a> Change<'a> {
        fn read(
            command: &'a EditorCommand,
            source: &str,
            selection: [i32; 2],
            field: &Field,
            limit: Option<u32>,
        ) -> Option<Self> {
            let range = |[a, z]: [u32; 2]| Some([offset(source, a)?, offset(source, z)?]);
            let mut replace = None;
            let selection = match command {
                EditorCommand::Format(words) => {
                    return Self::format(words, source, selection, field, limit);
                }
                EditorCommand::Select => [0, source.chars().count() as i32],
                EditorCommand::Range {
                    offsets, backward, ..
                } => {
                    let [a, z] = range(*offsets)?;
                    if *backward {
                        [z, a]
                    } else {
                        [a, z]
                    }
                }
                EditorCommand::Replace(edit) => {
                    let TextReplacement {
                        text,
                        range: explicit,
                        selection: mode,
                    } = edit.as_ref();
                    let [anchor, cursor] = selection;
                    let (lo, hi) = (anchor.min(cursor), anchor.max(cursor));
                    let [a, z] = match explicit {
                        Some(pair) => range(*pair)?,
                        None => [lo, hi],
                    };
                    if text.contains('\0') {
                        return None;
                    }
                    let [start, end] = [a, z].map(|at| byte(source, at));
                    let after = a.checked_add(i32::try_from(text.chars().count()).ok()?)?;
                    let bytes = source.len() - (end - start) + text.len();
                    if bytes > i32::MAX as usize {
                        return None;
                    }
                    if let Field::Line(line) = field {
                        let max = line.max_length();
                        if text.contains(['\r', '\n'])
                            || bytes > u16::MAX as usize
                            || (max > 0
                                && source.chars().count() as i32 - (z - a) + (after - a) > max)
                        {
                            return None;
                        }
                    }
                    if source[start..end] != **text {
                        replace = Some(Replacement {
                            range: [a, z],
                            bytes: start..end,
                            value: Cow::Borrowed(text),
                        });
                    }
                    match mode {
                        ReplacementSelection::Select => [a, after],
                        ReplacementSelection::Start => [a, a],
                        ReplacementSelection::End => [after, after],
                        ReplacementSelection::Preserve => {
                            let shift = |v, inside| {
                                if v > z {
                                    v - z + after
                                } else if v > a {
                                    inside
                                } else {
                                    v
                                }
                            };
                            let next = [shift(lo, a), shift(hi, after)];
                            if anchor > cursor {
                                [next[1], next[0]]
                            } else {
                                next
                            }
                        }
                    }
                }
            };
            Some(Self {
                replace,
                selection,
                said: None,
            })
        }

        /// The edit of a Markdown command as one replacement, or none if it changes nothing.
        fn format(
            [name, argument]: &[String; 2],
            source: &str,
            [anchor, cursor]: [i32; 2],
            field: &Field,
            limit: Option<u32>,
        ) -> Option<Self> {
            let Field::Body(view) = field else {
                return None;
            };
            let [start, end] = [anchor.min(cursor), anchor.max(cursor)];
            let range = md::Range::new(units(source, start) as u32, units(source, end) as u32);
            let mut said = None;
            let edit = match md::BlockMove::command(name).filter(|_| argument.is_empty()) {
                // A block moves only in the editor that already has the focus.
                Some(_) if !view.is_focus() => return None,
                Some(step) => {
                    let edit = step.edit(source, range);
                    let words = step.announcement(source, range);
                    if edit.is_none() {
                        announce(view, &words, gtk4::AccessibleAnnouncementPriority::Medium);
                    }
                    said = Some(words);
                    edit?
                }
                None => {
                    let (replacements, after) =
                        md::wire::replacements(source, &[range], name, argument).ok()?;
                    md::Edit {
                        replacements,
                        selection: after[0],
                    }
                }
            };
            let ends = [
                edit.replacements.first()?.0.start,
                edit.replacements.last()?.0.end,
            ];
            let range = [offset(source, ends[0])?, offset(source, ends[1])?];
            let bytes = byte(source, range[0])..byte(source, range[1]);
            let text = edit.apply(source);
            let tail = &source[bytes.end..];
            let value = &text[bytes.start..text.len() - tail.len()];
            // Text cut to `maxlength` could leave half a marker.
            let kept = [&source[..bytes.start], tail];
            if value == &source[bytes.clone()]
                || value.contains('\0')
                || exact_core_engine::fit_field(limit, kept, value).len() < value.len()
            {
                return None;
            }
            let mut selection = [
                offset(&text, edit.selection.start)?,
                offset(&text, edit.selection.end)?,
            ];
            if anchor > cursor {
                selection.reverse();
            }
            Some(Self {
                replace: Some(Replacement {
                    range,
                    bytes,
                    value: Cow::Owned(value.to_owned()),
                }),
                selection,
                said,
            })
        }
    }
}

/// The clicks of a mouse in a row, by their places in the window. GTK counts by the place in the
/// widget, which the press itself can move, and counts a tap as a click.
#[derive(Clone, Copy, Default)]
pub(in super::super) struct Tally {
    first: (f64, f64),
    last: u32,
    count: u32,
}

impl Tally {
    /// Count a press at a time in milliseconds. `within` has the longest time between two clicks
    /// and how far they can be apart.
    pub fn next(&mut self, at: (f64, f64), time: u32, within: (i32, i32)) -> u32 {
        self.stay(at, within.1);
        let late = time.wrapping_sub(self.last) > within.0 as u32;
        if self.count == 0 || late {
            (self.count, self.first) = (0, at);
        }
        self.count += 1;
        self.last = time;
        self.count
    }

    /// Start over if the pointer is `distance` away from the first press, as after a drag.
    pub fn stay(&mut self, at: (f64, f64), distance: i32) {
        let (x, y) = self.first;
        if (at.0 - x).abs().max((at.1 - y).abs()) >= distance.into() {
            self.count = 0;
        }
    }

    pub fn press(&mut self, widget: &Widget, event: &gdk::Event) -> u32 {
        let Some(at) = event.position().filter(|_| !event.is::<gdk::TouchEvent>()) else {
            *self = Self::default();
            return 1;
        };
        let settings = widget.settings();
        let time = settings.gtk_double_click_time();
        self.next(
            at,
            event.time(),
            (time, settings.gtk_double_click_distance()),
        )
    }
}

pub(in super::super) fn click(button: &impl IsA<Widget>) -> Option<gtk4::GestureClick> {
    button
        .observe_controllers()
        .iter::<glib::Object>()
        .filter_map(|controller| controller.ok()?.downcast::<gtk4::GestureClick>().ok())
        .find(|click| click.button() != gdk::BUTTON_MIDDLE)
}

/// Whether the worker needs the mouse of a press. A link needs it to know that Control was held.
pub(super) fn hears_mouse(c: &Control) -> bool {
    c.meta.mouse_press || c.apart
}

pub(in super::super) fn button_release(
    button: &impl IsA<Widget>,
    c: &Control,
) -> Result<Option<impl Fn() -> Option<MouseRelease>>, String> {
    hears_mouse(c)
        .then(|| release_reader(button.upcast_ref()))
        .transpose()
}

#[derive(Default)]
pub(in super::super) struct Clicks {
    tally: Cell<Tally>,
    detail: Cell<u32>,
}

impl Clicks {
    pub fn pressed(&self, gesture: &gtk4::GestureClick) {
        let mut tally = self.tally.get();
        let press = gesture.widget().zip(gesture.current_event());
        let count = press.map_or(1, |(widget, event)| tally.press(&widget, &event));
        self.tally.set(tally);
        self.detail.set(count);
    }

    /// Hear the drag of a press, or the gesture that takes the press from this one. Either starts
    /// the count again.
    pub fn moved(&self, gesture: &gtk4::GestureClick) {
        let mut tally = self.tally.take();
        let at = gesture.current_event().and_then(|event| event.position());
        if let Some((widget, at)) = gesture.widget().zip(at) {
            tally.stay(at, widget.settings().gtk_double_click_distance());
            self.tally.set(tally);
        }
    }

    /// Count the clicks of a gesture.
    pub fn follow(self: &Rc<Self>, gesture: &gtk4::GestureClick) {
        let [pressed, moved, lost] = [(); 3].map(|()| self.clone());
        gesture.connect_pressed(move |gesture, _, _, _| pressed.pressed(gesture));
        gesture.connect_update(move |gesture, _| moved.moved(gesture));
        gesture.connect_cancel(move |gesture, _| lost.moved(gesture));
    }

    pub fn release(&self, gesture: &gtk4::GestureClick, widget: &Widget) -> Option<MouseRelease> {
        use gdk::EventType;
        let event = gesture.current_event()?;
        if !matches!(
            event.event_type(),
            EventType::ButtonRelease | EventType::TouchEnd
        ) {
            return None;
        }
        place(widget, &event, self.detail.get().max(1))
    }
}

// A keyboard or accessibility activation has no current release, even after a cancelled drag.
fn release_reader(button: &Widget) -> Result<impl Fn() -> Option<MouseRelease>, String> {
    let gesture = click(button).ok_or("button has no click gesture")?;
    let clicks = Rc::<Clicks>::default();
    clicks.follow(&gesture);
    let gesture = gesture.downgrade();
    Ok(move || {
        let gesture = gesture.upgrade()?;
        clicks.release(&gesture, &gesture.widget()?)
    })
}

/// The root overlay, which sits below the title and menu bars, outside page scrolling.
pub(in super::super) fn viewport(window: &Window) -> Option<Widget> {
    let root = window.child()?;
    if root.is::<gtk4::Box>() {
        root.last_child()
    } else {
        Some(root)
    }
}

/// The box of a widget, from the corner of the viewport.
pub(in super::super) fn bounds(widget: &Widget) -> Option<gtk4::graphene::Rect> {
    let window = widget.native().and_downcast::<Window>()?;
    widget.compute_bounds(&viewport(&window)?)
}

/// Where an event of the pointer is in the page and in the widget.
pub(in super::super) fn place(
    widget: &Widget,
    event: &gdk::Event,
    detail: u32,
) -> Option<MouseRelease> {
    let window = widget.native().and_downcast::<Window>()?;
    let [client, local] = points(widget, &window, event.position()?)?;
    let bounds = widget.compute_bounds(widget)?;
    let border = [local[0] - bounds.x(), local[1] - bounds.y()];
    let mut release = held(event.modifier_state()).release(client, Some(border), detail);
    release.modifiers |= (pointer(event) as u8) << 4 | locks(event.seat());
    Some(release)
}

/// A place on the surface of a window, from the corners of the viewport and of a widget.
fn points(widget: &Widget, window: &Window, (x, y): (f64, f64)) -> Option<[[f32; 2]; 2]> {
    let (dx, dy) = window.surface_transform();
    let point = gtk4::graphene::Point::new((x - dx) as f32, (y - dy) as f32);
    let client = window.compute_point(&viewport(window)?, &point)?;
    let local = window.compute_point(widget, &point)?;
    Some([client, local].map(|p| [p.x(), p.y()]))
}

/// The mouse as it comes over a box or leaves it. Use the motion being delivered when available,
/// since the device may already be elsewhere. `at` is where the mouse came over the widget, or was
/// last in it: a mouse that has left the window has no other place. `corner` is that of the box,
/// from the corner of the viewport.
pub(in super::super) fn crossing(
    widget: &Widget,
    entered: bool,
    at: (f64, f64),
    corner: [f32; 2],
    event: Option<&gdk::Event>,
) -> Option<Box<exact_engine_api::Crossing>> {
    let window = widget.native().and_downcast::<Window>()?;
    let seat = WidgetExt::display(widget).default_seat()?;
    let mouse = seat.pointer()?;
    let seen = match event {
        Some(event) => event
            .position()
            .map(|(x, y)| (x, y, event.modifier_state())),
        None => window.surface()?.device_position(&mouse),
    };
    let client = match seen.filter(|_| !entered) {
        Some((x, y, _)) => points(widget, &window, (x, y))?[0],
        None => {
            let at = gtk4::graphene::Point::new(at.0 as f32, at.1 as f32);
            let client = widget.compute_point(&viewport(&window)?, &at)?;
            [client.x(), client.y()]
        }
    };
    let mask = seen.map_or_else(|| mouse.modifier_state(), |(_, _, mask)| mask);
    let border = [client[0] - corner[0], client[1] - corner[1]];
    let mut at = held(mask).release(client, Some(border), 1);
    at.modifiers |= locks(Some(seat));
    let buttons = buttons(mask);
    Some(Box::new(exact_engine_api::Crossing { at, buttons }))
}

/// The buttons that are down, as DOM's `buttons` has them.
pub(in super::super) fn buttons(mask: gdk::ModifierType) -> u8 {
    use gdk::ModifierType as M;
    let buttons = [
        (M::BUTTON1_MASK, 1),
        (M::BUTTON3_MASK, 2),
        (M::BUTTON2_MASK, 4),
    ];
    let down = buttons.iter().filter(|(button, _)| mask.contains(*button));
    down.map(|(_, bit)| bit).sum()
}

pub(in super::super) fn held(mask: gdk::ModifierType) -> crate::Held {
    use gdk::ModifierType as M;
    crate::Held {
        locks: 0,
        shift: mask.contains(M::SHIFT_MASK),
        control: mask.contains(M::CONTROL_MASK),
        alt: mask.contains(M::ALT_MASK),
        meta: mask.intersects(M::SUPER_MASK | M::META_MASK),
    }
}

pub(in super::super) fn pointer(event: &gdk::Event) -> exact_engine_api::PointerType {
    use exact_engine_api::PointerType::{Mouse, Pen, Touch};
    use gdk::EventType::{TouchBegin, TouchEnd};
    let tool = event.device_tool().map(|tool| tool.tool_type());
    match (event.event_type(), tool) {
        (TouchBegin | TouchEnd, _) => Touch,
        (_, None | Some(gdk::DeviceToolType::Mouse)) => Mouse,
        _ => Pen,
    }
}

/// The lock keys that are on, as an event record has them.
pub(in super::super) fn locks(seat: Option<gdk::Seat>) -> u8 {
    use exact_core_plan::{CAPS_LOCK, NUM_LOCK};
    let keyboard = seat.and_then(|seat| seat.keyboard());
    keyboard.map_or(0, |keys| {
        let caps = if keys.is_caps_locked() { CAPS_LOCK } else { 0 };
        caps | if keys.is_num_locked() { NUM_LOCK } else { 0 }
    })
}
