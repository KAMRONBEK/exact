use super::super::*;
use crate::{layout_seam::Constraints, CoreSession};

fn rule(p: StylePropId, v: StyleValue) -> StyleRule {
    StyleRule {
        selector: Selector::default(),
        specificity: 0,
        order: 0,
        property: p,
        operand: StyleOperand::Value(v),
    }
}

include!("border_tests.rs");
include!("literal_tests.rs");

#[test]
fn individual_text_keywords_agree_with_the_typography_record() {
    let mut style = ComputedStyle::default();
    assert_eq!((style.white_space(), style.text_overflow()), (0, 0));
    for (property, value) in [
        (StylePropId::TEXT_OVERFLOW, 1),
        (StylePropId::TEXT_DECORATION, 3),
        (StylePropId::TEXT_TRANSFORM, 2),
    ] {
        style
            .set_extension(property, StyleValue::Keyword(value))
            .unwrap();
    }
    for (keyword, terminal) in [(0, 0), (1, 3), (2, 1), (3, 4), (4, 2)] {
        style
            .set_extension(StylePropId::WHITE_SPACE, StyleValue::Keyword(keyword))
            .unwrap();
        let rows = style.typography();
        assert_eq!(rows.whitespace, keyword as u8);
        assert_eq!(style.white_space(), terminal);
        assert_eq!(style.text_overflow(), rows.overflow);
        assert_eq!(style.text_decoration_line(), 3);
        assert_eq!(style.text_transform(), rows.text_transform);
    }
}

#[test]
fn a_title_has_its_own_family_only_where_no_other_holds() {
    let title = |inherited| {
        let mut style = ComputedStyle::default();
        style.text.face.family = inherited;
        let family = StyleValue::Keyword(TITLE_FAMILY);
        style.apply(StylePropId::FONT_FAMILY, family, 16.).unwrap();
        // It is computed again when the parent's family changes.
        assert_ne!(style.inherits & 1 << 9, 0);
        style.text.face.family
    };
    assert_eq!([0, 6, 9].map(title), [TITLE_FAMILY, 6, 9]);
}

#[test]
fn bitmask_cascade_and_mount_memo_match_fresh_styles_and_invalidate() {
    let card = StyleSite::new(
        StyleIr::compile(&[
            rule(StylePropId::DISPLAY, StyleValue::Display(Display::Flex)),
            rule(
                StylePropId::FLEX_DIRECTION,
                StyleValue::FlexDirection(FlexDirection::Column),
            ),
            rule(StylePropId::PAD_TOP, StyleValue::Length(8 * 64)),
            rule(StylePropId::COLOR, StyleValue::Color(0x1122_33ff)),
            StyleRule {
                selector: Selector {
                    last_child: true,
                    ..Selector::default()
                },
                specificity: 1,
                order: 1,
                property: StylePropId::PAD_BOTTOM,
                operand: StyleOperand::Value(StyleValue::Length(16 * 64)),
            },
        ])
        .unwrap(),
    );
    let empty = StyleSite::default();
    let space = Constraints::new(400 * 64, 800 * 64);
    let mut s = CoreSession::new(1);
    s.set_layout_driver(Some(alloc::boxed::Box::new(
        crate::layout_seam::tests::MockDriver::default(),
    )));
    let (root, c0, c1, leaf0, leaf1) = s
        .turn(|t| {
            let root = t.layout_node(
                "",
                None,
                crate::layout_seam::LayoutKind::Container,
                space,
                empty.clone(),
            )?;
            let c0 = t.layout_node(
                "",
                Some(root),
                crate::layout_seam::LayoutKind::Container,
                Constraints::default(),
                card.clone(),
            )?;
            let l0 = t.layout_node(
                "a",
                Some(c0),
                crate::layout_seam::LayoutKind::Text,
                Constraints::default(),
                empty.clone(),
            )?;
            let c1 = t.layout_node(
                "",
                Some(root),
                crate::layout_seam::LayoutKind::Container,
                Constraints::default(),
                card.clone(),
            )?;
            let l1 = t.layout_node(
                "b",
                Some(c1),
                crate::layout_seam::LayoutKind::Text,
                Constraints::default(),
                empty.clone(),
            )?;
            Ok((root, c0, c1, l0, l1))
        })
        .unwrap();
    // c0 lost :last-child when c1 mounted; c1 kept :last-child; leaf0 & leaf1 inherit color.
    assert_eq!(
        s.computed_style(c0).unwrap().padding[2],
        StyleValue::Length(0)
    );
    assert_eq!(
        s.computed_style(c1).unwrap().padding[2],
        StyleValue::Length(16 * 64)
    );
    assert_eq!(s.computed_style(leaf0).unwrap().color, 0x1122_33ff);
    assert_eq!(
        *s.computed_style(leaf0).unwrap(),
        *s.computed_style(leaf1).unwrap()
    );
    // Changing body font invalidates the mount memo and propagates cleanly.
    let body20 = BodyFont::at(20.).unwrap().unwrap();
    s.turn(|t| t.set_body_font(&[root], body20)).unwrap();
    let c2 = s
        .turn(|t| {
            t.layout_node(
                "",
                Some(root),
                crate::layout_seam::LayoutKind::Container,
                Constraints::default(),
                card.clone(),
            )
        })
        .unwrap();
    assert_eq!(s.computed_style(c2).unwrap().font_size, 20 * 64);
}

#[test]
fn linked_styles_keep_separate_wire_slots() {
    use StylePropId as P;
    assert_eq!(
        (
            P::ORDER.0,
            P::OVERSCROLL_BEHAVIOR_Y.0,
            P::TEXT_FIT.0,
            P::LANGUAGE.0,
            P::MODE.0,
            P::FONT_VARIANT_CAPS.0,
            P::SYMBOL_VARIANT.0,
            P::ALLOWS_TIGHTENING.0,
            P::MAX_TEXT_SIZE.0
        ),
        (101, 102, 103, 104, 105, 106, 107, 108, 109)
    );
    for (prop, value, enabled) in [
        (P::ORDER, StyleValue::Integer(1), cfg!(exact_item_order)),
        (
            P::OVERSCROLL_BEHAVIOR_Y,
            StyleValue::Keyword(2),
            cfg!(any(not(exact_core_product), exact_host_appkit)),
        ),
        (
            P::TEXT_FIT,
            StyleValue::Factor(90_f32.to_bits()),
            cfg!(exact_text_fit),
        ),
        (
            P::LANGUAGE,
            StyleValue::Language(Language::new(*b"zh-Hans\0\0\0\0")),
            TEXT_LANGUAGE,
        ),
        (
            P::ALLOWS_TIGHTENING,
            StyleValue::Keyword(2),
            cfg!(exact_face_options),
        ),
        (
            P::MAX_TEXT_SIZE,
            StyleValue::Keyword(7),
            cfg!(exact_text_limit),
        ),
    ] {
        let ir = StyleIr::compile(&[rule(prop, value)]);
        assert_eq!(ir.is_ok(), enabled);
        if let Ok(ir) = ir {
            assert_eq!(
                StyleIr::decode(&ir.encode().unwrap()).unwrap().rules,
                ir.rules
            );
        }
    }
}

#[cfg(exact_text_language)]
#[test]
fn removing_a_language_restores_the_inherited_one() {
    use crate::layout_seam::{Constraints, LayoutKind};
    let language = |tag: &[u8; 11]| StyleValue::Language(Language::new(*tag));
    let (ja, zh) = (
        language(b"ja\0\0\0\0\0\0\0\0\0"),
        language(b"zh-Hans\0\0\0\0"),
    );
    let none = StyleValue::Language(Language::default());
    let site = StyleSite::default();
    let mut s = CoreSession::new(1);
    s.set_layout_driver(Some(alloc::boxed::Box::new(
        crate::layout_seam::tests::MockDriver::default(),
    )));
    let node = |t: &mut crate::Turn<'_>, parent, kind| {
        t.layout_node("a", parent, kind, Constraints::default(), site.clone())
    };
    let (outer, inner, text, beside) = s
        .turn(|t| {
            let root = node(t, None, LayoutKind::Container)?;
            let outer = node(t, Some(root), LayoutKind::Container)?;
            let inner = node(t, Some(outer), LayoutKind::Container)?;
            let text = node(t, Some(inner), LayoutKind::Text)?;
            Ok((outer, inner, text, node(t, Some(root), LayoutKind::Text)?))
        })
        .unwrap();
    for (id, value, read) in [
        (outer, Some(ja), ja),
        (inner, Some(zh), zh),
        (inner, None, ja),
        (inner, Some(none), none),
        (inner, None, ja),
        (outer, None, none),
    ] {
        let value = value.map(StyleOperand::Value);
        s.turn(|t| t.set_style_value(id, StylePropId::LANGUAGE, value))
            .unwrap();
        let shown = |id| StyleValue::Language(s.computed_style(id).unwrap().typography().language);
        assert_eq!((shown(text), shown(beside)), (read, none));
    }
}

#[test]
fn length_ramp_wire_checks_the_row_and_property() {
    let value = StyleValue::LengthRamp(0);
    let ir = StyleIr::compile(&[rule(StylePropId::WIDTH, value)]).unwrap();
    let encoded = ir.encode().unwrap();
    assert_eq!(ir.rules, StyleIr::decode(&encoded).unwrap().rules);
    assert!(StyleIr::compile(&[rule(StylePropId::FONT_SIZE, value)]).is_err());
    assert!(
        StyleIr::compile(&[rule(StylePropId::WIDTH, StyleValue::LengthRamp(u8::MAX))]).is_err()
    );
}

#[test]
fn rem_line_height_preserves_the_multiple_and_rejects_invalid_operands() {
    let prop = StylePropId::LINE_HEIGHT;
    let value = literal::value(prop, literal::Literal::Str("1.5rem")).unwrap();
    assert_eq!(value, StyleValue::Rem(1.5f32.to_bits()));
    for operand in [value, StyleValue::Math(1)] {
        let ir = StyleIr::compile(&[rule(prop, operand)]).unwrap();
        assert_eq!(
            StyleIr::decode(&ir.encode().unwrap()).unwrap().rules,
            ir.rules
        );
    }
    assert!(StyleIr::compile(&[rule(prop, StyleValue::Math(0))]).is_err());
    for n in [-1., f32::NAN, f32::INFINITY] {
        assert!(StyleIr::compile(&[rule(prop, StyleValue::Rem(n.to_bits()))]).is_err());
    }
}

#[test]
fn rem_length_resolves_against_root_body_font_and_roundtrips_wire() {
    let parsed = literal::value(StylePropId::MAX_WIDTH, literal::Literal::Str("42rem"))
        .expect("42rem should parse");
    assert_eq!(parsed, StyleValue::Rem(42.0f32.to_bits()));
    let ir = StyleIr::compile(&[rule(StylePropId::MAX_WIDTH, parsed)]).unwrap();
    let encoded = ir.encode().unwrap();
    let decoded = StyleIr::decode(&encoded).unwrap();
    assert_eq!(ir.rules, decoded.rules);
    let site = StyleSite::new(decoded);
    let mut s = CoreSession::new(1);
    s.set_layout_driver(Some(alloc::boxed::Box::new(
        crate::layout_seam::tests::MockDriver::default(),
    )));
    let _node = s
        .turn(|t| {
            t.layout_node(
                "",
                None,
                crate::layout_seam::LayoutKind::Container,
                Constraints::new(1000 * 64, 1000 * 64),
                site,
            )
        })
        .unwrap();
    let parsed_w = literal::value(StylePropId::WIDTH, literal::Literal::Str("10rem"))
        .expect("10rem should parse");
    let ir_w = StyleIr::compile(&[rule(StylePropId::WIDTH, parsed_w)]).unwrap();
    let node_w = s
        .turn(|t| {
            t.layout_node(
                "",
                None,
                crate::layout_seam::LayoutKind::Container,
                Constraints::new(1000 * 64, 1000 * 64),
                StyleSite::new(ir_w),
            )
        })
        .unwrap();
    assert_eq!(
        s.computed_style(node_w).unwrap().width,
        StyleValue::Points((10.0f32 * BodyFont::default().points()).to_bits())
    );
    // `font-size` in `rem` resolves against root body font rather than hitting the `em` suffix arm.
    let parsed_fs = literal::value(StylePropId::FONT_SIZE, literal::Literal::Str("0.66rem"))
        .expect("0.66rem font-size should parse");
    assert_eq!(parsed_fs, StyleValue::Rem(0.66f32.to_bits()));
    let ir_fs = StyleIr::compile(&[rule(StylePropId::FONT_SIZE, parsed_fs)]).unwrap();
    let node_fs = s
        .turn(|t| {
            t.layout_node(
                "",
                None,
                crate::layout_seam::LayoutKind::Text,
                Constraints::new(1000 * 64, 1000 * 64),
                StyleSite::new(ir_fs),
            )
        })
        .unwrap();
    let expected_pts = 0.66f32 * BodyFont::default().points();
    let expected_units = (f64::from(expected_pts) * 64.0).round() as i32;
    assert_eq!(s.computed_style(node_fs).unwrap().font_size, expected_units);
}

#[test]
fn custom_tokens_share_across_children_cow_on_extension_and_memoize_mounts() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<ComputedStyle>();
    let root_ir = StyleIr::compile(&[
        rule(StylePropId::custom(1).unwrap(), StyleValue::Length(24 * 64)),
        rule(StylePropId::custom(2).unwrap(), StyleValue::Length(48 * 64)),
    ])
    .unwrap();
    let plain_child = StyleSite::new(
        StyleIr::compile(&[StyleRule {
            selector: Selector::default(),
            specificity: 1,
            order: 0,
            property: StylePropId::WIDTH,
            operand: StyleOperand::Var {
                token: 1,
                fallback: None,
            },
        }])
        .unwrap(),
    );
    let ext_child = StyleSite::new(
        StyleIr::compile(&[
            StyleRule {
                selector: Selector::default(),
                specificity: 1,
                order: 0,
                property: StylePropId::HEIGHT,
                operand: StyleOperand::Var {
                    token: 2,
                    fallback: None,
                },
            },
            rule(StylePropId::SAFE_AREA, StyleValue::Keyword(7)),
        ])
        .unwrap(),
    );
    let space = Constraints::new(800 * 64, 600 * 64);
    let mut s = CoreSession::new(64);
    s.set_layout_driver(Some(alloc::boxed::Box::new(
        crate::layout_seam::tests::MockDriver::default(),
    )));
    let (root, children, ext) = s
        .turn(|t| {
            let root = t.layout_node(
                "",
                None,
                crate::layout_seam::LayoutKind::Container,
                space,
                StyleSite::new(root_ir),
            )?;
            let mut kids = alloc::vec::Vec::new();
            for _ in 0..12 {
                kids.push(t.layout_node(
                    "row",
                    Some(root),
                    crate::layout_seam::LayoutKind::Text,
                    space,
                    plain_child.clone(),
                )?);
            }
            let ext = t.layout_node(
                "ext",
                Some(root),
                crate::layout_seam::LayoutKind::Container,
                space,
                ext_child,
            )?;
            Ok((root, kids, ext))
        })
        .unwrap();
    let root_style = s.computed_style(root).unwrap();
    assert_eq!(root_style.extension(StylePropId::SAFE_AREA), None);
    for &kid in &children {
        let ks = s.computed_style(kid).unwrap();
        assert!(core::ptr::eq(
            root_style.custom_tokens(),
            ks.custom_tokens()
        ));
        assert_eq!(ks.width, StyleValue::Length(24 * 64));
        assert_eq!(ks.token(1), Some(StyleValue::Length(24 * 64)));
        assert_eq!(ks.extension(StylePropId::SAFE_AREA), None);
    }
    let ext_style = s.computed_style(ext).unwrap();
    assert_eq!(ext_style.height, StyleValue::Length(48 * 64));
    assert_eq!(ext_style.token(2), Some(StyleValue::Length(48 * 64)));
    assert_eq!(
        ext_style.extension(StylePropId::SAFE_AREA),
        Some(StyleValue::Keyword(7))
    );
    assert_eq!(s.layout.mount_cascades, 3);
}

#[test]
fn a_text_control_takes_only_its_own_letter_spacing() {
    use crate::layout_seam::LayoutKind;
    let spacing = |n: f32| {
        let ir = StyleIr::compile(&[rule(
            StylePropId::LETTER_SPACING,
            StyleValue::Points(n.to_bits()),
        )]);
        StyleSite::new(ir.unwrap())
    };
    let mut s = CoreSession::new(1);
    s.set_layout_driver(Some(alloc::boxed::Box::new(
        crate::layout_seam::tests::MockDriver::default(),
    )));
    let size = Constraints::new(1000 * 64, 1000 * 64);
    let nodes = s
        .turn(|t| {
            let root = t.layout_node("", None, LayoutKind::Container, size, spacing(2.))?;
            let mut child = |kind, site| t.layout_node("", Some(root), kind, size, site);
            Ok([
                child(LayoutKind::Text, Default::default())?,
                child(LayoutKind::Field, Default::default())?,
                child(LayoutKind::TextArea, Default::default())?,
                child(LayoutKind::Field, spacing(3.))?,
            ])
        })
        .unwrap();
    let spacings =
        nodes.map(|node| f32::from_bits(s.computed_style(node).unwrap().typography().spacing));
    assert_eq!(spacings, [2., 0., 0., 3.]);
}

#[cfg(exact_text_limit)]
#[test]
fn a_text_limit_leaves_a_menu_its_platform_font() {
    use crate::layout_seam::LayoutKind::{Container, Image, Select, Text};
    let mut s = CoreSession::new(1);
    s.set_layout_driver(Some(alloc::boxed::Box::new(
        crate::layout_seam::tests::MockDriver::default(),
    )));
    let (group, menu, text, image) = s
        .turn(|t| {
            let mut node = |parent, kind| {
                t.layout_node(
                    "",
                    parent,
                    kind,
                    Constraints::default(),
                    StyleSite::default(),
                )
            };
            let group = node(None, Container)?;
            let menu = node(Some(group), Select)?;
            let text = node(Some(group), Text)?;
            let image = node(Some(group), Image)?;
            t.set_body_font(&[group], BodyFont::from_points(31.).unwrap())?;
            Ok((group, menu, text, image))
        })
        .unwrap();
    let limit = Some(StyleOperand::Value(StyleValue::Keyword(4)));
    s.turn(|t| t.set_style_value(group, StylePropId::MAX_TEXT_SIZE, limit))
        .unwrap();
    for id in [menu, text, image] {
        let style = s.computed_style(id).unwrap();
        assert_eq!(style.font_size, 17 * 64);
        assert_eq!(style.text.font(), id != menu);
    }
    // A fixed size still wins when it happens to match the limited body.
    let fixed = Some(StyleOperand::Value(StyleValue::Length(17 * 64)));
    s.turn(|t| t.set_style_value(group, StylePropId::FONT_SIZE, fixed))
        .unwrap();
    assert!(s.computed_style(menu).unwrap().text.font());
}

#[test]
fn scaled_font_wire_checks_the_role_and_size() {
    let size = StylePropId::FONT_SIZE;
    let font = |points: f32| StyleValue::ScaledFont(0, points.to_bits());
    let ir = StyleIr::compile(&[rule(size, font(20.5))]).unwrap();
    assert_eq!(
        StyleIr::decode(&ir.encode().unwrap()).unwrap().rules,
        ir.rules
    );
    for points in [0., -1., f32::INFINITY, f32::NAN] {
        assert!(StyleIr::compile(&[rule(size, font(points))]).is_err());
    }
    assert!(StyleIr::compile(&[rule(size, StyleValue::ScaledFont(u16::MAX, 1))]).is_err());
    assert!(StyleIr::compile(&[rule(StylePropId::WIDTH, font(20.))]).is_err());
}

#[test]
fn report_axis_ignores_visible_travel_beside_clip() {
    let mut style = ComputedStyle::default();
    style.display = Display::Flex;
    style.flex_direction = FlexDirection::Column;
    assert!(style.report_across((120., 0.)));
    style
        .apply(StylePropId::OVERFLOW_Y, StyleValue::Keyword(4), 16.)
        .unwrap();
    for travel in [(120., 0.), (0., 50.), (0., 0.)] {
        assert!(!style.report_across(travel));
    }
}

#[cfg(all(exact_theme_modes, any(not(exact_core_product), exact_platform_paint)))]
#[test]
fn inherited_platform_ink_resolves_in_the_childs_mode() {
    use crate::layout_seam::{LayoutKind, Modes};
    let pair = [0xff00ffff; 2];
    let named = StyleValue::PlatformColor(1, pair);
    let fixed = StyleValue::ColorPair(pair);
    let mut session = CoreSession::new(1);
    session.set_layout_driver(Some(alloc::boxed::Box::new(
        crate::layout_seam::tests::MockDriver::default(),
    )));
    let (root, label, pinned) = session
        .turn(|turn| {
            turn.set_modes(Modes::new(0, 1, alloc::vec![named, fixed]))?;
            let root = turn.layout_node(
                "",
                None,
                LayoutKind::Container,
                Constraints::default(),
                StyleSite::default(),
            )?;
            turn.set_style_value(
                root,
                StylePropId::COLOR,
                Some(StyleOperand::Value(StyleValue::ModeColor(1, false))),
            )?;
            let mut text = || {
                turn.layout_node(
                    "Dot",
                    Some(root),
                    LayoutKind::Text,
                    Constraints::default(),
                    StyleSite::default(),
                )
            };
            let (label, pinned) = (text()?, text()?);
            turn.set_style_value(
                pinned,
                StylePropId::MODE,
                Some(StyleOperand::Value(Modes::pin(1, 1))),
            )?;
            Ok((root, label, pinned))
        })
        .unwrap();
    let ink = |id| {
        session
            .computed_style(id)
            .unwrap()
            .extension(StylePropId::COLOR)
    };
    assert_eq!(ink(label), Some(named));
    assert_eq!(ink(pinned), None);
    let changed = StyleValue::PlatformColor(2, pair);
    #[cfg(any(exact_native, exact_platform_paint))]
    let before = session.reader_extended(label);
    session
        .turn(|turn| {
            turn.set_style_value(root, StylePropId::COLOR, Some(StyleOperand::Value(changed)))
        })
        .unwrap();
    assert_eq!(
        session
            .computed_style(label)
            .unwrap()
            .extension(StylePropId::COLOR),
        Some(changed)
    );
    #[cfg(any(exact_native, exact_platform_paint))]
    assert_ne!(before, session.reader_extended(label));
}

#[cfg(all(
    exact_decoration_ink,
    any(not(exact_core_product), exact_platform_paint)
))]
#[test]
fn a_line_repaints_when_only_its_platform_name_changes() {
    use crate::layout_seam::LayoutKind;
    let mut session = CoreSession::new(1);
    session.set_layout_driver(Some(alloc::boxed::Box::new(
        crate::layout_seam::tests::MockDriver::default(),
    )));
    let named = |key| StyleValue::PlatformColor(key, [0xff00ffff; 2]);
    let colour = |key| Some(StyleOperand::Value(named(key)));
    let label = session
        .turn(|turn| {
            let label = turn.layout_node(
                "Grid",
                None,
                LayoutKind::Text,
                Constraints::default(),
                StyleSite::default(),
            )?;
            turn.set_style_value(
                label,
                StylePropId::TEXT_DECORATION,
                Some(StyleOperand::Value(StyleValue::Keyword(1))),
            )?;
            turn.set_style_value(label, StylePropId::TEXT_DECORATION_COLOR, colour(1))?;
            Ok(label)
        })
        .unwrap();
    let before = session.reader_extended(label);
    session
        .turn(|turn| turn.set_style_value(label, StylePropId::TEXT_DECORATION_COLOR, colour(2)))
        .unwrap();
    assert_ne!(before, session.reader_extended(label));

    #[cfg(exact_theme_modes)]
    {
        use crate::layout_seam::Modes;
        let modes = |window| Modes::new(window, 1, alloc::vec![named(1), named(2)]);
        session
            .turn(|turn| {
                turn.set_modes(modes(0))?;
                turn.set_style_value(
                    label,
                    StylePropId::TEXT_DECORATION_COLOR,
                    Some(StyleOperand::Value(StyleValue::ModeColor(1, false))),
                )
            })
            .unwrap();
        let line = super::super::typography::LINE_INKS[0];
        assert_eq!(
            session.computed_style(label).unwrap().extension(line),
            Some(named(1))
        );
        let before = session.reader_extended(label);
        session.turn(|turn| turn.set_modes(modes(1))).unwrap();
        assert_eq!(
            session.computed_style(label).unwrap().extension(line),
            Some(named(2))
        );
        assert_ne!(before, session.reader_extended(label));
    }
}
