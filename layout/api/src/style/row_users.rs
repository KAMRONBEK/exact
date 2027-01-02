//! Items that use their grid row even where another height leaves their width as it is.
use super::*;
use crate::{in_flow, wraps_as_column};

/// Whether `child` has a height that follows the one of a box of this style around it.
fn follows_height(parent: &BoxStyle, child: &BoxStyle, calc: &CalcTable) -> bool {
    let row = matches!(parent.display, Display::Flex | Display::InlineFlex)
        && !parent.flex_direction.is_column()
        && parent.flex_wrap == FlexWrap::Nowrap;
    let block = [child.size[1], child.min_size[1], child.max_size[1]];
    // A picture fills no area of a grid by itself (CSS Grid 2 §6.2).
    let fills = |(align, fills)| {
        fills && (row || align == AlignItems::Stretch || !child.leaf_sizing.is_replaced())
    };
    (row || parent.display.is_grid_like()) && fills(child.cross_alignment(parent, 1))
        || block.into_iter().any(|v| v.reads_basis(calc))
}

/// Whether a box of this style asks the boxes in it for their widths, and gives `child` a height
/// that follows its own.
fn hands_on_height(parent: &BoxStyle, child: &BoxStyle, calc: &CalcTable) -> bool {
    !is_given(child.size[0], calc) && follows_height(parent, child, calc)
}

fn is_given(length: LengthValue, calc: &CalcTable) -> bool {
    matches!(resolve_length(length, None, calc), Ok(Some(_)))
}

/// Whether a column of this size asks the items in it for their widths.
fn asks_items(track: &GridTrackSize, calc: &CalcTable) -> bool {
    match track {
        GridTrackSize::MinMax(pair) => asks_items(&pair.0, calc) || asks_items(&pair.1, calc),
        GridTrackSize::Length(v) => !is_given(*v, calc),
        GridTrackSize::MinLength(pair) => pair.iter().any(|&v| !is_given(v, calc)),
        _ => true,
    }
}

fn is_vertical_in(parent: &BoxStyle, child: &BoxStyle) -> bool {
    parent.writing.mode.is_vertical() != child.writing.mode.is_vertical()
}

/// Whether the height of a picture of this style can follow the one of a box around it.
pub(super) fn is_row_picture(style: &BoxStyle) -> bool {
    let is_fixed = |v: LengthValue| matches!(v, LengthValue::Px(_));
    let [size, min, max] = [style.size[1], style.min_size[1], style.max_size[1]];
    style.leaf_sizing.is_replaced()
        && !(is_fixed(size) && [min, max].iter().all(|v| v.is_auto() || is_fixed(*v)))
}

/// Whether the width of `node` always counts as one that its height gives. Chromium counts each
/// column that wraps and holds a box, vertical text on a horizontal page, box with a ratio and
/// picture that can read that height and is asked for its width, the picture even if that width is
/// given. In a grid with a column of a given width none may be asked. Without `pictures`, one of a
/// given width may be left out.
pub fn always_uses_row(tree: &dyn LayoutTree, node: NodeKey, pictures: bool) -> bool {
    uses_row(
        tree,
        &tree.node_info(node),
        pictures && tree.holds_row_pictures(),
    )
}

fn uses_row(tree: &dyn LayoutTree, node: &NodeInfo<'_>, pictures: bool) -> bool {
    // The hint includes every other such box.
    if !pictures && node.hints.intrinsic_depends_on_block == 0 {
        return false;
    }
    let style = node.style;
    let calc = tree.calc_table();
    let is_grid = style.display.is_grid_like();
    let container = &style.grid_container;
    let mut columns = style.grid.columns.iter().chain(&container.auto_tracks[0]);
    if is_grid && (container.auto_repeat[0].is_some() || !columns.all(|c| asks_items(c, calc))) {
        return false;
    }
    let uses = |&child: &NodeKey| {
        let child = tree.node_info(child);
        let inner = child.style;
        if !in_flow(inner) || inner.display == Display::None {
            false
        } else if is_vertical_in(style, inner) {
            is_grid || !inner.size.iter().any(|&v| is_given(v, calc))
        } else if inner.leaf_sizing.is_replaced() {
            follows_height(style, inner, calc)
        } else if inner.aspect_ratio.is_some() {
            hands_on_height(style, inner, calc)
        } else {
            !child.children.is_empty()
                && hands_on_height(style, inner, calc)
                && uses_row(tree, &child, pictures)
        }
    };
    let is_displayed = |&child: &NodeKey| tree.style(child).display != Display::None;
    wraps_as_column(style) && node.children.iter().any(is_displayed)
        || node.children.iter().any(uses)
}

impl SimpleTree {
    /// Reports the grids above `k` that go by [`always_uses_row`] of an item around `k`, which an
    /// edit of `k` can change while every size stays. Called before the edit and after it. Only a
    /// grid with a maximum height looks for pictures of a given width. It is told of each box that
    /// may hold one: to look here too would cost more than its check.
    #[inline]
    pub(super) fn tell_row_users(&self, k: NodeKey, on_crossed: &mut dyn FnMut(NodeKey)) {
        // With its only box, a column that wraps starts or stops to count.
        let is_only_box = |&column: &NodeKey| {
            let hidden = |&child: &NodeKey| self.style(child).display == Display::None;
            wraps_as_column(self.style(column))
                && self.children(column).iter().all(|c| *c == k || hidden(c))
        };
        let k = self.parent(k).filter(is_only_box).unwrap_or(k);
        let is_vertical = self
            .parent(k)
            .is_some_and(|p| is_vertical_in(self.style(p), self.style(k)));
        // The hint of horizontal text on a vertical page does not say that it uses its row.
        let hinted = is_vertical || self.hints(k).intrinsic_depends_on_block != 0;
        if hinted || self.holds_row_pictures {
            self.find_row_users(k, is_vertical, hinted, on_crossed);
        }
    }

    #[inline(never)]
    fn find_row_users(
        &self,
        k: NodeKey,
        is_vertical: bool,
        hinted: bool,
        on_crossed: &mut dyn FnMut(NodeKey),
    ) {
        let is_picture = self.style(k).leaf_sizing.is_replaced();
        let has_ratio = self.style(k).aspect_ratio.is_some();
        let mut uses = None;
        let mut at = k;
        while let Some(above) = self.parent(at) {
            let style = self.style(above);
            let limited = self.holds_row_pictures && !style.max_size[1].is_auto();
            if style.display.is_grid_like() && (hinted || limited) {
                let find =
                    || is_vertical || is_picture || has_ratio || always_uses_row(self, k, false);
                let may_hold = limited && !self.children(k).is_empty();
                if may_hold || *uses.get_or_insert_with(find) {
                    on_crossed(above);
                } else if !self.holds_row_pictures {
                    return;
                }
            }
            let hands_on = match at == k {
                true if is_vertical => true,
                true if is_picture => follows_height(style, self.style(k), &self.calc),
                _ => hands_on_height(style, self.style(at), &self.calc),
            };
            if !hands_on {
                return;
            }
            at = above;
        }
    }
}
