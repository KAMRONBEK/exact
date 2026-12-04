use super::*;
use crate::{StyleId, StyleProps, StyleValue, StyleValueError};

#[test]
fn parse_admits_block_keywords_and_rejects_unbuilt_or_unclosed_forms() {
    for (input, expected) in [
        ("anchor(top)", AnchorInset::Top),
        ("anchor(center)", AnchorInset::Center),
        ("anchor(bottom)", AnchorInset::Bottom),
        ("ANCHOR(BOTTOM)", AnchorInset::Bottom),
        ("  anchor(  top  ) ", AnchorInset::Top),
        ("anchor(/* note */ center)", AnchorInset::Center),
        ("anchor(top /* note */)", AnchorInset::Top),
        ("anchor(top) /* trailing */", AnchorInset::Top),
        ("\\61 nchor(bottom)", AnchorInset::Bottom),
    ] {
        assert_eq!(AnchorInset::parse(input), Some(expected), "{input}");
    }
    for rejected in [
        "",
        "top",
        "14px",
        "anchor()",
        "anchor(bottom",
        "anchor(top /* unclosed */",
        "anchor(top /* ) */",
        "anchor(left)",
        "anchor(right)",
        "anchor(start)",
        "anchor(end)",
        "anchor(inside)",
        "anchor(outside)",
        "anchor(50%)",
        "anchor(bottom, 12px)",
        "anchor(--a bottom)",
        "calc(anchor(bottom) + 8px)",
        "anchor(top) 0",
        "anchor(top))",
    ] {
        assert_eq!(AnchorInset::parse(rejected), None, "{rejected}");
    }
}

#[test]
fn names_anchor_uses_css_tokens_not_substrings() {
    for hit in [
        "anchor(top)",
        "ANCHOR(bottom)",
        "\\61 nchor(center)",
        "calc(10px + anchor(bottom))",
        "min(10px, calc(2px + ANCHOR(top)))",
        "anchor(bottom",
        "anchor(left)",
    ] {
        assert!(names_anchor(hit), "expected anchor token in {hit:?}");
    }
    for miss in [
        "14px",
        "calc(1px /* anchor(top) */ + 2px)",
        "calc(1anchor(bottom) + 2px)",
        "\"anchor(bottom)\"",
        "url(anchor(bottom))",
        "anchor-size(height)",
        "my-anchor(top)",
    ] {
        assert!(!names_anchor(miss), "unexpected anchor token in {miss:?}");
    }
}

#[test]
fn plain_inset_uses_existing_length_and_unset_grammar() {
    let t = |s: &'static str| StyleValue::Text(s.into());
    for ok in [
        StyleValue::Number(0.0),
        StyleValue::Number(14.0),
        StyleValue::Number(-8.0),
        t("1in"),
        t("0"),
        t("14px"),
        t("1.5rem"),
        t("10vw"),
        t("auto"),
        t("unset"),
        t("UNSET"),
        t("space.md"),
        t("space.xs"),
        t("radius.sm"),
        t("radius.full"),
    ] {
        assert!(
            plain_inset(StyleId::Left, &ok),
            "expected plain inset: {ok:?}"
        );
    }
    for bad in [
        StyleValue::Percent(10.0),
        t("10%"),
        t("calc(10px + 4px)"),
        t("calc(space.md * 2)"),
        t("env(safe-area-inset-left)"),
        t("anchor(bottom)"),
        t("10px 20px"),
        t("bogus"),
        t("bogus.token"),
    ] {
        assert!(
            !plain_inset(StyleId::Left, &bad),
            "expected non-plain inset: {bad:?}"
        );
    }
    // Bound design length tokens resolve before checking plain-length syntax.
    let table = crate::style::theme::kinded([
        (
            "card.inset",
            "14px",
            false,
            crate::style::theme::Kind::Length,
            false,
        ),
        (
            "card.alias",
            "space.md",
            false,
            crate::style::theme::Kind::Length,
            false,
        ),
        (
            "card.scaled",
            "calc(space.md * 2)",
            false,
            crate::style::theme::Kind::Length,
            false,
        ),
        (
            "card.pct",
            "10%",
            false,
            crate::style::theme::Kind::Length,
            false,
        ),
        (
            "card.calc",
            "calc(10px + 4px)",
            false,
            crate::style::theme::Kind::Length,
            false,
        ),
    ]);
    let _scope = crate::style::theme::bind(&table);
    for ok in [t("card.inset"), t("card.alias"), t("card.scaled")] {
        assert!(plain_inset(StyleId::Left, &ok), "expected token {ok:?}");
    }
    for bad in [t("card.pct"), t("card.calc")] {
        assert!(
            !plain_inset(StyleId::Left, &bad),
            "unexpected token {bad:?}"
        );
    }
}

#[test]
fn bound_anchor_queries_are_refused_on_all_four_inset_rows() {
    let t = |s: &'static str| StyleValue::Text(s.into());
    for row in [StyleId::Top, StyleId::Right, StyleId::Bottom, StyleId::Left] {
        for text in [
            "anchor(bottom)",
            "ANCHOR(top)",
            "\\61 nchor(center)",
            "calc(anchor(bottom) + 8px)",
        ] {
            let mut style = StyleProps::default();
            assert_eq!(
                style.set_dynamic(row, &t(text)),
                Err(StyleValueError::BadAnchorInset { style: row }),
                "{row:?} with {text:?}"
            );
        }
        // A comment mentioning anchor() inside calc() stays valid.
        let mut style = StyleProps::default();
        assert!(
            style
                .set_dynamic(row, &t("calc(1px /* anchor(top) */ + 2px)"))
                .is_ok(),
            "{row:?} comment calc"
        );
    }
    // AnchorTop / AnchorBottom accept literal queries and unset cleanly.
    let mut style = StyleProps::default();
    assert!(style
        .set_dynamic(StyleId::AnchorTop, &t("anchor(bottom)"))
        .is_ok());
    assert!(uses_anchor(&style));
    assert!(t("unset").unsets(StyleId::AnchorTop));
    assert!(t("unset").unsets(StyleId::AnchorBottom));
    assert_eq!(
        style.set_dynamic(StyleId::AnchorTop, &t("anchor(left)")),
        Err(StyleValueError::BadAnchorInset {
            style: StyleId::AnchorTop,
        })
    );
}
