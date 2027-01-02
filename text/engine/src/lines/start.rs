//! Breaking a line again without the lines before it.
use super::{LayoutUnit, LineJob, PreparedCore};

/// Where a line begins.
#[derive(Clone, Copy, Default)]
pub struct LineStart {
    start: usize,
    block: LayoutUnit,
    break_cursor: usize,
}

impl LineJob {
    /// Where the next line begins. Read it between two lines.
    pub fn line_start(&self) -> LineStart {
        LineStart {
            start: self.start,
            block: self.block,
            break_cursor: self.break_cursor,
        }
    }

    /// A job whose next line is the one that begins at `at`.
    pub fn from_line(at: LineStart) -> Self {
        Self {
            start: at.start,
            block: at.block,
            continuation: at.start > 0,
            break_cursor: at.break_cursor,
            ..Self::default()
        }
    }

    /// The next line stays at this block offset if its cells before `float` fit there,
    /// although its first word may not fit beside the float that stands after them.
    pub fn stay(mut self, block: LayoutUnit, float: usize) -> Self {
        self.block = block;
        self.stays = Some(float);
        self
    }
}

impl PreparedCore {
    /// The cell after a float at this source offset, if the line that starts at the byte
    /// `line` has content before the float. Removed spaces, empty inlines without edges and
    /// positioned boxes are no content.
    pub fn float_after_content(&self, line: usize, source: usize) -> Option<usize> {
        let flow = &self.flow;
        let cells = flow.index(line)..flow.cells.len();
        let end = cells.start
            + flow.cells[cells.clone()]
                .iter()
                .enumerate()
                .take_while(|&(i, _)| flow.source_start(cells.start + i) < source)
                .count();
        (cells.start..end)
            .any(|i| {
                let cell = &flow.cells[i];
                !(self.collapsible_space(i) || cell.is_place() || cell.is_undecorated_empty())
                    || flow.opening_decorations_at(cell.byte()).any(|edge| edge)
            })
            .then_some(end)
    }
}
