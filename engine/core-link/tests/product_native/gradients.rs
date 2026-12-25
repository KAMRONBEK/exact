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
fn android_canvas_admits_published_linear_gradients_and_refuses_unsupported_forms() {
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
        ("radial-gradient(red, green)", false, false),
        ("conic-gradient(red, blue)", false, false),
        ("repeating-linear-gradient(red, blue)", false, false),
        ("linear-gradient(red 5px, green)", false, false),
        (
            "linear-gradient(red, green), linear-gradient(red, blue)",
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
fn apple_hosts_paint_radial_gradients_and_layers() {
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
        ("radial-gradient(red 5px, blue)", false, true),
        ("conic-gradient(red, blue)", false, true),
        ("repeating-linear-gradient(red, blue 20%)", false, true),
        (
            "linear-gradient(red, blue), conic-gradient(red, blue)",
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
                    code.contains("LinearFill::radial(") || code.contains(".below("),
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
fn layers_in_state_the_host_can_supply_are_linked_and_refused_like_any_other() {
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
            assert_eq!(
                android.missing.contains_key("value.style.background_image"),
                layered,
                "{state}: {:?}",
                android.missing
            );
            assert_eq!(
                exact_core_link::emit_android(&plan).is_err(),
                layered,
                "{state}"
            );
        }
    }
}
