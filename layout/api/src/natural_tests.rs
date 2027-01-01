use super::*;
use crate::SimpleTree;

/// A tree that counts the boxes read whole ([`LayoutTree::node_info`]).
struct Counted {
    tree: SimpleTree,
    read: Cell<usize>,
}

impl LayoutTree for Counted {
    fn node_info(&self, node: NodeKey) -> NodeInfo<'_> {
        self.read.set(self.read.get() + 1);
        self.tree.node_info(node)
    }
    fn natural_gen(&self) -> Option<u64> {
        self.tree.natural_gen()
    }
    fn hints(&self, node: NodeKey) -> SubtreeHints {
        self.tree.hints(node)
    }
    fn parent(&self, node: NodeKey) -> Option<NodeKey> {
        self.tree.parent(node)
    }
    fn children(&self, node: NodeKey) -> &[NodeKey] {
        self.tree.children(node)
    }
    fn style(&self, node: NodeKey) -> &BoxStyle {
        self.tree.style(node)
    }
    fn text_style(&self, node: NodeKey) -> &TextStyle {
        self.tree.text_style(node)
    }
    fn text(&self, node: NodeKey) -> &str {
        self.tree.text(node)
    }
    fn text_source(&self, node: NodeKey) -> (&str, Option<TextVersion>, &TextSourceId) {
        self.tree.text_source(node)
    }
    fn paragraph_limit(&self, node: NodeKey) -> Option<core::num::NonZeroU32> {
        self.tree.paragraph_limit(node)
    }
    fn epoch(&self, node: NodeKey) -> Epoch {
        self.tree.epoch(node)
    }
    fn deps(&self, node: NodeKey) -> &SubtreeDeps {
        self.tree.deps(node)
    }
    fn calc_table(&self) -> &CalcTable {
        self.tree.calc_table()
    }
    fn contains(&self, node: NodeKey) -> bool {
        self.tree.contains(node)
    }
    fn check_subtree(&self, root: NodeKey) -> Result<(), LayoutRefusal> {
        self.tree.check_subtree(root)
    }
    fn has_unread_keywords(&self, root: NodeKey) -> bool {
        self.tree.has_unread_keywords(root)
    }
    fn has_leaf_storage(&self) -> bool {
        self.tree.has_leaf_storage()
    }
    fn has_measured_leaf(&self, node: NodeKey) -> bool {
        self.tree.has_measured_leaf(node)
    }
    fn leaf_source(&self, node: NodeKey) -> Option<Option<&alloc::rc::Rc<dyn crate::MeasureLeaf>>> {
        self.tree.leaf_source(node)
    }
    fn retire_slot(&mut self) -> bool {
        self.tree.retire_slot()
    }
    fn mutations(&mut self) -> Option<&mut dyn crate::TreeMutations> {
        self.tree.mutations()
    }
}

fn column() -> BoxStyle {
    BoxStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        ..Default::default()
    }
}

/// Inserts columns in each other, `depth` deep and with `width` in each, and gives them from the
/// outside in. The innermost hold a box with a ratio, whose hint has all of them searched.
fn columns(
    tree: &mut SimpleTree,
    parent: Option<NodeKey>,
    depth: usize,
    width: usize,
) -> Vec<NodeKey> {
    let node = tree.insert(parent, column());
    let mut all = vec![node];
    if depth == 1 {
        let picture = BoxStyle {
            display: Display::Block,
            aspect_ratio: Some(AspectRatio::new(2., 1.)),
            ..Default::default()
        };
        tree.insert(Some(node), picture);
        return all;
    }
    for _ in 0..width {
        all.extend(columns(tree, Some(node), depth - 1, width));
    }
    all
}

#[test]
fn boxes_asked_from_the_outside_in_are_searched_once() {
    let mut tree = SimpleTree::default();
    let nest = columns(&mut tree, None, 7, 2);
    let read = Cell::new(0);
    let tree = Counted { tree, read };
    let (arena, asked) = (FragmentArena::default(), Asked::default());
    for &node in &nest {
        assert!(keep_that_none_changes(&tree, &arena, &asked, node));
    }
    let (read, boxes) = (tree.read.get(), nest.len());
    assert!((boxes..=2 * boxes).contains(&read), "{read} of {boxes}");
}

/// What is kept of a box does not answer for a child once that child is new, or its style or that
/// of its text is another.
#[test]
fn a_change_in_a_child_ends_what_is_kept_of_its_parent() {
    let wrapping = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..column()
    };
    let kept = || {
        let mut tree = SimpleTree::default();
        let nest = columns(&mut tree, None, 3, 1);
        let (arena, asked) = (FragmentArena::default(), Asked::default());
        assert!(keep_that_none_changes(&tree, &arena, &asked, nest[1]));
        (tree, arena, asked, nest[1], nest[2])
    };
    let (mut tree, arena, asked, parent, _) = kept();
    let child = tree.insert(Some(parent), wrapping.clone());
    assert!(!keep_that_none_changes(&tree, &arena, &asked, child));

    let (mut tree, arena, asked, _, child) = kept();
    tree.set_style(child, wrapping);
    assert!(!keep_that_none_changes(&tree, &arena, &asked, child));

    let (mut tree, arena, asked, _, child) = kept();
    let properties = Some(TextProperties::default().into());
    tree.set_text_style(
        child,
        TextStyle {
            properties,
            ..Default::default()
        },
    );
    assert!(!keep_that_none_changes(&tree, &arena, &asked, child));
}

/// A column around a row whose item holds a percentage height, which leaves the row as it is at the
/// height of its content: the column, the row, and the item and a box in it.
fn row_with_a_percentage() -> (SimpleTree, [NodeKey; 4]) {
    use LengthValue::{Auto, Percent, Px};
    let sized = |size, ratio: Option<AspectRatio>| BoxStyle {
        display: Display::Block,
        size,
        aspect_ratio: ratio,
        ..Default::default()
    };
    let mut tree = SimpleTree::default();
    let outer = tree.insert(None, column());
    let row = BoxStyle {
        display: Display::Flex,
        ..Default::default()
    };
    let row = tree.insert(Some(outer), row);
    let item = tree.insert(Some(row), column());
    tree.insert(Some(item), sized([Px(20.), Percent(0.5)], None));
    let inner = tree.insert(Some(item), column());
    let ratio = Some(AspectRatio::new(2., 1.));
    tree.insert(Some(inner), sized([Px(20.), Auto], ratio));
    (tree, [outer, row, item, inner])
}

fn reads_height(tree: &SimpleTree, arena: &FragmentArena, node: NodeKey) -> bool {
    reads_percent_inside(tree, arena, (node, &tree.node_info(node)), 1, true)
}

/// The search for what can change in a row keeps its answer for the row alone. To keep one for
/// each box in it costs a first layout more than the search.
#[test]
fn a_search_keeps_no_answer_for_the_boxes_in_a_row() {
    let (tree, [outer, row, item, inner]) = row_with_a_percentage();
    let arena = FragmentArena::default();
    assert!(!reads_height(&tree, &arena, outer));
    let gen = tree.natural_gen().unwrap();
    for slot in [WRAPPING_COLUMN_SLOT, MAY_CHANGE_SLOT] {
        let kept = [row, item, inner].map(|node| arena.natural_flag(node, gen, slot));
        assert_eq!(kept, [Some(false), None, None]);
    }
}

/// A wrapping column gives the row another width, unless it is out of the flow or in a box that is
/// not displayed. Its own searches, asked in between, change no answer.
#[test]
fn only_a_displayed_wrapping_column_in_the_flow_counts_as_a_reader() {
    for (display, position, counts) in [
        (Display::Flex, Position::Static, true),
        (Display::Flex, Position::Absolute, false),
        (Display::None, Position::Static, false),
    ] {
        let (mut tree, [outer, row, .., inner]) = row_with_a_percentage();
        let holder = BoxStyle {
            display,
            ..column()
        };
        let holder = tree.insert(Some(inner), holder);
        let wrapping = BoxStyle {
            flex_wrap: FlexWrap::Wrap,
            position,
            ..column()
        };
        tree.insert(Some(holder), wrapping);
        let arena = FragmentArena::default();
        assert_eq!(reads_height(&tree, &arena, outer), counts);
        assert_eq!(holds_wrapping_column(&tree, &arena, row), counts);
        assert!(!may_change_at_content_height(&tree, &arena, row));
        assert_eq!(reads_height(&tree, &arena, outer), counts);
    }
}
