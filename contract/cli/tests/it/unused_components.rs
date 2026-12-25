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
fn a_custom_property_read_in_a_component_nothing_uses_builds() {
    // Its value comes from the element around the component's use.
    let src = r#"component App
  view
    column
      Cropper(dragging=false)
        text "Hi"

component Cropper
  props
    dragging: bool
  slot
  view
    column --cropper-line=(dragging ? "1px" : "0px")
      children

component Grid
  view
    for line in [33.333, 66.667] key=line
      box left=`${line}%` width="var(--cropper-line)" height="var(--cropper-line, 2px)"
"#;
    contract::compile(src).expect("builds");
    contract::compile(&src.replace("text \"Hi\"", "Grid()")).expect("builds");
    let outside = src.replace("text \"Hi\"\n", "text \"Hi\"\n      Grid()\n");
    let e = contract::compile(&outside).expect_err("nothing declares it there");
    assert_eq!(e.id, "forma-unknown-token", "{}", e.message);
    // Beside another error, the read adds none of its own.
    let file = contract_syntax::parse(src).unwrap();
    assert!(contract_lower::lint(&file).is_empty());
}
