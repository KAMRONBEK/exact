//! The elements and symbols in the lines of a paragraph, which both presenters draw and follow.
use super::*;
use crate::{
    shaped::{px, Moved, Stroke},
    Rect,
};
use exact_scene::Paint;

/// An element with a box of its own, one that hears the pointer or one that takes a press.
#[derive(Clone, PartialEq)]
pub(super) struct Span {
    pub target: Target,
    pub start: i32,
    pub end: i32,
    pub hears: bool,
    /// It ignores the pointer.
    pub passes: bool,
    /// Its `hover` action takes a `PointerEvent`.
    pub crosses: bool,
    pub paint: Paint,
    pub word: Option<Box<native::Word>>,
}

#[derive(Clone, Default, PartialEq)]
pub(super) struct Parts {
    pub spans: Vec<Span>,
    pub spaces: Vec<Piece>,
    /// By the index of a run. A label draws their colours.
    pub line_looks: Vec<(usize, crate::paint::LineLook)>,
    /// The bytes and the address of each link of a Markdown text. A label has links of its own.
    pub links: Vec<(std::ops::Range<usize>, String)>,
    /// A box with a press is around the text, and takes each press beside its links and words.
    pub in_press: bool,
}

impl Parts {
    /// Whether the text needs no more than a label.
    pub fn is_empty(&self) -> bool {
        // The uniform renderer draws every line of a paragraph.
        let moves = cfg!(not(feature = "uniform")) && self.moves_lines();
        self.spans.is_empty() && self.spaces.is_empty() && !moves
    }

    /// Leave each press on the text to the button around it.
    pub fn drop_words(&mut self) {
        // An element that ignores the pointer hears it over the elements inside that take it.
        let through = self.spans.iter().any(|span| span.hears && span.passes);
        self.spans.retain_mut(|span| {
            let word = span.word.take();
            word.is_none() || span.hears || through || shows(&span.paint)
        });
    }

    fn moves_lines(&self) -> bool {
        self.line_looks
            .iter()
            .any(|(_, look)| !look.underlines.is_empty())
    }
}

/// Whether a label of this control cannot draw all of its underlines.
pub(super) fn moves_lines(c: &Control) -> bool {
    c.inner
        .as_ref()
        .is_some_and(|inner| inner.parts.moves_lines())
}

/// Whether a text needs more than a label: for its underlines, for its elements, or to report what is selected.
pub(super) fn needs_paragraph(c: &Control) -> bool {
    #[cfg(feature = "commands")]
    if c.meta.hears_selection {
        return true;
    }
    c.presses_itself() || parts(c).is_some()
}

pub(super) fn parts(c: &Control) -> Option<&Parts> {
    Some(&c.inner.as_ref()?.parts).filter(|p| !p.is_empty())
}

/// The word of a text that is this node.
pub(super) fn word(c: &Control, node: u32) -> Option<(Target, &native::Word)> {
    let span = parts(c)?.spans.iter().find(|s| s.target.node == node)?;
    Some((span.target, span.word.as_deref()?))
}

#[derive(Clone, PartialEq)]
pub(super) struct Piece {
    pub space: crate::shaped::Space,
    pub node: u32,
    pub width: f32,
    pub graphic: Option<vector::Graphic>,
}

pub(super) fn shows(p: &Paint) -> bool {
    let edges = [
        (p.top, p.top_light),
        (p.right, p.right_light),
        (p.bottom, p.bottom_light),
        (p.left, p.left_light),
    ];
    p.background_light & 255 != 0 || edges.iter().any(|&(w, ink)| w > 0. && ink & 255 != 0)
}

/// A line, the left end of its text and its baseline.
pub(super) type Line = (pango::LayoutLine, f64, f64);

/// The box of an element in one line. A cut where the element goes on is open.
pub(super) struct Fragment<'a> {
    pub span: &'a Span,
    pub rect: Rect,
    open: [bool; 2],
}

impl Fragment<'_> {
    /// The border and corners of the element without those at an open side.
    pub fn paint(&self) -> Paint {
        let mut p = self.span.paint;
        if self.open[0] {
            p.left = 0.;
            (p.top_left_x, p.top_left_y) = (0., 0.);
            (p.bottom_left_x, p.bottom_left_y) = (0., 0.);
        }
        if self.open[1] {
            p.right = 0.;
            (p.top_right_x, p.top_right_y) = (0., 0.);
            (p.bottom_right_x, p.bottom_right_y) = (0., 0.);
        }
        p
    }
}

/// The ascent and descent of the tallest font among these bytes of a line. A spacer has the font
/// that Pango found for its character, so it counts only beside no text.
fn height(runs: &[pango::GlyphItem], a: i32, b: i32) -> (i32, i32) {
    let tallest = |spacers: bool| {
        runs.iter()
            .map(|run| run.item())
            .filter(|i| i.offset() < b && i.offset() + i.length() > a)
            .filter(|i| {
                let attrs = i.analysis().extra_attrs();
                spacers == attrs.iter().any(|a| a.type_() == pango::AttrType::Shape)
            })
            .map(|i| i.analysis().font().metrics(None))
            .map(|m| (m.ascent(), m.descent()))
            .reduce(|a, b| (a.0.max(b.0), a.1.max(b.1)))
    };
    tallest(false).or_else(|| tallest(true)).unwrap_or_default()
}

/// The boxes of the elements, each before those of the elements inside it. A box lies around the
/// ascent and descent of its font and its border, on whole pixels, as CSS sizes an inline box.
pub(super) fn fragments<'a>(text: &str, lines: &[Line], spans: &'a [Span]) -> Vec<Fragment<'a>> {
    const ELLIPSIS: u8 = 2;
    let mut out = Vec::new();
    for span in spans {
        let before = out.len();
        for (line, x, y) in lines {
            let runs = line.runs();
            let start = line.start_index();
            let hidden = runs.iter().map(|run| run.item());
            let hidden = hidden.filter(|i| i.analysis().flags() & ELLIPSIS != 0);
            let end = hidden.map(|i| i.offset()).min();
            let end = end.unwrap_or(start + line.length());
            let (a, b) = (span.start.max(start), span.end.min(end));
            let Some((last, _)) = text.get(a as usize..b as usize).and_then(|t| {
                let (i, ch) = t.char_indices().next_back()?;
                Some((a + i as i32, ch))
            }) else {
                continue;
            };
            // Pango reports these ranges from the left end of the layout.
            let left = line.x_ranges(start, start + line.length());
            let left = left.first().copied().unwrap_or(0);
            let mut places: Vec<[i32; 2]> = Vec::new();
            for pair in line.x_ranges(a, b).chunks_exact(2) {
                let [from, to] = [pair[0] - left, pair[1] - left];
                match places.last_mut().filter(|p| p[1] == from) {
                    Some(p) => p[1] = to,
                    None if from < to => places.push([from, to]),
                    None => {}
                }
            }
            let ends = [
                (out.len() == before).then(|| line.index_to_x(a, false)),
                (b == span.end).then(|| line.index_to_x(last, true)),
            ];
            let (above, below) = height(&runs, a, b);
            let top = (y - px(above)).round() as i32 - span.paint.top.round() as i32;
            let bottom = (y + px(below)).round() as i32 + span.paint.bottom.round() as i32;
            for [from, to] in places {
                let [l, r] = [from, to].map(|v| (x + px(v)).round() as i32);
                out.push(Fragment {
                    span,
                    rect: Rect::new(l, top, r - l, bottom - top),
                    open: [from, to].map(|v| !ends.contains(&Some(v))),
                });
            }
        }
    }
    out
}

type Hits = Vec<(Target, Rect)>;

/// Tell the elements that the pointer left or came over. `mouse` answers for one of them, and is
/// told whether the pointer came over it.
pub(super) fn crossing(
    tx: &Sender<Action>,
    previous: &mut Hits,
    next: Hits,
    mouse: impl Fn(Target, Rect, bool) -> Option<Box<exact_engine_api::Crossing>>,
) {
    // The pointer leaves an element before the one around it, and enters it after.
    for (t, r) in previous
        .iter()
        .rev()
        .filter(|(t, _)| !next.iter().any(|(n, _)| n == t))
    {
        let _ = tx.send(Action::Hover(*t, None, mouse(*t, *r, false)));
    }
    for (t, r) in next.iter().filter(|t| !previous.contains(t)) {
        let bounds = [r.x, r.y, r.w, r.h].map(|v| v as f32);
        let _ = tx.send(Action::Hover(*t, Some(bounds), mouse(*t, *r, true)));
    }
    *previous = next;
}

/// The elements under a point that hear the pointer, with the box of each there.
pub(super) fn hits(fragments: &[Fragment], (x, y): (f64, f64), out: &mut Hits) {
    let (x, y) = (x.floor() as i32, y.floor() as i32);
    for (i, f) in fragments.iter().enumerate() {
        // The boxes of what is inside an element come after its own.
        let inside = |g: &&Fragment| f.span.start <= g.span.start && g.span.end <= f.span.end;
        let mut inner = fragments[i + 1..].iter().filter(inside);
        let taken = !f.span.passes || inner.any(|g| !g.span.passes && g.rect.contains(x, y));
        // The borders of one element can overlap between two lines.
        let target = f.span.target;
        let heard = f.span.hears && taken && f.rect.contains(x, y);
        if heard && out.iter().all(|(t, _)| *t != target) {
            out.push((target, f.rect));
        }
    }
}

pub(super) fn spoken(scene: &exact_scene::Snapshot, text: &str, spaces: &[Piece]) -> String {
    let mut name = String::new();
    let mut at = 0;
    for part in spaces {
        let i = part.space.byte as usize;
        name.push_str(&text[at..i]);
        if part.space.height > 0. {
            if let Some(label) = scene.name(part.node) {
                name.push_str(&label);
            }
        }
        at = i + crate::shaped::JOIN.len();
    }
    name.push_str(&text[at..]);
    name
}

pub(super) fn draw(
    ctx: &cairo::Context,
    line: &pango::LayoutLine,
    origin: (f64, f64),
    spaces: &[Piece],
    dark: bool,
    ink: gdk::RGBA,
) -> Result<(), cairo::Error> {
    for piece in spaces {
        let Some(graphic) = &piece.graphic else {
            continue;
        };
        let i = piece.space.byte as i32;
        if !(line.start_index()..line.start_index() + line.length()).contains(&i) {
            continue;
        }
        let start = line.index_to_x(i, false);
        let end = line.index_to_x(i, true);
        let x = origin.0 + f64::from(start.min(end)) / f64::from(pango::SCALE);
        let (width, height) = (f64::from(piece.width), f64::from(piece.space.height));
        if f64::from(start.abs_diff(end)) / f64::from(pango::SCALE) + 0.01 < width {
            continue;
        }
        let inset = if start < end {
            f64::from(piece.space.width) - width
        } else {
            0.
        };
        ctx.save()?;
        ctx.translate(x + inset, origin.1 - height);
        graphic.draw(ctx, width, height, dark, ink)?;
        ctx.restore()?;
    }
    Ok(())
}

// Leave authored joiners intact. Only the characters with a shape attribute are spacers.
pub(super) fn copy(
    text: &str,
    range: std::ops::Range<usize>,
    signs: impl Iterator<Item = u32>,
) -> String {
    let mut plain = String::new();
    let mut at = range.start;
    for byte in signs {
        let i = byte as usize;
        if i >= at && i < range.end {
            plain.push_str(&text[at..i]);
            at = i + crate::shaped::JOIN.len();
        }
    }
    plain.push_str(&text[at..range.end]);
    plain
}

fn lines(label: &Label) -> Vec<Line> {
    let (x, y) = label.layout_offsets();
    let mut lines = Vec::new();
    let mut iter = label.layout().iter();
    loop {
        if let Some(line) = iter.line_readonly() {
            let left = f64::from(x) + px(iter.line_extents().1.x());
            lines.push((line, left, f64::from(y) + px(iter.baseline())));
        }
        if !iter.next_line() {
            return lines;
        }
    }
}

glib::wrapper! {
    /// A label with the boxes of its elements behind its text, and its symbols and the underlines
    /// that Pango cannot place over it. Each word with a press is a widget over the label.
    pub(super) struct Paragraph(ObjectSubclass<ParagraphData>)
        @extends Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

#[derive(Default)]
pub(super) struct ParagraphData {
    label: std::cell::OnceCell<Label>,
    input: std::cell::OnceCell<Sender<Action>>,
    parts: RefCell<Parts>,
    /// In the order of the text.
    words: RefCell<Vec<Widget>>,
    /// Where the lines stood when the words were last placed over them.
    align: Cell<f32>,
    moved: RefCell<Vec<Moved>>,
    /// The pixels that the underlines lie on, and what tells when these change.
    pixels: Cell<Pixels>,
    painted: RefCell<Option<(gdk::FrameClock, glib::SignalHandlerId)>>,
    dark: Cell<bool>,
    #[cfg(feature = "commands")]
    listener: std::cell::OnceCell<Listener>,
}

/// The app's ear for the selection of a paragraph.
#[cfg(feature = "commands")]
struct Listener {
    target: Target,
    input: Sender<Action>,
    /// The start and the words that it last reported.
    last: RefCell<(u32, String)>,
}

#[glib::object_subclass]
impl ObjectSubclass for ParagraphData {
    const NAME: &'static str = "ExactDesktopParagraph";
    type Type = Paragraph;
    type ParentType = Widget;
}

// SAFETY: A paragraph has no class structure of its own, so its subclass inherits only that of `Widget`.
unsafe impl<T: WidgetImpl> IsSubclassable<T> for Paragraph {}

impl ObjectImpl for ParagraphData {
    fn dispose(&self) {
        self.words.take().iter().for_each(WidgetExt::unparent);
        self.label.get().inspect(|label| label.unparent());
    }
}

impl WidgetImpl for ParagraphData {
    fn request_mode(&self) -> gtk4::SizeRequestMode {
        let label = self.label.get();
        label.map_or(gtk4::SizeRequestMode::ConstantSize, |l| l.request_mode())
    }

    fn measure(&self, orientation: gtk4::Orientation, across: i32) -> (i32, i32, i32, i32) {
        let label = self.label.get();
        label.map_or((0, 0, -1, -1), |l| l.measure(orientation, across))
    }

    fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
        if let Some(label) = self.label.get() {
            label.allocate(width, height, baseline, None);
            self.place_words(label);
        }
    }

    fn unmap(&self) {
        self.leave_pixels();
        self.parent_unmap();
    }

    fn snapshot(&self, snapshot: &gtk4::Snapshot) {
        #[cfg(feature = "uniform")]
        if self.obj().has_css_class(uniform::DRAWN) {
            // A word draws only the ring of the focus.
            for word in self.words.borrow().iter() {
                self.obj().snapshot_child(word, snapshot);
            }
            return;
        }
        let Some(label) = self.label.get() else {
            return;
        };
        let (parts, lines) = (self.parts.borrow(), lines(label));
        for f in fragments(&label.text(), &lines, &parts.spans) {
            fill(snapshot, f.rect, &f.paint());
        }
        self.parent_snapshot(snapshot);
        #[cfg(feature = "commands")]
        self.report(&lines);
        self.underline(snapshot, label, &lines);
        if parts.spaces.iter().all(|p| p.graphic.is_none()) {
            return;
        }
        let size = graphene::Rect::new(0., 0., label.width() as f32, label.height() as f32);
        let ctx = snapshot.append_cairo(&size);
        for (line, x, y) in &lines {
            let at = (*x, *y);
            if let Err(e) = draw(
                &ctx,
                line,
                at,
                &parts.spaces,
                self.dark.get(),
                label.color(),
            ) {
                eprintln!("inline symbol drawing failed: {e}");
            }
        }
    }
}

impl ParagraphData {
    /// Give each element with a press a widget, and keep that of the last frame.
    fn bind_words(&self) {
        let (parts, paragraph) = (self.parts.borrow(), self.obj());
        let Some(input) = self.input.get() else {
            return;
        };
        let mut old = self.words.take();
        let mut words: Vec<Widget> = Vec::new();
        for span in &parts.spans {
            let Some(word) = &span.word else { continue };
            let kept = old.iter().position(|w| word.fits(w, span.target));
            let widget = kept.map(|at| old.swap_remove(at));
            let widget = widget.unwrap_or_else(|| word.mount(span.target, input));
            let before = words.last().or(paragraph.first_child().as_ref()).cloned();
            widget.insert_after(&*paragraph, before.as_ref());
            word.apply(&widget);
            words.push(widget);
        }
        old.iter().for_each(WidgetExt::unparent);
        self.words.replace(words);
    }

    /// Put each word over its boxes. One that the ellipsis hides shows nowhere.
    fn place_words(&self, label: &Label) {
        let words = self.words.borrow();
        if words.is_empty() {
            return;
        }
        let parts = self.parts.borrow();
        let fragments = fragments(&label.text(), &lines(label), &parts.spans);
        for word in words.iter() {
            let own = fragments
                .iter()
                .filter(|f| Some(f.span.target) == native::target(word));
            native::place_word(word, own.map(|f| f.rect).collect());
        }
    }

    fn underline(&self, snapshot: &gtk4::Snapshot, label: &Label, lines: &[Line]) {
        let moved = self.moved.borrow();
        if moved.is_empty() {
            return;
        }
        let pixels = Pixels::around(self.obj().upcast_ref());
        self.pixels.set(pixels);
        self.follow_pixels();
        let color = label.color();
        let parts = [color.red(), color.green(), color.blue(), color.alpha()];
        let text = u32::from_be_bytes(parts.map(|part| (part * 255.).round() as u8));
        let mut strokes = Vec::new();
        let context = label.layout().context();
        for (line, x, y) in lines {
            Stroke::collect((&context, line), (*x, *y), &moved, &mut strokes);
        }
        for stroke in strokes {
            let [left, top, right, bottom] = pixels.snap(&stroke).map(|edge| edge as f32);
            let ink = raster::rgba(stroke.ink(text));
            let rect = graphene::Rect::new(left, top, right - left, bottom - top);
            snapshot.append_color(&ink, &rect);
        }
    }

    /// GTK shows what it drew before when a paragraph only moves, as in a scroller, or when only
    /// the scale changes. Draw the lines again if their edges are then between two pixels.
    fn follow_pixels(&self) {
        let paragraph = self.obj();
        let mut painted = self.painted.borrow_mut();
        let Some(clock) = paragraph.frame_clock().filter(|_| painted.is_none()) else {
            return;
        };
        let weak = paragraph.downgrade();
        let signal = clock.connect_after_paint(move |_| {
            let paragraph = weak.upgrade();
            let moved = |p: &Paragraph| p.imp().pixels.get() != Pixels::around(p.upcast_ref());
            if let Some(paragraph) = paragraph.filter(moved) {
                paragraph.queue_draw();
            }
        });
        *painted = Some((clock, signal));
    }

    fn leave_pixels(&self) {
        if let Some((clock, signal)) = self.painted.take() {
            clock.disconnect(signal);
        }
    }
}

/// How the pixels of the display lie under a widget.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pixels {
    scale: f64,
    /// How far into a pixel the widget begins, in pixels.
    corner: [f64; 2],
}

impl Default for Pixels {
    fn default() -> Self {
        Self {
            scale: 1.,
            corner: [0.; 2],
        }
    }
}

impl Pixels {
    fn around(widget: &Widget) -> Self {
        let find = || {
            let native = widget.native()?;
            let scale = native.surface()?.scale();
            let at = widget.compute_point(&native, &graphene::Point::zero())?;
            let (left, top) = native.surface_transform();
            let corner = [f64::from(at.x()) + left, f64::from(at.y()) + top];
            Some(Self {
                scale,
                corner: corner.map(|side| (side * scale).rem_euclid(1.)),
            })
        };
        find().unwrap_or_default()
    }

    /// The left, top, right and bottom edge of a line on whole pixels, in points of the widget.
    fn snap(&self, stroke: &Stroke) -> [f64; 4] {
        let [dx, dy] = self.corner;
        let edges = stroke.edges(|x, y| (x * self.scale + dx, y * self.scale + dy));
        let [left, top, right, bottom] = edges;
        [left - dx, top - dy, right - dx, bottom - dy].map(|edge| edge / self.scale)
    }
}

#[test]
fn seeded_an_underline_lies_on_the_pixels_of_the_window() {
    let context = pangocairo::FontMap::default().create_context();
    let layout = pango::Layout::new(&context);
    layout.set_text("HHH");
    let look = crate::paint::LineLook {
        underlines: [crate::paint::Underline {
            ink: None,
            offset: Some(4.),
            around: None,
        }]
        .into(),
        ..Default::default()
    };
    let moved: Vec<_> = Moved::of(&look, 0..3, None).collect();
    let line = layout.line_readonly(0).unwrap();
    for scale in [1., 1.25, 1.5, 2.] {
        for y in 0..8 {
            let corner = [0., (f64::from(y) * scale).rem_euclid(1.)];
            let mut strokes = Vec::new();
            Stroke::collect((&context, &line), (0., 13.), &moved, &mut strokes);
            let edges = Pixels { scale, corner }.snap(&strokes[0]);
            let shown = [1, 3].map(|i| (edges[i] + f64::from(y)) * scale);
            for edge in shown {
                assert!((edge - edge.round()).abs() < 1e-6, "{shown:?} at {scale}");
            }
            assert!((shown[0] - (f64::from(y) + 17.) * scale).abs() <= 0.5);
            assert!(shown[1] - shown[0] >= 1.);
        }
    }
}

#[cfg(feature = "commands")]
impl ParagraphData {
    /// GTK has no signal for the selection of a label, but it draws the label again. A drag
    /// then reports once in a frame.
    fn report(&self, lines: &[Line]) {
        let (Some(listener), Some(label)) = (self.listener.get(), self.label.get()) else {
            return;
        };
        let mut selection = exact_engine_api::TextSelection::default();
        // Symbols alone have no words, so the app hears that nothing is selected.
        let range = selected(label).filter(|range| {
            selection.text = plain(label, range.clone());
            !selection.text.is_empty()
        });
        if let Some(range) = &range {
            selection.start = plain(label, 0..range.start).encode_utf16().count() as u32;
        }
        let words = (selection.start, selection.text.clone());
        let last = listener.last.replace(words);
        if last == *listener.last.borrow() {
            return;
        }
        if let Some(range) = range {
            let text = label.text();
            let span = Span {
                target: listener.target,
                start: range.start as i32,
                end: range.end as i32,
                hears: false,
                passes: false,
                crosses: false,
                paint: Paint::default(),
                word: None,
            };
            if let Some(corner) = native::aim::bounds(self.obj().upcast_ref()) {
                selection.lines = fragments(&text, lines, &[span])
                    .iter()
                    .map(|f| [f.rect.x, f.rect.y, f.rect.w, f.rect.h].map(|v| v as f32))
                    .map(|[x, y, w, h]| [x + corner.x(), y + corner.y(), w, h])
                    .collect();
            }
        }
        let empty = selection.text.is_empty();
        let action = Action::Select(listener.target, Box::new(selection));
        let input = listener.input.clone();
        let send = move |action| drop(input.send(action));
        if empty {
            return send(action);
        }
        // A selection can leave a paragraph that this frame draws later. The app hears of that
        // first, so what it hears last is what is selected.
        let mut waiting = Some(action);
        glib::idle_add_local_full(glib::Priority::HIGH, move || {
            waiting.take().into_iter().for_each(&send);
            glib::ControlFlow::Break
        });
    }
}

fn fill(snapshot: &gtk4::Snapshot, r: Rect, p: &Paint) {
    let corner = |x: f32, y: f32| graphene::Size::new(x.max(0.), y.max(0.));
    let mut shape = gsk::RoundedRect::new(
        graphene::Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32),
        corner(p.top_left_x, p.top_left_y),
        corner(p.top_right_x, p.top_right_y),
        corner(p.bottom_right_x, p.bottom_right_y),
        corner(p.bottom_left_x, p.bottom_left_y),
    );
    shape.normalize();
    snapshot.push_rounded_clip(&shape);
    snapshot.append_color(&raster::rgba(p.background_light), shape.bounds());
    snapshot.pop();
    let edges = [p.top_light, p.right_light, p.bottom_light, p.left_light];
    snapshot.append_border(
        &shape,
        &[p.top, p.right, p.bottom, p.left],
        &edges.map(raster::rgba),
    );
}

impl Paragraph {
    /// The caption of a button, which takes no selection.
    pub fn caption(label: Label) -> Self {
        glib::Object::new::<Self>().holding(label)
    }

    pub fn new(label: Label, tx: Sender<Action>) -> Self {
        glib::Object::new::<Self>().reading(label, tx)
    }

    fn holding(self, label: Label) -> Self {
        label.set_parent(&self);
        self.imp().label.get_or_init(|| label);
        self
    }

    /// Shows a text whose elements hear the pointer.
    pub fn reading(self, label: Label, tx: Sender<Action>) -> Self {
        label.connect_copy_clipboard(copy_label);
        let this = self.holding(label);
        this.imp().input.get_or_init(|| tx.clone());
        let motion = gtk4::EventControllerMotion::new();
        let previous = Rc::new(RefCell::new(Hits::new()));
        let last = Rc::new(Cell::new((0., 0.)));
        let update = {
            let (previous, last) = (previous.clone(), last.clone());
            let (tx, weak) = (tx.clone(), this.downgrade());
            move |_: &gtk4::EventControllerMotion, x: f64, y: f64| {
                last.set((x, y));
                let Some(this) = weak.upgrade() else { return };
                if let Some(next) = this.hits((x, y)) {
                    // The widget still has the pointer, so its place counts for what it left too.
                    let mouse = |t, r, _| this.mouse(t, r, true, (x, y));
                    crossing(&tx, &mut previous.borrow_mut(), next, mouse);
                }
            }
        };
        motion.connect_enter(update.clone());
        motion.connect_motion(update);
        let weak = this.downgrade();
        motion.connect_leave(move |_| {
            let this = weak.upgrade();
            let mouse = |t, r, entered| this.as_ref()?.mouse(t, r, entered, last.get());
            crossing(&tx, &mut previous.borrow_mut(), Vec::new(), mouse);
        });
        this.add_controller(motion);
        this
    }

    #[cfg(feature = "commands")]
    pub fn report_selection(&self, target: Target, input: Sender<Action>) {
        self.imp().listener.get_or_init(|| Listener {
            target,
            input,
            last: RefCell::default(),
        });
    }

    pub fn label(&self) -> &Label {
        self.imp().label.get().expect("a paragraph keeps its label")
    }

    pub fn update(&self, c: &Control) {
        let imp = self.imp();
        self.set_overflow(self.label().overflow());
        imp.dark.set(c.palette.dark);
        let old = imp.parts.replace(parts(c).cloned().unwrap_or_default());
        imp.moved.replace(text::moved(c));
        if imp.moved.borrow().is_empty() {
            imp.leave_pixels();
        }
        let changed = old.spans != imp.parts.borrow().spans;
        if changed {
            imp.bind_words();
        }
        // GTK places the text again after every change but this one.
        let align = self.label().xalign();
        let moved = imp.align.replace(align) != align;
        if (changed || moved) && !imp.words.borrow().is_empty() {
            self.queue_allocate();
        }
        self.queue_draw();
    }

    pub fn word(&self, target: Target) -> Option<Widget> {
        let words = self.imp().words.borrow();
        let mut words = words.iter();
        words.find(|w| native::target(w) == Some(target)).cloned()
    }

    #[cfg(test)]
    pub fn follows_pixels(&self) -> bool {
        self.imp().painted.borrow().is_some()
    }

    /// The mouse for an element whose action takes its record.
    fn mouse(
        &self,
        target: Target,
        r: Rect,
        inside: bool,
        at: (f64, f64),
    ) -> Option<Box<exact_engine_api::Crossing>> {
        let parts = self.imp().parts.borrow();
        let mut spans = parts.spans.iter();
        spans.find(|s| s.target == target && s.crosses)?;
        let corner = [r.x as f32, r.y as f32];
        native::aim::crossing(self.upcast_ref(), inside, at, corner, None)
    }

    /// The boxes under a point of this widget, from the corner of the viewport.
    fn hits(&self, point: (f64, f64)) -> Option<Hits> {
        let parts = self.imp().parts.borrow();
        let bounds = native::aim::bounds(self.upcast_ref())?;
        let (text, lines) = (self.label().text(), lines(self.label()));
        let mut out = Vec::new();
        hits(&fragments(&text, &lines, &parts.spans), point, &mut out);
        for (_, r) in &mut out {
            r.x += bounds.x().round() as i32;
            r.y += bounds.y().round() as i32;
        }
        Some(out)
    }
}

/// The label of a text, which stands alone when no element of it needs a paragraph.
pub(super) fn label(widget: &Widget) -> Option<&Label> {
    widget
        .downcast_ref::<Paragraph>()
        .map(Paragraph::label)
        .or_else(|| widget.downcast_ref())
}

/// The bytes of a label that are selected.
fn selected(label: &Label) -> Option<std::ops::Range<usize>> {
    let (a, b) = label.selection_bounds()?;
    let text = label.text();
    let byte = |index: i32| {
        let place = text.char_indices().nth(index as usize);
        place.map_or(text.len(), |(i, _)| i)
    };
    Some(byte(a)..byte(b))
}

/// A part of a label's text without its spacers.
fn plain(label: &Label, range: std::ops::Range<usize>) -> String {
    let attrs = label.attributes().map(|a| a.attributes());
    let signs = attrs.into_iter().flatten();
    let signs = signs.filter(|a| a.type_() == pango::AttrType::Shape);
    copy(&label.text(), range, signs.map(|a| a.start_index()))
}

/// Let the window copy the selection of a text, which takes no focus. A field takes these keys
/// even when it has nothing to copy, so the text goes before a field without a selection, but
/// not while an input method composes there, because the key can be part of its text. A button
/// with this shortcut goes before the label: call this before `Menus::attach`, because GTK asks
/// the newest controller first.
pub(super) fn copy_keys(window: &Window, editors: &Rc<native::Editors>) {
    use gtk4::PropagationPhase::{Bubble, Capture};
    /// Copy the selection of the first text that has one.
    fn copy(widget: &Widget) -> bool {
        if let Some(label) = widget.downcast_ref::<Label>() {
            let chosen = label.is_mapped() && label.selection_bounds().is_some();
            if chosen {
                label.emit_copy_clipboard();
            }
            return chosen;
        }
        #[cfg(feature = "uniform")]
        if let Some(words) = widget.downcast_ref::<uniform::Words>() {
            return words.is_mapped() && words.copy();
        }
        std::iter::successors(widget.first_child(), Widget::next_sibling).any(|child| copy(&child))
    }
    fn in_empty_field(window: &Widget) -> bool {
        let Some(focus) = window.root().and_then(|root| root.focus()) else {
            return false;
        };
        let text = focus.downcast_ref::<gtk4::Text>();
        let view = focus.downcast_ref::<gtk4::TextView>();
        text.is_some_and(|text| text.selection_bounds().is_none())
            || view.is_some_and(|view| !view.buffer().has_selection())
    }
    for phase in [Capture, Bubble] {
        let editors = editors.clone();
        let action = gtk4::CallbackAction::new(move |widget, _| {
            let composing = widget.downcast_ref().is_some_and(|w| editors.composing(w));
            let first = phase == Bubble || in_empty_field(widget);
            (first && !composing && copy(widget)).into()
        });
        let trigger = gtk4::ShortcutTrigger::parse_string("<Control>c|<Control>Insert");
        let keys = gtk4::ShortcutController::new();
        keys.set_propagation_phase(phase);
        keys.add_shortcut(gtk4::Shortcut::new(trigger, Some(action)));
        window.add_controller(keys);
    }
}

fn copy_label(label: &Label) {
    if let Some(range) = selected(label) {
        label.stop_signal_emission_by_name("copy-clipboard");
        label.clipboard().set_text(&plain(label, range));
    }
}

#[cfg(test)]
#[path = "../../tests/desktop/inline.rs"]
mod tests;
