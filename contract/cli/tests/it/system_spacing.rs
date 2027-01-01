//! `-exact-system`: the distances that SwiftUI's stacks and padding have by default.
use contract::{compile, compile_path_ported_for_target};

fn app(boxes: &str) -> String {
    format!(
        "style Card:\n  padding=\"-exact-system\"\nstyle Apart:\n  gap=\"-exact-system\"\ncomponent App:\n  state wide = false\n  state size = 4\n  state picked = \"-exact-system\"\n  action toggle:\n    wide = !wide\n  view:\n    {boxes}:\n      text \"One\"\n      button \"Two\" press=toggle\n"
    )
}

/// The system's padding is a number, so the plan is the same as with the number written.
#[test]
fn the_systems_padding_is_sixteen_points() {
    for (system, number) in [
        (r#"column padding="-exact-system""#, "column padding=16"),
        (
            r#"view padding-inline="-exact-system""#,
            "view padding-inline=16",
        ),
        (r#"view padding-top="-exact-system""#, "view padding-top=16"),
        (
            r#"view padding="-exact-system 4px""#,
            r#"view padding="16px 4px""#,
        ),
        (
            r#"view padding=(wide ? "-exact-system" : 4)"#,
            "view padding=(wide ? 16 : 4)",
        ),
    ] {
        let encoded = |boxes: &str| {
            compile(&app(boxes))
                .unwrap_or_else(|e| panic!("{e}"))
                .encode()
        };
        assert_eq!(encoded(system), encoded(number), "{system}");
    }
    compile(&app("column class=Card")).unwrap();
}

#[test]
fn system_gaps_allow_wrapping_rows_and_single_line_columns() {
    for boxes in [
        r#"column gap="-exact-system""#,
        r#"row gap="-exact-system""#,
        r#"row flex-wrap="wrap" gap="-exact-system""#,
        r#"view display="flex" flex-wrap="wrap" gap="-exact-system""#,
        r#"column flex-wrap=(wide ? "nowrap" : none) gap="-exact-system""#,
        r#"view display="flex" flex-direction="row-reverse" flex-wrap="wrap-reverse" gap="-exact-system""#,
        r#"column gap="-exact-system 4px""#,
        r#"column gap=(wide ? "-exact-system" : 4)"#,
        r#"view display="flex" flex-direction="column" gap="-exact-system""#,
        r#"column gap=" -exact-system ""#,
        "column class=Apart",
    ] {
        let plan = compile(&app(boxes)).unwrap_or_else(|e| panic!("{boxes}: {e}"));
        assert!(exact_core_plan::needs_system_spacing(&plan), "{boxes}");
    }
    assert!(compile(&app(r#"column gap="-Exact-System""#)).is_err());
    // The word as a label, and as a value that the app compares with, asks for nothing.
    for boxes in [
        "column gap=4 class=Card",
        r#"column gap=4 aria-label="-exact-system""#,
        r#"column gap=(picked == "-exact-system" ? 8 : 4)"#,
    ] {
        let plan = compile(&app(boxes)).unwrap_or_else(|e| panic!("{boxes}: {e}"));
        assert!(!exact_core_plan::needs_system_spacing(&plan), "{boxes}");
    }
    for boxes in [
        r#"row flex-wrap="wrap" gap=`-exact-system ${size}px`"#,
        r#"column padding=`-exact-system ${size}px`"#,
        r#"view margin="-exact-system""#,
        r#"view width="-exact-system""#,
    ] {
        let refused = compile(&app(boxes))
            .err()
            .unwrap_or_else(|| panic!("{boxes}"));
        assert!(
            refused.message.contains("-exact-system"),
            "{boxes}: {refused}"
        );
    }
}

#[test]
fn target_builds_keep_pairwise_gaps_on_apple_and_use_box_spacing_elsewhere() {
    let files = crate::diagnostics::App::new();
    let padding = files.write("padding.contract", &app("column class=Card"));
    let errors = compile_path_ported_for_target(&padding, "tvos")
        .err()
        .unwrap();
    assert!(
        errors.iter().any(|e| e.message.contains("space.md")),
        "{errors:?}"
    );
    for (boxes, fixed) in [
        (r#"column gap="-exact-system""#, "column gap=8"),
        (
            r#"row flex-wrap="wrap" gap="-exact-system 4px""#,
            r#"row flex-wrap="wrap" gap="8px 4px""#,
        ),
        (
            r#"column row-gap=(wide ? "-exact-system" : 4)"#,
            "column row-gap=(wide ? 8 : 4)",
        ),
        ("column class=Apart", "column gap=8"),
        (r#"column gap=some("-exact-system")"#, "column gap=some(8)"),
        (
            r#"column padding=some("-exact-system")"#,
            "column padding=some(16)",
        ),
        ("column class=Card", "column padding=16"),
    ] {
        let path = files.write("system.contract", &app(boxes));
        let numeric = files.write("fixed.contract", &app(fixed));
        for target in ["ios", "macos", "web", "android", "linux", "windows"] {
            let build = |path: &std::path::Path| {
                let compiled = compile_path_ported_for_target(path, target)
                    .unwrap_or_else(|e| panic!("{boxes} for {target}: {e:?}"));
                let contract::PortCompiled::Ordinary(plan, _) = compiled else {
                    panic!("{boxes} for {target}");
                };
                plan
            };
            let plan = build(&path);
            if matches!(target, "ios" | "macos") {
                let (links, host) = contract::target_links(target, &plan);
                let admission = links.admit_on(host, &plan, |_, _| {}).unwrap();
                assert!(admission.missing.is_empty(), "{:?}", admission.missing);
                assert_eq!(
                    exact_core_plan::needs_system_spacing(&plan),
                    !boxes.contains("padding") && boxes != "column class=Card",
                    "{boxes} for {target}"
                );
            } else {
                assert!(
                    plan.encode() == build(&numeric).encode(),
                    "{boxes} for {target}"
                );
            }
        }
    }
}

#[test]
fn saved_pairwise_plans_still_need_apple_layout() {
    let files = crate::diagnostics::App::new();
    // A saved plan without its sources is refused too.
    let path = std::path::Path::new("saved.plan");
    for gap in [
        r#""-exact-system""#,
        r#"(match first(picks) { case some(p) => "-exact-system", case none => "8px" })"#,
    ] {
        let source = app(&format!("column gap={gap}")).replacen(
            "component App:\n",
            "component App:\n  state picks = [\"a\"]\n",
            1,
        );
        let saved = compile(&source).unwrap_or_else(|e| panic!("{e}"));
        assert!(exact_core_plan::needs_system_spacing(&saved), "{gap}");
        contract::check_plan_target(&saved, "ios", None, path).unwrap();
        for target in ["web", "android", "linux", "windows"] {
            let errors = contract::check_plan_target(&saved, target, None, path).unwrap_err();
            assert!(
                errors.iter().any(|e| e
                    .message
                    .contains(&format!("Rebuild from source for `{target}`"))),
                "{gap} {target}: {errors:?}"
            );
        }
    }
    // The word somewhere else in the plan refuses no gap that is computed.
    let counted = r#"component App:
  state size = 4
  action grow:
    size = size + 1
  view:
    column gap=size:
      button "-exact-system" press=grow
"#;
    let saved = compile(counted).unwrap_or_else(|e| panic!("{e}"));
    assert!(exact_core_plan::needs_system_spacing(&saved));
    contract::check_plan_target(&saved, "web", None, path).unwrap();
    let boxes = r#"column gap=(picked == "-exact-system" ? 8 : 4)"#;
    let path = files.write("compared.contract", &app(boxes));
    compile_path_ported_for_target(&path, "web").unwrap_or_else(|e| panic!("{e:?}"));
}

#[test]
fn system_gap_refusals_name_the_property_to_change() {
    for (boxes, remedy) in [
        ("view", r#"display="flex""#),
        (
            r#"view display=(wide ? "flex" : none)"#,
            r#"display="flex""#,
        ),
        (
            r#"column flex-direction=(wide ? "row" : none) flex-wrap="wrap""#,
            r#"flex-wrap="nowrap""#,
        ),
        (r#"view display="grid""#, r#"display="flex""#),
        (r#"column flex-wrap="wrap""#, r#"flex-wrap="nowrap""#),
        (
            r#"row flex-direction="column" flex-wrap="wrap""#,
            r#"flex-wrap="nowrap""#,
        ),
        (
            r#"column flex-wrap=(wide ? "wrap" : none)"#,
            r#"flex-wrap="nowrap""#,
        ),
    ] {
        let refused = compile(&app(&format!(r#"{boxes} gap="-exact-system""#)))
            .err()
            .unwrap();
        assert!(
            refused.message.contains("-exact-system") && refused.message.contains(remedy),
            "{boxes}: {refused}"
        );
    }
}

#[test]
fn shared_system_gaps_require_flex_and_reject_wrapping_columns_on_every_target() {
    let files = crate::diagnostics::App::new();
    for (boxes, remedy) in [
        (r#"view display="grid" class=Apart"#, r#"display="flex""#),
        (
            r#"column flex-wrap="wrap" class=Apart"#,
            r#"flex-wrap="nowrap""#,
        ),
    ] {
        let path = files.write("system.contract", &app(boxes));
        for target in ["ios", "macos", "web", "android", "linux", "windows"] {
            let errors = compile_path_ported_for_target(&path, target)
                .err()
                .unwrap_or_else(|| panic!("accepted {boxes} for {target}"));
            assert!(
                errors
                    .iter()
                    .any(|e| e.message.contains("-exact-system") && e.message.contains(remedy)),
                "{target}: {errors:?}"
            );
        }
    }
}

#[test]
fn inline_web_resolves_shared_spacing() {
    let files = crate::diagnostics::App::new();
    let path = files.write(
        "system.contract",
        &app("column class=Apart padding=\"-exact-system\""),
    );
    let numeric = files.write("fixed.contract", &app("column gap=8 padding=16"));
    let build = |p: &std::path::Path| {
        contract::compile_path_mapped_inline(p, false)
            .unwrap()
            .0
            .encode()
    };
    assert!(build(&path) == build(&numeric));
}
