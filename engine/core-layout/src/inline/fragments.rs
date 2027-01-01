//! Where the runs of a paragraph stand on its lines.
use super::*;
use exact_core::{layout_seam::driver::RunFragment, style_ir::Direction};

/// A text on a line: its baseline, left, right and number.
pub(super) type Part = (LayoutUnit, LayoutUnit, LayoutUnit, usize);

impl CoreLayoutDriver {
    /// The parts of the texts on the lines, without hanging white space. What stands beside a text is
    /// in them. `texts` has the number of each text and its top from its baseline.
    pub(super) fn parts_of(
        &self,
        paragraph: SlotId,
        texts: &BTreeMap<NodeKey, (usize, Option<LayoutUnit>)>,
    ) -> Option<Vec<Part>> {
        let meta = self.nodes.find(&slot_key(paragraph))?;
        let arena = self.job.arena();
        let fragment = arena.borrow(self.job.accepted_fragment(meta.key?)?);
        let parts = fragment.children.iter().filter_map(|placed| {
            let part = arena.borrow(placed.fragment);
            let &(number, top) = texts.get(&part.node)?;
            let left = placed.offset.x + part.overflow.x;
            let right = left + part.overflow.width;
            // The baseline of an image is its lower edge.
            let top = top.unwrap_or(LayoutUnit::ZERO - part.size.height);
            Some((placed.offset.y - top, left, right, number))
        });
        Some(parts.collect())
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
        let (shown, cut, moved, last, one_line) = self.job.with_lines(lines, |lines| {
            let (shown, end) = (lines.last()?.source.end, *ends.last()?);
            #[cfg(exact_run_room)]
            let settled = cuts_one_line(&meta.style)
                .then(|| self.settled(paragraph, lines, end))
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
                lines.len() == 1 && shown >= end,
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
        #[cfg(exact_run_room)]
        let one_line = one_line && one_line::moves(rooms, &meta.style);
        #[cfg_attr(not(exact_run_room), allow(unused_mut))]
        let mut laid = self.parts_of(paragraph, &texts)?;
        #[cfg(not(exact_run_room))]
        let _ = one_line;
        #[cfg(exact_run_room)]
        if one_line {
            one_line::settle(&mut laid, rooms);
        }
        let mut parts: Vec<Part> = Vec::new();
        // The texts from this number on go on where an ellipsis stands.
        let mut whole = usize::MAX;
        for (y, left, right, number) in laid {
            let (mut left, mut right) = (place(left, y), place(right, y));
            if cut {
                let edges = [inset, inset + width].map(LayoutUnit::from_raw);
                if left < edges[0] || right > edges[1] {
                    whole = whole.min(number);
                }
                (left, right) = (left.max(edges[0]), right.min(edges[1]));
            }
            if left < right {
                parts.push((y, left, right, number));
            }
        }
        parts.sort_unstable();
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
                let own = |part: &&Part| part.3 == range.start && part.3 < whole;
                if let Some(&(baseline, left, ..)) = parts.iter().find(own) {
                    // The room of the elements that begin with the image is at its left.
                    let x = px(left)
                        + match one_line {
                            true => one_line::left_of(&parts, rooms, range.start),
                            false => beside(&rooms[range.start])[0],
                        };
                    let y = px(baseline) - height;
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
            let rtl = meta.style.direction == Direction::Rtl;
            #[cfg(exact_run_room)]
            let turned = |text: usize| if one_line { rtl } else { rooms[text].turned };
            #[cfg(exact_run_room)]
            let (at, room) = {
                let has = |text: &usize, side: usize| rooms[*text].placed[side] > 0.;
                let mut first = range.clone().find(|text| has(text, 0));
                let mut last = range.clone().rfind(|text| has(text, 1));
                if one_line {
                    let of = |side| Some(parts[one_line::edge(&parts, range.clone(), side)?].3);
                    (first, last) = if rtl { (of(1), of(0)) } else { (of(0), of(1)) };
                }
                (
                    [
                        first,
                        last.filter(|text| *text < whole && ends[*text] <= shown),
                    ],
                    exact_core::layout_seam::run_room(meta.kind, &meta.style),
                )
            };
            #[cfg(exact_run_room)]
            for side in [0, 1] {
                narrow(&mut parts, at[side], side, &turned, room[side][0]);
            }
            let lang = self.language(meta.style.typography().language);
            let [top, bottom] = extent(&text_style(meta.kind, &meta.style, lang).font)?;
            let mut list: Vec<RunFragment> = Vec::new();
            for &(baseline, left, right, _) in parts.iter().filter(|p| range.contains(&p.3)) {
                let (x, y, right) = (px(left), px(baseline + top), px(right));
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
            for side in [0, 1] {
                narrow(&mut parts, at[side], side, &turned, room[side][1]);
            }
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

/// Takes what stands before a text from its first line (`side` 0), or what stands after it from its last
/// (1), in the direction of the element that has the room.
#[cfg(exact_run_room)]
fn narrow(
    parts: &mut [Part],
    text: Option<usize>,
    side: usize,
    turned: &dyn Fn(usize) -> bool,
    by: i32,
) {
    let Some(text) = text else { return };
    let own = |part: &&mut Part| part.3 == text;
    let mut lines = parts.iter_mut().filter(own).map(|part| part.0);
    let line = match side {
        0 => lines.next(),
        _ => lines.next_back(),
    };
    let mut line = parts
        .iter_mut()
        .filter(own)
        .filter(|part| Some(part.0) == line);
    let by = LayoutUnit::from_raw(by);
    if (side == 0) != turned(text) {
        let Some(part) = line.next() else { return };
        part.1 = part.1 + by;
    } else {
        let Some(part) = line.next_back() else { return };
        part.2 = part.2 - by;
    }
}
