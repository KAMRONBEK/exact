//! Places inside a page whose controller reports it.
use exact_core::{
    layout_seam::{Constraints, LayoutKind, OwnerBlock},
    style_ir::{
        Selector, StyleIr, StyleOperand, StylePropId as P, StyleRule, StyleSite, StyleValue as V,
    },
    CoreSession, SlotId,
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
