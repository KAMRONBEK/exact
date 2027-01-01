//! Draw cached runs directly on plain lines without inline boxes, tabs,
//! soft hyphens, justification or custom spacing.
use super::*;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;

struct SimpleLtrHeader {
    runs: Range<usize>,
    base: u8,
    mixed: bool,
    forced_break: Option<usize>,
}

impl PreparedCore {
    /// A fallback face can extend the strut under normal line height.
    pub(in crate::lines) fn plain_metrics(
        &self,
        runs: impl Iterator<Item = usize>,
    ) -> (LayoutUnit, LayoutUnit) {
        let style = &self.styles[0];
        let mut line = extents(self.strut, style);
        for run in runs {
            let extent = extents(self.run_metrics(run, 0), style);
            line.above = line.above.max(extent.above);
            line.below = line.below.max(extent.below);
        }
        (
            unit(line.above + line.below, Rounding::Ceil),
            unit(line.above, Rounding::Trunc),
        )
    }
}

/// Prove that the line can use cached glyphs and their advances directly
/// (`P11`, `LLP 1186.004` D2), streaming each cached run slice to `visit`.
#[allow(clippy::too_many_arguments)]
fn check_simple_ltr(
    p: PreparedRef<'_>,
    start: usize,
    end: usize,
    first: usize,
    fit_end: usize,
    b: BreakPoint,
    caps: ShaperCapabilities,
    glyph_limit: usize,
    mut visit: impl FnMut(&CachedRun, Range<usize>),
) -> Option<SimpleLtrHeader> {
    let [style] = p.styles.as_slice() else {
        return None;
    };
    if first >= fit_end || p.flow.has_place || p.flow.has_paint_positions {
        return None;
    }
    let (base, forced_break) = if p.plain_prefix_header {
        (p.default_base, None)
    } else {
        let base = p.base_at(start);
        let mut ink_end = end;
        while ink_end > fit_end && p.trims_ink(ink_end - 1, end) {
            ink_end -= 1;
        }
        let cells = &p.flow.cells;
        if base > 1
            || !p.plain_measure
            || !p.itemization.boxes.is_empty()
            || p.shape_failure.is_some()
            || style.vertical_align != VerticalAlign::Baseline
            || style.white_space == WhiteSpace::BreakSpaces
            || style.letter_spacing != LayoutUnit::ZERO
            || style.word_spacing != LayoutUnit::ZERO
            || (style.text_align == TextAlign::Justify
                && matches!(b.kind, BreakKind::Soft | BreakKind::Emergency))
            || (b.byte() < p.flow.text.len() && end > start && cells[end - 1].ch() == '\u{ad}')
            || ink_end != fit_end
            || !cells[first..fit_end].iter().all(|cell| cell.is_text())
        {
            return None;
        }
        let forced_break = (base == 0
            && fit_end + 1 == end
            && cells[end - 1].is_forced_break()
            && p.bidi.level(end - 1) == Some(0)
            && has_text_range(&p.flow, end - 1, p.settings))
        .then_some(end - 1);
        let tail_end = forced_break.unwrap_or(end);
        if (start..first).chain(fit_end..tail_end).any(|i| {
            let c = cells[i];
            !(c.is_text() || c.is_forced_break()) || has_text_range(&p.flow, i, p.settings)
        }) {
            return None;
        }
        (base, forced_break)
    };
    let mut mixed = false;
    let runs = cached_runs(p, first..fit_end, caps, glyph_limit, |cache, indices| {
        mixed |= cache.run.level.0 != base;
        visit(cache, indices);
        cache.run.level.0 <= 2
    })?;
    // X9 removals can inherit a different level for painting.
    if (base == 1 || mixed) && p.bidi.levels[first..fit_end].contains(&None) {
        return None;
    }
    if mixed {
        // L1 can reset a separator or trailing space inside a shaped run.
        use exact_text_tables::BidiClass::*;
        let classes = &p.bidi.original[first..fit_end];
        if classes.last() == Some(&WS)
            || classes
                .iter()
                .any(|c| matches!(c, B | S | LRI | RLI | FSI | PDI))
        {
            return None;
        }
    }
    Some(SimpleLtrHeader {
        mixed,
        runs,
        base,
        forced_break,
    })
}

/// The runs that hold these cells, if the line can use their cached glyphs and
/// `visit` takes each one.
pub(super) fn cached_runs(
    p: PreparedRef<'_>,
    cells: Range<usize>,
    caps: ShaperCapabilities,
    mut glyph_limit: usize,
    mut visit: impl FnMut(&CachedRun, Range<usize>) -> bool,
) -> Option<Range<usize>> {
    let bytes = p.flow.byte(cells.start)..p.flow.byte(cells.end);
    let start_run = p.runs.partition_point(|c| c.run.bytes.end <= bytes.start);
    let mut r = start_run;
    let mut covered = bytes.start;
    while covered < bytes.end {
        let cache = p.runs.get(r)?;
        let end = cache.run.bytes.end.min(bytes.end);
        if cache.run.bytes.start.max(bytes.start) != covered || end <= covered {
            return None;
        }
        let seg = covered..end;
        let edges = p.shaping_edges(cache, &seg, false);
        let style = &p.styles[cache.run.style];
        let LineSource::Cached(indices) =
            cache.line_source(style, seg, p.settings.joining, edges, caps)
        else {
            return None;
        };
        // One cell can supply more glyphs than a poll can visit.
        glyph_limit = glyph_limit.checked_sub(indices.len())?;
        if !visit(cache, indices) {
            return None;
        }
        covered = end;
        r += 1;
    }
    Some(start_run..r)
}

/// Places a cluster at the pen, and moves the pen by its advance.
#[inline]
pub(super) fn place_cluster(
    glyphs: &mut Vec<PlacedGlyph>,
    cluster: &[Glyph],
    source: &Range<usize>,
    font: FontId,
    baseline: LayoutUnit,
    pen: &mut f64,
) {
    let mut advance = 0.;
    let mut inline = *pen;
    for glyph in cluster {
        glyphs.push(PlacedGlyph {
            glyph: *glyph,
            source: source.clone(),
            font,
            inline: unit(inline, Rounding::Trunc),
            baseline,
        });
        inline += f64::from(glyph.advance);
        advance += f64::from(glyph.advance);
    }
    *pen += advance;
}

/// The rectangle of the newline that ends a line with these glyphs.
pub(super) fn newline_range(
    p: PreparedRef<'_>,
    cell: usize,
    glyphs: &[PlacedGlyph],
    pen: f64,
    baseline: LayoutUnit,
) -> PlacedTextRange {
    let gap = glyphs.last().map_or(LayoutUnit::ZERO, |last| {
        unit(
            pen - last.inline.to_f64() - f64::from(last.glyph.advance),
            Rounding::NearestAway,
        )
    });
    PlacedTextRange {
        byte: p.flow.cells[cell].byte(),
        glyphs_before: glyphs.len(),
        gap,
        advance: LayoutUnit::ZERO,
        range: LineTextRange {
            character: p.flow.cells[cell].ch(),
            source: p.flow.source(cell),
            position: LayoutPoint {
                x: unit(pen, Rounding::Trunc),
                y: baseline,
            },
            width: LayoutUnit::ZERO,
        },
    }
}

fn add_run_used(cache: &CachedRun, indices: Range<usize>, pen: &mut f64) {
    // Add clusters in logical order, preserving glyph order within a cluster.
    let clusters = cache.glyphs[indices].chunk_by(|a, b| a.cluster == b.cluster);
    let add = |cluster: &[Glyph]| {
        *pen += cluster.iter().map(|g| f64::from(g.advance)).sum::<f64>();
    };
    if cache.run.level.0 % 2 == 1 {
        clusters.rev().for_each(add);
    } else {
        clusters.for_each(add);
    }
}

pub(in crate::lines) fn simple_budget(
    cells: usize,
    synchronous: bool,
    budget: &Budget,
) -> Option<(u32, usize)> {
    let units = cells.max(1).div_ceil(STEPS_PER_CHARGE) as u32;
    if synchronous {
        Some((units, usize::MAX))
    } else if units <= 4 && units <= budget.remaining {
        Some((units, units as usize * STEPS_PER_CHARGE))
    } else {
        None
    }
}

pub(in crate::lines) fn simple_ltr_line_used(
    p: PreparedRef<'_>,
    start: usize,
    b: BreakPoint,
    origin: f64,
    caps: ShaperCapabilities,
    glyph_limit: usize,
) -> Option<(Range<usize>, f64)> {
    let end = p.flow.index(b.byte());
    let first = p.trim_start_at(start).min(end);
    let fit_end = p.trim_end_at(end).max(first);
    let mut pen = origin;
    let line = check_simple_ltr(
        p,
        start,
        end,
        first,
        fit_end,
        b,
        caps,
        glyph_limit,
        |run, indices| add_run_used(run, indices, &mut pen),
    )?;
    Some((line.runs, pen - origin))
}

/// Measure cached lines without allocating. Walking and painting use the
/// same eligibility check and metrics (LLP 1186.004 D2).
pub(in crate::lines) fn simple_ltr_line_range(
    p: PreparedRef<'_>,
    start: usize,
    b: BreakPoint,
    origin: f64,
    available: f64,
    caps: ShaperCapabilities,
) -> Option<(LineRange, f64)> {
    let (runs, used) = simple_ltr_line_used(p, start, b, origin, caps, usize::MAX)?;
    let (height, baseline) = p.plain_metrics(runs);
    let cells = start..p.flow.index(b.byte());
    let range = LineRange::measured(
        &p.flow,
        cells,
        b,
        line_width(used, available),
        height,
        baseline,
    );
    Some((range, used))
}

// A charge can end inside a cluster. Accumulate its advance separately
// from the pen to preserve the rounding of the slot painter.
pub(super) struct DirectLtr {
    indices: Range<usize>,
    cluster_end: usize,
    source: Range<usize>,
    inline: f64,
    advance: f64,
    baseline: LayoutUnit,
}

impl DirectLtr {
    #[cfg(test)]
    pub(super) fn remaining(&self) -> usize {
        self.indices.len()
    }

    pub(super) fn paint(
        &mut self,
        p: PreparedRef<'_>,
        run: usize,
        fit_end: usize,
        pen: &mut f64,
        out: &mut Vec<PlacedGlyph>,
    ) -> bool {
        let cache = &p.runs[run];
        let glyphs = &cache.glyphs[..self.indices.end];
        for i in self.indices.by_ref().take(STEPS_PER_CHARGE) {
            let glyph = glyphs[i];
            if i == self.cluster_end {
                self.cluster_end = i + 1;
                let tail = &glyphs[i + 1..];
                if tail
                    .first()
                    .is_some_and(|next| next.cluster == glyph.cluster)
                {
                    self.cluster_end += tail.partition_point(|next| next.cluster == glyph.cluster);
                }
                let start = p.flow.index(glyph.cluster as usize);
                let after = glyphs
                    .get(self.cluster_end)
                    .map_or(fit_end, |next| p.flow.index(next.cluster as usize));
                self.source = p.flow.source_start(start)..p.flow.source_end(after - 1);
                self.inline = *pen;
                self.advance = 0.;
            }
            out.push(PlacedGlyph {
                glyph,
                source: self.source.clone(),
                font: cache.font,
                inline: unit(self.inline, Rounding::Trunc),
                baseline: self.baseline,
            });
            self.inline += f64::from(glyph.advance);
            self.advance += f64::from(glyph.advance);
            if i + 1 == self.cluster_end {
                *pen += self.advance;
            }
        }
        self.indices.is_empty()
    }
}

impl PaintJob {
    pub(super) fn try_start_direct_ltr(&mut self, p: PreparedRef<'_>, shaper: &mut dyn Shaper) {
        #[cfg(test)]
        if self.lookup_every_cell || self.whole_walk.is_some() {
            return;
        }
        if !p.plain_prefix_header
            || p.flow.has_paint_positions
            || p.default_base != 0
            || !p.bidi.levels.is_empty()
            || self.first >= self.fit_end
            || !matches!(p.styles[0].text_align, TextAlign::Start | TextAlign::Left)
        {
            return;
        }
        let first_byte = p.flow.byte(self.first);
        let last_byte = p.flow.byte(self.fit_end);
        let Some(cache) = p.runs.get(self.run) else {
            return;
        };
        if cache.run.bytes.start > first_byte || last_byte > cache.run.bytes.end {
            return;
        }
        let seg = first_byte..last_byte;
        let edges = p.shaping_edges(cache, &seg, false);
        let LineSource::Cached(indices) = cache.line_source(
            &p.styles[0],
            seg,
            p.settings.joining,
            edges,
            shaper.capabilities(),
        ) else {
            return;
        };
        let ext = extents(p.run_metrics(self.run, 0), &p.styles[0]);
        self.ascent = self.ascent.max(ext.above);
        self.descent = self.descent.max(ext.below);
        self.ends = None;
        self.aligned = self.origin;
        self.x = self.origin;
        self.glyphs.reserve_exact(indices.len());
        self.phase = Phase::DirectLtr(DirectLtr {
            cluster_end: indices.start,
            indices,
            source: 0..0,
            inline: self.origin,
            advance: 0.,
            baseline: unit(self.ascent, Rounding::Trunc),
        });
    }

    pub(super) fn try_paint_simple_ltr(
        &mut self,
        p: PreparedRef<'_>,
        shaper: &mut dyn Shaper,
        budget: &mut Budget,
    ) -> Option<Poll<(Line, f64)>> {
        let (needed, limit) = simple_budget(self.end - self.start, self.synchronous, budget)?;
        #[cfg(test)]
        if self.lookup_every_cell || self.whole_walk.is_some() {
            return None;
        }
        let mut total_glyphs = 0;
        let mut first = None;
        let mut last = None;
        let slice = check_simple_ltr(
            p,
            self.start,
            self.end,
            self.first,
            self.fit_end,
            self.b,
            shaper.capabilities(),
            limit,
            |cache, indices| {
                total_glyphs += indices.len();
                let key = cache.run.bytes.start;
                first.get_or_insert((key, indices.clone()));
                last = Some((key, indices));
            },
        )?;
        // Only the first and last runs can be clipped by the line.
        let indices = |cache: &CachedRun| {
            for (key, range) in [&first, &last].into_iter().flatten() {
                if *key == cache.run.bytes.start {
                    return range.clone();
                }
            }
            0..cache.glyphs.len()
        };
        if !budget.charge(needed) {
            return Some(Poll::Pending);
        }
        self.ends = None;
        #[cfg(test)]
        {
            self.steps += (self.end - self.start).max(1);
        }
        let style = &p.styles[0];
        let base = slice.base;
        let runs = &p.runs[slice.runs.clone()];
        let (height, baseline) = p.plain_metrics(slice.runs);
        let direct = !slice.mixed
            && base == 0
            && matches!(
                style.text_align,
                TextAlign::Left | TextAlign::Start | TextAlign::Justify
            );
        let (aligned, precomputed_used) = if direct {
            (self.origin, None)
        } else {
            let mut end = self.origin;
            for run in runs {
                add_run_used(run, indices(run), &mut end);
            }
            let used = end - self.origin;
            let spare = self.available - used;
            let spare = if spare < -FIT_ALLOWANCE { 0. } else { spare };
            (self.aligned_origin(p, base, spare), Some(used))
        };
        let mut glyphs = Vec::with_capacity(total_glyphs);
        let mut pen = aligned;
        // The shaper supplies byte offsets. Only remapped text needs
        // the cell index at each cluster boundary.
        let identity = p.flow.has_identity_source();
        let boundary = |byte| if identity { byte } else { p.flow.index(byte) };
        let fit_end = p.flow.byte(self.fit_end);
        let mut draw = |cache: &CachedRun| {
            let mut end = boundary(cache.run.bytes.end.min(fit_end));
            let mut clusters = cache.glyphs[indices(cache)]
                .chunk_by(|a, b| a.cluster == b.cluster)
                .map(|cluster| (boundary(cluster[0].cluster as usize), cluster))
                .peekable();
            while let Some((start, cluster)) = clusters.next() {
                // The next source boundary is the next visual cluster in
                // LTR and the previous one in RTL. Glyph order never changes.
                let after = if cache.run.level.0 % 2 == 0 {
                    clusters.peek().map_or(end, |next| next.0)
                } else {
                    core::mem::replace(&mut end, start)
                };
                let source = if identity {
                    start..after
                } else {
                    p.flow.source_start(start)..p.flow.source_end(after - 1)
                };
                place_cluster(
                    &mut glyphs,
                    cluster,
                    &source,
                    cache.font,
                    baseline,
                    &mut pen,
                );
            }
        };
        if slice.mixed {
            // UAX #9 L2. Reverse runs at level one or above, keeping each
            // level-two group in order. The glyphs are already in visual order.
            for span in runs.chunk_by(|a, b| a.run.level.0 > 0 && b.run.level.0 > 0) {
                for group in span
                    .chunk_by(|a, b| a.run.level.0 == 2 && b.run.level.0 == 2)
                    .rev()
                {
                    group.iter().for_each(&mut draw);
                }
            }
        } else if base == 1 {
            runs.iter().rev().for_each(draw);
        } else {
            runs.iter().for_each(draw);
        }
        let used = precomputed_used.unwrap_or(pen - self.origin);
        let typed = line_width(used, self.available);
        let text_ranges = slice.forced_break.map_or_else(Vec::new, |i| {
            alloc::vec![newline_range(p, i, &glyphs, pen, baseline)]
        });
        let line = Line {
            bytes: p.flow.byte(self.start)..self.b.byte(),
            source: p.flow.source_start(self.start)..p.flow.source_end(self.end - 1),
            block: self.block,
            origin: unit(aligned, Rounding::Trunc),
            height,
            baseline,
            used: typed,
            available: unit(self.available, Rounding::NearestAway),
            scrollable_width: typed,
            selection_extension: None,
            discretionary: None,
            forced: self.b.kind == BreakKind::Forced,
            empty_inline_line: false,
            hanging: None,
            max_content_used: typed,
            shifted_baselines: false,
            glyphs,
            text_ranges,
            atomics: Vec::new(),
            pieces: Vec::new(),
            shape_failure: None,
        };
        Some(Poll::Ready((line, used)))
    }
}

#[cfg(test)]
#[path = "fast_tests.rs"]
mod tests;
