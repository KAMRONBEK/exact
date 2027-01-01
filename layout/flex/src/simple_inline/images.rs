//! Images as items: their natural size and ratio give the sizes that their style leaves open.
use super::support::*;
use super::*;
use crate::item::keeps_width_at_a_height;

/// Whether the child is an image whose sizes are given or follow from its natural size and ratio.
/// Limits to its height do not reach an automatic width here.
#[cold]
#[inline(never)]
pub(super) fn image_child_is_simple(
    tree: &dyn LayoutTree,
    parent: &BoxStyle,
    a: usize,
    node: NodeKey,
    info: &NodeInfo<'_>,
    allowed: u8,
) -> bool {
    let s = info.style;
    let given = |v: LengthValue| v.is_nonneg_finite_px() || v.is_percentage();
    let limit = |v: LengthValue| v.is_auto() || given(v);
    let align = s.alignment_in(parent);
    s.leaf_sizing.is_replaced()
        && allowed & ALLOW_LEAF != 0
        && info.has_leaf
        && !info.has_text
        && info.children.is_empty()
        && info.is_plain_item()
        && info.deps.nan_lengths == 0
        && matches!(s.display, Display::Block | Display::Inline)
        && !s.has_odd_ratio()
        && !(s.size == [LengthValue::Auto; 2] && s.limits_width_by_ratio())
        && !(align == AlignItems::Baseline && a == 1 || align == AlignItems::LastBaseline)
        && s.size
            .into_iter()
            .chain(s.min_size)
            .chain(s.max_size)
            .all(limit)
        && (given(s.size[0]) || [s.min_size[1], s.max_size[1]] == [LengthValue::Auto; 2])
        && s.has_no_gutter()
        && tree.text_style(node).properties.is_none()
        && (tree.leaf_source(node).flatten()).is_some_and(|source| !source.text_can_overflow())
}

/// Whether the sizes that are not given follow from the source or the ratio. Beside a given width, so
/// does a height that is a percentage without a basis. For such a limit to the width, the natural
/// size and ratio stand in.
fn open_sizes_are_simple(s: &BoxStyle, size: [Option<U>; 2], basis: [Option<U>; 2]) -> bool {
    let unresolved = |v: LengthValue| v.is_percentage() && basis[0].is_none();
    (size[0].is_some() || s.size[0].is_auto())
        && (size[1].is_some()
            || s.size[1].is_auto()
            || size[0].is_some() && s.size[1].is_percentage())
        && !unresolved(s.min_size[0])
        && !unresolved(s.max_size[0])
}

/// Gives the images among the items of a resolved line what a text's box does not need: a width
/// from their height, in a column. Returns whether a height that the row gets later leaves their
/// widths, or `None` for an image that the general solver has to size.
#[cold]
#[inline(never)]
pub(super) fn settle_images(
    m: &ContainerMetrics,
    items: &mut [SimpleItem],
    tree: &dyn LayoutTree,
    env: EnvRevision,
    leaf_memos: &mut Pages<LeafMemo>,
) -> Option<bool> {
    let one_width = m.c_inner[0].is_some()
        && m.c_definite[0]
        && tree.style(m.node).flex_wrap == FlexWrap::Nowrap;
    let mut proved = true;
    for it in items.iter_mut().filter(|it| it.is_leaf()) {
        let s = tree.style(it.node);
        if !s.leaf_sizing.is_replaced() {
            continue;
        }
        // The general solver lays out a line that shrinks an image as wide as its style gives.
        proved &= m.a != 0
            || !it.stretch()
            || keeps_width_at_a_height(s, it.size[0].is_some(), it.basis_definite());
        let size = [it.size[0].get(), it.size[1].get()];
        if !size.contains(&None) {
            continue;
        }
        let src = tree.leaf_source(it.node).flatten()?;
        if !open_sizes_are_simple(s, size, m.item_basis) {
            return None;
        }
        if m.a == 0 && it.target != it.nat_w {
            it.set_measured_unconstrained(false);
        }
        if m.a == 0 || size[0].is_some() {
            continue;
        }
        // An image keeps its height where the line's width stretches it later, and its width
        // would follow a flexed height.
        if it.stretch() && !one_width || it.target != it.base {
            return None;
        }
        if it.stretch() {
            continue;
        }
        // A column as wide as its content does not read the width that a flex basis gives.
        if m.c_inner[0].is_none() && !s.flex_basis.is_auto() {
            return None;
        }
        let natural = it.nat_w + it.edges[0];
        if !it.basis_definite() {
            let width = it.cross_known.get().unwrap_or(it.clamp(0, natural));
            if width == natural {
                // Another image as large in whole units can have another ratio.
                it.tried = OptU::some(width);
                continue;
            }
            if width > natural || !it.cross_known.is_some() {
                return None;
            }
        }
        // The height gives the width, also where a limit to the width gave the height.
        let known = [None, Some(it.target)];
        let (width, ..) = measure_item_leaf(
            tree,
            it.node,
            src.as_ref(),
            env,
            known,
            it.edges,
            leaf_memos,
        )?;
        it.cross_known = OptU::some(it.clamp(0, width + it.edges[0]));
        it.tried = it.cross_known;
    }
    Some(proved)
}
