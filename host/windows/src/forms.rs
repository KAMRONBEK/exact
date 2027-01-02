//! Any number of fields, of which the window edits one (LLP 1271.002).
//!
//! This is the engine thread's half. The window's half is `win32/forms.rs`.
#[cfg(feature = "field-decorations")]
pub(crate) mod decorations;
use crate::{
    field::{Answer, Copied, Event, Face, Keyboard, Offer, Offered, Paste},
    Host, Input, Sources, Targets,
};
use display::{host::Editor, EditorCommand, Rect};
use exact_windows_editor::{
    draft::{Ledger, Published, Sent},
    Field, Top,
};
use std::{borrow::Cow, collections::HashMap, sync::Arc};

/// The text a field holds when its author sets no limit.
pub const MOST: usize = 1 << 20;

// The caret, hit testing and scrolling share a uniform pitch. Leave room
// for a first-level heading even on a line that starts out empty.
pub(crate) fn line_height(height: Option<f32>, size: f32, markdown: bool) -> Option<f32> {
    if markdown {
        Some(height.unwrap_or_default().max(2.1 * size))
    } else {
        height.filter(|&h| h > 0.)
    }
}

/// The font and line box of a field's text, as the painter resolves them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub family: u16,
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
    pub spacing: f32,
    pub tabular: bool,
    pub rtl: bool,
    pub line_height: Option<f32>,
    /// The width at which a field of several lines breaks them.
    pub wrap: Option<f32>,
}

/// What the window needs to edit the focused field in the frame just shown.
#[derive(Clone, PartialEq)]
pub struct Active {
    /// The area is the text's box in client pixels.
    pub face: Face,
    pub style: Style,
    pub published: Published,
    #[cfg(feature = "field-decorations")]
    pub decorations: Option<Box<[exact_windows_editor::Decoration]>>,
    pub caret_colour: Option<u32>,
    pub high_contrast: bool,
    pub writing_suggestions: bool,
    /// Set for a field that hears `paste`: whether its action reads the HTML.
    pub pastes: Option<bool>,
    /// The app opens a popover at a range of its text, so it has to hear how far a single line is
    /// scrolled too.
    pub points: bool,
    /// The page hears a key before this field. A password field never offers one.
    pub captures: bool,
    /// The visible part of the field's border box. A press on its padding
    /// moves the caret.
    pub outer: Rect,
    /// The part of the area that scroll ports and the window leave visible.
    pub clip: Rect,
    /// What the frame draws over the field.
    pub covers: Vec<Rect>,
    /// Where the last press was, in client pixels, if it was on this field. The editor repeats
    /// that press once, for the caret.
    pub pressed: Option<(i32, i32)>,
}

#[derive(Clone, PartialEq, Default)]
pub struct Shown {
    /// The fields on the page. The window drops the state of any other.
    pub mounted: Arc<[Field]>,
    pub active: Option<Active>,
}

#[cfg(any(
    windows,
    all(test, feature = "field-decorations", feature = "field-markdown")
))]
pub(crate) struct FieldPaint {
    pub top: Top,
    #[cfg(all(feature = "field-decorations", feature = "field-markdown"))]
    pub markdown: Option<Box<MarkdownPaint>>,
    #[cfg(feature = "field-decorations")]
    pub runs: Option<Box<[exact_windows_editor::Decoration]>>,
}

#[cfg(all(
    any(test, windows),
    feature = "field-decorations",
    feature = "field-markdown"
))]
pub(crate) struct MarkdownPaint {
    version: (Field, u64, u64, bool),
    view: exact_windows_editor::Markdown,
    visible: std::ops::Range<usize>,
}

#[cfg(all(
    any(test, windows),
    feature = "field-decorations",
    feature = "field-markdown"
))]
impl FieldPaint {
    pub fn prepare_markdown(&mut self, start: usize, text: &str) {
        let Some(markdown) = &mut self.markdown else {
            return;
        };
        let visible = start..start + text.encode_utf16().count();
        if markdown.visible != visible {
            let mut runs = markdown.view.field_runs(visible.clone());
            for run in &mut runs {
                run.rgba = run.field_ink(markdown.version.3);
            }
            self.runs = Some(runs);
            markdown.visible = visible;
        }
    }
}

struct Form {
    field: Field,
    ledger: Ledger,
    top: Top,
}

impl Form {
    #[cfg(all(
        any(test, windows),
        feature = "field-decorations",
        feature = "field-markdown"
    ))]
    fn paint_markdown(
        &self,
        fields: &mut HashMap<u32, FieldPaint>,
        focused: bool,
        contrast: bool,
    ) -> bool {
        let node = self.field.node;
        if self.ledger.text().is_empty() {
            return false;
        }
        let version = (
            self.field,
            self.ledger.serial(),
            self.ledger.applied(),
            contrast,
        );
        if let Some(paint) = fields
            .get_mut(&node)
            .filter(|p| p.markdown.as_ref().is_some_and(|m| m.version == version))
        {
            paint.top = self.top;
            return true;
        }
        // After a keystroke the native editor owns the new layout. Rebuild
        // the page's index only when the field loses focus.
        if focused {
            return false;
        }
        let doc = exact_windows_editor::Document::new(self.field, 0, self.ledger.text())
            .expect("field text fits the editor")
            .with_markdown();
        fields.insert(
            node,
            FieldPaint {
                top: self.top,
                markdown: Some(Box::new(MarkdownPaint {
                    version,
                    view: doc.markdown().unwrap(),
                    visible: 0..0,
                })),
                runs: None,
            },
        );
        true
    }

    /// Text that the app or a tool wrote is shown from its start.
    fn written(&mut self, write: impl FnOnce(&mut Ledger)) {
        let serial = self.ledger.serial();
        write(&mut self.ledger);
        if self.ledger.serial() != serial {
            self.top = Top::default();
        }
    }
}

#[derive(Default)]
pub(crate) struct Forms {
    fields: HashMap<u32, Form>,
    mounted: Arc<[Field]>,
    /// The mounted elements with `autofocus`. Each asks for the focus once.
    asked: Vec<Field>,
    revision: Option<(u64, u64)>,
    focus: Option<Editor>,
    /// The field under the last press, and where that was in client pixels.
    pressed: Option<(Field, (i32, i32))>,
    /// Whether the app has heard that this editor has the focus.
    heard: bool,
    /// The element that had the focus at the last call, with its generation.
    was: Option<(u32, u32)>,
    /// Another window has the keyboard. The page keeps its focus and hears that the field lost it.
    pub away: bool,
    serial: u64,
    /// What the window waits to hear about the key that it holds.
    answer: Option<Answer>,
}

impl Forms {
    /// Note the press at `at`, with the field that is under it in the shown frame.
    pub fn press(&mut self, node: Option<u32>, at: (i32, i32)) {
        let form = node.and_then(|node| self.fields.get(&node));
        self.pressed = form.map(|form| (form.field, at));
    }

    /// Follow the applied revision: who is mounted, what the app wrote and
    /// where the focus went. Call it before each frame is painted.
    pub fn follow<C: Sources>(&mut self, host: &mut Host<C>) -> Result<(), String> {
        // Leaving a field can commit its value, which can change the page.
        for _ in 0..8 {
            self.read(host);
            host.leave_closed();
            let left = host.take_native_blur().map(|editor| editor.node);
            if left.is_some() && left == host.focus() {
                host.set_focus(None);
            }
            let known = |node| {
                let generation = host.snapshot().item(node)?.node.generation;
                Some((node, generation))
            };
            let next = host.focused_field().and_then(known);
            let now = host.focus().and_then(known);
            let same = next == self.focus.map(|f| (f.node, f.generation));
            if same && (next.is_none() || self.heard != self.away) {
                self.was = now.filter(|_| !self.away);
                break;
            }
            let old = self.focus.take();
            if let Some(old) = old.filter(|_| std::mem::take(&mut self.heard)) {
                let other = now.filter(|_| !self.away);
                host.editor_focus(old, false, other)?;
                self.was = Some((old.node, old.generation)).filter(|_| !self.away);
                // The app can have moved the focus on.
                continue;
            }
            if let Some((node, generation)) = next {
                self.serial += 1;
                let editor = Editor {
                    node,
                    generation,
                    serial: self.serial,
                };
                self.focus = Some(editor);
                if !self.away {
                    self.heard = true;
                    host.editor_focus(editor, true, self.was)?;
                }
            }
        }
        #[cfg(feature = "tray")]
        host.follow_ranges();
        Ok(())
    }

    fn read<C: Sources>(&mut self, host: &mut Host<C>) {
        let header = &host.snapshot().header;
        let (session, revision) = (header.session, header.revision);
        if self.revision.replace((session, revision)) == Some((session, revision)) {
            return;
        }
        self.autofocus(host, session);
        let mut mounted = Vec::new();
        for node in host.mounted_fields() {
            let Some(item) = host.snapshot().item(node) else {
                continue;
            };
            let field = Field {
                session,
                generation: item.node.generation.into(),
                node,
            };
            mounted.push(field);
            let several = multiline(host, node);
            let held = host.given_value(node).map(|text| fit(text, several));
            let given = held.as_deref();
            match self.fields.get_mut(&node).filter(|f| f.field == field) {
                Some(form) => form.written(|ledger| ledger.observe(given)),
                None => {
                    let ledger = Ledger::new(given);
                    let top = Top::default();
                    self.fields.insert(node, Form { field, ledger, top });
                }
            }
            // The page can publish a value that is older than the person's text.
            host.show_draft(node, self.fields[&node].ledger.text());
        }
        self.fields.retain(|_, form| mounted.contains(&form.field));
        #[cfg(feature = "tray")]
        host.forget_ranges(|node| self.fields.contains_key(&node));
        if *self.mounted != *mounted {
            self.mounted = mounted.into();
        }
    }

    /// Give a page without a focus to the first new element that asks for it and can take it.
    fn autofocus<C: Sources>(&mut self, host: &mut Host<C>, session: u64) {
        let nodes = host.companion().nodes.iter();
        let asks = nodes.filter(|(_, m)| m.preferences.as_ref().is_some_and(|p| p.autofocus));
        let asked: Vec<_> = asks
            .filter_map(|(&node, _)| {
                let generation = host.snapshot().item(node)?.node.generation.into();
                Some(Field {
                    session,
                    generation,
                    node,
                })
            })
            .collect();
        let before = std::mem::replace(&mut self.asked, asked);
        let new = |node: u32| {
            let field = self.asked.iter().find(|f| f.node == node);
            field.is_some_and(|f| !before.contains(f))
        };
        if host.focus().is_none() && self.asked.iter().any(|f| new(f.node)) {
            let order = host.snapshot().all_reading_order();
            let first = order.into_iter().find(|&n| new(n) && host.takes_focus(n));
            if first.is_some() {
                host.set_focus(first);
            }
        }
    }

    /// Apply what the window sent. Some is a key for the page itself.
    pub fn deliver<C: Sources>(
        &mut self,
        host: &mut Host<C>,
        event: Event,
    ) -> Result<Option<Input>, String> {
        let form = |field: Field| {
            let form = self.fields.get(&field.node);
            form.filter(|f| f.field == field)
        };
        match event {
            Event::Draft(sent, marked) => self.edit(host, sent, marked)?,
            Event::Paste(paste) => self.paste(host, *paste)?,
            Event::CompositionStart(field, serial) => {
                self.read(host);
                let form = self.fields.get(&field.node);
                if let Some(form) = form.filter(|f| f.field == field && f.ledger.serial() == serial)
                {
                    host.composition_start(field.node, form.ledger.text())?;
                }
            }
            // The editor covers the text, so the next frame is soon enough.
            Event::Scroll(field, serial, top, caret) => {
                let form = self.fields.get_mut(&field.node);
                if let Some(form) = form.filter(|f| f.field == field && f.ledger.serial() == serial)
                {
                    form.top = top;
                    #[cfg(feature = "tray")]
                    host.field_scrolled(field.node, top.at, top.hidden);
                    if let Some(caret) = caret.filter(|_| host.focused_field() == Some(field.node))
                    {
                        host.reveal_field_caret(field.node, caret);
                    }
                }
            }
            Event::Submit(field, _, revision) => {
                let current = form(field).is_some_and(|f| f.ledger.applied() == revision);
                if current && host.focused_field() == Some(field.node) {
                    host.submit(field.node)?;
                }
            }
            Event::Offer(offer) => self.offer(host, *offer)?,
            Event::Route(field, input) if form(field).is_some() => {
                let focused = host.focus() == Some(field.node);
                if focused && matches!(input, Input::Stroke(..) | Input::Left(..)) {
                    return Ok(Some(input));
                }
            }
            _ => (),
        }
        Ok(None)
    }

    /// Let the page hear a key before the editor. The window gets its answer from
    /// [`Forms::answer`].
    fn offer<C: Sources>(&mut self, host: &mut Host<C>, offer: Offer) -> Result<(), String> {
        self.read(host);
        let Offer {
            field,
            key,
            held,
            repeat,
            mut answer,
        } = offer;
        let here = |forms: &Self, host: &Host<C>| {
            let form = forms.fields.get(&field.node);
            form.is_some_and(|f| f.field == field) && host.focused_field() == Some(field.node)
        };
        // The focus can leave before the key arrives, or by the key's own action. The key is for
        // no other field then.
        answer.offered = Offered::Taken;
        if here(self, host) {
            let offered = host.offer_key(key.text(&mut [0; 4]), held, repeat)?;
            self.read(host);
            if here(self, host) {
                answer.offered = offered;
            }
        }
        self.answer = Some(answer);
        Ok(())
    }

    /// Answer the window. Call it once the window has the frame that the key's action made, so
    /// the editor takes the key into the text that the action left.
    pub fn answer(&mut self) {
        self.answer = None;
    }

    /// Write a field for the person, as a screen reader or a tool does.
    #[cfg(feature = "semantics")]
    pub fn write<C: Sources>(
        &mut self,
        host: &mut Host<C>,
        node: u32,
        text: String,
    ) -> Result<(), String> {
        self.read(host);
        let limit = limit(host, node);
        let Some(form) = self.fields.get_mut(&node) else {
            return Ok(());
        };
        let several = multiline(host, node);
        let text = match several {
            true => fit(&text, several).into_owned(),
            false => text,
        };
        if !fits(&text, several) || text.encode_utf16().count() > limit {
            return Ok(());
        }
        if !host.accepts_text(node) {
            return Ok(());
        }
        form.written(|ledger| ledger.replace(&text));
        host.enter(node, text)?;
        self.read(host);
        Ok(())
    }

    #[cfg(feature = "semantics")]
    pub fn text(&self, node: u32) -> Option<&str> {
        self.fields.get(&node).map(|form| form.ledger.text())
    }

    /// The action hears of the paste before the field's `input`, as in a browser. The window
    /// has the text in its editor already and takes it back if the action keeps it out.
    fn paste<C: Sources>(&mut self, host: &mut Host<C>, paste: Paste) -> Result<(), String> {
        let Paste {
            field,
            copied,
            sent,
        } = paste;
        self.read(host);
        let mounted = |form: &&mut Form| form.field == field;
        if self.fields.get_mut(&field.node).filter(mounted).is_none() {
            return Ok(());
        }
        let prevented = host.paste(field.node, &copied.text, copied.html.as_deref())?;
        self.read(host);
        let Some(sent) = sent else {
            return Ok(());
        };
        if !prevented {
            return self.edit(host, sent, false);
        }
        if let Some(form) = self.fields.get_mut(&field.node).filter(mounted) {
            form.ledger.refuse(&sent);
        }
        Ok(())
    }

    fn edit<C: Sources>(
        &mut self,
        host: &mut Host<C>,
        sent: Sent,
        marked: bool,
    ) -> Result<(), String> {
        let node = sent.field.node;
        // An answer that arrived first can have written the field.
        self.read(host);
        let form = self.fields.get_mut(&node);
        let Some(form) = form.filter(|f| f.field == sent.field) else {
            return Ok(());
        };
        // The page can lock the field while the edit is on its way.
        if !host.accepts_text(node) {
            form.ledger.reject(&sent);
            return Ok(());
        }
        if !form.ledger.fresh(&sent) {
            return Ok(());
        }
        // The editor keeps the author's limit, which can change before this arrives.
        let several = multiline(host, node);
        if !fits(&sent.text, several) || sent.text.encode_utf16().count() > MOST {
            return Err("invalid text field edit".into());
        }
        #[cfg(feature = "tray")]
        host.field_edited(node, &sent.text, sent.caret);
        form.ledger.take(&sent);
        if marked {
            host.enter_marked(node, sent.text)?;
        } else {
            host.enter(node, sent.text)?;
        }
        if !several {
            host.reveal_field(node);
        }
        self.read(host);
        Ok(())
    }

    /// Only scrolled or decorated fields need anything beyond their label.
    #[cfg(windows)]
    pub fn paint_fields<C: Sources>(&self, _host: &Host<C>, fields: &mut HashMap<u32, FieldPaint>) {
        fields.retain(|node, _| self.fields.contains_key(node));
        for (&node, form) in &self.fields {
            #[cfg(all(feature = "field-decorations", feature = "field-markdown"))]
            if _host
                .companion()
                .node(node)
                .is_some_and(|m| m.markup_markdown)
                && form.paint_markdown(
                    fields,
                    self.focus.is_some_and(|f| f.node == node),
                    _host.palette_at(node).contrast().is_some(),
                )
            {
                continue;
            }
            let paint = FieldPaint {
                top: form.top,
                #[cfg(all(feature = "field-decorations", feature = "field-markdown"))]
                markdown: None,
                #[cfg(feature = "field-decorations")]
                runs: decorations::field(_host, node, form.ledger.text()),
            };
            #[cfg(feature = "field-decorations")]
            if paint.runs.is_some() {
                fields.insert(node, paint);
                continue;
            }
            if form.top != Top::default() {
                fields.insert(node, paint);
            } else {
                fields.remove(&node);
            }
        }
    }

    /// Describe the editor for the frame that `host` has just presented.
    pub fn publish<C: Sources>(&self, host: &Host<C>, shown: (u32, u32)) -> Shown {
        Shown {
            mounted: self.mounted.clone(),
            active: self
                .focus
                .and_then(|editor| self.active(host, editor.node, shown)),
        }
    }

    fn active<C: Sources>(&self, host: &Host<C>, node: u32, shown: (u32, u32)) -> Option<Active> {
        let form = self.fields.get(&node)?;
        let (area, clip) = host.field_box(node)?;
        let grid = display::frame::Grid::new(host.size(), shown);
        let controls = &host.presented()?.controls;
        let outer = controls.iter().find(|c| c.node == node)?;
        let wrap = multiline(host, node).then_some(area.w.max(1) as f32);
        let area = grid.rect(area);
        // At either end of a wrapped line the caret needs the full content width.
        let edge = (3. * grid.scale().1).ceil() as i32;
        let side = if wrap.is_some() { 0 } else { edge };
        let mark = grid.rect(outer.rect).inset([edge, side, edge, side]);
        let clip = grid.rect(clip).intersect(area).intersect(mark);
        let meta = host.companion().nodes.get(&node)?;
        let published = form.ledger.publish();
        let mode = meta.preferences.as_ref();
        let keyboard = mode.and_then(|p| Keyboard::parse(p.input_mode.as_deref()?).ok());
        let text: Arc<str> = published.text.as_str().into();
        let mut face = Face::project(host.snapshot(), meta, node, area, text, keyboard);
        let palette = host.palette_at(node);
        if let Some(hint) = &mut face.placeholder {
            hint.colour = palette.hint(mode.and_then(|p| p.placeholder_colour));
        }
        face.max_length = Some(limit(host, node) as u32);
        let covers = host.presented()?.covers.as_ref();
        // The editor is opaque. It takes the colour that the frame has under it.
        let paper = covers.and_then(|c| c.paper).map(|argb| argb << 8 | 255);
        face.colors = Some((paper.unwrap_or(palette.canvas()), host.text_ink(node)));
        let facts = meta.paragraph.unwrap_or_default();
        let size = if facts.size > 0. { facts.size } else { 16. };
        Some(Active {
            caret_colour: palette.caret_colour(),
            high_contrast: palette.contrast().is_some(),
            writing_suggestions: !face.secure
                && mode.and_then(|p| p.writing_suggestions).unwrap_or(true),
            captures: !face.secure && host.captures_keys(node),
            face,
            style: Style {
                family: facts.family,
                size,
                weight: if facts.weight > 0 { facts.weight } else { 400 },
                italic: meta.font_slant != 0,
                spacing: facts.spacing,
                tabular: facts.numeric != 0,
                rtl: wrap.is_some() && facts.rtl.unwrap_or(false),
                line_height: line_height(facts.line_height, size, meta.markup_markdown),
                wrap,
            },
            #[cfg(feature = "field-decorations")]
            decorations: decorations::field(host, node, &published.text),
            pastes: host.pastes(node),
            points: points_at_text(host),
            published,
            outer: grid.rect(outer.rect.intersect(outer.clip)),
            clip,
            covers: covers.map_or_else(Vec::new, |c| {
                c.above.iter().map(|&r| grid.rect(r)).collect()
            }),
            pressed: (self.pressed.filter(|(field, _)| *field == form.field)).map(|(_, at)| at),
        })
    }
}

pub(crate) fn commands<C: Sources>(host: &mut Host<C>) -> Vec<EditorCommand> {
    let mut commands = host.take_field_commands();
    let several = host.focused_field().is_some_and(|n| multiline(host, n));
    for command in &mut commands {
        if let EditorCommand::Replace(edit) = command {
            edit.text = fit(&edit.text, several).into_owned();
        }
    }
    commands
}

/// Each frame uses offsets in its published text. An earlier frame's pending
/// edit will change that text before the next frame's commands can run.
#[cfg(any(windows, test))]
pub(crate) fn append(kept: &mut Vec<EditorCommand>, mut next: Vec<EditorCommand>, same_text: bool) {
    if !same_text {
        forget_places(kept);
    }
    if kept.is_empty() {
        *kept = next;
    } else if !next.is_empty() {
        if kept
            .iter()
            .any(|c| matches!(c, EditorCommand::Replace(_) | EditorCommand::Format(_)))
        {
            forget_places(&mut next);
        }
        kept.append(&mut next);
    }
}

#[cfg(any(windows, test))]
fn forget_places(commands: &mut Vec<EditorCommand>) {
    commands.retain(|c| match c {
        EditorCommand::Replace(edit) => edit.range.is_none(),
        EditorCommand::Format(_) => true,
        _ => false,
    });
}

/// Commands wait for the field's draft and its keyboard focus. Take the queue
/// before calling the control, which can receive another frame while it edits.
#[cfg(any(windows, test))]
#[derive(Default)]
pub(crate) struct Commands {
    /// The latest app write still has to reach the editor.
    pub held: std::cell::Cell<bool>,
    pending: std::cell::RefCell<Vec<EditorCommand>>,
}

#[cfg(any(windows, test))]
impl Commands {
    pub fn renew(&self, next: Vec<EditorCommand>, same_text: bool) -> Vec<EditorCommand> {
        let mut kept = self.pending.take();
        append(&mut kept, next, same_text);
        kept
    }

    pub fn install(&self, mut next: Vec<EditorCommand>, composing: bool) {
        if composing {
            forget_places(&mut next);
        }
        append(&mut self.pending.borrow_mut(), next, true);
    }

    pub fn forget_places(&self) {
        forget_places(&mut self.pending.borrow_mut());
    }

    pub fn can_settle(&self, composing: bool) -> bool {
        if composing {
            self.forget_places();
            return false;
        }
        self.held.get()
    }

    pub fn ready(&self) -> bool {
        !self.held.get() && !self.pending.borrow().is_empty()
    }

    pub fn obey<E>(
        &self,
        follow: &std::cell::Cell<bool>,
        mut select: impl FnMut([u32; 2], bool) -> Result<(), E>,
        mut replace: impl FnMut(&display::TextReplacement) -> Result<bool, E>,
        mut format: impl FnMut(&[String; 2]) -> Result<bool, E>,
    ) -> Result<(), E> {
        for command in self.pending.take() {
            match command {
                EditorCommand::Range {
                    offsets, backward, ..
                } => select(offsets, backward)?,
                EditorCommand::Format(words) => {
                    if !format(&words)? {
                        continue;
                    }
                }
                EditorCommand::Replace(edit) => {
                    if !replace(&edit)? {
                        continue;
                    }
                }
                _ => continue,
            }
            follow.set(true);
        }
        Ok(())
    }
}

fn points_at_text<C: Sources>(_host: &Host<C>) -> bool {
    #[cfg(feature = "tray")]
    return _host.points_at_text();
    #[cfg(not(feature = "tray"))]
    false
}

fn multiline<C: Sources>(host: &Host<C>, node: u32) -> bool {
    let item = host.snapshot().item(node);
    item.is_some_and(|i| i.node.flags & exact_scene::flag::FIELDMULTILINE != 0)
}

fn fits(text: &str, multiline: bool) -> bool {
    !text.contains(|c| matches!(c, '\0' | '\r') || c == '\n' && !multiline)
}

/// An input drops line breaks and a textarea makes each a line feed, as HTML does.
fn fit(text: &str, multiline: bool) -> Cow<'_, str> {
    if fits(text, multiline) {
        return text.into();
    }
    match multiline {
        true => text
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\0', ""),
        false => text.replace(['\0', '\r', '\n'], ""),
    }
    .into()
}

fn limit<C: Sources>(host: &Host<C>, node: u32) -> usize {
    let meta = host.companion().nodes.get(&node);
    let prefs = meta.and_then(|m| m.preferences.as_ref());
    prefs
        .and_then(|p| p.max_length)
        .map_or(MOST, |n| (n as usize).min(MOST))
}

impl Targets {
    /// The whole text of a field after one change.
    pub fn draft(&self, sent: Sent) -> crate::Message {
        self.field_input(sent, false)
    }

    pub fn composition_start(&self, field: Field, serial: u64) -> crate::Message {
        let mut message = self.capture(Input::Tick);
        message.field = Some(Event::CompositionStart(field, serial));
        message
    }

    /// A paste into a field that hears of it, with the edit that it made.
    pub fn paste(&self, field: Field, copied: Copied, sent: Option<Sent>) -> crate::Message {
        let mut message = self.capture(Input::Tick);
        message.field = Some(Event::Paste(Box::new(Paste {
            field,
            copied,
            sent,
        })));
        message
    }

    pub fn field_input(&self, sent: Sent, marked: bool) -> crate::Message {
        let mut message = self.capture(Input::Tick);
        message.field = Some(Event::Draft(sent, marked));
        message
    }

    pub fn field_scroll(
        &self,
        field: Field,
        serial: u64,
        top: Top,
        caret: Option<[f32; 3]>,
    ) -> crate::Message {
        let mut message = self.capture(Input::Tick);
        message.field = Some(Event::Scroll(field, serial, top, caret));
        message
    }

    /// A key that the editor and its text service left to the page.
    pub fn field_key(
        &self,
        field: Field,
        key: &'static str,
        held: crate::Held,
        repeat: bool,
    ) -> crate::Message {
        self.route(field, Input::Stroke(key, held, repeat))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use display::{ReplacementSelection, TextReplacement};

    fn replace(text: &str, range: Option<[u32; 2]>) -> EditorCommand {
        EditorCommand::Replace(Box::new(TextReplacement {
            text: text.into(),
            range,
            selection: ReplacementSelection::Preserve,
        }))
    }

    #[test]
    fn a_delayed_edit_invalidates_later_offsets_but_keeps_insertions() {
        let insert = || replace("X", None);
        let offset = || replace("Y", Some([0, 1]));
        for next in [offset(), EditorCommand::NO_RANGE] {
            let mut kept = vec![insert()];
            append(&mut kept, vec![next, replace("Z", None)], false);
            assert_eq!(kept, [insert(), replace("Z", None)]);
        }
        let mut kept = vec![offset()];
        append(&mut kept, vec![EditorCommand::NO_RANGE], false);
        assert_eq!(kept, [EditorCommand::NO_RANGE]);
    }

    #[test]
    fn edits_at_the_live_selection_survive_composition() {
        let bold = || EditorCommand::Format(Box::new(["bold".into(), String::new()]));
        for already_composing in [false, true] {
            let commands = Commands::default();
            commands.held.set(true);
            commands.install(
                vec![replace("old", Some([0, 1])), replace("live", None), bold()],
                already_composing,
            );
            if !already_composing {
                assert!(!commands.can_settle(true));
            }
            assert!(!commands.ready());
            assert!(commands.can_settle(false));
            commands.held.take();
            assert!(commands.ready());
            assert_eq!(commands.pending.take(), [replace("live", None), bold()]);
        }
    }

    #[test]
    fn only_an_accepted_replacement_follows_the_caret() {
        use exact_windows_editor::{AfterReplacement, Document};
        let field = Field {
            session: 1,
            generation: 1,
            node: 1,
        };
        let doc = Document::new(field, 1, "a🦊b").unwrap();
        let commands = Commands::default();
        let follow = std::cell::Cell::new(false);
        for (start, accepted) in [(2, false), (1, true)] {
            commands.install(vec![replace("x", Some([start, 3]))], false);
            commands
                .obey(
                    &follow,
                    |_, _| panic!(),
                    |edit| {
                        let result =
                            doc.replacement(edit.range, &edit.text, AfterReplacement::Preserve);
                        Ok::<_, ()>(result.is_ok())
                    },
                    |_| panic!(),
                )
                .unwrap();
            assert_eq!(follow.get(), accepted);
        }
    }

    #[test]
    fn a_renewed_control_takes_pending_edits_before_the_new_frame() {
        let old = Commands::default();
        old.install(vec![replace("X", None)], false);
        let next = vec![replace("Y", Some([0, 1])), replace("Z", None)];
        let renewed = Commands::default();
        renewed.install(old.renew(next, true), false);
        assert!(!old.ready());
        assert_eq!(
            renewed.pending.take(),
            [replace("X", None), replace("Z", None)]
        );
    }
}

#[test]
fn markdown_reserves_heading_space_even_with_tight_leading() {
    assert_eq!(line_height(Some(16.), 16., true), Some(33.6));
    assert_eq!(line_height(Some(40.), 16., true), Some(40.));
    assert_eq!(line_height(Some(16.), 16., false), Some(16.));
}

#[cfg(all(test, feature = "field-decorations", feature = "field-markdown"))]
mod markdown {
    use super::*;

    fn form(text: &str) -> Form {
        Form {
            field: Field {
                node: 1,
                session: 2,
                generation: 3,
            },
            ledger: Ledger::new(Some(text)),
            top: Top::default(),
        }
    }

    #[test]
    fn focus_keeps_the_markdown_window_until_an_edit() {
        let mut form = form("**a**");
        let mut fields = HashMap::new();
        assert!(form.paint_markdown(&mut fields, false, false));
        fields.get_mut(&1).unwrap().prepare_markdown(0, "**a**");
        for focused in [true, false] {
            assert!(form.paint_markdown(&mut fields, focused, false));
            assert!(!fields[&1].runs.as_ref().unwrap().is_empty());
        }
        form.ledger.replace("**b**");
        assert!(!form.paint_markdown(&mut fields, true, false));
        assert!(form.paint_markdown(&mut fields, false, false));
        assert!(fields[&1].runs.is_none());
    }

    #[test]
    fn a_placeholder_needs_no_markdown_paint() {
        assert!(!form("").paint_markdown(&mut HashMap::new(), false, false));
    }
}
