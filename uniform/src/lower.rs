use crate::{
    Border, Change, Colours, Gradient, LetterKey, Lettered, Letters, Look, Manner, Other, Outline,
    Pictures, QuickMap, Shade, Shadow, To, Use, Vectors, Wash,
    border::Pattern,
    picture::{Enlarged, Fit, RasterKey},
    rules::{LINE_THROUGH, Place, UNDERLINE, rules},
    run_boxes::run_boxes,
    runs,
    wash::wash,
};
use exact_painted::{
    APART, Clip, Clipper, Drawing, FRAMED, Faded, Figure, Form, LineInk, POSED, SYMBOL, VectorPart,
};
use exact_scene::{
    Paint,
    exgl::{ExglDocument, ExglRun},
};
use exact_uniform_text::{Face, GlyphKey};
use std::{ops::Range, sync::Arc};

/// Which of the scene's two colour columns is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Light,
    Dark,
}

/// The colour of a text that has none of its own, in the scene's light and dark column.
pub(crate) const INK: [u32; 2] = [0x000000ff, 0xffffffff];

/// The horizontal and vertical radii of a box's corners, each in the order top-left,
/// top-right, bottom-right, bottom-left. Those of continuous corners are negative.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Corners {
    pub x: [f32; 4],
    pub y: [f32; 4],
}

impl Corners {
    /// The same with circles or ellipses, which continuous corners stand in from by at most 1.7 % of the radius.
    pub fn round(self) -> Self {
        Self {
            x: self.x.map(f32::abs),
            y: self.y.map(f32::abs),
        }
    }

    /// How far from each corner its curve goes along the sides, as `page.wgsl` has it.
    pub(crate) fn reaches(self) -> Self {
        let reach = |radius: f32| radius.max(radius * -1.5);
        Self {
            x: self.x.map(reach),
            y: self.y.map(reach),
        }
    }
}

/// A box with rounded corners: its left, top, right and bottom edges in device pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shape {
    pub edges: [f32; 4],
    pub corners: Corners,
}

/// One fill: `outer` less `hole`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quad {
    pub outer: Shape,
    /// The padding box when the fill is a border. Empty for a background.
    pub hole: Shape,
    /// The index of its group in the page.
    pub group: u32,
    /// Red, green, blue and alpha, not premultiplied.
    pub colour: [u8; 4],
}

/// One glyph, with its origin on a whole device pixel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    pub key: GlyphKey,
    /// Where the pen stands on the baseline, right and down.
    pub origin: [i32; 2],
    /// The index of its group in the page.
    pub group: u32,
    /// Red, green, blue and alpha, not premultiplied.
    pub colour: [u8; 4],
}

/// One fill or stroke of a vector.
#[derive(Clone, Debug, PartialEq)]
pub struct Outlined {
    pub outline: Arc<Outline>,
    /// The device pixel that the outline's own positions are from.
    pub origin: [i32; 2],
    /// The index of its group in the page.
    pub group: u32,
    /// Red, green, blue and alpha, not premultiplied.
    pub colour: [u8; 4],
}

/// One picture in its box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Image {
    pub key: RasterKey,
    /// How the shader enlarges the raster to the shape's pixels. None if it has those.
    pub enlarged: Option<Enlarged>,
    /// Red, green, blue and alpha, not premultiplied, of what is drawn where the picture is. The key is
    /// then that of a mask. None for the picture's own colours.
    pub tint: Option<[u8; 4]>,
    /// The first pixel is the one that holds the top left corner.
    pub shape: Shape,
    /// The index of its group in the page.
    pub group: u32,
}

/// One thing drawn. Nearly all of a page's are glyphs, so what is larger than one is in a table
/// of the [`Page`], and its place there is here.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Quad(u32),
    Glyph(Glyph),
    Outlined(Outlined),
    Image(u32),
    Gradient(u32),
    Shadow(u32),
    /// Whose sides are not all alike, or not in some state, or not solid.
    Border(u32),
    /// The shadow of a text or of what is in a box, which can be several masks.
    Shade(u32),
    /// All of a text, kept from one page to the next.
    Letters(u32),
}

impl Item {
    #[inline]
    pub(crate) fn letter(&self) -> Option<&Glyph> {
        match self {
            Self::Glyph(glyph) => Some(glyph),
            _ => None,
        }
    }
}

/// What moves together under one clip (LLP 1172.023.007 D6). Positions are those of a page
/// that is not scrolled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Group {
    /// The node whose content this is, or 0 for the page's own.
    pub node: u32,
    /// The index of the group that the clip moves with.
    pub within: usize,
    pub clip: [f32; 4],
    /// Those of the clip.
    pub corners: Corners,
    /// Whether the content moves in the clip.
    pub scrolls: bool,
}

impl Group {
    /// The page's own content, which is the first group of every page.
    pub(crate) const PAGE: Self = Self {
        node: 0,
        within: 0,
        clip: UNCLIPPED,
        corners: Corners {
            x: [0.; 4],
            y: [0.; 4],
        },
        scrolls: false,
    };

    /// Its clip with the corners of that.
    pub(crate) fn shape(&self) -> Shape {
        Shape {
            edges: self.clip,
            corners: self.corners,
        }
    }
}

/// Everything a page draws, in paint order, in device pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub items: Vec<Item>,
    pub quads: Vec<Quad>,
    pub images: Vec<Image>,
    pub gradients: Vec<Gradient>,
    pub shadows: Vec<Shadow>,
    pub borders: Vec<Border>,
    pub shades: Vec<Shade>,
    pub texts: Vec<Lettered>,
    /// What the pictures show that the renderer makes by itself.
    pub washes: Vec<Wash>,
    /// The page's own group, then each group after the one it is within.
    pub groups: Vec<Group>,
    /// Each after the one it is in, and otherwise in paint order.
    pub fades: Vec<Fade>,
    /// The parts of the page that views of their own show, in paint order.
    pub apart: Vec<Apart>,
    /// The boxes that a transform turns, scales or moves, in paint order. Each is a page of its own.
    pub posed: Vec<Posed>,
    /// The pictures that are not drawn, as the host did not have them.
    pub lacks: Vec<Lack>,
    /// What is otherwise while an element is in a state. What changes its colour is in `items` even where
    /// it is clear at rest, and what changes its opacity is in `fades` even where that is whole.
    pub changes: Vec<Change>,
}

/// Puts `it` at the end of `table`, and gives its place there.
fn keep<T>(table: &mut Vec<T>, it: T) -> u32 {
    table.push(it);
    table.len() as u32 - 1
}

impl Page {
    pub fn push_quad(&mut self, quad: Quad) {
        let nth = keep(&mut self.quads, quad);
        self.items.push(Item::Quad(nth));
    }

    /// Adds an outline of any size.
    pub(crate) fn push_pieces(
        &mut self,
        outline: Outline,
        origin: [i32; 2],
        group: u32,
        colour: [u8; 4],
    ) {
        let pieces = outline.pieces().into_iter().map(|outline| {
            Item::Outlined(Outlined {
                outline: Arc::new(outline),
                origin,
                group,
                colour,
            })
        });
        self.items.extend(pieces);
    }

    pub fn push_image(&mut self, image: Image) {
        let nth = keep(&mut self.images, image);
        self.items.push(Item::Image(nth));
    }

    pub fn push_gradient(&mut self, gradient: Gradient) {
        let nth = keep(&mut self.gradients, gradient);
        self.items.push(Item::Gradient(nth));
    }

    pub fn push_shadow(&mut self, shadow: Shadow) {
        let nth = keep(&mut self.shadows, shadow);
        self.items.push(Item::Shadow(nth));
    }

    pub fn push_border(&mut self, border: Border) {
        let nth = keep(&mut self.borders, border);
        self.items.push(Item::Border(nth));
    }

    fn push_posed(&mut self, node: u32, group: u32) {
        let image = self.images.len();
        self.posed.push(Posed { node, image });
        self.push_image(Image {
            key: RasterKey::whole(0, [1; 2]),
            enlarged: None,
            tint: None,
            shape: Shape::default(),
            group,
        });
    }

    /// A page that shows only a box with a page of its own, at an opacity.
    pub fn of_posed(node: u32, opacity: f32) -> Self {
        let mut page = Self {
            groups: vec![Group::PAGE],
            ..Self::default()
        };
        page.push_posed(node, 0);
        page.fades.push(Fade {
            items: 0..1,
            opacity: crate::looks::byte(opacity),
            group: 0,
        });
        page.settled()
    }

    /// Has the box `nth` of [`Self::posed`] show a picture at a pixel of the page, or nothing. Says
    /// whether it did not show that before.
    pub fn set_posed(&mut self, nth: usize, shown: Option<(RasterKey, [i32; 2])>) -> bool {
        let image = &mut self.images[self.posed[nth].image];
        let mut new = Image {
            shape: Shape::default(),
            ..*image
        };
        if let Some((key, [left, top])) = shown {
            let [right, bottom] = [left + key.size[0] as i32, top + key.size[1] as i32];
            new.shape.edges = [left, top, right, bottom].map(|edge| edge as f32);
            new.key = key;
        }
        std::mem::replace(image, new) != new
    }

    pub(crate) fn push_shade(&mut self, shade: Shade) {
        let nth = keep(&mut self.shades, shade);
        self.items.push(Item::Shade(nth));
    }

    pub(crate) fn push_letters(&mut self, letters: Arc<Letters>, group: u32) {
        let nth = keep(&mut self.texts, Lettered { letters, group });
        self.items.push(Item::Letters(nth));
    }

    /// The index of the group that an item is in.
    pub(crate) fn group_of(&self, item: &Item) -> u32 {
        match item {
            Item::Quad(index) => self.quads[*index as usize].group,
            Item::Glyph(glyph) => glyph.group,
            Item::Outlined(outlined) => outlined.group,
            Item::Image(index) => self.images[*index as usize].group,
            Item::Gradient(index) => self.gradients[*index as usize].group,
            Item::Shadow(index) => self.shadows[*index as usize].group,
            Item::Border(index) => self.borders[*index as usize].group,
            Item::Shade(index) => self.shades[*index as usize].group,
            Item::Letters(index) => self.texts[*index as usize].group,
        }
    }

    /// How long `items` and each table are.
    fn lengths(&self) -> [usize; 9] {
        [
            self.items.len(),
            self.quads.len(),
            self.images.len(),
            self.gradients.len(),
            self.shadows.len(),
            self.borders.len(),
            self.shades.len(),
            self.washes.len(),
            self.texts.len(),
        ]
    }

    /// Takes out what was added since they were so long.
    fn shorten(
        &mut self,
        [
            items,
            quads,
            images,
            gradients,
            shadows,
            borders,
            shades,
            washes,
            texts,
        ]: [usize; 9],
    ) {
        self.items.truncate(items);
        self.quads.truncate(quads);
        self.images.truncate(images);
        self.gradients.truncate(gradients);
        self.shadows.truncate(shadows);
        self.borders.truncate(borders);
        self.shades.truncate(shades);
        self.washes.truncate(washes);
        self.texts.truncate(texts);
    }
}

/// Where a picture belongs that the host did not have when the page was lowered.
#[derive(Clone, Debug, PartialEq)]
pub struct Lack {
    pub source: String,
    pub edges: [f32; 4],
    /// The index of the group that it is in.
    pub group: usize,
}

/// A part of the page that a view of its own shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Apart {
    pub node: u32,
    /// How many items are under that view. The others are over it.
    pub over: usize,
    /// The index of the group that it is in.
    pub group: usize,
    /// The left, top, right and bottom of its box, in device pixels.
    pub edges: [f32; 4],
}

/// A box that the page shows as a picture of a page of its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Posed {
    pub node: u32,
    /// Its place in [`Page::images`]. That image is empty until [`Page::set_posed`] says what it shows.
    pub image: usize,
}

/// Items that are put together before an opacity applies to them.
#[derive(Clone, Debug, PartialEq)]
pub struct Fade {
    pub items: Range<usize>,
    pub opacity: u8,
    /// The index of the group that the translucent box is in.
    pub group: u32,
}

/// Each group's offset and clip when `scrolled` gives how far, in device pixels, a node's
/// content has moved right and down.
pub(crate) fn placed(groups: &[Group], scrolled: impl Fn(u32) -> [i32; 2]) -> Vec<Placed> {
    let base = Placed {
        offset: [0.; 2],
        clip: UNCLIPPED,
        edges: UNCLIPPED,
        round: 0,
        next: 0,
    };
    placed_in(groups, base, scrolled)
}

/// The same for a page that is placed itself.
pub(crate) fn placed_in(
    groups: &[Group],
    base: Placed,
    scrolled: impl Fn(u32) -> [i32; 2],
) -> Vec<Placed> {
    let mut out: Vec<Placed> = Vec::with_capacity(groups.len());
    for group in groups {
        let around = out.get(group.within).copied().unwrap_or(base);
        let [x, y] = around.offset;
        let edges: [f32; 4] = std::array::from_fn(|i| group.clip[i] + [x, y][i % 2]);
        let rounded = group.corners != Corners::default();
        let moved = scrolled(group.node).map(|by| by as f32);
        out.push(Placed {
            offset: [x + moved[0], y + moved[1]],
            // A rounded box cuts by itself what is in the pixels of its edges.
            clip: std::array::from_fn(|i| match (i, rounded) {
                (0 | 1, true) => edges[i].floor().max(around.clip[i]),
                (0 | 1, false) => edges[i].max(around.clip[i]),
                (_, true) => edges[i].ceil().min(around.clip[i]),
                (_, false) => edges[i].min(around.clip[i]),
            }),
            edges,
            round: if rounded { out.len() } else { around.round },
            next: around.round,
        });
    }
    out
}

/// Where a page is that is moved, and that shows only in `clip`.
pub(crate) fn base(at: [i32; 2], clip: [i32; 4]) -> Placed {
    Placed {
        offset: at.map(|by| by as f32),
        clip: clip.map(|edge| edge as f32),
        edges: UNCLIPPED,
        round: 0,
        next: 0,
    }
}

/// Where a group is drawn: added to each position in it, and the clip on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placed {
    pub offset: [f32; 2],
    pub clip: [f32; 4],
    /// The edges of its own clip alone.
    pub edges: [f32; 4],
    /// The index of the nearest group with a rounded clip, this one or around it, or 0.
    pub round: usize,
    /// That of the nearest one around this.
    pub next: usize,
}

impl Placed {
    /// How far a box in the group is from the screen and from the clip, in parts of the screen.
    pub(crate) fn away(&self, edges: [f32; 4], screen: [f32; 2]) -> f32 {
        let axis = |axis: usize| {
            let start = edges[axis] + self.offset[axis];
            let end = edges[axis + 2] + self.offset[axis];
            let gap = |from: f32, to: f32| (from - end).max(start - to).max(0.);
            gap(0., screen[axis]).max(gap(self.clip[axis], self.clip[axis + 2])) / screen[axis]
        };
        axis(0).max(axis(1))
    }
}

/// The tallest font whose glyphs are kept from page to page, in device pixels.
const TALLEST: f32 = 512.;

/// The widest and tallest raster of a picture, in device pixels. A larger one has several. A tinted one's
/// sides are in one number of 24 bits.
pub(crate) const WIDEST: u32 = 4095;

/// Clips nothing. Finite, so that arithmetic on it is defined on every GPU.
pub(crate) const UNCLIPPED: [f32; 4] = [-16_777_216., -16_777_216., 16_777_216., 16_777_216.];

/// A position in device pixels, to a 256th of one. At 2.75 of them a point a box that is as wide as
/// the screen is otherwise a hair narrower, and does not cover it.
fn on_device(position: f32, scale: f32) -> f32 {
    (position * scale * 256.).round() / 256.
}

impl Shape {
    /// The scene's box in device pixels. Radii that overlap are reduced together
    /// (CSS Backgrounds 3 §5.5).
    fn border_box((x, y, w, h): exact_painted::Frame, p: &Paint, scale: f32) -> Self {
        let mut corners = Corners {
            x: [
                p.top_left_x,
                p.top_right_x,
                p.bottom_right_x,
                p.bottom_left_x,
            ],
            y: [
                p.top_left_y,
                p.top_right_y,
                p.bottom_right_y,
                p.bottom_left_y,
            ],
        };
        let Corners { x: rx, y: ry } = corners.round();
        let fit = [
            (w, rx[0] + rx[1]),
            (w, rx[3] + rx[2]),
            (h, ry[0] + ry[3]),
            (h, ry[1] + ry[2]),
        ]
        .into_iter()
        .filter(|(side, radii)| radii > side)
        .fold(1f32, |fit, (side, radii)| fit.min(side / radii));
        for radius in corners.x.iter_mut().chain(&mut corners.y) {
            *radius *= fit * scale;
        }
        Self {
            edges: [x, y, x + w, y + h].map(|edge| on_device(edge, scale)),
            corners,
        }
    }

    /// The box inside borders of these widths (top, right, bottom, left): each radius less
    /// the width beside it (CSS Backgrounds 3 §5.2).
    fn inset(self, [top, right, bottom, left]: [f32; 4]) -> Self {
        let less = |radii: [f32; 4], widths: [f32; 4]| {
            std::array::from_fn(|i| (radii[i].abs() - widths[i]).max(0.).copysign(radii[i]))
        };
        let [l, t, r, b] = self.edges;
        let (l, t) = (l + left, t + top);
        Self {
            edges: [l, t, (r - right).max(l), (b - bottom).max(t)],
            corners: Corners {
                x: less(self.corners.x, [left, right, right, left]),
                y: less(self.corners.y, [top, top, bottom, bottom]),
            },
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        let [l, t, r, b] = self.edges;
        r <= l || b <= t
    }
}

/// As `at.floor() as i32`, without the function that `f32::floor` calls on x86-64.
fn floor(at: f32) -> i32 {
    (at as i32).saturating_sub(i32::from(at as i32 as f32 > at))
}

/// The glyphs of a text whose box has its top left corner at `corner`, in points. A glyph
/// stands on a quarter of a device pixel across and a whole one down, so that a line's letters
/// keep their spacing and share a sharp baseline. `own` is what the lines of some words look like. `inks`
/// gets the items whose run has no colour of its own. With an `around`, it is a line of that width around
/// each letter in place of the text.
#[expect(
    clippy::too_many_arguments,
    reason = "each is one fact of the text or of the page"
)]
fn glyphs(
    text: &ExglDocument,
    corner: [f32; 2],
    scale: f32,
    group: u32,
    colour: impl Fn(&ExglRun) -> u32,
    own: (&[LineInk], Scheme),
    around: Option<f32>,
    pictures: &Pictures,
    out: &mut Page,
    mut inks: impl FnMut(Range<usize>),
) -> Result<(), String> {
    for run in text.lines.iter().flat_map(|line| &line.runs) {
        let face = Face::of(run.face_index);
        if let Some(absent) = face.absent() {
            return Err(format!("text {absent}"));
        }
        if run.decorations & !(UNDERLINE | LINE_THROUGH) != 0 {
            return Err("text with a line of another kind".into());
        }
        let is_large = f32::from_bits(run.size_bits) * scale > TALLEST;
        let drawn = |outline: Outline| match around {
            Some(width) => outline.around(width),
            None => outline,
        };
        let colour = colour(run).to_be_bytes();
        let letters = out.items.len();
        for glyph in &run.glyphs {
            if glyph.gid == 0 && face.platform().is_none() {
                let missing = text.source_text[glyph.source_start as usize..]
                    .chars()
                    .next();
                match missing.filter(|ch| !ch.is_whitespace() && !ch.is_control()) {
                    Some(ch) => return Err(format!("{ch:?}, which its font does not hold,")),
                    None => continue,
                }
            }
            let quarters = floor((corner[0] + glyph.x) * scale * 4. + 0.5);
            let baseline = floor((corner[1] + glyph.y) * scale + 0.5);
            let key = GlyphKey {
                face,
                glyph: glyph.gid,
                size: run.size_bits,
                scale: scale.to_bits(),
                quarter: quarters.rem_euclid(4) as u8,
            };
            let origin = [quarters.div_euclid(4), baseline];
            if face.platform().is_some() {
                let named = LetterKey {
                    face: run.face_index,
                    size: run.size_bits,
                    glyph: glyph.gid,
                };
                let letter = pictures
                    .find_letter(&named)
                    .ok_or("text in a font that the host did not give")?;
                match letter.item(key, origin, group, colour) {
                    Some(crate::letter::Lowered::Outlined(it)) if is_large || around.is_some() => {
                        let outline = drawn(Arc::unwrap_or_clone(it.outline));
                        out.push_pieces(outline, origin, group, colour);
                    }
                    Some(crate::letter::Lowered::Outlined(it)) => {
                        out.items.push(Item::Outlined(it));
                    }
                    // A picture has no line around it.
                    Some(crate::letter::Lowered::Image(it)) if around.is_none() => {
                        out.push_image(it)
                    }
                    _ => {}
                }
                continue;
            }
            if is_large || around.is_some() {
                out.push_pieces(drawn(Outline::glyph(&key)), origin, group, colour);
                continue;
            }
            out.items.push(Item::Glyph(Glyph {
                key,
                origin,
                group,
                colour,
            }));
        }
        if around.is_some() {
            continue;
        }
        let place = Place {
            corner,
            scale,
            group,
            colour,
        };
        let rules = rules(run, &out.items[letters..], place, own);
        let quads = &mut out.quads;
        let under = rules.under.into_iter();
        let under = under.map(|rule| Item::Quad(keep(quads, rule)));
        out.items.splice(letters..letters, under);
        rules.over.into_iter().for_each(|rule| out.push_quad(rule));
        if run.color_rgba == 0 {
            let [under, over] = rules.own;
            inks(letters + under..out.items.len() - over);
        }
    }
    Ok(())
}

/// What a display list draws, in paint order, at `scale` device pixels a point.
///
/// Refuses, by node, what this renderer does not draw yet, so that no page is drawn with a
/// part silently missing.
pub fn lower(
    list: &[Drawing],
    clippers: &[Clipper],
    pictures: &Pictures,
    vectors: &Vectors,
    scheme: Scheme,
    scale: f32,
) -> Result<Page, String> {
    let manner = Manner {
        scheme,
        scale,
        by: [0.; 2],
        looks: &[],
        lines: &[],
        colours: Colours::default(),
    };
    let (page, refused) = lower_some(list, clippers, pictures, vectors, manner, false);
    refused.into_iter().next().map_or(Ok(page), Err)
}

/// A node around what is drawn now that fades it or casts a shadow of it.
struct Open<'a> {
    of: &'a Faded,
    /// Its place in the fades, if it has one.
    fade: Option<usize>,
    /// The first item of its shadows. What is in the node is after them.
    casts: usize,
}

/// As [`lower`], without the drawings that it refuses, and with why it refused each of them. When
/// `skip_host` is set, controls and host views are left out silently.
pub(crate) fn lower_some(
    list: &[Drawing],
    clippers: &[Clipper],
    pictures: &Pictures,
    vectors: &Vectors,
    manner: Manner,
    skip_host: bool,
) -> (Page, Vec<String>) {
    let Manner {
        scale, by, looks, ..
    } = manner;
    runs::begin();
    let mut groups = vec![Group::PAGE];
    // The scene gives a clip's edges. Its corners are those inside the box's border.
    let corners = |drawing: &Drawing| {
        // What cuts a box itself leaves a rectangle of it, without the box's corners.
        if skip_host && drawing.has_own_view() || drawing.within == Some(drawing.node) {
            return None;
        }
        let paint = drawing.paint.as_ref()?;
        let corners = padding_box(shifted(drawing.rectangle, by), paint, scale).corners;
        (corners != Corners::default()).then_some((drawing.node, corners))
    };
    let corners: QuickMap<u32, Corners> = match clippers {
        [] => Default::default(),
        _ => list.iter().filter_map(corners).collect(),
    };
    let mut indices = QuickMap::default();
    for clipper in clippers {
        let within = clipper.within.map_or(0, |node| indices[&node]);
        indices.insert(clipper.node, groups.len());
        let (x, y, w, h) = clipper.clip;
        let mut clip = [x, y, x + w, y + h].map(|edge| on_device(edge, scale));
        let corners = corners.get(&clipper.node).copied().unwrap_or_default();
        let scrolls = clipper.content.is_some();
        // A window system cuts a layer at whole pixels.
        if scrolls || corners == Corners::default() {
            clip = clip.map(f32::round);
        }
        groups.push(Group {
            node: clipper.node,
            within,
            clip,
            corners,
            scrolls,
        });
    }
    // Most items are letters. A list that grows to their number leaves its smaller memory behind,
    // which an allocator can keep.
    let letters = |drawing: &Drawing| {
        let lines = drawing.glyphs.iter().flat_map(|text| &text.lines);
        let runs = lines.flat_map(|line| &line.runs);
        runs.map(|run| run.glyphs.len()).sum::<usize>()
    };
    let mut out = Page {
        items: Vec::with_capacity(list.iter().map(|drawing| 1 + letters(drawing)).sum()),
        ..Page::default()
    };
    let mut fades: Vec<Fade> = vec![];
    let (mut apart, mut lacks, mut refused) = (vec![], vec![], vec![]);
    let mut changes: Vec<Change> = vec![];
    let close = |ended: Open, groups: &[Group], out: &mut Page, fades: &mut [Fade]| {
        if let Some(fade) = ended.fade {
            fades[fade].items.end = out.items.len();
        }
        let of = ended.of;
        let group = of.within.map_or(0, |node| indices[&node]);
        let around = (groups, &*fades, group);
        crate::shade::cast_content(out, ended.casts, of, around, manner);
    };
    // The outermost first.
    let mut open: Vec<Open> = vec![];
    for drawing in list {
        if skip_host && drawing.has_own_view() {
            continue;
        }
        let mut around: Vec<_> =
            std::iter::successors(drawing.faded.as_deref(), |faded| faded.around.as_deref())
                .collect();
        around.reverse();
        let kept = open.iter().zip(&around);
        let kept = kept.take_while(|(open, faded)| open.of.node == faded.node);
        let kept = kept.count();
        for ended in open.drain(kept..).rev() {
            close(ended, &groups, &mut out, &mut fades);
        }
        let opacity = crate::looks::byte;
        for faded in &around[kept..] {
            let changed = changes.len();
            for (look, to) in looks_of(looks, faded.node).filter_map(Look::opacity) {
                changes.push(look.changes(To::Opacity(fades.len(), opacity(to))));
            }
            // What only casts a shadow is drawn where it is.
            let fades_it = faded.opacity < 1. || changes.len() > changed || faded.casts.is_empty();
            let casts = out.items.len();
            open.push(Open {
                of: *faded,
                fade: fades_it.then_some(fades.len()),
                casts,
            });
            if fades_it {
                fades.push(Fade {
                    items: casts..casts,
                    opacity: opacity(faded.opacity),
                    group: faded.within.map_or(0, |node| indices[&node]) as u32,
                });
            }
            faded
                .casts
                .iter()
                .for_each(|_| out.push_shade(Shade::default()));
        }
        let gone = |faded: &&Faded| {
            let mut looks = looks_of(looks, faded.node).filter_map(Look::opacity);
            opacity(faded.opacity) == 0 && looks.all(|(_, to)| opacity(to) == 0)
        };
        if around.iter().any(gone) {
            continue;
        }
        let group = drawing.within.map_or(0, |node| indices[&node]);
        if drawing.unread == Some(APART) {
            // What fades together is put together in one place.
            let mut fading = open.iter().filter_map(|open| open.fade);
            if fading.all(|fade| fades[fade].opacity == 255) {
                let (x, y, width, height) = shifted(drawing.rectangle, by);
                apart.push(Apart {
                    node: drawing.node,
                    over: out.items.len(),
                    group,
                    edges: [x, y, x + width, y + height].map(|edge| edge * scale),
                });
            }
            continue;
        }
        if drawing.unread == Some(POSED) {
            out.push_posed(drawing.node, group as u32);
            continue;
        }
        let before = (out.lengths(), lacks.len(), changes.len(), fades.len());
        let look = (pictures, vectors, manner);
        let look = (look, skip_host);
        let to = (&mut out, &mut lacks, &mut changes, &mut fades);
        let mut drawn = match manner.colours.shown(drawing) {
            Ok(None) => draw(drawing, look, group as u32, to),
            Ok(Some(drawing)) => draw(&drawing, look, group as u32, to),
            Err(what) => Err(what.into()),
        };
        let deviation = drawing.decor.as_deref().map_or(0., |decor| decor.blur) * scale;
        if deviation > 0. && drawn.is_ok() {
            // Its colours are those at rest.
            changes.truncate(before.2);
            let is_image = matches!(drawing.figure.as_deref(), Some(Figure::Picture(_)));
            drawn = match fades.len() == before.3 {
                true => crate::shade::soften(&mut out, before.0[0], deviation.into(), is_image),
                false => Err("a blur of an svg".into()),
            };
        }
        if let Err(what) = drawn {
            out.shorten(before.0);
            lacks.truncate(before.1);
            changes.truncate(before.2);
            fades.truncate(before.3);
            refused.push(format!(
                "node {}: the uniform renderer does not draw {what} yet; \
                 fix: draw this page with the platform's renderer",
                drawing.node
            ));
        } else if drawing.unread == Some(FRAMED) {
            let paint = drawing.paint.unwrap_or_default();
            let inner = padding_box(shifted(drawing.rectangle, by), &paint, scale);
            apart.push(Apart {
                node: drawing.node,
                over: out.items.len(),
                group: groups.len(),
                edges: inner.edges,
            });
            groups.push(Group {
                node: drawing.node,
                within: group,
                clip: inner.edges,
                corners: inner.corners,
                scrolls: false,
            });
        }
    }
    for ended in open.into_iter().rev() {
        close(ended, &groups, &mut out, &mut fades);
    }
    if !changes.is_empty() {
        let mut full = 0;
        let place = |fade: &Fade| {
            let place = (!fade.items.is_empty()).then_some(full);
            full += usize::from(place.is_some());
            place
        };
        let places: Vec<_> = fades.iter().map(place).collect();
        changes.retain_mut(|change| match &mut change.to {
            To::Opacity(fade, _) => places[*fade].map(|place| *fade = place).is_some(),
            To::Colour(..) | To::Sides(..) => true,
        });
    }
    fades.retain(|fade| !fade.items.is_empty());
    let page = Page {
        groups,
        fades,
        apart,
        lacks,
        changes,
        ..out
    };
    (page, refused)
}

fn shifted((x, y, w, h): exact_painted::Frame, by: [f32; 2]) -> exact_painted::Frame {
    (x + by[0], y + by[1], w, h)
}

/// Those of one node.
fn looks_of(looks: &[Look], node: u32) -> impl Iterator<Item = &Look> + Clone {
    let first = looks.partition_point(|look| look.node < node);
    looks[first..]
        .iter()
        .take_while(move |look| look.node == node)
}

/// Adds what one node draws in a group, or says what of it this renderer does not draw.
fn draw(
    drawing: &Drawing,
    ((pictures, vectors, manner), keeps): ((&Pictures, &Vectors, Manner), bool),
    group: u32,
    (out, lacks, changes, fades): (&mut Page, &mut Vec<Lack>, &mut Vec<Change>, &mut Vec<Fade>),
) -> Result<(), String> {
    let Manner {
        scheme, scale, by, ..
    } = manner;
    let looks = || looks_of(manner.looks, drawing.node);
    // Every field is named, so a new fact in the list fails to compile here.
    let Drawing {
        node,
        rectangle,
        paint,
        patterns,
        decor,
        text,
        glyphs: lines,
        font: _,
        heading: _,
        colour,
        roles: _,
        figure,
        drawn_by_role,
        unread,
        clip,
        within: _,
        faded: _,
    } = drawing;
    let rectangle = shifted(*rectangle, by);
    if let Some(control) = drawn_by_role {
        return Err(format!("a control ({:?})", control.role));
    }
    if let Some(what) = unread.filter(|what| *what != FRAMED) {
        return Err(what.into());
    }
    if *clip == Clip::Unspecified {
        return Err("inside a clip the scene does not state".into());
    }
    let filled = looks().any(|look| matches!(look.other, Other::Background(_)));
    if paint.is_some() || decor.is_some() || filled {
        let paint = &paint.unwrap_or_default();
        let decor = decor.as_deref();
        let of = (*patterns, decor, group);
        fills(rectangle, paint, of, manner, looks(), out, changes);
    }
    let line = manner
        .lines
        .binary_search_by_key(&drawing.node, |line| line.row);
    if let Ok(nth) = line {
        let line = &manner.lines[nth];
        let words = || {
            let lines = lines.as_ref();
            lines.map_or([0.; 2], |lines| crate::rows::beside(lines, rectangle.2))
        };
        let ends = line.ends.unwrap_or_else(words);
        let own = manner.colours.pair(line.row, Use::Edge, 0, line.colours)?;
        let colour = own[scheme as usize].to_be_bytes();
        out.push_quad(Quad {
            group,
            colour,
            ..under(line.is_in_gap, ends, rectangle, scale)
        });
    }
    if unread.is_some() {
        return Ok(());
    }
    let corner = [rectangle.0, rectangle.1];
    if let Some(decor) = decor {
        run_boxes(&decor.runs, corner, group, manner, (out, changes));
    }
    if let Some(figure) = figure {
        let shape = padding_box(rectangle, &paint.unwrap_or_default(), scale);
        let at = out.items.len();
        match &**figure {
            // A symbol has the colour of a text. The host shows one that it gives no drawing of.
            Figure::Picture(picture) if picture.kind == SYMBOL => {
                if let Some(drawing) = vectors.named(&picture.source) {
                    let current = picture
                        .tint
                        .map_or([0; 3], |[light, dark]| [1, light, dark]);
                    let part = [VectorPart {
                        current,
                        ..VectorPart::default()
                    }];
                    let of = (*node, &part[..]);
                    crate::vector::vector(
                        of,
                        shape,
                        (drawing, &vectors.course),
                        manner,
                        group,
                        (out, fades),
                    )?;
                }
            }
            Figure::Picture(picture) => {
                let mut lack = |source: &String| {
                    let lacks_it = pictures.find(source).is_none();
                    if lacks_it {
                        lacks.push(Lack {
                            source: source.clone(),
                            edges: shape.edges,
                            group: group as usize,
                        });
                    }
                    lacks_it
                };
                let waits = lack(&picture.source);
                let mut comes = looks().filter(|look| matches!(look.other, Other::Arrival(_)));
                let comes = comes.next().filter(|_| !waits);
                let before = comes.is_some().then(|| crate::before(*node));
                let before = before.filter(|before| pictures.find(before).is_some());
                if let Some(source) = picture
                    .stand_in
                    .as_ref()
                    .filter(|_| waits || comes.is_some())
                    .or(before.as_ref())
                    && !lack(source)
                {
                    let other = exact_painted::Picture {
                        source: source.clone(),
                        ..picture.clone()
                    };
                    for image in images(&other, shape, pictures, group, scheme, scale)? {
                        out.push_image(image);
                    }
                }
                let own = out.items.len();
                for image in images(picture, shape, pictures, group, scheme, scale)? {
                    out.push_image(image);
                }
                if let Some(look) = comes {
                    changes.push(look.changes(To::Opacity(fades.len(), 255)));
                    fades.push(Fade {
                        items: own..out.items.len(),
                        opacity: 0,
                        group,
                    });
                }
            }
            Figure::Vector(vector) => {
                let (drawing, parts) = (vectors.element(vector.site)?, &vector.parts[..]);
                let of = (*node, parts);
                crate::vector::vector(
                    of,
                    shape,
                    (drawing, &vectors.course),
                    manner,
                    group,
                    (out, fades),
                )?;
            }
        }
        let symbol = matches!(&**figure, Figure::Picture(picture) if picture.kind == SYMBOL);
        for look in looks() {
            let colours = match look.other {
                Other::Tint(colours) => colours,
                Other::Ink(colours) if symbol => colours,
                _ => continue,
            };
            let colour = colours[scheme as usize].to_be_bytes();
            changes.push(look.changes(To::Colour(at..out.items.len(), colour)));
        }
    }
    // A paragraph of several runs has lines and no text of its own. A text without lines and without
    // a place is not on the page, such as the title that a navigation bar shows.
    let Some(lines) = lines else {
        let has_place = rectangle.2 > 0. && rectangle.3 > 0.;
        return match has_place && text.as_ref().is_some_and(|text| !text.is_empty()) {
            true => Err("text that the engine did not lay out".into()),
            false => Ok(()),
        };
    };
    let colour = colour.unwrap_or(INK);
    let name = (keeps && looks().next().is_none())
        .then(|| {
            let how = (scale, scheme);
            runs::name(drawing, pictures, corner, colour[scheme as usize], how)
        })
        .flatten();
    if name.is_some_and(|name| runs::again(*node, lines, name, group, out)) {
        return Ok(());
    }
    let inks = |letters: Range<usize>| {
        for look in looks() {
            if let Other::Ink(colours) = look.other {
                let colour = colours[scheme as usize].to_be_bytes();
                changes.push(look.changes(To::Colour(letters.clone(), colour)));
            }
        }
    };
    let own = decor.as_deref().map_or(&[][..], |decor| &decor.inks);
    // A link has a number that the scene does not.
    let own = |run: &ExglRun| {
        let at = run.glyphs.first().map_or(0, |glyph| glyph.source_start);
        let mut own = own.iter();
        let own = own.find(|ink| at < ink.end && ink.number == run.color_rgba);
        own.map_or(run.color_rgba, |ink| ink.colour[scheme as usize])
    };
    let colour = |run: &ExglRun| match run.color_rgba {
        0 => colour[scheme as usize],
        _ => own(run),
    };
    let shadow = decor.as_deref().and_then(|decor| decor.text);
    let [first, quads] = [out.items.len(), out.quads.len()];
    if shadow.is_some() {
        out.push_shade(Shade::default());
    }
    if let Some(stroke) = decor.as_deref().and_then(|decor| decor.stroke) {
        let (own, around) = ((&[][..], scheme), Some(stroke.width));
        let colour = |_: &_| stroke.colours[scheme as usize];
        glyphs(
            lines, corner, scale, group, colour, own, around, pictures, out, drop,
        )?;
    }
    let own = decor.as_deref().map_or(&[][..], |decor| &decor.lines);
    let own = (own, scheme);
    glyphs(
        lines, corner, scale, group, colour, own, None, pictures, out, inks,
    )?;
    if let Some(shadow) = shadow {
        crate::shade::cast_text(out, first, &shadow, group, manner);
    }
    if let Some(name) = name {
        runs::keep(*node, lines, name, group, [first, quads], out);
    }
    Ok(())
}

/// The line after a row, a point high and on whole pixels. It has no colour yet.
fn under(
    is_in_gap: bool,
    ends: [f32; 2],
    (x, y, width, height): exact_painted::Frame,
    scale: f32,
) -> Quad {
    let high = scale.round().max(1.);
    let foot = on_device(y + height, scale).round();
    let bottom = if is_in_gap { foot + high } else { foot };
    let [left, right] = [x + ends[0], x + width - ends[1]].map(|x| on_device(x, scale));
    let edges = [left, bottom - high, right.max(left), bottom];
    Quad {
        outer: Shape {
            edges,
            ..Shape::default()
        },
        hole: Shape::default(),
        group: 0,
        colour: [0; 4],
    }
}

/// The shadow of a box, if it shows: outside its border box, or inside its padding box.
pub(crate) fn cast(
    shadow: &exact_painted::Shadow,
    shape: Shape,
    scheme: Scheme,
    scale: f32,
    group: u32,
    out: &mut Page,
) {
    let colour = shadow.colours[scheme as usize].to_be_bytes();
    let offset = shadow.offset.map(|by| by * scale);
    if colour[3] == 0 || shape.is_empty() {
        return;
    }
    if shadow.inset {
        // What the light that comes in through the box reaches is without shadow.
        let caster = crate::shadow::caster(shape, offset, -shadow.spread * scale);
        match (caster, shadow.blur * scale) {
            (Some(caster), blur) if blur > 0. => out.push_shadow(Shadow {
                inset: true,
                ..Shadow::new(caster, blur, shape, group, colour)
            }),
            (caster, _) => {
                out.push_quad(Quad {
                    outer: shape,
                    hole: caster.unwrap_or_default(),
                    group,
                    colour,
                });
            }
        }
        return;
    }
    let Some(caster) = crate::shadow::caster(shape, offset, shadow.spread * scale) else {
        return;
    };
    match shadow.blur * scale {
        blur if blur > 0. => out.push_shadow(Shadow::new(caster, blur, shape, group, colour)),
        _ => {
            out.push_quad(Quad {
                outer: caster,
                hole: shape,
                group,
                colour,
            });
        }
    }
}

/// The box inside the borders, where a picture is drawn.
fn padding_box(rectangle: exact_painted::Frame, paint: &Paint, scale: f32) -> Shape {
    let widths = [paint.top, paint.right, paint.bottom, paint.left];
    Shape::border_box(rectangle, paint, scale).inset(widths.map(|width| width * scale))
}

/// What shows the picture of an image: nothing while the host does not have it.
fn images(
    picture: &exact_painted::Picture,
    shape: Shape,
    pictures: &Pictures,
    group: u32,
    scheme: Scheme,
    scale: f32,
) -> Result<Vec<Image>, &'static str> {
    let fit = match picture.fit {
        0 | 1 => Fit::Fill,
        2 => Fit::Contain,
        3 => Fit::Cover,
        4 => Fit::None,
        5 => Fit::ScaleDown,
        _ => return Err("a picture that fits its box in an unknown way"),
    };
    let Some((index, natural, pixels)) = pictures.find(&picture.source) else {
        return Ok(vec![]);
    };
    if shape.is_empty() {
        return Ok(vec![]);
    }
    let key = RasterKey::new(index, natural, fit, &shape, scale);
    let tint = picture.tint.map(|tint| tint[scheme as usize].to_be_bytes());
    let image = |key, enlarged, shape| Image {
        key,
        enlarged,
        tint,
        shape,
        group,
    };
    if tint.is_none()
        && let Some((own, enlarged)) = key.enlarged(pixels)
    {
        return Ok(vec![image(own, Some(enlarged), shape)]);
    }
    let key = if tint.is_some() { key.mask() } else { key };
    let pieces = key.pieces(&shape, WIDEST).into_iter();
    let pieces = pieces.map(|(key, shape)| image(key, None, shape));
    Ok(pieces.collect())
}

/// The background of a box and its border, and what `looks` change of them.
pub(crate) fn fills<'a>(
    rectangle: exact_painted::Frame,
    paint: &Paint,
    (patterns, decor, group): (u32, Option<&exact_painted::Decor>, u32),
    Manner { scheme, scale, .. }: Manner,
    looks: impl Iterator<Item = &'a Look> + Clone,
    out: &mut Page,
    changes: &mut Vec<Change>,
) {
    let outer = Shape::border_box(rectangle, paint, scale);
    if outer.is_empty() {
        return;
    }
    let (background, sides) = match scheme {
        Scheme::Light => (
            paint.background_light,
            [
                paint.top_light,
                paint.right_light,
                paint.bottom_light,
                paint.left_light,
            ],
        ),
        Scheme::Dark => (
            paint.background_dark,
            [
                paint.top_dark,
                paint.right_dark,
                paint.bottom_dark,
                paint.left_dark,
            ],
        ),
    };
    // `other` is its colours while in the state of a look.
    let mut fill =
        |out: &mut Page, hole, colour: u32, other: &dyn Fn(Other) -> Option<[u32; 2]>| {
            let before = changes.len();
            for look in looks.clone() {
                if let Some(colours) = other(look.other) {
                    let colour = colours[scheme as usize].to_be_bytes();
                    changes.push(
                        look.changes(To::Colour(out.items.len()..out.items.len() + 1, colour)),
                    );
                }
            }
            if colour & 0xff != 0 || changes.len() != before {
                out.push_quad(Quad {
                    outer,
                    hole,
                    group,
                    colour: colour.to_be_bytes(),
                });
            }
        };
    // The first shadow is nearest the reader (CSS Backgrounds 3 §7.1).
    let shadows = |out: &mut Page, inset: bool, of: Shape| {
        for shadow in decor.iter().flat_map(|decor| decor.shadows.iter().rev()) {
            if shadow.inset == inset {
                cast(shadow, of, scheme, scale, group, out);
            }
        }
    };
    let inner = padding_box(rectangle, paint, scale);
    shadows(out, false, outer);
    fill(out, Shape::default(), background, &|other| match other {
        Other::Background(colours) => Some(colours),
        _ => None,
    });
    for gradient in decor.iter().flat_map(|decor| &decor.gradients) {
        let (form, line) = (gradient.form, gradient.line);
        let stops = &gradient.stops[scheme as usize];
        match form {
            Form::Linear => out.push_gradient(Gradient::new(outer, line, stops, group)),
            _ => wash(outer, (form, line, stops), group, out),
        }
    }
    shadows(out, true, inner);
    let widths = [paint.top, paint.right, paint.bottom, paint.left];
    let mut wide = (0..4).filter(|&side| widths[side] > 0.);
    let Some(first) = wide.next() else {
        return;
    };
    let all = wide.clone().fold(1 << first, |all, side| all | 1 << side);
    let some = |look: &Look| match look.other {
        Other::Border(sides, _) => sides & all,
        _ => 0,
    };
    let whole = |look: &'a Look| [0, all].contains(&some(look));
    let alike = wide.all(|side| sides[side] == sides[first]);
    if patterns == 0 && alike && looks.clone().all(whole) {
        fill(out, inner, sides[first], &|other| match other {
            Other::Border(sides, colours) if sides & all == all => Some(colours),
            _ => None,
        });
        return;
    }
    let before = changes.len();
    for look in looks {
        if let Other::Border(sides, colours) = look.other
            && sides & all != 0
        {
            let colour = colours[scheme as usize].to_be_bytes();
            changes.push(look.changes(To::Sides(out.borders.len(), sides, colour)));
        }
    }
    if sides.iter().any(|colour| colour & 0xff != 0) || changes.len() != before {
        out.push_border(Border {
            outer,
            inner,
            colours: sides.map(u32::to_be_bytes),
            patterns: patterns.to_le_bytes().map(Pattern::of),
            group,
        });
    }
}
