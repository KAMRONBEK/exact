use super::*;
use exact_core::{
    layout_seam::{Constraints, SessionInputs, TextRequest},
    style_ir::{StyleOperand, StylePropId, StyleValue},
};

mod replacements;

impl CoreLeaf {
    pub(crate) fn new(
        kind: LayoutKind,
        text: DriverText,
        font: FontSize,
        measurer: Rc<RefCell<TextSource>>,
        asked: Rc<Asked>,
    ) -> Self {
        Self::with_natural(kind, text, None, font, None, None, measurer, asked)
    }
}

/// The leaf a node with these measurement typography rows is given.
pub(crate) fn styled(base: CoreLeaf, typography: TypographyRows) -> Rc<dyn MeasureLeaf> {
    Rc::new(TypographicLeaf {
        base,
        typography: Some(typography),
        runs: None,
    })
}

#[test]
fn plain_text_leaf_attaches_only_measurement_typography() {
    assert_eq!(std::mem::size_of::<FontSize>(), 24);
    assert!(std::mem::size_of::<CoreLeaf>() < std::mem::size_of::<TypographicLeaf>());
    let measure = |declaration| {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let captured = seen.clone();
        let measure = Rc::new(move |r: &TextRequest<'_>| {
            captured.borrow_mut().push(r.typography);
            [10., 20., 15.]
        });
        let mut session = SessionInputs {
            measure: Some(measure),
            ..SessionInputs::from(1)
        }
        .session();
        session.set_layout_driver(Some(
            with_typography(crate::driver_block_without_inline()).unwrap(),
        ));
        session
            .turn(|turn| {
                let id = turn.layout_node(
                    "text",
                    None,
                    LayoutKind::Text,
                    Constraints::new(100 * 64, 100 * 64),
                    Default::default(),
                )?;
                if let Some((property, value)) = declaration {
                    turn.set_style_value(id, property, Some(StyleOperand::Value(value)))?;
                }
                Ok(())
            })
            .unwrap();
        let requests = seen.borrow();
        assert!(!requests.is_empty());
        assert!(requests.iter().all(|r| *r == requests[0]));
        requests[0]
    };
    let plain = measure(None);
    assert_eq!(plain, TypographyRows::default());
    let decorated = measure(Some((StylePropId::TEXT_DECORATION, StyleValue::Keyword(1))));
    assert_eq!(plain, decorated);
    let spaced = measure(Some((
        StylePropId::LETTER_SPACING,
        StyleValue::Factor(2.0f32.to_bits()),
    )));
    assert_eq!(
        spaced,
        TypographyRows {
            spacing: 2.0f32.to_bits(),
            ..plain
        }
    );
}

#[test]
fn multi_run_tier1_leaf_measures_distinct_runs_and_rolls_back() {
    use exact_core::style_ir::TextFace;
    let seen: Rc<RefCell<Vec<Vec<(String, f32, u16, f32)>>>> = Rc::new(RefCell::new(vec![]));
    let cap = seen.clone();
    let measure = Rc::new(move |r: &TextRequest<'_>| {
        if r.runs.is_empty() {
            cap.borrow_mut().push(vec![(
                r.text.to_string(),
                r.size,
                r.weight,
                f32::from_bits(r.typography.spacing),
            )]);
            [r.text.len() as f32 * r.size * 0.5, r.size * 1.2, r.size]
        } else {
            let mut rows = Vec::with_capacity(r.runs.len());
            let mut w = 0.0f32;
            let mut max_s = 0.0f32;
            for run in r.runs {
                rows.push((
                    run.text.to_string(),
                    run.size,
                    run.weight,
                    run.letter_spacing,
                ));
                w += run.text.len() as f32 * (run.size * 0.5 + run.letter_spacing);
                max_s = max_s.max(run.size);
            }
            cap.borrow_mut().push(rows);
            [w, max_s * 1.2, max_s]
        }
    });
    let mut session = SessionInputs {
        measure: Some(measure),
        ..SessionInputs::from(1)
    }
    .session();
    session.set_layout_driver(Some(
        with_typography(crate::driver_block_without_inline()).unwrap(),
    ));
    let mut text_id = SlotId::initial(0);
    session
        .turn(|turn| {
            text_id = turn.layout_node(
                "Hello bold link",
                None,
                LayoutKind::Text,
                Constraints::new(400 * 64, 400 * 64),
                Default::default(),
            )?;
            Ok(())
        })
        .unwrap();
    let plain_out = session.layout_output(text_id).unwrap();
    seen.borrow_mut().clear();

    let runs = vec![
        OwnedTextRun {
            text: "Hello ".into(),
            size: 16.,
            weight: 400,
            face: TextFace::default(),
            leading: None,
            letter_spacing: 0.,
            ..Default::default()
        },
        OwnedTextRun {
            text: "bold ".into(),
            size: 24.,
            weight: 700,
            face: TextFace::default(),
            leading: None,
            letter_spacing: 1.5,
            ..Default::default()
        },
        OwnedTextRun {
            text: "link".into(),
            size: 16.,
            weight: 500,
            face: TextFace::default(),
            leading: None,
            letter_spacing: 0.,
            ..Default::default()
        },
    ];
    session
        .turn(|turn| turn.set_text_runs(text_id, Some(runs.clone().into_boxed_slice())))
        .unwrap();
    let multi_out = session.layout_output(text_id).unwrap();
    assert!(multi_out.rect.height > plain_out.rect.height);
    let calls = seen.borrow().clone();
    assert!(!calls.is_empty());
    assert_eq!(calls.last().unwrap().len(), 3);
    assert_eq!(calls.last().unwrap()[1].1, 24.);
    assert_eq!(calls.last().unwrap()[1].2, 700);
    assert_eq!(calls.last().unwrap()[1].3, 1.5);

    // Seeded refusal: invalid run size fails loudly and rolls back cleanly to prior runs.
    let bad_runs = vec![OwnedTextRun {
        text: "bad".into(),
        size: -1.,
        weight: 400,
        face: TextFace::default(),
        leading: None,
        letter_spacing: 0.,
        ..Default::default()
    }];
    let err = session.turn(|turn| {
        turn.set_text_runs(text_id, None)?;
        turn.set_text_runs(text_id, Some(bad_runs.into_boxed_slice()))
    });
    assert_eq!(
        err,
        Err(exact_core::CoreVerdict::Refused(
            exact_core::RefusalCause::Fault(CoreFault::MalformedStyle)
        ))
    );
    assert_eq!(session.layout_output(text_id).unwrap(), multi_out);

    // Clearing runs returns to exact single-run geometry.
    session
        .turn(|turn| turn.set_text_runs(text_id, None))
        .unwrap();
    assert_eq!(session.layout_output(text_id).unwrap(), plain_out);
}

#[test]
fn fixed_text_skips_measurement_and_invalidates_on_change() {
    let seen = Rc::new(RefCell::new(Vec::<String>::new()));
    let captured = seen.clone();
    let measure = Rc::new(move |r: &TextRequest<'_>| {
        captured.borrow_mut().push(r.text.to_string());
        let lines = r.text.split('\n').count().max(1) as f32;
        let max_chars = r.text.split('\n').map(str::len).max().unwrap_or(0) as f32;
        [max_chars * 10., 16. * lines, 14.]
    });
    let mut session = SessionInputs {
        measure: Some(measure),
        ..SessionInputs::from(1)
    }
    .session();
    session.set_layout_driver(Some(crate::driver_flex_without_inline()));

    let mut parent_id = SlotId::initial(0);
    let mut text_id = SlotId::initial(0);
    session
        .turn(|turn| {
            parent_id = turn.layout_node(
                "parent",
                None,
                LayoutKind::Container,
                Constraints::new(200 * 64, 100 * 64),
                Default::default(),
            )?;
            turn.set_style_value(
                parent_id,
                StylePropId::DISPLAY,
                Some(StyleOperand::Value(StyleValue::Display(
                    exact_core::style_ir::Display::Flex,
                ))),
            )?;
            turn.set_style_value(
                parent_id,
                StylePropId::WIDTH,
                Some(StyleOperand::Value(StyleValue::Points(200.0f32.to_bits()))),
            )?;
            turn.set_style_value(
                parent_id,
                StylePropId::HEIGHT,
                Some(StyleOperand::Value(StyleValue::Points(100.0f32.to_bits()))),
            )?;
            text_id = turn.layout_node(
                "text",
                Some(parent_id),
                LayoutKind::Text,
                Constraints::default(),
                Default::default(),
            )?;
            turn.set_style_value(
                text_id,
                StylePropId::WIDTH,
                Some(StyleOperand::Value(StyleValue::Points(80.0f32.to_bits()))),
            )?;
            turn.set_style_value(
                text_id,
                StylePropId::HEIGHT,
                Some(StyleOperand::Value(StyleValue::Points(20.0f32.to_bits()))),
            )?;
            turn.set_style_value(
                text_id,
                StylePropId::SHRINK,
                Some(StyleOperand::Value(StyleValue::Factor(0.0f32.to_bits()))),
            )?;
            for axis in [StylePropId::OVERFLOW_X, StylePropId::OVERFLOW_Y] {
                let hidden = StyleOperand::Value(StyleValue::Keyword(1));
                turn.set_style_value(text_id, axis, Some(hidden))?;
            }
            turn.set_text(text_id, "100")?;
            Ok(())
        })
        .unwrap();
    let initial_out = session.layout_output(text_id).unwrap();
    assert_eq!(initial_out.rect.width, 80 * 64);
    assert_eq!(initial_out.rect.height, 20 * 64);
    let calls_after_mount = seen.borrow().len();

    // Single-line non-empty text update on fixed-size text skips measurement.
    session.turn(|turn| turn.set_text(text_id, "200")).unwrap();
    assert_eq!(
        seen.borrow().len(),
        calls_after_mount,
        "fixed-size single-line text update must not re-measure"
    );
    assert_eq!(session.layout_output(text_id).unwrap(), initial_out);

    // Changing style to auto width after a skipped leaf update invalidates and measures
    // the latest text ("200"), not the stale initial text ("100").
    session
        .turn(|turn| turn.set_style_value(text_id, StylePropId::WIDTH, None))
        .unwrap();
    assert!(seen.borrow().len() > calls_after_mount);
    assert_eq!(seen.borrow().last().map(String::as_str), Some("200"));

    // Nor does any other text of this size: the box clips its lines, and nobody reads their
    // baseline. Without the width the latest text is measured.
    let fixed = StyleOperand::Value(StyleValue::Points(80.0f32.to_bits()));
    for latest in ["line1\nline2", "300", ""] {
        session
            .turn(|turn| turn.set_style_value(text_id, StylePropId::WIDTH, Some(fixed.clone())))
            .unwrap();
        let before = seen.borrow().len();
        session.turn(|turn| turn.set_text(text_id, latest)).unwrap();
        assert_eq!(seen.borrow().len(), before);
        assert_eq!(
            session.layout_output(text_id).unwrap().rect,
            initial_out.rect
        );
        session
            .turn(|turn| turn.set_style_value(text_id, StylePropId::WIDTH, None))
            .unwrap();
        // A text without words has nothing to measure.
        let measured = if latest.is_empty() { "300" } else { latest };
        assert_eq!(seen.borrow().last().map(String::as_str), Some(measured));
    }
    // Spaces are measured only while they are kept.
    session.turn(|turn| turn.set_text(text_id, "  ")).unwrap();
    for (keyword, measured) in [(1, "  "), (0, "400")] {
        session
            .turn(|turn| {
                let kept = StyleOperand::Value(StyleValue::Keyword(keyword));
                turn.set_style_value(text_id, StylePropId::WHITE_SPACE, Some(kept))
            })
            .unwrap();
        if keyword == 0 {
            session.turn(|turn| turn.set_text(text_id, "400")).unwrap();
            session.turn(|turn| turn.set_text(text_id, " ")).unwrap();
        }
        assert_eq!(seen.borrow().last().map(String::as_str), Some(measured));
    }
    session
        .turn(|turn| turn.set_style_value(text_id, StylePropId::WIDTH, Some(fixed)))
        .unwrap();

    // A definite width still depends on the text when its minimum is intrinsic.
    session
        .turn(|turn| {
            turn.set_text(text_id, "short")?;
            turn.set_style_value(
                text_id,
                StylePropId::MIN_WIDTH,
                Some(StyleOperand::Value(StyleValue::Keyword(1))),
            )
        })
        .unwrap();
    assert_eq!(session.layout_output(text_id).unwrap().rect.width, 80 * 64);
    session
        .turn(|turn| turn.set_text(text_id, "long label"))
        .unwrap();
    assert_eq!(session.layout_output(text_id).unwrap().rect.width, 100 * 64);
    session
        .turn(|turn| turn.set_style_value(text_id, StylePropId::MIN_WIDTH, None))
        .unwrap();

    // Parent switching to baseline alignment invalidates a stale fixed-text child.
    session.turn(|turn| turn.set_text(text_id, "400")).unwrap();
    let before_fixed = seen.borrow().len();
    session.turn(|turn| turn.set_text(text_id, "500")).unwrap();
    assert_eq!(seen.borrow().len(), before_fixed);
    session
        .turn(|turn| {
            turn.set_style_value(
                parent_id,
                StylePropId::ALIGN,
                Some(StyleOperand::Value(StyleValue::Align(
                    exact_core::style_ir::Align::Baseline,
                ))),
            )
        })
        .unwrap();
    assert!(seen.borrow().len() > before_fixed);
    assert_eq!(seen.borrow().last().map(String::as_str), Some("500"));

    // Non-fixed cases must NOT skip measurement: percent width, shrinkable flex item,
    // and non-auto flex-basis.
    session
        .turn(|turn| {
            turn.set_style_value(parent_id, StylePropId::ALIGN, None)?;
            turn.set_style_value(
                text_id,
                StylePropId::WIDTH,
                Some(StyleOperand::Value(StyleValue::Percent(5000))),
            )
        })
        .unwrap();
    let before_pct = seen.borrow().len();
    session.turn(|turn| turn.set_text(text_id, "600")).unwrap();
    assert!(seen.borrow().len() > before_pct);

    session
        .turn(|turn| {
            turn.set_style_value(
                text_id,
                StylePropId::WIDTH,
                Some(StyleOperand::Value(StyleValue::Points(80.0f32.to_bits()))),
            )?;
            turn.set_style_value(
                text_id,
                StylePropId::SHRINK,
                Some(StyleOperand::Value(StyleValue::Factor(1.0f32.to_bits()))),
            )?;
            turn.set_style_value(
                text_id,
                StylePropId::FLEX_GROW,
                Some(StyleOperand::Value(StyleValue::Factor(1.0f32.to_bits()))),
            )
        })
        .unwrap();
    let before_shrink = seen.borrow().len();
    session.turn(|turn| turn.set_text(text_id, "700")).unwrap();
    assert!(seen.borrow().len() > before_shrink);

    session
        .turn(|turn| {
            turn.set_style_value(
                text_id,
                StylePropId::SHRINK,
                Some(StyleOperand::Value(StyleValue::Factor(0.0f32.to_bits()))),
            )?;
            turn.set_style_value(
                text_id,
                StylePropId::FLEX_BASIS,
                Some(StyleOperand::Value(StyleValue::Points(0.0f32.to_bits()))),
            )
        })
        .unwrap();
    let before_basis = seen.borrow().len();
    session.turn(|turn| turn.set_text(text_id, "800")).unwrap();
    assert!(seen.borrow().len() > before_basis);
}

#[test]
fn native_button_caption_sizing_fits_label_when_policy_enabled_and_preserves_default_off() {
    use exact_core::style_ir::{Display, FlexDirection, StyleIr, StyleRule, StyleSite};

    let row = [
        (StylePropId::DISPLAY, StyleValue::Display(Display::Flex)),
        (
            StylePropId::FLEX_DIRECTION,
            StyleValue::FlexDirection(FlexDirection::Row),
        ),
    ]
    .map(|(property, value)| StyleRule {
        selector: Default::default(),
        specificity: 0,
        order: 0,
        property,
        operand: StyleOperand::Value(value),
    });
    let row_site = StyleSite::new(StyleIr::compile(&row).unwrap());
    let widths = |enabled, depth, point_width: Option<f32>| {
        let mut inputs = SessionInputs::from(1);
        inputs.native_button_sizing = enabled;
        if let Some(width) = point_width {
            inputs.measure = Some(Rc::new(move |_| [width, 20., 16.]));
        }
        let mut s = inputs.session();
        s.set_layout_driver(Some(crate::driver_all_without_inline()));
        let (button, caption, symbol) = s
            .turn(|t| {
                let root = t.layout_node(
                    "",
                    None,
                    LayoutKind::Container,
                    Constraints::new(600 * 64, 200 * 64),
                    row_site.clone(),
                )?;
                let mut child = |parent, kind, text| {
                    t.layout_node(
                        text,
                        Some(parent),
                        kind,
                        Constraints::default(),
                        StyleSite::default(),
                    )
                };
                let button = child(root, LayoutKind::Button, "")?;
                let mut holder = button;
                for _ in 0..depth {
                    holder = child(holder, LayoutKind::Container, "")?;
                }
                let caption = child(holder, LayoutKind::Text, "Save Changes to Workspace")?;
                let symbol = child(holder, LayoutKind::Image, "")?;
                // An unmeasured sibling must not erase the consuming cell's size.
                child(holder, LayoutKind::Image, "")?;
                Ok((button, caption, symbol))
            })
            .unwrap();
        let before = s.layout_output(button).unwrap().rect.width;
        s.turn(|t| t.set_text(caption, "OK")).unwrap();
        let short = s.layout_output(button).unwrap().rect.width;
        s.turn(|t| t.set_intrinsic_size(symbol, Some((122., 46.))))
            .unwrap();
        let face = s.layout_output(button).unwrap().rect;
        if enabled {
            assert_eq!((face.width, face.height), (122 * 64, 46 * 64));
        } else {
            assert_eq!(face.width, short);
        }
        s.turn(|t| t.set_intrinsic_size(symbol, None)).unwrap();
        assert_eq!(s.layout_output(button).unwrap().rect.width, short);
        (before, short)
    };
    assert_eq!(widths(false, 0, None), (64 * 64, 64 * 64));
    let (long, short) = widths(true, 0, None);
    assert!(long > 160 * 64 && short < long, "{long} -> {short}");
    assert_eq!(widths(true, 63, None), (long, short));
    assert_eq!(widths(true, 256, None), (long, short));

    // A 41.4 pt title draws at 41⅔ pt on a 3× screen. Both button edges
    // can round independently, so keep enough room even when centered.
    assert_eq!(widths(true, 0, Some(41.4)).0, 66 * 64);
    assert_eq!(widths(true, 0, Some(42.)).0, 66 * 64);

    // A symbol alone has the same shrink limit as a titled face.
    for (available, expected) in [(200, 122), (88, 88), (40, 64)] {
        let mut inputs = SessionInputs::from(1);
        inputs.native_button_sizing = true;
        let mut s = inputs.session();
        s.set_layout_driver(Some(crate::driver_all_without_inline()));
        let button = s
            .turn(|t| {
                let root = t.layout_node(
                    "",
                    None,
                    LayoutKind::Container,
                    Constraints::new(available * 64, 200 * 64),
                    row_site.clone(),
                )?;
                let button = t.layout_node(
                    "",
                    Some(root),
                    LayoutKind::Button,
                    Constraints::default(),
                    StyleSite::default(),
                )?;
                let symbol = t.layout_node(
                    "",
                    Some(button),
                    LayoutKind::Image,
                    Constraints::default(),
                    StyleSite::default(),
                )?;
                t.set_intrinsic_size(symbol, Some((122., 46.)))?;
                Ok(button)
            })
            .unwrap();
        assert_eq!(
            s.layout_output(button).unwrap().rect.width,
            expected * 64,
            "row {available}"
        );
    }
}

#[test]
fn webview_leaf_accepts_intrinsic_size_and_updates_auto_height() {
    let mut session = SessionInputs::from(1).session();
    session.set_layout_driver(Some(crate::driver_block_without_inline()));
    let mut wv = SlotId::initial(0);
    session
        .turn(|turn| {
            wv = turn.layout_node(
                "",
                None,
                LayoutKind::WebView,
                Constraints::new(600 * 64, 800 * 64),
                Default::default(),
            )?;
            Ok(())
        })
        .unwrap();
    let initial = session.layout_output(wv).unwrap();
    assert_eq!(initial.rect.width, 300 * 64);
    assert_eq!(initial.rect.height, 150 * 64);

    session
        .turn(|turn| turn.set_intrinsic_size(wv, Some((600.0, 420.0))))
        .unwrap();
    let resized = session.layout_output(wv).unwrap();
    assert_eq!(resized.rect.width, 600 * 64);
    assert_eq!(resized.rect.height, 420 * 64);
}

#[test]
fn a_native_view_moves_the_line_of_its_row_when_only_its_baseline_changes() {
    use exact_core::style_ir::{Align, Display, Selector, StyleIr, StyleRule, StyleSite};
    let mut session = SessionInputs {
        measure: Some(Rc::new(|_: &TextRequest<'_>| [32., 20., 15.])),
        ..SessionInputs::from(1)
    }
    .session();
    session.set_layout_driver(Some(crate::driver_all_without_inline()));
    let row = StyleSite::new(
        StyleIr::compile(
            &[
                (StylePropId::DISPLAY, StyleValue::Display(Display::Flex)),
                (StylePropId::ALIGN, StyleValue::Align(Align::Baseline)),
            ]
            .map(|(property, value)| StyleRule {
                selector: Selector::default(),
                specificity: 1,
                order: 0,
                property,
                operand: StyleOperand::Value(value),
            }),
        )
        .unwrap(),
    );
    let (native, text) = session
        .turn(|turn| {
            let space = Constraints::new(300 * 64, 100 * 64);
            let root = turn.layout_node("", None, LayoutKind::Container, space, row)?;
            let mut child = |kind| {
                let none = Constraints::default();
                turn.layout_node("", Some(root), kind, none, StyleSite::default())
            };
            let nodes = (child(LayoutKind::NativeView)?, child(LayoutKind::Text)?);
            turn.set_text(nodes.1, "suffix")?;
            Ok(nodes)
        })
        .unwrap();
    // The text's own baseline is 15 below its top. Without one, the view stands on its bottom edge.
    for (baseline, line) in [
        (None, 48.),
        (Some(25.08), 25.08),
        (Some(30.36), 30.36),
        (Some(48.), 48.),
        (Some(30.36), 30.36),
        (None, 48.),
    ] {
        session
            .turn(|turn| turn.set_native_measurement(native, Some((64., 48.)), baseline))
            .unwrap();
        let view = session.layout_output(native).unwrap().rect;
        assert_eq!((view.y, view.width, view.height), (0, 64 * 64, 48 * 64));
        let top = session.layout_output(text).unwrap().rect.y;
        let expected = ((line - 15.) * 64_f64).round() as i32;
        assert_eq!(top, expected, "{baseline:?}");
    }
    // A box shorter than the reported line holds the baseline at its bottom.
    session
        .turn(|turn| {
            turn.set_native_measurement(native, Some((64., 48.)), Some(30.36))?;
            let height = StyleOperand::Value(StyleValue::Length(20 * 64));
            turn.set_style_value(native, StylePropId::HEIGHT, Some(height))
        })
        .unwrap();
    assert_eq!(session.layout_output(text).unwrap().rect.y, 5 * 64);

    for invalid in [f32::NAN, f32::INFINITY, -1.] {
        let refused = session
            .turn(|turn| turn.set_native_measurement(native, Some((64., 48.)), Some(invalid)));
        assert!(refused.is_err(), "{invalid}");
    }
    assert!(session
        .turn(|turn| turn.set_native_measurement(text, None, Some(1.)))
        .is_err());
}

#[test]
fn a_rolled_back_baseline_leaves_the_driver_as_it_was() {
    let mut driver = crate::inspectable_driver();
    let [root, native] = [0, 1].map(SlotId::initial);
    let style = ComputedStyle::default();
    let source = TextSource::default();
    let space = Some(Constraints::new(6400, 6400));
    driver.begin();
    for (id, parent, kind, space) in [
        (root, None, LayoutKind::Container, space),
        (native, Some(root), LayoutKind::NativeView, None),
    ] {
        driver.mount(id, parent, kind, &style, "", space).unwrap();
    }
    driver.set_intrinsic_size(native, Some((64., 48.))).unwrap();
    driver.set_native_baseline(native, Some(25.)).unwrap();
    driver.flush_sync(&source, &mut |_| Ok(())).unwrap();
    while !driver.commit() {}
    driver.settle();
    let before = driver.state_text();
    for reported in [Some(Some(30.)), Some(None), None] {
        driver.begin();
        match reported {
            Some(baseline) => driver.set_native_baseline(native, baseline).unwrap(),
            None => while !driver.unmount(native).unwrap() {},
        }
        driver.flush_sync(&source, &mut |_| Ok(())).unwrap();
        assert_ne!(driver.state_text(), before);
        while driver.rollback().is_none() {}
        assert_eq!(driver.state_text(), before);
    }
}

#[test]
fn buttons_look_for_titles_only_after_a_caption_names_some() {
    let mut driver = crate::inspectable_driver();
    driver.set_native_button_sizing(true);
    let [root, label, button, caption] = [0, 1, 2, 3].map(SlotId::initial);
    let style = ComputedStyle::default();
    let source = TextSource::default();
    driver.begin();
    for (id, parent, kind, space) in [
        (
            root,
            None,
            LayoutKind::Container,
            Some(Constraints::new(6400, 6400)),
        ),
        (label, Some(root), LayoutKind::Text, None),
        (button, Some(root), LayoutKind::Button, None),
        (caption, Some(button), LayoutKind::Text, None),
    ] {
        driver.mount(id, parent, kind, &style, "A", space).unwrap();
    }
    driver.set_text_reservation(label, Some("ABC")).unwrap();
    driver.flush_sync(&source, &mut |_| Ok(())).unwrap();
    assert!(!driver.looks_for_titles());
    driver.set_text_reservation(caption, Some("ABC")).unwrap();
    assert!(driver.looks_for_titles());
}

#[test]
fn leaf_edits_leave_other_slots_alone_and_roll_back_across_flushes() {
    let mut driver = crate::inspectable_driver();
    driver.set_native_button_sizing(true);
    let [root, image, label, other, button, caption] = [0, 1, 2, 3, 4, 5].map(SlotId::initial);
    let style = ComputedStyle::default();
    let source = TextSource::default();
    let run = |size| {
        Some(
            vec![OwnedTextRun {
                text: "A".into(),
                size,
                ..Default::default()
            }]
            .into_boxed_slice(),
        )
    };
    driver.begin();
    driver
        .mount(
            root,
            None,
            LayoutKind::Container,
            &style,
            "",
            Some(Constraints::new(6400, 6400)),
        )
        .unwrap();
    for (id, parent, kind) in [
        (image, root, LayoutKind::Image),
        (label, root, LayoutKind::Text),
        (other, root, LayoutKind::Text),
        (button, root, LayoutKind::Button),
        (caption, button, LayoutKind::Text),
    ] {
        driver
            .mount(id, Some(parent), kind, &style, "A", None)
            .unwrap();
    }
    driver.set_intrinsic_size(image, Some((10., 20.))).unwrap();
    for id in [label, other] {
        driver.set_text_reservation(id, Some("ABC")).unwrap();
        driver.set_text_runs(id, run(12.)).unwrap();
    }
    driver.set_covered(label, true).unwrap();
    driver.flush_sync(&source, &mut |_| Ok(())).unwrap();
    while !driver.commit() {}
    driver.settle();
    let before = driver.state_text();
    let references = |d: &crate::CoreLayoutDriver| {
        (
            Rc::strong_count(&d.reservations[&other].text),
            Rc::strong_count(&d.text_runs[&other]),
        )
    };
    let kept = references(&driver);
    driver.begin();
    driver.set_covered(label, false).unwrap();
    driver.set_text(caption, "B").unwrap();
    driver.set_intrinsic_size(image, Some((30., 40.))).unwrap();
    driver.set_text_reservation(label, Some("DEF")).unwrap();
    driver.set_text_runs(label, run(16.)).unwrap();
    assert_eq!(references(&driver), kept);
    assert!(driver.dirty_buttons.contains(&button));
    driver.flush_sync(&source, &mut |_| Ok(())).unwrap();
    assert!(driver.dirty_buttons.is_empty());
    for id in [image, label] {
        while !driver.unmount(id).unwrap() {}
    }
    driver.flush_sync(&source, &mut |_| Ok(())).unwrap();
    while driver.rollback().is_none() {}
    assert!(driver.dirty_buttons.is_empty());
    assert!(driver.covered.contains(&label));
    assert_eq!(driver.text_runs[&label][0].size, 12.);
    assert_eq!(driver.state_text(), before);
}

/// The numbers are UIKit's own, on iOS 27, for every kind of button configuration.
#[test]
fn button_titles_keep_uikits_distance_at_every_text_size() {
    use crate::flush::title_insets;
    let bodies = [14., 15., 16., 17., 19., 21., 23., 28., 33., 40., 47., 53.];
    let sides = [12, 12, 12, 12, 12, 12, 12, 14, 16, 18, 20, 22];
    assert_eq!(bodies.map(title_insets), sides.map(|side| 2 * side * 64));

    let mut driver = crate::inspectable_driver();
    driver.set_native_button_sizing(true);
    let [root, button, caption] = [0, 1, 2].map(SlotId::initial);
    let style = ComputedStyle::default();
    let source = TextSource::default();
    let space = Some(Constraints::new(6400 * 64, 6400 * 64));
    let width = |driver: &crate::CoreLayoutDriver| {
        driver
            .nodes
            .find(&crate::slot_key(button))
            .unwrap()
            .size
            .width
            .raw()
    };
    let commit = |driver: &mut crate::CoreLayoutDriver| {
        driver.flush_sync(&source, &mut |_| Ok(())).unwrap();
        while !driver.commit() {}
        driver.settle();
    };
    driver.begin();
    for (id, parent, kind, space) in [
        (root, None, LayoutKind::Container, space),
        (button, Some(root), LayoutKind::Button, space),
        (caption, Some(button), LayoutKind::Text, None),
    ] {
        driver
            .mount(id, parent, kind, &style, "A long title", space)
            .unwrap();
    }
    commit(&mut driver);
    let before = width(&driver);

    // The title keeps its size, and the button still grows with the text size.
    driver.begin();
    assert!(driver.set_title_insets(title_insets(53.)));
    assert!(!driver.set_title_insets(title_insets(53.)));
    driver.flush_sync(&source, &mut |_| Ok(())).unwrap();
    assert_eq!(width(&driver), before + 20 * 64);
    while driver.rollback().is_none() {}
    assert_eq!(width(&driver), before);
    driver.begin();
    driver.set_text(caption, "A long titl!").unwrap();
    commit(&mut driver);
    assert_eq!(width(&driver), before);

    driver.begin();
    driver.set_title_insets(title_insets(28.));
    commit(&mut driver);
    assert_eq!(width(&driver), before + 4 * 64);
}

/// A title of 42 points at the largest text size, in a group limited to a category.
#[test]
fn a_text_size_limit_holds_the_distance_beside_a_title() {
    use exact_core::style_ir::{BodyFont, StyleIr, StyleRule, StyleSite};
    let width = |category| {
        let mut inputs = SessionInputs::from(1);
        inputs.native_button_sizing = true;
        inputs.body = BodyFont::from_points(53.).unwrap();
        inputs.measure = Some(Rc::new(|_| [42., 20., 16.]));
        let mut driver = crate::inspectable_driver();
        driver.begin();
        driver.set_title_insets(crate::flush::title_insets(53.));
        while !driver.commit() {}
        let mut session = inputs.session();
        session.set_layout_driver(Some(Box::new(driver)));
        let limit = StyleRule {
            selector: Default::default(),
            specificity: 0,
            order: 0,
            property: StylePropId::MAX_TEXT_SIZE,
            operand: StyleOperand::Value(StyleValue::Keyword(category)),
        };
        let limit = StyleSite::new(StyleIr::compile(&[limit]).unwrap());
        let space = Constraints::new(600 * 64, 200 * 64);
        let button = session
            .turn(|t| {
                let root = t.layout_node("", None, LayoutKind::Container, space, limit)?;
                let none = Constraints::default();
                let site = StyleSite::default;
                let button = t.layout_node("", Some(root), LayoutKind::Button, none, site())?;
                t.layout_node("Skip", Some(button), LayoutKind::Text, none, site())?;
                Ok(button)
            })
            .unwrap();
        session.layout_output(button).unwrap().rect.width / 64
    };
    assert_eq!([0, 12, 8, 7].map(width), [86, 86, 70, 66]);
}

#[test]
fn a_button_is_as_high_as_the_lines_of_its_title() {
    use exact_core::style_ir::{Display, FlexDirection};
    let mut column = ComputedStyle::default();
    (column.display, column.flex_direction) = (Display::Flex, FlexDirection::Column);
    let size = |room: i32| {
        let mut driver = crate::inspectable_driver();
        driver.set_native_button_sizing(true);
        let [root, button, caption] = [0, 1, 2].map(SlotId::initial);
        let style = ComputedStyle::default();
        let space = Some(Constraints::new(room * 64, 6400 * 64));
        driver.begin();
        for (id, parent, kind, style, space) in [
            (root, None, LayoutKind::Container, &column, space),
            (button, Some(root), LayoutKind::Button, &style, space),
            (caption, Some(button), LayoutKind::Text, &style, None),
        ] {
            driver
                .mount(id, parent, kind, style, "Show item counts", space)
                .unwrap();
        }
        driver
            .flush_sync(&TextSource::default(), &mut |_| Ok(()))
            .unwrap();
        while !driver.commit() {}
        driver.settle();
        let node = driver.nodes.find(&crate::slot_key(button)).unwrap();
        [node.size.width.raw() / 64, node.size.height.raw() / 64]
    };
    // Sixteen letters of 8 points and 12 points on each side.
    let [width, height] = size(152);
    assert_eq!([width, height], [152, size(6400)[1]]);
    let [narrow, lines] = size(151);
    assert_eq!(narrow, 151);
    // AppKit keeps the title on one line.
    let grows = !cfg!(exact_host_appkit);
    assert_eq!(lines > height, grows, "{lines} and {height}");
}

fn symbol_button(
    column: bool,
    with_text: bool,
    gap_px: f32,
    sym_pt: f32,
) -> (exact_core::CoreSession, SlotId, SlotId) {
    use exact_core::scene_delta::StringProperty;
    use exact_core::style_ir::FlexDirection;

    let mut inputs = SessionInputs::from(1);
    inputs.native_button_sizing = true;
    let mut s = inputs.session();
    s.set_layout_driver(Some(crate::driver_all_without_inline()));
    let (button, img) = s
        .turn(|t| {
            let root = t.layout_node(
                "",
                None,
                LayoutKind::Container,
                Constraints::new(400 * 64, 400 * 64),
                Default::default(),
            )?;
            let btn = t.layout_node(
                "",
                Some(root),
                LayoutKind::Button,
                Constraints::default(),
                Default::default(),
            )?;
            if column {
                t.set_style_value(
                    btn,
                    StylePropId::FLEX_DIRECTION,
                    Some(StyleOperand::Value(StyleValue::FlexDirection(
                        FlexDirection::Column,
                    ))),
                )?;
            }
            if gap_px > 0.0 {
                t.set_style_value(
                    btn,
                    StylePropId::GAP,
                    Some(StyleOperand::Value(StyleValue::Length(
                        (gap_px * 64.0) as i32,
                    ))),
                )?;
            }
            let img = t.layout_node(
                "",
                Some(btn),
                LayoutKind::Image,
                Constraints::default(),
                Default::default(),
            )?;
            t.set_style_value(
                img,
                StylePropId::FONT_SIZE,
                Some(StyleOperand::Value(StyleValue::Points(sym_pt.to_bits()))),
            )?;
            t.set_string_property(img, StringProperty::ImageSource, "symbol:sf/star")?;
            if with_text {
                t.layout_node(
                    "Favorite",
                    Some(btn),
                    LayoutKind::Text,
                    Constraints::default(),
                    Default::default(),
                )?;
            }
            Ok((btn, img))
        })
        .unwrap();
    (s, button, img)
}

#[test]
fn button_symbol_gap_and_icon_only_size_without_button_metrics() {
    let measure = |column, with_text, gap_px, sym_pt| {
        let (s, button, _) = symbol_button(column, with_text, gap_px, sym_pt);
        let r = s.layout_output(button).unwrap().rect;
        [r.width, r.height]
    };

    let row_no_gap = measure(false, true, 0.0, 20.0);
    let row_with_gap = measure(false, true, 12.0, 20.0);
    assert_eq!(
        row_with_gap[0] - row_no_gap[0],
        12 * 64,
        "row gap widens button"
    );
    let col_no_gap = measure(true, true, 0.0, 20.0);
    let col_with_gap = measure(true, true, 10.0, 20.0);
    assert_eq!(
        col_with_gap[1] - col_no_gap[1],
        10 * 64,
        "column gap tallens button"
    );
    assert!(
        col_with_gap[1] > row_no_gap[1],
        "column stacks symbol over title"
    );
    let icon_small = measure(false, false, 0.0, 20.0);
    let icon_large = measure(false, false, 0.0, 36.0);
    assert_eq!(
        icon_large[0] - icon_small[0],
        16 * 64,
        "icon-only width follows symbol size"
    );
    assert!(
        icon_large[1] > icon_small[1],
        "icon-only height follows symbol size"
    );
}

#[test]
fn pending_button_symbols_keep_their_estimated_size() {
    let size = |title, points| {
        let (s, button, _) = symbol_button(false, title, 12., points);
        let r = s.layout_output(button).unwrap().rect;
        [r.width, r.height]
    };
    assert_eq!(
        [size(true, 20.), size(false, 20.), size(false, 36.)],
        [[120, 34], [44, 34], [60, 48]].map(|pair| pair.map(|px| px * 64))
    );
}

/// The image's rectangle in a column or row of 400 × 60 that stretches its items.
fn stretched_image(
    column: bool,
    source: &str,
    given: &[(StylePropId, StyleValue)],
) -> (exact_core::CoreSession, SlotId) {
    use exact_core::{scene_delta::StringProperty::ImageSource, style_ir::FlexDirection};
    let mut s = SessionInputs::from(1).session();
    s.set_layout_driver(Some(crate::driver_all_without_inline()));
    let img = s
        .turn(|t| {
            let space = Constraints::new(400 * 64, 60 * 64);
            let root = t.layout_node("", None, LayoutKind::Container, space, Default::default())?;
            let none = Constraints::default();
            let parent = t.layout_node(
                "",
                Some(root),
                LayoutKind::Container,
                none,
                Default::default(),
            )?;
            let img = t.layout_node(
                "",
                Some(parent),
                LayoutKind::Image,
                none,
                Default::default(),
            )?;
            let direction = if column {
                FlexDirection::Column
            } else {
                FlexDirection::Row
            };
            for (id, prop, value) in [
                (
                    parent,
                    StylePropId::DISPLAY,
                    StyleValue::Display(exact_core::style_ir::Display::Flex),
                ),
                (
                    parent,
                    StylePropId::FLEX_DIRECTION,
                    StyleValue::FlexDirection(direction),
                ),
                (parent, StylePropId::WIDTH, StyleValue::Length(400 * 64)),
                (parent, StylePropId::HEIGHT, StyleValue::Length(60 * 64)),
            ] {
                t.set_style_value(id, prop, Some(StyleOperand::Value(value)))?;
            }
            for (prop, value) in given {
                t.set_style_value(img, *prop, Some(StyleOperand::Value(*value)))?;
            }
            t.set_string_property(img, ImageSource, source)?;
            Ok(img)
        })
        .unwrap();
    s.turn(|t| t.set_intrinsic_size(img, Some((12., 16.))))
        .unwrap();
    (s, img)
}

#[test]
fn a_symbol_keeps_its_size_where_its_container_stretches() {
    use exact_core::scene_delta::StringProperty::ImageSource;
    let size = |s: &exact_core::CoreSession, id| {
        let r = s.layout_output(id).unwrap().rect;
        (r.width / 64, r.height / 64)
    };
    for column in [true, false] {
        let (mut s, img) = stretched_image(column, "symbol:back", &[]);
        assert_eq!(size(&s, img), (12, 16), "column {column}");
        let picture = if column { (400, 533) } else { (45, 60) };
        s.turn(|t| t.set_string_property(img, ImageSource, "/a.png"))
            .unwrap();
        assert_eq!(size(&s, img), picture, "column {column}");
        s.turn(|t| t.set_string_property(img, ImageSource, "symbol:back"))
            .unwrap();
        assert_eq!(size(&s, img), (12, 16), "column {column}");
    }
    let grow = StyleValue::Factor(1f32.to_bits());
    let (s, img) = stretched_image(false, "symbol:back", &[(StylePropId::FLEX_GROW, grow)]);
    assert_eq!(size(&s, img), (400, 60));
    let width = StyleValue::Length(24 * 64);
    let (s, img) = stretched_image(false, "symbol:back", &[(StylePropId::WIDTH, width)]);
    assert_eq!(size(&s, img), (24, 32));
    let edge = StyleValue::Length(8 * 64);
    let (s, img) = stretched_image(false, "symbol:back", &[(StylePropId::PADDING, edge)]);
    assert_eq!(size(&s, img), (28, 32));
}

#[cfg(exact_host_appkit)]
#[test]
fn appkit_uses_the_last_reported_face_until_the_next_measurement() {
    use exact_core::scene_delta::StringProperty::ImageSource;

    let (mut s, button, img) = symbol_button(false, true, 12., 20.);
    let check = |s: &exact_core::CoreSession, width, height| {
        let r = s.layout_output(button).unwrap().rect;
        assert_eq!((r.width, r.height), (width * 64, height * 64));
    };
    s.turn(|t| t.set_intrinsic_size(img, Some((132., 38.))))
        .unwrap();
    for name in [
        "symbol:star",
        "symbol:sf/heart",
        "symbol:sf/exact.unavailable",
    ] {
        s.turn(|t| t.set_string_property(img, ImageSource, name))
            .unwrap();
        check(&s, 132, 38);
    }
    s.turn(|t| t.set_intrinsic_size(img, Some((0., 0.))))
        .unwrap();
    check(&s, 88, 34);
    s.turn(|t| t.set_string_property(img, ImageSource, "symbol:sf/star"))
        .unwrap();
    check(&s, 88, 34);
    s.turn(|t| t.set_intrinsic_size(img, Some((132., 38.))))
        .unwrap();
    check(&s, 132, 38);
}

#[test]
fn reported_button_face_skips_the_fallback_floor() {
    let (mut icon_s, icon_btn, icon_img) = symbol_button(false, false, 0., 12.);
    icon_s
        .turn(|t| t.set_intrinsic_size(icon_img, Some((24., 24.))))
        .unwrap();
    let icon_rect = icon_s.layout_output(icon_btn).unwrap().rect;
    assert_eq!(
        (icon_rect.width, icon_rect.height),
        (24 * 64, 24 * 64),
        "icon-only button with reported platform face must not inflate to default fallback floor"
    );

    let (mut titled_s, titled_btn, titled_img) = symbol_button(false, true, 4., 12.);
    titled_s
        .turn(|t| t.set_intrinsic_size(titled_img, Some((185., 28.))))
        .unwrap();
    let titled_rect = titled_s.layout_output(titled_btn).unwrap().rect;
    assert_eq!(
        (titled_rect.width, titled_rect.height),
        (185 * 64, 28 * 64),
        "titled symbol button must take reported platform face width and compact height"
    );

    // Clearing a removed or failed symbol's face reverts layout to the title-only estimate.
    use exact_core::scene_delta::StringProperty::ImageSource;
    titled_s
        .turn(|t| {
            t.set_string_property(titled_img, ImageSource, "")?;
            t.set_intrinsic_size(titled_img, None)
        })
        .unwrap();
    let cleared_rect = titled_s.layout_output(titled_btn).unwrap().rect;
    let (mut control_s, control_btn, control_img) = symbol_button(false, true, 4., 12.);
    control_s
        .turn(|t| t.set_string_property(control_img, ImageSource, ""))
        .unwrap();
    let control_rect = control_s.layout_output(control_btn).unwrap().rect;
    assert_eq!(
        (cleared_rect.width, cleared_rect.height),
        (control_rect.width, control_rect.height),
        "clearing the symbol face must revert to the exact title-only estimate"
    );
}
