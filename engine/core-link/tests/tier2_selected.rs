//! Per-plan Tier-2 driver selection and shared Tier-2 promotion checks (`LLP 1236.000` D1).

#[path = "tier2_selected/math_table.rs"]
mod math_table;

#[test]
fn android_selects_layout_pan_only_for_a_plan_with_a_listener() {
    use std::io::Write;
    struct PlanFile(std::path::PathBuf);
    impl Drop for PlanFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let name = format!("android-pan-{}-{stamp}.plan", std::process::id());
    for (body, expected) in [
        ("text \"Hello\"", "0"),
        ("view touch-action=\"pan-y\"", "0"),
        ("view pan=moveBy", "1"),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state x = 0
  action moveBy(dx: number, dy: number):
    x = x + dx
  view:
    {body}
"#
        ))
        .unwrap();
        let path = std::env::temp_dir().join(&name);
        let mut file = std::fs::File::create_new(&path).unwrap();
        let scratch = PlanFile(path);
        file.write_all(&plan.encode()).unwrap();
        drop(file);
        let run = std::process::Command::new(env!("CARGO_BIN_EXE_exact-core-link"))
            .arg("--has-pan")
            .arg(&scratch.0)
            .output()
            .unwrap();
        assert!(run.status.success(), "{run:?}");
        assert_eq!(
            String::from_utf8(run.stdout).unwrap().trim(),
            expected,
            "{body}"
        );
    }
}

#[test]
fn rotation_keeps_its_presenter_across_tiers_and_development_builds() {
    use exact_core_link as link;
    use exact_core_plan::AdmissionHost;

    let canvas =
        cfg!(exact_native) && AdmissionHost::CURRENT.presenter() == AdmissionHost::AndroidCanvas;
    for (angle, planar) in [("45deg", true), ("x 45deg", false)] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    text \"Arrow\" rotate=\"{angle}\"\n"
        ))
        .unwrap();
        for (images, tier2, release) in [
            (false, false, link::emit(&plan)),
            (true, false, link::emit_images(&plan)),
            (false, true, link::emit_tier2(&plan)),
            (true, true, link::emit_images_tier2(&plan)),
        ] {
            let dev = link::emit_module_development(&plan, images, tier2);
            assert_eq!(release.is_ok(), canvas && planar, "{release:?}");
            assert_eq!(
                dev.is_ok(),
                release.is_ok(),
                "{angle} {images} {tier2} {dev:?}"
            );
            assert!(link::emit_uikit_development(&plan, images, tier2, true, false).is_ok());
            let mac = link::emit_appkit_development(&plan, images, tier2, true, false);
            assert_eq!(mac.is_ok(), planar, "{mac:?}");
        }
    }
}

#[test]
fn emit_tier2_selects_per_plan_solver_driver_and_shared_predicate_matches() {
    // Block-only Tier-2 plan must select `driver_block_tier2` (NOT `driver_all_tier2`).
    let block_tier2 = contract::compile(
        "component App\n  view\n    text \"Balanced headline\" text-wrap=\"balance\"\n",
    )
    .unwrap();
    assert!(exact_core_link::needs_tier2_text(&block_tier2));
    // Android asks several questions of the same plan. Keep their order and the promotion reason.
    let dir = std::env::temp_dir().join(format!("exact-core-tier2-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("app.plan");
    std::fs::write(&path, block_tier2.encode()).unwrap();
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_exact-core-link"))
        .args([
            "--has-images",
            "--tier2-text",
            "--has-markdown",
            "--has-video",
            "--has-list-placement",
        ])
        .arg(&path)
        .output()
        .unwrap();
    let reader = contract::compile(
        r#"component App:
  state plain = true
  view:
    text "Water **level**" markup=(plain ? "none" : "markdown")
"#,
    )
    .unwrap();
    std::fs::write(&path, reader.encode()).unwrap();
    let markup = std::process::Command::new(env!("CARGO_BIN_EXE_exact-core-link"))
        .args(["--tier2-text", "--has-markdown"])
        .arg(&path)
        .output()
        .unwrap();
    let chat = contract::compile(include_str!(
        "../../../android/hybrid/tests/fixtures/list-placement/app.contract"
    ))
    .unwrap();
    std::fs::write(&path, chat.encode()).unwrap();
    let placement = std::process::Command::new(env!("CARGO_BIN_EXE_exact-core-link"))
        .arg("--has-list-placement")
        .arg(&path)
        .output()
        .unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    assert!(placement.status.success(), "{placement:?}");
    assert_eq!(placement.stdout, b"1\n");
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"0 1 0 0 0\n");
    assert!(markup.status.success(), "{markup:?}");
    assert_eq!(markup.stdout, b"0 1\n");
    assert!(String::from_utf8(result.stderr)
        .unwrap()
        .contains("balance"));

    let block_links = exact_core_link::emit_tier2(&block_tier2).unwrap();
    assert!(
        block_links.contains("exact_core_layout::driver_block_tier2"),
        "{block_links}"
    );
    assert!(
        !block_links.contains("driver_all_tier2"),
        "block-only Tier-2 plan must not link flex/grid/buttons: {block_links}"
    );
    assert!(
        block_links.contains("exact_core_layout::with_typography"),
        "text-wrap: balance selects typography link: {block_links}"
    );

    // Grid Tier-2 plan selects `driver_grid_tier2` + `templates::install(driver, rows)` (no factory!).
    let grid_tier2 = contract::compile(
        "component App\n  view\n    view display=\"grid\" grid-template-columns=\"120px 1fr\"\n      text \"Left\" text-wrap=\"balance\"\n      text \"Right\"\n",
    )
    .unwrap();
    assert!(exact_core_link::needs_tier2_text(&grid_tier2));
    let grid_links = exact_core_link::emit_tier2(&grid_tier2).unwrap();
    assert!(
        grid_links.contains("exact_core_layout::driver_grid_tier2"),
        "{grid_links}"
    );
    assert!(
        grid_links.contains("configure: |p, driver|"),
        "{grid_links}"
    );
    assert!(
        grid_links.contains("templates::install(driver, rows)"),
        "{grid_links}"
    );

    // Bound `text-wrap=(bal ? "balance" : "auto")` compiles, admits, and emits cleanly.
    let bound_wrap = contract::compile(
        "component App\n  state bal = true\n  view\n    text \"Headline\" text-wrap=(bal ? \"balance\" : \"auto\")\n",
    )
    .unwrap();
    assert!(exact_core_link::needs_tier2_text(&bound_wrap));
    let bound_links = exact_core_link::emit_tier2(&bound_wrap).unwrap();
    assert!(bound_links.contains("driver_block_tier2"), "{bound_links}");
    assert!(bound_links.contains("Keyword(1)"), "{bound_links}");
    assert!(bound_links.contains("Keyword(0)"), "{bound_links}");

    let plain = contract::compile("component App\n  view\n    text \"hello\"\n").unwrap();
    assert!(!exact_core_link::needs_tier2_text(&plain));
    let plain_links = exact_core_link::emit(&plain).unwrap();
    assert!(plain_links.contains("driver_text_root"), "{plain_links}");
    assert!(!plain_links.contains("driver_block"));
    assert!(exact_core_link::emit_tier2(&plain)
        .unwrap()
        .contains("driver_block_tier2"));
    assert!(!plain_links.contains("_tier2"));

    // Stateful mount installs the text after creating the box.
    let state =
        contract::compile("component App:\n  state n = 1\n  view:\n    text \"Hi\"\n").unwrap();
    assert!(exact_core_link::emit(&state)
        .unwrap()
        .contains("driver_block_without_inline"));
}

#[test]
fn generated_product_emits_immutable_math_table_matching_dynamic_resolve_and_omits_for_hello() {
    use exact_core_layout::math::{eval_table, CalcValue, LengthValue, MathTable};
    use exact_core_plan::{Declaration, StyleValue};

    // P9: hello must emit zero math table and zero `with_math` / `eval_table` references.
    let hello = contract::compile("component App\n  view\n    text \"hello\"\n").unwrap();
    let hello_links = exact_core_link::emit(&hello).unwrap();
    assert!(
        !hello_links.contains("MATH_TABLE") && !hello_links.contains("eval_table"),
        "hello must link zero math table code: {hello_links}"
    );

    // Plan authoring CSS math functions (`min()`, `clamp()`, viewport units, safe-area `env()`).
    let plan = contract::compile(
        "component App\n  view\n    view width=\"min(100px, 50vw)\" padding-left=\"clamp(8px, 4vw, 24px)\" margin-top=\"max(12px, 2vh)\" min-width=\"calc(50% - 10px + 2vw)\"\n      text \"Math\"\n",
    )
    .unwrap();
    let emitted = exact_core_link::emit(&plan).unwrap();
    assert!(
        emitted.contains("math: Some(|d|")
            && emitted.contains("MATH_TABLE")
            && emitted.contains("exact_core_layout::math::eval_table(MATH_TABLE"),
        "generated product must emit static MathTable resolver: {emitted}"
    );
    assert!(
        emitted.contains("Set(Math(1))")
            && emitted.contains("Set(Math(2))")
            && emitted.contains("Set(Math(3))")
            && emitted.contains("Set(Math(4))"),
        "math expressions must be re-indexed densely 1..=k: {emitted}"
    );

    // Collect the dynamic StyleValue::Math IDs for each binding and build the static table.
    let mut dynamic_ids = Vec::new();
    for b in plan.bindings.iter() {
        if b.kind != exact_plan::BindingKind::Style {
            continue;
        }
        let Some(v) = exact_core_plan::literal_value(&plan, &b) else {
            continue;
        };
        if let Some(Declaration::Set(StyleValue::Math(id))) =
            exact_core_link::parse_style(&plan, &b, &v)
        {
            if !dynamic_ids.contains(&id) {
                dynamic_ids.push(id);
            }
        }
    }
    assert_eq!(
        dynamic_ids.len(),
        4,
        "expected 4 distinct math expressions in test plan"
    );

    let (roots, ops) =
        exact_core_link::build_math_table(&dynamic_ids).expect("lower all math expressions");
    let roots_static: &'static [u16] = Box::leak(roots.into_boxed_slice());
    let ops_static: &'static [exact_core_layout::math::MathOp] = Box::leak(ops.into_boxed_slice());
    let table = MathTable {
        roots: roots_static,
        ops: ops_static,
    };

    // Exact parity against dynamic `exact_core_link::resolve_math` across multiple viewports,
    // safe-area insets, and signed/unsigned modes.
    let viewports = [
        [120.0, 400.0],
        [320.0, 640.0],
        [800.0, 900.0],
        [1440.0, 900.0],
    ];
    let safe_areas = [[0.0, 0.0, 0.0, 0.0], [47.0, 0.0, 34.0, 0.0]];
    for (idx, &dyn_id) in dynamic_ids.iter().enumerate() {
        let local_id = (idx + 1) as u32;
        for vp in viewports {
            for safe in safe_areas {
                let env = exact_core::layout_seam::LayoutEnv {
                    safe_area: safe,
                    viewport: vp,
                    ..Default::default()
                };
                for signed in [false, true] {
                    let mut dyn_calcs: Vec<CalcValue> = Vec::new();
                    let mut static_calcs: Vec<CalcValue> = Vec::new();
                    let dyn_val = exact_core_link::resolve_math(dyn_id, &env, signed, &mut |c| {
                        let id = exact_core_layout::math::CalcId(dyn_calcs.len() as u32);
                        dyn_calcs.push(c);
                        id
                    });
                    let static_val = eval_table(&table, local_id, &env, signed, &mut |c| {
                        let id = exact_core_layout::math::CalcId(static_calcs.len() as u32);
                        static_calcs.push(c);
                        id
                    });
                    assert_eq!(
                        static_val, dyn_val,
                        "mismatch for expr #{local_id} (dyn={dyn_id}) vp={vp:?} safe={safe:?} signed={signed}"
                    );
                    assert_eq!(
                        static_calcs, dyn_calcs,
                        "interned CalcValue mismatch for expr #{local_id} vp={vp:?}"
                    );
                    // Spot check concrete values on first two expressions:
                    if local_id == 1 && !signed {
                        // min(100px, 50vw)
                        let expected = 100.0f32.min(vp[0] * 0.5);
                        assert_eq!(static_val, Some(LengthValue::Px(expected)));
                    }
                    if local_id == 2 && !signed {
                        // clamp(8px, 4vw, 24px) — evaluated in f64 then narrowed to f32
                        let expected = (f64::from(vp[0]) * 4.0 / 100.0).clamp(8.0, 24.0) as f32;
                        assert_eq!(static_val, Some(LengthValue::Px(expected)));
                    }
                }
            }
        }
    }

    // Seeded W1 refusal: out-of-range id returns None rather than panicking.
    let zero_env = exact_core::layout_seam::LayoutEnv {
        viewport: [320.0, 640.0],
        ..Default::default()
    };
    let mut unused = Vec::new();
    assert_eq!(
        eval_table(&table, 0, &zero_env, false, &mut |c| {
            let id = exact_core_layout::math::CalcId(unused.len() as u32);
            unused.push(c);
            id
        }),
        None
    );
    assert_eq!(
        eval_table(&table, 99, &zero_env, false, &mut |c| {
            let id = exact_core_layout::math::CalcId(unused.len() as u32);
            unused.push(c);
            id
        }),
        None
    );
}

#[test]
fn window_and_screen_operands_keep_their_source_and_edge() {
    let plan = contract::compile(
        r#"
component App
  view
    view height="var(--exact-window-content-safe-area-inset-top, 1px)" width="calc(2px + var(--exact-screen-safe-area-inset-left, 9px))"
"#,
    )
    .unwrap();
    let decoded = exact_plan::Plan::decode(&plan.encode()).unwrap();
    let emitted = exact_core_link::emit(&decoded).unwrap();
    assert!(emitted.contains("Op::WindowInset(false, 0, Some("));
    assert!(emitted.contains("Op::WindowInset(true, 3, Some("));
    assert!(emitted.contains("enable_insets"));
    assert!(!emitted.contains("Op::LocalInset("));
}

#[test]
fn defined_document_insets_keep_live_operands_with_fallbacks() {
    let plan = contract::compile(
        r#"
component App
  view
    view padding-right="env(-exact-readable-content-corners-inset-right, 9px)" padding-top="max(2px, env(safe-area-inset-top, 7px))"
      text "Insets"
"#,
    )
    .unwrap();
    let emitted = exact_core_link::emit(&plan).unwrap();
    assert!(emitted.contains("Op::Region(4, 1)"));
    assert!(emitted.contains("Op::EnvInset(0)"));
    assert!(emitted.contains("enable_insets"));
}

#[test]
fn absent_segment_still_substitutes_its_own_fallback() {
    use exact_core::layout_seam::LayoutEnv;
    use exact_core_layout::math::LengthValue;
    use exact_core_plan::{Declaration, StyleValue};

    let plan = contract::compile(
        r#"
component App
  view
    view width="calc(env(safe-area-inset-left, 9px) + env(viewport-segment-width 1 0, 17px))"
"#,
    )
    .unwrap();
    let id = plan
        .bindings
        .iter()
        .find_map(|b| {
            let value = exact_core_plan::literal_value(&plan, &b)?;
            match exact_core_link::parse_style(&plan, &b, &value)? {
                Declaration::Set(StyleValue::Math(id)) => Some(id),
                _ => None,
            }
        })
        .unwrap();
    assert_eq!(
        exact_core_link::resolve_math(id, &LayoutEnv::default(), false, &mut |_| unreachable!()),
        Some(LengthValue::Px(17.0))
    );
}

#[test]
fn local_insets_have_their_own_static_math_operand() {
    let plan = contract::compile(
        r#"
component App
  view
    view padding-top="calc(var(--exact-safe-area-inset-top, 1px) + 4px)" padding-bottom="max(var(--exact-safe-area-inset-top), var(--exact-keyboard-inset-bottom, 7px))"
      text "Local"
"#,
    )
    .unwrap();
    let emitted = exact_core_link::emit(&plan).unwrap();
    assert!(emitted.contains("Op::LocalInset(0)"));
    assert!(emitted.contains("Op::KeyboardBottom"));
    assert!(!emitted.contains("Op::LocalInset(1)"));
    assert!(!emitted.contains("Op::EnvInset(0)"));
}

#[test]
fn keyboard_and_all_four_local_edges_emit_separate_operands() {
    let plan = contract::compile(r#"
component App
  view
    view padding-top="calc(env(safe-area-inset-top) + var(--exact-safe-area-inset-top, 9px) + var(--exact-safe-area-inset-right) * 2 + var(--exact-safe-area-inset-bottom) * 3 + var(--exact-safe-area-inset-left) * 4 + max(1px, var(--exact-keyboard-inset-bottom, 7px)))"
      text "Insets"
"#).unwrap();
    let emitted = exact_core_link::emit(&plan).unwrap();
    for edge in 0..4 {
        assert!(emitted.contains(&format!("Op::LocalInset({edge})")));
    }
    assert!(emitted.contains("Op::KeyboardBottom"));
}

#[test]
fn container_units_stay_distinct_from_window_and_insets() {
    let plan = contract::compile(
        r#"
component App
  view
    column width="calc(10cqw + 5vw)" height="calc(50cqh - env(safe-area-inset-top) / 2)"
      column height="clamp(10cqmin, 20cqb, 50cqmax)"
"#,
    )
    .unwrap();
    let emitted = exact_core_link::emit(&plan).unwrap();
    for term in [
        "Op::Container(Axis::Height",
        "Op::Container(Axis::Width",
        "Op::Container(Axis::Min",
        "Op::Container(Axis::Max",
        "Op::ViewportF64(Axis::Width",
        "Op::EnvInset(0)",
    ] {
        assert!(emitted.contains(term), "{term}");
    }
}

#[test]
fn symbol_palette_requires_a_resolved_role_override() {
    use exact_core_plan::Declaration;
    use exact_kernel_style::{style::roles, StyleId};
    use exact_plan::{builder::PlanBuilder, BindingKind, BindingsRow, Code, Value};
    let role = roles::role("-exact-system-indigo").unwrap();
    let color = |override_value: Option<(&str, &[&str])>| {
        let mut b = PlanBuilder::new(0, 0);
        if let Some((value, slices)) = override_value {
            b.theme_token(
                "brand.ink",
                roles::role_of(role).unwrap().name,
                value,
                0,
                slices,
            );
        }
        let plan = b.finish().unwrap();
        let binding = BindingsRow {
            kind: BindingKind::Style,
            id: StyleId::SymbolPalette as u16,
            expr: Code { offset: 0, len: 0 },
            written: true,
        };
        let value = Value::str("white -exact-system-indigo");
        exact_core_link::parse_style(&plan, &binding, &value).map(|decl| {
            let Declaration::Palette(colors) = decl else {
                panic!("expected palette")
            };
            colors[1]
        })
    };
    assert_eq!(color(None).unwrap()[2], u32::from(role) + 1);
    assert_eq!(
        color(Some(("#112233", &[]))),
        Some([0x112233ff, 0x112233ff, 0])
    );
    assert_eq!(color(Some(("#112233", &["#112233", "#445566"]))), None);
}

#[test]
fn open_grouped_padding_keeps_its_literal_safe_area_alternative() {
    for class in ["custom ? Sum : Tint", "!custom ? Tint : Sum"] {
        let source = format!(
            r#"
style Tint:
  listStyle="inset-grouped"
style Sum = Tint with:
  padding=(6 + 6)
component App:
  state custom = false
  view:
    main viewport-fit="cover":
      list class=({class}) width="100%":
        section:
          row:
            text "Mount Fuji"
          footer:
            text "Peaks"
"#
        );
        let emitted = exact_core_link::emit(&contract::compile(&source).unwrap()).unwrap();
        assert!(emitted.contains(r#"Web) if !b.written && v.as_str() == Some("-exact-grouped-section-top-first") => Some(Set(ControllerMargin("#));
        for (column, answer) in [
            ("Ios", "ControllerMargin(1024)"),
            ("Mac", "ControllerMargin(1280)"),
            ("Web", "ControllerMargin(1024)"),
        ] {
            let arm = format!(
                r#"{column}) if !b.written && v.as_str() == Some("-exact-grouped-card-inset") => Some(Set({answer}))"#
            );
            assert_eq!(emitted.matches(&arm).count(), 2, "{arm}");
        }
        for (column, answer) in [
            ("Ios", "ControllerPadding(1024, 1280)"),
            ("Mac", "Length(1920)"),
            ("Web", "Length(2048)"),
        ] {
            let arm = format!(
                r#"{column}) if !b.written && v.as_str() == Some("-exact-grouped-label-inset") => Some(Set({answer}))"#
            );
            assert_eq!(emitted.matches(&arm).count(), 2, "{arm}");
        }
        assert!(emitted.contains("Op::LocalInset(1)") && emitted.contains("Op::LocalInset(3)"));
        assert!(emitted.contains("insets: Some(") && emitted.contains("parse_scalar_open"));
        let contained = source.replace("viewport-fit=\"cover\"", "");
        let other = exact_core_link::emit(&contract::compile(&contained).unwrap()).unwrap();
        assert!(other.contains("math: None, insets: None"));
    }
}

#[test]
fn open_grouped_padding_ignores_a_string_used_only_in_the_guard() {
    let source = r#"
component App:
  state name = "default"
  view:
    main viewport-fit="cover":
      list listStyle="inset-grouped" padding-right=(name == "var(--exact-safe-area-inset-right, 0px)" ? (6 + 6) : 8) padding-left=0:
        section:
          row:
            text "Mount Fuji"
"#;
    let emitted = exact_core_link::emit(&contract::compile(source).unwrap()).unwrap();
    assert!(!emitted.contains("Op::LocalInset"));
    assert!(emitted.contains("math: None, insets: None"));
}

#[test]
fn inline_paragraphs_select_android_spans_without_promoting_plain_text() {
    let plain = contract::compile("component App\n  view\n    text \"Hello\"\n").unwrap();
    let styled = contract::compile(
        "component App\n  view\n    text\n      text \"Hello \"\n      strong \"world\"\n",
    )
    .unwrap();
    assert!(!exact_core_link::plan_uses_paragraphs(&plain));
    assert!(!exact_core_link::plan_uses_android_typography(&plain));
    assert!(exact_core_link::plan_uses_paragraphs(&styled));
    assert!(exact_core_link::plan_uses_android_typography(&styled));
    assert!(!exact_core_link::plan_needs_tier2_text(&styled));
}

#[test]
fn only_regions_in_paragraphs_select_inline_admission() {
    use exact_core_plan::{regions_with, Links};
    let source = include_str!("fixtures/products/branch.contract");
    let ordinary = contract::compile(source).unwrap();
    let inline = contract::compile(&source.replace("    view:", "    text:")).unwrap();
    for (plan, selected) in [(&ordinary, false), (&inline, true)] {
        let emitted = exact_core_link::emit(plan).unwrap();
        assert_eq!(emitted.contains(".with_paragraphs"), selected);
        let links = Links {
            regions: Some(regions_with::<0>()),
            ..exact_core_link::DYNAMIC
        };
        let missing = links.admit(plan).unwrap().missing;
        assert_eq!(
            missing.contains_key("regions.container"),
            selected,
            "{missing:?}"
        );
    }
}

#[test]
fn local_region_variables_keep_their_edge_and_owner() {
    let source = r#"
component App
  view
    column padding-top="calc(var(--exact-safe-area-corners-inset-top, 0px) + 24px)" padding-left="max(16px, var(--exact-layout-margins-inset-left))"
      text "Drawer"
"#;
    let emit = |src: &str| exact_core_link::emit(&contract::compile(src).unwrap()).unwrap();
    let reads =
        |s: &str| s.contains("Op::LocalRegion(0, 0)") && s.contains("Op::LocalRegion(1, 3)");
    assert!(reads(&emit(source)));
    for mutant in [
        source.replace(
            "var(--exact-safe-area-corners-inset-top, 0px)",
            "env(-exact-safe-area-corners-inset-top)",
        ),
        source.replace("layout-margins-inset-left", "layout-margins-inset-right"),
    ] {
        assert!(!reads(&emit(&mutant)));
    }
    assert!(contract::compile(&source.replace("inset-left", "inset-leading")).is_err());
}

#[test]
fn only_a_returned_font_calculation_links_the_pixel_input() {
    for (size, needed) in [
        ("`calc(50% - ${n}px)`", true),
        ("`max(${n}px, 0px)`", true),
        ("n", false),
        ("`${n}px`", false),
        ("`min(1rem, ${n}px)` == label ? n : 16", false),
    ] {
        let source = format!(
            r#"component App:
  state n = 2
  state label = ""
  view:
    text "Today" font-size=({size})
"#
        );
        let plan = contract::compile(&source).unwrap();
        let links = exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap();
        assert_eq!(links.contains("Op::InputPx"), needed, "{size}");
        assert_eq!(links.contains("font_math: Some("), needed, "{size}");
    }
}

#[test]
fn pull_offset_preserves_the_selected_container_and_window_math() {
    let plan = contract::compile(
        r#"
component App
  state pull = 0
  view
    column height=`calc(50cqh - env(safe-area-inset-top) / 2 + ${pull}px)`
"#,
    )
    .unwrap();
    let links = exact_core_link::emit_tier2(&plan).unwrap();
    assert!(links.contains("baked: None"), "{links}");
    assert!(
        links.contains("Container(") && links.contains("MathPx("),
        "{links}"
    );
}

#[test]
fn physical_edges_select_only_returned_window_and_local_calculations() {
    let plan = contract::compile(
        r#"
fn header(gap: number) -> string = `max(${gap}px, var(--exact-safe-area-inset-top, 0px))`
component App:
  state gap = 16
  state label = ""
  view:
    view position="absolute" right=`min(${gap}px, env(safe-area-inset-right))` bottom=header(gap) top=(`calc(env(safe-area-inset-bottom) + ${gap}px)` == label ? gap : 0)
"#,
    ).unwrap();
    let links = exact_core_link::emit_tier2(&plan).unwrap();
    assert!(
        links.contains("Op::Min(") && links.contains("Op::Max("),
        "{links}"
    );
    assert!(
        links.contains("Op::LocalInset(0)") && links.contains("Op::EnvInset(1)"),
        "{links}"
    );
    assert_eq!(links.matches("Op::InputPx").count(), 2);
    assert!(!links.contains("Op::EnvInset(2)"));
}

#[test]
fn native_products_refuse_a_partial_position_calculation() {
    let source = r#"
component App:
  state gap = 12
  state suffix = ""
  action pad:
    suffix = suffix + " "
  view:
    view position="absolute" top=`calc(env(safe-area-inset-top) + ${gap}px)${suffix}`:
      button "Pad" press=pad
"#;
    let plan = contract::compile(source).unwrap();
    for result in [
        exact_core_link::emit_tier2(&plan),
        exact_core_link::emit_android(&plan),
        exact_core_link::emit_uikit(&plan, false, false, true, false),
        exact_core_link::emit_appkit(&plan, false, false, true, false),
    ] {
        let problem = result.unwrap_err();
        assert!(
            problem.contains("top")
                && problem.contains("calc()")
                && problem.contains("one live number")
        );
    }
}

#[test]
fn pull_offset_accepts_one_finite_css_number_only() {
    let term = |text: &str| {
        exact_core_plan::math_px(&exact_plan::Value::str(text), "calc(50cqh - ", "px)")
            .map(f64::from_le_bytes)
    };
    assert_eq!(term("calc(50cqh - 0px)").map(f64::to_bits), Some(0));
    assert_eq!(term("calc(50cqh - -0px)").map(f64::to_bits), Some(0));
    assert_eq!(term("calc(50cqh - -.125px)"), Some(-0.125));
    assert_eq!(term("calc(50cqh - 1.234567891e1px)"), Some(12.34567891));
    for invalid in ["1.", "NaN", "inf", "1e500", "", "1px + 2", " 12", "1e"] {
        assert_eq!(term(&format!("calc(50cqh - {invalid}px)")), None);
    }
    assert_eq!(term("calc(50cqw - 2px)"), None);
    assert_eq!(term("calc(50cqh - 2em)"), None);
}

#[test]
fn grid_minimum_from_a_numeric_prop_links_each_static_use() {
    let plan = contract::compile(
        r#"
component App
  view
    column
      Cards(min=160)
      Cards(min=140.5)

component Cards
  props
    min: number
  view
    view display="grid" grid-template-columns=`repeat(auto-fill, minmax(${min}px, 1fr))` gap=14
      column width=40 height=32
"#,
    )
    .unwrap();
    let mut words = vec![];
    for b in plan.bindings.iter().filter(|b| {
        b.kind == exact_plan::BindingKind::Style
            && b.id == exact_kernel_style::StyleId::GridTemplateColumns as u16
    }) {
        words.extend(exact_core_plan::grid_templates::<true>(&plan, &b).map(|(_, word)| word));
    }
    words.sort();
    assert_eq!(
        words,
        [
            "repeat(auto-fill, minmax(140.5px, 1fr))",
            "repeat(auto-fill, minmax(160px, 1fr))"
        ]
    );
    let links = exact_core_link::emit(&plan).unwrap();
    assert!(links.contains("AutoFill("));
}

#[test]
fn item_alignment_shares_center_but_only_align_self_allows_auto() {
    use exact_core::style_ir::{
        literal::{value, Literal},
        StylePropId as P, StyleValue as V,
    };
    assert_eq!(
        value(P::ALIGN_SELF, Literal::Str("auto")),
        Some(V::Keyword(0))
    );
    assert_eq!(value(P::JUSTIFY_ITEMS, Literal::Str("auto")), None);
    assert_eq!(
        value(P::JUSTIFY_ITEMS, Literal::Str("center")),
        Some(V::Keyword(4))
    );
    // Only a position is `safe` or `unsafe`.
    for property in [
        P::JUSTIFY,
        P::ALIGN_CONTENT,
        P::ALIGN,
        P::ALIGN_SELF,
        P::JUSTIFY_ITEMS,
    ] {
        for word in ["safe", "unsafe"] {
            for position in ["start", "center", "end", "flex-start", "flex-end"] {
                let read = value(property, Literal::Str(&format!("{word} {position}")));
                assert!(read.is_some(), "{word} {position}");
            }
            for other in ["normal", "stretch", "baseline", "space-between", "auto", ""] {
                let read = value(property, Literal::Str(&format!("{word} {other}")));
                assert_eq!(read, None, "{word} {other}");
            }
        }
    }
    assert!(!P::JUSTIFY_ITEMS.scroll_spacing());
    assert!(!P::JUSTIFY_ITEMS.scroll_margin());
}

#[test]
fn static_links_keep_constant_box_templates_from_helpers() {
    let p = contract::compile(r#"fn gapSize(lo: number, hi: number) -> string = `clamp(${lo}px, calc(100vh - 16rem - 160px), ${hi}px)`
component App:
  state width = 12
  view:
    column width="100%" height="100%":
      text "First" margin-top=gapSize(8, 20)
      text "Second" margin-top=gapSize(12, 40)
      text "Live" margin-top=gapSize(width, 48)
"#).unwrap();
    for links in [exact_core_link::emit(&p), exact_core_link::emit_tier2(&p)] {
        let links = links.unwrap();
        assert!(
            links.contains("MATH_TABLE"),
            "the scalar parser cannot read a clamp"
        );
        for expected in [
            "clamp(8px, calc(100vh - 16rem - 160px), 20px)",
            "clamp(12px, calc(100vh - 16rem - 160px), 40px)",
        ] {
            assert!(links.contains(expected), "missing {expected}");
        }
        assert!(!links.contains("clamp(12px, calc(100vh - 16rem - 160px), 48px)"));
    }
}

#[test]
fn open_line_height_tracks_pixels_factors_and_inherited_values() {
    use exact_core_plan::{
        Declaration::{Clear, Invalid, Set},
        StyleValue::{Auto, Em, Factor, Length, Rem},
    };
    use exact_plan::Value;
    let plan = contract::compile(
        r#"component App:
  state height = 36
  view:
    text "A" line-height=`${height}px`
"#,
    )
    .unwrap();
    let line = plan
        .bindings
        .iter()
        .find(|b| {
            b.kind == exact_plan::BindingKind::Style
                && b.id == exact_kernel_style::StyleId::LineHeight as u16
        })
        .unwrap();
    use exact_core_plan::open_line_height as open;
    assert!(exact_core_link::emit(&plan)
        .unwrap()
        .contains("LineHeights::PLAIN"));
    let control = contract::compile(
        r#"component App:
  state size = 36
  action resize:
    size = size + 1
  view:
    column:
      button "Grow" press=resize
      text "A" font-size=(size * 0.5) line-height="13px"
"#,
    )
    .unwrap();
    let linked = exact_core_link::emit(&control).unwrap();
    assert!(linked.contains("parse_scalar_open"));
    assert!(!linked.contains("LineHeights::PLAIN"));
    let full = |v: &Value| (exact_core_link::DYNAMIC.styles.unwrap().parse)(&plan, &line, v);
    for (value, expected) in [
        (Value::str("0px"), Set(Length(0))),
        (Value::str("1.1px"), Set(Length(70))),
        (Value::str("1.1015625px"), Set(Length(71))),
        (Value::str("3.0192px"), Set(Length(193))),
        (Value::str(" 40.5PX "), Set(Length(2592))),
        (Value::str("1.25e1px"), Set(Length(800))),
        (Value::str("40.0000001px"), Set(Length(2560))),
        (Value::Number(0.), Set(Factor(0))),
        (Value::Number(1.5), Set(Factor(1.5_f32.to_bits()))),
        (Value::str("1.5em"), Set(Em(1.5_f32.to_bits()))),
        (Value::str(" 150% "), Set(Em(1.5_f32.to_bits()))),
        (Value::str("1.25REM"), Set(Rem(1.25_f32.to_bits()))),
        (
            Value::str("2.1267e37rem"),
            Set(Rem(2.1267e37_f32.to_bits())),
        ),
        (Value::str("\t.15e1rem\n"), Set(Rem(1.5_f32.to_bits()))),
        (Value::str(" NORMAL "), Set(Auto)),
        (Value::str(" -Exact-Gap( 4.5px ) "), Set(Length(!288))),
        (Value::str("-exact-gap(0px)"), Set(Length(!0))),
        (Value::str(""), Clear),
        (Value::str("  "), Clear),
        (Value::str(" unset "), Clear),
        (Value::str("InHerit"), Clear),
    ] {
        assert_eq!(open(&value), Some(expected), "{value:?}");
        assert_eq!(open(&value), full(&value), "{value:?}");
    }
    let overflow = Value::str("33554432px");
    assert_eq!(open(&overflow), None);
    assert_eq!(full(&overflow), None);
    for word in [
        "-1px",
        "40.px",
        "NaNpx",
        "1e999px",
        "40pxpx",
        "4é",
        "-40%",
        "1.5",
        "3e37em",
        "3e39%",
        "-exact-gap(-4px)",
        "-exact-gap(4px",
        "-exact-gap(1em)",
        "gap(4px)",
        "(4px)",
    ] {
        let value = Value::str(word);
        assert!(matches!(full(&value), Some(Invalid(_))), "{word}");
        assert_eq!(open(&value), None, "{word}");
    }
    for word in [
        "1.rem",
        "1.e2rem",
        "1.5rem\u{a0}",
        "\u{b}1rem",
        "1.5 rem",
        "2.13e37rem",
        "3e37rem",
        "3.4028235e38rem",
    ] {
        use exact_core::style_ir::{literal, StylePropId};
        let value = Value::str(word);
        assert!(matches!(full(&value), Some(Invalid(_))), "{word:?}");
        assert_eq!(open(&value), None, "{word:?}");
        assert_eq!(
            literal::value(StylePropId::LINE_HEIGHT, literal::Literal::Str(word)),
            None,
            "{word:?}"
        );
    }
    for n in [-1., f64::NAN, f64::INFINITY, f64::MAX] {
        assert_eq!(open(&Value::Number(n)), None);
    }
}

#[test]
fn open_text_lengths_subscribe_only_when_a_body_unit_can_arrive() {
    for (expression, required) in [
        ("size", false),
        ("`${size}px`", false),
        ("`${size}REM`", true),
        ("unit", true),
        ("`${unit}m`", true),
    ] {
        let source = format!(
            r#"component App:
  state size = 2
  state unit = "40px"
  action change:
    unit = size > 3 ? "1.5rem" : "1.5re"
    size = size + 1
  view:
    column:
      text "A" font-size=20 line-height={expression}
      button "Go" press=change
"#
        );
        let plan = contract::compile(&source).unwrap();
        let links = exact_core_link::emit(&plan).unwrap();
        assert!(links.contains("LineHeights::PLAIN"), "{expression}");
        assert_eq!(links.contains("BODY_READERS"), required, "{expression}");
        let spacing = contract::compile(&source.replace("line-height", "letter-spacing")).unwrap();
        let links = exact_core_link::emit(&spacing).unwrap();
        assert_eq!(
            links.contains("BODY_READERS"),
            required,
            "spacing {expression}"
        );
        let offset = source.replace("line-height", "text-underline-offset");
        let links = exact_core_link::emit_android(&contract::compile(&offset).unwrap()).unwrap();
        assert_eq!(
            links.contains("BODY_READERS"),
            required,
            "offset {expression}"
        );
    }
}

#[test]
fn fixed_card_inset_bakes_the_row_distance_for_each_apple_host() {
    let plan = contract::compile(
        r#"style Cards:
  listStyle="inset-grouped"
component App:
  view:
    list class=Cards cardInset=8:
      section:
        header:
          text "Amount"
        row:
          text "One serving"
"#,
    )
    .unwrap();
    let uikit = exact_core_link::emit_uikit(&plan, false, true, true, true).unwrap();
    let appkit = exact_core_link::emit_appkit(&plan, false, true, true, true).unwrap();
    for (links, column, units) in [(uikit, "Ios", 28 * 64), (appkit, "Web", 18 * 64)] {
        let arm = format!(
            r#"{column}) if !b.written && v.as_str() == Some("-exact-grouped-row-inset+8") => Some(Set(Length({units})))"#
        );
        assert_eq!(links.matches(&arm).count(), 2, "{arm}");
        assert!(!links.contains("ControllerPadding("));
    }
}

#[path = "tier2_selected/playback.rs"]
mod playback;

#[test]
fn logical_bar_lengths_emit_distinct_controller_operands() {
    let source = r#"
component App
  state gap = 3
  view
    column width="var(--exact-bar-inset-start)" height=`max(${gap}px, var(--exact-bar-inset-end, 5px))`
"#;
    let plan = contract::compile(source).unwrap();
    let emitted = exact_core_link::emit(&plan).unwrap();
    for op in ["Op::Bar(false)", "Op::Bar(true)"] {
        assert!(emitted.contains(op), "{op}");
    }
    for edge in ["left", "right", "top", "middle"] {
        assert!(
            contract::compile(&source.replace("inset-start", &format!("inset-{edge}"))).is_err()
        );
    }
}

#[test]
fn inline_safe_area_and_region_lengths_wait_for_the_computed_direction() {
    let source = r#"
component App
  state gap = 4
  view
    column width="var(--exact-safe-area-inset-start)" height=`max(${gap}px, var(--exact-readable-content-corners-inset-end, 5px))`
      column padding-top="var(--exact-window-content-safe-area-inset-end, 1px)" padding-bottom="var(--exact-screen-safe-area-inset-start, 3px)"
"#;
    let plan = contract::compile(source).unwrap();
    let emitted = exact_core_link::emit(&plan).unwrap();
    for op in [
        "Op::LocalInset(4)",
        "Op::LocalRegion(4, 5)",
        "Op::WindowInset(false, 5, Some(1.0))",
        "Op::WindowInset(true, 4, Some(3.0))",
    ] {
        assert!(emitted.contains(op), "{op}");
    }
    for bad in [
        "var(--exact-safe-area-inset-middle)",
        "env(safe-area-inset-start)",
        "var(--exact-layout-margins-inset-end, red)",
    ] {
        assert!(
            contract::compile(&source.replace("var(--exact-safe-area-inset-start)", bad)).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn container_margins_emit_the_inline_side_and_the_fallback() {
    let source = r#"
component App
  state gap = 4
  view
    column padding-inline-start="var(--exact-container-margins-inset-start, 16px)" padding-inline-end=`max(${gap}px, var(--exact-container-margins-inset-end, 8px))`
"#;
    let emitted = exact_core_link::emit(&contract::compile(source).unwrap()).unwrap();
    for op in [
        "Op::ContainerMargin(false, Some(16.0))",
        "Op::ContainerMargin(true, Some(8.0))",
    ] {
        assert!(emitted.contains(op), "{op}");
    }
    for bad in ["inset-left, 16px", "inset-top, 16px", "inset-start"] {
        let source = source.replace("inset-start, 16px", bad);
        assert!(contract::compile(&source).is_err(), "{bad}");
    }
}

#[path = "../../../layout/api/tests/support/allocations.rs"]
mod allocations;
#[path = "tier2_selected/display_corner.rs"]
mod display_corner;
#[path = "tier2_selected/title_bar.rs"]
mod title_bar;

#[test]
fn custom_font_stacks_write_escaped_names_and_faces_into_one_buffer() {
    use exact_plan::builder::{Face, PlanBuilder};
    use exact_plan::StackMemberKind::{Family, Serif};

    let mut b = PlanBuilder::new(0, 0);
    let face = Face {
        source: "assets/b.ttf",
        weight: [300, 700],
        stretch: [1000, 1000],
        italic: true,
        optical: [0, 0],
    };
    let family = b.font_family("A\"B", &[face]);
    b.font_stack(&[(Family, Some(family)), (Serif, None)]);
    b.font_stack(&[(Family, Some(family))]);
    let plan = b.finish().unwrap();
    let (bytes, count, _, _) =
        allocations::measure(|| exact_core_link::serialize_custom_font_stacks(&plan).unwrap());
    assert_eq!(
        bytes,
        br#"{"stacks":{"8":["A\"B","serif"],"9":["A\"B"]},"faces":{"A\"B":[{"source":"assets/b.ttf","weight":300,"weightMax":700,"italic":true}]}}"#
    );
    assert_eq!(count, 1);
}

#[test]
fn grouped_list_bottom_in_a_class_choice_links_on_both_apple_hosts() {
    use exact_core_plan::AdmissionHost;

    let computed = "style Partial = Normal with:\n  padding-bottom=(6 + 6)";
    for (style, choice) in [
        ("style Flush:\n  padding-bottom=0", "flush ? Flush : Normal"),
        (computed, "flush ? Partial : Normal"),
        (computed, "flush ? Normal : Partial"),
    ] {
        let source = format!(
            r#"
style Normal:
  background-color="white"
{style}
component App:
  state flush = false
  view:
    list listStyle="grouped" class=({choice}):
      section:
        row height=52
"#
        );
        let plan = contract::compile(&source).unwrap();
        for (host, units) in [(AdmissionHost::UIKit, 20 * 64), (AdmissionHost::AppKit, 0)] {
            let (code, _) = exact_core_link::emit_apple_with_sites(
                &plan,
                false,
                true,
                host,
                Some(true),
                exact_core_link::Reach::Plan,
                &mut exact_core_link::ProductGaps::default(),
            )
            .unwrap();
            let padding = format!(
                r#"v.as_str() == Some("-exact-grouped-list-bottom") => Some(Set(Length({units})))"#
            );
            assert!(code.contains(&padding), "{choice} missing {padding}");
        }
        exact_core_link::emit(&plan).unwrap();
    }
}

/// The Mac takes `compact` with its ordinary spacing.
#[test]
fn a_compact_lists_top_space_in_a_class_choice_matches_each_apple_host() {
    let source = r#"
style Padded:
  padding-top=50
style Plain:
  background-color="white"
component App:
  state padded = false
  view:
    list listStyle="inset-grouped compact" class=(padded ? Padded : Plain):
      for day in range(3) key=day:
        section:
          row height=52
"#;
    let plan = contract::compile(source).unwrap();
    use exact_core_plan::AdmissionHost;
    for (host, value) in [
        (AdmissionHost::UIKit, "ControllerMargin(1856)"),
        (AdmissionHost::AppKit, "Length(0)"),
    ] {
        let (code, _) = exact_core_link::emit_apple_with_sites(
            &plan,
            false,
            true,
            host,
            Some(true),
            exact_core_link::Reach::Plan,
            &mut exact_core_link::ProductGaps::default(),
        )
        .unwrap();
        let padding = format!(
            r#"v.as_str() == Some("-exact-grouped-compact-list-top") => Some(Set({value}))"#
        );
        assert!(code.contains(&padding), "missing {padding}");
    }
    exact_core_link::emit(&plan).unwrap();
}

#[test]
fn only_returned_lengths_select_native_calculations() {
    let source = r#"
type Item = { gap: number, flag: bool }
fn pick(msg: string) -> string = msg == "a" ? "10px" : "20px"
component App:
  state item = Item(gap=2, flag=false)
  state values = [5]
  view:
    column:
      view width=pick(`calc(${item.gap}% - ${item.gap}px)`)
      view width=(item.flag ? "calc(25% + 8px)" : `${item.gap}px`)
      view width=(item.flag ? "calc(100% - space.md)" : "auto")
      for v in values key=v:
        view width=`min(${v}px, 40%)` height=`max(${item.gap}px, 5px)`
"#;
    let plan = contract::compile(source).unwrap();
    for result in [
        exact_core_link::emit_android(&plan),
        exact_core_link::emit_uikit(&plan, false, false, true, false),
        exact_core_link::emit_appkit(&plan, false, false, true, false),
    ] {
        assert_eq!(result.unwrap().matches("Op::InputPx").count(), 2);
    }
    for bad in [
        source.replace("msg == \"a\" ? \"10px\" : \"20px\"", "msg"),
        source.replace("max(${item.gap}px", "max(${item.flag}px"),
    ] {
        let plan = contract::compile(&bad).unwrap();
        assert!(exact_core_link::emit_android(&plan)
            .unwrap_err()
            .contains("cannot link"));
    }
}

#[test]
fn an_android_product_blurs_pictures_by_written_values() {
    let emit = |filter: &str| {
        let source = format!(
            "component App:\n  state on = true\n  state size = 4\n  view:\n    image \"a.png\" alt=\"A\" filter={filter}\n"
        );
        exact_core_link::emit_android(&contract::compile(&source).unwrap())
    };
    let product = emit(r#"(on ? "none" : "blur(4px)")"#).unwrap();
    assert!(product.contains(".picture_filters()") && !product.contains(".filter_checks"));
    assert_eq!(
        emit("`blur(${size}px)`").unwrap_err(),
        exact_core_link::ANDROID_FILTER_REPAIR
    );
}

#[test]
fn android_selects_each_paint_record_independently() {
    let path = std::env::temp_dir().join(format!("exact-paint-{}.plan", std::process::id()));
    for (style, flags) in [
        ("", "0 0 0 0 0"),
        (
            r#"status-bar-style=(on ? "auto" : "light-content")"#,
            "1 0 0 0 0",
        ),
        (
            r#"-exact-navigation-bar-style="light-content""#,
            "1 0 0 0 0",
        ),
        (r#"box-shadow=(on ? "none" : "0 2px 4px red")"#, "0 1 0 0 0"),
        (
            r#"status-bar-style="dark-content" box-shadow="0 0 4px red""#,
            "1 1 0 0 0",
        ),
        ("-exact-press-opacity=(on ? 0.5 : 1)", "0 0 1 0 0"),
        (r#"border="1px solid red""#, "0 0 0 0 0"),
        (
            r#"border="1px solid red" border-top-style=(on ? "dashed" : "solid")"#,
            "0 0 0 1 0",
        ),
        ("\n      image \"a.png\" filter=\"blur(0px)\"", "0 0 0 0 0"),
        (
            "\n      image \"a.png\" filter=(on ? \"none\" : \"blur(4px)\")",
            "0 0 0 0 1",
        ),
    ] {
        let source = format!("component App:\n  state on = true\n  view:\n    main {style}\n");
        std::fs::write(&path, contract::compile(&source).unwrap().encode()).unwrap();
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_exact-core-link"))
            .args([
                "--has-status-bar-style",
                "--has-box-shadows",
                "--has-press-feedback",
                "--has-border-patterns",
                "--has-image-blur",
            ])
            .arg(&path)
            .output()
            .unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().trim(),
            flags,
            "{style}"
        );
    }
}

/// The flight of a shared element moves its box with the code of a layout transition.
#[test]
fn only_a_shared_element_ships_its_flight_on_android() {
    let path = std::env::temp_dir().join(format!("exact-flight-{}.plan", std::process::id()));
    for (attribute, flags) in [("", "0 0"), (r#"sharedElement="card""#, "1 1")] {
        let source = format!(
            "component App:\n  state open = false\n  action flip:\n    open = !open\n  view:\n    main:\n      button \"Flip\" press=flip\n      if open:\n        box height=200 {attribute}\n"
        );
        std::fs::write(&path, contract::compile(&source).unwrap().encode()).unwrap();
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_exact-core-link"))
            .args(["--has-shared-elements", "--has-layout-motion"])
            .arg(&path)
            .output()
            .unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(String::from_utf8(out.stdout).unwrap().trim(), flags);
    }
}

#[test]
fn only_an_exit_ships_its_player_on_android() {
    let path = std::env::temp_dir().join(format!("exact-exit-{}.plan", std::process::id()));
    for (style, flag) in [
        (r#"animation="leave 1s""#, "0"),
        (r#"-exact-exit-animation="none""#, "0"),
        (r#"-exact-exit-animation="leave 1s""#, "1"),
    ] {
        let source = format!("keyframes leave:\n  to opacity=0\n\ncomponent App:\n  view:\n    main:\n      box height=20 {style}\n");
        std::fs::write(&path, contract::compile(&source).unwrap().encode()).unwrap();
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_exact-core-link"))
            .arg("--has-exit-motion")
            .arg(&path)
            .output()
            .unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().trim(),
            flag,
            "{style}"
        );
    }
}

/// A product measures a line only if a length asks for one. A line of a terminal is one row of
/// 16 px, so its products link no calculation for it.
#[test]
fn only_a_length_in_lines_links_the_line_height() {
    let plan = |style: &str| {
        let source = format!("component App\n  view\n    text \"Hi\" {style}\n");
        contract::compile(&source).unwrap()
    };
    for (style, lines) in [
        ("min-height=\"2lh\"", true),
        ("min-height=\"calc(50% + 1lh)\"", true),
        ("min-height=\"calc(50% + 1rem)\"", false),
        ("margin-top=\"calc(space.md + 1lh)\"", true),
        ("border-radius=\"1lh\"", false),
    ] {
        let links = exact_core_link::emit(&plan(style)).unwrap();
        assert_eq!(links.contains("with_lines"), lines, "{style}");
    }
    for (style, value) in [
        ("min-height=\"2lh\"", "Set(Length(2048))"),
        ("padding-top=\"calc(1lh + 2ch)\"", "Set(Length(2048))"),
        ("margin-top=\"calc(space.md + 1lh)\"", "Set(Length(1536))"),
        (
            "margin-top=\"calc(space.md - 1.5lh)\"",
            "Set(Length(-1024))",
        ),
        ("padding-top=\"calc(space.md - 0.6lh)\"", "Set(Length(0))"),
    ] {
        let links = exact_core_link::emit_terminal(&plan(style)).unwrap();
        assert!(links.contains(value), "{style}: {links}");
        assert!(!links.contains("MATH_TABLE"), "{style}: {links}");
    }
    // A live height keeps its calculation, and the driver reads the unit as the row.
    let live = "component App\n  state n = 2\n  action grow\n    n = n + 1\n  view\n    button \"Hi\" press=grow height=`calc(2lh + ${n}px)`\n";
    let links = exact_core_link::emit_terminal(&contract::compile(live).unwrap()).unwrap();
    assert!(
        links.contains("Op::Lh(") && !links.contains("with_lines"),
        "{links}"
    );
}

#[test]
fn only_a_box_that_chooses_links_the_choice() {
    for (style, chooses) in [
        ("-exact-view-that-fits=\"horizontal\"", true),
        ("width=80", false),
    ] {
        let source = format!(
            "component App\n  view\n    view {style}\n      text \"Long\"\n      text \"L\"\n"
        );
        let links = exact_core_link::emit(&contract::compile(&source).unwrap()).unwrap();
        let marker = exact_plan::code_links::VIEW_THAT_FITS;
        assert_eq!(links.contains(marker), chooses, "{links}");
    }
}

#[test]
fn pane_queries_follow_controller_lengths_and_replacement_plans() {
    use exact_core_link::{emit_uikit, emit_uikit_development, enable_plan_updates};
    use exact_plan::code_links::PANE_QUERIES as MARKER;
    // The compiler adds readable row insets only for iOS.
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("pane-queries");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("app.contract");
    for (view, selected) in [
        ("view width=10", false),
        (r#"view width="calc(10vw + 3px)""#, false),
        (r#"row width="calc(50cqw + 8px)""#, true),
        (r#"view width="var(--exact-bar-inset-start)""#, true),
        (r#"view height="min(50%, 180px)""#, true),
        ("list listStyle=\"inset-grouped\":\n      section:\n        row:\n          text \"A\"", true),
        ("list listStyle=\"plain readable\":\n      section:\n        row:\n          text \"A\"", true),
    ] {
        let source = format!("component App:\n  view:\n    {view}\n");
        std::fs::write(&path, source).unwrap();
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&path, "ios").unwrap()
        else {
            panic!("expected an ordinary view");
        };
        let mut links = emit_uikit(&plan, false, true, true, true).unwrap();
        assert_eq!(links.contains(MARKER), selected, "{view}");
        enable_plan_updates(&mut links);
        assert_eq!(links.matches(MARKER).count(), 1, "{view}");
        let development = emit_uikit_development(&plan, false, true, true, true).unwrap();
        assert!(development.contains(MARKER), "{view}");
    }
}
