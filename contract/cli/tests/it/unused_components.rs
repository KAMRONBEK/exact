//! A component nothing uses has its literal values checked (LLP 1156.005 D3):
//! lowering walks from the root, and a bad value there was refused only at
//! the component's first use.

#[test]
fn a_bad_literal_in_a_component_nothing_uses_is_refused() {
    let e = contract::compile(
        "component App\n  view\n    text \"Hi\"\n\ncomponent Badge\n  view\n    text \"New\" color=\"notacolor\"\n",
    )
    .expect_err("refused");
    assert_eq!(e.id, "lower-attr-value", "{}", e.message);
    assert_eq!(e.span.line, 7);
}

#[test]
fn what_needs_a_caller_is_left_to_the_caller() {
    // A value read from a prop is the caller's to give; an unused component
    // may also be one nothing has used yet in a chain of unused ones.
    let src = "component App\n  view\n    text \"Hi\"\n\ncomponent Badge\n  props\n    tint: string\n  view\n    Dot(tint=tint)\n\ncomponent Dot\n  props\n    tint: string\n  view\n    view width=8 height=8 background-color=tint\n";
    contract::compile(src).expect("builds");
    let chained = src.replace("background-color=tint", "background-color=\"nope\"");
    let e = contract::compile(&chained).expect_err("refused");
    assert_eq!(e.id, "lower-attr-value", "{}", e.message);
}

#[test]
fn a_used_component_is_refused_once() {
    let src = "component App\n  view\n    Badge()\n\ncomponent Badge\n  view\n    text \"New\" color=\"notacolor\"\n";
    let e = contract::compile(src).expect_err("refused");
    assert_eq!(e.id, "lower-attr-value", "{}", e.message);
}

#[test]
fn unused_component_anchor_insets_reuse_lowering_placement_checks() {
    let unused_abs = "component App\n  view\n    text \"Hi\"\n\ncomponent Card\n  view\n    box popover=\"auto\" position=\"absolute\" top=\"anchor(bottom)\"\n";
    let e = contract::compile(unused_abs).expect_err("refused");
    assert_eq!(e.id, "lower-anchor-inset", "{}", e.message);
    assert_eq!(e.span.line, 7);

    // A class supplying an illegal position on an unused anchor popover is refused too.
    let unused_class = "style Abs\n  position=\"absolute\"\n\ncomponent App\n  view\n    text \"Hi\"\n\ncomponent Card\n  view\n    box popover=\"auto\" class=Abs top=\"anchor(bottom)\"\n";
    let e = contract::compile(unused_class).expect_err("refused");
    assert_eq!(e.id, "lower-anchor-inset", "{}", e.message);

    // A valid unused anchor popover, including one whose accompanying inset comes from a prop, builds cleanly.
    let unused_valid = "component App\n  view\n    text \"Hi\"\n\ncomponent Card\n  props\n    insetX: number\n  view\n    box popover=\"auto\" left=insetX right=14 top=\"anchor(bottom)\" position-try-fallbacks=\"flip-block\"\n";
    contract::compile(unused_valid).expect("valid unused anchor component builds");

    // Independent errors after type checking fails still report placement refusals.
    let with_type_err = "component App\n  state n = 1 + \"bad\"\n  view\n    column\n      box popover=\"auto\" position=\"absolute\" top=\"anchor(bottom)\"\n";
    let errs = contract::compile_path_source_all(
        std::path::Path::new("app.contract"),
        with_type_err,
        false,
    )
    .err()
    .expect("refused");
    let ids: Vec<_> = errs.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["type-operand", "lower-anchor-inset"], "{errs:?}");
}
