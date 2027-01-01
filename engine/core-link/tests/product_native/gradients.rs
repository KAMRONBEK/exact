use exact_core_plan::{AdmissionHost, StyleColumn};

#[test]
fn linear_background_needs_a_native_box_and_its_paint_table() {
    let src = r#"component App:
  view:
    view width=80 height=40 background-image="linear-gradient(to top right, white, transparent)"
"#;
    let plan = contract::compile(src).unwrap();
    if cfg!(exact_native) && AdmissionHost::CURRENT == AdmissionHost::AndroidCanvas {
        let code = exact_core_link::emit(&plan).unwrap();
        assert!(code.contains("LinearFill"));
        assert!(code.contains("LinearFill::linear([1065353216, 3212836864], true, "));
    } else {
        assert!(exact_core_link::emit(&plan).is_err());
    }
    for emit in [exact_core_link::emit_uikit, exact_core_link::emit_appkit] {
        let code = emit(&plan, false, false, true, false).unwrap();
        assert!(code.contains("LinearFill"));
        assert!(code.contains("LinearFill::linear([1065353216, 3212836864], true, "));
        assert!(emit(&plan, false, false, false, false).is_err());
        let text = contract::compile(&src.replace("view width", "text \"Title\" width")).unwrap();
        assert!(emit(&text, false, false, true, false).is_err());
    }
}

#[test]
fn android_canvas_admits_linear_and_radial_layers_and_refuses_other_forms() {
    let links = exact_core_link::dynamic_images(StyleColumn::Web);
    for (css, accepted, selected) in [
        ("linear-gradient(to bottom, #112233, #445566)", true, true),
        (
            "linear-gradient(to right, #ff0000 0%, #00ff00 50%, #0000ff 100%)",
            true,
            true,
        ),
        (
            "linear-gradient(135deg, light-dark(#ffffff, #000000), rgba(0, 0, 0, 0.8))",
            true,
            true,
        ),
        (
            "linear-gradient(to top, rgba(0,0,0,0.8) 0%, transparent 50%)",
            true,
            true,
        ),
        ("linear-gradient(to top right, white, transparent)", true, true),
        ("none", true, false),
        ("radial-gradient(red, green)", true, true),
        ("radial-gradient(red 5px, green)", false, false),
        ("conic-gradient(red, blue)", false, false),
        ("repeating-linear-gradient(red, blue)", false, false),
        ("linear-gradient(red 5px, green)", false, false),
        (
            "linear-gradient(red, green), radial-gradient(red, blue)",
            true,
            true,
        ),
        (
            "linear-gradient(red, green), conic-gradient(red, blue)",
            false,
            false,
        ),
        (
            "linear-gradient(red,blue,red,blue,red,blue,red,blue,red,blue,red,blue,red,blue,red,blue,red,blue)",
            false,
            false,
        ),
    ] {
        let src = format!(
            "component App:\n  view:\n    view width=120 height=60 background-image=\"{css}\"\n"
        );
        let plan = contract::compile(&src).unwrap();
        let report = links
            .admit_on(AdmissionHost::AndroidCanvas, &plan, |_, _| {})
            .unwrap();
        assert_eq!(
            report.missing.is_empty(),
            accepted,
            "AndroidCanvas admission mismatch for `{css}`: {:?}",
            report.missing
        );
        assert_eq!(
            exact_core_link::emit_android(&plan).is_ok(),
            accepted,
            "{css}"
        );
        assert_eq!(
            exact_core_link::check_android_source_plan(&plan, "").is_ok(),
            accepted,
            "{css}"
        );
        if accepted {
            assert_eq!(
                exact_core_link::plan_uses_gradient(&plan),
                selected,
                "plan_uses_gradient mismatch for `{css}`"
            );
        }
    }
    // Out-of-range stop positions are already rejected by Contract lowering.
    for out_of_range in [
        "linear-gradient(red -10%, green 100%)",
        "linear-gradient(red 0%, green 110%)",
    ] {
        let src = format!(
            "component App:\n  view:\n    view width=120 height=60 background-image=\"{out_of_range}\"\n"
        );
        assert!(
            contract::compile(&src).is_err(),
            "out-of-range stop `{out_of_range}` must be refused"
        );
    }

    let on_text = contract::compile(
        "component App:\n  view:\n    text \"Hi\" background-image=\"linear-gradient(#000, #fff)\"\n",
    )
    .unwrap();
    let text_report = links
        .admit_on(AdmissionHost::AndroidCanvas, &on_text, |_, _| {})
        .unwrap();
    assert!(
        text_report
            .missing
            .contains_key("value.style.background_image"),
        "non-View background-image must be refused on AndroidCanvas: {:?}",
        text_report.missing
    );
}

#[test]
fn apple_hosts_paint_every_form_and_layers() {
    for (css, accepted, layered) in [
        ("linear-gradient(red, blue)", true, false),
        (
            "radial-gradient(circle 20px at 10px 30%, red, blue)",
            true,
            true,
        ),
        (
            "radial-gradient(120% 90% at 8% 0%, red 0%, blue 58%)",
            true,
            true,
        ),
        (
            "linear-gradient(225deg, red, blue), radial-gradient(circle, red, blue)",
            true,
            true,
        ),
        ("radial-gradient(red 5px, blue)", true, true),
        ("linear-gradient(red -5px, blue 20px)", true, true),
        ("linear-gradient(90deg, red 0px, blue 1e38px)", false, true),
        ("linear-gradient(red -1e38px, blue)", false, true),
        ("linear-gradient(red -16777216px, blue 16777216px)", true, true),
        ("conic-gradient(from 90deg at 25% 10px, red, blue)", true, true),
        ("repeating-linear-gradient(red, blue 20%)", true, true),
        (
            "linear-gradient(red, blue), conic-gradient(red, blue)",
            true,
            true,
        ),
        (
            "repeating-linear-gradient(red,blue,red,blue,red,blue,red,blue,red,blue,red,blue,red,blue,red,blue,red 9px)",
            false,
            true,
        ),
    ] {
        let source = |css: &str| {
            format!("component App:\n  state on = true\n  view:\n    view width=80 height=40 background-image=(on ? \"{css}\" : \"none\")\n")
        };
        let plan = contract::compile(&source(css)).unwrap();
        for emit in [exact_core_link::emit_uikit, exact_core_link::emit_appkit] {
            let code = emit(&plan, false, false, true, false);
            assert_eq!(code.is_ok(), accepted, "{css}: {code:?}");
            if let Ok(code) = code {
                assert_eq!(
                    [
                        "LinearFill::radial(",
                        "LinearFill::conic(",
                        ".placed_by(",
                        ".below("
                    ]
                    .iter()
                    .any(|call| code.contains(call)),
                    layered,
                    "{css}"
                );
            }
        }
        if accepted {
            assert_eq!(
                exact_core_link::plan_uses_background_layers(&plan),
                layered,
                "{css}"
            );
        }
    }
}

#[test]
fn layers_in_state_the_host_can_supply_are_linked_like_any_other() {
    let app = |image: &str, persist: &str| {
        contract::compile(&format!(
            "component App:\n  state bg = \"linear-gradient(red, blue)\"{persist}\n  mutation saved as shape string\n  action go:\n    bg = \"{image}\"\n    send saved = save()\n  view:\n    column:\n      button \"Next\" press=go\n      view width=8 height=8 background-image=bg\n"
        ))
        .unwrap()
    };
    let links = exact_core_link::dynamic_images(StyleColumn::Web);
    for (image, layered) in [
        ("linear-gradient(blue, red)", false),
        ("radial-gradient(circle, red, blue)", true),
    ] {
        let persisted = app(image, " persist");
        assert!(persisted.slots[0].persist);
        let mut late = app(image, "");
        late.slots[0].late = true;
        let mut mutated = app(image, "");
        let result = mutated.mutations[0].slot;
        mutated.slots[0].ty = mutated.slot(result).ty;
        mutated.mutations[0].slot = exact_plan::SlotsId(0);
        for (state, plan) in [
            ("plain", app(image, "")),
            ("persist", persisted),
            ("late", late),
            ("mutation", mutated),
        ] {
            for emit in [exact_core_link::emit_uikit, exact_core_link::emit_appkit] {
                let code = emit(&plan, false, false, true, false).unwrap();
                assert_eq!(code.contains("LinearFill::radial("), layered, "{state}");
            }
            assert_eq!(
                exact_core_link::plan_uses_background_layers(&plan),
                layered,
                "{state}"
            );
            let android = links
                .admit_on(AdmissionHost::AndroidCanvas, &plan, |_, _| {})
                .unwrap();
            assert!(android.missing.is_empty(), "{state}: {:?}", android.missing);
            let code = exact_core_link::emit_android(&plan).unwrap();
            assert_eq!(code.contains("LinearFill::radial("), layered, "{state}");
        }
    }
}

#[test]
fn android_clears_a_literal_none_without_linking_a_gradient() {
    let plan =
        contract::compile("component App:\n  view:\n    view background-image=none\n").unwrap();
    assert!(!exact_core_link::plan_uses_gradient(&plan));
    assert!(!exact_core_link::emit_android(&plan)
        .unwrap()
        .contains("LinearFill"));
}

#[test]
fn android_and_ios_refuse_a_gradient_whose_values_they_cannot_list() {
    const OPEN: &str = "host.android.background-image";
    let links = exact_core_link::dynamic_images(StyleColumn::Web);
    for (value, listed) in [
        (
            r#"(match saved { case some(s) => "LINEAR", case none => "RADIAL" })"#,
            false,
        ),
        (
            r#"(match saved { case some(s) => s, case none => "LINEAR" })"#,
            false,
        ),
        ("`linear-gradient(${on ? \"red\" : \"blue\"}, blue)`", false),
        (r#"(on ? "LINEAR" : "LINEAR")"#, true),
        (r#"(on ? "RADIAL" : "RADIAL")"#, true),
        (r#"(pending(saved) ? "RADIAL" : "LINEAR")"#, true),
        (
            r#"(pending(saved) ? "linear-gradient(blue, red)" : "LINEAR")"#,
            true,
        ),
        (r#"(saved == none ? "none" : "LINEAR")"#, true),
        ("look", true),
    ] {
        let value = value
            .replace("LINEAR", "linear-gradient(red, blue)")
            .replace("RADIAL", "radial-gradient(circle, red, blue)");
        let plan = contract::compile(&format!(
            "component App:\n  state on = true\n  mutation saved as shape string\n  derive look = (on ? \"linear-gradient(red, blue)\" : \"none\")\n  action go:\n    on = false\n    send saved = save()\n  view:\n    column:\n      button \"Next\" press=go\n      view width=8 height=8 background-image={value}\n"
        ))
        .unwrap();
        let open: Vec<_> = exact_core_link::android_presenter_refusals(&plan)
            .map(|refusal| (refusal.key, refusal.sites.len()))
            .collect();
        let expected = (!listed).then(|| (OPEN.to_owned(), 1));
        assert_eq!(open, Vec::from_iter(expected), "{value}");
        let ios = exact_core_link::emit_uikit(&plan, false, false, true, false);
        assert_eq!(ios.is_ok(), listed, "{value}");
        let report = links
            .admit_on(AdmissionHost::AndroidCanvas, &plan, |_, _| {})
            .unwrap();
        assert!(
            !report.missing.contains_key("value.style.background_image"),
            "{value}: {:?}",
            report.missing
        );
        let android = exact_core_link::emit_android(&plan);
        assert_eq!(android.is_ok(), listed, "{value}");
        if let Ok(code) = android {
            let kind = if value.contains("radial") {
                "radial"
            } else {
                "linear"
            };
            assert!(code.contains(&format!("LinearFill::{kind}(")), "{value}");
        }
    }
}

#[test]
fn a_platform_gradient_must_fit_both_hues_of_a_transparent_stop() {
    let plan = contract::compile(r#"theme:
  dot="-exact-platform-color(ios systemTealColor, macos systemOrangeColor, red)"
component App:
  view:
    box height=42 background-image="linear-gradient(dot, transparent, blue, transparent, green, transparent, yellow, transparent, cyan, transparent, white, transparent, red)"
"#).unwrap();
    for emit in [exact_core_link::emit_uikit, exact_core_link::emit_appkit] {
        assert!(emit(&plan, false, false, true, false).is_err());
    }
}
