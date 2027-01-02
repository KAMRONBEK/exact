//! The labels of a GTK window, with the text that the worker measured.
use super::*;
pub(super) use crate::shaped::*;
use exact_core_engine::ParagraphFacts;
use exact_scene::{Role, Text};

/// The least height of a control, and what an entry adds above and below its text.
#[allow(deprecated)]
pub(super) fn theme_row(skip: bool) -> [f32; 2] {
    // Only text, fields and symbols use the theme's row height.
    if skip {
        return [0.; 2];
    }
    let vertical = gtk4::Orientation::Vertical;
    let entry = Entry::new();
    let row = Button::with_label("M")
        .measure(vertical, -1)
        .0
        .max(entry.measure(vertical, -1).0);
    let style = entry.style_context();
    let (border, padding) = (style.border(), style.padding());
    let edges = border.top() + border.bottom() + padding.top() + padding.bottom();
    [row, edges.into()].map(|n: i32| n as f32)
}

/// The end of a title without the room after its last word.
fn seen(title: &str, spaces: &[inline::Piece]) -> usize {
    let room = spaces.iter().rev().filter(|p| p.space.height == 0.);
    room.fold(title.len(), |end, p| {
        let byte = p.space.byte as usize;
        if byte + JOIN.len() == end {
            byte
        } else {
            end
        }
    })
}

pub(super) fn runs(
    scene: &exact_scene::Snapshot,
    companion: &exact_core_engine::TerminalCompanion,
    // That of the whole scene, and that of the node.
    [page, palette]: [crate::paint::Palette; 2],
    node: u32,
    title: &mut String,
    visit: u64,
    parts: &mut inline::Parts,
    moves: bool,
) -> Vec<Run> {
    let inline::Parts {
        spans,
        spaces,
        line_looks,
        links,
        ..
    } = parts;
    let owners = |id| native::hover::ink_owners(scene, companion, id);
    let own = owners(node);
    let own_ink = palette.enter(companion, node).text_ink(scene, node);
    let lined = crate::paint::Lined {
        scene,
        companion,
        node,
        page,
        palette: palette.enter(companion, node),
        // Letters that change with a state take their colour from the widget.
        ink: own_ink.filter(|_| own == [None; 3] && !moves),
    };
    let mut runs = Vec::new();
    let mut first = Some((node, palette, None::<usize>));
    let mut stack = Vec::new();
    while let Some((id, inherited, close)) = first.take().or_else(|| stack.pop()) {
        if let Some(i) = close {
            spans[i].end = title.len() as i32;
            continue;
        }
        let Some(item) = scene.item(id) else { continue };
        if id != node && scene.display_none(id) {
            continue;
        }
        let palette = inherited.enter(companion, id);
        let meta = companion.nodes.get(&id);
        let hears = meta.is_some_and(|m| m.has_hover);
        let passes = meta.is_some_and(|m| m.pointer_ignored);
        // An element that ignores the pointer hears it over an element inside that takes it.
        let takes = !passes && spans.iter().any(|span| span.hears && span.passes);
        let paint = palette.box_paint(scene, id).filter(inline::shows);
        let word = match id == node {
            true => None,
            false => native::Word::read(scene, item, node, companion),
        };
        if id != node && (hears || takes || paint.is_some() || word.is_some()) {
            stack.push((id, palette, Some(spans.len())));
            spans.push(inline::Span {
                target: Target {
                    node: id,
                    visit,
                    generation: item.node.generation,
                },
                start: title.len() as i32,
                end: 0,
                hears,
                passes,
                crosses: hears && meta.is_some_and(|m| layers::crosses(m)),
                paint: paint.unwrap_or_default(),
                word: word.map(Box::new),
            });
        }
        let children = item.children.iter().rev();
        stack.extend(children.map(|&id| (id, palette, None)));
        let [height, after, width, before] = companion.insets.get(&id).copied().unwrap_or_default();
        let image = id != node
            && companion
                .nodes
                .get(&id)
                .is_some_and(|m| m.image_source.is_some());
        if image {
            append_spaced(title, JOIN, [before, after], height, |space| {
                spaces.push(inline::Piece {
                    space,
                    node: id,
                    width,
                    graphic: None,
                })
            });
            continue;
        }
        let Some((_, raw)) = scene.row::<Text>(id) else {
            continue;
        };
        let Some(m) = companion.nodes.get(&id) else {
            continue;
        };
        if id == node && item.children.is_empty() && raw.len() <= 128 {
            title.reserve(raw.len());
            runs.reserve_exact(1);
        }
        let room = if id == node { [0.; 2] } else { [before, after] };
        let end = seen(title, spaces);
        // Layout measures a text inside another in one style.
        let markdown = companion.markdown.get(&id).filter(|_| id == node);
        if markdown.is_some() {
            // Its parts append their own words below.
        } else if room == [0.; 2] && end == title.len() {
            exact_core_plan::presentation::append_caption(title, raw, m.white_space);
        } else {
            // A space collapses into the one before the room between them.
            let mut body: String = title[..end].chars().next_back().into_iter().collect();
            let start = body.len();
            exact_core_plan::presentation::append_caption(&mut body, raw, m.white_space);
            let room = if raw.is_empty() { [0.; 2] } else { room };
            append_spaced(title, &body[start..], room, 0., |space| {
                spaces.push(inline::Piece {
                    space,
                    node: id,
                    width: 0.,
                    graphic: None,
                })
            });
        }
        let ink = palette.text_ink(scene, id);
        // A run that changes with the whole text takes its colour from the widget.
        let inherits = || {
            std::iter::successors(Some(id), |&id| scene.parent(id))
                .take_while(|&id| id != node)
                .all(|id| companion.nodes.get(&id).is_none_or(|m| !m.own_ink))
        };
        let moving = || moves && ink == own_ink && inherits();
        let follows = (own != [None; 3] || moving()) && owners(id) == own;
        let mut run = from_meta(
            m,
            title.len() as u32,
            ink.filter(|_| !follows),
            language(scene, id),
        );
        let (shown, look) = lined.of(id, palette, ink, 255);
        run.decoration = shown;
        let mut push = |run: Run| {
            if let Some(look) = &look {
                line_looks.push((runs.len(), look.clone()));
            }
            runs.push(run);
        };
        run.decoration |= if look.is_some() { OWN_LINES } else { 0 };
        let Some(markdown) = markdown else {
            push(run);
            continue;
        };
        for part in markdown.runs(run.face) {
            let start = title.len();
            // Layout measures these line breaks and spaces in every `white-space`.
            title.push_str(&part.text);
            let mut run = run;
            run.end = title.len() as u32;
            run.face = part.face;
            run.italic |= part.italic;
            run.decoration |= u8::from(part.strike) << 1;
            if let Some(address) = part.link {
                let whole = links.last_mut().filter(|_| part.continues);
                match whole.filter(|(range, to)| range.end == start && *to == address) {
                    Some((range, _)) => range.end = title.len(),
                    None => links.push((start..title.len(), address)),
                }
            }
            push(run);
        }
    }
    if (line_looks.iter()).any(|(_, look)| !look.underlines.is_empty()) {
        let mut looks = std::mem::take(line_looks).into_iter().peekable();
        for (i, run) in runs.iter_mut().enumerate() {
            let look = looks.next_if(|(run, _)| *run == i).map(|(_, look)| look);
            let mut look = look.unwrap_or_default();
            if run.decoration & 1 != 0 {
                look.take_underline(&mut run.decoration);
                run.decoration |= OWN_LINES;
            }
            if run.decoration & OWN_LINES != 0 {
                line_looks.push((i, look));
            }
        }
    }
    let (space, _) = ParagraphFacts::wrapping(companion.node(node));
    if !space.preserves() && !companion.markdown.contains_key(&node) {
        let end = seen(title, spaces);
        let kept = title[..end].trim_end_matches(' ').len();
        title.replace_range(kept..end, "");
        let place = |at: usize| {
            if at < end {
                at.min(kept)
            } else {
                at - (end - kept)
            }
        };
        for space in spaces.iter_mut() {
            space.space.byte = place(space.space.byte as usize) as u32;
        }
        for span in spans.iter_mut() {
            span.start = place(span.start as usize) as i32;
            span.end = place(span.end as usize) as i32;
        }
        for run in &mut runs {
            run.end = place(run.end as usize) as u32;
        }
    }
    runs
}

fn line_looks(c: &Control) -> &[(usize, crate::paint::LineLook)] {
    c.inner
        .as_ref()
        .map_or(&[], |inner| &inner.parts.line_looks)
}

/// The underlines that a presenter draws itself.
pub(super) fn moved(c: &Control) -> Vec<Moved> {
    let moved = line_looks(c).iter().filter_map(|(i, look)| {
        let run = c.runs.get(*i)?;
        let start = i.checked_sub(1).map_or(0, |before| c.runs[before].end);
        Some(Moved::of(look, start..run.end, run.ink))
    });
    moved.flatten().collect()
}

/// A bound on how far an underline can be from its baseline.
#[cfg(feature = "wayland-desktop")]
pub(super) fn most_moved(c: &Control) -> i32 {
    let lines = line_looks(c).iter().flat_map(|(_, look)| &look.underlines);
    let far = lines.map(|line| {
        let font = line.around.map_or(0., |around| around.face.size);
        line.offset.map_or(font, f32::abs)
    });
    far.fold(0., f32::max).ceil() as i32
}

/// The font size of a field's hint in logical pixels, if it is not that of the field.
pub(super) fn hint_size(meta: &exact_core_engine::TerminalNodeMeta) -> Option<u8> {
    let data = meta.dataset.as_deref()?;
    exact_core_plan::native_tables::placeholder_size(data)
}

pub(super) fn attrs(c: &Control) -> pango::AttrList {
    let attrs = pango::AttrList::new();
    for part in inline::parts(c).into_iter().flat_map(|p| &p.spaces) {
        part.space.apply(&attrs, &c.title);
    }
    let mut start = 0;
    let mut looks = line_looks(c).iter().peekable();
    let link = c.role == Role::Link;
    for (i, &run) in c.runs.iter().enumerate() {
        let mut run = run;
        // The theme has a colour for a link.
        if links(c).iter().any(|(r, _)| r.contains(&(start as usize))) {
            run.ink = None;
        }
        let look = looks.next_if(|(run, _)| *run == i).map(|(_, look)| look);
        if link && look.is_none_or(|look| look.underlines.is_empty()) {
            run.decoration |= 1;
        }
        run.apply(&attrs, start);
        if let Some(look) = look {
            run.colour_lines(&attrs, start, &look.inks);
        }
        start = run.end;
    }
    if c.runs.is_empty() {
        let ink = c.ink.filter(|_| !native::hover::inked(c));
        let mut run = from_meta(&c.meta, u32::MAX, ink, c.language);
        run.face.size = c.font.unwrap_or_default();
        if let Some(style) = c.style {
            run.face.weight = style.weight as u16;
        }
        run.decoration |= u8::from(link);
        run.apply(&attrs, 0);
    }
    attrs
}

/// Break a presenter's own layout exactly where the measurement did, and
/// return how far across its width the text sits.
#[cfg(feature = "wayland-desktop")]
pub(super) fn fit(layout: &pango::Layout, c: &Control, width: f32) -> (f32, ParagraphFacts) {
    let face = c
        .meta
        .paragraph
        .or_else(|| c.runs.first().map(|r| r.face))
        .unwrap_or_default();
    let alignment = c.style.map_or(0, |s| s.alignment);
    let cut = match ellipsize(&c.meta, face.clamp) {
        // The title of a control has no `text-overflow` of its own.
        pango::EllipsizeMode::None if c.kind != Kind::Text && !wraps(&c.meta) => {
            pango::EllipsizeMode::End
        }
        cut => cut,
    };
    (
        crate::shaped::fit(layout, &c.meta, (&face, cut), alignment, width),
        face,
    )
}

pub(super) fn draw_caption(
    snapshot: &gtk4::Snapshot,
    rect: crate::Rect,
    layout: &pango::Layout,
    ink: &gdk::RGBA,
) {
    layout.set_width(rect.w.saturating_mul(pango::SCALE));
    let (_, logical) = layout.pixel_extents();
    // A right-to-left line already has an offset inside its layout.
    let x = rect.x + (rect.w - logical.width()).div_euclid(2) - logical.x();
    let y = rect.y + (rect.h - logical.height()).div_euclid(2) - logical.y();
    snapshot.save();
    snapshot.translate(&graphene::Point::new(x as f32, y as f32));
    snapshot.append_layout(layout, ink);
    snapshot.restore();
}

/// The width of a label and the alignment of its lines. Halfway through a pixel, a box can be a
/// pixel nearer than a line that fits it. A line that is too long keeps the edges of its box, and
/// it runs on from the start of the box, as in CSS.
fn placed(label: &Label, c: &Control, cut: pango::EllipsizeMode, alignment: u32) -> (i32, u32) {
    let width = c.rect.w.max(offered(c.span));
    if wraps(&c.meta) || (width == c.rect.w && alignment < 2) {
        return (width, alignment);
    }
    let line = label.layout().copy();
    line.set_ellipsize(pango::EllipsizeMode::None);
    line.set_width(-1);
    if line.size().0 <= units(width as f32) {
        return (width, alignment);
    }
    let cut = cut != pango::EllipsizeMode::None;
    (c.rect.w, if cut { alignment } else { 0 })
}

pub(super) fn links(c: &Control) -> &[(std::ops::Range<usize>, String)] {
    c.inner.as_ref().map_or(&[], |inner| &inner.parts.links)
}

/// GTK's markup for a text with links. It has no other element.
fn linked(title: &str, links: &[(std::ops::Range<usize>, String)]) -> String {
    use std::fmt::Write;
    let mut markup = String::new();
    let mut at = 0;
    for (range, address) in links {
        let escape = glib::markup_escape_text;
        write!(
            markup,
            "{}<a href=\"{}\">{}</a>",
            escape(&title[at..range.start]),
            escape(address),
            escape(&title[range.clone()])
        )
        .unwrap();
        at = range.end;
    }
    markup + &glib::markup_escape_text(&title[at..])
}

/// Show the words of a text and make its links work. GTK then gives them the pointer, the focus,
/// a context menu and their names for assistive technology.
pub(super) fn show(label: &Label, c: &Control) {
    let links = links(c);
    if links.is_empty() && !label.uses_markup() {
        label.set_text(&c.title);
    } else {
        // A label that had links keeps its markup, so it connects once.
        if !label.uses_markup() {
            // GTK selects the whole of a text that takes the focus, and Tab then passes its links.
            label.settings().set_gtk_label_select_on_focus(false);
            label.connect_activate_link(|_, address| {
                entry::launch(address);
                glib::Propagation::Stop
            });
        }
        label.set_markup(&linked(&c.title, links));
    }
    apply(label, c);
}

pub(super) fn apply(label: &Label, c: &Control) {
    let attrs = attrs(c);
    if label.attributes().as_ref() != Some(&attrs) {
        label.set_attributes(Some(&attrs));
    }
    if c.kind != Kind::Text {
        return;
    }
    let face = c.meta.paragraph.unwrap_or_default();
    label.set_wrap(wraps(&c.meta));
    label.set_wrap_mode(pango::WrapMode::WordChar);
    label.set_lines(if face.clamp == 0 {
        -1
    } else {
        face.clamp.min(i32::MAX as u32) as i32
    });
    let cut = ellipsize(&c.meta, face.clamp);
    label.set_ellipsize(cut);
    label.set_overflow(if c.spills {
        gtk4::Overflow::Visible
    } else {
        gtk4::Overflow::Hidden
    });
    let alignment = c.style.map_or(0, |s| s.alignment);
    let (width, alignment) = placed(label, c, cut, alignment);
    label.set_width_request(width);
    label.set_max_width_chars(1);
    let in_press = c.inner.as_ref().is_some_and(|inner| inner.parts.in_press);
    label.set_selectable(!c.meta.pointer_ignored && !c.presses_itself() && !in_press);
    // A selectable label can trap Tab even when its focusable flag is off. One with links needs
    // the focus to reach them.
    label.set_can_focus(!links(c).is_empty());
    label.set_xalign(crate::font::xalign(alignment, face.rtl == Some(true)));
    if face.balance {
        let layout = label.layout().copy();
        layout.set_width(units(width as f32));
        label.set_width_request(balanced(&layout, width));
    }
}

#[cfg(test)]
#[path = "../../tests/desktop/text.rs"]
mod tests;
