//! Places inside a page whose controller reports it.
use exact_core::{
    layout_seam::{Constraints, LayoutKind, OwnerBlock},
    style_ir::{
        Direction, Selector, StyleIr, StyleOperand, StylePropId as P, StyleRule, StyleSite,
        StyleValue as V,
    },
    CoreSession, SlotId,
};
use exact_core_layout::{
    math::{eval_table, MathOp, MathTable},
    with_math,
};

fn px(n: i32) -> V {
    V::Length(n * 64)
}

fn site(rules: &[(P, V)]) -> StyleSite {
    let rule = |&(property, value): &(P, V)| StyleRule {
        selector: Selector::default(),
        specificity: 0,
        order: 0,
        property,
        operand: StyleOperand::Value(value),
    };
    StyleSite::new(StyleIr::compile(&rules.iter().map(rule).collect::<Vec<_>>()).unwrap())
}

/// The controller of a page below a bar comes, reports other values and goes. That changes the place
/// the page is published at, and a layer in the page stays at the corner of the window.
#[test]
fn a_layer_keeps_its_place_when_the_controller_of_its_page_comes_and_goes() {
    const ABSOLUTE: (P, V) = (P::POSITION, V::Keyword(2));
    let window = |wide: i32| Constraints::new(wide * 64, 300 * 64);
    let report = |wide, top: i32| {
        Some(OwnerBlock {
            size: window(wide),
            band: [top * 64, 0, 0, 0],
            cover: true,
            ..Default::default()
        })
    };
    let size = [(P::WIDTH, px(200)), (P::HEIGHT, px(100))];
    let pages = [
        vec![],
        vec![ABSOLUTE],
        vec![ABSOLUTE, (P::TOP, px(0)), (P::LEFT, px(0))],
        vec![ABSOLUTE, size[0], size[1]],
    ];
    for layer in [LayoutKind::Dialog, LayoutKind::Popover] {
        for page in &pages {
            for starts_reported in [false, true] {
                let mut s = CoreSession::new(1);
                s.set_layout_driver(Some(exact_core_layout::driver_all_without_inline()));
                let bar = [(P::HEIGHT, px(60))];
                // What each box stands in, and its style. Two of the boxes are pages, one in the other.
                let boxes = [
                    (0, LayoutKind::Container, &[][..]),
                    (0, LayoutKind::Container, &bar),
                    (0, LayoutKind::Container, &[]),
                    (2, LayoutKind::Container, page),
                    (3, layer, &size),
                    (3, LayoutKind::Container, &bar),
                    (3, LayoutKind::Container, &[]),
                    (6, LayoutKind::Container, page),
                    (7, layer, &size),
                ];
                let ids = s.turn(|t| {
                    let mut ids: Vec<SlotId> = Vec::new();
                    for (up, kind, style) in boxes {
                        let parent = ids.get(up).copied();
                        let space = parent.map_or(window(320), |_| Constraints::default());
                        ids.push(t.layout_node("", parent, kind, space, site(style))?);
                    }
                    if starts_reported {
                        t.set_owner(ids[3], report(320, 10), None)?;
                    }
                    Ok(ids)
                });
                let ids = ids.unwrap();
                let check = |s: &CoreSession, step| {
                    for layer in [4, 8] {
                        let (mut at, mut x, mut y) = (layer, 0, 0);
                        while at != 0 {
                            let rect = s.layout_output(ids[at]).unwrap().rect;
                            (at, x, y) = (boxes[at].0, x + rect.x, y + rect.y);
                        }
                        let place = [x / 64, y / 64];
                        assert_eq!(
                            place,
                            [0, 0],
                            "{page:?} {starts_reported} {step} layer {layer}"
                        );
                    }
                };
                check(&s, 0);
                let reports = [
                    (3, report(320, 10)),
                    (3, report(300, 30)),
                    (7, report(300, 10)),
                    (3, None),
                    (3, report(320, 10)),
                    (7, None),
                    (3, None),
                ];
                for (step, (page, report)) in reports.into_iter().enumerate() {
                    s.turn(|t| t.set_owner(ids[page], report, None)).unwrap();
                    check(&s, step + 1);
                }
            }
        }
    }
}

/// A fixed box in a page belongs to the window along an axis with an inset. Without one it stands
/// after the box before it, wherever the controller puts the page.
#[test]
fn a_fixed_box_keeps_to_the_window_when_the_controller_of_its_page_comes_and_goes() {
    let window = Constraints::new(320 * 64, 300 * 64);
    let owner = OwnerBlock {
        size: window,
        ..Default::default()
    };
    let (wide, high) = (px(50), px(10));
    let size = [(P::WIDTH, wide), (P::HEIGHT, high)];
    let absolute = (P::POSITION, V::Keyword(2));
    let pages = [
        vec![(P::WIDTH, px(150))],
        vec![absolute, (P::WIDTH, px(150))],
        vec![absolute, (P::TOP, px(0)), (P::LEFT, px(0))],
    ];
    // The insets of a fixed box, and its place in the window where they decide it.
    let fixed = [
        (vec![], [None, None]),
        (vec![(P::TOP, px(30))], [None, Some(30)]),
        (vec![(P::BOTTOM, px(30))], [None, Some(260)]),
        (vec![(P::LEFT, px(20))], [Some(20), None]),
        (vec![(P::RIGHT, px(20))], [Some(250), None]),
        (
            vec![(P::TOP, px(30)), (P::RIGHT, px(20))],
            [Some(250), Some(30)],
        ),
    ];
    for i in 0..2 * 3 * 6 * 6 {
        let (rtl, page) = (i % 2 == 1, &pages[i / 2 % 3]);
        let (outer, inner) = (&fixed[i / 6 % 6], &fixed[i / 36]);
        let mut s = CoreSession::new(1);
        s.set_layout_driver(Some(exact_core_layout::driver_all_without_inline()));
        let style =
            |insets: &[(P, V)]| [&size[..], &[(P::POSITION, V::Keyword(4))], insets].concat();
        let boxes = [
            (
                0,
                vec![(
                    P::DIRECTION,
                    V::Direction([Direction::Ltr, Direction::Rtl][usize::from(rtl)]),
                )],
            ),
            (0, vec![(P::HEIGHT, px(60))]),
            (0, vec![(P::WIDTH, px(200)), (P::MARGIN_LEFT, px(25))]),
            (2, page.clone()),
            (3, vec![(P::HEIGHT, high)]),
            (3, style(&outer.0)),
            (5, vec![(P::HEIGHT, high)]),
            (5, style(&inner.0)),
        ];
        let ids = s.turn(|t| {
            let mut ids: Vec<SlotId> = Vec::new();
            for (up, style) in &boxes {
                let parent = ids.get(*up).copied();
                let space = parent.map_or(window, |_| Constraints::default());
                ids.push(t.layout_node("", parent, LayoutKind::Container, space, site(style))?);
            }
            Ok(ids)
        });
        let ids = ids.unwrap();
        let place = |s: &CoreSession, mut at: usize| {
            let (wide, mut x, mut y) = (s.layout_output(ids[at]).unwrap().rect.width, 0, 0);
            while at != 0 {
                let rect = s.layout_output(ids[at]).unwrap().rect;
                (at, x, y) = (boxes[at].0, x + rect.x, y + rect.y);
            }
            [x / 64, y / 64, wide / 64]
        };
        let check = |s: &CoreSession, step, outer: [Option<i32>; 2]| {
            for (at, [x, y]) in [(5, outer), (7, inner.1)] {
                let before = place(s, at - 1);
                let start = before[0] + if rtl { before[2] - 50 } else { 0 };
                let want = [x.unwrap_or(start), y.unwrap_or(before[1] + 10), 50];
                let case = format!("{rtl} {page:?} {outer:?} {inner:?} {step} box {at}");
                assert_eq!(place(s, at), want, "{case}");
            }
        };
        let reports = [None, Some(owner), None, Some(owner)];
        for (step, report) in reports.into_iter().enumerate() {
            s.turn(|t| t.set_owner(ids[3], report, None)).unwrap();
            check(&s, step, outer.1);
        }
        // Here the first fixed box gets the insets that leave it where it is in the layout.
        if !rtl && page.len() == 3 && outer.0.is_empty() {
            let insets = [(P::TOP, high), (P::LEFT, px(0))];
            s.turn(|t| t.set_layout_style(ids[5], site(&style(&insets))))
                .unwrap();
            check(&s, 4, [Some(0), Some(10)]);
            s.turn(|t| t.set_layout_style(ids[5], site(&style(&[]))))
                .unwrap();
            check(&s, 5, [None, None]);
        }
    }
}

/// The work grows with the boxes: if each fixed box doubled it, this would not end.
#[test]
fn fixed_boxes_in_one_another_each_keep_to_the_window() {
    let window = Constraints::new(320 * 64, 300 * 64);
    let mut s = CoreSession::new(1);
    s.set_layout_driver(Some(exact_core_layout::driver_all_without_inline()));
    let (absolute, fixed) = (V::Keyword(2), V::Keyword(4));
    let size = [(P::WIDTH, px(50)), (P::HEIGHT, px(10))];
    let ids = s.turn(|t| {
        let root = t.layout_node("", None, LayoutKind::Container, window, site(&[]))?;
        let mut ids = vec![root];
        let bar = [(P::PAD_TOP, px(60)), (P::PAD_LEFT, px(25))];
        let page = [(P::POSITION, absolute), (P::WIDTH, px(150))];
        let box_ = [(P::POSITION, fixed), (P::TOP, px(30)), size[0], size[1]];
        for style in [&bar[..], &page]
            .into_iter()
            .chain((0..60).map(|_| &box_[..]))
        {
            let up = ids.last().copied();
            let space = Constraints::default();
            ids.push(t.layout_node("", up, LayoutKind::Container, space, site(style))?);
        }
        Ok(ids)
    });
    let ids = ids.unwrap();
    let owner = OwnerBlock {
        size: window,
        ..Default::default()
    };
    for report in [None, Some(owner), None] {
        s.turn(|t| t.set_owner(ids[2], report, None)).unwrap();
        let rects = ids.iter().map(|&id| s.layout_output(id).unwrap().rect);
        let mut y = 0;
        for (i, rect) in rects.enumerate() {
            y += rect.y;
            assert!(i < 3 || y == 30 * 64, "box {i} at {y}");
        }
    }
}

/// A bar can move down into the safe area below it. A layer in the bar stays where it is.
#[test]
fn a_layer_keeps_its_place_when_the_bar_around_it_moves_into_the_safe_area() {
    let window = Constraints::new(320 * 64, 300 * 64);
    let mut s = CoreSession::new(1);
    s.set_layout_driver(Some(exact_core_layout::driver_all_without_inline()));
    // `-exact-safe-area-ignore`: none, `container bottom` and `container bottom align bottom`
    let [none, bottom, align] = [0, 4, 4 | 32];
    let bar_style = |ignore| site(&[(P::HEIGHT, px(44)), (P::SAFE_AREA, V::Keyword(ignore))]);
    let ids = s.turn(|t| {
        let layer = [(P::POSITION, V::Keyword(2)), (P::TOP, px(20))];
        let high = |height| site(&[(P::HEIGHT, px(height))]);
        let mut node = |parent, kind, style| t.layout_node("", parent, kind, window, style);
        let root = node(None, LayoutKind::Container, site(&[]))?;
        let page = node(Some(root), LayoutKind::Container, high(300))?;
        node(Some(page), LayoutKind::Container, high(226))?;
        let bar = node(Some(page), LayoutKind::Container, bar_style(align))?;
        let popover = node(Some(bar), LayoutKind::Popover, site(&layer))?;
        let dialog = node(Some(bar), LayoutKind::Dialog, site(&layer))?;
        Ok([page, bar, popover, dialog])
    });
    let [page, bar, layers @ ..] = ids.unwrap();
    let steps = [
        (align, 0, 226),
        (align, 30, 256),
        (align, 0, 226),
        (align, 30, 256),
        (none, 30, 226),
        (align, 30, 256),
        (bottom, 30, 226),
        (align, 30, 256),
    ];
    let mut last = align;
    for (step, (ignore, band, at)) in steps.into_iter().enumerate() {
        let owner = OwnerBlock {
            size: window,
            band: [0, 0, band * 64, 0],
            reserved: 15,
            ..Default::default()
        };
        s.turn(|t| {
            if ignore != last {
                t.set_layout_style(bar, bar_style(ignore))?;
            }
            t.set_owner(page, Some(owner), None)
        })
        .unwrap();
        last = ignore;
        let top = |id| s.layout_output(id).unwrap().rect.y / 64;
        let places = [top(bar), at + top(layers[0]), at + top(layers[1])];
        assert_eq!(
            places,
            [at, 20, 20],
            "bar, popover and dialog in step {step}"
        );
    }
}

/// A scroll view clears the safe area for what it scrolls. Nothing scrolls a box that only clips, so
/// what it holds clears the safe area itself, or grows into it.
#[test]
fn a_box_that_clips_leaves_the_safe_area_to_its_content() {
    const TABLE: MathTable = MathTable {
        roots: &[0, 1],
        ops: &[MathOp::LocalInset(0), MathOp::LocalInset(3)],
    };
    const PLAIN: (LayoutKind, &[(P, V)]) = (LayoutKind::Container, &[]);
    const HIDDEN: (LayoutKind, &[(P, V)]) = (
        LayoutKind::Container,
        &[
            (P::OVERFLOW_X, V::Keyword(1)),
            (P::OVERFLOW_Y, V::Keyword(1)),
        ],
    );
    const CLAMPED: (LayoutKind, &[(P, V)]) =
        (LayoutKind::Container, &[(P::LINE_CLAMP, V::Integer(2))]);
    const SCROLL: (LayoutKind, &[(P, V)]) = (LayoutKind::Scroll, &[]);
    let window = Constraints::new(200 * 64, 300 * 64);
    let band = OwnerBlock {
        size: window,
        band: [24 * 64, 0, 0, 10 * 64],
        reserved: 15,
        ..Default::default()
    };
    // `-exact-safe-area-ignore="container top left"`
    let grows = [(P::HEIGHT, px(40)), (P::SAFE_AREA, V::Keyword(1 | 8))];
    let padded = [(P::PAD_TOP, V::Math(1)), (P::PAD_LEFT, V::Math(2))];
    let clears = [(P::PAD_TOP, px(24)), (P::PAD_LEFT, px(10))];
    // The boxes around, and whether the last box meets the safe area.
    for (around, meets) in [
        (&[PLAIN, PLAIN], true),
        (&[HIDDEN, PLAIN], true),
        (&[PLAIN, HIDDEN], true),
        (&[HIDDEN, HIDDEN], true),
        (&[CLAMPED, PLAIN], true),
        (&[SCROLL, PLAIN], false),
        (&[SCROLL, HIDDEN], false),
        (&[HIDDEN, SCROLL], false),
    ] {
        // The height and the width left for content, and the same of a box that grows.
        let size = |page: &[(P, V)], style: &[(P, V)]| {
            let mut s = CoreSession::new(1);
            let driver = exact_core_layout::driver_all_without_inline();
            let driver = with_math(driver, |id, env, signed, intern| {
                eval_table(&TABLE, id, env, signed, intern)
            });
            s.set_layout_driver(Some(driver.unwrap()));
            let content = s.turn(|t| {
                let mut at = t.layout_node("", None, LayoutKind::Container, window, site(page))?;
                t.set_owner(at, Some(band), None)?;
                let none = Constraints::new(0, 0);
                for &(kind, style) in around {
                    at = t.layout_node("", Some(at), kind, none, site(style))?;
                }
                at = t.layout_node("", Some(at), LayoutKind::Container, none, site(style))?;
                let content =
                    t.layout_node("", Some(at), LayoutKind::Container, none, site(&[]))?;
                Ok([at, content])
            });
            let [outer, content] = content.unwrap().map(|id| s.layout_output(id).unwrap().rect);
            [outer.height / 64, content.width / 64]
        };
        let [read, grown] = [size(&[], &padded), size(&clears, &grows)];
        let expected = if meets {
            [[24, 190], [64, 200]]
        } else {
            [[0, 200], [40, 190]]
        };
        assert_eq!([read, grown], expected, "{around:?}");
    }
}
