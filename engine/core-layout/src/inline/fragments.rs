//! Where the runs of a paragraph stand on its lines.
use super::*;
use exact_core::{layout_seam::driver::RunFragment, style_ir::Direction};

/// A text on a line.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Part {
    pub line: usize,
    pub left: LayoutUnit,
    pub right: LayoutUnit,
    /// Its number in the paragraph.
    pub text: usize,
    pub baseline: LayoutUnit,
    /// White space at the end of the line, without the words of its text.
    pub hangs: bool,
}

pub(super) fn baselines(lines: &[LineRecord]) -> Vec<LayoutUnit> {
    let baselines = lines.iter().map(|line| line.origin.y + line.baseline);
    baselines.collect()
}

impl CoreLayoutDriver {
    /// The parts of the texts on the lines with these baselines, from left to right, without hanging
    /// white space. What stands beside a text is in them. `texts` has the number of each text and its
    /// top from its baseline.
    pub(super) fn parts_of(
        &self,
        paragraph: SlotId,
        texts: &BTreeMap<NodeKey, (usize, Option<LayoutUnit>)>,
        baselines: &[LayoutUnit],
    ) -> Option<Vec<Part>> {
        let meta = self.nodes.find(&slot_key(paragraph))?;
        let arena = self.job.arena();
        let fragment = arena.borrow(self.job.accepted_fragment(meta.key?)?);
        let parts = fragment.children.iter().filter_map(|placed| {
            let part = arena.borrow(placed.fragment);
            let &(text, top) = texts.get(&part.node)?;
            let left = placed.offset.x + part.overflow.x;
            let bottom = placed.offset.y + part.size.height;
            let line = baselines.partition_point(|baseline| *baseline <= bottom);
            // The baseline of an image is its lower edge.
            let top = top.unwrap_or(LayoutUnit::ZERO - part.size.height);
            Some(Part {
                line: line.saturating_sub(1),
                left,
                right: left + part.overflow.width,
                text,
                baseline: placed.offset.y - top,
                hangs: part.overflow.width == LayoutUnit::ZERO
                    && !self.job.tree().text(part.node).trim_ascii().is_empty(),
            })
        });
        let mut parts: Vec<_> = parts.collect();
        parts.sort_unstable();
        Some(parts)
    }

    /// Where each text ends in all of them, as the lines have them.
    pub(super) fn ends_of(&self, children: &[NodeKey]) -> Vec<usize> {
        let ends = children.iter().scan(0, |end, &child| {
            *end += self.job.tree().text(child).len();
            Some(*end)
        });
        ends.collect()
    }

    pub(super) fn fragments_of_runs(
        &self,
        paragraph: SlotId,
        runs: &[(SlotId, Range<usize>)],
    ) -> Option<PlacedRuns> {
        let inline = self.inline.as_ref()?;
        let lines = *inline.lines.get(&paragraph)?;
        let meta = self.nodes.find(&slot_key(paragraph))?;
        let children = inline.run_children.get(&paragraph)?;
        let ends = self.ends_of(children);
        let ([inset, _], width) = line_box(meta);
        // `moved` has the letters that are drawn elsewhere: where the paragraph has them, and how far.
        // `last` has the top of the last line, and how far the ellipsis after it moves its letters.
        let (shown, cut, moved, last, baselines) = self.job.with_lines(lines, |lines| {
            let (shown, end) = (lines.last()?.source.end, *ends.last()?);
            #[cfg(exact_run_room)]
            let settled = (shown < end || cuts_one_line(&meta.style))
                .then(|| self.settled(paragraph, lines))
                .flatten();
            #[cfg(exact_run_room)]
            let lines = settled.as_deref().unwrap_or(lines);
            let drawn = moved_lines(&meta.style, lines, end, width);
            let drawn_lines = drawn.as_deref().unwrap_or(lines);
            let line = &drawn_lines[0];
            let rtl = meta.style.direction == Direction::Rtl;
            let marker = self.ellipsis_of(meta, drawn_lines, end);
            let line_end = drawn_lines.last()?;
            let by = marker.map_or(0., |marker| beside_ellipsis(line_end, &marker, rtl).2);
            let last = (line_end.origin.y, LayoutUnit::from_raw((by * 64.) as i32));
            let wide = cuts_one_line(&meta.style) && line.used.raw() > width;
            let moved: Vec<_> = lines
                .iter()
                .zip(drawn.iter().flatten())
                .flat_map(|(from, to)| {
                    let xs = |line: &LineRecord| {
                        let ends = [line.origin.x, line.origin.x + line.used];
                        let glyphs = line.glyphs.iter().map(|glyph| glyph.position.x);
                        glyphs.chain(ends).map(LayoutUnit::raw).collect::<Vec<_>>()
                    };
                    let (from, to) = (xs(from), xs(to));
                    from.into_iter().zip(to).map(|(from, to)| (from, to - from))
                })
                .collect();
            Some((
                shown,
                lines.len() == 1 && (wide || shown < end),
                moved,
                last,
                baselines(lines),
            ))
        })?;
        let place = |x: LayoutUnit, baseline: LayoutUnit| {
            let nearest = moved.iter().min_by_key(|(from, _)| (from - x.raw()).abs());
            let x = LayoutUnit::from_raw(x.raw() + nearest.map_or(0, |(_, by)| *by));
            if baseline >= last.0 {
                x + last.1
            } else {
                x
            }
        };
        // An ellipsis in the middle of a line moves the words after it.
        if meta.style.typography().overflow == 2 && (cut || !inline.shows_every_text) {
            return None;
        }
        let mut shaper = LateShaper(self.late_shaper.clone()?);
        // The top and bottom of a text from its baseline, as its line rounds them.
        let mut extent = |font: &FontStyle| {
            let font = shaper.primary(font);
            let m = shaper.metrics(font);
            let top = LayoutUnit::saturating_from_f64(-f64::from(m.ascent), Rounding::Floor);
            let bottom = LayoutUnit::saturating_from_f64(f64::from(m.descent), Rounding::Ceil);
            Some([top.ok()?, bottom.ok()?])
        };
        let mut texts = BTreeMap::new();
        for (number, &child) in children.iter().enumerate() {
            let tree = self.job.tree();
            let top = match tree.style(child).display {
                Display::InlineBlock => None,
                _ => Some(extent(&tree.text_style(child).font)?[0]),
            };
            texts.insert(child, (number, top));
        }
        #[cfg(exact_run_room)]
        let rooms = self.text_runs.get(&paragraph)?;
        #[cfg_attr(not(exact_run_room), allow(unused_mut))]
        let mut parts = self.parts_of(paragraph, &texts, &baselines)?;
        #[cfg(exact_run_room)]
        let ended = ends.partition_point(|end| *end <= shown);
        #[cfg(exact_run_room)]
        if sides::moves(rooms, &meta.style) {
            sides::settle(&mut parts, rooms, ended);
        }
        // The texts from this number on go on where an ellipsis stands.
        let mut whole = usize::MAX;
        for part in &mut parts {
            let [mut left, mut right] = [part.left, part.right].map(|x| place(x, part.baseline));
            if cut {
                let edges = [inset, inset + width].map(LayoutUnit::from_raw);
                if left < edges[0] || right > edges[1] {
                    whole = whole.min(part.text);
                }
                (left, right) = (left.max(edges[0]), right.min(edges[1]));
            }
            (part.left, part.right) = (left, right);
        }
        let px = |unit: LayoutUnit| unit.raw() as f32 / 64.;
        let mut placed = PlacedRuns::new();
        for (run, range) in runs {
            let meta = self.nodes.find(&slot_key(*run))?;
            #[cfg(exact_run_room)]
            if let Some((_, [width, height])) =
                rooms[range.start].image.filter(|image| image.0 == *run)
            {
                // An ellipsis takes away the whole of an image that it would cut (CSS Overflow 4,
                // `text-overflow`).
                let own = |p: &Part| p.text == range.start && p.text < whole && p.left < p.right;
                if let Some(at) = parts.iter().position(own) {
                    // The room of the elements that begin with the image is at its left.
                    let elements = rooms.iter().flat_map(|run| run.elements.iter().cloned());
                    let [before, _] = sides::rooms(&parts, elements, ended)[at];
                    let x = px(parts[at].left + LayoutUnit::from_raw(before));
                    let y = px(parts[at].baseline) - height;
                    let (start, end) = (true, true);
                    let image = RunFragment {
                        x,
                        y,
                        width,
                        height,
                        start,
                        end,
                    };
                    placed.push((*run, vec![image]));
                }
                continue;
            }
            #[cfg(exact_run_room)]
            let (edges, room) = {
                let mut elements = rooms[range.start].elements.iter();
                let turned = meta.style.direction == Direction::Rtl;
                let element = elements.find(|e| e.runs == *range && e.turned == turned);
                let edges = element.map(|e| sides::edges(&parts, range, turned, e.at));
                let mut room = exact_core::layout_seam::run_room(meta.kind, &meta.style);
                // An element that goes on has no end.
                if element.is_none_or(|e| e.at[1] >= whole.min(ended)) {
                    room[1] = [0; 2];
                }
                if turned {
                    room.reverse();
                }
                (edges.unwrap_or_default(), room)
            };
            #[cfg(exact_run_room)]
            narrow(&mut parts, edges, room.map(|side| side[0]));
            let lang = self.language(meta.style.typography().language);
            let [top, bottom] = extent(&text_style(meta.kind, &meta.style, lang).font)?;
            let mut list: Vec<RunFragment> = Vec::new();
            let own = |part: &&Part| range.contains(&part.text) && part.left < part.right;
            for part in parts.iter().filter(own) {
                let (x, y, right) = (px(part.left), px(part.baseline + top), px(part.right));
                match list.last_mut() {
                    Some(last) if last.y == y && last.x + last.width >= x => {
                        last.width = right - last.x;
                    }
                    _ => list.push(RunFragment {
                        x,
                        y,
                        width: right - x,
                        height: px(bottom - top),
                        ..Default::default()
                    }),
                }
            }
            let Some(last) = list.last().map(|p| p.y) else {
                continue;
            };
            let (start, end) = if meta.style.direction == Direction::Rtl {
                let first = list[0].y;
                (
                    list.iter().rposition(|p| p.y == first)?,
                    list.iter().position(|p| p.y == last)?,
                )
            } else {
                (0, list.len() - 1)
            };
            list[start].start = true;
            list[end].end = range.end <= whole && ends[range.end - 1] <= shown;
            placed.push((*run, list));
            #[cfg(exact_run_room)]
            narrow(&mut parts, edges, room.map(|side| side[1]));
        }
        Some(placed)
    }
}

#[cfg(exact_run_room)]
impl CoreLayoutDriver {
    /// The images among the words of a paragraph, for a host that reads where its runs are.
    pub(crate) fn images_of(&self, paragraph: SlotId) -> impl Iterator<Item = SlotId> + '_ {
        let reads = self.inline.as_ref().and_then(|inline| inline.run_fragments);
        let runs = reads.and_then(|_| self.text_runs.get(&paragraph));
        let runs = runs.into_iter().flat_map(|runs| runs.iter());
        runs.filter_map(|run| Some(run.image?.0))
    }

    /// The box of such an image from the corner of its paragraph. It has none in a line that the host
    /// breaks, or in one that does not show.
    pub(crate) fn image_box(&self, image: SlotId) -> Option<Rect> {
        let above = |id: &SlotId| self.nodes.find(&slot_key(*id))?.parent;
        let fragments = self.inline.as_ref()?.run_fragments?;
        let own = |run: &OwnedTextRun| run.image.is_some_and(|(id, _)| id == image);
        let at = |id| Some((id, self.text_runs.get(&id)?.iter().position(own)?));
        let (paragraph, at) = core::iter::successors(above(&image), above).find_map(at)?;
        let placed = fragments(self, paragraph, &[(image, at..at + 1)])?;
        let part = placed.first()?.1.first()?;
        let [x, y, width, height] =
            [part.x, part.y, part.width, part.height].map(|side| (side * 64.) as i32);
        Some(Rect {
            x,
            y,
            width,
            height,
        })
    }
}

/// Takes the room of an element at its left and right from its edges.
#[cfg(exact_run_room)]
fn narrow(parts: &mut [Part], [left, right]: [Option<usize>; 2], by: [i32; 2]) {
    let by = by.map(LayoutUnit::from_raw);
    if let Some(part) = left {
        parts[part].left = parts[part].left + by[0];
    }
    if let Some(part) = right {
        parts[part].right = parts[part].right - by[1];
    }
}
