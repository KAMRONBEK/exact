#[test]
fn flex_factors_preserve_the_nonnegative_single_precision_range() {
    use literal::{value, Literal};
    let third = 1. / 3.;
    let remainder = 100. - third * 100. / third;
    for property in [StylePropId::FLEX_GROW, StylePropId::SHRINK] {
        let parse = |n| value(property, Literal::Number(n));
        for n in [0., remainder, f64::from(f32::MAX)] {
            assert_eq!(parse(n), Some(StyleValue::Factor((n as f32).to_bits())));
        }
        for n in [-f64::MIN_POSITIVE, f64::NAN, f64::INFINITY, f64::MAX] {
            assert_eq!(parse(n), None);
        }
    }
}

#[test]
fn letter_spacing_literals_parse_signed_lengths() {
    use literal::{value, Literal};
    use StyleValue as V;
    let factor = |n: f32| Some(V::Factor(n.to_bits()));
    let ls = |l| value(StylePropId::LETTER_SPACING, l);
    assert_eq!(ls(Literal::Str("normal")), factor(0.));
    assert_eq!(ls(Literal::Number(-0.5)), factor(-0.5));
    assert_eq!(ls(Literal::Str("2px")), factor(2.));
    assert_eq!(ls(Literal::Str("0.1em")), Some(V::Em(0.1f32.to_bits())));
    assert_eq!(ls(Literal::Str("0.2rem")), Some(V::Rem(0.2f32.to_bits())));
    assert_eq!(ls(Literal::Str(" -.5PX ")), factor(-0.5));
    assert_eq!(
        ls(Literal::Str("-0.2REM")),
        Some(V::Rem((-0.2f32).to_bits()))
    );
    assert_eq!(ls(Literal::Str("-2em")), Some(V::Em((-2f32).to_bits())));
    assert_eq!(ls(Literal::Str("2.px")), None);
    assert_eq!(ls(Literal::Number(f64::MAX)), None);
    assert_eq!(ls(Literal::Str("wide")), None);
}

#[test]
fn intrinsic_bound_literals_keep_their_kind_and_only_maxima_take_none() {
    use literal::{value, Literal};
    use StylePropId as P;
    for property in [P::MIN_WIDTH, P::MAX_WIDTH, P::MIN_HEIGHT, P::MAX_HEIGHT] {
        let read = |s| value(property, Literal::Str(s));
        let maximum = matches!(property, P::MAX_WIDTH | P::MAX_HEIGHT);
        assert_eq!(read("none"), maximum.then_some(StyleValue::Auto));
        for (index, word) in ["min-content", "MAX-content", "fit-content"]
            .iter()
            .enumerate()
        {
            let keyword = StyleValue::Keyword(index as u16);
            assert_eq!(read(word), Some(keyword));
            assert!(property.accepts(keyword));
        }
        assert!(!property.accepts(StyleValue::Keyword(3)));
    }
    assert_eq!(value(P::LEFT, Literal::Str("max-content")), None);
    assert!(!P::MARGIN_TOP.accepts(StyleValue::Keyword(1)));
}

#[test]
fn a_text_fit_limit_is_the_authored_percentage() {
    use literal::{value, Literal};
    use StylePropId as P;
    let read = |css| value(P::TEXT_FIT, Literal::Str(css));
    for (css, limit) in [
        ("none", 100_f32),
        ("shrink 90%", 90.),
        (" SHRINK  62.5% ", 62.5),
        ("shrink 33.333%", 33.333),
        ("shrink 0.001%", 0.001),
    ] {
        let limit = StyleValue::Factor(limit.to_bits());
        assert_eq!(read(css), Some(limit), "{css}");
        assert!(P::TEXT_FIT.accepts(limit), "{css}");
    }
    for css in [
        "",
        "shrink",
        "shrink 90",
        "shrink 0%",
        "shrink 101%",
        "grow 90%",
        "none 90%",
    ] {
        assert_eq!(read(css), None, "{css}");
    }
}
