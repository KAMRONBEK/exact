use super::*;

impl Cutter<'_, '_> {
    pub(super) fn scan_lines(
        &mut self,
        frag: &Fragment,
        lines: LinesId,
        top: U,
        avoid: bool,
    ) -> Result<(), LayoutRefusal> {
        let ctx = self.ctx;
        // An inline placeholder can leave a zero-height line and a
        // positioned child on its containing block. Only the line
        // participates in the cut.
        let records = ctx.arena.lines(lines);
        let empty = frag.size.height == Z
            && records
                .iter()
                .all(|line| line.height == Z && line.glyphs.is_empty());
        for c in frag.children.iter() {
            let node = ctx.arena.borrow(c.fragment).node;
            let style = ctx.tree.style(node);
            if empty && positioned(style) {
                self.check(node, frag)?;
            } else if !is_inline(style) {
                return Err(refuse("lines beside a block across columns"));
            }
        }
        let text = ctx.tree.text_style(frag.node);
        let [orphans, widows] = [text.orphans, text.widows].map(|n| usize::from(n.0.get()));
        let boxes = line_output::line_boxes(&records);
        self.tallest = boxes.iter().fold(self.tallest, |t, &(_, h)| t.max(h));
        if let Some(&(first_top, first_height)) = boxes.first() {
            self.tallest = self.tallest.max(first_top + first_height);
        }
        let first = boxes.partition_point(|&(y, _)| top + y < self.start);
        // As the pinned browser breaks. It balances from a height that holds the lines that
        // `orphans` and `widows` keep together. Where too few lines are left for both, it keeps
        // `orphans` alone. After the first column, no line moves for `widows` that no column holds.
        let height = |from: usize, to: usize| match boxes[from..to] {
            [(top, _), .., (last, height)] => last + height - top,
            _ => Z,
        };
        let (lines, head) = (boxes.len(), orphans.min(boxes.len()));
        let last = lines.saturating_sub(widows);
        self.tallest = (self.tallest.max(height(0, head))).max(height(head.max(last), lines));
        let no_widows = self.later && height(last, lines) > self.end - self.start;
        let only_orphans = boxes.len() - first < orphans + widows;
        let content_top = top + frag.border.top + frag.padding.top;
        for j in first..boxes.len() {
            let (before, after) = (j - first, boxes.len() - j);
            // Before the first line the content before the break is the
            // box's own block-start edge.
            let fit = match j.checked_sub(1) {
                Some(previous) => top + boxes[previous].0 + boxes[previous].1,
                None => content_top,
            };
            let few_before = before < orphans;
            let few_after = after < widows && !no_widows && !(only_orphans && before == orphans);
            let appeal = if j == 0 {
                LAST_RESORT
            } else if avoid && few_after && !few_before {
                VIOLATES_AVOID_AND_WIDOWS
            } else if avoid {
                VIOLATES_AVOID
            } else if few_before || few_after {
                VIOLATES_LINES
            } else {
                PERFECT
            };
            let at = Break {
                owner: frag.node,
                ordinal: j as u32,
                forced: false,
            };
            self.push(
                Candidate {
                    whole_end: None,
                    pos: top + boxes[j].0,
                    fit,
                    appeal,
                    forced: false,
                    at,
                },
                false,
            );
            if self.done {
                return Ok(());
            }
        }
        let last = boxes.last().map_or(content_top, |&(y, h)| top + y + h);
        self.block_end(frag, top, last, avoid)
    }
}
