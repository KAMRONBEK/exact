//! Which items of a grid are laid out the same at the height of their content and at their row's.
use crate::leaf::may_align_baselines;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use crate::*;

/// How many boxes deep an item is looked into.
const LEVELS: u8 = 32;

/// What the boxes around one mean for it.
#[derive(Clone, Copy)]
struct Around {
    /// Its rows are definite before the height of the item is, and give a percentage the same
    /// height both times.
    grid: bool,
    /// The box is an item of a column.
    column: bool,
    /// It has a containing block in the item, which has the same final size both times.
    positioned: bool,
    left: u8,
}

/// Whether an item as high as its row is laid out there as it was at the height of its content.
/// That height is definite in the row (CSS Grid 2 §6.2), so a box can read it that found none
/// before. Only what is named here is known not to: any other kind of box, and any other way to
/// size one, has the item laid out again.
pub fn settled_in_row(tree: &dyn LayoutTree, arena: &FragmentArena, item: NodeKey) -> bool {
    let around = Around {
        grid: false,
        column: false,
        positioned: false,
        left: LEVELS,
    };
    // Nothing in the item takes a width from a height, or breaks its lines at one.
    tree.hints(item).intrinsic_depends_on_block == 0
        && arena.known(tree, item, 11, || settled(tree, item, around))
}

fn settled(tree: &dyn LayoutTree, node: NodeKey, around: Around) -> bool {
    let info = tree.node_info(node);
    let s = info.style;
    if s.display == Display::None {
        return true;
    }
    if s.position == Position::Absolute {
        return around.positioned;
    }
    // The summary of a box counts every one in it that is not among the plainest of these.
    if info.hints.unproven_natural_height == 0 {
        return true;
    }
    if !is_listed(&info, around, tree.calc_table()) {
        return false;
    }
    if info.has_leaf && !s.leaf_sizing.is_replaced() {
        let source = tree.leaf_source(node).flatten();
        return tree.text_style(node).properties.is_none()
            && source.is_some_and(|source| source.natural_block_is_final());
    }
    let Some(left) = around.left.checked_sub(1) else {
        return false;
    };
    let inside = Around {
        grid: around.grid || s.display == Display::Grid,
        column: s.display == Display::Flex && s.flex_direction.is_column(),
        positioned: around.positioned || s.position != Position::Static,
        left,
    };
    info.children.iter().all(|&ch| settled(tree, ch, inside))
}

/// The lengths of a box in flow that can read the height of the item once that is definite, one bit
/// for each cause. An edit that sets a new one tells the boxes above (`notify_block_reader`): the
/// box can have counted as a reader before, for a percentage height in a grid, which is allowed.
///
/// | field | where it is seen to |
/// | --- | --- |
/// | height and its limits | here: `stretch`, or a sum with a percentage; `is_listed`: a percentage |
/// | row gap; flex basis, in a column | here |
/// | `position`, top and bottom inset | here: a percentage moves a relative box; sticky is not known |
/// | `display`, rows of a grid | `is_listed`; no edit of them is known that needs to be told of |
/// | `flex-direction` | the flex basis of the items (`direction_decides_readers`) |
/// | `flex-wrap`, `writing`, ratio, columns, size of an image | `intrinsic_depends_on_block` |
/// | alignment, float, `order`, gutter | `is_listed`; they read no height |
/// | all others | they refer to a width, or to nothing |
pub(crate) fn readers_of_height(s: &BoxStyle, in_column: bool, calc: &CalcTable) -> u8 {
    let reads = |v: LengthValue| v.reads_basis(calc);
    let height = [s.size[1], s.min_size[1], s.max_size[1]]
        .iter()
        .any(|&v| v.is_stretch() || !v.is_percentage() && reads(v));
    let offset = match s.position {
        Position::Static => false,
        Position::Relative => reads(s.inset[0]) || reads(s.inset[2]),
        _ => true,
    };
    u8::from(height)
        | u8::from(reads(s.gap[1])) << 1
        | u8::from(in_column && reads(s.flex_basis)) << 2
        | u8::from(offset) << 3
}

/// Whether the style of a box in flow is on the list. What this leaves out has the item laid out
/// again because nobody has shown that it is safe, not because each kind is known to need it.
fn is_listed(info: &NodeInfo<'_>, around: Around, calc: &CalcTable) -> bool {
    let s = info.style;
    let kind = match s.display {
        Display::Block | Display::Flex => true,
        Display::Grid => !s.grid_container.projected_subgrid && keeps_rows(s, false, calc),
        _ => false,
    };
    let heights = [s.size[1], s.min_size[1], s.max_size[1]];
    kind && readers_of_height(s, around.column, calc) == 0
        && (around.grid || !heights.iter().any(|v| v.is_percentage()))
        && info.is_plain_item()
        && !s.has_gutter()
        && !may_align_baselines(s)
}
