//! Inline text descendants use the paragraph's box. Byte ranges refer to
//! the displayed string, after whitespace shared by adjacent runs collapses.
use super::*;
use exact_scene::text::WhiteSpace;

pub struct Run {
    /// The node with the run's face.
    pub node: u32,
    pub bytes: std::ops::Range<usize>,
    /// The lines of the run and of the texts around it, as in `text_decoration_line`.
    pub decoration: u8,
    #[cfg(feature = "line-looks")]
    pub line_look: Option<Box<LineLook>>,
    pub ink: u32,
    pub backgrounds: Vec<u32>,
    #[cfg(feature = "text-links")]
    hits: Option<Box<Hits>>,
}

/// An action can enclose several runs with different faces.
#[cfg(feature = "text-links")]
struct Hits {
    owners: Box<[u32]>,
    rects: std::cell::RefCell<Vec<Rect>>,
}

impl Run {
    pub fn tracks_hits(&self) -> bool {
        #[cfg(feature = "text-links")]
        return self.hits.is_some();
        #[cfg(not(feature = "text-links"))]
        false
    }

    /// Whether the run is in a link.
    #[cfg(feature = "drawn-elsewhere")]
    pub fn is_link(&self, view: &View<'_>) -> bool {
        let link = |&owner: &u32| {
            let meta = view.companion.node(owner);
            meta.is_some_and(|m| m.href.is_some())
        };
        let hits = self.hits.as_ref();
        hits.is_some_and(|hits| hits.owners.iter().any(link))
    }

    /// One untrimmed fragment in layout coordinates, before clipping.
    pub fn record_hit(&self, area: Rect) {
        #[cfg(feature = "text-links")]
        if let Some(hits) = &self.hits {
            if !area.is_empty() {
                hits.rects.borrow_mut().push(area);
            }
        }
        #[cfg(not(feature = "text-links"))]
        let _ = area;
    }
}

#[derive(Default)]
pub(super) struct Paragraph {
    pub text: String,
    pub runs: Vec<Run>,
    /// The first source run, which measurement takes the font from. Its text can collapse away.
    pub face: Option<u32>,
    /// The nodes read, for the count of a frame's work.
    pub visited: usize,
    /// The painter shapes a run of any kind.
    shapes: bool,
    #[cfg(feature = "text-links")]
    owners: Vec<u32>,
    decoration: u8,
    backgrounds: Vec<u32>,
}

/// As in layout, children replace a node's own text, but not a formatted time.
pub(super) fn own_text<'a>(view: &View<'a>, id: u32, children: &[u32]) -> Option<&'a str> {
    let meta = view.companion.node(id);
    let time = meta.is_some_and(|m| m.semantic_tag.as_deref() == Some("time"));
    let (_, text) = view.snapshot.row::<Text>(id)?;
    (time || children.is_empty()).then_some(text)
}

#[cfg(feature = "text-links")]
pub(super) fn has_action(view: &View<'_>, children: &[u32]) -> bool {
    children.iter().any(|&id| {
        view.snapshot.item(id).is_some_and(|item| {
            Kind::of(item.node.kind) == Some(Kind::Text)
                && (text_action(Kind::Text, view.companion.node(id))
                    || has_action(view, &item.children))
        })
    })
}

/// Join the texts under `id`. Without `shapes`, stop at a part that has its own box or takes
/// input.
pub(super) fn paragraph<'a>(
    view: &View<'a>,
    id: u32,
    from: Inherited,
    space: WhiteSpace,
    shapes: bool,
    sample: &mut impl FnMut(u32) -> (Effect, Option<&'a Paint>),
) -> Option<Paragraph> {
    let mut paragraph = Paragraph {
        shapes,
        decoration: (view.companion.node(id)).map_or(0, |m| m.text_decoration_line),
        ..Default::default()
    };
    let children = &view.snapshot.item(id)?.children;
    paragraph.collect(view, children, from, space, sample)?;
    if !space.preserves() {
        paragraph.trim();
    }
    Some(paragraph)
}

/// The text of `id` as one run, when one of its lines has a colour or a place of its own.
#[cfg(feature = "line-looks")]
pub(super) fn inked(
    view: &View<'_>,
    id: u32,
    text: &str,
    space: WhiteSpace,
    (palette, ink): (Palette, u32),
) -> Option<Paragraph> {
    (view.snapshot).row::<exact_scene::TextLineInk>(id)?;
    let mut paragraph = Paragraph {
        decoration: (view.companion.node(id)).map_or(0, |m| m.text_decoration_line),
        ..Default::default()
    };
    paragraph.append(view, id, text, space, ink, palette);
    if !space.preserves() {
        paragraph.trim();
    }
    Some(paragraph)
}

impl Paragraph {
    fn collect<'a>(
        &mut self,
        view: &View<'a>,
        children: &[u32],
        from: Inherited,
        space: WhiteSpace,
        sample: &mut impl FnMut(u32) -> (Effect, Option<&'a Paint>),
    ) -> Option<()> {
        let interactive = flag::SCROLLS | flag::PRESSABLE | flag::FOCUSABLE | flag::EDITABLE;
        for &id in children {
            self.visited += 1;
            let item = view.snapshot.item(id)?;
            // As in layout, a hidden run gives the paragraph no text, face or line height.
            if view.snapshot.display_none(id) {
                continue;
            }
            let node = item.node;
            let run = Kind::of(node.kind) == Some(Kind::Text);
            let boxed = (node.width, node.height) != (0., 0.) || node.flags & interactive != 0;
            if !self.shapes && (!run || boxed) {
                return None;
            }
            let palette = from.palette.enter(view.companion, id);
            let ink = palette.text_ink(view.snapshot, id).or(from.ink);
            let meta = view.companion.node(id);
            #[cfg(feature = "text-links")]
            let owners = self.owners.len();
            #[cfg(feature = "text-links")]
            if meta.is_some_and(|m| m.has_press || m.href.is_some() || m.has_hover) {
                self.owners.push(id);
            }
            let alpha = palette.opacity(from.alpha, &node, meta);
            let depth = self.backgrounds.len();
            let decoration = self.decoration;
            self.decoration |= meta.map_or(0, |m| m.text_decoration_line);
            let (change, paint) = sample(id);
            #[cfg(feature = "motion")]
            let alpha = change.alpha(palette, alpha, from.alpha, &node, meta);
            let resting = || Some(palette.resolve(view.snapshot, id, *paint?).background_light);
            if let Some(color) = change.background.or_else(resting) {
                let fill = faded(color, alpha);
                if fill & 255 != 0 {
                    self.backgrounds.push(fill);
                }
            }
            let text = own_text(view, id, &item.children);
            if text.is_none() && !item.children.is_empty() {
                let below = Inherited {
                    palette,
                    ink,
                    alpha,
                    ..from
                };
                self.collect(view, &item.children, below, space, sample)?;
            } else if run || text.is_some() {
                self.face.get_or_insert(id);
            }
            if let Some(raw) = text {
                let ink = faded(ink.unwrap_or_else(|| palette.canvas_text()), alpha);
                self.append(view, id, raw, space, ink, palette);
            }
            #[cfg(feature = "text-links")]
            self.owners.truncate(owners);
            self.backgrounds.truncate(depth);
            self.decoration = decoration;
        }
        Some(())
    }

    fn append(
        &mut self,
        view: &View<'_>,
        node: u32,
        raw: &str,
        space: WhiteSpace,
        ink: u32,
        palette: Palette,
    ) {
        #[cfg(feature = "line-looks")]
        let (decoration, look) = palette.text_lines(view.snapshot, node, self.decoration);
        #[cfg(not(feature = "line-looks"))]
        let decoration = {
            let _ = (view, palette);
            self.decoration
        };
        for (i, part) in raw
            .split(|c| space == WhiteSpace::PreLine && c == '\n')
            .enumerate()
        {
            if i != 0 {
                self.trim();
            }
            let start = self.text.len();
            if i != 0 {
                self.text.push('\n');
            }
            exact_core_plan::presentation::append_caption(
                &mut self.text,
                part,
                if space.preserves() { 3 } else { 0 },
            );
            if self.text.len() > start {
                self.runs.push(Run {
                    node,
                    decoration,
                    #[cfg(feature = "line-looks")]
                    line_look: look.map(Box::new),
                    bytes: start..self.text.len(),
                    ink,
                    backgrounds: self.backgrounds.clone(),
                    #[cfg(feature = "text-links")]
                    hits: (!self.owners.is_empty()).then(|| {
                        Box::new(Hits {
                            owners: self.owners.as_slice().into(),
                            rects: Default::default(),
                        })
                    }),
                });
            }
        }
    }

    // A space at the end of a run is interior until a hard break or the
    // paragraph end proves otherwise. It belongs to the run that supplied it.
    fn trim(&mut self) {
        if self.text.ends_with(' ') {
            self.text.pop();
            let last = self.runs.last_mut().unwrap();
            last.bytes.end -= 1;
            if last.bytes.is_empty() {
                self.runs.pop();
            }
        }
    }
}

#[cfg(feature = "text-links")]
pub(super) fn fragments(
    view: &View<'_>,
    label: Label<'_>,
    navigation: &Navigation,
    out: &mut Painted,
) {
    let start = out.controls.len();
    for run in label.runs {
        let Some(hits) = &run.hits else { continue };
        for &node in &hits.owners {
            let meta = view.companion.node(node).unwrap();
            let inert = navigation.inert(view.snapshot, view.companion, node);
            for &rect in hits.rects.borrow().iter() {
                let part = Control::new(node, rect, label.clip.rect, meta.pointer_ignored);
                if meta.has_hover && !inert {
                    out.hovers.push(part);
                }
                if meta.has_press || meta.href.is_some() {
                    if !inert && out.rows.is_none() {
                        // Adjacent styles on one line share a single focus ring.
                        let previous = out.controls[start..]
                            .iter_mut()
                            .rev()
                            .find(|c| c.node == node)
                            .filter(|c| {
                                c.rect.y == rect.y
                                    && c.rect.h == rect.h
                                    && (c.rect.x + c.rect.w == rect.x
                                        || rect.x + rect.w == c.rect.x)
                            });
                        if let Some(c) = previous {
                            c.rect = c.rect.span(rect);
                        } else {
                            out.controls.push(part);
                        }
                    }
                    if view.places {
                        out.places.push(part);
                    }
                }
            }
        }
    }
}

/// Paint in physical pixels at the same position in the batch as the glyphs.
pub fn fill_inline<const HARDWARE: bool>(
    frame: &mut Frame,
    batch: &mut Option<&mut Vec<Quad>>,
    native: &mut impl Native,
    rect: Rect,
    clip: Clip,
    rgba: u32,
) {
    if !batch
        .as_mut()
        .is_some_and(|q| solid(q, rect, SQUARE, clip, rgba))
    {
        finish::<HARDWARE>(frame, batch, native);
        frame.fill(rect, SQUARE, clip, rgba);
    }
}
