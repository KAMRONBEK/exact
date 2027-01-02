//! Draw cached runs directly on left-to-right lines with inline boxes. The state
//! machine asks each cell for its boxes. This asks each box once for every part of
//! the line that it holds.
use super::*;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;

/// What the neighbouring cells of a [`Part`] are.
#[derive(Clone, Copy, PartialEq)]
enum Held {
    Text,
    /// White space that the line removes.
    Trimmed,
    /// The forced break that ends the line.
    Newline,
}

/// Neighbouring cells of a line in one source text, style and innermost inline box.
struct Part {
    held: Held,
    cells: Range<usize>,
    inline: Option<usize>,
    style: usize,
    /// The inline edges before its first cell and after its last one.
    edges: [f64; 2],
    interval: [f64; 2],
}

/// The innermost box and those around it.
fn boxes(p: PreparedRef<'_>, inline: Option<usize>) -> impl Iterator<Item = usize> + '_ {
    core::iter::successors(inline, move |&index| p.itemization.boxes[index].parent)
}

/// Ends the parts before a cell at the pen, and begins the next ones there.
fn turn(parts: &mut [Part], at: &mut usize, pen: &mut f64, cell: usize) {
    while let Some(part) = parts.get_mut(*at).filter(|part| part.cells.end <= cell) {
        part.interval[1] = *pen;
        *pen += part.edges[1];
        *at += 1;
        if let Some(next) = parts.get_mut(*at) {
            *pen += next.edges[0];
            next.interval[0] = *pen;
        }
    }
}

impl PaintJob {
    /// The parts of a line that needs nothing but cached glyphs, inline edges and
    /// the ends of its boxes, in the order of its cells.
    fn boxed_parts(&self, p: PreparedRef<'_>) -> Option<Vec<Part>> {
        let cells = &p.flow.cells;
        let justifies = p.styles[0].text_align == TextAlign::Justify
            && matches!(self.b.kind, BreakKind::Soft | BreakKind::Emergency);
        if !p.boxed_ltr
            || p.filter == BreakFilter::MinContent
            || self.first >= self.fit_end
            || justifies
        {
            return None;
        }
        let newline = usize::from(cells[self.end - 1].is_forced_break());
        let mut parts: Vec<Part> = Vec::new();
        let mut at = self.start;
        for (held, end) in [
            (Held::Trimmed, self.first),
            (Held::Text, self.fit_end),
            (Held::Trimmed, self.end - newline),
            (Held::Newline, self.end),
        ] {
            while at < end {
                let same = |i: usize| (p.itemization.context(i), p.flow.style(i));
                let (inline, style) = same(at);
                let mut until = at;
                while until < end
                    && same(until) == (inline, style)
                    && (until == at || !cells[until].begins_text())
                {
                    let kept = match held {
                        Held::Text => cells[until].is_text(),
                        // An edge keeps its space on the line.
                        _ => {
                            p.edge_width_at(until) == (0., 0.)
                                && (until < self.first || p.trims_ink(until, self.end))
                                && (held == Held::Newline || cells[until].ch() == ' ')
                        }
                    };
                    if !kept {
                        return None;
                    }
                    until += 1;
                }
                parts.push(Part {
                    held,
                    cells: at..until,
                    inline,
                    style,
                    edges: [0.; 2],
                    interval: [0.; 2],
                });
                at = until;
            }
        }
        Some(parts)
    }

    pub(super) fn try_paint_boxed_ltr(
        &mut self,
        p: PreparedRef<'_>,
        shaper: &mut dyn Shaper,
        budget: &mut Budget,
    ) -> Option<Poll<(Line, f64)>> {
        #[cfg(test)]
        if self.lookup_every_cell || self.whole_walk.is_some() {
            return None;
        }
        let mut parts = self.boxed_parts(p)?;
        let (needed, mut limit) =
            fast::simple_budget(self.end - self.start, self.synchronous, budget)?;
        for part in &parts {
            limit = limit.checked_sub(boxes(p, part.inline).count())?;
        }
        let mut slices = Vec::new();
        let caps = shaper.capabilities();
        let runs = fast::cached_runs(
            p,
            self.first..self.fit_end,
            caps,
            limit,
            |cache, indices| {
                slices.push(indices);
                cache.run.level.0 == 0
            },
        )?;
        if !budget.charge(needed) {
            return Some(Poll::Pending);
        }
        self.ends = None;
        #[cfg(test)]
        {
            self.steps += self.end - self.start;
        }

        let mut extent = extents(p.strut, &p.styles[0]);
        let mut run = runs.start;
        for part in parts.iter().filter(|part| part.held == Held::Text) {
            let [start, end] = [part.cells.start, part.cells.end].map(|cell| p.flow.byte(cell));
            while p.runs[run].run.bytes.end <= start {
                run += 1;
            }
            loop {
                let metrics = p.run_metrics(run, part.style);
                extent.include(extents(metrics, &p.styles[part.style]), 0.);
                if p.runs[run].run.bytes.end >= end {
                    break;
                }
                run += 1;
            }
        }
        for part in &parts {
            for index in boxes(p, part.inline) {
                for cell in [part.cells.start, part.cells.end - 1] {
                    let has_content = part.held == Held::Text;
                    let line = self.start..self.end;
                    self.pieces.observe(p, index, cell, line, has_content);
                }
            }
        }
        let mut piece = 0;
        while let Some(edges) = self.pieces.attachment(piece) {
            for (side, (cell, edge)) in edges.into_iter().enumerate() {
                let part = parts.partition_point(|part| part.cells.end <= cell);
                parts[part].edges[side] += edge.advance();
            }
            let style = p.itemization.boxes[self.pieces.box_index(piece)].style;
            extent.include(extents(p.style_font(style), &p.styles[style]), 0.);
            piece += 1;
        }
        (self.ascent, self.descent) = (extent.above, extent.below);
        if let Some(alignment) = &mut self.alignment {
            alignment.shifted = false;
        }

        // The advances add up exactly, whatever the order.
        self.used = p.prefix[self.fit_end] - p.prefix[self.first];
        let spare = self.available - self.used;
        let spare = if spare < -FIT_ALLOWANCE { 0. } else { spare };
        self.aligned = self.aligned_origin(p, 0, spare);
        let baseline = unit(self.ascent, Rounding::Trunc);
        self.glyphs
            .reserve_exact(slices.iter().map(|indices| indices.len()).sum());
        let mut pen = self.aligned + parts[0].edges[0];
        parts[0].interval[0] = pen;
        let mut part = 0;
        for (cache, indices) in p.runs[runs].iter().zip(slices) {
            let end = p.flow.index(cache.run.bytes.end).min(self.fit_end);
            let mut clusters = cache.glyphs[indices]
                .chunk_by(|a, b| a.cluster == b.cluster)
                .map(|cluster| (p.flow.index(cluster[0].cluster as usize), cluster))
                .peekable();
            while let Some((start, cluster)) = clusters.next() {
                let after = clusters.peek().map_or(end, |next| next.0);
                turn(&mut parts, &mut part, &mut pen, start);
                let source = p.flow.source_start(start)..p.flow.source_end(after - 1);
                fast::place_cluster(
                    &mut self.glyphs,
                    cluster,
                    &source,
                    cache.font,
                    baseline,
                    &mut pen,
                );
            }
        }
        turn(&mut parts, &mut part, &mut pen, self.end);
        let newline = self.end - 1;
        if p.flow.cells[newline].is_forced_break() && has_text_range(&p.flow, newline, p.settings) {
            let range = fast::newline_range(p, newline, &self.glyphs, pen, baseline);
            self.text_ranges = vec![range];
        }

        for part in &parts {
            let mut leaf = part.inline.and_then(|index| match part.held {
                Held::Text => Some(Leaf::Text(index)),
                Held::Newline => Some(Leaf::Tab(index)),
                Held::Trimmed => None,
            });
            let mut interval = part.interval;
            let (item, visual) = (part.cells.start, part.cells.start);
            for index in boxes(p, part.inline) {
                self.pieces
                    .place(index, part.cells.clone(), Some(baseline), &mut interval);
                if p.itemization.boxes[index].culled {
                    self.pieces.leaf(
                        index,
                        leaf,
                        item,
                        Some(0),
                        part.interval,
                        visual,
                        baseline,
                        part.style,
                    );
                } else {
                    leaf = Some(self.pieces.descendant(index));
                }
            }
        }
        while let Some(piece) = self.pieces.next(&p.itemization.boxes, &[]) {
            self.placed_pieces.push(piece);
        }
        Some(Poll::Ready(self.finish(p)))
    }
}

#[cfg(test)]
#[path = "boxed_tests.rs"]
mod tests;
