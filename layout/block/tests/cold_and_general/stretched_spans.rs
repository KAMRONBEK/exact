//! Texts with spans in items whose height becomes definite.
use super::{resized_lines::lines, *};
use std::cell::RefCell;

/// The boxes of `page`, new or changed from `before`, and how often its last turn laid out the
/// lines of a text.
fn laid_out(page: &Node, before: Option<&Node>, fast: bool) -> (Vec<[f32; 4]>, usize) {
    fn restyle(job: &mut LayoutSession, key: NodeKey, node: &Node) {
        if *job.tree().style(key) != node.0 {
            job.txn_set_style(key, node.0.clone());
        }
        for (at, child) in node.2.iter().enumerate() {
            let key = job.tree().children(key)[at];
            restyle(job, key, child);
        }
    }
    let asked = Rc::new(RefCell::new(vec![]));
    let note = asked.clone();
    let noted = move |q: &Question| {
        note.borrow_mut().push(q.node);
        lines(q)
    };
    let solvers = match fast {
        true => registry().with_factory_beside_fast_paths(noted),
        false => registry().with_configured_factory(noted),
    };
    let mut tree = SimpleTree::default();
    let root = insert(&mut tree, None, before.unwrap_or(page));
    let mut job = LayoutReleases::default().into_job(1, 1, tree, solvers);
    job.set_shaper(Some(Box::new(DeterministicShaper::default())));
    job.begin_txn();
    if before.is_some() {
        lay_out(&mut job, root);
        job.settle();
        job.begin_txn();
        restyle(&mut job, root, page);
    }
    asked.borrow_mut().clear();
    lay_out(&mut job, root);
    let texts = asked.borrow().iter().filter(|&&node| node != root).count();
    (shown(&job, root), texts)
}

fn lay_out(job: &mut LayoutSession, root: NodeKey) {
    let slices = LayoutCheckpoints::default();
    let roots = [(root, viewport(), Solver::Flex)];
    let mut task = job.txn_revalidate_roots(&roots, &slices);
    slices
        .run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX))
        .unwrap();
    drop(task);
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
}

/// The boxes as a host reads them: what is inside a box that kept its size is kept beside it.
fn shown(job: &LayoutSession, root: NodeKey) -> Vec<[f32; 4]> {
    fn walk(job: &LayoutSession, id: FragmentId, at: LayoutPoint, out: &mut Vec<[f32; 4]>) {
        let f = job.arena().get(job.published_child(id));
        let value = |v: LayoutUnit| v.raw() as f32 / 64.;
        out.push([at.x, at.y, f.size.width, f.size.height].map(value));
        for child in f.children.iter() {
            walk(job, child.fragment, child.offset, out);
        }
    }
    let mut out = vec![];
    let root = job.accepted_fragment(root).unwrap();
    walk(job, root, LayoutPoint::default(), &mut out);
    out
}

/// A row with a column in it, which holds a text around `inside`.
fn row(inside: Vec<Node>) -> Node {
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    column.flex_grow = 1.;
    column.min_size[0] = px(0.);
    let text = Node(style(Display::Block), Source::Lines, inside);
    node(style(Display::Flex), vec![node(column, vec![text])])
}

fn span(inside: Vec<Node>) -> Node {
    Node(style(Display::Inline), Source::Lines, inside)
}

/// A flex basis that is definite makes the height of a column's item definite (CSS Flexbox 1 §9.8).
/// A percentage in a span is of that height, since a span contains no block (CSS 2 §10.1), so the
/// boxes are where they are without the span. Chromium and Firefox agree.
#[test]
fn a_percentage_in_a_span_is_of_the_height_of_the_item_around_it() {
    let half = LengthValue::Percent(0.5);
    let sized = |height| {
        let mut s = style(Display::InlineBlock);
        s.size = [px(20.), height];
        s
    };
    let mut at_least = sized(LengthValue::Auto);
    at_least.min_size[1] = half;
    let mut moved = sized(px(20.));
    moved.position = Position::Relative;
    moved.inset[0] = half;
    let page = |s: &BoxStyle, spans| {
        let mut inside = node(s.clone(), vec![]);
        for _ in 0..spans {
            inside = node(style(Display::Inline), vec![inside]);
        }
        let mut text = Node(style(Display::Block), Source::Lines, vec![inside]);
        text.0.flex_basis = px(0.);
        let mut column = style(Display::Flex);
        column.flex_direction = FlexDirection::Column;
        node(column, vec![text])
    };
    // The height of the text, and the box's top in it and height.
    let cases = [
        (sized(half), [16.015625, 4.796875, 8.]),
        (at_least, [16.015625, 4.796875, 8.]),
        (moved, [23.203125, 11.59375, 20.]),
    ];
    for (s, expected) in cases {
        for (spans, fast) in [(0, true), (1, true), (2, true), (1, false)] {
            let (found, _) = laid_out(&page(&s, spans), None, fast);
            let [text, inside] = [found[1], *found.last().unwrap()];
            assert_eq!([text[3], inside[1], inside[3]], expected, "{spans} spans");
        }
    }
}

/// The row gives the text the height that its lines have. Nothing in a plain span reads it.
#[test]
fn a_text_with_spans_is_laid_out_once_in_a_stretched_row() {
    for inside in [vec![], vec![span(vec![])], vec![span(vec![span(vec![])])]] {
        assert_eq!(laid_out(&row(inside), None, true).1, 1);
    }
}

/// A percentage height gives a picture in a span its width by its ratio, and so the grid around it
/// another one each time that the grid is laid out.
#[test]
fn a_picture_that_follows_the_height_in_a_span_is_laid_out_again() {
    let mut picture = style(Display::InlineBlock);
    picture.size[1] = LengthValue::Percent(1.);
    picture.padding[2] = LengthValue::Percent(0.1);
    let mut around = node(style(Display::Inline), vec![image(picture)]);
    around.0.size[1] = LengthValue::Percent(1.);
    let text = node(style(Display::Block), vec![around]);
    let mut row = style(Display::Flex);
    row.size[0] = px(90.);
    let grid = node(style(Display::Grid), vec![text]);
    let page = node(style(Display::Flex), vec![node(row, vec![grid])]);
    let [fast, general] = [true, false].map(|fast| laid_out(&page, None, fast).0);
    assert_eq!(fast, general);
}
