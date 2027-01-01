//! A hostless projection of the scene (LLP 1172.023.000).
#![forbid(unsafe_code)]
mod inset;
mod line_inks;
#[cfg(exact_native)]
mod moves;
mod over;
mod pictures;
mod run_boxes;

use exact_scene::{
    exgl::ExglDocument, BorderPattern, ClipRect, Font, Heading, Kind, Paint, Role, ScrollExtent,
    Snapshot, Text, TextColour,
};
use inset::{has_insets, inset};
use line_inks::{line_inks, stroke};
pub use line_inks::{LineInk, Stroke};
#[cfg(exact_native)]
use moves::{curved, moved, plays};
#[cfg(exact_native)]
pub use moves::{movers, stays};
use pictures::{ink_of, picture};
pub use pictures::{is_symbol, shows, sources};
use run_boxes::runs;
pub use run_boxes::RunBox;
use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
    sync::Arc,
};

pub type Frame = (f32, f32, f32, f32);

/// The scene's accessibility shape; unnamed structural nodes remain in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Accessible {
    pub node: u32,
    pub role: Role,
    pub level: Option<u32>,
    pub name: String,
    pub platform_name: bool,
    pub frame: Frame,
    pub takes_input: bool,
    pub reachable: bool,
    pub children: Vec<Accessible>,
}

/// Scroll clipping at the snapshot's offset zero; other spatial effects remain unspecified.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Clip {
    Unspecified,
    Unclipped,
    Rectangle(Frame),
}

/// A control whose appearance the painter supplies, with the scene's control state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoleDrawing {
    pub role: Role,
    pub flags: u32,
}

/// `ImageSource`'s kind for a symbol.
pub const SYMBOL: u32 = 2;

/// What an image shows, as its node says it.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    /// `ImageSource`'s kind: a URL, a bundled asset, a symbol or a URL read from a cache.
    pub kind: u32,
    pub source: String,
    /// `ImageStyle`'s fit: 0 when unsaid, else CSS `object-fit` in the kernel's order from 1.
    pub fit: u32,
    /// The light and dark colour of `-exact-tint-color`, or of the `color` of a symbol, if the image has
    /// one. It is drawn wherever the picture is, as opaque as the picture is there.
    pub tint: Option<[u32; 2]>,
    /// The source that shows until this one's picture is there.
    pub stand_in: Option<String>,
}

/// What an `svg` element shows. Its shapes are in the drawing that the app's build made of the
/// element; the scene holds the values that follow state.
#[derive(Clone, Debug, PartialEq)]
pub struct Vector {
    /// The element's place in the app, which names its drawing.
    pub site: u32,
    /// What the element says and then what each of its parts says.
    pub parts: Vec<VectorPart>,
}

/// The values of an `svg` element or of a part of one. A colour is whether it is set (1) or is
/// a platform colour (2), then its light and dark forms.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VectorPart {
    pub node: u32,
    pub parent: Option<u32>,
    /// The element's place in the app, which every item of a loop shares.
    pub site: u32,
    /// The value of `currentColor`.
    pub current: [u32; 3],
    pub fill: [u32; 3],
    pub stroke: [u32; 3],
    /// Radius, stroke width, stroke opacity and dash offset.
    pub metrics: [f32; 4],
    /// The outline that follows state, in base64, then `;` and the dashes that do.
    pub shape: String,
}

/// What an `image` or an `svg` element shows in its box.
#[derive(Clone, Debug, PartialEq)]
pub enum Figure {
    Picture(Picture),
    Vector(Vector),
}

/// A node whose opacity is less than 1, or with a shadow of all that it shows. What is in it is put
/// together before these apply (CSS Color 4, `opacity`; Filter Effects 1 §5), and stands together in
/// paint order.
#[derive(Clone, Debug, PartialEq)]
pub struct Faded {
    pub node: u32,
    pub opacity: f32,
    /// Its `drop-shadow()`s, which are under the opacity. The first is nearest the reader.
    pub casts: Vec<Cast>,
    /// The nearest box around the node that clips its content, in [`Read::clippers`].
    pub within: Option<u32>,
    /// The nearest such node around this one.
    pub around: Option<Arc<Faded>>,
}

/// How a gradient's colours lie about its line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Form {
    /// Across it.
    #[default]
    Linear,
    /// Across it, and again beyond both ends.
    Repeating,
    /// In ellipses around its start. It ends as far right and down of that as the last one reaches.
    Radial,
    /// Around its start, clockwise from the direction in which it ends.
    Conic,
}

/// A background of several colours, over the paint's own.
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    pub form: Form,
    /// Where the line starts and ends, each right and down, in parts of the node's rectangle.
    pub line: [f32; 4],
    /// Each colour and how far along the line it stands, in the scene's light and dark column.
    pub stops: [Vec<(f32, u32)>; 2],
}

/// A shadow that a box casts outside itself, or that its edges cast inside it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub inset: bool,
    pub offset: [f32; 2],
    pub blur: f32,
    pub spread: f32,
    /// In the scene's light and dark column.
    pub colours: [u32; 2],
}

/// A shadow of what something shows, and not of its box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cast {
    pub offset: [f32; 2],
    /// The standard deviation of its blur.
    pub deviation: f32,
    /// In the scene's light and dark column.
    pub colours: [u32; 2],
}

/// The colours of a node that are the platform's, each by its number in the scene. Where it is 0, the
/// colour is the app's, in `paint`, `colour` or [`Picture::tint`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Roles {
    pub background: u8,
    /// Those of the top, right, bottom and left border.
    pub borders: [u8; 4],
    pub text: u8,
    pub tint: u8,
}

/// The colour of the words of one element in a text that has several.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ink {
    pub node: u32,
    /// Where the words end in those of the whole text, or [`u32::MAX`] where that is not known.
    pub end: u32,
    /// What the lines have for the colour.
    pub number: u32,
    /// The colour, as [`Roles::text`] and in the scene's light and dark column.
    pub role: u8,
    pub colour: [u32; 2],
}

/// What a box has beside its colours, its border and its text. Few boxes do.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decor {
    /// The last is nearest the reader.
    pub gradients: Vec<Gradient>,
    /// The first is nearest the reader.
    pub shadows: Vec<Shadow>,
    /// That of its text.
    pub text: Option<Cast>,
    /// The standard deviation of a blur of all that the node shows, which has nothing in it.
    pub blur: f32,
    /// The looks that the lines of its text have of their own, in the order of the words.
    pub lines: Vec<LineInk>,
    pub stroke: Option<Stroke>,
    /// The colours of the elements in its text in order, where one has another than the text.
    pub inks: Vec<Ink>,
    /// What lies under some of its words. One is over those that it is in.
    pub runs: Vec<RunBox>,
}

/// One node in paint order, including structural nodes with no drawing facts.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    pub node: u32,
    pub rectangle: Frame,
    pub paint: Option<Paint>,
    /// The `KernelBorderStyle` of each dashed or dotted side: a byte each, the top one in the lowest, then
    /// clockwise.
    pub patterns: u32,
    pub decor: Option<Box<Decor>>,
    pub text: Option<String>,
    /// The lines of a text that the engine laid out itself, from the box's top left corner.
    pub glyphs: Option<Arc<ExglDocument>>,
    /// The size of its font. None leaves this and the colour to the platform, as the scene specifies.
    pub font: Option<f32>,
    /// Resolved heading style and semantic level; authored text style has already won.
    pub heading: Option<Box<Heading>>,
    /// In the scene's light and dark column.
    pub colour: Option<[u32; 2]>,
    pub roles: Roles,
    pub figure: Option<Box<Figure>>,
    pub drawn_by_role: Option<RoleDrawing>,
    /// Something the node shows that no field here holds, such as a transform. A painter that
    /// draws from this list refuses the node by it.
    pub unread: Option<&'static str>,
    pub clip: Clip,
    /// The nearest box around the node that clips its content, in [`Read::clippers`].
    pub within: Option<u32>,
    /// The nearest node that fades or casts what is in it, this one or around it.
    pub faded: Option<Arc<Faded>>,
}

/// A box that clips its content, and moves it when it scrolls. One that is within itself is cut too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clipper {
    pub node: u32,
    /// The nearest clipper around this one.
    pub within: Option<u32>,
    /// Its own clip alone, in window space at offset zero.
    pub clip: Frame,
    /// The width and height of what a scroller scrolls, or `None` for a box that only clips.
    pub content: Option<(f32, f32)>,
}

/// The two projections name the one revision they read.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub revision: u64,
    pub accessibility: Vec<Accessible>,
    pub display: Vec<Drawing>,
    /// What the drawings are within, each after the clipper it is within.
    pub clippers: Vec<Clipper>,
    /// Covered nodes omitted from `display`; only a transition may show them.
    pub covered: Vec<u32>,
    /// Dialogs and popovers that a command opens, omitted from `display` with what is in them. The
    /// platform presents each over the page, and only its presenter knows whether it is open.
    pub layers: Vec<u32>,
    /// Nodes with `display: none`, omitted from `display` with what is in them.
    pub hidden: Vec<u32>,
    /// (node, owner) pairs omitted from `display`: the owner is the control that draws their
    /// face, the paragraph whose glyph lines hold their text, or the vector they are parts of.
    pub owned: Vec<(u32, u32)>,
}

/// A part of the scene that a view of its own shows, such as a page that a push moves, a sheet or
/// the document that they are over.
#[derive(Clone, Copy, Default)]
pub struct Part<'a> {
    /// The node that the part is, with what is in it. None is every root.
    pub top: Option<u32>,
    /// The tops of other parts, which this one leaves out with what is in them. The list has
    /// [`APART`] in the place of each.
    pub apart: &'a [u32],
    /// The tops, in order, of other parts that this one shows in their places itself, turned, scaled or
    /// moved. The list has [`POSED`] in the place of each, with its own opacity.
    pub posed: &'a [u32],
    /// Where the view of each part shows the `backgroundMaterial` of its top: the parts that have one and
    /// stay in their place on the page. The page around such a part has its shadow, because UIKit's view
    /// cuts off what is outside of the box. None where no view shows a material.
    pub materials: Option<&'a [u32]>,
    /// Whether that view casts the `drop-shadow()` of its top.
    pub casts: bool,
    /// Whether the pages of a navigation in `apart` are under all else in their outlet but what a negative
    /// `z-index` puts behind it. UIKit's view of a navigation is, and covers the whole outlet.
    pub pages_under: bool,
    /// Nodes in order, each with its opacity. Only the scene of a native host says this itself.
    pub faded: &'a [(u32, f32)],
    /// Nodes in order whose opacity can change while the page is shown. They count as translucent where
    /// they are opaque now.
    pub varied: &'a [u32],
    /// Decodes the lines of a node's text in place of the scene's own decoder. A caller that reads scene
    /// after scene can keep them.
    pub lines: Option<&'a Lines<'a>>,
}

pub type Lines<'a> = dyn Fn(u32, &str) -> Result<Arc<ExglDocument>, &'static str> + 'a;

impl Part<'_> {
    /// The nodes around one, the nearest first, as far as the part goes.
    fn around(self, s: &Snapshot, node: u32) -> impl Iterator<Item = u32> + '_ {
        std::iter::successors(Some(node), move |&node| {
            s.parent(node).filter(|_| self.top != Some(node))
        })
        .skip(1)
    }
}

/// What a node's children are in.
#[derive(Clone, Copy, Default)]
struct Inside {
    /// Where the node is in the window.
    place: (f32, f32),
    clip: Option<Frame>,
    clipper: Option<u32>,
    /// The control that draws the children's text as its own.
    control: Option<u32>,
    /// Whether another entry of the navigation or a native bar covers it. The view that shows a part
    /// of a page moves away with it, so what is in a part has none.
    covered: bool,
    /// The text whose lines have the letters of the texts in it.
    paragraph: Option<u32>,
    /// The nearest around it of the nodes that [`Accum::translucent`] looks for.
    faded: Option<(u32, f32)>,
}

impl Inside {
    /// What is in `node`, which is itself in this.
    fn of(mut self, s: &Snapshot, node: &exact_scene::Node) -> Self {
        self.place = (self.place.0 + node.x, self.place.1 + node.y);
        let cuts = self.clipper == Some(node.node);
        if let Some((r, _)) = s.row::<ClipRect>(node.node).filter(|_| !cuts) {
            let (x, y) = (self.place.0 + r.x, self.place.1 + r.y);
            self.cut(node.node, (x, y, r.width, r.height));
        }
        self
    }

    fn cut(&mut self, node: u32, own: Frame) {
        self.clip = Some(self.clip.map_or(own, |clip| both(clip, own)));
        self.clipper = Some(node);
    }
}

fn both(a: Frame, b: Frame) -> Frame {
    let (left, top) = (a.0.max(b.0), a.1.max(b.1));
    let right = (a.0 + a.2).min(b.0 + b.2).max(left);
    let bottom = (a.1 + a.3).min(b.1 + b.3).max(top);
    (left, top, right - left, bottom - top)
}

#[derive(Default)]
struct Accum<'a> {
    part: Part<'a>,
    /// The pages that are under the rest of their outlet, and what is around them in it.
    under: Vec<u32>,
    display: Vec<Drawing>,
    covered: Vec<u32>,
    layers: Vec<u32>,
    hidden: Vec<u32>,
    owned: Vec<(u32, u32)>,
    faded: HashMap<u32, Arc<Faded>>,
    /// The nodes so far that cast a shadow of all that they show.
    casts: HashMap<u32, Vec<Cast>>,
    /// The runs that the drawing of their text has a box for.
    boxed: HashSet<u32>,
    #[cfg(exact_tier2_text)]
    bad_glyphs: Option<(u32, &'static str)>,
}

impl Accum<'_> {
    #[cfg(exact_tier2_text)]
    fn glyphs(&mut self, s: &Snapshot, node: u32) -> Option<Arc<ExglDocument>> {
        let (_, wire) = s.row::<exact_scene::GlyphLines>(node)?;
        let lines = match self.part.lines {
            Some(lines) => lines(node, wire),
            None => exact_scene::exgl::decode_base64(wire).map(Arc::new),
        };
        lines
            .map_err(|why| self.bad_glyphs.get_or_insert((node, why)))
            .ok()
    }

    #[cfg(not(exact_tier2_text))]
    fn glyphs(&mut self, _: &Snapshot, _: u32) -> Option<Arc<ExglDocument>> {
        None
    }

    /// The nearest node that fades or casts what is in it, this one or around it.
    fn faded(&mut self, s: &Snapshot, node: u32, within: Inside) -> Option<Arc<Faded>> {
        let nearest = self.translucent(s, node).or(within.faded);
        self.faded_by(s, nearest)
    }

    /// What [`Self::translucent`] finds, with all those around it.
    fn faded_by(&mut self, s: &Snapshot, nearest: Option<(u32, f32)>) -> Option<Arc<Faded>> {
        let (node, opacity) = nearest?;
        if let Some(known) = self.faded.get(&node) {
            return Some(known.clone());
        }
        let part = self.part;
        let nearest = part
            .around(s, node)
            .find_map(|node| self.translucent(s, node));
        let faded = Arc::new(Faded {
            node,
            opacity,
            casts: self.casts.get(&node).cloned().unwrap_or_default(),
            within: clipper(s, part, node),
            around: self.faded_by(s, nearest),
        });
        self.faded.insert(node, faded.clone());
        Some(faded)
    }

    /// The node and its opacity, if that is less than 1 or the node casts what it shows.
    fn translucent(&self, s: &Snapshot, node: u32) -> Option<(u32, f32)> {
        let part = self.part;
        if part.faded.is_empty() && part.varied.is_empty() && self.casts.is_empty() && !fades(s) {
            return None;
        }
        let casts = self.casts.contains_key(&node).then_some((node, 1.));
        // The view that shows a part fades it.
        if part.top == Some(node) {
            return casts;
        }
        let known = part.faded.binary_search_by_key(&node, |(node, _)| *node);
        let known = known.map_or_else(|_| opacity(s, node), |at| Some(part.faded[at].1));
        let known = match part.varied.binary_search(&node) {
            Ok(_) => Some(known.unwrap_or(1.)),
            Err(_) => known.filter(|by| *by < 1.),
        };
        known.map(|by| (node, by)).or(casts)
    }

    /// The shadow of a box that is one of [`Part::materials`].
    fn shadow_of_view(&mut self, s: &Snapshot, node: u32, mut within: Inside) {
        let (Some(item), (Some(mut decor), _)) = (s.item(node), decor(s, node)) else {
            return;
        };
        decor.shadows.retain(|shadow| !shadow.inset);
        if decor.shadows.is_empty() {
            return;
        }
        let (paint, faded) = (s.row::<Paint>(node), self.faded(s, node, within));
        let (x, y) = (within.place.0 + item.node.x, within.place.1 + item.node.y);
        let rectangle = (x, y, item.node.width, item.node.height);
        if let Some(rest) = inset(s, node, rectangle) {
            within.cut(node, rest);
        }
        self.display.push(Drawing {
            rectangle,
            paint: paint.map(|(paint, _)| Paint {
                node,
                top_left_x: paint.top_left_x,
                top_left_y: paint.top_left_y,
                top_right_x: paint.top_right_x,
                top_right_y: paint.top_right_y,
                bottom_right_x: paint.bottom_right_x,
                bottom_right_y: paint.bottom_right_y,
                bottom_left_x: paint.bottom_left_x,
                bottom_left_y: paint.bottom_left_y,
                ..Paint::default()
            }),
            decor: Some(Box::new(Decor {
                shadows: decor.shadows,
                ..Decor::default()
            })),
            unread: None,
            clip: within.clip.map_or(Clip::Unclipped, Clip::Rectangle),
            ..Drawing::apart(node, within.clipper, faded, APART)
        });
    }

    /// Whether the page draws nothing for the node and what is in it.
    fn omits(&mut self, s: &Snapshot, node: u32, within: Inside) -> bool {
        if self.part.apart.contains(&node) {
            if self.part.materials.is_some_and(|all| all.contains(&node)) {
                self.shadow_of_view(s, node, within);
            }
            // The view of that part fades it by its own opacity.
            let faded = self.faded_by(s, within.faded);
            let within = clipper(s, self.part, node);
            self.display
                .push(Drawing::apart(node, within, faded, APART));
            return true;
        }
        if self.part.top != Some(node) && self.part.posed.binary_search(&node).is_ok() {
            let faded = self.faded(s, node, within);
            let within = clipper(s, self.part, node);
            self.display
                .push(Drawing::apart(node, within, faded, POSED));
            return true;
        }
        let list = if layer(s, node) && self.part.top != Some(node) {
            &mut self.layers
        } else if hidden(s, node) || template(s, node) && self.part.top != Some(node) {
            &mut self.hidden
        } else {
            return false;
        };
        list.push(node);
        true
    }

    /// Reads the node and what is in it, in the order of painting.
    fn read(&mut self, s: &Snapshot, node: u32, mut within: Inside) -> Result<(), String> {
        if self.omits(s, node, within) {
            return Ok(());
        }
        let item = s.item(node).ok_or("missing node; publish the node")?;
        let kind = Kind::of(item.node.kind).ok_or("missing kind; publish its scene kind")?;
        let ((x, y), it) = (within.place, &item.node);
        if let Some(rest) = inset(s, node, (x + it.x, y + it.y, it.width, it.height)) {
            within.cut(node, rest);
        }
        let mut inside = within.of(s, &item.node);
        // Only its texts ask for this.
        if !item.children.is_empty() {
            inside.paragraph = match is_text(item) {
                true if has_lines(s, node) => Some(node),
                true => within.paragraph,
                false => None,
            };
        }
        inside.covered |= self.part.top.is_none() && s.starts_cover(node);
        debug_assert!(self.part.top.is_some() || inside.covered == s.navigation_covered(node));
        if inside.covered {
            self.covered.push(node);
        } else if let Some(control) = within.control {
            self.owned.push((node, control));
        } else if let Some(whole) = within.paragraph.filter(|_| is_run(s, item)) {
            self.owned.push((node, whole));
            if s.row::<Paint>(node).is_some() && !self.boxed.contains(&node) {
                let faded = self.faded(s, node, within);
                self.display
                    .push(Drawing::apart(node, within.clipper, faded, RUN));
            }
        } else if let Some(whole) = whole_vector(s, node) {
            self.owned.push((node, whole));
        } else if kind.drawn_by_role() {
            inside.control = Some(node);
            let mut face = None;
            face_text(s, node, &mut face);
            self.draw(s, item, kind, within, face.filter(|text| !text.is_empty()));
        } else {
            let text = s.row::<Text>(node).map(|(_, text)| text.clone());
            self.draw(s, item, kind, within, text);
        }
        inside.faded = self.translucent(s, node).or(within.faded);
        let under = |node: &u32| self.under.contains(node);
        if !self.under.is_empty() && item.children.iter().any(under) {
            let mut children = item.children.to_vec();
            children.sort_by_key(|node| match under(node) {
                true => (0, false),
                false => (
                    s.row::<exact_scene::PaintOrder>(*node)
                        .map_or(0, |(row, _)| row.rank),
                    true,
                ),
            });
            let mut children = children.into_iter();
            return children.try_for_each(|child| self.read(s, child, inside));
        }
        let (mut few, mut many) = ([(0, 0); 16], Vec::new());
        match s.rank_children(&item.children, &mut few, &mut many) {
            Some(ranked) => {
                let mut children = ranked.iter();
                children.try_for_each(|&(_, child)| self.read(s, child, inside))
            }
            None => {
                let mut children = item.children.iter();
                children.try_for_each(|&child| self.read(s, child, inside))
            }
        }
    }

    fn draw(
        &mut self,
        s: &Snapshot,
        item: &exact_scene::Item,
        kind: Kind,
        within: Inside,
        text: Option<String>,
    ) {
        let node = item.node.node;
        let (x, y) = (within.place.0 + item.node.x, within.place.1 + item.node.y);
        let rectangle = (x, y, item.node.width, item.node.height);
        let heading = s.row::<Heading>(node).map(|(r, _)| *r);
        let glyphs = self.glyphs(s, node);
        let text = text.filter(|_| glyphs.is_some() || !is_vertical(s, node));
        let mut roles = roles(s, node);
        let mut picture = picture(s, node);
        if let Some(symbol) = picture.as_mut().filter(|picture| picture.kind == SYMBOL) {
            roles.tint = ink_of(s, node, symbol);
        }
        let picture = picture.map(Figure::Picture);
        let figure = picture.or_else(|| vector(s, node, kind).map(Figure::Vector));
        let unread = unread(s, self.part, node, kind, figure.is_some());
        let (mut decor, casts) = decor(s, node);
        if let Some(text) = &glyphs {
            let (lines, inks) = (line_inks(s, node, &text.source_text), inks(s, node, text));
            let runs = match item.children.is_empty() {
                true => vec![],
                false => runs(s, node),
            };
            let stroke = stroke(s, node);
            if !lines.is_empty() || !inks.is_empty() || !runs.is_empty() || stroke.is_some() {
                self.boxed.extend(runs.iter().map(|run| run.node));
                let decor = decor.get_or_insert_default();
                (decor.lines, decor.inks, decor.runs) = (lines, inks, runs);
                decor.stroke = stroke;
            }
        }
        let paint = s.row::<Paint>(node).map(|(r, _)| curved(s, *r));
        let paint = match self.part.materials.filter(|_| self.part.top == Some(node)) {
            None => material(s, node, paint),
            Some(all) => {
                if let Some(decor) = decor.as_mut().filter(|_| all.contains(&node)) {
                    decor.shadows.retain(|shadow| shadow.inset);
                }
                paint
            }
        };
        if !casts.is_empty() && !(self.part.casts && self.part.top == Some(node)) {
            self.casts.insert(node, casts);
        }
        let faded = self.faded(s, node, within);
        self.display.push(Drawing {
            node,
            rectangle,
            paint,
            patterns: patterns(s, node),
            decor: decor.map(Box::new),
            text,
            glyphs,
            font: s
                .row::<Font>(node)
                .map(|(r, _)| r.size)
                .or_else(|| heading.map(|h| h.size)),
            heading: heading.map(Box::new),
            colour: s.row::<TextColour>(node).map(|(r, _)| [r.light, r.dark]),
            roles,
            figure: figure.map(Box::new),
            drawn_by_role: kind.drawn_by_role().then_some(RoleDrawing {
                role: kind.role(),
                flags: item.node.flags,
            }),
            unread,
            clip: within.clip.map_or(Clip::Unclipped, Clip::Rectangle),
            within: within.clipper,
            faded,
        });
    }
}

#[cfg(not(exact_native))]
fn curved(_: &Snapshot, paint: Paint) -> Paint {
    paint
}

fn patterns(s: &Snapshot, node: u32) -> u32 {
    // The bits above the four sides mark the accent colour.
    let sides = (1 << BorderPattern::ACCENT_SHIFT) - 1;
    s.row::<BorderPattern>(node)
        .map_or(0, |(row, _)| row.styles & sides)
}

impl Drawing {
    /// Stands in the list where the view of another part is, over what is before it and under what
    /// is after it.
    fn apart(
        node: u32,
        within: Option<u32>,
        faded: Option<Arc<Faded>>,
        what: &'static str,
    ) -> Self {
        Self {
            node,
            rectangle: (0., 0., 0., 0.),
            paint: None,
            patterns: 0,
            decor: None,
            text: None,
            glyphs: None,
            font: None,
            heading: None,
            colour: None,
            roles: Roles::default(),
            figure: None,
            drawn_by_role: None,
            unread: Some(what),
            clip: Clip::Unclipped,
            within,
            faded,
        }
    }
}

/// AppKit's scene has the number of the colour of a background, and of a text in a selection, in the place of
/// the light one. It has both forms of any other colour of the platform's.
#[cfg(all(exact_host_appkit, exact_no_scene_colours))]
fn roles(s: &Snapshot, node: u32) -> Roles {
    let role = |[light, dark]: [u32; 2]| match (light | dark) & 255 {
        0 => (light >> 8) as u8,
        _ => 0,
    };
    let paint = s.row::<Paint>(node);
    let paint = paint.map(|(it, _)| [it.background_light, it.background_dark]);
    let text = s.row::<TextColour>(node);
    let text = text.map(|(it, _)| [it.light, it.dark]);
    Roles {
        background: paint.map_or(0, role),
        text: text.map_or(0, role),
        ..Roles::default()
    }
}

// These scenes have both forms of each colour of the platform's in place of its number.
#[cfg(any(target_os = "ios", all(exact_no_scene_colours, not(exact_host_appkit))))]
fn roles(_: &Snapshot, _: u32) -> Roles {
    Roles::default()
}

#[cfg(not(any(target_os = "ios", exact_no_scene_colours)))]
fn roles(s: &Snapshot, node: u32) -> Roles {
    let row = s.row::<exact_scene::ColourRoles>(node);
    row.map_or_else(Roles::default, |(row, _)| Roles {
        background: row.background as u8,
        borders: [row.top, row.right, row.bottom, row.left].map(|role| role as u8),
        text: row.text as u8,
        tint: row.tint as u8,
    })
}

/// The lines of a text have one number for a colour, and an element in the text can have two or the
/// platform's.
fn inks(s: &Snapshot, node: u32, lines: &ExglDocument) -> Vec<Ink> {
    let mut runs = lines.lines.iter().flat_map(|line| &line.runs);
    if runs.all(|run| run.color_rgba == 0) {
        return vec![];
    }
    let mut inks = vec![];
    let mut at = Some(0);
    let mut left = vec![node];
    while let Some(node) = left.pop() {
        let Some(item) = s.item(node).filter(|_| !hidden(s, node)) else {
            continue;
        };
        if !item.children.is_empty() {
            left.extend(item.children.iter().rev());
            continue;
        }
        // Layout gives a picture in a text the place of a word joiner.
        let words = s.row::<Text>(node).map_or("\u{2060}", |(_, words)| words);
        // It can show other words than the scene has, such as those in capitals.
        at = at
            .filter(|&at| lines.source_text[at..].starts_with(words))
            .map(|at| at + words.len());
        let role = roles(s, node).text;
        let colour = s.row::<TextColour>(node);
        let colour = colour.map(|(colour, _)| [colour.light, colour.dark]);
        if role != 0 || colour.is_some() {
            let colour = colour.unwrap_or_default();
            inks.push(Ink {
                node,
                end: at.map_or(u32::MAX, |at| at as u32),
                number: if role != 0 { role.into() } else { colour[0] },
                role,
                colour,
            });
        }
    }
    inks
}

/// [`Drawing::unread`] of the top of another part.
pub const APART: &str = "a part of the page in a view of its own";
/// [`Drawing::unread`] of the top of another part that this one shows itself.
pub const POSED: &str = "a box that a transform moves";
/// [`Drawing::unread`] of a run whose words are in the glyph lines of its paragraph, where the scene does
/// not say what place it has there.
pub const RUN: &str = "the background or border of a run of text";
/// [`Drawing::unread`] of what a view of its own shows.
pub const VIEWS: [&str; 4] = ["a canvas", "a native view", "a web view", "a video"];
/// [`Drawing::unread`] of such a view when the page draws its box, and the host what is in the box.
pub const FRAMED: &str = "what a view shows in its box";

fn unread(s: &Snapshot, part: Part, node: u32, kind: Kind, held: bool) -> Option<&'static str> {
    match kind {
        Kind::Svg | Kind::SvgPart if !held => Some("a vector"),
        Kind::Canvas => Some(VIEWS[0]),
        Kind::NativeView => Some(VIEWS[1]),
        Kind::WebView => Some(VIEWS[2]),
        Kind::Video => Some(VIEWS[3]),
        _ => effect(s, part, node),
    }
}

/// Whether a command opens the node over the page.
#[cfg(exact_native)]
fn layer(s: &Snapshot, node: u32) -> bool {
    s.row::<exact_scene::Dialog>(node)
        .is_some_and(|(dialog, _)| dialog.commanded != 0)
}

#[cfg(not(exact_native))]
fn layer(_: &Snapshot, _: u32) -> bool {
    false
}

/// Whether the node is a share's `template`, which is on no page. `share` asks for it as a part.
#[cfg(exact_native)]
fn template(s: &Snapshot, node: u32) -> bool {
    let row = s.row::<exact_scene::Site>(node);
    let edges = row.map_or(256, |(site, _)| site.grouped_edges);
    edges & 256 == 0 && edges >> 14 & 3 != 0
}

#[cfg(not(exact_native))]
use layer as template;

/// Whether the node and what is in it have no boxes. The layout gives none to the shapes of an
/// `svg` either, and those are drawn.
fn hidden(s: &Snapshot, node: u32) -> bool {
    s.display_none(node) && whole_vector(s, node).is_none() || in_menu_bar(s, node)
}

/// Whether AppKit shows the button in the menu bar, and so no window does.
#[cfg(all(exact_native, exact_host_appkit))]
fn in_menu_bar(s: &Snapshot, node: u32) -> bool {
    let spec = s
        .row::<exact_scene::MenuCommand>(node)
        .map(|(_, spec)| spec);
    let place = spec.and_then(|spec| {
        let (length, rest) = spec.split_once(':')?;
        rest.get(..length.parse().ok()?)
    });
    place.is_some_and(|place| place.trim() == "status")
}

#[cfg(not(all(exact_native, exact_host_appkit)))]
fn in_menu_bar(_: &Snapshot, _: u32) -> bool {
    false
}

/// What the node shows that is not drawn.
fn effect(s: &Snapshot, part: Part, node: u32) -> Option<&'static str> {
    #[cfg(any(exact_native, exact_box_paint))]
    if s.row::<exact_scene::ForegroundBlur>(node).is_some()
        && s.item(node).is_some_and(|item| !item.children.is_empty())
    {
        return Some("a blur of what is in a box");
    }
    native_effect(s, part, node)
}

/// Only a scene for a native host carries these.
#[cfg(exact_native)]
fn native_effect(s: &Snapshot, part: Part, node: u32) -> Option<&'static str> {
    use exact_scene::*;
    // The view that shows a part moves it.
    let own = part.top == Some(node);
    [
        (
            !own && s
                .row::<KeyframeAnim>(node)
                .is_some_and(|(row, _)| plays(row)),
            "an animation",
        ),
        (
            !own && s.row::<Transform>(node).is_some_and(|(row, _)| moved(row)),
            "a transform",
        ),
    ]
    .into_iter()
    .find_map(|(shown, what)| shown.then_some(what))
}

/// What a box shows of its `backgroundMaterial` where no view has it: a colour that lets what is behind it
/// through, and a thin line around it. A background or a border of its own is drawn instead.
#[cfg(exact_native)]
fn material(s: &Snapshot, node: u32, paint: Option<Paint>) -> Option<Paint> {
    let Some((row, _)) = s.row::<exact_scene::Material>(node) else {
        return paint;
    };
    if roles(s, node).background != 0 {
        return paint;
    }
    let name = (row.material as usize).checked_sub(1);
    let name = name.and_then(|nth| exact_schema::MATERIALS.get(nth));
    let Some(known) = name.and_then(|name| exact_schema::material(name)) else {
        return paint;
    };
    let mut paint = paint.unwrap_or(Paint {
        node,
        ..Paint::default()
    });
    let mut lines = [0x0000_001f, 0xffff_ff2e];
    let backgrounds = [&mut paint.background_light, &mut paint.background_dark];
    let tints = [(row.tint_light, known.light), (row.tint_dark, known.dark)];
    for ((background, (tint, own)), line) in backgrounds.into_iter().zip(tints).zip(&mut lines) {
        let is_tinted = row.tinted != 0 && tint & 255 != 0;
        let fill = if is_tinted {
            tint
        } else {
            u32::from_be_bytes(own)
        };
        match *background & 255 == 0 && fill & 255 != 0 {
            true => *background = fill,
            false => *line = 0,
        }
    }
    if lines != [0; 2] && [paint.top, paint.right, paint.bottom, paint.left] == [0.; 4] {
        let [light, dark] = lines;
        (paint.top, paint.top_light, paint.top_dark) = (0.5, light, dark);
        (paint.right, paint.right_light, paint.right_dark) = (0.5, light, dark);
        (paint.bottom, paint.bottom_light, paint.bottom_dark) = (0.5, light, dark);
        (paint.left, paint.left_light, paint.left_dark) = (0.5, light, dark);
    }
    Some(paint)
}

#[cfg(not(exact_native))]
fn material(_: &Snapshot, _: u32, paint: Option<Paint>) -> Option<Paint> {
    paint
}

#[cfg(any(exact_native, exact_box_paint))]
fn gradients(s: &Snapshot, node: u32) -> Vec<Gradient> {
    let Some((row, _)) = s.row::<exact_scene::LinearGradient>(node) else {
        return vec![];
    };
    gradient_layers(row)
}

/// The layers in paint order, from a scene row or the host's copy with resolved colours.
#[cfg(any(exact_native, exact_box_paint))]
pub fn gradient_layers(row: &exact_scene::LinearGradient) -> Vec<Gradient> {
    let gradient = |form, line, ramps: [&exact_scene::GradientRamp; 2]| Gradient {
        form,
        line,
        stops: ramps.map(|ramp| {
            let stops = ramp.stops.iter().take(ramp.count as usize);
            stops.map(|stop| (stop.at, stop.rgba)).collect()
        }),
    };
    let line = [row.start_x, row.start_y, row.end_x, row.end_y];
    let ramps = [&row.light, &row.dark];
    #[cfg(not(exact_background_layers))]
    return vec![gradient(Form::Linear, line, ramps)];
    #[cfg(exact_background_layers)]
    {
        // The bit of a layer, counted up from the bottom one.
        let form = |layer: usize| {
            let is = |forms: u32| forms >> layer & 1 != 0;
            match (is(row.radial), is(row.conic), is(row.repeating)) {
                (true, ..) => Form::Radial,
                (_, true, _) => Form::Conic,
                (.., true) => Form::Repeating,
                _ => Form::Linear,
            }
        };
        let above = row.above.iter().take(row.above_count as usize);
        let above = above.enumerate().map(|(nth, layer)| {
            let line = [layer.start_x, layer.start_y, layer.end_x, layer.end_y];
            gradient(form(nth + 1), line, [&layer.light, &layer.dark])
        });
        let bottom = gradient(form(0), line, ramps);
        std::iter::once(bottom).chain(above).collect()
    }
}

/// The `drop-shadow()`s of a node.
#[cfg(exact_native)]
pub fn casts(s: &Snapshot, node: u32) -> Vec<Cast> {
    decor(s, node).1
}

/// What a node has beside its colours, and the shadows of all that it shows.
#[cfg(any(exact_native, exact_box_paint))]
fn decor(s: &Snapshot, node: u32) -> (Option<Decor>, Vec<Cast>) {
    let mut decor = Decor {
        gradients: gradients(s, node),
        blur: s
            .row::<exact_scene::ForegroundBlur>(node)
            .map_or(0., |(row, _)| row.radius),
        ..Decor::default()
    };
    let mut casts = vec![];
    let wire = s.row::<exact_scene::BoxShadow>(node);
    let layers = wire.map(|(_, wire)| exact_scene::shadow::decode_base64_wire(wire));
    for layer in layers.and_then(Result::ok).into_iter().flatten() {
        let offset = [layer.offset_x, layer.offset_y];
        let colours = [layer.light_rgba, layer.dark_rgba];
        let cast = Cast {
            offset,
            deviation: layer.blur,
            colours,
        };
        match (layer.glyph, layer.drop) {
            (true, _) => decor.text = Some(cast),
            (_, true) => casts.push(cast),
            _ => decor.shadows.push(Shadow {
                inset: layer.inset,
                offset,
                blur: layer.blur,
                spread: layer.spread,
                colours,
            }),
        }
    }
    ((decor != Decor::default()).then_some(decor), casts)
}

#[cfg(not(any(exact_native, exact_box_paint)))]
fn decor(_: &Snapshot, _: u32) -> (Option<Decor>, Vec<Cast>) {
    (None, vec![])
}

#[cfg(exact_native)]
fn fades(s: &Snapshot) -> bool {
    !s.rows::<exact_scene::Effect>().is_empty()
}

#[cfg(exact_native)]
fn opacity(s: &Snapshot, node: u32) -> Option<f32> {
    let row = s.row::<exact_scene::Effect>(node);
    row.map(|(row, _)| row.opacity)
}

#[cfg(not(exact_native))]
fn fades(_: &Snapshot) -> bool {
    false
}

#[cfg(not(exact_native))]
fn opacity(_: &Snapshot, _: u32) -> Option<f32> {
    None
}

#[cfg(not(exact_native))]
fn native_effect(_: &Snapshot, _: Part, _: u32) -> Option<&'static str> {
    None
}

/// Only the scene of a build whose app has vectors carries these.
#[cfg(exact_vectors)]
fn vector(s: &Snapshot, node: u32, kind: Kind) -> Option<Vector> {
    if kind != Kind::Svg {
        return None;
    }
    let (root, _) = s.row::<exact_scene::VectorPaint>(node)?;
    let mut parts = vec![];
    let mut left = vec![node];
    while let Some(node) = left.pop() {
        let rows = s.row::<exact_scene::VectorPaint>(node);
        parts.extend(rows.map(|(row, shape)| VectorPart {
            node,
            parent: s.parent(node),
            site: row.site,
            current: [row.current, row.light, row.dark],
            fill: [row.fill, row.fill_light, row.fill_dark],
            stroke: [row.stroke, row.stroke_light, row.stroke_dark],
            metrics: [
                row.radius,
                row.stroke_width,
                row.stroke_opacity,
                row.dash_offset,
            ],
            shape: shape.clone(),
        }));
        left.extend(s.item(node)?.children.iter().rev());
    }
    let site = root.site;
    Some(Vector { site, parts })
}

#[cfg(not(exact_vectors))]
fn vector(_: &Snapshot, _: u32, _: Kind) -> Option<Vector> {
    None
}

/// The vector that a part is drawn in.
#[cfg(exact_vectors)]
fn whole_vector(s: &Snapshot, node: u32) -> Option<u32> {
    let kind = |node| s.item(node).and_then(|item| Kind::of(item.node.kind));
    if kind(node) != Some(Kind::SvgPart) {
        return None;
    }
    std::iter::successors(s.parent(node), |&node| s.parent(node))
        .find(|&node| kind(node) == Some(Kind::Svg))
        .filter(|&node| s.row::<exact_scene::VectorPaint>(node).is_some())
}

#[cfg(not(exact_vectors))]
fn whole_vector(_: &Snapshot, _: u32) -> Option<u32> {
    None
}

/// The nearest box around a node that clips it.
fn clipper(s: &Snapshot, part: Part, node: u32) -> Option<u32> {
    let has_insets = has_insets(s);
    if s.rows::<ClipRect>().is_empty() && !has_insets {
        return None;
    }
    let cut = |node| has_insets && inset(s, node, Frame::default()).is_some();
    let clips = |&node: &u32| s.row::<ClipRect>(node).is_some() || cut(node);
    part.around(s, node).find(clips)
}

/// The clippers that `display` names, and those around them.
fn clippers(s: &Snapshot, part: Part, display: &[Drawing]) -> Vec<Clipper> {
    let mut out: Vec<Clipper> = Vec::new();
    let mut known = std::collections::HashSet::new();
    let mut last = None;
    for drawing in display {
        if drawing.within == last {
            continue;
        }
        last = drawing.within;
        let new = std::iter::successors(last, |&node| clipper(s, part, node))
            .take_while(|node| known.insert(*node));
        let start = out.len();
        out.extend(new.filter_map(|node| {
            let frame = s.window_frame(node)?;
            let own = || {
                let (r, _) = s.row::<ClipRect>(node)?;
                Some((frame.0 + r.x, frame.1 + r.y, r.width, r.height))
            };
            Some(Clipper {
                node,
                within: clipper(s, part, node),
                clip: inset(s, node, frame).or_else(own)?,
                content: s
                    .row::<ScrollExtent>(node)
                    .map(|(r, _)| (r.width, r.height)),
            })
        }));
        out[start..].reverse();
    }
    out
}

fn is_text(item: &exact_scene::Item) -> bool {
    item.node.kind == Kind::Text as u32
}

/// Whether a text's letters are in the lines of the text around it. A run in a box of its own keeps its
/// place.
fn is_run(s: &Snapshot, item: &exact_scene::Item) -> bool {
    let is_placed = item.node.width > 0. && item.node.height > 0.;
    is_text(item) && !(is_placed && s.row::<Paint>(item.node.node).is_some())
}

/// Whether a text has a vertical `writing-mode`. UIKit and AppKit show those.
#[cfg(exact_typography)]
fn is_vertical(s: &Snapshot, node: u32) -> bool {
    let style = s.row::<exact_scene::TextStyle>(node);
    style.is_some_and(|(style, _)| style.decoration & 4 != 0)
}

#[cfg(not(exact_typography))]
fn is_vertical(_: &Snapshot, _: u32) -> bool {
    false
}

#[cfg(exact_tier2_text)]
fn has_lines(s: &Snapshot, node: u32) -> bool {
    s.row::<exact_scene::GlyphLines>(node).is_some()
}

#[cfg(not(exact_tier2_text))]
fn has_lines(_: &Snapshot, _: u32) -> bool {
    false
}

// Even an empty text row separates the runs on a control's face.
fn append_text(s: &Snapshot, node: u32, face: &mut Option<String>) {
    if let Some((_, text)) = s.row::<Text>(node) {
        if let Some(out) = face {
            out.push(' ');
            out.push_str(text);
        } else {
            *face = Some(text.clone());
        }
    }
}

fn accessible(s: &Snapshot, node: u32, (x, y): (f32, f32)) -> Result<Accessible, String> {
    let missing =
        || format!("node {node} lacks its role, name or frame; publish the missing scene fact");
    let item = s.item(node).ok_or_else(missing)?;
    let role = s.role(node).ok_or_else(missing)?;
    let name = s.content_name(node).ok_or_else(missing)?;
    let (x, y) = (x + item.node.x, y + item.node.y);
    let mut children = Vec::with_capacity(item.children.len());
    for &child in &item.children {
        children.push(accessible(s, child, (x, y))?);
    }
    Ok(Accessible {
        node,
        role,
        level: s.row::<Heading>(node).map(|(r, _)| r.level),
        platform_name: role == Role::Button && name.is_empty(),
        name,
        frame: (x, y, item.node.width, item.node.height),
        takes_input: s.takes_input(node),
        reachable: !s.inert(node),
        children,
    })
}

fn applied(s: &Snapshot) -> Result<(), String> {
    match s.header.revision {
        0 => Err("no scene revision applied; apply a whole snapshot before reading it".into()),
        _ => Ok(()),
    }
}

/// Accessibility remains readable when drawing needs a fact not yet published.
pub fn read_accessibility(s: &Snapshot) -> Result<Vec<Accessible>, String> {
    applied(s)?;
    let roots = s.roots().iter();
    roots.map(|&root| accessible(s, root, (0., 0.))).collect()
}

fn face_text(s: &Snapshot, node: u32, out: &mut Option<String>) {
    if layer(s, node) || hidden(s, node) {
        return;
    }
    append_text(s, node, out);
    for &child in &s.item(node).unwrap().children {
        face_text(s, child, out);
    }
}

/// Read the applied records at scroll offset zero; live offsets await observations.
pub fn read(s: &Snapshot) -> Result<Read, String> {
    let accessibility = read_accessibility(s)?;
    let read = read_part(s, Part::default())?;
    let unplaced = |it: &&Drawing| {
        it.drawn_by_role.is_none()
            && it.text.as_ref().is_some_and(|text| !text.is_empty())
            && (it.rectangle.2 <= 0. || it.rectangle.3 <= 0.)
    };
    if let Some(Drawing { node, .. }) = read.display.iter().find(unplaced) {
        return Err(format!(
            "text node {node} has an empty frame; publish text placement before drawing it"
        ));
    }
    Ok(Read {
        accessibility,
        ..read
    })
}

/// Reads what one part of the scene draws, without the accessibility tree. Places are those in the
/// whole scene. A top that another entry of the navigation covers is read too, because its view can
/// show it. A text may be without a place, as the title is that a navigation bar shows.
pub fn read_part(s: &Snapshot, part: Part) -> Result<Read, String> {
    applied(s)?;
    let mut acc = Accum {
        part,
        ..Accum::default()
    };
    if part.pages_under {
        let entries = s.rows::<exact_scene::Entry>().values().map(|(row, _)| row);
        for page in entries.filter(|row| part.apart.contains(&row.node)) {
            let around = std::iter::successors(Some(page.node), |&node| s.parent(node));
            acc.under
                .extend(around.take_while(|node| *node != page.outlet));
        }
    }
    match part.top {
        None => {
            acc.display.reserve(s.node_count());
            for &root in s.roots() {
                acc.read(s, root, Inside::default())?;
            }
        }
        Some(top) => {
            s.item(top).ok_or("the scene has no such part")?;
            let around = s.parent(top).and_then(|node| s.window_frame(node));
            let within = Inside {
                place: around.map_or((0., 0.), |(x, y, ..)| (x, y)),
                clip: s.scroll_clip(top),
                paragraph: std::iter::successors(s.parent(top), |&node| s.parent(node))
                    .take_while(|&node| s.item(node).is_some_and(is_text))
                    .find(|&node| has_lines(s, node)),
                ..Inside::default()
            };
            acc.read(s, top, within)?;
        }
    }
    #[cfg(exact_tier2_text)]
    if let Some((node, why)) = acc.bad_glyphs {
        return Err(format!(
            "text node {node} has unreadable glyph lines: {why}"
        ));
    }
    Ok(Read {
        revision: s.header.revision,
        accessibility: Vec::new(),
        clippers: clippers(s, part, &acc.display),
        display: acc.display,
        covered: acc.covered,
        layers: acc.layers,
        hidden: acc.hidden,
        owned: acc.owned,
    })
}

#[inline]
fn push_u32(out: &mut String, mut n: u32) {
    let mut buf = [0u8; 10];
    let mut i = 10;
    while {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        n != 0
    } {}
    out.push_str(std::str::from_utf8(&buf[i..]).expect("ascii"));
}

#[inline]
fn push_frame(out: &mut String, (x, y, w, h): Frame) {
    out.push('(');
    for (idx, v) in [x, y, w, h].into_iter().enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        if v.is_sign_positive() && v.fract() == 0.0 && v < 1_000_000.0 {
            push_u32(out, v as u32);
            out.push_str(".0");
        } else {
            write!(out, "{v:?}").unwrap();
        }
    }
    out.push(')');
}

#[inline]
fn push_quoted(out: &mut String, s: &str) {
    if s.bytes()
        .all(|b| (0x20..=0x7e).contains(&b) && !matches!(b, b'"' | b'\\' | b'\''))
    {
        out.push('"');
        out.push_str(s);
        out.push('"');
    } else {
        write!(out, "{s:?}").unwrap();
    }
}

fn push_opt<T: std::fmt::Debug>(out: &mut String, label: &str, v: &Option<T>) {
    let _ = match v {
        Some(x) => write!(out, "{label}Some({x:?})"),
        None => write!(out, "{label}None"),
    };
}

impl Read {
    /// Stable text of roles, names, window bounds, gates and the child relation.
    pub fn accessibility_text(&self) -> String {
        fn write_nodes(out: &mut String, nodes: &[Accessible], depth: usize) {
            for n in nodes {
                for _ in 0..depth {
                    out.push_str("  ");
                }
                push_u32(out, n.node);
                write!(out, " {:?} ", n.role).unwrap();
                push_quoted(out, &n.name);
                out.push(' ');
                push_frame(out, n.frame);
                out.push_str(match (n.takes_input, n.reachable) {
                    (true, true) => " input=true reachable=true\n",
                    (true, false) => " input=true reachable=false\n",
                    (false, true) => " input=false reachable=true\n",
                    (false, false) => " input=false reachable=false\n",
                });
                if let Some(level) = n.level {
                    writeln!(out, "{:width$}level={level}", "", width = depth * 2 + 2).unwrap();
                }
                if n.platform_name {
                    writeln!(out, "{:width$}name=platform", "", width = depth * 2 + 2).unwrap();
                }
                write_nodes(out, &n.children, depth + 1);
            }
        }
        let total = self.display.len() + self.owned.len() + self.covered.len();
        let mut out =
            String::with_capacity(total.max(self.accessibility.len()).saturating_mul(112));
        write_nodes(&mut out, &self.accessibility, 0);
        out
    }

    /// Stable text, one node per line in paint order.
    pub fn display_text(&self) -> String {
        let cap = self.display.len().saturating_mul(160)
            + self.covered.len().saturating_mul(8)
            + self.owned.len().saturating_mul(14);
        let mut out = String::with_capacity(cap);
        for d in &self.display {
            push_u32(&mut out, d.node);
            out.push(' ');
            push_frame(&mut out, d.rectangle);
            push_opt(&mut out, " paint=", &d.paint);
            out.push_str(" patterns=");
            push_u32(&mut out, d.patterns);
            if let Some(decor) = &d.decor {
                write!(out, " decor={decor:?}").unwrap();
            }
            if let Some(t) = &d.text {
                out.push_str(" text=Some(");
                push_quoted(&mut out, t);
                out.push(')');
            } else {
                out.push_str(" text=None");
            }
            if let Some(glyphs) = &d.glyphs {
                write!(out, " lines={}", glyphs.lines.len()).unwrap();
            }
            push_opt(&mut out, " font=", &d.font);
            push_opt(&mut out, " colour=", &d.colour);
            if d.roles != Roles::default() {
                write!(out, " roles={:?}", d.roles).unwrap();
            }
            let inks = d.decor.as_deref().map_or(&[][..], |decor| &decor.inks);
            if !inks.is_empty() {
                write!(out, " inks={inks:?}").unwrap();
            }
            if let Some(figure) = &d.figure {
                write!(out, " figure={figure:?}").unwrap();
            }
            push_opt(&mut out, " role=", &d.drawn_by_role);
            if let Some(faded) = &d.faded {
                write!(out, " faded={faded:?}").unwrap();
            }
            match d.clip {
                Clip::Unclipped => out.push_str(" clip=Unclipped\n"),
                Clip::Unspecified => out.push_str(" clip=Unspecified\n"),
                Clip::Rectangle(r) => {
                    out.push_str(" clip=Rectangle(");
                    push_frame(&mut out, r);
                    out.push_str(")\n");
                }
            }
        }
        if !self.covered.is_empty() {
            writeln!(out, "covered={:?}", self.covered).unwrap();
        }
        if !self.layers.is_empty() {
            writeln!(out, "layers={:?}", self.layers).unwrap();
        }
        if !self.hidden.is_empty() {
            writeln!(out, "hidden={:?}", self.hidden).unwrap();
        }
        if !self.owned.is_empty() {
            writeln!(out, "owned={:?}", self.owned).unwrap();
        }
        out
    }

    /// A rasterizer must not mistake an unspecified clip for no clip.
    pub fn require_clips(&self) -> Result<(), String> {
        if self.display.iter().any(|d| d.clip == Clip::Unspecified) {
            Err(
                "clip facts are unspecified; publish clip and spatial records before rasterizing"
                    .into(),
            )
        } else {
            Ok(())
        }
    }
}
