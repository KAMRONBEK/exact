//! Lockstep tests asserting `plan_uses_colour_roles == false` implies literal-colour admission
//! (`--cfg exact_no_scene_colours`) succeeds (`P11`, `P13`).

#[test]
fn plan_uses_colour_roles_false_implies_literal_colour_admission_passes() {
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir.join("../..");
    let mut checked_literal = 0usize;
    let mut checked_roles = 0usize;
    for rel in [
        "apps/hello/app.contract",
        "apps/notes/app.contract",
        "apps/shop/app.contract",
        "apps/caltrain/app.contract",
        "apps/duo-lab/app.contract",
        "apps/plant-life/app.contract",
        "apps/navigation-forms/app.contract",
        "apps/apple-alerts/app.contract",
        "apps/apple-fields/app.contract",
        "apps/apple-gestures/app.contract",
        "apps/apple-images/app.contract",
        "apps/apple-navigation/app.contract",
        "apps/apple-tabs/app.contract",
        "apps/apple-text/app.contract",
        "android/hybrid/tests/fixtures/dynamic-colours-demo/app.contract",
    ] {
        let plan = contract::compile_path(&root.join(rel))
            .unwrap_or_else(|e| panic!("compile {rel}: {e:?}"));
        if !exact_core_link::plan_uses_colour_roles(&plan) {
            checked_literal += 1;
            let with_images = exact_core_link::plan_uses_images(&plan);
            let scene_adm = exact_core_link::plan_uses_color_scheme(&plan)
                || exact_core_link::plan_uses_accent_color(&plan);
            exact_core_link::emit_native_with_colours(
                &plan,
                with_images,
                false,
                true,
                scene_adm,
                true,
            )
            .unwrap_or_else(|err| {
                panic!(
                    "{rel}: plan_uses_colour_roles=false but literal-colour admission refused: {err}"
                )
            });
        } else {
            checked_roles += 1;
        }
    }
    assert!(checked_literal > 0 && checked_roles > 0);
}

#[test]
fn plan_uses_colour_roles_matches_literal_admission_for_computed_borders() {
    for (label, source, expect_roles) in [
        (
            "computed conditional color with omitted border color",
            r##"component App
  state active = false
  view
    column color=(active ? "#112233" : "#445566") border-top-width=1 border-top-style="solid"
      text "Hi"
"##,
            true,
        ),
        (
            "single-literal derive border color",
            r##"component App
  derive bc = "#112233"
  view
    column border-top-width=1 border-top-style="solid" border-top-color=bc
      text "Hi"
"##,
            true,
        ),
        (
            "identical-arm conditional border color",
            r##"component App
  state active = false
  view
    column border-top-width=1 border-top-style="solid" border-top-color=(active ? "#112233" : "#112233")
      text "Hi"
"##,
            true,
        ),
        (
            "distinct-arm conditional literal border color",
            r##"component App
  state active = false
  view
    column border-top-width=1 border-top-style="solid" border-top-color=(active ? "#112233" : "#445566")
      text "Hi"
"##,
            false,
        ),
        // `BoxStyle::inspect` does not lower a computed width, so the border keeps the default 3.
        (
            "computed-zero-border-width",
            "component App\n  state w = 0\n  view\n    column border-top-style=\"solid\" border-top-width=w\n      text \"Hi\" color=\"#111111\"\n",
            true,
        ),
        // `BoxStyle::inspect` does not lower `0rem` to zero, so the border still counts as drawn.
        (
            "static-rem-zero-border-width",
            "component App\n  view\n    column border-top-style=\"solid\" border-top-width=\"0rem\"\n      text \"Hi\" color=\"#111111\"\n",
            true,
        ),
        // Static factor `0` border-width IS lowered to zero in `BoxStyle::inspect` -> literal-only.
        (
            "static-factor-zero-border-width",
            "component App\n  view\n    column border-top-style=\"solid\" border-top-width=0\n      text \"Hi\" color=\"#111111\"\n",
            false,
        ),
        // Role-bearing box-shadow must not route into Apple literal fallback under exact_no_scene_colours.
        (
            "role-box-shadow",
            "component App\n  view\n    column box-shadow=\"0 2px 4px CanvasText\"\n      text \"Hi\" color=\"#111111\"\n",
            true,
        ),
        // Literal box-shadow stays literal-only.
        (
            "literal-box-shadow",
            "component App\n  view\n    column box-shadow=\"0 2px 4px rgba(0, 0, 0, 0.2)\"\n      text \"Hi\" color=\"#111111\"\n",
            false,
        ),
        // Role-backed theme colour token inside box-shadow requires dynamic colour admission.
        (
            "role-theme-box-shadow",
            "theme\n  shade=\"CanvasText\"\ncomponent App\n  view\n    column box-shadow=\"0 2px 4px shade\"\n      text \"Hi\" color=\"#111111\"\n",
            true,
        ),
        // Fixed light-dark theme colour token inside box-shadow stays literal-only.
        (
            "fixed-light-dark-theme-box-shadow",
            "theme\n  shade=\"light-dark(#111111,#eeeeee)\"\ncomponent App\n  view\n    column box-shadow=\"0 2px 4px shade\"\n      text \"Hi\" color=\"#111111\"\n",
            false,
        ),
    ] {
        let plan = contract::compile(source).unwrap_or_else(|e| panic!("{label}: {e:?}"));
        let uses_roles = exact_core_link::plan_uses_colour_roles(&plan);
        assert_eq!(uses_roles, expect_roles, "{label}");
        if !uses_roles {
            exact_core_link::emit_native_with_colours(&plan, false, false, true, false, true)
                .unwrap_or_else(|err| {
                    panic!(
                        "{label}: plan_uses_colour_roles=false but literal admission failed: {err}"
                    )
                });
        }
    }
}

#[test]
fn ios_hr_resolves_the_separator_and_preserves_authored_colours() {
    use exact_core_plan::{boot_selected, AdmissionHost, StyleColumn};

    let plan = contract::compile(
        r#"component App:
  view:
    column:
      hr
      hr color="-exact-system-red"
      hr color="-exact-system-red" border-color="light-dark(#112233, #445566)"
"#,
    )
    .unwrap();
    exact_core_link::admit_ios(&plan, false).unwrap();
    let links = exact_core_link::dynamic_images(StyleColumn::Ios);
    let report = links
        .admit_on(AdmissionHost::UIKit, &plan, |_, _| {})
        .unwrap();
    assert!(report.missing.is_empty(), "{:?}", report.missing);

    let session = boot_selected(&plan, 1, Default::default(), "/", 0., links).unwrap();
    for (index, pair) in [(1, (0x3c3c431f, 0x54545880)), (2, (0xff383cff, 0xff4245ff))] {
        let row = session.reader().node_at(index).unwrap();
        let border = session
            .core()
            .computed_style(row.id)
            .unwrap()
            .border_paint();
        assert_eq!(border.roles, 0);
        assert_eq!(border.colours[0], pair);
    }
    let row = session.reader().node_at(3).unwrap();
    let paint = session.style_reader().paint(3, &row, [100., 1.]).unwrap();
    assert_eq!(paint.borders[0], Some([0x112233ff, 0x445566ff]));
}

#[test]
fn uikit_release_links_open_brand_colours_and_refuses_fields_without_a_reader() {
    let plain = r##"component App:
  state ink = "#146428"
  action change(next: string):
    ink = next
  view:
    main accent-color=ink:
      input type="text" aria-label="Filter" value=ink input=change
      text "Status"
"##;
    let open = contract::compile(plain).unwrap();
    exact_core_link::admit_ios(&open, false).unwrap();
    let emit = |plan: &_| exact_core_link::emit_uikit(plan, false, false, true, true);
    let unsupported =
        contract::compile(&plain.replace("accent-color=ink", "column-rule-color=ink")).unwrap();
    let report = emit(&unsupported).unwrap_err();
    assert!(
        report.contains(r#""style.column_rule_color": 1"#),
        "{report}"
    );
    use exact_core_plan::{
        paint::{PaintOp, ScopeColor, Tint},
        Declaration,
    };
    use exact_kernel_style::StyleId;
    use exact_plan::Value;
    let pair = [0x146428ff, 0xac308580];
    for (property, id, expected, reset, cleared) in [
        (
            "accent-color",
            StyleId::AccentColor,
            PaintOp::accent_color(ScopeColor::Pair(pair)),
            "auto",
            Declaration::Paint(PaintOp::accent_color(ScopeColor::Auto)),
        ),
        (
            "-exact-glass-tint",
            StyleId::GlassTint,
            PaintOp::glass_tint(pair),
            "",
            Declaration::Clear,
        ),
        (
            "-exact-tint-color",
            StyleId::TintColor,
            PaintOp::tint(Tint::Pair(pair)),
            "currentcolor",
            Declaration::Paint(PaintOp::tint(Tint::Current)),
        ),
    ] {
        let plan = contract::compile(&plain.replace("accent-color", property)).unwrap();
        let generated = emit(&plan).unwrap();
        assert!(generated.contains("dynamic_bound_with"));
        if id == StyleId::GlassTint {
            assert!(generated.contains("parse_scalar_open_with::<true>"));
        } else {
            assert!(generated.contains("parse_scalar_open_with::<false>"));
        }
        let binding = plan
            .bindings
            .iter()
            .find(|b| b.kind == exact_plan::BindingKind::Style && b.id == id as u16)
            .unwrap();
        let parse = |s: &str| exact_core_plan::parse_scalar_open(&plan, &binding, &Value::str(s));
        assert_eq!(
            parse("light-dark(#146428, #ac308580)"),
            Some(Declaration::Paint(expected))
        );
        // Android links these fields without the sRGB reader.
        let hex = Value::str("light-dark(#146428, #ac308580)");
        let without = exact_core_plan::parse_scalar_open_with::<false>(&plan, &binding, &hex);
        assert_eq!(without, Some(Declaration::Paint(expected)));
        assert_eq!(parse(reset), Some(cleared));
        assert_eq!(parse("not-a-color"), None);
    }
    for value in [r##""#146428""##, r##"(ink == "" ? "#146428" : "#ac3085")"##] {
        let source = plain.replace("accent-color=ink", &format!("accent-color={value}"));
        assert!(emit(&contract::compile(&source).unwrap())
            .unwrap()
            .contains("PaintOp::accent_color"));
    }
    // Only the running app knows the text: a theme name or an sRGB function.
    let themed = r##"theme:
  brand="#146428"

component App:
  state ink = "brand"
  action change(next: string):
    ink = next
  view:
    main -exact-glass-tint=ink:
      input type="text" aria-label="Filter" value=ink input=change
      text "Status"
"##;
    let themed_plan = contract::compile(themed).unwrap();
    emit(&themed_plan).unwrap();
    let mut bindings = themed_plan.bindings.iter();
    let binding = bindings
        .find(|b| b.id == StyleId::GlassTint as u16)
        .unwrap();
    for (ink, light, dark) in [
        ("brand", 0x146428ff, 0x146428ff),
        ("rgba(20, 100, 40, 0.5)", 0x14642880, 0x14642880),
        (
            "light-dark(hsl(0 100% 50%), rgb(0 0 255))",
            0xff0000ff,
            0x0000ffff,
        ),
    ] {
        let tint = exact_core_plan::parse_scalar_open(&themed_plan, &binding, &Value::str(ink));
        let expected = Declaration::Paint(PaintOp::glass_tint([light, dark]));
        assert_eq!(tint, Some(expected), "{ink}");
    }
}

#[test]
fn pressed_background_accepts_transparent_and_opaque_colors() {
    use exact_core_plan::{paint::PaintOp, Declaration};
    use exact_kernel_style::StyleId;
    use exact_plan::{BindingKind, Value};

    let plan = contract::compile(
        r##"component App:
  state glass = true
  state pressed = "#146428"
  action toggle:
    glass = !glass
  view:
    button appearance="none" press=toggle:
      :active:
        background-color=(glass ? "transparent" : pressed)
      text "Toggle"
"##,
    )
    .unwrap();
    exact_core_link::admit_ios(&plan, false).unwrap();
    assert!(
        exact_core_link::emit_uikit(&plan, false, false, true, false)
            .unwrap()
            .contains("parse_scalar_open_with::<true>")
    );
    let binding = plan
        .bindings
        .iter()
        .find(|b| b.kind == BindingKind::Style && b.id == StyleId::PressBackgroundColor as u16)
        .unwrap();
    let parse = |s: &str| exact_core_plan::parse_scalar_open(&plan, &binding, &Value::str(s));
    for (input, color) in [
        ("transparent", 0),
        ("Transparent", 0),
        ("#146428", 0x146428ff),
    ] {
        assert_eq!(
            parse(input),
            Some(Declaration::Paint(PaintOp::press_background_color(
                [color; 2]
            )))
        );
    }
    assert_eq!(parse("not-a-color"), None);
}

/// A literal link flattens a role to its pair. A role the platform draws in the accent keeps
/// that identity in its operand, and the same pair written as a literal does not.
#[test]
fn uikit_links_keep_the_accent_of_a_role_and_never_of_its_literal_pair() {
    let emit = |paint: &str| {
        let source = format!("component App:\n  view:\n    column:\n      dialog id=\"sheet\":\n        text \"Details\"\n      view width=80 height=40 {paint}\n");
        let plan = contract::compile(&source).unwrap();
        let mac = exact_core_link::emit_appkit(&plan, false, false, true, true).unwrap();
        assert!(!mac.contains("PaintOp::accent_"), "{mac}");
        exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap()
    };
    let border = r#"border-width=2 border-style="solid""#;
    let pair = "[8978431, 9568255]";
    let role = emit(&format!(
        r#"background-color="AccentColor" {border} border-color="AccentColor""#
    ));
    assert!(
        role.contains(&format!("PaintOp::accent_background({pair})")),
        "{role}"
    );
    for side in 0..4 {
        assert!(
            role.contains(&format!("PaintOp::accent_border({side}, {pair})")),
            "{role}"
        );
    }
    let literal = emit(&format!(
        r##"background-color="light-dark(#0088ff, #0091ff)" {border} border-color="light-dark(#0088ff, #0091ff)""##
    ));
    assert!(
        literal.contains(&format!("PaintOp::background({pair})")),
        "{literal}"
    );
    assert!(
        literal.contains(&format!("PaintOp::border(0, {pair})")),
        "{literal}"
    );
    assert!(!literal.contains("PaintOp::accent_"), "{literal}");
    // A role outside the accent stays a plain pair on a literal link.
    let canvas = emit(r#"background-color="Canvas""#);
    assert!(canvas.contains("PaintOp::background("), "{canvas}");
    assert!(!canvas.contains("PaintOp::accent_"), "{canvas}");
    for (plan, expected) in [
        (r#"background-color="AccentColor""#, true),
        (
            r#"border-left-color=(w > 20 ? "red" : "AccentColor")"#,
            true,
        ),
        (r##"background-color="#0088ff""##, false),
    ] {
        let source =
            format!("component App:\n  state w = 80\n  view:\n    column:\n      dialog id=\"sheet\":\n        text \"Details\"\n      view width=w height=40 {plan}\n");
        let plan = contract::compile(&source).unwrap();
        let links = exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap();
        assert_eq!(links.contains("PaintOp::accent_"), expected, "{source}");
        assert_eq!(
            exact_core_link::plan_paints_accent(&plan),
            expected,
            "{source}"
        );
    }
}

/// Only a product that sets `accent-color` and paints a role that follows it links the code that
/// resolves such a role, and a presentation can still dim the paint.
#[test]
fn a_role_waits_for_its_accent_only_in_a_plan_that_sets_one() {
    use exact_plan::code_links::ACCENT_ROLES;
    let emit = |scope: &str, paint: &str, sheet: bool| {
        let sheet = if sheet {
            "      dialog id=\"sheet\":\n        text \"Details\"\n"
        } else {
            ""
        };
        let source = format!("component App:\n  state on = true\n  view:\n    column{scope}:\n{sheet}      text \"Board\" {paint}\n");
        let plan = contract::compile(&source).unwrap();
        let ios = exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap();
        let mac = exact_core_link::emit_appkit(&plan, false, false, true, true).unwrap();
        for links in [&ios, &mac] {
            let reads = links.contains(".with_accent_roles(");
            assert_eq!(links.contains(ACCENT_ROLES), reads, "{source}");
        }
        // One origin archive serves both.
        assert_eq!(
            exact_core_link::archive_code(&plan).links(ACCENT_ROLES),
            [&ios, &mac]
                .iter()
                .any(|links| links.contains(ACCENT_ROLES)),
            "{source}"
        );
        assert_eq!(
            ios.contains("accent_role("),
            exact_core_link::plan_paints_accent(&plan)
        );
        assert!(!mac.contains("PaintOp::accent_role("), "{mac}");
        (ios, mac)
    };
    let scope = r##" accent-color="#8844cc""##;
    let reads = |links: &str| links.contains(".with_accent_roles(");
    for paint in [
        r#"color="AccentColor""#,
        r#"background-color="AccentColor""#,
        r#"border-top-color="AccentColor""#,
        r##"color=(on ? "AccentColor" : "#cc4411")"##,
    ] {
        let (ios, mac) = emit(scope, paint, false);
        assert!(reads(&ios) && reads(&mac), "{paint}: {ios}\n{mac}");
        assert!(ios.contains("AccentUse::Accent"), "{ios}");
        let (ios, mac) = emit("", paint, false);
        assert!(!reads(&ios) && !reads(&mac), "{paint}: {ios}\n{mac}");
    }
    for paint in [r##"color="#8844cc""##, r#"color="CanvasText""#] {
        let (ios, mac) = emit(scope, paint, false);
        assert!(!reads(&ios) && !reads(&mac), "{paint}: {ios}\n{mac}");
    }
    // UIKit tints a link's text, and AppKit gives it a colour of its own.
    let (ios, mac) = emit(scope, r#"color="LinkText""#, false);
    assert!(
        ios.contains("AccentUse::Share(255)") && !reads(&mac),
        "{ios}\n{mac}"
    );
    let (ios, mac) = emit(scope, r#"background-color="Highlight""#, false);
    assert!(!reads(&mac), "{mac}");
    assert!(ios.contains("AccentUse::Share(51)"), "{ios}");
    let (ios, _) = emit(scope, r#"color="AccentColorText""#, false);
    assert!(ios.contains("AccentUse::Ink"), "{ios}");
    let (ios, _) = emit(scope, r#"background-color="AccentColor""#, true);
    assert!(ios.contains("PaintOp::accent_role("), "{ios}");
}

/// The colour that a design gives `AccentColor` is also a colour that the app can write or read
/// from its state, and the one colour of a placeholder.
#[test]
fn a_design_with_an_accent_keeps_its_colour_apart_from_the_role() {
    let source = r##"theme:
  AccentColor="#aa5500"
component App:
  state ink = "#112233"
  action change(next: string):
    ink = next
  view:
    column accent-color="#8844cc":
      text "Accent" color="AccentColor"
      view background-color="AccentColor"
      view background-color=(ink)
      input aria-label="Name" change=change:
        ::placeholder:
          color="AccentColor"
"##;
    let plan = contract::compile(source).unwrap();
    for links in [
        exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap(),
        exact_core_link::emit_appkit(&plan, false, false, true, true).unwrap(),
    ] {
        assert!(links.contains("ColorRole("), "{links}");
        let own = links
            .lines()
            .flat_map(|line| line.split("Some(\"#aa5500ff\")").skip(1));
        for arm in own {
            let arm = arm.split("),").next().unwrap();
            assert!(!arm.contains("Role("), "{arm}");
        }
        assert!(
            links.contains("PlaceholderColour([2857697535, 2857697535])"),
            "{links}"
        );
    }
}

#[test]
fn only_open_colours_link_the_srgb_parser() {
    for (declaration, srgb) in [
        ("background-color=\"red\"", false),
        ("background-color=(w > 20 ? \"red\" : \"blue\")", false),
        ("background-color=ink", true),
        ("border-top-color=ink", true),
        ("color=ink", true),
    ] {
        let plan = contract::compile(&format!(
            r##"component App:
  state w = 30
  state ink = "#146428"
  action change(width: number, next: string):
    w = width
    ink = next
  view:
    column:
      dialog id="sheet":
        text "Details"
      view width=w {declaration}
"##
        ))
        .unwrap();
        let links = exact_core_link::emit(&plan).unwrap();
        assert!(
            links.contains(&format!("parse_scalar_open_with::<{srgb}>")),
            "{declaration}"
        );
        let ios = exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap();
        assert!(!ios.contains("PaintOp::accent_"), "{declaration}");
        assert!(!exact_core_link::plan_paints_accent(&plan), "{declaration}");
    }
}

#[test]
fn an_android_product_links_the_reader_of_an_open_caret_or_line_colour() {
    for (element, bound) in [
        (
            r#"input aria-label="Name" caret-color=ink"#,
            "dynamic_bound_with",
        ),
        (
            r#"text "Due" text-decoration-line="underline" text-decoration-color=ink"#,
            "bind_scalar_style",
        ),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state ink = "currentcolor"
  action change(next: string):
    ink = next
  view:
    {element}
"#
        ))
        .unwrap();
        let links = exact_core_link::emit_android(&plan).unwrap();
        for reader in ["parse_scalar_open_with::<true>", bound] {
            assert!(links.contains(reader), "{element}: {reader}");
        }
    }
}

const LIVE_COLOUR: &str = r##"theme:
  brand = "light-dark(#123456, #abcdef)"

component App:
  state ink = "#123456"
  action change(next: string):
    ink = next
  view:
    column border-width=1 border-style="solid" border-color=ink background-color=ink color="#112233":
      text ink color=ink
"##;

#[test]
fn live_colours_commit_with_the_label_in_both_native_columns() {
    use exact_core_plan::{Links, StyleColumn, StyleUnit};
    use exact_plan::{ActionsId, SlotsId, Value};

    // The development loader has the full CSS parser. Exercise the generated
    // product's open parser for every binding that reads the slot.
    const LINKS: Links = Links {
        styles: Some(&StyleUnit {
            parse: |p, b, v| {
                if exact_core_plan::literal_value(p, b).is_some() {
                    exact_core_link::parse_style(p, b, v)
                } else {
                    exact_core_plan::parse_scalar_open(p, b, v)
                }
            },
            bind: Some(exact_core_plan::bind_scalar_style),
            ..*exact_core_link::DYNAMIC.styles.unwrap()
        }),
        ..exact_core_link::DYNAMIC
    };
    let plan = contract::compile(LIVE_COLOUR).unwrap();
    for generated in [
        exact_core_link::emit_uikit(&plan, false, false, true, true).unwrap(),
        exact_core_link::emit_native(&plan, false, false, true, true).unwrap(),
    ] {
        assert!(
            generated.contains("parse_scalar_open_with::<true>")
                && generated.contains("dynamic_bound_with")
        );
    }
    for column in [StyleColumn::Ios, StyleColumn::Material] {
        let mut session = exact_core_plan::boot_selected(
            &plan,
            1,
            exact_core::layout_seam::Constraints::new(320 * 64, 640 * 64),
            "/",
            0.,
            LINKS.in_column(column),
        )
        .unwrap();
        for (word, pair) in [
            ("#0000FF", [0x0000ffff; 2]),
            ("transparent", [0; 2]),
            ("rgba(0,0,0,0)", [0; 2]),
            ("#00000000", [0; 2]),
            ("rgb(12, 34, 56)", [0x0c2238ff; 2]),
            (" \tTrAnSpArEnT ", [0; 2]),
            ("RGBA(100%, 0%, 0%, 0.5)", [0xff000080; 2]),
            ("light-dark(rgb(1,2,3), transparent)", [0x010203ff, 0]),
            ("brand", [0x123456ff, 0xabcdefff]),
        ] {
            session.action(ActionsId(0), &[Value::str(word)]).unwrap();
            assert_eq!(session.slot(SlotsId(0)), Some(&Value::str(word)));
            let reader = session.reader();
            let label = reader.node_at(1).unwrap();
            assert_eq!(label.text, word);
            let layout = label.layout.unwrap();
            assert!(layout.text.colour());
            assert_eq!(layout.text.ink(layout.color, layout.dark), pair, "{word}");
            let row = reader.node_at(0).unwrap();
            let paint = session.style_reader().paint(0, &row, [320., 60.]).unwrap();
            assert_eq!(paint.borders, [Some(pair); 4], "{word}");
            assert_eq!(paint.background, pair, "{word}");
        }
        let before = session.reader();
        let ink = session.slot(SlotsId(0)).cloned();
        assert!(session
            .action(ActionsId(0), &[Value::str("rgb(1,2)")])
            .is_err());
        assert_eq!(session.slot(SlotsId(0)), ink.as_ref());
        assert_eq!(session.reader().epoch(), before.epoch());
        session.action(ActionsId(0), &[Value::str("#abc")]).unwrap();
        assert_eq!(session.reader().node_at(1).unwrap().text, "#abc");
    }
}

#[test]
fn open_srgb_matches_literal_css_and_refuses_malformed_values() {
    use exact_core_plan::{parse_scalar_open, Declaration, StyleValue};
    use exact_kernel_style::StyleId;
    use exact_plan::{BindingKind, Value};

    let plan = contract::compile(LIVE_COLOUR).unwrap();
    let mut binding = plan
        .bindings
        .iter()
        .find(|b| b.kind == BindingKind::Style && b.id == StyleId::BackgroundColor as u16)
        .unwrap();
    for id in [
        StyleId::BorderColorTop,
        StyleId::BackgroundColor,
        StyleId::PressBackgroundColor,
        StyleId::CaretColor,
        StyleId::TextColor,
        StyleId::TextDecorationColor,
    ] {
        binding.id = id as u16;
        assert_eq!(
            exact_core_plan::parse_scalar_open_with::<false>(&plan, &binding, &Value::str("red")),
            None,
            "{id:?}"
        );
        for word in [
            "Transparent",
            " transparent ",
            "rgba(0,0,0,0)",
            "#aBc",
            "#1a2B",
            "#fF00aA",
            "#11223344",
            "ReBeccAPurple",
            "rgba(12, 34, 56, .125)",
            " rGb(255 50% 0 / 25%) ",
            "rgb(-1, 260, 2.5)",
            "hsl(120, 100%, 50%)",
            "hsla(-120deg, 100%, 50%, .5)",
            "hwb(60 0% 0% / 80%)",
            "light-dark(#abc, rgba(1,2,3,0))",
            "light-dark(rgb(1,2,3), hsla(0,50%,50%,.5))",
        ] {
            let value = Value::str(word);
            let expected = exact_core_link::parse_style(&plan, &binding, &value);
            assert!(
                matches!(
                    expected,
                    Some(
                        Declaration::Paint(_)
                            | Declaration::Set(StyleValue::Color(_) | StyleValue::ColorPair(_))
                    )
                ),
                "{id:?} {word}"
            );
            assert_eq!(
                parse_scalar_open(&plan, &binding, &value),
                expected,
                "{id:?} {word}"
            );
        }
        for word in [
            "bogus",
            "light-dark(transparent, light-dark(red, blue))",
            "transparent!",
            "#12",
            "#12é",
            "#+abc",
            "#abcdefghi",
            "rgb (1,2,3)",
            "rgb(10%,2,3)",
            "rgb(1,2,3 / .5)",
            "rgba(0,0,0,NaN)",
            "rgb(1 2 3 / 1e500)",
            "hsl(0,0,0)",
            "light-dark(red)",
            "light-dark(#fff,)",
            "light-dark(red, blue, green)",
            "light-dark(rgb(1,2,3, #fff)",
            "🥝",
        ] {
            assert_eq!(
                parse_scalar_open(&plan, &binding, &Value::str(word)),
                None,
                "{id:?} {word}"
            );
        }
        assert_eq!(parse_scalar_open(&plan, &binding, &Value::Number(0.)), None);
    }
}

#[test]
fn appkit_links_open_placeholder_colour_without_other_paint() {
    // The placeholder takes no system colour. A token with one keeps the other links.
    let plan = contract::compile(
        r##"theme:
  quiet="-exact-secondary-label"
component App
  state ink = "#146428"
  action change(next: string)
    ink = next
  view
    input aria-label="Name"
      ::placeholder
        color=(ink)
"##,
    )
    .unwrap();
    let links = exact_core_link::emit_appkit(&plan, false, false, true, true).unwrap();
    assert!(links.contains("dynamic_bound_with"));
    assert!(links.contains("parse_scalar_open_with::<false>"));
    let refusal = exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap_err();
    assert!(refusal.contains("placeholder-color"), "{refusal}");

    use exact_core_plan::{parse_scalar_open_with, Declaration};
    use exact_plan::{BindingKind, Value};
    let binding = plan
        .bindings
        .iter()
        .find(|b| {
            b.kind == BindingKind::Style
                && b.id == exact_kernel_style::StyleId::PlaceholderColor as u16
        })
        .unwrap();
    let parse = |s| parse_scalar_open_with::<false>(&plan, &binding, &Value::str(s));
    assert_eq!(
        parse("light-dark(#146428, #ac3085)"),
        Some(Declaration::PlaceholderColour([0x146428ff, 0xac3085ff]))
    );
    assert_eq!(parse("unset"), Some(Declaration::Clear));
    assert_eq!(parse("not-a-colour"), None);
}

#[test]
fn appkit_open_paints_match_the_linked_values() {
    use exact_kernel_style::StyleId;
    use exact_plan::{BindingKind, Value};
    for (id, node, alternatives) in [
        (
            StyleId::CaretColor,
            r#"input aria-label="Name" caret-color=v"#,
            ["auto", "#abc"],
        ),
        (
            StyleId::ColorScheme,
            "view color-scheme=v",
            ["dark", "normal"],
        ),
        (
            StyleId::Fill,
            "svg viewBox=\"0 0 1 1\":\n      path d=\"M0 0\" fill=v",
            ["none", "#123456"],
        ),
        (
            StyleId::Stroke,
            "svg viewBox=\"0 0 1 1\":\n      path d=\"M0 0\" stroke=v",
            ["currentcolor", "#123456"],
        ),
        (
            StyleId::BoxShadow,
            "view box-shadow=v",
            [
                "none",
                "inset 1px 2px 3px 4px light-dark(#ff0000, #0000ff), 0 1px #000000",
            ],
        ),
    ] {
        let source = format!(
            r#"component App:
  state v = "{}"
  action set(next: string):
    v = next
  view:
    {node}
"#,
            alternatives[0]
        );
        let plan = contract::compile(&source).unwrap();
        let links = exact_core_link::emit_appkit(&plan, false, false, true, true).unwrap();
        assert!(links.contains("dynamic_bound_with"), "{id:?}");
        let srgb = matches!(id, StyleId::CaretColor | StyleId::BoxShadow);
        let reader = format!("parse_scalar_open_with::<{srgb}>");
        assert!(links.contains(&reader), "{id:?}");
        let binding = plan
            .bindings
            .iter()
            .find(|b| b.kind == BindingKind::Style && b.id == id as u16)
            .unwrap();
        for s in alternatives {
            let value = Value::str(s);
            let parsed = if srgb {
                exact_core_plan::parse_scalar_open(&plan, &binding, &value)
            } else {
                exact_core_plan::parse_scalar_open_with::<false>(&plan, &binding, &value)
            };
            assert!(parsed.is_some(), "{id:?}: {s}");
            assert_eq!(
                parsed,
                exact_core_link::parse_style(&plan, &binding, &value),
                "{id:?}: {s}"
            );
        }
    }
}

#[test]
fn android_open_colour_follows_shared_component_actions() {
    let plan = contract::compile(
        r##"component App:
  state ink = "#abc"
  action set(next: string):
    ink = next
  view:
    column background-color=ink caret-color=ink:
      Tint(choose=set)
      Tint(choose=set)
component Tint(choose: action(string)):
  view:
    button "Tint" press=choose("AccentColor")
"##,
    )
    .unwrap();
    assert!(!plan.component_use_actions.is_empty());
    let links = exact_core_link::emit_android(&plan).unwrap();
    assert!(links.contains("PaintField::Background, "));
    assert!(links.contains("caret_role("));
}

#[test]
fn android_open_colours_include_role_names_from_records() {
    let plan = contract::compile(
        r#"type Palette = { ink: string }
component App:
  state palette = Palette(ink="AccentColor")
  action change(next: string):
    palette = Palette(ink=next)
  view:
    column background-color=palette.ink border-top-color=palette.ink border-top-width=2:
      text "Ink" color=palette.ink text-decoration-line="underline" text-decoration-color=palette.ink
"#,
    )
    .unwrap();
    let links = exact_core_link::emit_android(&plan).unwrap();
    for op in [
        "PaintField::Background, ",
        "PaintField::Border(0), ",
        "Set(ColorRole(",
        "Set(ColorPair(",
    ] {
        assert!(links.contains(op), "{op}");
    }
}

#[test]
fn only_a_device_caret_selects_the_android_palette() {
    let source = r#"type Palette = { ink: string }
component App:
  state palette = Palette(ink="AccentColor")
  view:
    input aria-label="Name" caret-color=palette.ink
"#;
    for (source, device) in [
        (source.to_owned(), true),
        (source.replace("palette.ink", "\"CanvasText\""), true),
        (source.replace("AccentColor", "#c00"), false),
        (
            source
                .replace("ink: string", "ink: string, label: string")
                .replace("ink=\"AccentColor\"", "ink=\"#c00\", label=\"AccentColor\""),
            false,
        ),
        (
            format!("theme:\n  AccentColor = \"#abc\"\n\n{source}"),
            false,
        ),
    ] {
        let plan = contract::compile(&source).unwrap();
        assert_eq!(
            exact_core_link::plan_uses_android_palette(&plan),
            device,
            "{source}"
        );
        let links = exact_core_link::emit_android(&plan).unwrap();
        assert_eq!(links.contains("caret_role("), device, "{source}");
    }
}

#[test]
fn a_colour_that_a_surface_gets_links_the_palette_only_for_a_role() {
    for (theme, colour, device) in [
        ("", "AccentColor", true),
        ("", "-exact-label", true),
        ("", "light-dark(#fff, #000)", false),
        ("theme:\n  board = \"-exact-label\"\n\n", "board", true),
        ("theme:\n  board = \"#abc\"\n\n", "board", false),
        ("theme:\n  Canvas = \"#abc\"\n\n", "Canvas", false),
    ] {
        let source = format!("{theme}component App:\n  view:\n    canvas surface=board(a=color(\"{colour}\")) width=9 height=9\n");
        let plan = contract::compile(&source).unwrap();
        assert_eq!(
            exact_core_link::plan_uses_android_palette(&plan),
            device,
            "{source}"
        );
        let links = exact_core_link::emit_android(&plan).unwrap();
        assert!(links.contains(exact_plan::code_links::SURFACE_COLORS));
    }
}

#[test]
fn android_open_colour_skips_unreadable_action_arguments() {
    for word in ["gap", "-exact-platform-color(unknown)"] {
        let source = format!(
            r##"theme:
  gap = "8px"

component App:
  state ink = "#abc"
  action set(next: string, label: string):
    ink = next
  view:
    column background-color=ink:
      button "Change" press=set("#123", "{word}")
      button "Reset" press=set("AccentColor", "reset")
"##
        );
        let plan = contract::compile(&source).unwrap();
        let links = exact_core_link::emit_android(&plan).unwrap();
        assert!(links.contains("PaintField::Background, "), "{word}");
        assert!(links.contains("parse_scalar_open_with::<true>"), "{word}");
    }
}

#[test]
fn android_carets_use_the_platform_colour_fallback_without_a_palette() {
    let platform = "-exact-platform-color(ios systemMintColor, #123456)";
    for caret in ["ink".to_owned(), format!("\"{platform}\"")] {
        let source = format!(
            r#"component App:
  state ink = "{platform}"
  action set(next: string):
    ink = next
  view:
    input aria-label="Name" caret-color={caret}
"#
        );
        let plan = contract::compile(&source).unwrap();
        assert!(!exact_core_link::plan_uses_android_palette(&plan));
        let links = exact_core_link::emit_android(&plan).unwrap();
        let pair = [0x123456ff_u32; 2];
        assert!(
            links.contains(&format!("caret_color(Some({pair:?}))")),
            "{caret}"
        );
    }
}

#[test]
fn android_links_tint_roles_without_the_open_srgb_parser() {
    for property in ["accent-color", "-exact-tint-color", "-exact-glass-tint"] {
        let source = format!(
            r##"component App:
  state ink = "#123456"
  action set(next: string):
    ink = next
  view:
    column {property}=ink:
      button "Reset" press=set("AccentColor")
"##
        );
        let plan = contract::compile(&source).unwrap();
        let links = exact_core_link::emit_android(&plan).unwrap();
        assert!(links.contains("Some(\"AccentColor\")"), "{property}");
        assert!(
            links.contains("parse_scalar_open_with::<false>"),
            "{property}"
        );
    }
}

#[test]
fn a_shared_mac_colour_has_one_reader_for_both_expressions() {
    let plan = contract::compile(
        r#"component App:
  state on = true
  view:
    column:
      text "Green" color=(on ? "-exact-system-green" : "blue")
      svg width=20 height=20 color=(on ? "-exact-system-green" : "AccentColor"):
        rect width=20 height=20 fill="currentColor"
"#,
    )
    .unwrap();
    let links = exact_core_link::emit_appkit(&plan, false, false, true, true).unwrap();
    let mut arms = links.lines().filter(|s| s.contains("-exact-system-green"));
    assert!(arms.next().unwrap().contains("ColorRole(34)"));
    assert!(arms.next().is_none());
}

/// A product takes a platform colour wherever a design can give one: a token, one mode of a
/// token, and a colour role.
#[test]
fn a_platform_colour_of_a_design_links() {
    let dir = std::env::temp_dir().join(format!("exact-platform-colour-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let app = dir.join("app.contract");
    let platform = "-exact-platform-color(ios systemTealColor, web var(--ink), #30b0c7)";
    for (token, before) in [
        ("ink", ""),
        ("ink", "#336699\n    when tone=loud: "),
        ("Field", ""),
        ("AccentColor", ""),
    ] {
        let theme = format!("{token} = {before}{platform}");
        let design = format!("forma t\n\naxes\n  tone = calm | loud\n\ntheme\n  {theme}\n");
        std::fs::write(dir.join("app.forma"), design).unwrap();
        for node in [
            "box width=8 height=8 background-color=\"INK\"",
            "box width=8 height=8 border=\"1px solid INK\"",
            "text \"Label\" color=\"INK\"",
            "text \"Label\" text-decoration-line=\"underline\" text-decoration-color=\"INK\"",
            "canvas surface=board(a=color(\"INK\")) width=8 height=8",
            "box width=8 height=8 background-image=\"linear-gradient(INK, #000000)\"",
        ] {
            // No product links a gradient of `AccentColor`, whatever colour the design gives it.
            if token == "AccentColor" && node.contains("gradient") {
                continue;
            }
            let node = node.replace("INK", token);
            let source = format!("component App:\n  view:\n    column:\n      {node}\n");
            std::fs::write(&app, source).unwrap();
            let plan = contract::compile_path(&app).unwrap();
            for links in [
                exact_core_link::emit_uikit(&plan, false, false, true, true),
                exact_core_link::emit_appkit(&plan, false, false, true, true),
                exact_core_link::emit_android(&plan),
            ] {
                links.unwrap_or_else(|why| panic!("{theme}\n{node}: {why}"));
            }
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn platform_paint_keeps_names_apart_even_when_the_fallbacks_match() {
    let source = r#"theme:
  dot="-exact-platform-color(ios systemTealColor, macos systemTealColor, #ff00ff)"
  line="-exact-platform-color(ios systemOrangeColor, macos systemOrangeColor, #ff00ff)"
component Board:
  state swap = false
  view:
    column color=(swap ? "dot" : "line"):
      text "Inherited"
      text "Direct" color="-exact-platform-color(ios tintColor, macos controlAccentColor, #ff00ff)"
      box height=20 background-color=(swap ? "line" : "dot")
      box height=20 background-color="-exact-platform-color(ios systemTealColor, macos systemTealColor, #ff00ff)"
"#;
    let plan = contract::compile(source).unwrap();
    for links in [
        exact_core_link::emit_uikit(&plan, false, false, true, true),
        exact_core_link::emit_appkit(&plan, false, false, true, true),
    ] {
        let links = links.unwrap();
        for reader in ["PlatformColor(", "platform_background("] {
            let ids: std::collections::BTreeSet<_> = links
                .split(reader)
                .skip(1)
                .map(|tail| tail.split_once(',').unwrap().0)
                .collect();
            assert!(ids.len() >= 2, "{reader} {ids:?}");
        }
    }
    let android = exact_core_link::emit_android(&plan).unwrap();
    assert!(!android.contains("PlatformColor("));
    assert!(!android.contains("platform_background("));
}

#[test]
fn platform_lines_and_stops_keep_their_own_colours() {
    let source = r##"theme:
  dot="-exact-platform-color(ios systemTealColor, macos systemTealColor, #ff00ff)"
  edge="-exact-platform-color(ios systemOrangeColor, macos systemOrangeColor, #00ff00)"
component Board:
  view:
    column:
      text "Board" text-decoration-line="underline" text-decoration-color="edge"
      box height=40 background-image="linear-gradient(dot, transparent, edge)"
"##;
    let plan = contract::compile(source).unwrap();
    for links in [
        exact_core_link::emit_uikit(&plan, false, false, true, true),
        exact_core_link::emit_appkit(&plan, false, false, true, true),
    ] {
        let links = links.unwrap();
        assert!(links.contains("PlatformColor("), "missing line colour");
        assert!(
            links.contains("platform_stops("),
            "missing gradient colours"
        );
    }
    let android = exact_core_link::emit_android(&plan).unwrap();
    assert!(!android.contains("PlatformColor("));
    assert!(!android.contains("platform_stops("));
    let dot = 0xff00ffffu32;
    let edge = 0x00ff00ffu32;
    assert!(android.contains(&format!("ColorPair([{edge}, {edge}])")));
    assert!(android.contains(&format!("[0, {dot}]")));
    assert!(android.contains(&format!("[{}, {edge}]", 1f32.to_bits())));
}

/// The condition does not change which colours can arrive.
#[test]
fn ios_links_a_shape_colour_chosen_by_the_length_of_a_text() {
    for paint in ["fill", "stroke"] {
        for condition in [
            "run.length > 3",
            "run.trim().isEmpty()",
            "run.includes(\"R\")",
        ] {
            let plan = contract::compile(&format!(
                r##"component App:
  view:
    column:
      for run in ["R", "RSTA"] key=run:
        svg viewBox="0 0 92 92" width=90 height=90:
          rect width=92 height=92 {paint}=({condition} ? "#24377b" : "#493986")
"##
            ))
            .unwrap();
            let missing = Default::default();
            let gaps = exact_core_link::unlinked_uikit_paint(&plan, &missing);
            assert_eq!(gaps.count(), 0, "{paint} by {condition}");
        }
    }
}
