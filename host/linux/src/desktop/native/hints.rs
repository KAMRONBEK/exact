//! The hint of a field: its colour and size in an entry, and its drawing in a text area, below the
//! native caret and outside the document.
use super::*;

glib::wrapper! {
    struct Area(ObjectSubclass<AreaData>)
        @extends TextView, Widget,
        @implements gtk4::Accessible, gtk4::AccessibleText, gtk4::Buildable,
            gtk4::ConstraintTarget, gtk4::Scrollable;
}

#[derive(Default)]
struct AreaData {
    hint: RefCell<Option<Hint>>,
}

struct Hint {
    text: String,
    ink: Option<u32>,
    size: Option<u8>,
    edit: std::rc::Weak<FieldEdit>,
    layout: Option<(u32, pango::Layout)>,
}

#[glib::object_subclass]
impl ObjectSubclass for AreaData {
    const NAME: &'static str = "ExactDesktopTextArea";
    type Type = Area;
    type ParentType = TextView;
}

impl ObjectImpl for AreaData {}
impl WidgetImpl for AreaData {}
impl TextViewImpl for AreaData {
    fn snapshot_layer(&self, layer: gtk4::TextViewLayer, snapshot: gtk4::Snapshot) {
        if layer != gtk4::TextViewLayer::BelowText {
            return;
        }
        let mut hint = self.hint.borrow_mut();
        let Some(hint) = hint.as_mut() else { return };
        let Some(edit) = hint.edit.upgrade() else {
            return;
        };
        let view = self.obj();
        if edit.marked.get() || edit.settling.get() || view.buffer().char_count() != 0 {
            return;
        }
        let rect = view.visible_rect();
        // GtkTextView reserves one logical pixel for the caret at the line end.
        let width = rect.width() - view.left_margin() - view.right_margin() - 1;
        let height = rect.height() - view.top_margin() - view.bottom_margin();
        if width <= 0 || height <= 0 {
            return;
        }
        let context = view.pango_context();
        let serial = context.serial();
        // The caret can blink without a change to the hint or its font.
        let (version, layout) = hint.layout.get_or_insert_with(|| {
            let layout = view.create_pango_layout(Some(&hint.text));
            layout.set_wrap(pango::WrapMode::WordChar);
            layout.set_ellipsize(pango::EllipsizeMode::End);
            if let Some(size) = hint.size {
                let attrs = pango::AttrList::new();
                attrs.insert(pixels(size));
                layout.set_attributes(Some(&attrs));
            }
            (serial, layout)
        });
        if *version != serial {
            layout.context_changed();
            *version = serial;
        }
        layout.set_width(width.saturating_mul(pango::SCALE));
        layout.set_height(height.saturating_mul(pango::SCALE));
        let colour = if let Some(ink) = hint.ink {
            raster::rgba(ink)
        } else {
            let mut colour = view.color();
            colour.set_alpha(colour.alpha() * 0.65);
            colour
        };
        // GTK has already translated the layer to buffer coordinates.
        let origin = view.iter_location(&view.buffer().start_iter());
        snapshot.translate(&graphene::Point::new(
            view.left_margin() as f32,
            origin.y() as f32,
        ));
        snapshot.append_layout(layout, &colour);
    }
}

pub(super) fn new() -> TextView {
    let view = glib::Object::new::<Area>();
    view.set_wrap_mode(gtk4::WrapMode::WordChar);
    view.set_accepts_tab(false);
    view.upcast()
}

pub(super) fn apply(view: &TextView, c: &Control, edit: &Rc<FieldEdit>) {
    let [top, right, bottom, left] = c.inner.as_ref().map_or([6, 8, 0, 8], |inner| {
        inner.text.map(|edge| edge.round() as i32)
    });
    view.set_top_margin(top);
    view.set_right_margin(right);
    view.set_bottom_margin(bottom);
    view.set_left_margin(left);
    let area = view.downcast_ref::<Area>().unwrap();
    let hint = &area.imp().hint;
    let Some(text) = c.meta.placeholder.as_deref().filter(|s| !s.is_empty()) else {
        if hint.take().is_some() {
            view.reset_property(gtk4::AccessibleProperty::Placeholder);
            view.queue_draw();
        }
        return;
    };
    let (ink, size) = look(c);
    let same = |old: &&mut Hint| old.text == text && old.size == size;
    if let Some(old) = hint.borrow_mut().as_mut().filter(same) {
        if old.ink != ink {
            old.ink = ink;
            view.queue_draw();
        }
        return;
    }
    hint.replace(Some(Hint {
        text: text.into(),
        ink,
        size,
        edit: Rc::downgrade(edit),
        layout: None,
    }));
    view.update_property(&[Property::Placeholder(text)]);
    view.queue_draw();
}

/// The colour and the font size that the author gives the hint.
fn look(c: &Control) -> (Option<u32>, Option<u8>) {
    let prefs = c.meta.preferences.as_ref();
    let pair = prefs.and_then(|p| p.placeholder_colour);
    (
        pair.map(|pair| c.palette.pick(pair)),
        text::hint_size(&c.meta),
    )
}

/// A size in pixels, which the system's text size does not change.
fn pixels(size: u8) -> pango::AttrSize {
    pango::AttrSize::new_size_absolute(i32::from(size) * pango::SCALE)
}

/// The hints that an entry chooses from. It measures them itself, because the theme gives it a border
/// and, without an authored size, a font that the engine does not know.
struct Choices {
    hints: String,
    size: Option<u8>,
    width: i32,
}

impl Choices {
    fn of(c: &Control) -> Option<Self> {
        Some(Self {
            hints: c.meta.preferences.as_ref()?.hints.clone()?,
            size: text::hint_size(&c.meta),
            width: c.rect.w,
        })
    }

    /// The first hint that fits, or the last one with words.
    fn show(&self, field: &Entry) {
        #[allow(deprecated)]
        let style = field.style_context();
        #[allow(deprecated)]
        let edges = [style.padding(), style.border()];
        let sides: i32 = edges.iter().map(|e| i32::from(e.left() + e.right())).sum();
        let layout = field.create_pango_layout(None);
        // The field's language, which GTK also gives the hint.
        let attrs = field.attributes().and_then(|attrs| attrs.copy());
        let attrs = attrs.unwrap_or_default();
        if let Some(size) = self.size {
            attrs.insert(pixels(size));
        }
        layout.set_attributes(Some(&attrs));
        let fits = |hint: &&str| {
            layout.set_text(hint);
            layout.pixel_size().0 <= self.width - sides
        };
        let hints = || self.hints.split('\n').filter(|hint| !hint.is_empty());
        let hint = hints().find(fits).or_else(|| hints().next_back());
        field.set_placeholder_text(hint);
    }
}

/// The hint of an entry, which GTK shows in a label over the empty text.
pub(super) struct Line {
    field: glib::WeakRef<Entry>,
    choices: RefCell<Option<Choices>>,
    label: Label,
    text: gtk4::Text,
    css: RefCell<css::Background>,
    room: RefCell<css::Background>,
    look: Cell<(Option<u32>, Option<u8>)>,
    settings: RefCell<Vec<glib::SignalHandlerId>>,
}

impl Drop for Line {
    fn drop(&mut self) {
        for handler in self.settings.take() {
            self.label.settings().disconnect(handler);
        }
        self.room.borrow_mut().apply(&self.text, String::new());
    }
}

pub(super) fn line(kept: &mut Option<Rc<Line>>, field: &Entry, c: &Control) {
    let choices = Choices::of(c);
    match &choices {
        Some(choices) => choices.show(field),
        None => field.set_placeholder_text(c.meta.placeholder.as_deref()),
    }
    let text = field.delegate().and_downcast::<gtk4::Text>().unwrap();
    // GTK makes another label when a hint comes back.
    let label = text.first_child().and_downcast::<Label>();
    let Some(label) = label.filter(|w| w.css_name() == "placeholder") else {
        *kept = None;
        return;
    };
    let look = look(c);
    if kept.as_ref().is_none_or(|line| line.label != label) {
        *kept = None;
        if look == (None, None) && choices.is_none() {
            return;
        }
        *kept = Some(Rc::new(Line {
            field: field.downgrade(),
            choices: Default::default(),
            label,
            text,
            css: Default::default(),
            room: Default::default(),
            look: Default::default(),
            settings: Default::default(),
        }));
    }
    let line = kept.as_ref().unwrap();
    line.look.set(look);
    let themed = look.1.is_some() || choices.is_some();
    line.choices.replace(choices);
    if themed && line.settings.borrow().is_empty() {
        line.follow();
    }
    // Large letters reach into the padding above and below the text and end at the border, as in a
    // browser. GTK cuts them at the padding of the inner text.
    let room = look.1.map_or_else(String::new, |_| {
        let [top, bottom] = room(field, c);
        format!("padding: {top}px 0 {bottom}px; margin: -{top}px 0 -{bottom}px;")
    });
    line.room.borrow_mut().apply(&line.text, room);
    line.style();
}

/// The padding of an entry above and below its text, inside the border.
fn room(field: &Entry, c: &Control) -> [i32; 2] {
    let Some(inner) = &c.inner else {
        #[allow(deprecated)]
        let theme = field.style_context().padding();
        return [theme.top().into(), theme.bottom().into()];
    };
    let border = inner.clip.unwrap_or_default();
    [0, 2].map(|side| (inner.text[side].round() as i32 - border[side]).max(0))
}

impl Line {
    /// Keep a sized hint in its place, and a chosen one in its room, as the field's font changes.
    fn follow(self: &Rc<Self>) {
        // The theme's font, which a field without a size has, follows the system's text size.
        let settings = self.label.settings();
        for name in ["gtk-xft-dpi", "gtk-font-name"] {
            let line = Rc::downgrade(self);
            let handler = settings.connect_notify_local(Some(name), move |_, _| {
                if let Some(line) = line.upgrade() {
                    if let (Some(choices), Some(field)) =
                        (line.choices.borrow().as_ref(), line.field.upgrade())
                    {
                        choices.show(&field);
                    }
                    line.style();
                }
            });
            self.settings.borrow_mut().push(handler);
        }
    }

    fn style(&self) {
        use std::fmt::Write;
        let (ink, size) = self.look.get();
        let mut css = String::new();
        if let Some(ink) = ink {
            write!(css, "color: #{ink:08x};").unwrap();
        }
        if let Some(size) = size {
            // The label centres its line. These margins give it the room of a line of the text on
            // the same baseline, so the hint changes neither the baseline nor the field's height.
            let context = self.text.create_pango_context();
            let metrics = context.metrics(None, None);
            let px = |units: i32| (f64::from(units) / f64::from(pango::SCALE)).round() as i32;
            let (ascent, descent) = (px(metrics.ascent()), px(metrics.descent()));
            let layout = pango::Layout::new(&context);
            layout.set_text(&self.label.text());
            let attrs = self.label.attributes().and_then(|attrs| attrs.copy());
            let attrs = attrs.unwrap_or_default();
            attrs.insert(pixels(size));
            layout.set_attributes(Some(&attrs));
            let (top, height) = (px(layout.baseline()), layout.pixel_size().1);
            write!(
                css,
                "font-size: {size}px; margin-top: {}px; margin-bottom: {}px;",
                ascent - top,
                descent - (height - top)
            )
            .unwrap();
        }
        self.css.borrow_mut().apply(&self.label, css);
    }
}
