use super::*;

#[test]
fn open_intrinsic_bounds_trim_only_css_whitespace() {
    let plan = contract::compile(
        "component App:\n  state v = \"max-content\"\n  view:\n    box min-width=v max-width=v\n",
    )
    .unwrap();
    for key in [
        exact_schema::StyleId::MinWidth,
        exact_schema::StyleId::MaxWidth,
    ] {
        let row = plan.bindings.iter().find(|b| b.is_style(key)).unwrap();
        let parse = |s: &str| crate::parse_scalar_open(&plan, &row, &Value::from(s));
        assert!(parse("\t MAX-content\r").is_some());
        assert!(parse("\u{a0}max-content").is_none());
        assert!(parse("none\u{a0}").is_none());
    }
}

#[test]
fn open_paint_and_text_bindings_parse_runtime_values() {
    use crate::computed::{parse_scalar_open, Declaration};
    use crate::paint::{ShadowColour, VectorColor};
    let source = r##"component App
  state v = "#ff0000"
  view
    view box-shadow=(v) -exact-glass-tint=(v) -exact-tint-color=(v) accent-color=(v) color-scheme=(v)
      input aria-label="Name" caret-color=(v) font-family=(v) color=(v)
        ::placeholder
          color=(v)
      svg viewBox="0 0 1 1"
        path d="M0 0" fill=(v) stroke=(v)
"##;
    let plan = Plan::decode(&contract::compile(source).unwrap().encode()).unwrap();
    let parse = |name: &str, raw: &str| {
        let row = plan
            .bindings
            .iter()
            .find(|b| crate::binding_name(b) == format!("style.{name}"))
            .unwrap_or_else(|| panic!("{name} is not bound"));
        parse_scalar_open(&plan, &row, &Value::from(raw))
    };
    let red = 0xff00_00ff;
    assert!(matches!(
        parse("placeholder_color", "#ff0000"),
        Some(Declaration::PlaceholderColour([c, d])) if c == red && d == red
    ));
    let Some(Declaration::Shadows(list)) = parse(
        "box_shadow",
        "inset 1px 2px 3px 4px light-dark(#ff0000, #0000ff), 0 1px #000000",
    ) else {
        panic!("open shadows");
    };
    let layers = list.layers();
    assert!(layers[0].inset && matches!(layers[0].colour, ShadowColour::Pair(_)));
    assert_eq!(layers[0].geometry, [1f32, 2., 3., 4.].map(f32::to_bits));
    assert!(!layers[1].inset && matches!(layers[1].colour, ShadowColour::Fixed(0xff)));
    for raw in ["", "none", "unset", "inherit"] {
        assert!(matches!(
            parse("box_shadow", raw),
            Some(Declaration::EmptyShadow)
        ));
    }
    let nine = ["0 0 #ff0000"; 9].join(",");
    for raw in [
        "1px",
        "0 2px",
        "0 inset 2px #ff0000",
        "0 #ff0000 2px",
        "1px 2px -3px #ff0000",
        "1px 2px #ff0000 #0000ff",
        &nine,
    ] {
        assert!(parse("box_shadow", raw).is_none(), "{raw:?}");
    }
    for name in [
        "caret_color",
        "glass_tint",
        "tint_color",
        "fill",
        "stroke",
        "placeholder_color",
        "text_color",
    ] {
        let set = parse(name, "#ff0000");
        assert!(
            matches!(
                set,
                Some(
                    Declaration::Paint(_) | Declaration::Set(_) | Declaration::PlaceholderColour(_)
                )
            ),
            "{name}"
        );
        for raw in ["", "unset", "inherit"] {
            assert!(
                matches!(parse(name, raw), Some(Declaration::Clear)),
                "{name} {raw:?}"
            );
        }
        assert!(parse(name, "nope").is_none(), "{name}");
    }
    let vector = |name, raw| match parse(name, raw) {
        Some(Declaration::Paint(op)) => op,
        _ => panic!("{name} {raw}"),
    };
    assert!(vector("fill", "none") == crate::paint::PaintOp::fill(VectorColor::None));
    assert!(
        vector("stroke", "currentcolor") == crate::paint::PaintOp::stroke(VectorColor::Current)
    );
    assert!(matches!(
        parse("caret_color", "auto"),
        Some(Declaration::Paint(_))
    ));
    assert!(matches!(
        parse("color_scheme", "dark"),
        Some(Declaration::Paint(_))
    ));
    assert!(parse("color_scheme", "sepia").is_none());
    for raw in ["", "inherit", "unset"] {
        assert_eq!(
            parse("font_family", raw),
            Some(Declaration::Set(StyleValue::Auto)),
            "{raw:?}"
        );
    }
    for raw in ["initial", "revert", "revert-layer"] {
        assert_eq!(
            parse("font_family", raw),
            Some(Declaration::Clear),
            "{raw:?}"
        );
    }
}

#[test]
fn open_line_height_never_publishes_unitless_text() {
    let source = r#"component App
  state unit = "40px"
  action change(next: string)
    unit = next
  view
    text "A" line-height=(unit)
"#;
    let plan = contract::compile(source).unwrap();
    let links = Links {
        styles: Some(&StyleUnit {
            parse: parse_scalar_open_with::<false>,
            bind: Some(bind_scalar_style),
            line_height: Some(LineHeights::PLAIN),
            named: Some(exact_core::style_ir::named::BODY_READERS),
            ..SCALAR_STYLES
        }),
        ..DYNAMIC
    };
    let space = exact_core::layout_seam::Constraints::new(320 * 64, 640 * 64);
    let invalid = contract::compile(&source.replace("40px", "40.px")).unwrap();
    let session = boot_selected(&invalid, 1, space, "/", 0., links).unwrap();
    assert_eq!(
        session.journal(),
        ["view 1: invalid line-height value; unset"]
    );
    let mut session = boot_selected(&plan, 1, space, "/", 0., links).unwrap();
    let epoch = session.reader().epoch();
    for word in ["1.5", "40.px", "-0.001px", "33554432px", "3e37rem", "-1em"] {
        let error = session
            .action(exact_plan::ActionsId(0), &[Value::str(word)])
            .unwrap_err();
        let ActionError::MalformedStyle { binding } = error else {
            panic!("{word}: {error:?}")
        };
        assert!(crate::style_refusal(&plan, binding).contains("line-height"));
        assert_eq!(session.reader().epoch(), epoch);
    }
    for word in ["1.1px", "1.5em", "1.25rem", "normal", "inherit", "40px"] {
        session
            .action(exact_plan::ActionsId(0), &[Value::str(word)])
            .unwrap();
    }
}

#[cfg(any(not(exact_core_product), exact_vectors))]
#[test]
fn a_computed_dash_list_reads_as_the_compiler_reads_a_literal_one() {
    use crate::computed::{parse_scalar_open, Declaration};
    use exact_kernel_style::svg::DashArray;
    let source = "component App:\n  state list = \"4\"\n  view:\n    svg width=9 height=9:\n      line x2=9 stroke=\"red\" stroke-dasharray=list\n";
    let plan = Plan::decode(&contract::compile(source).unwrap().encode()).unwrap();
    let binding = plan
        .bindings
        .iter()
        .find(|b| b.is_style(exact_schema::StyleId::StrokeDasharray))
        .unwrap();
    let most = ["1"; DashArray::MAX].join(" ");
    let too_many = format!("{most} 1");
    let lists = [
        "25 100", "4,2 1", "4 , 2", "5PX 2px", " .5\t3 ", "1e2 +1", "7", "none", "0 0", "0",
        "-1 2", "4 2,", ",", "", "NaN 1", "1e39 1", "4. 2", "4 2em", &most, &too_many,
    ];
    let mut solid = 0;
    for list in lists {
        let expected = DashArray::parse(list)
            .map(|d| d.pattern(1.0))
            .filter(|d| !d.is_empty());
        let read = match parse_scalar_open(&plan, &binding, &Value::str(list)).unwrap() {
            Declaration::Dashes(text) => Some(
                text.split(' ')
                    .map(|n| n.parse::<f32>().unwrap())
                    .collect::<Vec<_>>(),
            ),
            Declaration::Clear => None,
            other => panic!("{list}: {other:?}"),
        };
        solid += usize::from(read.is_none());
        assert_eq!(read, expected, "{list:?}");
    }
    assert_eq!(solid, 12);
}

#[test]
fn binding_values_follow_the_row_that_supplies_the_field() {
    let source = r#"type Cell = { id: number, val: string }
component App:
  state other = "none"
  view:
    column:
      for cell in [Cell(id=1, val="flex"), Cell(id=2, val="none")] key=cell.id:
        view display=cell.val
"#;
    let values = |source: &str| {
        let p = contract::compile(source).unwrap();
        let b = p
            .bindings
            .iter()
            .find(|b| b.written && b.is_style(exact_schema::StyleId::Display))
            .unwrap();
        let mut words = Vec::new();
        binding_closed_values(&p, &b, |v| {
            words.push(v);
            Some(())
        })?;
        Some(words)
    };
    let p = contract::compile(source).unwrap();
    boot(&p, 1, Constraints::new(20480, 40960)).unwrap();
    assert_eq!(
        values(source).unwrap(),
        [Value::str("flex"), Value::str("none")]
    );
    assert_eq!(values(&source.replace("val=\"none\"", "val=other")), None);
}

#[test]
fn optional_style_values_include_absence_and_every_enum_member() {
    let source = r#"enum Mode = "visible" | "hidden"
component App:
  state mode: Mode? = some("visible")
  action clear:
    mode = none
  view:
    column:
      button "Clear" press=clear
      view visibility=mode
"#;
    let p = contract::compile(source).unwrap();
    let b = p
        .bindings
        .iter()
        .find(|b| b.is_style(exact_schema::StyleId::Visibility))
        .unwrap();
    let mut values = Vec::new();
    binding_closed_values(&p, &b, |v| {
        values.push(v);
        Some(())
    })
    .unwrap();
    assert!(values.contains(&Value::Option(None)));
    assert!(values.contains(&Value::str("visible")));
    assert!(values.contains(&Value::str("hidden")));
    assert!(!closed_string_words(&p, &b, |_| {}));
}

#[test]
fn decoded_roles_include_each_member_and_reject_open_strings() {
    let source = r#"enum Kind = "button" | "link"
type Cell = { kind: Kind }
source load() -> Cell:
  url "https://example.org/row"
component App:
  resource reply = load() as shape Cell
  view:
    view aria-label="Item" role=reply.kind
"#;
    let roles = |source: &str| {
        let p = contract::compile(source).unwrap();
        let b = p
            .bindings
            .iter()
            .find(|b| b.is_prop(exact_schema::PropId::AccessibilityRole))
            .unwrap();
        let mut values = Vec::new();
        closed_string_words(&p, &b, |v| values.push(v.to_owned())).then_some(values)
    };
    assert_eq!(roles(source).unwrap(), ["button", "link"]);
    assert_eq!(roles(&source.replace("kind: Kind", "kind: string")), None);
}

#[test]
fn optional_rotation_checks_the_initial_value_and_each_write() {
    let source = r#"component App:
  state angle: number? = some(10)
  action clear:
    angle = none
  view:
    column:
      button "Clear" press=clear
      view rotate=angle
"#;
    let check = |source: &str| {
        let p = contract::compile(source).unwrap();
        let b = p
            .bindings
            .iter()
            .find(|b| b.is_style(exact_schema::StyleId::Rotate))
            .unwrap();
        let mut values = Vec::new();
        binding_closed_values(&p, &b, |v| {
            values.push(v);
            Some(())
        })?;
        Some(values)
    };
    let values = check(source).unwrap();
    assert!(check(&source.replace("some(10)", "some(-10)"))
        .unwrap()
        .contains(&Value::Number(-10.)));
    assert!(values.contains(&Value::Number(10.)));
    assert!(values.contains(&Value::Option(None)));
    let dynamic = source
        .replace("action clear:", "state n = 1\n  action clear:")
        .replace("angle = none", "angle = some(n)");
    assert!(check(&dynamic).is_none());
}

#[test]
fn component_record_fields_and_enum_rows_supply_display_choices() {
    for (source, expected) in [
        (
            r#"type Tile = { id: number, mode: string }
component App:
  view:
    Card(tile=Tile(id=1, mode="none"))
component Card(tile: Tile):
  view:
    view display=tile.mode
"#,
            &["none"][..],
        ),
        (
            r#"enum Mode = "none" | "flex"
type Tile = { id: number, mode: Mode }
component App:
  state tiles: Tile[] = [Tile(id=1, mode="none")]
  view:
    column:
      for tile in tiles key=tile.id:
        view display=tile.mode
"#,
            &["none", "flex"][..],
        ),
    ] {
        let p = contract::compile(source).unwrap();
        let b = p
            .bindings
            .iter()
            .find(|b| b.written && b.is_style(exact_schema::StyleId::Display))
            .unwrap();
        let mut seen = Vec::new();
        assert!(closed_string_words(&p, &b, |word| seen.push(word.to_owned())));
        assert_eq!(seen, expected);
    }
}

#[test]
fn composed_animation_keeps_the_duration_alternatives() {
    for duration in [r#"(on ? "100ms" : "200ms")"#, "duration"] {
        let source = format!(
            r#"enum Duration = "100ms" | "200ms"
component App:
  state on = true
  state duration: Duration = "100ms"
  view:
    view animation-duration={duration}
"#
        );
        let p = contract::compile(&source).unwrap();
        let b = p
            .bindings
            .iter()
            .find(|b| b.is_style(exact_schema::StyleId::Animation))
            .unwrap();
        let mut words = Vec::new();
        assert!(closed_string_words(&p, &b, |s| words.push(s.to_owned())));
        assert_eq!(words.len(), 2);
        for ms in ["100ms", "200ms"] {
            assert!(
                words
                    .iter()
                    .any(|s| s.split_whitespace().nth(1) == Some(ms)),
                "{words:?}"
            );
        }
    }
}

#[test]
fn a_projected_paint_keeps_its_runtime_reader_when_the_table_cannot_draw_it() {
    let source = r#"type Cell = { id: number, name: string }
component App:
  view:
    column:
      for cell in [Cell(id=1, name="auto"), Cell(id=2, name="scroll()")] key=cell.id:
        view animation-timeline=cell.name
"#;
    let p = contract::compile(source).unwrap();
    let b = p
        .bindings
        .iter()
        .find(|b| b.is_style(exact_schema::StyleId::AnimationTimeline))
        .unwrap();
    assert!(closed_string_words(&p, &b, |_| {}));
    let unit = DYNAMIC.styles.unwrap();
    assert!(unit
        .prepare(&p, &b, true, None, DYNAMIC.style_column)
        .is_some());
}

#[test]
fn enum_members_do_not_make_late_component_state_available_at_boot() {
    let p = contract::compile(
        r#"enum Angle = "10deg" | "20deg"
enum Duration = "100ms" | "200ms"
component App:
  view:
    Card()
component Card():
  state angle: Angle? = some("10deg")
  state duration: Duration = "100ms"
  view:
    view rotate=angle animation-duration=duration
"#,
    )
    .unwrap();
    assert!(p.slots.iter().all(|slot| slot.late));
    for style in [
        exact_schema::StyleId::Animation,
        exact_schema::StyleId::Rotate,
    ] {
        let b = p.bindings.iter().find(|b| b.is_style(style)).unwrap();
        assert!(
            binding_closed_values(&p, &b, |_| Some(())).is_none(),
            "{style:?}"
        );
    }
}

#[test]
fn duration_guard_requires_selected_calls() {
    let p = contract::compile(
        r#"component App:
  state items: string[] = ["fast"]
  view:
    view animation-duration=(items.includes("fast") ? "100ms" : "200ms")
"#,
    )
    .unwrap();
    let b = p
        .bindings
        .iter()
        .find(|b| b.is_style(exact_schema::StyleId::Animation))
        .unwrap();
    assert!(crate::code::guarded_values::<0>(&p, &b, |_| Some(())).is_none());
    let mut choices = Vec::new();
    crate::code::guarded_values::<GUARD_CALLS>(&p, &b, |v| {
        choices.push(v);
        Some(())
    })
    .unwrap();
    assert_eq!(choices.len(), 2);
    assert_eq!(guard_calls(&p), GUARD_CALLS);
}
