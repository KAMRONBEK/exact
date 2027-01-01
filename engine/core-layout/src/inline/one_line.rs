//! The padding and borders of the elements in a paragraph on one line.
//!
//! The left one is beside what is leftmost of the element and the right one beside what is rightmost,
//! whatever the direction of its texts (CSS 2.2 §8.6). The lines have them beside its first and last
//! text, because an element that wraps has them there. Their sum is the same, and so are the breaks.
use super::fragments::Part;
use super::*;
use exact_core::style_ir::Direction;

/// The leftmost (`side` 0) or rightmost part of these texts.
pub(super) fn edge(parts: &[Part], texts: Range<usize>, side: usize) -> Option<usize> {
    let own = |part: &Part| texts.contains(&part.3);
    match side {
        0 => parts.iter().position(own),
        _ => parts.iter().rposition(own),
    }
}

/// The room of elements at the left of this text, on a settled line.
pub(super) fn left_of(parts: &[Part], runs: &[OwnedTextRun], text: usize) -> f32 {
    let elements = (0..).zip(runs).flat_map(|(i, run)| {
        let own = move |&(count, [left, _], _): &(usize, [f32; 2], bool)| (i..i + count, left);
        run.elements.iter().map(own)
    });
    let here = |texts: Range<usize>| edge(parts, texts, 0).is_some_and(|i| parts[i].3 == text);
    let beside = elements.filter(|(texts, _)| here(texts.clone()));
    beside.map(|(_, left)| left).sum()
}

/// Moves the parts of a line to where browsers have them. Each part as it was, from left to right,
/// and how far its letters move, if any do.
pub(super) fn settle(parts: &mut [Part], runs: &[OwnedTextRun]) -> Option<Vec<(Part, i32)>> {
    parts.sort_unstable_by_key(|part| (part.1, part.2, part.3));
    // The room at the left and right of each part, as the line has it and as browsers do.
    let mut rooms = vec![[[0; 2]; 2]; parts.len()];
    for (i, run) in runs.iter().enumerate() {
        let elements = run
            .elements
            .iter()
            .map(|(count, room, _)| (1, *count, *room));
        for (now, count, room) in elements.chain([(0, 1, beside(run))]) {
            for side in [0, 1].into_iter().filter(|side| room[*side] != 0.) {
                let part = edge(parts, i..i + count, side)?;
                rooms[part][now][side] += (room[side] * 64.) as i32;
            }
        }
    }
    let mut by = 0;
    let moves = parts.iter_mut().zip(&rooms).map(|(part, [was, now])| {
        let old = *part;
        part.1 = LayoutUnit::from_raw(part.1.raw() + by);
        by += now[0] - was[0];
        let moves = (old, by);
        by += now[1] - was[1];
        part.2 = LayoutUnit::from_raw(part.2.raw() + by);
        moves
    });
    let moves: Vec<_> = moves.collect();
    moves.iter().any(|(_, by)| *by != 0).then_some(moves)
}

/// Whether letters of a paragraph can stand elsewhere than its lines have them: if an element with room
/// is in it and something goes from right to left.
pub(super) fn moves(runs: &[OwnedTextRun], style: &ComputedStyle) -> bool {
    // Latin, Greek and Cyrillic letters, and the dashes and quotation marks between them.
    let left_to_right = |c| c < '\u{590}' || ('\u{2010}'..='\u{2027}').contains(&c);
    let turns = |run: &OwnedTextRun| {
        run.elements.iter().any(|(_, _, rtl)| *rtl)
            || !(run.text.is_ascii() || run.text.chars().all(left_to_right))
    };
    style.direction == Direction::Rtl || runs.iter().any(turns)
}

impl CoreLayoutDriver {
    /// The line of a paragraph that has only one, for `end` bytes, if browsers have its letters
    /// elsewhere.
    pub(super) fn settled(
        &self,
        paragraph: SlotId,
        lines: &[LineRecord],
        end: usize,
    ) -> Option<Vec<LineRecord>> {
        let [line] = lines else { return None };
        let runs = self.text_runs.get(&paragraph)?;
        if line.source.end < end
            || runs.iter().all(|run| run.elements.is_empty())
            || !moves(runs, &self.nodes.find(&slot_key(paragraph))?.style)
        {
            return None;
        }
        let children = self.inline.as_ref()?.run_children.get(&paragraph)?;
        let texts = (0..)
            .zip(children)
            .map(|(number, &child)| (child, (number, None)));
        let moves = settle(&mut self.parts_of(paragraph, &texts.collect())?, runs)?;
        let ends = self.ends_of(children);
        let mut line = line.clone();
        for glyph in &mut line.glyphs {
            let x = glyph.position.x;
            let text = ends.partition_point(|end| *end <= glyph.source.start);
            let before = &moves[..moves.partition_point(|(part, _)| part.1 <= x)];
            // An accent can stand where the next text begins.
            let own = before.iter().rfind(|(part, _)| part.3 == text);
            let by = own.or(before.last()).map_or(0, |(_, by)| *by);
            glyph.position.x = x + LayoutUnit::from_raw(by);
        }
        Some(vec![line])
    }
}
