//! A shrinking line and the shaped paragraphs around it.
use super::with_text_fit;
use alloc::rc::Rc;
use core::cell::{Cell, RefCell};
use exact_core::{
    layout_seam::{Constraints, LayoutKind, SessionInputs, TextRequest},
    style_ir::{StyleOperand, StylePropId as P, StyleValue},
};
use exact_layout::DeterministicShaper;

#[test]
fn a_shrinking_line_leaves_the_shaped_paragraphs_while_it_shrinks() {
    let measured = Rc::new(Cell::new(0));
    let count = measured.clone();
    let mut session = SessionInputs {
        measure: Some(Rc::new(move |r: &TextRequest<'_>| {
            assert_eq!(r.text, "Wednesday!", "a shaped paragraph is not measured");
            count.set(count.get() + 1);
            [r.size * 5., r.size, r.size]
        })),
        ..1.into()
    }
    .session();
    let shaper = Rc::new(RefCell::new(DeterministicShaper::default()));
    let driver = crate::attach_shaper(crate::driver_all_tier2(), shaper).unwrap();
    session.set_layout_driver(Some(with_text_fit(driver).unwrap()));
    let limit = Some(StyleOperand::Value(StyleValue::Factor(50_f32.to_bits())));
    let (label, paragraph) = session
        .turn(|turn| {
            let root = turn.layout_node(
                "",
                None,
                LayoutKind::Container,
                Constraints::new(75 * 64, 600 * 64),
                Default::default(),
            )?;
            let [label, paragraph] = ["Wednesday!", "Beside it"].map(|text| {
                turn.layout_node(
                    text,
                    Some(root),
                    LayoutKind::Text,
                    Constraints::default(),
                    Default::default(),
                )
            });
            let (label, paragraph) = (label?, paragraph?);
            let own = StyleOperand::Value(StyleValue::Length(20 * 64));
            turn.set_style_value(label, P::FONT_SIZE, Some(own))?;
            turn.set_style_value(label, P::TEXT_FIT, limit)?;
            Ok((label, paragraph))
        })
        .unwrap();
    for shrinks in [true, false, true] {
        session
            .turn(|turn| turn.set_style_value(label, P::TEXT_FIT, limit.filter(|_| shrinks)))
            .unwrap();
        assert_eq!(session.glyph_lines(label).is_none(), shrinks);
        assert!(session.glyph_lines(paragraph).is_some());
        let output = session.layout_output(label).unwrap();
        // The line is five times its size wide, in a box of 75.
        let size = if shrinks { 15 } else { 20 };
        assert_eq!(output.font_size, size * 64);
        if shrinks {
            assert_eq!(output.rect.height, size * 64);
        }
    }
    assert!(measured.get() < 24, "{} measurements", measured.get());
}

#[test]
fn a_line_follows_its_words_in_a_box_that_stays() {
    let mut session = SessionInputs {
        // Neither the height nor the baseline follows the size.
        measure: Some(Rc::new(|r: &TextRequest<'_>| {
            [r.size * r.text.len() as f32 / 2., 20., 14.]
        })),
        ..1.into()
    }
    .session();
    session.set_layout_driver(Some(
        with_text_fit(crate::driver_block_without_inline()).unwrap(),
    ));
    let label = session
        .turn(|turn| {
            let label = turn.layout_node(
                "Wednesday!",
                None,
                LayoutKind::Text,
                Constraints::new(75 * 64, 20 * 64),
                Default::default(),
            )?;
            for (property, value) in [
                (P::FONT_SIZE, StyleValue::Length(20 * 64)),
                (P::TEXT_FIT, StyleValue::Factor(50_f32.to_bits())),
            ] {
                turn.set_style_value(label, property, Some(StyleOperand::Value(value)))?;
            }
            Ok(label)
        })
        .unwrap();
    let before = session.layout_output(label).unwrap();
    assert_eq!(before.font_size, 15 * 64);
    session.turn(|turn| turn.set_text(label, "Friday")).unwrap();
    let after = session.layout_output(label).unwrap();
    assert_eq!((after.rect, after.font_size), (before.rect, 20 * 64));
}

#[test]
fn a_host_that_rounds_widths_up_still_gets_the_largest_size() {
    let measured = Rc::new(Cell::new(0));
    let count = measured.clone();
    let measure = move |r: &TextRequest<'_>| {
        count.set(count.get() + 1);
        [r.size.ceil(), r.size, r.size]
    };
    let mut session = SessionInputs {
        measure: Some(Rc::new(measure)),
        ..1.into()
    }
    .session();
    let driver = with_text_fit(crate::driver_block_without_inline()).unwrap();
    session.set_layout_driver(Some(driver));
    let label = session
        .turn(|turn| {
            let label = turn.layout_node(
                "W",
                None,
                LayoutKind::Text,
                Constraints::new(19 * 64, 20 * 64),
                Default::default(),
            )?;
            for (property, value) in [
                (P::FONT_SIZE, StyleValue::Length(20 * 64 + 32)),
                (P::TEXT_FIT, StyleValue::Factor(90_f32.to_bits())),
            ] {
                turn.set_style_value(label, property, Some(StyleOperand::Value(value)))?;
            }
            Ok(label)
        })
        .unwrap();
    assert_eq!(session.layout_output(label).unwrap().font_size, 19 * 64);
    assert!(measured.get() < 20, "{} measurements", measured.get());
}
