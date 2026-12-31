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
fn a_text_shadow_from_state_uses_the_current_ink_and_no_spread() {
    use exact_core_plan::{paint::ShadowColour, parse_scalar_open, BindingKey, Declaration};
    let plan = contract::compile(
        r#"component App:
  state shade = "1px 2px 6px"
  view:
    text "7" text-shadow=shade
"#,
    )
    .unwrap();
    exact_core_link::emit_uikit(&plan, false, false, true, true).unwrap();
    let binding = plan
        .bindings
        .iter()
        .find(|b| b.is_style(exact_kernel_style::StyleId::TextShadow))
        .unwrap();
    let parse = |s: &str| parse_scalar_open(&plan, &binding, &exact_plan::Value::str(s));
    let Some(Declaration::Shadows(list)) = parse("1px 2px 6px") else {
        panic!("expected a text shadow")
    };
    let layer = list.layers()[0];
    assert_eq!(layer.geometry.map(f32::from_bits), [1., 2., 3., 0.]);
    assert_eq!(layer.colour, ShadowColour::Current);
    let value = exact_plan::Value::str("1px 2px 6px rgba(31,111,235,0.6)");
    let fixed = exact_core_link::parse_style(&plan, &binding, &value);
    assert!(matches!(fixed, Some(Declaration::Shadows(_))));
    assert_eq!(
        exact_core_plan::parse_scalar_open_with::<true>(&plan, &binding, &value),
        fixed
    );
    assert_eq!(parse("none"), Some(Declaration::EmptyShadow));
    for invalid in ["0 0 0 1px red", "inset 0 0 red", "0 0 red, 1px 0 red"] {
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
fn alpha_shadows_follow_the_presenter_and_keep_each_declaration() {
    let compile =
        |body: &str| contract::compile(&format!("component App:\n  view:\n    {body}\n")).unwrap();
    let emit = |p: &exact_plan::Plan| exact_core_link::emit_uikit(p, false, false, true, false);
    for body in [
        r#"text "7" text-shadow="0 1px 3px red""#,
        r#"column filter="drop-shadow(1px 2px blue)":
      text "7""#,
    ] {
        let plan = compile(body);
        emit(&plan).unwrap();
        assert!(!exact_core_link::plan_uses_box_shadow(&plan));
        assert!(exact_core_link::plan_uses_alpha_shadow(&plan));
        assert!(!exact_core_link::plan_uses_foreground_blur(&plan));
        assert_eq!(
            exact_core_link::emit_appkit(&plan, false, false, true, false).is_ok(),
            body.starts_with("text")
        );
        assert_eq!(
            exact_core_link::emit_android(&plan).is_ok(),
            body.starts_with("text")
        );
    }
    for shadow in [
        r#"text-shadow="0 1px red""#,
        r#"filter="drop-shadow(0 1px red)""#,
    ] {
        let caption = format!(
            r#"text:
      text "7" {shadow}"#
        );
        assert!(emit(&compile(&caption)).is_err(), "{caption}");
    }
    let filter = |chain: &str| compile(&format!(r#"text "7" filter="{chain}""#));
    assert!(emit(&filter("drop-shadow(0 2px red) drop-shadow(1px 0 blue)")).is_err());
    assert!(emit(&filter("blur(1px) drop-shadow(0 2px red)")).is_err());
    assert!(emit(&compile(r#"column text-shadow="0 1px red""#)).is_err());
}

#[test]
fn shadow_choices_preserve_the_box_when_the_filter_clears() {
    use exact_core::layout_seam::Constraints;
    use exact_core_plan::StyleColumn;
    let plan = contract::compile(
        r#"component App:
  state active = true
  action flip:
    active = !active
  view:
    text "7" box-shadow="0 3px red" filter=(active ? "drop-shadow(2px 0 green)" : "none")
"#,
    )
    .unwrap();
    exact_core_link::emit_uikit(&plan, false, false, true, true).unwrap();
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
    for active in [true, false, true] {
        let row = session.reader().node_at(0).unwrap();
        let paint = session.style_reader().paint(0, &row, [40., 20.]).unwrap();
        assert_eq!(paint.shadows.len(), 1);
        assert_eq!(paint.drop_shadows.len(), usize::from(active));
        session.action(exact_plan::ActionsId(0), &[]).unwrap();
    }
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

#[test]
fn an_outline_belongs_to_a_standalone_label() {
    let compile =
        |body: &str| contract::compile(&format!("component App:\n  view:\n    {body}\n")).unwrap();
    let emit = |p: &exact_plan::Plan| exact_core_link::emit_uikit(p, false, false, true, false);
    for attr in [
        r##"-webkit-text-stroke="2px #000000""##,
        r#"-webkit-text-stroke="8px light-dark(red, blue)" text-shadow="0 1px 3px black""#,
        r#"-webkit-text-stroke-width="2px" -webkit-text-stroke-color="red""#,
    ] {
        let plan = compile(&format!(r#"text "Outline" {attr}"#));
        emit(&plan).unwrap();
        exact_core_link::emit_appkit(&plan, false, false, true, false).unwrap();
        assert!(exact_core_link::emit_android(&plan).is_err());
        for element in [
            "column",
            "text:\n      text \"run\"",
            "button:\n      text \"title\"",
            r#"text "reader" user-select="text""#,
            r#"text "paragraph" text-wrap="balance""#,
        ] {
            let invalid = compile(&format!("{element} {attr}"));
            assert!(emit(&invalid).is_err(), "{element}");
            assert!(exact_core_link::emit_appkit(&invalid, false, false, true, false).is_err());
        }
    }
}
