//! Whether a text shows all its words (`truncationchange`, LLP 1258.003 D4).
use super::{
    super::{slot_key, CoreLayoutDriver, NodeMeta},
    text_at_width, TypographicLeaf,
};
use exact_core::{
    layout_seam::{LayoutKind, MeasureFont},
    style_ir::TypographyRows,
    SlotId,
};
use exact_layout::*;
use exact_scene::text::line_offer;

/// Rounding moves a height by less than this, 1 px. No line is as low.
const ROUNDING: i32 = 64;

pub(super) fn cuts(
    leaf: &TypographicLeaf,
    room: [LayoutUnit; 2],
    ellipsis: bool,
) -> Result<bool, LeafFailure> {
    let Some(rows) = leaf.typography.as_ref() else {
        return Ok(false);
    };
    let [width, height] = room.map(LayoutUnit::raw);
    let text = &leaf.base;
    let measurer = text.measurer.borrow();
    let font = |rows| MeasureFont {
        size: text.font,
        typography: Some(rows),
        runs: leaf.runs.as_deref(),
    };
    if ellipsis && text.words(&measurer, font(rows))?.width > line_offer(width) {
        return Ok(true);
    }
    if rows.clamp == 0 {
        return Ok(false);
    }
    let lines = |rows| {
        text_at_width(&text.text, &measurer, font(rows), width, || Ok(None)).map(|m| m.height)
    };
    let shown = lines(rows)?.min(height);
    let all = lines(&TypographyRows { clamp: 0, ..*rows })?;
    Ok(all > shown.saturating_add(ROUNDING))
}

impl CoreLayoutDriver {
    pub(crate) fn text_is_cut(&self, id: SlotId) -> bool {
        let label = |kind| matches!(kind, LayoutKind::Text | LayoutKind::AbsentText);
        let meta = self.nodes.find(&slot_key(id));
        let Some(meta) = meta.filter(|meta| meta.participates && label(meta.kind)) else {
            return false;
        };
        let rows = meta.style.typography();
        // Only a clipped nowrap or pre line can end in an ellipsis.
        let ellipsis =
            matches!(rows.whitespace, 2 | 4) && rows.overflow != 0 && meta.style.overflow[0] != 0;
        if rows.clamp == 0 && !ellipsis {
            return false;
        }
        let Some(key) = meta.key else {
            return false;
        };
        let Some(room) = self.content_room(key) else {
            return false;
        };
        let ellipsis = ellipsis && room[0].raw() > 0;
        if self.is_tier2_text(meta.kind, &meta.style) {
            return self.shaped_text_is_cut(id, meta, rows.clamp, room, ellipsis);
        }
        let edges = meta.size.height - room[1];
        // Changing the words of a fixed box can leave its old leaf in the solver.
        if meta.leaf_stale {
            let leaf = self.make_leaf(id, meta.kind, &meta.style, &meta.text, meta.markdown);
            return leaf.cuts_text(room, edges, ellipsis).unwrap_or(false);
        }
        self.job
            .tree()
            .measured_leaf(key)
            .is_some_and(|leaf| leaf.cuts_text(room, edges, ellipsis).unwrap_or(false))
    }

    fn shaped_text_is_cut(
        &self,
        id: SlotId,
        meta: &NodeMeta,
        clamp: u32,
        room: [LayoutUnit; 2],
        ellipsis: bool,
    ) -> bool {
        let Some(&lines) = self
            .inline
            .as_ref()
            .and_then(|inline| inline.lines.get(&id))
        else {
            return false;
        };
        let [width, height] = room.map(LayoutUnit::raw);
        self.job.with_lines(lines, |lines| {
            let cut = |line: &LineRecord| {
                line.used.raw() > line_offer(width)
                    && !crate::inline::tightens(&meta.style, line, width)
            };
            if ellipsis && lines.iter().any(cut) {
                return true;
            }
            let Some(last) = lines.last().filter(|_| clamp > 0) else {
                return false;
            };
            let used = last.origin.y - lines[0].origin.y + last.height;
            if used.raw() > height.saturating_add(ROUNDING) {
                return true;
            }
            crate::inline::clamped(lines, clamp as usize, || {
                let laid = meta.key.map(|key| self.laid(id, key));
                laid.into_iter().flatten().map(str::len).sum()
            })
        })
    }
}
