//! Resizes around a box that the fast path declines for its styles.
use super::*;

/// Boxes that the fast path declines, each with a style that lets it take the box, and the box to
/// give that style to, counted from the declined one.
fn declined_boxes() -> Vec<(Node, usize, BoxStyle)> {
    let words = |n| text(style(Display::Block), n);
    let plain = || style(Display::Block);
    let columns = |columns| {
        let mut s = style(Display::Grid);
        s.grid.columns = columns;
        s
    };
    let row = |align_items| BoxStyle {
        align_items,
        ..flex(FlexDirection::Row)
    };
    let ratio = BoxStyle {
        aspect_ratio: Some(AspectRatio::new(1., 1.)),
        ..sized(px(20.), LengthValue::Auto)
    };
    let holds_ratio = || block(vec![words(1), node(ratio.clone(), vec![])]);
    let last_baseline = BoxStyle {
        align_self: AlignSelf::LastBaseline,
        ..plain()
    };
    let fitted = sized(
        LengthValue::Keyword(SizeKeyword::FitContent),
        LengthValue::Auto,
    );
    let fixed = columns(vec![GridTrackSize::Length(px(60.))]);
    vec![
        (
            node(row(AlignItems::LastBaseline), vec![words(2), words(1)]),
            0,
            row(AlignItems::FlexStart),
        ),
        // No width is found for what holds the ratio.
        (
            node(
                BoxStyle {
                    align_items: AlignItems::FlexStart,
                    ..column()
                },
                vec![words(2), holds_ratio()],
            ),
            0,
            column(),
        ),
        (
            node(columns(vec![GridTrackSize::Auto]), vec![holds_ratio()]),
            0,
            fixed.clone(),
        ),
        (node(columns(vec![]), vec![words(2)]), 0, fixed.clone()),
        (
            node(
                columns(vec![GridTrackSize::FitContent(px(60.))]),
                vec![words(2)],
            ),
            0,
            fixed.clone(),
        ),
        (node(fixed, vec![text(last_baseline, 2)]), 1, plain()),
        (block(vec![node(fitted, vec![words(2)])]), 1, plain()),
    ]
}

/// A resize leaves only the box to the general solver, from the first resize on, and an edit that
/// lets the fast path take the box is seen.
#[test]
fn resizes_try_the_boxes_around_a_declined_one_again_only_after_an_edit() {
    let page = |width| {
        let size = [px(width), LengthValue::Auto];
        BoxStyle { size, ..column() }
    };
    let resize = |width| Edit::Style(0, page(width));
    for (n, (declined, at, taken)) in declined_boxes().into_iter().enumerate() {
        let mut inner = declined;
        for _ in 0..6 {
            let list = (0..10).map(|_| text(style(Display::Block), 3)).collect();
            inner = node(column(), vec![node(column(), list), inner]);
        }
        let root = node(page(300.), vec![inner]);
        // Each column stands before its list of ten, and that before what else it holds.
        let edit = || Edit::Style(1 + 6 * 12 + at, taken.clone());
        let resizes = || [290., 280., 270., 260., 250.].map(resize);
        let mut edits: Vec<_> = resizes().into();
        edits.push(edit());
        edits.extend([240., 230.].map(resize));
        let [work, _] = assert_fresh(root.clone(), &edits);
        assert_eq!(work[1..5], work[2..6], "{n}");
        edits.rotate_left(5);
        let [plain, _] = assert_fresh(root, &edits);
        assert!(work[1] * 3 < plain[8] * 4, "{n} {work:?} {plain:?}");
        assert!(work[8] <= plain[3], "{n} {work:?} {plain:?}");
    }
}

/// A resize lays out the columns twice, the second time at the height that the grid gave them. The
/// fast path leaves out the innermost one then, which it would have to size again, and in the next
/// resize still takes it at its content height.
#[test]
fn a_declined_column_is_not_tried_at_another_height_for_what_it_would_size() {
    let words = |n| text(style(Display::Block), n);
    let holds = |s, inner| {
        let mut inside = vec![words(3); 5];
        inside.push(node(inner, vec![]));
        node(s, inside)
    };
    let mut centred = style(Display::Block);
    (centred.margin[1], centred.margin[3]) = (LengthValue::Auto, LengthValue::Auto);
    let wider_than_the_page = holds(centred, sized(px(500.), px(5.)));
    let part_of_the_height = holds(
        sized(LengthValue::Auto, LengthValue::Percent(0.1)),
        sized(px(5.), LengthValue::Percent(0.5)),
    );
    let page = |width| BoxStyle {
        size: [px(width), LengthValue::Auto],
        ..grid(Display::Grid, 1)
    };
    let edits = [399., 398., 397., 396., 395.].map(|width| Edit::Style(0, page(width)));
    for held in [wider_than_the_page, part_of_the_height] {
        for (n, (declined, ..)) in declined_boxes().into_iter().enumerate() {
            let mut inside = vec![held.clone(); 12];
            inside.push(declined);
            let nested = (0..4).fold(inside, |inside, _| vec![node(column(), inside)]);
            let [work, _] = assert_fresh(node(page(400.), nested), &edits);
            assert!(work[1] * 4 < work[0] * 5, "{n} {work:?}");
            // The first resize also asks for the widths of the blocks, and keeps them.
            assert_eq!(work[2..5], work[3..], "{n}");
            assert!(work[2] <= work[1], "{n} {work:?}");
        }
    }
}

/// An edit finds no width for a grid whose items name their rows: it lays such a grid out so that
/// later edits stop at more boxes in it. The resizes after it find that width.
#[test]
fn resizes_find_a_width_that_the_edit_before_them_did_not() {
    let page = |width| BoxStyle {
        size: [px(width), px(400.)],
        position: Position::Relative,
        ..style(Display::Block)
    };
    let layer = BoxStyle {
        position: Position::Absolute,
        inset: [px(0.); 4],
        ..column()
    };
    let work = |row| {
        let button = || {
            let mut label = style(Display::Block);
            label.grid_item.placement = [GridLine::Line(1), row].map(|at| [at, GridLine::Auto]);
            let mut button = style(Display::Grid);
            button.grid.columns = vec![GridTrackSize::Auto];
            node(button, vec![text(label, 1)])
        };
        let mut buttons = flex(FlexDirection::Row);
        buttons.size[0] = LengthValue::Keyword(SizeKeyword::FitContent);
        let list = (0..10).map(|_| text(style(Display::Block), 3)).collect();
        let inside = vec![
            node(buttons, vec![button(), button()]),
            node(column(), list),
        ];
        // The first button's label stands in the page, the layer, the row and the button.
        let pair = |n| {
            [
                Edit::Text(4, 2 + n % 2),
                Edit::Style(0, page(299. - n as f32)),
            ]
        };
        let mut edits: Vec<_> = (0..14).flat_map(pair).collect();
        edits.extend([200., 190.].map(|width| Edit::Style(0, page(width))));
        let root = node(page(300.), vec![node(layer.clone(), inside)]);
        assert_fresh(root, &edits)[0].clone()
    };
    let [named, unnamed] = [GridLine::Line(1), GridLine::Auto].map(work);
    let dearest = |work: &[u32]| work[2..29].iter().step_by(2).max().copied();
    assert!(
        dearest(&named) <= dearest(&unnamed),
        "{named:?} {unnamed:?}"
    );
    assert_eq!(named[29..], unnamed[29..], "{named:?} {unnamed:?}");
}

/// The fast path lays out the item that grows before it declines the box beside it. The layout it
/// leaves is not one whose boxes have records.
#[test]
fn an_edit_shows_in_an_item_that_grows_beside_a_declined_box() {
    let words = |n| text(style(Display::Block), n);
    let grows = |direction| BoxStyle {
        flex_grow: 1.,
        ..flex(direction)
    };
    let share = || sized(LengthValue::Auto, LengthValue::Percent(0.5));
    for (declined, at, taken) in declined_boxes() {
        for direction in [FlexDirection::Row, FlexDirection::Column] {
            for (height, least_height) in [(px(300.), px(0.)), (LengthValue::Auto, px(300.))] {
                let mut outer = flex(FlexDirection::Column);
                (outer.size[1], outer.min_size[1]) = (height, least_height);
                let inside = vec![
                    block(vec![words(2), node(share(), vec![words(1)])]),
                    text(share(), 3),
                ];
                let items = vec![node(grows(direction), inside), declined.clone(), words(3)];
                let edits = [
                    Edit::Text(4, 9),
                    Edit::Text(4, 90),
                    Edit::Text(6, 40),
                    Edit::Style(8 + at, taken.clone()),
                    Edit::Text(4, 9),
                    Edit::Text(6, 8),
                    Edit::Text(4, 70),
                ];
                let root = block(vec![node(outer, items)]);
                assert_fresh(root, &edits);
            }
        }
    }
}

/// Two boxes of one resize are left to the general solver. The second goes on with a scrolled
/// layout, so it starts with its text and must not count that to the run of the first.
#[test]
fn a_box_handed_over_after_another_has_a_run_of_its_own() {
    let port = BoxStyle {
        overflow: [Overflow::Hidden; 2],
        ..sized(LengthValue::Auto, px(85.))
    };
    let narrow = BoxStyle {
        max_size: [px(74.), LengthValue::Auto],
        ..style(Display::Block)
    };
    let ratio = BoxStyle {
        aspect_ratio: Some(AspectRatio::new(0.5, 1.)),
        ..style(Display::Block)
    };
    let column = |width| BoxStyle {
        size: [width, LengthValue::Auto],
        ..flex(FlexDirection::Column)
    };
    let rest = node(style(Display::Block), vec![node(ratio, vec![])]);
    let root = node(
        column(LengthValue::Auto),
        vec![node(port, vec![text(narrow, 5)]), rest],
    );
    assert_fresh(root, &[Edit::Text(2, 6), Edit::Style(0, column(px(500.)))]);
}

/// Resizes after an edit leave only the declined box to the general solver, as if there had been no
/// edit. Where the box around the edit clips, the boxes above it are not laid out for the edit.
#[test]
fn resizes_hand_over_one_box_after_an_edit() {
    let page = |width| {
        let size = [px(width), LengthValue::Auto];
        BoxStyle { size, ..column() }
    };
    let resizes = || [290., 280., 270., 260., 250.].map(|width| Edit::Style(0, page(width)));
    let mut edits: Vec<_> = (0..5).map(|n| Edit::Text(2, 2 + n)).collect();
    edits.extend(resizes());
    for overflow in [Overflow::Visible, Overflow::Hidden] {
        for (n, (declined, ..)) in declined_boxes().into_iter().enumerate() {
            let mut port = sized(px(50.), px(30.));
            port.overflow = [overflow; 2];
            let port = node(port, vec![text(style(Display::Block), 1)]);
            let nested = (0..6).fold(declined, |inner, _| {
                let list = (0..10).map(|_| text(style(Display::Block), 3)).collect();
                node(column(), vec![node(column(), list), inner])
            });
            let root = node(page(300.), vec![port, nested]);
            let [plain, _] = assert_fresh(root.clone(), &resizes());
            let [edited, _] = assert_fresh(root, &edits);
            assert!(edited[6] * 10 < plain[1] * 11, "{n} {edited:?} {plain:?}");
            assert_eq!(edited[7..], plain[2..], "{n} {edited:?} {plain:?}");
        }
    }
}

/// The fast path declines a scrolled box in the resize right after edits that it held, and takes it
/// in the resizes after that one. They ask as much as if there had been no edit.
#[cfg(debug_assertions)]
#[test]
fn resizes_take_a_scrolled_box_again_soon_after_edits_in_it() {
    let page = |width| BoxStyle {
        size: [px(width), px(400.)],
        ..column()
    };
    let port = BoxStyle {
        flex_grow: 1.,
        flex_basis: LengthValue::Percent(0.),
        min_size: [LengthValue::Auto, px(0.)],
        overflow: [Overflow::Hidden; 2],
        ..style(Display::Block)
    };
    let row = || block(vec![text(style(Display::Block), 3)]);
    let list = node(column(), (0..31).map(|_| row()).collect());
    let root = node(page(300.), vec![node(port, vec![list])]);
    let resizes = || [290., 280., 270., 260., 250.].map(|width| Edit::Style(0, page(width)));
    assert_fresh(root.clone(), &resizes());
    let plain = QUESTIONS.take();
    let mut edits: Vec<_> = (0..4).map(|n| Edit::Text(4 + 2 * n, 60)).collect();
    edits.extend(resizes());
    assert_fresh(root, &edits);
    let edited = QUESTIONS.take();
    assert_eq!(edited[6..], plain[2..], "{edited:?} {plain:?}");
}

/// A column keeps no layout that the general solver made of vertical text at its content height:
/// the padding reads the height, once that is definite.
#[test]
fn a_resize_lays_out_vertical_text_at_a_height_that_becomes_definite() {
    let mut vertical = flex(FlexDirection::Column);
    vertical.writing.mode = WritingMode::VerticalRl;
    let mut padded = style(Display::Block);
    padded.padding[3] = LengthValue::Percent(0.05);
    let words = block(vec![text(style(Display::Block), 1)]);
    let line = row(vec![node(vertical, vec![node(padded, vec![]), words])]);
    let root = block(vec![node(flex(FlexDirection::Column), vec![line])]);
    let page = |width| Edit::Style(0, sized(px(width), LengthValue::Auto));
    assert_fresh(root, &[page(300.), page(200.)]);
}

/// Resizes that find no box like the vertical one above look for none again. They do once a box
/// changes its style, is shown, becomes an image or is added, and after a turn is taken back.
#[test]
fn resizes_look_again_for_a_box_that_reads_its_height_after_an_edit() {
    let page = |width| Edit::Style(0, sized(px(width), LengthValue::Auto));
    let plain = flex(FlexDirection::Column);
    let mut vertical = plain.clone();
    vertical.writing.mode = WritingMode::VerticalRl;
    let hidden = BoxStyle {
        display: Display::None,
        ..plain.clone()
    };
    let mut padded = style(Display::Block);
    padded.padding[3] = LengthValue::Percent(0.05);
    let mut image = style(Display::Block);
    image.leaf_sizing = LeafSizing::Replaced {
        ratio_from_host: true,
    };
    let tree = |of: &BoxStyle| {
        let words = block(vec![text(style(Display::Block), 1)]);
        let line = row(vec![node(
            of.clone(),
            vec![node(padded.clone(), vec![]), words],
        )]);
        let inside = vec![line, declined_boxes().remove(0).0];
        block(vec![node(plain.clone(), inside)])
    };
    let set = |of: &BoxStyle| Edit::Style(3, of.clone());
    let undone = Edit::Undone(vec![set(&plain), page(250.), page(240.)]);
    let added = vec![
        Edit::Add(2, vertical.clone()),
        Edit::Move(4, 10, 0),
        Edit::Move(5, 10, 1),
    ];
    for (first, edit) in [
        (&plain, set(&vertical)),
        (&hidden, set(&vertical)),
        (&vertical, undone),
        (&plain, Edit::AtOnce(added)),
        (&plain, Edit::Style(6, image)),
    ] {
        let edits = [page(300.), page(280.), edit, page(200.), page(180.)];
        assert_fresh(tree(first), &edits);
    }
}

/// A word wider than its box is left to the general solver, which reports how far it shows. It is
/// laid out at its content height and again at the height of the row, the second time without a
/// pass of its own. That run must not be the one of the box around it, recorded in between.
#[test]
fn a_text_handed_over_twice_has_a_run_of_its_own() {
    let item = |children| {
        let grows = BoxStyle {
            flex_grow: 1.,
            ..sized(px(30.), LengthValue::Auto)
        };
        node(grows, children)
    };
    let tall = block(vec![
        text(style(Display::Block), 0),
        node(sized(LengthValue::Auto, px(26.)), vec![]),
    ]);
    let mut items = vec![item(vec![]); 4];
    items.push(item(vec![text(style(Display::Block), 1)]));
    items.push(item(vec![tall]));
    let root = block(vec![block(vec![node(flex(FlexDirection::Row), items)])]);
    let page = |width| Edit::Style(0, sized(px(width), LengthValue::Auto));
    assert_fresh(root, &[page(230.), page(250.), page(230.)]);
}

/// A block that has recorded a child finds that the next, left to the general solver, has an
/// absolute box of the block's own. The block then declines too and is left to that solver whole,
/// so nothing that it recorded may stay.
#[test]
fn a_block_left_to_the_general_solver_takes_its_records_back() {
    for (Node(s, source, mut inside), ..) in declined_boxes() {
        let mut absolute = sized(px(10.), px(10.));
        absolute.position = Position::Absolute;
        inside.push(node(absolute, vec![]));
        let mut holds = style(Display::Block);
        holds.position = Position::Relative;
        let first = block(vec![text(style(Display::Block), 2)]);
        let root = block(vec![
            block(vec![text(style(Display::Block), 1)]),
            node(holds, vec![first, Node(s, source, inside)]),
        ]);
        let page = |width| Edit::Style(0, sized(px(width), LengthValue::Auto));
        let edits = [page(230.), page(250.), Edit::Text(5, 4), page(230.)];
        assert_fresh(root, &edits);
    }
}

/// An edit in a scrolled box stops there, also after a resize that left the box around it to the
/// general solver: that box and what it recorded name the same run.
#[test]
fn an_edit_in_a_box_handed_over_stops_at_a_scrolled_box_in_it() {
    let page = |width| BoxStyle {
        size: [px(width), LengthValue::Auto],
        ..column()
    };
    for (n, (Node(s, source, mut inside), ..)) in declined_boxes().into_iter().enumerate() {
        let port = BoxStyle {
            overflow: [Overflow::Hidden; 2],
            ..sized(px(50.), px(30.))
        };
        inside.insert(0, node(port, vec![text(style(Display::Block), 1)]));
        let list = (0..30).map(|_| text(style(Display::Block), 3)).collect();
        let root = node(
            page(300.),
            vec![Node(s, source, inside), node(column(), list)],
        );
        let resize = Edit::Style(0, page(290.));
        let [alone, _] = assert_fresh(root.clone(), &[Edit::Text(3, 2)]);
        let [after, _] = assert_fresh(root, &[resize, Edit::Text(3, 2)]);
        assert!(after.last() <= alone.last(), "{n}: {after:?} {alone:?}");
    }
}

/// An edit in a card of a fixed size stops there, so the layouts of the boxes around it still hold
/// the old text. With so many boxes beside the card they are not brought up to date, and a resize
/// must not leave the declined one to the general solver, which would take its layout as it is.
#[test]
fn a_resize_after_an_edit_shows_the_new_text_in_a_declined_box() {
    let page = |width| sized(px(width), LengthValue::Auto);
    let ratio = BoxStyle {
        aspect_ratio: Some(AspectRatio::new(3., 1.)),
        ..style(Display::Block)
    };
    let card = node(
        sized(px(90.), px(50.)),
        vec![text(style(Display::Block), 1)],
    );
    let mut list = vec![card];
    list.resize(600, node(style(Display::Block), vec![]));
    let half = node(page(150.), vec![node(ratio, vec![block(list)])]);
    let edits = [Edit::Text(5, 3), Edit::Style(0, page(200.))];
    assert_fresh(node(page(300.), vec![half]), &edits);
}

/// Around an edited text stand more boxes than are renewed for a resize. The next one is at a
/// width at which the fast path declines the grid around them.
#[test]
fn a_box_handed_over_after_many_boxes_around_an_edit_were_laid_out_again() {
    let width = |width| Edit::Style(0, sized(px(width), LengthValue::Auto));
    let words = |words| text(style(Display::Block), words);
    for levels in 10..20 {
        let nest = (0..levels).fold(words(997), |inner, _| block(vec![inner]));
        let page = block(vec![node(grid(Display::Grid, 2), vec![nest, words(1)])]);
        assert_fresh(page, &[Edit::Text(levels + 2, -2), width(145.), width(60.)]);
    }
}

/// The first resize after an edit leaves its records for the next one, which hands the column over.
#[test]
fn a_box_handed_over_soon_after_an_edit_in_it_shows_the_edit() {
    let width = |width| Edit::Style(0, sized(px(width), LengthValue::Auto));
    let column = || flex(FlexDirection::Column);
    let words = |words| text(style(Display::Block), words);
    let held = || node(sized(LengthValue::Auto, px(20.)), vec![words(9)]);
    for (inside, at) in [(words(9), 2), (held(), 3)] {
        for (first, last) in [(300., 200.), (200., 200.), (500., 200.)] {
            let page = node(
                sized(px(first), LengthValue::Auto),
                vec![node(flex(FlexDirection::Row), vec![inside.clone()])],
            );
            let edits = [
                Edit::Style(1, column()),
                Edit::Text(at, 2),
                Edit::Text(at, 7),
                width(400.),
                width(last),
                Edit::Text(at, 3),
                width(500.),
                width(last),
            ];
            assert_fresh(page, &edits);
        }
    }
}

/// An edit leaves both boxes to the general solver for its records, and a resize does not: it lays
/// them out as it does an automatic column and a box without automatic margins.
#[test]
fn a_resize_lays_out_what_only_an_edit_declines() {
    let words = |n| text(style(Display::Block), n);
    let grid = |columns| {
        let mut s = style(Display::Grid);
        s.grid.columns = columns;
        node(s, vec![words(9), block(vec![words(6)])])
    };
    let centered = |margin| {
        let mut s = sized(px(80.), LengthValue::Auto);
        s.position = Position::Absolute;
        s.inset = [px(0.); 4];
        [s.margin[1], s.margin[3]] = [margin; 2];
        let mut around = flex(FlexDirection::Column);
        around.position = Position::Relative;
        node(around, vec![words(9), node(s, vec![words(6)])])
    };
    let page = |width| Edit::Style(0, sized(px(width), LengthValue::Auto));
    let edits = [page(230.), page(250.), Edit::Text(2, 7), page(210.)];
    for boxes in [
        [grid(vec![]), grid(vec![GridTrackSize::Auto])],
        [centered(LengthValue::Auto), centered(px(0.))],
    ] {
        let [declined, plain] = boxes.map(|inner| {
            let root = block(vec![inner]);
            let [cold, _] = assert_fresh(root, &edits);
            [cold[1], cold[2], cold[4]]
        });
        assert_eq!(declined, plain);
    }
}

/// Back at its first width the page has its layout from the cache, and nothing of the resize
/// before is recorded. An edit then finds each box as that first layout left it, also one that
/// only the general solver lays out.
#[test]
fn an_edit_after_a_resize_back_keeps_the_width_of_a_declined_box() {
    let page = |width| BoxStyle {
        size: [px(width), LengthValue::Auto],
        ..style(Display::Block)
    };
    // The fast path declines an item whose content is higher than its flex basis.
    let item = BoxStyle {
        flex_basis: px(0.),
        ..style(Display::Block)
    };
    let hidden = || text(style(Display::None), 1);
    let words = |words| text(style(Display::Block), words);
    let grid = node(style(Display::Grid), vec![words(2)]);
    let around = |items| node(page(320.), vec![node(flex(FlexDirection::Column), items)]);
    let trees = [
        (around(vec![grid, node(item.clone(), vec![hidden()])]), 3),
        (around(vec![node(item, vec![hidden(), words(5)])]), 3),
    ];
    for (root, edited) in trees {
        for between in [100., 150.] {
            let [there, back] = [between, 320.].map(|width| Edit::Style(0, page(width)));
            assert_fresh(root.clone(), &[there, back, Edit::Text(edited, 4)]);
        }
    }
}

/// An edit held in a card leaves the old text in the layouts around it. Beside the card stand more
/// boxes than are renewed for one question, and the declined box is asked at the width it had.
#[test]
fn a_box_handed_over_at_its_old_width_shows_the_edit_among_many_boxes() {
    let page = |width| sized(px(width), LengthValue::Auto);
    let declined = BoxStyle {
        size: [px(150.), LengthValue::Auto],
        align_items: AlignItems::LastBaseline,
        ..flex(FlexDirection::Row)
    };
    let card = node(
        sized(px(90.), px(50.)),
        vec![text(style(Display::Block), 1)],
    );
    let mut list = vec![card];
    list.resize(3000, node(style(Display::Block), vec![]));
    let root = node(page(300.), vec![node(declined, vec![block(list)])]);
    let resize = |width| Edit::Style(0, page(width));
    let edits = [
        Edit::Text(4, 3),
        resize(200.),
        Edit::Text(4, 5),
        resize(210.),
    ];
    assert_fresh(root, &edits);
}

/// The row asks for the widths of the declined box first, which looks at no absolute box in it. The
/// one here still has the text from before the edit, with more boxes than are renewed at once.
#[test]
fn a_box_handed_over_after_its_widths_shows_the_edit_in_an_absolute_box() {
    fn count(node: &Node) -> usize {
        1 + node.2.iter().map(count).sum::<usize>()
    }
    let page = |width| {
        let size = [px(width), LengthValue::Auto];
        let align_items = AlignItems::LastBaseline;
        let page = BoxStyle {
            size,
            align_items,
            ..flex(FlexDirection::Row)
        };
        Edit::Style(0, page)
    };
    let absolute = BoxStyle {
        position: Position::Absolute,
        inset: [LengthValue::Auto, px(6.), px(16.), px(2.)],
        ..style(Display::Block)
    };
    for (mut declined, ..) in declined_boxes() {
        let mut card = sized(px(50.), px(30.));
        card.overflow = [Overflow::Hidden; 2];
        let mut inside = vec![node(card, vec![text(style(Display::Block), 1)])];
        inside.resize(2100, node(style(Display::Block), vec![]));
        let at = 5 + count(&declined);
        declined.0.position = Position::Relative;
        declined.2.push(node(
            absolute.clone(),
            vec![node(grid(Display::GridLanes, 2), inside)],
        ));
        let root = node(flex(FlexDirection::Row), vec![block(vec![declined])]);
        let edits = [
            page(290.),
            Edit::Text(at, 8),
            page(260.),
            page(255.),
            Edit::Text(at, 4),
            page(250.),
        ];
        assert_fresh(root, &edits);
    }
}

/// The height of a box gives its content widths through its ratio, also where the box has a width.
/// The fast path and the general solver record the same ones.
#[test]
fn a_box_with_a_ratio_and_both_sizes_has_one_content_width() {
    let wide = BoxStyle {
        aspect_ratio: Some(AspectRatio::new(3., 1.)),
        ..style(Display::Block)
    };
    let displays = [
        Display::Block,
        Display::Flex,
        Display::Grid,
        Display::GridLanes,
    ];
    for around in displays.map(style) {
        for display in displays {
            let fixed = BoxStyle {
                aspect_ratio: Some(AspectRatio::new(2., 1.)),
                size: [px(20.), px(87.)],
                ..style(display)
            };
            for inside in [vec![], vec![block(vec![node(wide.clone(), vec![])])]] {
                let item = node(fixed.clone(), inside);
                let root = block(vec![node(around.clone(), vec![item])]);
                let edit = [Edit::Style(1, around.clone())];
                let kept = std::panic::catch_unwind(|| assert_kept(&root, &edit));
                assert!(kept.is_ok(), "{display:?} in {:?}", around.display);
            }
        }
    }
}

/// The block measures the grid and lays it out, and the general solver runs for each. The second run
/// shares the number of the first only where `joins` allows it. Otherwise the records in the grid
/// start again, and an edit of the text goes on to the boxes around the one that clips it.
#[test]
fn an_edit_in_a_box_measured_and_handed_over_ends_where_it_is_clipped() {
    let (mut grid, ..) = declined_boxes().swap_remove(2);
    grid.0.position = Position::Relative;
    let mut card = sized(px(50.), px(30.));
    card.overflow = [Overflow::Hidden; 2];
    let mut inside = vec![node(card, vec![text(style(Display::Block), 1)])];
    inside.resize(200, node(style(Display::Block), vec![]));
    let absolute = BoxStyle {
        position: Position::Absolute,
        ..style(Display::Block)
    };
    grid.2.push(node(absolute, inside));
    let root = node(flex(FlexDirection::Row), vec![block(vec![grid])]);
    let edits = [8, 4].map(|words| Edit::Text(8, words));
    let work = turns(&in_width(320), &root, &edits, Lay::HandedOver).1;
    assert!(work[1] < 50 && work[2] < 50, "{work:?}");
}

/// A resize measures a growing block, then lays it out, and leaves the row in it to the general
/// solver, for the width that a ratio gives. The first edit in that row ends there, as the next
/// one does.
#[test]
fn an_edit_ends_in_a_declined_box_that_a_resize_measured() {
    let words = |n| text(style(Display::Block), n);
    let growing = BoxStyle {
        flex_grow: 1.,
        ..style(Display::Block)
    };
    let row = || flex(FlexDirection::Row);
    let (holds_ratio, ..) = declined_boxes().swap_remove(1);
    let mut edited = words(3);
    for around in [style(Display::Block), row(), row()] {
        edited = node(around, vec![edited]);
    }
    for around in [row(), column()] {
        let item = node(row(), vec![holds_ratio.clone(), edited.clone()]);
        let item = node(growing.clone(), vec![item]);
        let list = (0..20).map(|_| words(2)).collect();
        let items = vec![node(around.clone(), vec![item]), node(around, list)];
        let edit = |n| Edit::Text(12, n);
        let edits = [Edit::Style(0, wide_column(290.)), edit(4), edit(3)];
        let [work, _] = assert_fresh(node(wide_column(300.), items), &edits);
        assert_eq!(work[2], work[3], "{work:?}");
    }
}
