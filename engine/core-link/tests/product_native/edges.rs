use exact_core::layout_seam::Constraints;
use exact_core_plan::StyleColumn;

#[test]
fn only_uikit_admits_unconditional_length_aliases_to_one_base_name() {
    use exact_core_plan::AdmissionHost::{AndroidCanvas, AppKit, Gtk, UIKit};
    let links = exact_core_link::dynamic(StyleColumn::Web);
    let sample =
        contract::compile("component App:\n  view:\n    view padding-left=\"4px\"\n").unwrap();
    let slot = sample.strings.iter().position(|s| s == "4px").unwrap();
    let plan = |value: &str, kind, role: &str, axis, slices: &[&str]| {
        let mut p = sample.clone();
        p.strings.set(slot, "card.inset");
        let mut builder = exact_plan::builder::PlanBuilder::from_plan(p);
        if axis {
            builder.axis("mode", &["compact", "wide"]);
        }
        builder.theme_token("card.inset", role, value, kind, slices);
        builder.finish().unwrap()
    };
    let missing = |host, p: &exact_plan::Plan| links.admit_on(host, p, |_, _| {}).unwrap().missing;
    for bad in [
        plan("calc(space.xs * 2)", 1, "", false, &[]),
        plan("space.huge", 1, "", false, &[]),
        plan("space.xs", 2, "", false, &[]),
        plan("space.xs", 1, "AccentColor", false, &[]),
        plan("space.xs", 1, "", false, &["space.xs", "space.md"]),
    ] {
        assert_eq!(missing(UIKit, &bad).get("theme.contextual"), Some(&1));
    }
    let alias = plan("space.xs", 1, "", false, &[]);
    for host in [AppKit, AndroidCanvas, Gtk] {
        assert_eq!(missing(host, &alias).get("theme.contextual"), Some(&1));
    }
    for good in [alias, plan("space.xs", 1, "", true, &[])] {
        let gaps = missing(UIKit, &good);
        assert!(gaps.is_empty(), "{gaps:?}");
    }
}

#[test]
fn fractional_percent_literals_stay_exact_in_closed_choices() {
    use exact_kernel_style::StyleId;
    use exact_plan::{BindingKind, Value};

    for width in [r#""33.333%""#, r#"(on ? "33.333%" : "50%")"#] {
        let source = format!(
            r#"component App:
  state on = false
  action toggle:
    on = !on
  view:
    column:
      view width={width}
      button "Toggle" press=toggle
"#
        );
        let plan = contract::compile(&source).unwrap();
        let binding = plan
            .bindings
            .iter()
            .find(|b| b.kind == BindingKind::Style && b.id == StyleId::Width as u16)
            .unwrap();
        for parse in [
            exact_core_link::parse_style,
            exact_core_plan::parse_scalar_open,
        ] {
            assert_eq!(
                parse(&plan, &binding, &Value::str("33.333%")),
                None,
                "{width}"
            );
        }
        assert!(exact_core_link::emit(&plan).is_err(), "{width}");
        let exact = contract::compile(&source.replace("33.333%", "33.33%")).unwrap();
        exact_core_link::emit(&exact).unwrap();
    }
}

#[test]
fn fractional_percent_dimensions_use_the_same_precision_in_both_parsers() {
    use exact_core_plan::{Declaration, StyleValue};
    use exact_kernel_style::StyleId::*;
    use exact_plan::{BindingKind, Value};

    let plan = contract::compile(
        r#"component App:
  state amount = 100
  action change:
    amount = 73.4 / 74.1 * 100
  view:
    column width=300:
      view width=`${amount}%` height=6
      button "Go" press=change
"#,
    )
    .unwrap();
    let links = exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap();
    assert!(links.contains("parse_scalar_open") && links.contains("bind_scalar_style"));
    let literal =
        contract::compile("component App:\n  view:\n    view width=\"0.291%\"\n").unwrap();
    let authored = literal
        .bindings
        .iter()
        .find(|b| b.kind == BindingKind::Style && b.id == Width as u16)
        .unwrap();
    let mut binding = plan
        .bindings
        .iter()
        .find(|b| {
            b.kind == BindingKind::Style
                && b.id == Width as u16
                && exact_core_plan::literal_value(&plan, b).is_none()
        })
        .unwrap();
    for parse in [
        exact_core_link::parse_style,
        exact_core_plan::parse_scalar_open,
    ] {
        assert_eq!(parse(&literal, &authored, &Value::str("0.291%")), None);
        let mut check = |id: exact_kernel_style::StyleId, text: &str, expected: Option<i32>| {
            binding.id = id as u16;
            assert_eq!(
                parse(&plan, &binding, &Value::str(text)),
                expected.map(|n| Declaration::Set(StyleValue::Percent(n))),
                "{} {text}",
                id.name()
            );
        };
        for id in [
            Width,
            Height,
            MinWidth,
            MinHeight,
            MaxWidth,
            MaxHeight,
            FlexBasis,
            PaddingTop,
            PaddingRight,
            PaddingBottom,
            PaddingLeft,
            ScrollPaddingTop,
        ] {
            check(id, "99.055330634278%", Some(9906));
            check(id, "-0.001%", None);
        }
        for id in [
            Top,
            Right,
            Bottom,
            Left,
            MarginTop,
            MarginRight,
            MarginBottom,
            MarginLeft,
        ] {
            check(id, "-33.3333%", Some(-3333));
            check(id, "-1.25e-1%", Some(-13));
        }
        check(Width, "0%", Some(0));
        check(Width, "100%", Some(10000));
        check(Width, "+.125%", Some(13));
        check(Width, "1.005000001%", Some(101));
        check(Width, "2.147483647E7%", Some(i32::MAX));
        check(Top, "-21474836.48%", Some(i32::MIN));
        check(Top, "-21474836.49%", None);
        check(ScrollMarginTop, "12.345%", None);
        for bad in [
            "21474836.48%",
            "1e308%",
            "1e999%",
            "NaN%",
            "inf%",
            "-Infinity%",
            "--2%",
            "-+2%",
            "1e%",
            "1.2.3%",
            "12px%",
            "%",
            "garbage%",
        ] {
            check(Width, bad, None);
        }
    }
}

#[test]
fn open_edge_publishes_inside_and_outside_a_region() {
    let source = include_str!("../fixtures/open-edge.contract");
    let plan = contract::compile(source).unwrap();
    let generated = exact_core_link::emit(&plan).unwrap();
    if let Some(path) = std::env::var_os("EXACT_CORE_LINK_OUTPUT") {
        std::fs::write(
            std::path::Path::new(&path).join("open-edge.expr"),
            &generated,
        )
        .unwrap();
    }
    assert_eq!(generated, include_str!("../fixtures/open-edge.expr"));
    let links = include!("../fixtures/open-edge.expr").in_column(StyleColumn::Ios);
    let mut session = exact_core_plan::boot_selected(
        &plan,
        7,
        Constraints::new(320 * 64, 640 * 64),
        "/",
        0.,
        links,
    )
    .unwrap();
    let ordinal = exact_kernel_style::StyleId::BorderWidthTop as u16;
    for (step, expected) in [0.333_f32, 0.334].into_iter().enumerate() {
        if step != 0 {
            session.action(exact_plan::ActionsId(0), &[]).unwrap();
        }
        for index in [0, 1] {
            let row = session.reader().node_at(index).unwrap();
            assert_eq!(
                row.properties.style_choice(ordinal),
                Some(expected.to_bits())
            );
            assert_eq!(
                session
                    .core()
                    .computed_style(row.id)
                    .unwrap()
                    .painted_border(),
                [expected, 0., 0., 0.]
            );
        }
    }

    // An unrelated open size must leave a closed border on its table of choices.
    let closed = source.replace("width=160", "width=thickness").replace(
        "border-top-width=thickness",
        "border-top-width=(show ? 1 : 0)",
    );
    let closed = exact_core_link::emit(&contract::compile(&closed).unwrap()).unwrap();
    assert!(closed.contains("::bind_border("));
    assert!(!closed.contains("::bind_painted_style("));
}

#[test]
fn open_z_index_links_on_its_own_and_matches_literal_paint() {
    use exact_core_plan::{paint::PaintOp, Declaration};
    use exact_plan::Value;

    let source = r#"component App:
  state items: string[] = []
  action fill:
    items = ["one", "two", "three"]
  view:
    column:
      button "Populate" press=fill
      for item, i in items key=item:
        view position="relative" z-index=(1 - i)
"#;
    let plan = contract::compile(source).unwrap();
    let generated = exact_core_link::emit_appkit(&plan, false, false, true, true).unwrap();
    assert!(generated.contains("dynamic_bound_with"));
    assert!(generated.contains("parse_scalar_open"));
    let binding = &plan
        .bindings
        .iter()
        .find(|b| {
            b.kind == exact_plan::BindingKind::Style
                && b.id == exact_kernel_style::StyleId::ZIndex as u16
        })
        .unwrap();
    for (value, index) in [
        (Value::Number(1.), Some(1)),
        (Value::Number(0.), Some(0)),
        (Value::Number(-1.), Some(-1)),
        (Value::Number(f64::from(i32::MIN)), Some(i32::MIN)),
        (Value::Number(f64::from(i32::MAX)), Some(i32::MAX)),
        (Value::str(" -2 "), Some(-2)),
        (Value::str(" Auto "), None),
    ] {
        let expected = Some(Declaration::Paint(PaintOp::z_index(index)));
        assert_eq!(
            exact_core_link::parse_style(&plan, binding, &value),
            expected
        );
        assert_eq!(
            exact_core_plan::parse_scalar_open(&plan, binding, &value),
            expected
        );
    }
    for value in [
        Value::Number(0.5),
        Value::Number(f64::NAN),
        Value::Number(f64::INFINITY),
        Value::Number(f64::from(i32::MIN) - 1.),
        Value::Number(f64::from(i32::MAX) + 1.),
        Value::str("2px"),
        Value::str("2147483648"),
    ] {
        assert_eq!(
            exact_core_plan::parse_scalar_open(&plan, binding, &value),
            None
        );
    }
}

#[test]
fn root_corners_select_their_own_reader() {
    use exact_core_plan::paint::{PaintOp, PaintValue};
    let plan = |length: &str| {
        contract::compile(&format!(
            "component App:\n  view:\n    view border-radius=\"{length}\"\n"
        ))
        .unwrap()
    };
    for (length, reader) in [("1.5rem", "rem"), ("1.5em", "em"), ("4px", "points")] {
        let links = exact_core_link::emit_appkit(&plan(length), false, false, true, false).unwrap();
        assert!(links.contains(&format!("PaintOp::{reader}(")));
        assert_eq!(links.contains("PaintOp::rem("), reader == "rem");
    }
    for (property, reads_root) in [("opacity", false), ("border-radius", true)] {
        let p = contract::compile(&format!(
            "component App:\n  state n = 0.5\n  action grow:\n    n = n + 0.01\n  view:\n    view {property}=n\n"
        )).unwrap();
        let links = exact_core_link::emit_appkit(&p, false, false, true, false).unwrap();
        let rows: u32 = links
            .split_once("paint::dynamic_bound_with::<")
            .unwrap()
            .1
            .split_once('>')
            .unwrap()
            .0
            .parse()
            .unwrap();
        assert_eq!(rows & exact_core_plan::ROOT_FONT != 0, reads_root);
    }
    for n in [-1., f32::NAN, f32::INFINITY, f32::MAX] {
        assert!(PaintOp::rem(0, n).is_none());
    }
    let p = plan("0.5rem");
    let radius = p
        .bindings
        .iter()
        .find(|b| b.kind == exact_plan::BindingKind::Style && b.written)
        .unwrap();
    let parse =
        |text: &str| exact_core_plan::parse_scalar_open(&p, &radius, &exact_plan::Value::str(text));
    let Some(exact_core_plan::Declaration::Paint(op)) = parse("0.5rem") else {
        panic!("open radius")
    };
    assert_eq!(op.value, PaintValue::Rem(0.5f32.to_bits()));
    assert_eq!(parse(" .5REM "), parse("0.5rem"));
    assert_eq!(parse("1.0000000596046448rem"), parse("1rem"));
    for invalid in ["-1rem", "1vh", "NaNrem", "1e39rem", "1.rem", "1 rem"] {
        assert!(parse(invalid).is_none());
    }
}

#[test]
fn root_paint_subscriptions_follow_a_design_replacement() {
    use exact_core::style_ir::BodyFont;
    let mut p = contract::compile(
        "component App:\n  view:\n    view font-size=10 width=80 height=60 border-radius=\"8px\"\n",
    )
    .unwrap();
    let word = p.strings.iter().position(|s| s == "8px").unwrap();
    p.strings.set(word, "box.radius");
    let mut builder = exact_plan::builder::PlanBuilder::from_plan(p);
    let token = builder.theme_token("box.radius", "", "8px", 1, &[]);
    let p = builder.finish().unwrap();
    let space = Constraints::new(320 * 64, 640 * 64);
    let mut s = exact_core_link::boot(p.clone(), 1, space, StyleColumn::Web).unwrap();
    let root = s.reader().node_at(0).unwrap().id;
    for (value, body, radius) in [("0.5rem", 22., 11.), ("8px", 18., 8.)] {
        let mut next = p.clone();
        next.strings
            .set(p.theme[token.0 as usize].value.0 as usize, value);
        s.replace_design_plan(
            exact_core_plan::PlanRef::new(next),
            exact_core_link::dynamic(StyleColumn::Web),
            &[root],
        )
        .unwrap();
        let before = s.reader().epoch();
        s.resize_session(&[root], space, BodyFont::from_points(body).unwrap())
            .unwrap();
        assert_eq!(s.reader().epoch() != before, value == "0.5rem");
        let row = s.reader().node_at(0).unwrap();
        let paint = s.style_reader().paint(0, &row, [80., 60.]).unwrap();
        assert_eq!(paint.corners, [[radius; 2]; 4]);
    }
}

/// A product without the reader keeps a mounted box at the text size it opened with.
#[test]
fn a_literal_rem_follows_a_text_size_changed_in_an_open_app() {
    for (style, reads) in [
        ("font-size=\"1rem\"", true),
        ("line-height=\"1.5rem\"", true),
        ("padding=\"1rem\"", true),
        ("width=\"10rem\"", true),
        ("margin-top=\"-1rem\"", true),
        ("font-size=\"16px\" padding=16", false),
    ] {
        let source = format!("component App:\n  view:\n    text \"A\" {style}\n");
        let plan = contract::compile(&source).unwrap();
        for links in [
            exact_core_link::emit(&plan).unwrap(),
            exact_core_link::emit_appkit(&plan, false, false, false, false).unwrap(),
            exact_core_link::emit_uikit(&plan, false, false, false, false).unwrap(),
        ] {
            assert_eq!(links.contains("BODY_READERS"), reads, "{style}\n{links}");
        }
    }
}

#[test]
fn closed_rem_box_bindings_emit_body_readers_and_track_root_font_changes() {
    use exact_core::style_ir::{BodyFont, StyleValue};
    use exact_plan::ActionsId;

    let source = r#"component App:
  state open = true
  action toggle:
    open = !open
  view:
    column font-size=12 gap=(open ? "0.25rem" : "0.5rem") testId="stack":
      view position="relative" height=(open ? "2.5rem" : "1.75rem") padding-left=(open ? "0.75rem" : "0px") margin-top=(open ? "-0.25rem" : "0px") min-width=(open ? "10rem" : "4rem") top=(open ? "-0.5rem" : "0px") testId="box"
      button "Toggle" press=toggle
"#;
    let plan = contract::compile(source).unwrap();
    let admission = exact_core_link::admit(&plan).unwrap();
    assert!(admission.missing.is_empty(), "{:?}", admission.missing);

    for links in [
        exact_core_link::emit(&plan).unwrap(),
        exact_core_link::emit_appkit(&plan, false, false, false, false).unwrap(),
        exact_core_link::emit_uikit(&plan, false, false, false, false).unwrap(),
    ] {
        assert!(
            links.contains("exact_core::style_ir::named::BODY_READERS"),
            "{links}"
        );
        for n in [2.5f32, 1.75, 0.75, -0.25, 0.25, 0.5, 10.0, 4.0, -0.5] {
            let expected = format!("Set(Rem({}))", n.to_bits());
            assert!(links.contains(&expected), "missing {expected} in:\n{links}");
        }
    }

    let plain_px = contract::compile(
        r#"component App:
  state open = true
  action toggle:
    open = !open
  view:
    column font-size=12:
      view height=(open ? "20px" : "10px")
      button "Toggle" press=toggle
"#,
    )
    .unwrap();
    let plain_links = exact_core_link::emit(&plain_px).unwrap();
    assert!(!plain_links.contains("BODY_READERS"), "{plain_links}");
    assert!(!plain_links.contains("Set(Rem("), "{plain_links}");

    let hello = contract::compile(include_str!("../../../../apps/hello/app.contract")).unwrap();
    let hello_links = exact_core_link::emit(&hello).unwrap();
    assert!(!hello_links.contains("BODY_READERS"), "{hello_links}");
    assert!(!hello_links.contains("Set(Rem("), "{hello_links}");

    let space = Constraints::new(400 * 64, 600 * 64);
    let points = |v: f32| StyleValue::Points(v.to_bits());
    for column in [StyleColumn::Web, StyleColumn::Ios, StyleColumn::Mac] {
        let mut session = exact_core_link::boot(&plan, 1, space, column).unwrap();
        let root = session.reader().node_at(0).unwrap().id;
        let stack = session.target("stack").unwrap();
        let boxed = session.target("box").unwrap();

        for body_pts in [16.0f32, 24.0] {
            if body_pts != 16.0 {
                session
                    .resize_session(&[root], space, BodyFont::from_points(body_pts).unwrap())
                    .unwrap();
            }
            let stack_style = session.core().computed_style(stack).unwrap();
            assert_eq!(stack_style.gap, [points(body_pts * 0.25); 2], "{column:?}");
            let box_style = session.core().computed_style(boxed).unwrap();
            assert_eq!(box_style.height, points(body_pts * 2.5), "{column:?}");
            assert_eq!(box_style.padding[3], points(body_pts * 0.75), "{column:?}");
            assert_eq!(box_style.margin[0], points(body_pts * -0.25), "{column:?}");
            assert_eq!(
                box_style.limits[0][0],
                points(body_pts * 10.0),
                "{column:?}"
            );
            assert_eq!(box_style.insets[0], points(body_pts * -0.5), "{column:?}");
        }

        session.action(ActionsId(0), &[]).unwrap();
        let body_pts = 20.0f32;
        session
            .resize_session(&[root], space, BodyFont::from_points(body_pts).unwrap())
            .unwrap();
        let stack_style = session.core().computed_style(stack).unwrap();
        assert_eq!(stack_style.gap, [points(body_pts * 0.5); 2], "{column:?}");
        let box_style = session.core().computed_style(boxed).unwrap();
        assert_eq!(box_style.height, points(body_pts * 1.75), "{column:?}");
        assert_eq!(box_style.padding[3], StyleValue::Length(0), "{column:?}");
        assert_eq!(box_style.margin[0], StyleValue::Length(0), "{column:?}");
        assert_eq!(box_style.limits[0][0], points(body_pts * 4.0), "{column:?}");
        assert_eq!(box_style.insets[0], StyleValue::Length(0), "{column:?}");
    }
}

#[test]
fn rem_box_choices_keep_the_root_font_reader_and_refuse_negative_widths() {
    use exact_core_plan::{Declaration, StyleValue};
    use exact_kernel_style::StyleId;
    use exact_plan::{BindingKind, Value};

    // The inactive arm still needs to track the root font.
    let border_rem = contract::compile(
        r#"component App:
  state thick = false
  view:
    view border-top-style="solid" border-top-width=(thick ? "0.25rem" : "1px")
"#,
    )
    .unwrap();
    let missing = exact_core_link::admit(&border_rem).unwrap().missing;
    assert!(missing.is_empty(), "{missing:?}");
    let product = exact_core_link::emit(&border_rem).unwrap();
    assert!(product.contains("BODY_READERS"));

    // Negative rem lengths on unsigned box properties are rejected by Contract lowering,
    // fail closed in open parsing, never lower as Set(Rem(_)), and are refused in
    // wire-level regional closed choices.
    for (prop_name, style_id, apple_host) in [
        ("border-top-width", StyleId::BorderWidthTop, false),
        ("height", StyleId::Height, false),
        ("padding-left", StyleId::PaddingLeft, false),
        ("min-width", StyleId::MinWidth, false),
        ("row-gap", StyleId::RowGap, false),
        ("scroll-padding-top", StyleId::ScrollPaddingTop, true),
    ] {
        let neg_source = format!(
            r#"component App:
  state show = true
  state open = false
  view:
    column:
      if show:
        view {prop_name}=(open ? "-1rem" : "1rem")
"#
        );
        assert!(contract::compile(&neg_source).is_err(), "{prop_name}");

        let mut regional = contract::compile(&neg_source.replace("\"-1rem\"", "\"2rem\"")).unwrap();
        let binding = regional
            .bindings
            .iter()
            .find(|b| b.kind == BindingKind::Style && b.id == style_id as u16)
            .unwrap();
        assert!(
            matches!(
                exact_core_link::parse_style(&regional, &binding, &Value::str("-1rem")),
                Some(Declaration::Invalid(_)) | None
            ),
            "{prop_name}"
        );
        assert_eq!(
            exact_core_plan::parse_scalar_open(&regional, &binding, &Value::str("-1rem")),
            None,
            "{prop_name}"
        );
        assert_eq!(
            exact_core_link::parse_style(&regional, &binding, &Value::str("1rem")),
            Some(Declaration::Set(StyleValue::Rem(1.0f32.to_bits()))),
            "{prop_name}"
        );
        assert_eq!(
            exact_core_plan::parse_scalar_open(&regional, &binding, &Value::str("1rem")),
            Some(Declaration::Set(StyleValue::Rem(1.0f32.to_bits()))),
            "{prop_name}"
        );
        let admit_plan = |plan: &exact_plan::Plan| {
            if apple_host {
                exact_core_link::DYNAMIC.admit_appkit(plan).unwrap()
            } else {
                exact_core_link::admit(plan).unwrap()
            }
        };
        assert!(
            admit_plan(&regional).missing.is_empty(),
            "{prop_name}: {:?}",
            admit_plan(&regional).missing
        );
        let idx = regional.strings.iter().position(|s| s == "2rem").unwrap();
        regional.strings.set(idx, "-1rem");
        let missing = admit_plan(&regional).missing;
        assert_eq!(
            missing.get("style-binding.computed"),
            Some(&1),
            "{prop_name}: {missing:?}"
        );
    }

    // Signed box properties admit negative rem lengths consistently in both parsers.
    for (prop_name, style_id, apple_host) in [
        ("margin-top", StyleId::MarginTop, false),
        ("top", StyleId::Top, false),
        ("scroll-margin-top", StyleId::ScrollMarginTop, true),
    ] {
        let signed = contract::compile(&format!(
            r#"component App:
  state open = false
  view:
    view position="relative" {prop_name}=(open ? "-0.25rem" : "0px")
"#
        ))
        .unwrap();
        let binding = signed
            .bindings
            .iter()
            .find(|b| b.kind == BindingKind::Style && b.id == style_id as u16)
            .unwrap();
        let expected = Some(Declaration::Set(StyleValue::Rem((-0.25f32).to_bits())));
        assert_eq!(
            exact_core_link::parse_style(&signed, &binding, &Value::str("-0.25rem")),
            expected,
            "{prop_name}"
        );
        assert_eq!(
            exact_core_plan::parse_scalar_open(&signed, &binding, &Value::str("-0.25rem")),
            expected,
            "{prop_name}"
        );
        let missing = if apple_host {
            exact_core_link::DYNAMIC
                .admit_appkit(&signed)
                .unwrap()
                .missing
        } else {
            exact_core_link::admit(&signed).unwrap().missing
        };
        assert!(missing.is_empty(), "{prop_name}: {missing:?}");
    }
}

#[test]
fn grouped_button_with_bound_disabled_links_both_ink_choices_on_apple_hosts() {
    for disabled in [
        "busy",
        r#"draft.trim() == """#,
        "draft.trim().isEmpty()",
        "draft.trim().length == 0",
    ] {
        let source = format!(
            r#"component App
  state busy = true
  state draft = ""
  action toggle
    busy = !busy
  view
    list listStyle="inset-grouped" flex=1
      section
        button "Continue" press=toggle disabled=({disabled})
        button press=toggle disabled=({disabled})
          image "symbol:sf/star"
          text "Star"
        button "Delete" press=toggle destructive=true disabled=({disabled})
        button "Toggle" press=toggle
"#
        );
        let plan = contract::compile(&source).unwrap();
        exact_core_link::admit_ios(&plan, false).unwrap();
        let ios = exact_core_link::emit_uikit(&plan, false, true, true, true).unwrap();
        exact_core_link::admit_appkit(&plan, false, true, true).unwrap();
        let mac = exact_core_link::emit_appkit(&plan, false, true, true, true).unwrap();
        for links in [ios, mac] {
            assert!(!links.contains("parse_scalar_open"), "{disabled}");
        }
    }
}

#[test]
fn a_class_choice_restores_the_separator_hairline() {
    let plan = contract::compile(
        r#"style Wide
  border-width=2
style Plain
  opacity=1
component App
  state wide = false
  action toggle
    wide = !wide
  view
    hr class=(wide ? Wide : Plain)
"#,
    )
    .unwrap();
    let mut session = exact_core_link::boot(
        plan.clone(),
        1,
        Constraints::new(320 * 64, 640 * 64),
        StyleColumn::Ios,
    )
    .unwrap();
    for width in [1., 2., 1.] {
        let id = session.reader().node_at(0).unwrap().id;
        let border = session.core().computed_style(id).unwrap().painted_border();
        assert_eq!(border[0], width);
        session.action(exact_plan::ActionsId(0), &[]).unwrap();
    }
    assert!(exact_core_link::emit(&plan).unwrap().contains("Hairline"));
}

#[test]
fn switching_to_scale_clears_the_rotation() {
    let plan = contract::compile(
        r#"component App
  state turned = true
  action toggle
    turned = !turned
  view
    view transform=(turned ? "rotate(90deg)" : "scale(0.8)")
"#,
    )
    .unwrap();
    #[cfg(not(exact_native))]
    {
        use exact_core_plan::paint::Rotation;
        let mut links = exact_core_link::dynamic(StyleColumn::Ios);
        links.native = Some(&exact_core_plan::native_tables::NativeTables::UIKIT_TEST);
        let mut session =
            exact_core_plan::boot_selected(&plan, 1, Default::default(), "/", 0., links).unwrap();
        for turned in [true, false, true] {
            let row = session.reader().node_at(0).unwrap();
            let paint = session.style_reader().paint(0, &row, [40., 20.]).unwrap();
            let rotation = paint.rotation.unwrap();
            if turned {
                assert_eq!(rotation.transform(), ([0., 0., 1.], 90.));
            } else {
                assert!(matches!(rotation, Rotation::Clear));
            }
            session.action(exact_plan::ActionsId(0), &[]).unwrap();
        }
    }
    if cfg!(exact_native)
        && exact_core_plan::AdmissionHost::CURRENT == exact_core_plan::AdmissionHost::AndroidCanvas
    {
        assert!(exact_core_link::emit(&plan).is_err());
    }
    let product = exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap();
    assert!(product.contains("PaintOp::clear_rotation()"));
}

#[test]
fn apple_products_resolve_auto_safe_area_padding_before_layout() {
    let plan = contract::compile(
        r#"
component App
  state active = true
  action toggle
    active = !active
  view
    column
      column -exact-safe-area-padding="auto 0"
      column -exact-safe-area-padding=(active ? "auto 3px 0 1px" : "0")
      button "Toggle" press=toggle
"#,
    )
    .unwrap();
    for emit in [exact_core_link::emit_uikit, exact_core_link::emit_appkit] {
        let product = emit(&plan, false, false, true, true).unwrap();
        for expected in [
            "SafePadding([1024, 0, 1024, 0])",
            "SafePadding([1024, 192, 0, 64])",
            "SafePadding([0, 0, 0, 0])",
        ] {
            assert!(
                product.contains(expected),
                "{expected} missing from {product}"
            );
        }
    }
}

#[test]
fn apple_products_keep_signed_adjustments_with_independent_waivers() {
    let plan = contract::compile(
        r#"
component App
  state active = true
  state reach = true
  action toggle
    active = !active
    reach = !reach
  view
    column
      column -exact-additional-safe-area="-0.5px 1px"
      column -exact-additional-safe-area=(active ? "0 0 -20px" : "0") -exact-safe-area-ignore=(reach ? "container bottom" : "none")
      button "Toggle" press=toggle
"#,
    ).unwrap();
    for emit in [exact_core_link::emit_uikit, exact_core_link::emit_appkit] {
        let product = emit(&plan, false, false, true, true).unwrap();
        for expected in [
            "SafeAdjustment(0, [-32, 64, -32, 64])",
            "SafeAdjustment(4, [0, 0, -1280, 0])",
            "SafeAdjustment(0, [0, 0, 0, 0])",
        ] {
            assert!(product.contains(expected), "missing {expected}");
        }
    }
}

#[test]
fn android_picker_error_without_media() {
    let plan = contract::compile(
        r#"component App:
  state status = ""
  action failed(message: string):
    status = message
  view:
    input type="file" webkitdirectory=true error=failed aria-label="Album"
"#,
    )
    .unwrap();
    let plan = exact_plan::Plan::decode(&plan.encode()).unwrap();
    let mut links = exact_core_link::DYNAMIC;
    links.property_mask &= !exact_core_plan::IMAGES;
    let admission = links
        .admit_on(
            exact_core_plan::AdmissionHost::AndroidCanvas,
            &plan,
            |_, _| {},
        )
        .unwrap();
    assert_eq!(admission.used.get("handlers.event.error"), Some(&1));
    assert!(admission.missing.is_empty(), "{:?}", admission.missing);
}

#[test]
fn style_values_start_or_are_refused_at_the_value() {
    use exact_core::style_ir::StylePropId as P;

    enum Expect {
        Computed([f32; 2]),
        Web(&'static str),
        Refuse(&'static str, &'static str),
    }
    use Expect::*;
    let missing = || Refuse("lower-animation-name", "pulse");
    let mut session = contract::CompileSession::new();
    let path = std::path::Path::new("app.contract");
    // Chromium getComputedStyle at 400x800, then 600x800, with a 16px root
    // and a 200 by 100 box. At the second width, take the other arm of each choice.
    for (attr, expected) in [
        (
            r#"border-width="0.5rem" border-style="solid""#,
            Computed([8.; 2]),
        ),
        (
            r#"border-width="0.5em" border-style="solid" font-size=20"#,
            Computed([10.; 2]),
        ),
        (
            r#"border-width=(on ? "0.5rem" : "1rem") border-style="solid""#,
            Computed([8., 16.]),
        ),
        (
            r#"border-top-width="0.5em" border-style="solid""#,
            Computed([8.; 2]),
        ),
        (
            r#"border-width=(match kind { case One => "1em", case Two => "1rem" }) border-style="solid""#,
            Computed([16.; 2]),
        ),
        (
            r#"border-width=widthText border-style="solid""#,
            Computed([16.; 2]),
        ),
        (r#"border-top-width="2vw" border-style="solid""#, Web("2px")),
        (r#"border-top-left-radius="max(8px, 1rem)""#, Web("1rem")),
        (
            r#"scroll-padding-left="max(10%, 3px)""#,
            Web("calc(10% + 2px)"),
        ),
        (r#"border-width="2vw" border-style="solid""#, Web("2px")),
        (r#"border-radius="max(2px, 8px)""#, Computed([8.; 2])),
        (r#"border-radius="calc(4px + 4px)""#, Computed([8.; 2])),
        (r#"border-radius="max(2vw, 3px)""#, Computed([8., 12.])),
        (r#"border-radius="calc(2vw + 1px)""#, Computed([9., 13.])),
        (r#"border-radius="max(2px, 1rem)""#, Web("1rem")),
        (r#"border-radius="calc(20% + 1px)""#, Computed([41.; 2])),
        (r#"border-radius="2vw""#, Computed([8., 12.])),
        (r#"scroll-padding="max(2px, 8px)""#, Computed([8.; 2])),
        (r#"scroll-padding="calc(4px + 4px)""#, Computed([8.; 2])),
        (r#"scroll-padding="max(2vw, 3px)""#, Computed([8., 12.])),
        (r#"scroll-padding="calc(2vw + 1px)""#, Computed([9., 13.])),
        (r#"scroll-padding="calc(20% + 1px)""#, Computed([21.; 2])),
        (r#"scroll-padding="max(10%, 3px)""#, Web("calc(10% + 2px)")),
        (r#"scroll-padding="2vw""#, Computed([8., 12.])),
        (r#"scroll-margin="max(2px, 8px)""#, Computed([8.; 2])),
        (r#"scroll-margin="calc(2vw - 10px)""#, Computed([-2., 2.])),
        (r#"scroll-margin="max(2vw, 3px)""#, Computed([8., 12.])),
        (r#"scroll-margin="2vw""#, Computed([8., 12.])),
        (r#"letter-spacing="2vw""#, Computed([8., 12.])),
        (
            r#"border-width=(on ? "0.5em" : "1em") border-style="solid" font-size=20"#,
            Computed([10., 20.]),
        ),
        (
            r#"opacity=(match kind { case One => "unset", case Two => 0.5 })"#,
            Computed([0.5; 2]),
        ),
        (
            r#"opacity=(match kind { case One => 0.5, case Two => "unset" })"#,
            Computed([1.; 2]),
        ),
        (r#"transform-origin="25%""#, Computed([50.; 2])),
        (r#"transform-origin="25% 50%""#, Computed([50.; 2])),
        (r#"transform-origin="33.333%""#, Computed([66.666; 2])),
        (
            r#"display="grid" grid-template-columns="calc(16.665% * 2) 1fr""#,
            Computed([66.65625; 2]),
        ),
        (
            r#"display="grid" grid-template-columns="33.33% 1fr""#,
            Computed([66.65625; 2]),
        ),
        (
            r#"display="grid" grid-template-columns="53% 1fr""#,
            Computed([106.; 2]),
        ),
        (
            r#"display="grid" grid-template-columns="calc(16.667% * 2) 1fr""#,
            Web("33.33%"),
        ),
        (
            r#"display="grid" grid-template-columns="min(33.333%, 4px) 1fr""#,
            Web("33.33%"),
        ),
        (
            r#"display="grid" grid-template-columns="33.333% 1fr""#,
            Web("33.33%"),
        ),
        (
            r#"display="grid" grid-template-rows="1e8%""#,
            Web("21,474,836.47%"),
        ),
        (
            r#"display="grid" grid-template-columns="repeat(2, minmax(12.345%, 1fr))""#,
            Web("12.35%"),
        ),
        (r#"font-size="2vw""#, Computed([8., 12.])),
        (r#"font-size="min(1e8vw, 24px)""#, Computed([24.; 2])),
        (
            r#"font-size="1e8vw""#,
            Refuse("lower-attr-value", "font size"),
        ),
        (
            r#"animation=`${timed(on ? "breathe" : "pulse")} linear`"#,
            missing(),
        ),
        (
            r#"animation=timed(match single { case Only => "pulse" })"#,
            missing(),
        ),
        (
            r#"animation=duration(on ? "breathe" : "pulse", seconds)"#,
            missing(),
        ),
        (
            r#"display="grid" grid-template-columns="min(50%, 12rem) 1fr""#,
            Computed([100.; 2]),
        ),
        (r#"animation=`${true ? "breathe" : "pulse"} 1s`"#, missing()),
        (r#"animation=nested("pulse", seconds)"#, missing()),
        (
            r#"animation=withTime("pulse", slow ? "1s" : "2s")"#,
            missing(),
        ),
        (
            r#"animation=`breathe ${-1}s ${seconds}s`"#,
            Refuse("lower-attr-value", "duration"),
        ),
        (
            r#"animation=`breathe 1s 2s ${seconds}s`"#,
            Refuse("lower-attr-value", "time"),
        ),
        (
            r#"display="grid" grid-template-columns="max(10%, 1rem)""#,
            Web("Native grid"),
        ),
        (
            r#"display="grid" grid-template-rows="clamp(1rem, 50%, 100px)""#,
            Web("Native grid"),
        ),
        (
            r#"display="grid" grid-template-columns="calc(1rem + 2px)""#,
            Web("Native grid"),
        ),
        (
            r#"display="grid" grid-template-columns="min(50%, 1rem + 2px)""#,
            Web("Native grid"),
        ),
        (r#"animation=duration("pulse", seconds)"#, missing()),
        (
            r#"animation=withTime(on ? "breathe" : "pulse", slow ? "2s" : "1s")"#,
            missing(),
        ),
        (
            r#"animation=`${duration(on ? "breathe" : "pulse", seconds)} linear`"#,
            missing(),
        ),
        (
            r#"animation=`${timed(true ? "breathe" : "pulse")} linear ${seconds}s`"#,
            missing(),
        ),
        (
            r#"animation=`${timed(true ? "pulse" : "breathe")} linear ${seconds}s`"#,
            missing(),
        ),
        (
            r#"animation=withTime(on ? "breathe" : "pulse", slow ? "-1s" : "1s")"#,
            missing(),
        ),
        (
            r#"animation=withTime(on ? "breathe" : "pulse", slow ? " 2s " : "1s")"#,
            missing(),
        ),
        (
            r#"display="grid" grid-template-columns="calc(33.33% - 1px) 1fr""#,
            Web("cannot combine"),
        ),
        (
            r#"display="grid" grid-template-columns="calc(33.33% + 1px) 1fr""#,
            Web("one percentage or one pixel length"),
        ),
        (
            r#"display="grid" grid-template-rows="repeat(2, minmax(calc(1px + 25%), 1fr))""#,
            Web("one percentage or one pixel length"),
        ),
    ] {
        let child = if attr.starts_with("display") {
            "\n      box testId=\"track\""
        } else {
            ""
        };
        let source = format!(
            r#"keyframes breathe
  from opacity=0
enum Kind = One | Two
enum Single = Only
fn nested(name: string, t: number) -> string = `${{forward(name, t)}} linear`
fn forward(name: string, t: number) -> string = duration(name, t)
fn timed(name: string) -> string = `${{name}} 1s`
fn withTime(name: string, t: string) -> string = `${{name}} ${{t}}`
fn duration(name: string, t: number) -> string = `${{name}} ${{t}}s`
component App
  state on = true
  state kind = Kind.Two
  state slow = false
  state single = Single.Only
  state widthText = "1em"
  state seconds = 2
  action toggle
    on = !on
  view
    box testId="target" width=200 height=100 {attr}{child}
"#
        );
        let refusal = match expected {
            Web(hint) => Some(("lower-attr-value", hint)),
            Refuse(id, hint) => Some((id, hint)),
            _ => None,
        };
        session.set_contract_overlay(path, source.as_str());
        for target in ["web", "ios", "macos", "android", "linux", "windows", "tvos"] {
            let check = session.check_target(path, Some(target), &mut Default::default());
            if let Some((id, hint)) =
                refusal.filter(|_| target != "web" || !matches!(expected, Web(_)))
            {
                let errors = check
                    .err()
                    .unwrap_or_else(|| panic!("{attr} passed on {target}"));
                assert!(
                    errors
                        .iter()
                        .any(|e| e.id == id && e.message.contains(hint)),
                    "{attr} {target}: {errors:?}"
                );
            } else {
                check.unwrap_or_else(|e| panic!("{attr} {target}: {e:?}"));
            }
        }
        let plan = contract::compile(&source);
        if let Some((id, _)) = refusal {
            let e = plan.expect_err(attr);
            assert_eq!(e.id, id, "{attr}: {e}");
            let value = if id == "lower-animation-name" {
                "\"pulse\""
            } else {
                attr.strip_prefix("display=\"grid\" ")
                    .unwrap_or(attr)
                    .split_once('=')
                    .unwrap()
                    .1
            };
            let (before, _) = source.rsplit_once(value).unwrap();
            let col = before.rsplit('\n').next().unwrap().len() + 1;
            assert_eq!(
                (e.span.line, e.span.col),
                (before.lines().count() as u32, col as u32),
                "{attr}: {e}"
            );
            continue;
        }
        let plan = plan.unwrap_or_else(|e| panic!("{attr}: {e}"));
        let space = |w| Constraints::new(w * 64, 800 * 64);
        let mut links = exact_core_link::dynamic(StyleColumn::Web);
        // Portable admission has no scroller. Select the native scroll rows without a presenter.
        if attr.starts_with("scroll-") {
            links.native = Some(&exact_core_plan::native_tables::NativeTables::APPKIT_TEST);
        }
        if attr.starts_with("border-radius") && attr.contains("vw") {
            let product = exact_core_link::emit_uikit(&plan, false, false, false, false).unwrap();
            assert!(product.contains("corner_math::<Offsets>"), "{attr}");
        }
        let mut app = exact_core_plan::boot_selected(&plan, 1, space(400), "/", 0., links)
            .unwrap_or_else(|e| panic!("{attr}: {e}"));
        let root = app.reader().node_at(0).unwrap().id;
        let id = app.target("target").unwrap();
        let Computed(values) = expected else {
            unreachable!()
        };
        for (width, want) in [400, 600].into_iter().zip(values) {
            if width == 600 {
                app.action(exact_plan::ActionsId(0), &[]).unwrap();
                app.resize_session(&[root], space(width), app.core().body_font())
                    .unwrap();
            }
            let style = app.core().computed_style(id).unwrap();
            let row = app.reader().get(id).unwrap();
            let paint = app
                .style_reader()
                .paint(app.node_site(id).unwrap().0, &row, [200., 100.]);
            let actual = match attr.split_once('=').unwrap().0 {
                "border-width" | "border-top-width" => style.painted_border()[0],
                "border-radius" => paint.unwrap().corners[0][0],
                "scroll-padding" => {
                    style
                        .extension(P::SCROLL_PADDING[0])
                        .unwrap()
                        .length(100 * 64)
                        .unwrap()
                        .unwrap() as f32
                        / 64.
                }
                "scroll-margin" => style.scroll_margins()[0] as f32 / 64.,
                "letter-spacing" => f32::from_bits(style.typography().spacing),
                "opacity" => paint.and_then(|p| p.opacity).unwrap_or(1.),
                "transform-origin" => {
                    let at = paint.unwrap().scale_origin.unwrap().at;
                    // The paint origin is relative to the centre of the box.
                    assert_eq!(at[1], 0.);
                    at[0] + 100.
                }
                "display" => app
                    .reader()
                    .get(app.target("track").unwrap())
                    .unwrap()
                    .frame()[2],
                "font-size" => style.text.size(style.font_size),
                _ => unreachable!(),
            };
            assert!(
                (actual - want).abs() < 0.001,
                "{attr} at {width}: got {actual}, expected {want}"
            );
        }
    }
}
