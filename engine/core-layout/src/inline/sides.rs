//! The padding and borders of the elements in a paragraph, on the lines.
//!
//! The left one is beside what is leftmost of the element on its line, and the right one beside what
//! is rightmost, whatever the direction of its texts. An element that wraps has the one of its start
//! on its first line and the one of its end on its last (CSS 2.2 §8.6). The lines are broken with them
//! beside the first and last text of the element. They move within a line, so the breaks stay.
use super::fragments::{baselines, Part};
use super::*;
use exact_core::{layout_seam::RunElement, style_ir::Direction};

/// The parts beside which an element has its left and right room, on the lines where the texts `at`
/// have it. The white space of a text whose words are on other lines counts only where the element
/// has nothing else.
pub(super) fn edges(
    parts: &[Part],
    texts: &Range<usize>,
    turned: bool,
    at: [usize; 2],
) -> [Option<usize>; 2] {
    let edge = |end: usize| {
        let mut held = parts.iter().filter(|part| part.text == at[end]);
        let line = if end == 0 { held.next() } else { held.last() }?.line;
        let outermost = |on: &dyn Fn(&Part) -> bool| match (end == 0) != turned {
            true => parts.iter().position(on),
            false => parts.iter().rposition(on),
        };
        let on = |part: &Part| part.line == line && texts.contains(&part.text);
        outermost(&|part| on(part) && !part.hangs).or_else(|| outermost(&on))
    };
    let edges = [edge(0), edge(1)];
    [edges[usize::from(turned)], edges[usize::from(!turned)]]
}

/// The room of these elements at the left and right of each part. An element whose end is not among the
/// first `ended` texts goes on below the lines.
pub(super) fn rooms(
    parts: &[Part],
    elements: impl Iterator<Item = RunElement>,
    ended: usize,
) -> Vec<[i32; 2]> {
    let mut rooms = vec![[0; 2]; parts.len()];
    for element in elements.filter(|element| element.room != [0.; 2]) {
        let edges = edges(parts, &element.runs, element.turned, element.at);
        for side in [0, 1] {
            let starts = (side == 0) != element.turned;
            if let Some(part) = edges[side].filter(|_| starts || element.at[1] < ended) {
                rooms[part][side] += (element.room[side] * 64.) as i32;
            }
        }
    }
    rooms
}

/// Moves the parts of the lines to where browsers have them. The first `ended` texts end on them.
/// Each part as it was and how far its letters move, if any do.
pub(super) fn settle(
    parts: &mut [Part],
    runs: &[OwnedTextRun],
    ended: usize,
) -> Option<Vec<(Part, i32)>> {
    let texts = runs.iter().enumerate().map(|(i, run)| RunElement {
        runs: i..i + 1,
        room: beside(run),
        turned: run.turned,
        at: [i; 2],
    });
    let was = rooms(parts, texts, ended);
    let elements = runs.iter().flat_map(|run| run.elements.iter().cloned());
    let now = rooms(parts, elements, ended);
    let mut by = 0;
    let moves = parts
        .iter_mut()
        .zip(was.iter().zip(&now))
        .map(|(part, (was, now))| {
            let old = *part;
            part.left = LayoutUnit::from_raw(part.left.raw() + by);
            by += now[0] - was[0];
            let moves = (old, by);
            by += now[1] - was[1];
            part.right = LayoutUnit::from_raw(part.right.raw() + by);
            moves
        });
    let moves: Vec<_> = moves.collect();
    moves.iter().any(|(_, by)| *by != 0).then_some(moves)
}

/// Whether the sides of an element can be elsewhere than the lines have them: if something goes from
/// right to left, or an element starts or ends with a text that did not take its room.
pub(super) fn moves(runs: &[OwnedTextRun], style: &ComputedStyle) -> bool {
    // Latin, Greek and Cyrillic letters, and the dashes and quotation marks between them.
    let left_to_right = |c| c < '\u{590}' || ('\u{2010}'..='\u{2027}').contains(&c);
    let turns = |run: &OwnedTextRun| {
        let inside = |e: &RunElement| e.at != [e.runs.start, e.runs.end - 1];
        run.elements.iter().any(|e| e.turned || inside(e))
            || !(run.text.is_ascii() || run.text.chars().all(left_to_right))
    };
    style.direction == Direction::Rtl || runs.iter().any(turns)
}

impl CoreLayoutDriver {
    /// The lines of a paragraph, if browsers have letters elsewhere on them.
    pub(super) fn settled(
        &self,
        paragraph: SlotId,
        lines: &[LineRecord],
    ) -> Option<Vec<LineRecord>> {
        let runs = self.text_runs.get(&paragraph)?;
        if runs.iter().all(|run| run.elements.is_empty())
            || !moves(runs, &self.nodes.find(&slot_key(paragraph))?.style)
        {
            return None;
        }
        let children = self.inline.as_ref()?.run_children.get(&paragraph)?;
        let texts = (0..)
            .zip(children)
            .map(|(number, &child)| (child, (number, None)));
        let mut parts = self.parts_of(paragraph, &texts.collect(), &baselines(lines))?;
        let (shown, ends) = (lines.last()?.source.end, self.ends_of(children));
        let ended = ends.partition_point(|end| *end <= shown);
        let moves = settle(&mut parts, runs, ended)?;
        let mut lines = lines.to_vec();
        for (number, line) in lines.iter_mut().enumerate() {
            let start = moves.partition_point(|(part, _)| part.line < number);
            let count = moves[start..].partition_point(|(part, _)| part.line == number);
            let moves = &moves[start..start + count];
            if moves.iter().all(|(_, by)| *by == 0) {
                continue;
            }
            for glyph in &mut line.glyphs {
                let x = glyph.position.x;
                let text = ends.partition_point(|end| *end <= glyph.source.start);
                let before = &moves[..moves.partition_point(|(part, _)| part.left <= x)];
                // An accent can stand where the next text begins.
                let own = before.iter().rfind(|(part, _)| part.text == text);
                let by = own.or(before.last()).map_or(0, |(_, by)| *by);
                glyph.position.x = x + LayoutUnit::from_raw(by);
            }
        }
        Some(lines)
    }
}
