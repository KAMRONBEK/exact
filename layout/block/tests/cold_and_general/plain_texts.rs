//! A text that fills the block around it goes the shortest way. Its style can end that.
use super::implicit_column::assert_cold_with_blocks;
use super::*;

type Edit = fn(&mut BoxStyle);

/// A text of five words of 40 by 16 in a block 240 wide.
fn page(edit: Edit) -> Node {
    let mut outer = style(Display::Block);
    outer.size[0] = px(240.);
    let mut inner = style(Display::Block);
    edit(&mut inner);
    node(outer, vec![text(inner)])
}

fn is_plain(edit: Edit) -> bool {
    let mut tree = SimpleTree::default();
    let root = insert(&mut tree, None, &page(edit));
    let text = tree.children(root)[0];
    tree.node_info(text).is_plain_text()
}

#[test]
fn a_text_fills_its_block_unless_its_style_says_otherwise() {
    let gutter = |s: &mut BoxStyle| {
        s.overflow = [Overflow::Scroll; 2];
        s.scrollbar_gutter.right = units(100);
    };
    let plain: [(Edit, [f32; 4]); 5] = [
        (|_| {}, [0., 0., 240., 16.]),
        (|s| s.min_size = [px(0.); 2], [0., 0., 240., 16.]),
        (|s| s.padding = [px(50.); 4], [0., 0., 240., 132.]),
        (|s| s.margin[1] = px(100.), [0., 0., 140., 32.]),
        (|s| s.overflow = [Overflow::Scroll; 2], [0., 0., 240., 16.]),
    ];
    let other: [(Edit, [f32; 4]); 15] = [
        (|s| s.size[0] = px(90.), [0., 0., 90., 48.]),
        (|s| s.size[1] = px(10.), [0., 0., 240., 10.]),
        (|s| s.min_size[0] = px(300.), [0., 0., 300., 16.]),
        (|s| s.min_size[1] = px(60.), [0., 0., 240., 60.]),
        (|s| s.max_size[0] = px(90.), [0., 0., 90., 48.]),
        (|s| s.max_size[1] = px(10.), [0., 0., 240., 10.]),
        (
            |s| s.size[0] = LengthValue::Keyword(SizeKeyword::MaxContent),
            [0., 0., 200., 16.],
        ),
        (
            |s| s.aspect_ratio = Some(AspectRatio::new(2., 1.)),
            [0., 0., 240., 120.],
        ),
        (
            |s| *s = justify(s.clone(), AlignSelf::Center),
            [20., 0., 200., 16.],
        ),
        (|s| s.float = FloatSide::Right, [40., 0., 200., 16.]),
        (|s| s.position = Position::Absolute, [0., 0., 200., 16.]),
        (
            |s| s.part = Some(BoxPart::RenderedLegend),
            [0., 0., 200., 16.],
        ),
        (
            |s| s.writing.mode = WritingMode::VerticalRl,
            [0., 0., 16., 200.],
        ),
        (|s| s.clear = ClearSide::Left, [0., 0., 240., 16.]),
        (gutter, [0., 0., 240., 32.]),
    ];
    for (cases, short) in [(&plain[..], true), (&other[..], false)] {
        for (at, &(edit, expected)) in cases.iter().enumerate() {
            let root = page(edit);
            for layout in LAYOUTS {
                assert_eq!(boxes(&layout(&root))[1], expected, "{at} {short}");
            }
            assert_eq!(is_plain(edit), short, "{at}");
        }
    }
    assert_cold_with_blocks(&page(plain[2].0));
}

/// It begins below a float beside which the text without `clear` has its first line.
#[test]
fn a_text_that_clears_a_float_begins_below_it() {
    let page = |clear| {
        let mut float = style(Display::Block);
        (float.float, float.size) = (FloatSide::Left, [px(40.), px(30.)]);
        let mut inner = style(Display::Block);
        inner.clear = clear;
        let root = style(Display::Block);
        node(root, vec![node(float, vec![]), text(inner)])
    };
    for (clear, y) in [(ClearSide::None, 0.), (ClearSide::Left, 30.)] {
        for layout in LAYOUTS {
            assert_eq!(boxes(&layout(&page(clear)))[2][1], y, "{clear:?}");
        }
    }
}

/// An item that fills its track goes the same way, and one that fits its content does not.
#[test]
fn a_text_in_a_grid_is_as_high_as_its_lines_in_the_track() {
    for (align, expected) in [
        (AlignSelf::Stretch, [0., 0., 140., 32.]),
        (AlignSelf::Auto, [0., 0., 140., 32.]),
        (AlignSelf::Start, [0., 0., 140., 32.]),
        (AlignSelf::End, [0., 0., 140., 32.]),
    ] {
        let item = justify(style(Display::Block), align);
        let root = node(columns(Display::Grid, &[140.]), vec![text(item)]);
        for layout in LAYOUTS {
            assert_eq!(boxes(&layout(&root))[1], expected, "{align:?}");
        }
    }
}

type Change = fn(&mut SimpleTree, NodeKey, &mut SolverRegistry);

/// The boxes of [`page`] with `change` made to its text, or nothing where the layout is refused.
fn changed(change: Change, budget: u32) -> Option<Vec<[f32; 4]>> {
    let (mut tree, mut registry) = (SimpleTree::default(), registry());
    let root = insert(&mut tree, None, &page(|_| {}));
    let text = tree.children(root)[0];
    change(&mut tree, text, &mut registry);
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    job.start(root, viewport(), Solver::Block).unwrap();
    loop {
        match job.step(&mut Budget::new(budget)) {
            Poll::Yielded => {}
            Poll::Done(answer) => {
                let tree = canonicalize_fragment_tree(job.arena(), answer.root);
                return Some(boxes(&tree));
            }
            _ => return None,
        }
    }
}

/// The style alone does not make the box a plain text: the general solver answers these, or no
/// solver does.
#[test]
fn a_text_with_more_than_its_style_says_is_laid_out_as_in_general() {
    /// The same words from a source whose natural height can still change.
    struct NotFinal;
    impl MeasureLeaf for NotFinal {
        fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
            Words.measure(known)
        }
    }
    let changes: [(&str, Change); 6] = [
        ("a child", |tree, text, _| {
            let mut child = style(Display::Block);
            child.size = [px(30.); 2];
            tree.insert(Some(text), child);
        }),
        ("a text of its own", |tree, text, _| {
            tree.set_text(text, "a".into())
        }),
        ("nothing to measure", |tree, text, _| {
            tree.set_measured_leaf(text, tree.epoch(text), None)
                .unwrap();
        }),
        ("text properties", |tree, text, _| {
            let mut style = TextStyle::default();
            style.properties_mut().indent.amount = px(5.);
            tree.set_text_style(text, style);
            // A change of the text's style ends the measurement, so it is posted again.
            let source: Rc<dyn MeasureLeaf> = Rc::new(Words);
            tree.set_measured_leaf(text, tree.epoch(text), Some(source))
                .unwrap();
        }),
        ("a height that can change", |tree, text, _| {
            let source: Rc<dyn MeasureLeaf> = Rc::new(NotFinal);
            tree.set_measured_leaf(text, tree.epoch(text), Some(source))
                .unwrap();
        }),
        ("no solver for it", |_, _, registry| {
            *registry = SolverRegistry::new(exact_layout_block::block_factory);
        }),
    ];
    for (what, change) in changes {
        assert_eq!(changed(change, u32::MAX), changed(change, 1), "{what}");
    }
}
