use super::*;

fn attr(name: &str, value: Expr) -> Attr {
    Attr {
        name: name.into(),
        value,
        span: Span::default(),
        written: true,
    }
}

fn lit(value: &str) -> Expr {
    Expr::Str(value.into(), Span::default())
}

#[test]
fn a_class_choice_agrees_on_a_list_style_with_its_words() {
    let arm = |style: &str| [attr("listStyle", lit(style))];
    let agree = |a: &str, b: &str| crate::grouped::grouped_choice(&[], &arm(a), &arm(b)).unwrap();
    assert!(agree("grouped compact", "grouped compact"));
    assert!(!agree("grouped compact", "grouped"));
    assert!(!agree("plain", "plain readable"));
}

#[test]
fn default_axes_follows_computed_vertical_overflow() {
    let cond = Expr::Ident("wide".into(), Span::default());
    let both_clipped = Expr::choice(cond.clone(), lit("hidden"), lit("clip"), Span::default());
    let mixed = Expr::choice(cond, lit("hidden"), lit("auto"), Span::default());
    assert!(default_axes(&[], &[]));
    assert!(default_axes(&[attr("overflow-x", lit("hidden"))], &[]));
    assert!(default_axes(&[attr("overflow-y", lit("auto"))], &[]));
    assert!(default_axes(&[attr("overflow-x", both_clipped)], &[]));
    assert!(default_axes(
        &[
            attr("overflow-x", lit("scroll")),
            attr("overflow", lit("hidden auto")),
        ],
        &[]
    ));
    assert!(default_axes(
        &[attr("overflow-x", lit("hidden"))],
        &[attr("overflow", lit("auto"))],
    ));
    assert!(!default_axes(&[attr("overflow-y", lit("hidden"))], &[]));
    assert!(!default_axes(&[attr("overflow", lit("hidden"))], &[]));
    assert!(!default_axes(&[attr("overflow-x", mixed)], &[]));
    assert!(!default_axes(
        &[attr("overflow-x", lit("auto"))],
        &[attr("overflow", lit("hidden auto"))],
    ));
}

/// A box shorthand takes one value per style row, and its longhands name those rows in order.
#[test]
fn box_shorthands_have_a_value_and_a_longhand_for_each_row() {
    use crate::shorthands::{longhands, sides};
    use crate::style_names::{lookup, STYLE_NAMES};
    for (name, _, target) in STYLE_NAMES {
        let AttrTarget::Styles(rows) = target else {
            continue;
        };
        if !crate::values::four_sided(rows) {
            continue;
        }
        let named: Vec<_> = longhands(name).iter().map(|n| lookup(n)).collect();
        let each: Vec<_> = rows.chunks(1).map(AttrTarget::Styles).map(Some).collect();
        assert_eq!(named, each, "{name}");
        // A block pair takes one value; its sides are written apart.
        let most = if name.ends_with("-block") {
            1
        } else {
            rows.len()
        };
        assert!(sides(name, &lit(&"1px ".repeat(most))).is_ok(), "{name}");
        assert!(
            sides(name, &lit(&"1px ".repeat(most + 1))).is_err(),
            "{name}"
        );
    }
}

#[test]
fn a_shorthand_splits_only_beside_a_longhand_of_its_state() {
    let padding = attr("padding", lit("7px"));
    for (name, rows) in [
        ("padding-top", 4),
        (":hover padding-top", 1),
        ("margin-top", 1),
    ] {
        let other = attr(name, lit("4px"));
        let all = [&padding, &other].map(|a| {
            let state = state_of(&a.name).map(|(state, _)| state);
            (a.name.as_str(), state, crate::anatomy::rows_of(a))
        });
        let split = by_row(std::slice::from_ref(&padding), &all, &[], false);
        assert_eq!(split.len(), rows, "{name}");
    }
}
