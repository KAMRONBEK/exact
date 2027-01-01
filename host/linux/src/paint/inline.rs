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
    /// The same look for other bytes, with the face of `node`.
    pub fn moved(&self, node: u32, bytes: std::ops::Range<usize>) -> Self {
        Self {
            node,
            bytes,
            decoration: self.decoration,
            #[cfg(feature = "line-looks")]
            line_look: self.line_look.clone(),
            ink: self.ink,
            backgrounds: self.backgrounds.clone(),
            #[cfg(feature = "text-links")]
            hits: None,
        }
    }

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
    /// The colours of the whole paragraph.
    #[cfg(feature = "line-looks")]
    colours: (Palette, Option<u32>),
    #[cfg(feature = "line-looks")]
    page: Palette,
    #[cfg(feature = "line-looks")]
    node: u32,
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
        #[cfg(feature = "line-looks")]
        colours: (from.palette, from.ink),
        #[cfg(feature = "line-looks")]
        page: from.page,
        #[cfg(feature = "line-looks")]
        node: id,
        ..Default::default()
    };
    let children = &view.snapshot.item(id)?.children;
    paragraph.collect(view, children, from, space, sample)?;
    if !space.preserves() {
        paragraph.trim();
    }
    #[cfg(feature = "line-looks")]
    take_underlines(&mut paragraph.runs);
    Some(paragraph)
}

/// Where a host places an underline in one run, it places those of all.
#[cfg(feature = "line-looks")]
fn take_underlines(runs: &mut [Run]) {
    let placed = (runs.iter())
        .filter_map(|run| run.line_look.as_deref())
        .any(|look| !look.underlines.is_empty());
    for run in runs
        .iter_mut()
        .filter(|run| placed && run.decoration & 1 != 0)
    {
        let look = run.line_look.get_or_insert_default();
        look.take_underline(&mut run.decoration);
    }
}

/// The text of `id` as one run, when one of its lines has not the colour or the place that its
/// letters give it.
#[cfg(feature = "line-looks")]
pub(super) fn inked(
    view: &View<'_>,
    id: u32,
    text: &str,
    space: WhiteSpace,
    (page, palette, ink, alpha): (Palette, Palette, u32, u32),
) -> Option<Paragraph> {
    (view.companion.node(id)).filter(|meta| meta.text_decoration_line != 0)?;
    let mut paragraph = Paragraph {
        colours: (palette, Some(ink)),
        page,
        node: id,
        ..Default::default()
    };
    paragraph.append(view, id, text, space, ink, (palette, alpha));
    (paragraph.runs.first()?).line_look.as_ref()?;
    if !space.preserves() {
        paragraph.trim();
    }
    Some(paragraph)
}

/// The captions of the button `id` as runs of `text`, which joins them, when one of their lines has
/// not the colour or the place that its letters give it.
#[cfg(feature = "line-looks")]
pub(super) fn captions(
    view: &View<'_>,
    id: u32,
    text: &str,
    (page, palette, ink, alpha): (Palette, Palette, u32, u32),
) -> Vec<Run> {
    let lined = Lined {
        scene: view.snapshot,
        companion: view.companion,
        node: id,
        page,
        palette,
        ink: Some(ink),
    };
    let mut start = 0;
    let mut runs: Vec<_> = words::words(view.snapshot, id)
        .map(|(node, part)| {
            // A space joins it to the next one.
            let bytes = start..(start + part.len() + 1).min(text.len());
            start = bytes.end;
            let (decoration, look) = lined.of(node, palette, Some(ink), alpha);
            Run {
                node,
                decoration,
                line_look: look.map(Box::new),
                bytes,
                ink,
                backgrounds: Vec::new(),
                #[cfg(feature = "text-links")]
                hits: None,
            }
        })
        .filter(|run| !run.bytes.is_empty())
        .collect();
    take_underlines(&mut runs);
    match runs.iter().any(|run| run.line_look.is_some()) {
        true => runs,
        false => Vec::new(),
    }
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
            if meta.is_some_and(|m| {
                m.has_press || m.href.is_some() || m.has_hover || takes(view, &self.owners, m)
            }) {
                self.owners.push(id);
            }
            let alpha = palette.opacity(from.alpha, &node, meta);
            let depth = self.backgrounds.len();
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
                self.append(view, id, raw, space, ink, (palette, alpha));
            }
            #[cfg(feature = "text-links")]
            self.owners.truncate(owners);
            self.backgrounds.truncate(depth);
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
        (palette, alpha): (Palette, u32),
    ) {
        #[cfg(feature = "line-looks")]
        let (decoration, look) = Lined {
            scene: view.snapshot,
            companion: view.companion,
            node: self.node,
            page: self.page,
            palette: self.colours.0,
            ink: self
                .colours
                .1
                .or_else(|| Some(self.colours.0.canvas_text())),
        }
        .of(node, palette, Some(ink), alpha);
        #[cfg(not(feature = "line-looks"))]
        let decoration = {
            let _ = (palette, alpha);
            view.companion
                .node(node)
                .map_or(0, |m| m.text_decoration_line)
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
                    line_look: look.clone().map(Box::new),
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

/// Whether an element takes the pointer for one around it that hears it and itself ignores it.
#[cfg(feature = "text-links")]
fn takes(view: &View<'_>, around: &[u32], meta: &TerminalNodeMeta) -> bool {
    let hears = |&id: &u32| {
        let meta = view.companion.node(id);
        meta.is_some_and(|m| m.has_hover && m.pointer_ignored)
    };
    !meta.pointer_ignored && around.iter().any(hears)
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
        for (i, &node) in hits.owners.iter().enumerate() {
            let meta = view.companion.node(node).unwrap();
            let inert = navigation.inert(view.snapshot, view.companion, node);
            for &rect in hits.rects.borrow().iter() {
                let part = Control::new(node, rect, label.clip.rect, meta.pointer_ignored);
                if meta.has_hover && !inert {
                    out.hovers.push(part);
                }
                #[cfg(feature = "pointing")]
                if !meta.has_hover && !inert && takes(view, &hits.owners[..i], meta) {
                    out.hovers.push(Control {
                        cover_only: true,
                        ..part
                    });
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
