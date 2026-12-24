#[test]
fn uikit_reads_shadow_layers_from_state() {
    let p = contract::compile(
        r##"component App
  state shade = "0 2px 4px #112233"
  action change(value: string)
    shade = value
  view
    column box-shadow=shade
      input type="text" aria-label="Shadow" value=shade input=change
"##,
    )
    .unwrap();
    exact_core_link::emit_uikit(&p, false, false, true, true).unwrap();
    use exact_core_plan::{parse_scalar_open, Declaration};
    let b = p
        .bindings
        .iter()
        .find(|b| {
            b.kind == exact_plan::BindingKind::Style
                && b.id == exact_kernel_style::StyleId::BoxShadow as u16
        })
        .unwrap();
    let parse = |s: &str| parse_scalar_open(&p, &b, &exact_plan::Value::str(s));
    let Some(Declaration::Shadows(list)) = parse("0 2px 4px #112233, -1px 0 0 #00000088") else {
        panic!("expected two shadows")
    };
    assert_eq!(list.layers().len(), 2);
    assert_eq!(
        list.layers()[0].geometry.map(f32::from_bits),
        [0., 2., 4., 0.]
    );
    assert_eq!(parse("none"), Some(Declaration::EmptyShadow));
    for invalid in [
        "0 0 -1px red",
        "0 0 1px bad-color",
        "0 0 4 red",
        "0 0 1px red,",
    ] {
        assert_eq!(parse(invalid), None);
    }
}

#[test]
fn absent_class_paint_clears_the_shadow_and_gradient() {
    use exact_core::layout_seam::Constraints;
    use exact_core_plan::StyleColumn;

    let plan = contract::compile(
        r##"style Card
  box-shadow="0 2px 4px #112233"
  background-image="linear-gradient(#000, #fff)"
style Plain
  opacity=1
component App
  state raised = true
  action flip
    raised = !raised
  view
    view width=40 height=20 class=(raised ? Card : Plain)
"##,
    )
    .unwrap();
    let mut links = exact_core_link::dynamic(StyleColumn::Ios);
    links.native = Some(&exact_core_plan::native_tables::NativeTables::UIKIT_TEST);
    let mut session = exact_core_plan::boot_selected(
        &plan,
        1,
        Constraints::new(320 * 64, 640 * 64),
        "/",
        0.,
        links,
    )
    .unwrap();
    for raised in [true, false, true] {
        let row = session.reader().node_at(0).unwrap();
        let paint = session.style_reader().paint(0, &row, [40., 20.]).unwrap();
        assert_eq!(paint.shadows.len(), usize::from(raised));
        assert_eq!(paint.gradient.is_some(), raised);
        session.action(exact_plan::ActionsId(0), &[]).unwrap();
    }
    exact_core_link::emit_uikit(&plan, false, false, true, true).unwrap();
}

#[test]
fn an_open_shadow_reads_srgb_colours_as_a_literal_shadow_does() {
    use exact_core_plan::{parse_scalar_open_with, BindingKey, Declaration};
    use exact_kernel_style::StyleId;
    use exact_plan::Value;

    // A palette and a role name must not refuse the product: neither is a whole shadow.
    let plan = contract::compile(
        r##"theme
  divider = "oklch(0 0 0)"
  ink = "#1f6feb99"
fn glow(i: number) -> string = ["0 0 24px rgba(31,111,235,0.6)", "AccentColor"].at(i) ?? "AccentColor"

component App
  state lit = 0
  action flip
    lit = 1 - lit
  view
    view box-shadow=glow(lit)
"##,
    )
    .unwrap();
    for links in [
        exact_core_link::emit_uikit(&plan, false, false, true, true),
        exact_core_link::emit_appkit(&plan, false, false, true, true),
        exact_core_link::emit_android(&plan),
    ] {
        assert!(links.unwrap().contains("parse_scalar_open_with::<true>"));
    }
    let binding = plan
        .bindings
        .iter()
        .find(|b| b.is_style(StyleId::BoxShadow))
        .unwrap();
    let open = |s: &str| parse_scalar_open_with::<true>(&plan, &binding, &Value::str(s));
    let hex = |s: &str| parse_scalar_open_with::<false>(&plan, &binding, &Value::str(s));
    for shadow in [
        "0 0 24px #1f6feb99",
        "0 0 4px light-dark(#112233, #aabbcc80)",
        "0 0 4px transparent",
        "0 0 4px ink",
    ] {
        let literal = exact_core_link::parse_style(&plan, &binding, &Value::str(shadow));
        assert!(matches!(literal, Some(Declaration::Shadows(_))), "{shadow}");
        assert_eq!(open(shadow), literal, "{shadow}");
        // A product without an open colour still reads hex.
        assert_eq!(hex(shadow), literal, "{shadow}");
    }
    for shadow in [
        "0 0 24px rgba(31,111,235,0.6)",
        "0 0 24px RGB(255 255 255 / 42%)",
        "white 0 1px",
        "0 0 4px #abc",
        "inset 1px 2px 3px 4px hsl(120, 100%, 50%), 0 1px hwb(60 0% 0% / 80%)",
        "0 0 4px light-dark(rgba(1, 2, 3, .5), red)",
    ] {
        let literal = exact_core_link::parse_style(&plan, &binding, &Value::str(shadow));
        assert!(matches!(literal, Some(Declaration::Shadows(_))), "{shadow}");
        assert_eq!(open(shadow), literal, "{shadow}");
    }
    for bad in [
        "0 0 4px divider",
        "0 0 4px AccentColor",
        "0 0 24px nocolour",
        "0 0 24px rgba(0,0,0,NaN)",
        "0 0 24px rgba(1,2,3",
        "0 0 24px rgba(1,2,3))",
        "0 0 24px rgba()",
        "0 0 24px light-dark(red)",
        "0 0 24px rgb(1,2,3) rgb(1,2,3)",
        "0 0 infpx red",
        "0 0 24px 🥝",
        "0 0 24px",
    ] {
        assert_eq!(open(bad), None, "{bad}");
    }
}
