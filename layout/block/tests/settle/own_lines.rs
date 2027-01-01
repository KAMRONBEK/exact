//! Texts that the block solver breaks into lines. The fast paths hand those over one by one, and
//! no box around them goes to a frame.
use super::*;
use exact_layout_block::BlockFrame;
use std::{cell::RefCell, rc::Rc};

fn flex(direction: FlexDirection) -> BoxStyle {
    BoxStyle {
        display: Display::Flex,
        flex_direction: direction,
        ..block()
    }
}

/// The job that has laid `tree` out and settled it, and the boxes that it sent to frames since.
fn settled(tree: SimpleTree, page: NodeKey) -> (LayoutSession, Rc<RefCell<Vec<NodeKey>>>) {
    let (mut job, framed) = laid_out(tree, page);
    framed.take();
    job.settle();
    (job, framed)
}

/// The job that has laid `tree` out, and the boxes that it sent to frames.
fn laid_out(tree: SimpleTree, page: NodeKey) -> (LayoutSession, Rc<RefCell<Vec<NodeKey>>>) {
    let framed = Rc::new(RefCell::new(vec![]));
    let seen = framed.clone();
    let registry = registry().with_factory_beside_fast_paths(move |q| {
        seen.borrow_mut().push(q.node);
        (q.solver == Solver::Block).then(|| {
            let shaper = Box::new(DeterministicShaper::default());
            let frame = BlockFrame::new(&q.kind).with_font_services(shaper);
            Ok(Box::new(frame) as Box<dyn SolverFrame>)
        })
    });
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    job.set_shaper(Some(Box::new(DeterministicShaper::default())));
    job.begin_txn();
    lay_out(&mut job, page, space(200), true);
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    (job, framed)
}

/// A list of items, each with texts, laid out and settled in a window of 200.
struct List {
    job: LayoutSession,
    page: NodeKey,
    /// Each item with its texts.
    items: Vec<Vec<NodeKey>>,
    /// The boxes that went to frames.
    framed: Rc<RefCell<Vec<NodeKey>>>,
    /// What the last edit cost.
    spent: u32,
}

impl List {
    fn new(list: &BoxStyle, item: &BoxStyle, [items, texts]: [usize; 2]) -> Self {
        let mut tree = SimpleTree::default();
        let page = tree.insert(None, block());
        let list = tree.insert(Some(page), list.clone());
        let items = (0..items)
            .map(|_| {
                let item = tree.insert(Some(list), item.clone());
                let texts = (0..texts).map(|_| {
                    let text = tree.insert(Some(item), block());
                    tree.set_text(text, "a b".into());
                    text
                });
                let mut all = vec![item];
                all.extend(texts);
                all
            })
            .collect();
        let (job, framed) = settled(tree, page);
        List {
            job,
            page,
            items,
            framed,
            spent: 0,
        }
    }

    /// Changes a text and returns the boxes that went to frames for it.
    fn edit(&mut self, text: NodeKey, words: &str) -> Vec<NodeKey> {
        self.framed.take();
        self.job.begin_txn();
        self.job.txn_set_text(text, words.into());
        self.spent = lay_out(&mut self.job, self.page, space(200), true).1;
        while !self.job.commit_txn(&mut Budget::new(u32::MAX)) {}
        self.framed.take()
    }
}

/// The lines of the first layout stand, so the pass that settles its root sends no box to a frame,
/// not even one that has a height.
#[test]
fn a_list_of_texts_settles_without_frames() {
    let column = flex(FlexDirection::Column);
    let mut high = column.clone();
    high.size[1] = LengthValue::Px(80.);
    for item in [&column, &high, &block()] {
        let list = List::new(&column, item, [6, 2]);
        assert_eq!(list.framed.take(), []);
    }
}

/// The fast path leaves a row that wraps to the general solver, and that alone.
#[test]
fn a_box_that_the_fast_path_declines_settles_in_the_only_frame() {
    let mut wraps = flex(FlexDirection::Row);
    wraps.flex_wrap = FlexWrap::Wrap;
    let list = List::new(&flex(FlexDirection::Column), &wraps, [6, 2]);
    let framed = list.framed.take();
    let items: Vec<_> = list.items.iter().map(|item| item[0]).collect();
    assert!(!framed.is_empty());
    assert!(framed.iter().all(|node| items.contains(node)), "{framed:?}");
}

/// Such items are as wide as their texts. An edit that gives one of them another width goes to
/// frames only for texts: for their widths, which the next edits still know, and for their lines.
#[test]
fn an_edit_that_widens_an_item_goes_to_frames_for_texts_alone() {
    let column = flex(FlexDirection::Column);
    let mut centred = column.clone();
    centred.align_items = AlignItems::Center;
    let mut pushed = column.clone();
    pushed.margin[1] = LengthValue::Auto;
    let mut fitted = block();
    fitted.size[0] = LengthValue::Keyword(SizeKeyword::FitContent);
    for (list, item) in [(&centred, &column), (&column, &pushed), (&fitted, &column)] {
        let mut list = List::new(list, item, [6, 2]);
        let texts: Vec<_> = list.items.iter().flat_map(|i| i[1..].to_vec()).collect();
        let edited = list.items[3].clone();
        let mut goes_to = |words, only: &[NodeKey]| {
            let framed = list.edit(edited[1], words);
            assert!(
                framed.iter().all(|node| only.contains(node)),
                "{words}: {framed:?}"
            );
        };
        goes_to("a b c", &texts);
        goes_to("a", &edited[1..]);
        // Wider than the window, which makes the list that fits its content wider too.
        goes_to("a b c d e f g h i j k l m n", &texts);
    }
}

/// The pass keeps the exact widths of each item, though the list needs no minimum that is less than
/// one before it. So the first edit already ends at an item that another text keeps as wide.
#[test]
fn the_first_edit_in_an_item_that_stays_as_wide_asks_no_other_item() {
    let mut fitted = block();
    fitted.size[0] = LengthValue::Keyword(SizeKeyword::FitContent);
    let spent = [8, 32].map(|items| {
        let mut list = List::new(&fitted, &flex(FlexDirection::Column), [items, 2]);
        let edited = list.items[3].clone();
        let framed = list.edit(edited[1], "a");
        assert!(framed.iter().all(|&node| node == edited[1]), "{framed:?}");
        list.spent
    });
    assert_eq!(spent[0], spent[1]);
}

/// Around a text that is as wide as before, no box is asked for its widths.
#[cfg(debug_assertions)]
#[test]
fn an_edit_that_leaves_a_text_as_wide_asks_no_box_around_it() {
    let row = flex(FlexDirection::Row);
    let mut list = List::new(&flex(FlexDirection::Column), &row, [6, 2]);
    let text = list.items[3][1];
    list.edit(text, "c d");
    let before = list.job.widths_asked_alone();
    assert!(list.edit(text, "e f").iter().all(|&node| node == text));
    assert_eq!(list.job.widths_asked_alone(), before);
}

/// A grid is as wide as its cards, which are grids of texts themselves. An edit that gives a text
/// another width asks for the widths of the card around it, and takes those of the others as they
/// were.
#[test]
fn an_edit_in_a_card_does_not_ask_the_other_cards_for_their_widths() {
    let spent = [8, 32].map(|cards| {
        let mut list = BoxStyle {
            display: Display::Grid,
            ..block()
        };
        list.size[0] = LengthValue::Keyword(SizeKeyword::FitContent);
        list.grid.columns = vec![GridTrackSize::Fr(1.); 2];
        let card = BoxStyle {
            display: Display::Grid,
            ..block()
        };
        let mut list = List::new(&list, &card, [cards, 6]);
        let edited = list.items[3].clone();
        list.edit(edited[1], "a b c");
        let framed = list.edit(edited[1], "a");
        assert!(
            framed.iter().all(|node| edited.contains(node)),
            "{framed:?}"
        );
        list.spent
    });
    // To ask a card costs three charges for each text and three for itself.
    let each = (spent[1] - spent[0]) / 24;
    assert!(each < 21, "{each}");
}

/// An item in a column that the grid adds makes the grid as wide as its text, though each column
/// that the style names has a fixed width. A text that gets shorter makes the boxes around the grid
/// less wide, also where it is another item that adds the column.
#[test]
fn an_item_in_an_added_column_gives_the_boxes_around_the_grid_its_width() {
    use SizeKeyword::{FitContent, MaxContent};
    for (keyword, beside) in [(MaxContent, false), (FitContent, false), (MaxContent, true)] {
        let mut around = block();
        around.size[0] = LengthValue::Keyword(keyword);
        let mut grid = BoxStyle {
            display: Display::Grid,
            ..block()
        };
        grid.grid.columns = vec![GridTrackSize::Length(LengthValue::Px(20.))];
        let mut item = block();
        item.grid_item.placement[0][1] = GridLine::Span(2);
        let page = |words: &str| {
            let mut tree = SimpleTree::default();
            let page = tree.insert(None, block());
            let around = tree.insert(Some(page), around.clone());
            let grid = tree.insert(Some(around), grid.clone());
            let mut item = tree.insert(Some(grid), item.clone());
            if beside {
                // The first of the next two stands in the named column.
                [_, item] = [0, 1].map(|_| tree.insert(Some(grid), block()));
            }
            let text = tree.insert(Some(item), block());
            tree.set_text(text, words.into());
            (settled(tree, page).0, page, [around, grid, item, text])
        };
        let widths = |job: &LayoutSession, boxes: [NodeKey; 4]| {
            let layouts = boxes.map(|node| job.accepted_fragment(node).unwrap());
            layouts.map(|id| job.arena().get(id).size.width)
        };
        let (mut job, root, boxes) = page("aaaa bb cc");
        for words in ["aaaa bb", "aaaaa bb cc dd", "aaaa"] {
            job.begin_txn();
            job.txn_set_text(boxes[3], words.into());
            lay_out(&mut job, root, space(200), true);
            while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
            let (fresh, _, same) = page(words);
            assert_eq!(widths(&job, boxes), widths(&fresh, same), "{words}");
        }
    }
}

/// Items as wide as their texts ask each text for its widths and lay it out. A resize before the
/// page has settled keeps the widths, as one after that does, and only lays the texts out.
#[test]
fn an_early_resize_asks_no_text_for_its_widths() {
    let mut tree = SimpleTree::default();
    let page = tree.insert(None, block());
    let row = tree.insert(Some(page), flex(FlexDirection::Row));
    let texts: Vec<_> = (0..4)
        .map(|_| {
            let item = tree.insert(Some(row), block());
            let text = tree.insert(Some(item), block());
            tree.set_text(text, "one two three".into());
            text
        })
        .collect();
    let (mut job, framed) = laid_out(tree, page);
    let first = framed.take();
    for width in [190, 180] {
        job.begin_txn();
        lay_out(&mut job, page, space(width), true);
        while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
        let framed = framed.take();
        assert!(
            framed.len() <= texts.len() && first.len() > texts.len(),
            "{framed:?} {first:?}"
        );
    }
}
