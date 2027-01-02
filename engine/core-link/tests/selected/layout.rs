//! Layout, measurement and root styles selected by use.
use super::*;

#[test]
fn grid_insets_and_native_tables_are_selected_by_use() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps");
    for app in ["hello", "notes"] {
        let plan = contract::compile_path(&root.join(app).join("app.contract")).unwrap();
        let generated = exact_core_link::emit(&plan).unwrap();
        for entry in [
            "driver_grid",
            "templates::install",
            "enable_insets",
            "NativeTables::select",
        ] {
            assert!(!generated.contains(entry), "{app} selected {entry}");
        }
    }

    let grid = contract::compile(
        "component App\n  view\n    view display=\"grid\" grid-template-columns=\"minmax(0, 1fr) 2fr\"\n      view height=18\n",
    )
    .unwrap();
    let generated = exact_core_link::emit(&grid).unwrap();
    assert!(generated.contains("templates::install"));
    assert!(generated.contains("driver_grid_without_inline"));
    assert!(!generated.contains("enable_insets"));

    let inset = contract::compile(
        "component App\n  view\n    view padding-top=\"env(safe-area-inset-top)\"\n      view height=18\n",
    )
    .unwrap();
    let generated = exact_core_link::emit(&inset).unwrap();
    assert!(generated.contains("enable_insets"));
    assert!(!generated.contains("templates::install"));
    let mut unlinked = exact_core_link::DYNAMIC;
    let mut styles = *unlinked.styles.unwrap();
    styles.insets = None;
    unlinked.styles = Some(Box::leak(Box::new(styles)));
    let missing = unlinked.admit(&inset).unwrap().missing;
    assert!(
        !missing.is_empty(),
        "refuse an inset declaration before boot"
    );

    for (markup, bit) in [
        ("input aria-label=\"Name\" enterkeyhint=\"next\"", 1),
        ("main viewport-fit=\"cover\"", 2),
        ("view opacity=0.5", 8),
        ("scroll height=100 scroll-snap-type=\"x mandatory\"", 64),
    ] {
        let plan = contract::compile(&format!("component App\n  view\n    {markup}\n")).unwrap();
        assert_eq!(
            exact_core_plan::native_tables::uses_scroll_snap(&plan),
            bit == 64
        );
        if cfg!(exact_native) {
            assert_eq!(exact_core_plan::native_tables::selection(&plan), bit);
            let generated = exact_core_link::emit(&plan).unwrap();
            assert!(
                generated.contains(&format!("NativeTables::select::<{bit}>")),
                "{markup}"
            );
            if bit == 8 {
                assert!(!exact_core_plan::needs_columns(&plan));
                assert!(generated.contains("columns: None"));
            }
        }
    }
}

#[test]
fn a_plain_parent_underline_links_the_line_flags_in_a_fixed_product() {
    for (style, selected) in [("", false), (r#" text-decoration="underline""#, true)] {
        let plan = contract::compile(&format!(
            r#"component App:
  view:
    column{style} font-size=48:
      text "Sale" font-size=20 text-decoration="underline"
"#
        ))
        .unwrap();
        let marker = exact_plan::code_links::DECORATION_INK;
        for links in [
            exact_core_link::emit_android(&plan),
            exact_core_link::emit_uikit(&plan, false, false, true, true),
            exact_core_link::emit_appkit(&plan, false, false, true, true),
        ] {
            assert_eq!(links.unwrap().contains(marker), selected, "{style}");
        }
        assert_eq!(exact_core_link::archive_code(&plan).links(marker), selected);
    }
}

#[test]
fn only_measurement_typography_selects_the_layout_payload() {
    for (property, attaches) in [
        ("", false),
        (" text-decoration-line=\"underline\"", false),
        (r#" text-transform="uppercase""#, false),
        (" letter-spacing=2", true),
        (r#" white-space="nowrap""#, true),
        (" letter-spacing=\"0.125rem\"", true),
    ] {
        let plan = contract::compile(&format!(
            "component App\n  view\n    text \"sample\"{property}\n"
        ))
        .unwrap();
        let generated = exact_core_link::emit(&plan).unwrap();
        assert_eq!(generated.contains("BODY_READERS"), property.contains("rem"));
        assert_eq!(
            generated.contains("exact_core_layout::with_typography"),
            attaches
        );
        let mut links = exact_core_link::DYNAMIC;
        let mut styles = *links.styles.unwrap();
        styles.typography = None;
        links.styles = Some(Box::leak(Box::new(styles)));
        let admission = links.admit(&plan).unwrap();
        assert_eq!(
            admission.missing.contains_key("layout.typography-unlinked"),
            attaches
        );
    }
}

#[test]
fn session_layout_operands_boot() {
    for style in [
        "grid-template-columns=\"1fr 1fr\"",
        "padding-top=\"env(safe-area-inset-top)\"",
        "line-clamp=1",
        "letter-spacing=2",
        r#"text-transform="uppercase""#,
        "white-space=\"nowrap\"",
        "text-overflow=\"ellipsis\"",
    ] {
        let source = format!("component App\n  view\n    view {style}\n      text \"abc\"\n");
        let plan = contract::compile(&source).unwrap();
        assert!(
            exact_core_link::admit(&plan).unwrap().missing.is_empty(),
            "{style}"
        );
        exact_core_link::boot(
            &plan,
            1,
            Default::default(),
            exact_core_plan::StyleColumn::Web,
        )
        .unwrap();
    }
}

#[test]
fn review_emitter_selects_styles_for_a_template_without_other_styles() {
    let plan =
        contract::compile("component App\n  view\n    view grid-template-columns=\"1fr 1fr\"\n")
            .unwrap();
    assert_eq!(plan.bindings.len(), 1);
    let links = exact_core_link::emit(&plan).unwrap();
    assert!(links.contains("styles: Some"), "{links}");
    assert!(links.contains("templates::install"), "{links}");
}

#[test]
fn review_admission_refuses_dormant_safe_area_operands_without_their_link() {
    let mut unlinked = exact_core_link::DYNAMIC;
    let mut styles = *unlinked.styles.unwrap();
    styles.insets = None;
    unlinked.styles = Some(Box::leak(Box::new(styles)));
    for (setup, body) in [
        ("", "    view padding-top=(covered ? \"env(safe-area-inset-top)\" : \"0px\")\n"),
        ("  state items = [1, 2]\n", "    column\n      for item in items key=item\n        view padding-top=(covered ? \"env(safe-area-inset-top)\" : \"0px\")\n"),
    ] {
        let source = format!("component App\n  state covered = false\n{setup}  view\n{body}");
        let plan = contract::compile(&source).unwrap();
        assert!(exact_core_link::admit(&plan).unwrap().missing.is_empty(), "{source}");
        let missing = unlinked.admit(&plan).unwrap().missing;
        assert_eq!(missing.get("style.inset-unlinked"), Some(&1), "{source}\n{missing:?}");
    }
}

#[test]
fn review_constrained_static_root_retains_the_positioned_viewport_refusal() {
    for limit in [
        "max-width=100",
        "max-height=100",
        "min-width=500",
        "min-height=800",
    ] {
        let source = format!("component App\n  view\n    view width=\"100%\" height=\"100%\" {limit}\n      view position=\"absolute\" right=0 bottom=0 width=20 height=20\n");
        let plan = contract::compile(&source).unwrap();
        let missing = exact_core_link::admit(&plan).unwrap().missing;
        assert_eq!(
            missing.get("layout.positioned-viewport-geometry"),
            Some(&1),
            "{limit}: {missing:?}"
        );
    }
}

#[test]
fn review_computed_root_edge_retains_the_positioned_viewport_refusal() {
    // A root whose edge can change after mount cannot be proven to keep the viewport's
    // geometry; the same edge written as a fixed zero can.
    for (computed, fixed) in [
        ("margin-top=(wide ? 10 : 0)", "margin-top=0"),
        ("padding-left=(wide ? 8 : 0)", "padding-left=0"),
        ("border-top-width=(wide ? 2 : 0)", "border-top-width=0"),
        ("padding=(wide ? 4 : 0)", "padding=0"),
    ] {
        for (edge, refused) in [(computed, Some(&1)), (fixed, None)] {
            let source = format!("component App\n  state wide = false\n  view\n    view width=\"100%\" height=\"100%\" {edge}\n      view\n        view position=\"absolute\" right=0 bottom=0 width=20 height=20\n      text \"after\"\n");
            let plan = contract::compile(&source).unwrap();
            let missing = exact_core_link::admit(&plan).unwrap().missing;
            assert_eq!(
                missing.get("layout.positioned-viewport-geometry"),
                refused,
                "{edge}: {missing:?}"
            );
        }
    }
    // The root's only child is the absolute box: no sibling decides the refusal.
    for (edge, refused) in [
        ("margin-left=(wide ? 10 : 0)", Some(&1)),
        ("margin-left=0", None),
    ] {
        let source = format!("component App\n  state wide = false\n  view\n    view width=\"100%\" height=\"100%\" {edge}\n      view position=\"absolute\" right=0 bottom=0 width=20 height=20\n");
        let plan = contract::compile(&source).unwrap();
        let missing = exact_core_link::admit(&plan).unwrap().missing;
        assert_eq!(
            missing.get("layout.positioned-viewport-geometry"),
            refused,
            "direct child, {edge}: {missing:?}"
        );
    }
}

#[test]
fn hostless_text_measurement_honors_line_clamp() {
    use exact_core::layout_seam::Constraints;
    use exact_core_plan::StyleColumn;
    for (clamp, height) in [(0, 128.), (1, 16.)] {
        let style = if clamp == 0 {
            String::new()
        } else {
            format!(" line-clamp={clamp}")
        };
        let source =
            format!("component App\n  view\n    text \"abcdefgh\" font-size=16 width=8{style}\n");
        let plan = contract::compile(&source).unwrap();
        let session = exact_core_link::boot(
            plan,
            7,
            Constraints::new(8 * 64, 256 * 64),
            StyleColumn::Web,
        )
        .unwrap();
        let row = session.reader().node_at(0).unwrap();
        let layout = session.core().layout_output(row.id).unwrap();
        assert_eq!(layout.rect.width, 8 * 64);
        assert_eq!(layout.rect.height, (height * 64.) as i32, "clamp {clamp}");
    }
}

#[test]
fn hostless_text_measurement_honors_nowrap_and_letter_spacing() {
    use exact_core::layout_seam::Constraints;
    use exact_core_plan::StyleColumn;
    // Sixteen-pixel monospace advances eight pixels a character.
    for (style, width, height) in [
        ("", 8, 128),
        (" white-space=\"nowrap\"", 8, 16),
        (" white-space=\"pre\"", 8, 16),
        (" white-space=\"normal\"", 8, 128),
        ("", 32, 32),
        (" letter-spacing=8", 32, 64),
        (" letter-spacing=8 white-space=\"nowrap\"", 32, 16),
    ] {
        let source = format!(
            "component App\n  view\n    text \"abcdefgh\" font-size=16 width={width}{style}\n"
        );
        let plan = contract::compile(&source).unwrap();
        let session = exact_core_link::boot(
            plan,
            7,
            Constraints::new(64 * 64, 256 * 64),
            StyleColumn::Web,
        )
        .unwrap();
        let row = session.reader().node_at(0).unwrap();
        let layout = session.core().layout_output(row.id).unwrap();
        assert_eq!(layout.rect.width, width * 64, "{style}");
        assert_eq!(layout.rect.height, height * 64, "{style}");
    }
}

#[test]
fn rem_letter_spacing_tracks_the_root_below_a_fixed_font() {
    use exact_core::{layout_seam::Constraints, style_ir::BodyFont};
    use exact_core_plan::StyleColumn;
    let plan = contract::compile(
        r#"component App:
  state tight = true
  action toggle:
    tight = !tight
  view:
    column font-size=16 align-items="start" letter-spacing="0.125rem":
      text "ABCD" testId="root"
      text "ABCD" letter-spacing=(tight ? "-0.0625rem" : "2px") testId="choice"
      text "ABCD" letter-spacing="0.125em" testId="local"
"#,
    )
    .unwrap();
    let space = Constraints::new(320 * 64, 640 * 64);
    for column in [StyleColumn::Mac, StyleColumn::Ios, StyleColumn::Web] {
        let mut app = exact_core_link::boot(&plan, 1, space, column).unwrap();
        let root = app.reader().node_at(0).unwrap().id;
        for (size, choice) in [(16., -1.), (32., -2.), (24., 2.)] {
            if size == 24. {
                app.action(ActionsId(0), &[]).unwrap();
            }
            let body = BodyFont::from_points(size).unwrap();
            app.resize_session(&[root], space, body).unwrap();
            for (name, expected) in [("root", size / 8.), ("choice", choice), ("local", 2.)] {
                let id = app.target(name).unwrap();
                let row = app.core().computed_style(id).unwrap().typography();
                assert_eq!(f32::from_bits(row.spacing), expected, "{column:?} {name}");
                let width = app.core().layout_output(id).unwrap().rect.width;
                let expected_width = ((8. + expected) * 4. * 64.) as i32;
                assert_eq!(width, expected_width, "{column:?} {name} {size}");
            }
        }
    }
}

#[test]
fn hostless_nowrap_intrinsic_width_collapses_white_space() {
    use exact_core::layout_seam::Constraints;
    use exact_core_plan::StyleColumn;
    // Sixteen-pixel monospace advances eight pixels a character. A row sizes its text at
    // the text's own max-content width, which no declared width replaces.
    for (text, width) in [("a b", 24), ("a   b", 24), ("  a    b  ", 24), ("ab", 16)] {
        let source = format!(
            "component App\n  view\n    row\n      text \"{text}\" font-size=16 white-space=\"nowrap\"\n"
        );
        let plan = contract::compile(&source).unwrap();
        let session = exact_core_link::boot(
            plan,
            7,
            Constraints::new(64 * 64, 256 * 64),
            StyleColumn::Web,
        )
        .unwrap();
        let reader = session.reader();
        let row = reader.node_at(1).unwrap();
        let layout = session.core().layout_output(row.id).unwrap();
        assert_eq!(layout.rect.width, width * 64, "{text:?}");
    }
}

/// Android builds without `exact_typography` unless the plan binds a style that needs it.
#[test]
fn a_style_only_a_typography_build_carries_selects_it_on_android() {
    let selects = |style: &str| {
        let source = format!("component App:\n  view:\n    text \"1\" {style}\n");
        exact_core_link::plan_uses_android_typography(&contract::compile(&source).unwrap())
    };
    for style in [
        "font-family=\"monospace\"",
        "font-style=\"italic\"",
        "font-variant-numeric=\"tabular-nums\"",
        "line-height=20",
        "letter-spacing=6",
    ] {
        assert!(selects(style), "{style} is dropped");
    }
    assert!(!selects("font-size=20 font-weight=600"));
}
