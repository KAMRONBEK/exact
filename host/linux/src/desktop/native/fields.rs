//! A field of text while a person edits it, and what the input method learns of it.
use super::*;
use crate::shaped::spoken;
use exact_schema::Language;
use gtk4::{TextBuffer, TextTag};

pub(super) fn field_state(field: &impl IsA<gtk4::Accessible>, c: &Control) -> bool {
    use gtk4::AccessibleInvalidState as Invalid;
    let prefs = c.meta.preferences.as_deref();
    let read_only = prefs.is_some_and(|p| p.read_only);
    let invalid = match prefs.and_then(|p| p.invalid.as_deref()) {
        None | Some("false" | "") => Invalid::False,
        Some("grammar") => Invalid::Grammar,
        Some("spelling") => Invalid::Spelling,
        Some(_) => Invalid::True,
    };
    field.update_state(&[State::Invalid(invalid)]);
    field.update_property(&[Property::ReadOnly(read_only)]);
    !read_only
}

pub(super) fn field_hints(
    meta: &exact_core_engine::TerminalNodeMeta,
) -> (InputPurpose, InputHints) {
    let p = meta.preferences.as_deref();
    let mode = p.and_then(|p| p.input_mode.as_deref());
    let purpose = if meta.secure {
        InputPurpose::Password
    } else {
        match mode {
            Some("email") => InputPurpose::Email,
            Some("url") => InputPurpose::Url,
            Some("numeric") => InputPurpose::Digits,
            Some("decimal") => InputPurpose::Number,
            Some("tel") => InputPurpose::Phone,
            _ => InputPurpose::FreeForm,
        }
    };
    let mut hints = match p.and_then(|p| p.capitalization.as_deref()) {
        Some("characters") => InputHints::UPPERCASE_CHARS,
        Some("words") => InputHints::UPPERCASE_WORDS,
        Some("sentences" | "on") => InputHints::UPPERCASE_SENTENCES,
        _ => InputHints::empty(),
    };
    if meta.secure || p.and_then(|p| p.completion.as_deref()) == Some("off") {
        hints = InputHints::PRIVATE | InputHints::NO_SPELLCHECK;
    } else if let Some(p) = p {
        let correct = p.autocorrect.as_deref();
        if p.text_replacement != Some(false)
            && correct != Some("off")
            && (p.completion.is_some() || correct == Some("on"))
        {
            hints |= InputHints::WORD_COMPLETION;
        }
        match p.spellcheck {
            Some(true) => hints |= InputHints::SPELLCHECK,
            Some(false) => hints |= InputHints::NO_SPELLCHECK,
            None => {}
        }
    }
    (purpose, hints)
}

/// Give the text of an entry the glyphs of a label in the same language.
pub(super) fn speak_entry(field: &Entry, language: Language) {
    let attrs = spoken(language).map(|attr| {
        let attrs = pango::AttrList::new();
        attrs.insert(attr);
        attrs
    });
    if field.attributes() != attrs {
        field.set_attributes(&attrs.unwrap_or_default());
    }
}

/// The tag that holds the language of a text area. A buffer without a language has none.
const LANGUAGE_TAG: &str = "exact-language";

/// Give the text of a text area the glyphs of a label in the same language. A `GtkTextView` tells
/// assistive technology the language of a tag and does not shape in it, so the tag also names the
/// fonts that Pango chooses for the language.
pub(super) fn speak_area(view: &TextView, language: Language) {
    let buffer = view.buffer();
    let tags = buffer.tag_table();
    let held = tags.lookup(LANGUAGE_TAG);
    if language == Language::default() {
        if let Some(tag) = held {
            tags.remove(&tag);
        }
        return;
    }
    let tag = held.unwrap_or_else(|| {
        let tag = TextTag::new(Some(LANGUAGE_TAG));
        tags.add(&tag);
        // The font of a Markdown style goes over this one.
        tag.set_priority(0);
        tag
    });
    if tag.language().as_deref() != Some(language.tag()) {
        tag.set_language(Some(language.tag()));
    }
    // The view's own context keeps the previous font until the next frame.
    let fonts = fonts_of(&view.create_pango_context(), language);
    if tag.family().as_deref() != Some(&*fonts) {
        tag.set_family(Some(&fonts));
    }
    keep_language(&buffer);
}

/// The widget's own font, then those that draw the letters of the language. A family such as `Sans`
/// stands for a list of fonts that would come before them, so the first is the font it resolves to.
fn fonts_of(context: &pango::Context, language: Language) -> String {
    // Font configurations name the regions of written Chinese, not its scripts.
    let subtag = |name| {
        language
            .tag()
            .split('-')
            .any(|part| part.eq_ignore_ascii_case(name))
    };
    let language = pango::Language::from_string(match language.tag() {
        _ if subtag("Hans") => "zh-cn",
        _ if subtag("Hant") => "zh-tw",
        tag => tag,
    });
    let own = context.font_description().unwrap_or_default();
    let name = |font: pango::Font| font.describe().family().map(|name| name.to_string());
    let mut families: Vec<_> = context.load_font(&own).and_then(name).into_iter().collect();
    if let Some(fonts) = context.load_fontset(&own, &language) {
        for letter in language.sample_string().chars() {
            let family = name(fonts.font(letter.into()));
            families.extend(family.filter(|name| !families.contains(name)));
        }
    }
    families.join(",")
}

/// Put the language on text that does not have it yet. Typed text does not take the tag before it.
pub(in crate::desktop) fn keep_language(buffer: &TextBuffer) {
    let Some(tag) = buffer.tag_table().lookup(LANGUAGE_TAG) else {
        return;
    };
    let mut at = buffer.start_iter();
    while !at.is_end() {
        let mut end = at;
        end.forward_to_tag_toggle(Some(&tag));
        if !at.has_tag(&tag) {
            buffer.apply_tag(&tag, &at, &end);
        }
        at = end;
    }
}

pub(in crate::desktop) fn editor(w: &Widget) -> Option<TextView> {
    w.downcast_ref::<ScrolledWindow>()?.child()?.downcast().ok()
}

/// Several AT-SPI calls can run before the next idle. Share one pending
/// clear across the window so an edit in another field cannot overtake it.
#[derive(Default)]
pub(super) struct PendingClear {
    pending: Cell<Option<(glib::Source, std::rc::Weak<FieldEdit>)>>,
}

impl PendingClear {
    fn finish(&self, refill: Option<(Target, &glib::Source)>) {
        let Some((source, weak)) = self.pending.take() else {
            return;
        };
        let Some(edit) = weak.upgrade() else { return };
        if refill != Some((edit.target, &source)) {
            edit.typed(String::new());
        }
    }
}

impl Mounts {
    pub(in crate::desktop) fn finish_edit(&self) {
        if let Some(clear) = self.clear.get() {
            clear.finish(None);
        }
    }
}

pub(super) struct FieldEdit {
    target: Target,
    serial: Rc<Cell<u64>>,
    input: Sender<Action>,
    pub(super) focus_serial: Cell<u64>,
    pub(super) advance: Cell<bool>,
    pub(super) sent: Cell<u64>,
    pub(super) limit: Cell<Option<u32>>,
    pub(super) marked: Cell<bool>,
    pub(super) settling: Cell<bool>,
    deferred: Cell<bool>,
    /// Whether the current outermost buffer action has changed the text.
    pub(super) action: Cell<Option<bool>>,
    clear: Rc<PendingClear>,
    /// Whether the text view leaves the primary selection alone.
    #[cfg(feature = "commands")]
    pub(super) apart: Cell<bool>,
    /// Each `format` that waits for this field's composition to end.
    #[cfg(feature = "commands")]
    pub(super) waiting: RefCell<Vec<aim::Request>>,
    #[cfg(feature = "commands")]
    pub(super) steps: RefCell<history::Steps>,
    /// Whether the app shows this field as Markdown now.
    #[cfg(feature = "commands")]
    pub(super) markdown: Cell<bool>,
    pub(super) selection: Cell<u64>,
    pub(super) ink: RefCell<ink::Shown>,
}

impl FieldEdit {
    pub(super) fn new(
        target: Target,
        serial: Rc<Cell<u64>>,
        input: Sender<Action>,
        mounts: &Mounts,
    ) -> Rc<Self> {
        Rc::new(Self {
            target,
            serial,
            input,
            focus_serial: Cell::default(),
            advance: Cell::default(),
            sent: Cell::default(),
            limit: Cell::default(),
            marked: Cell::default(),
            settling: Cell::default(),
            deferred: Cell::default(),
            action: Cell::default(),
            clear: mounts.clear.get_or_init(Default::default).clone(),
            #[cfg(feature = "commands")]
            apart: Cell::default(),
            #[cfg(feature = "commands")]
            waiting: RefCell::default(),
            #[cfg(feature = "commands")]
            steps: RefCell::default(),
            #[cfg(feature = "commands")]
            markdown: Cell::default(),
            selection: Cell::default(),
            ink: RefCell::default(),
        })
    }

    pub(super) fn observe(
        self: &Rc<Self>,
        input: Sender<Action>,
        field: &Widget,
        applying: Rc<Cell<bool>>,
    ) -> impl Fn(&str) + 'static {
        let area = field.downcast_ref::<TextView>().map(|v| v.downgrade());
        let preedit = scroll::watch_caret(field, applying);
        let weak = Rc::downgrade(self);
        move |text| {
            let Some(edit) = weak.upgrade() else { return };
            preedit(!text.is_empty());
            history::invalidate(&edit);
            let active = !text.is_empty();
            if edit.marked.replace(active) == active {
                return;
            }
            if active {
                if let Some(view) = area.as_ref().and_then(|v| v.upgrade()) {
                    view.queue_draw();
                }
                return;
            }
            if edit.settling.replace(true) {
                return;
            }
            // GTK can clear the preedit before delivering the committed text.
            // Let that edit enter the queue first. Never replay a saved string.
            let area = area.clone();
            let weak = weak.clone();
            let input = input.clone();
            glib::idle_add_local_once(move || {
                let Some(edit) = weak.upgrade() else { return };
                edit.settling.set(false);
                if let Some(view) = area.and_then(|v| v.upgrade()) {
                    view.queue_draw();
                }
                if edit.marked.get() {
                    return;
                }
                if edit.deferred.take() {
                    let _ = input.send(Action::RefreshField(edit.target));
                }
                #[cfg(feature = "commands")]
                aim::run(edit.waiting.take());
            });
        }
    }

    pub(super) fn changed(self: &Rc<Self>, applying: Rc<Cell<bool>>) -> impl Fn(String) + 'static {
        let weak = Rc::downgrade(self);
        move |text| {
            if !applying.get() {
                if let Some(edit) = weak.upgrade() {
                    edit.clear.finish(None);
                    edit.typed(text);
                }
            }
        }
    }

    fn typed(&self, text: String) {
        #[cfg(feature = "commands")]
        self.steps.borrow_mut().typed(&text);
        self.send(text);
    }

    /// A paste deletes the selection and inserts the replacement in one
    /// outermost user action. Only the final value may reach the app.
    pub(super) fn watch_buffer(self: &Rc<Self>, buffer: &TextBuffer, applying: Rc<Cell<bool>>) {
        let weak = Rc::downgrade(self);
        buffer.connect_begin_user_action(move |_| {
            if let Some(edit) = weak.upgrade() {
                edit.clear.finish(None);
                edit.action.set(Some(false));
            }
        });
        let weak = Rc::downgrade(self);
        let guard = applying.clone();
        buffer.connect_end_user_action(move |b| {
            let Some(edit) = weak.upgrade() else { return };
            if edit.action.take() == Some(true) && !guard.get() {
                edit.read_buffer(b);
            }
        });
        let weak = Rc::downgrade(self);
        buffer.connect_changed(move |b| {
            keep_language(b);
            let Some(edit) = weak.upgrade() else { return };
            if applying.get() {
                return;
            }
            if edit.action.get().is_some() {
                edit.action.set(Some(true));
            } else {
                edit.ungrouped(b);
            }
        });
    }

    fn read_buffer(&self, b: &TextBuffer) {
        self.typed(b.text(&b.start_iter(), &b.end_iter(), true).into());
    }

    fn ungrouped(self: &Rc<Self>, b: &TextBuffer) {
        // AT-SPI SetTextContents calls set_text. It clears and refills the
        // buffer irreversibly, outside a user action. DeleteText is undoable.
        let reset = if b.enables_undo() && !b.can_undo() {
            glib::main_current_source()
        } else {
            None
        };
        match reset {
            Some(source) if b.char_count() == 0 => {
                self.clear.finish(None);
                self.clear.pending.set(Some((source, Rc::downgrade(self))));
                let clear = self.clear.clone();
                glib::idle_add_local_full(glib::Priority::HIGH, move || {
                    clear.finish(None);
                    glib::ControlFlow::Break
                });
                return;
            }
            Some(source) => self.clear.finish(Some((self.target, &source))),
            None => self.clear.finish(None),
        }
        self.read_buffer(b);
    }

    /// The start of `text` to insert instead when `maxlength` has no room for all of it.
    /// `applying` marks a write by the app and a step of the history, which stay whole.
    pub(super) fn cut(
        &self,
        value: impl FnOnce() -> glib::GString,
        text: &str,
        applying: &Cell<bool>,
    ) -> Option<usize> {
        let limit = self.limit.get().filter(|_| !applying.get())?;
        let fits = exact_core_engine::fit_field(Some(limit), [&value(), ""], text).len();
        (fits < text.len()).then_some(fits)
    }

    pub(super) fn publish(&self, text: String) {
        self.clear.finish(None);
        self.send(text);
    }

    /// What a Markdown editor calls with the formats at its selection.
    #[cfg(feature = "commands")]
    pub(super) fn tell_formats(&self) -> markdown::Tell {
        let (target, input) = (self.target, self.input.clone());
        Box::new(move |selection| {
            let _ = input.send(Action::Formats(target, Box::new(selection)));
        })
    }

    fn send(&self, text: String) {
        let n = self.serial.get() + 1;
        self.serial.set(n);
        self.sent.set(n);
        self.deferred.set(false);
        let _ = self.input.send(Action::Edit(self.target, n, text));
    }

    pub(super) fn ready(&self, ack: u64, differs: impl FnOnce() -> bool) -> bool {
        if self.sent.get() > ack {
            return false;
        }
        if self.marked.get() || self.settling.get() {
            self.deferred.set(differs());
            return false;
        }
        true
    }
}

/// A `format` for another field outlives the field whose composition it waits for.
#[cfg(feature = "commands")]
impl Drop for FieldEdit {
    fn drop(&mut self) {
        let waiting = self.waiting.take();
        if !waiting.is_empty() {
            glib::idle_add_local_once(move || aim::run(waiting));
        }
    }
}

const NODE: &str = "exact-node";

/// Let the window name `widget`'s node when the focus moves.
pub(in crate::desktop) fn name_node(widget: &Widget, target: Target) {
    // SAFETY: `NODE` holds a `Target` written and read only on this GTK thread.
    unsafe { widget.set_data(NODE, target) }
}

/// The node of a widget that shows an element, with its generation.
pub(in crate::desktop) fn node(widget: &Widget) -> Option<(u32, u32)> {
    target(widget).map(|t| (t.node, t.generation))
}

/// The element that a widget shows.
pub(in crate::desktop) fn target(widget: &Widget) -> Option<Target> {
    // SAFETY: As in `name_node`. The value is copied before GTK can drop it.
    unsafe { widget.data::<Target>(NODE).map(|target| *target.as_ref()) }
}

#[cfg(feature = "context-menus")]
const AROUND: &str = "exact-around";

/// Let the widget of a fixed box name the closest element around it that answers a secondary
/// click. GTK shows the box outside that element.
#[cfg(feature = "context-menus")]
pub(in crate::desktop) fn name_around(widget: &Widget, owner: Target) {
    // SAFETY: `AROUND` holds a `Target` written and read only on this GTK thread.
    unsafe { widget.set_data(AROUND, owner) }
}

/// The element that [`name_around`] gave `widget`.
#[cfg(feature = "context-menus")]
pub(in crate::desktop) fn around(widget: &Widget) -> Option<Target> {
    // SAFETY: As in `name_around`. The value is copied before GTK can drop it.
    unsafe { widget.data::<Target>(AROUND).map(|owner| *owner.as_ref()) }
}

/// The widget of an element, in or below `widget`.
pub(in crate::desktop) fn named(widget: &Widget, target: Target) -> Option<Widget> {
    if node(widget) == Some((target.node, target.generation)) {
        return Some(widget.clone());
    }
    std::iter::successors(widget.first_child(), WidgetExt::next_sibling)
        .find_map(|child| named(&child, target))
}

/// The node of the widget with the window's focus, or of the nearest one around it, with its
/// generation.
pub(in crate::desktop) fn focused_node(window: &Window) -> Option<(u32, u32)> {
    std::iter::successors(
        gtk4::prelude::GtkWindowExt::focus(window),
        WidgetExt::parent,
    )
    .find_map(|w| node(&w))
}

// A compositor can replace its keyboard without changing the focused
// editor. Only changes to the window's logical focus end an edit.
#[derive(Default)]
pub(in crate::desktop) struct Editors {
    fields: RefCell<HashMap<Widget, std::rc::Weak<FieldEdit>>>,
    active: Cell<Option<(Target, u64)>>,
    serial: Cell<u64>,
    /// The node with the focus, also when it is no field.
    node: Cell<Option<(u32, u32)>>,
}

impl Editors {
    pub fn register(&self, native: &Native) {
        if let Some(edit) = &native.edit {
            history::watch(native, edit);
        }
        self.keep(native);
    }

    pub fn forget(&self, gone: &Widget) {
        self.fields.borrow_mut().remove(gone);
    }

    /// Follow the focus of a field again after it left the window.
    pub fn keep(&self, native: &Native) {
        if let Some(edit) = &native.edit {
            self.fields
                .borrow_mut()
                .insert(native.widget.clone(), Rc::downgrade(edit));
        }
    }

    pub(super) fn focused(&self, window: &Window) -> Option<Rc<FieldEdit>> {
        let mut widget = gtk4::prelude::GtkWindowExt::focus(window)?;
        let fields = self.fields.borrow();
        loop {
            if let Some(field) = fields.get(&widget) {
                return field.upgrade();
            }
            widget = widget.parent()?;
        }
    }

    /// Run each `format` that waited only because this field had the focus.
    #[cfg(feature = "commands")]
    fn release(&self, target: Target) {
        let fields = self.fields.borrow();
        let mut fields = fields.values().filter_map(std::rc::Weak::upgrade);
        if let Some(edit) = fields.find(|edit| edit.target == target) {
            if !edit.waiting.borrow().is_empty() {
                glib::idle_add_local_once(move || aim::run(edit.waiting.take()));
            }
        }
    }

    pub fn composing(&self, window: &Window) -> bool {
        self.focused(window)
            .is_some_and(|edit| edit.marked.get() || edit.settling.get())
    }

    pub fn watch(window: &Window, input: Sender<Action>) -> Rc<Self> {
        let editors = Rc::new(Self::default());
        // The first Tab after a click can move focus on press and show
        // the keyboard indicator only on release.
        let weak = Rc::downgrade(&editors);
        let changed = move |window: &Window| {
            let Some(editors) = weak.upgrade() else {
                return;
            };
            let focused = editors.focused(window);
            let next = focused.as_ref().map(|edit| edit.target);
            if next.is_none() && window.gets_focus_visible() {
                scroll::reveal_keyboard_focus(window);
            }
            let to = focused_node(window);
            let from = editors.node.replace(to);
            if editors.active.get().map(|(t, _)| t) == next {
                return;
            }
            if let Some((target, n)) = editors.active.take() {
                let _ = input.send(Action::Editor(target, n, false, to));
                #[cfg(feature = "commands")]
                editors.release(target);
            }
            if let Some(field) = focused {
                let target = field.target;
                let n = editors.serial.get() + 1;
                field.focus_serial.set(n);
                editors.serial.set(n);
                editors.active.set(Some((target, n)));
                let _ = input.send(Action::Editor(target, n, true, from));
            }
        };
        window.connect_focus_widget_notify(changed.clone());
        window.connect_focus_visible_notify(changed);
        editors
    }

    pub fn owns(&self, field: crate::host::Editor) -> bool {
        self.active.get().is_some_and(|(t, n)| {
            t.node == field.node && t.generation == field.generation && n == field.serial
        })
    }
}
