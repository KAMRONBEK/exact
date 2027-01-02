use super::*;
use contract_syntax::Span;

fn row(name: &str, value: Expr) -> Attr {
    Attr {
        name: name.into(),
        value,
        span: Span::default(),
        written: true,
    }
}
fn lit(s: &str) -> Expr {
    Expr::Str(s.into(), Span::default())
}
fn computed() -> Expr {
    Expr::Ident("o".into(), Span::default())
}
fn choice(yes: &str, no: &str) -> Expr {
    Expr::choice(computed(), lit(yes), lit(no), Span::default())
}
fn cases(rows: &[Attr], y: &str) -> Vec<(Option<String>, Option<String>)> {
    Overflow::of(rows, y)
        .0
        .iter()
        .map(|(x, y)| (x.map(String::from), y.map(String::from)))
        .collect()
}
fn known(x: &str, y: &str) -> (Option<String>, Option<String>) {
    (Some(x.into()), Some(y.into()))
}

/// CSS Overflow 3 §3.1: a `visible` axis beside a scrolling or hidden one
/// computes to `auto`; the last row of an axis wins, a later literal over
/// an earlier computed one; `""` and `"unset"` declare nothing.
#[test]
fn clip_axes_do_not_create_a_scroll_ancestor() {
    for value in ["clip", "clip visible", "visible clip"] {
        let rows = [row("overflow", lit(value))];
        let overflow = Overflow::of(&rows, "visible");
        assert!(!overflow.may_scroll() && !overflow.may_scroll_y());
        assert_eq!(overflow.scrolls_y(), Some(false));
    }
    assert_eq!(
        cases(&[row("overflow", lit("clip auto"))], "visible"),
        [known("hidden", "auto")]
    );
}

#[test]
fn each_axis_computes_as_css_does() {
    assert_eq!(
        cases(&[row("overflow", lit("hidden visible"))], "visible"),
        [known("hidden", "auto")]
    );
    assert_eq!(
        cases(&[row("overflow-x", lit("hidden"))], "visible"),
        [known("hidden", "auto")]
    );
    assert_eq!(
        cases(&[row("overflow-y", lit("hidden"))], "scroll"),
        [known("auto", "hidden")]
    );
    assert_eq!(cases(&[], "scroll"), [known("auto", "scroll")]);
    let late = [row("overflow-x", computed()), row("overflow", lit("auto"))];
    assert_eq!(cases(&late, "visible"), [known("auto", "auto")]);
    assert!(Overflow::of(&late, "visible").may_scroll());
    for reset in ["", "unset"] {
        let rows = [row("overflow", lit(reset))];
        assert_eq!(
            cases(&rows, "visible"),
            [known("visible", "visible")],
            "{reset:?}"
        );
        assert!(!Overflow::of(&rows, "visible").may_scroll());
    }
}

/// A choice's arms keep their two axes together: `hidden` or `visible`
/// never mixes into `hidden visible`.
#[test]
fn a_choice_is_one_case_an_arm() {
    let still = [row("overflow", choice("hidden", "visible"))];
    assert_eq!(
        cases(&still, "visible"),
        [known("hidden", "hidden"), known("visible", "visible")]
    );
    assert!(!Overflow::of(&still, "visible").may_scroll());
    assert_eq!(Overflow::of(&still, "visible").scrolls_y(), Some(false));
    let mixed = [row("overflow", choice("hidden visible", "hidden"))];
    assert!(Overflow::of(&mixed, "visible").may_scroll());
    assert_eq!(Overflow::of(&mixed, "visible").scrolls_y(), None);
}

#[test]
fn only_plain_boxes_that_always_scroll_request_a_scroll_view() {
    let requests =
        |name, attrs: &[Attr]| requests_scroll((name, &crate::tags::tag(name).unwrap()), attrs);
    let always = row("overflow-x", choice("auto", "scroll"));
    let sometimes = row("overflow-x", choice("auto", "hidden"));
    assert!(!requests("row", &[sometimes]));
    assert!(requests("row", &[always.clone()]));
    assert!(requests("main", &[always]));
    assert!(!requests("dialog", &[row("overflow", lit("auto"))]));
}

/// A computed axis: beside a known non-`visible` one it may scroll; a
/// computed x alone is no scroll ancestor, a computed y may be one.
#[test]
fn a_computed_axis_is_doubt() {
    let x = [row("overflow-x", computed())];
    assert!(!Overflow::of(&x, "visible").may_scroll_y());
    assert!(!Overflow::of(&x, "visible").may_scroll());
    assert_eq!(Overflow::of(&x, "visible").scrolls_y(), None);
    let y = [row("overflow-y", computed())];
    assert!(Overflow::of(&y, "visible").may_scroll_y());
    let beside = [
        row("overflow-x", lit("hidden")),
        row("overflow-y", computed()),
    ];
    assert!(Overflow::of(&beside, "visible").may_scroll());
}
