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
fn the_systems_gap_belongs_to_one_line_of_boxes() {
    for boxes in [
        r#"column gap="-exact-system""#,
        r#"row gap="-exact-system""#,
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
        r#"view gap="-exact-system""#,
        r#"view display="grid" gap="-exact-system""#,
        r#"row flex-wrap="wrap" gap="-exact-system""#,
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
fn only_apple_hosts_have_the_systems_distances() {
    let files = crate::diagnostics::App::new("system-spacing");
    for (name, boxes) in [
        ("gap", r#"column gap="-exact-system""#),
        ("padding", r#"column padding="-exact-system""#),
        ("class", "column class=Card"),
    ] {
        let path = files.write(&format!("{name}.contract"), &app(boxes));
        for target in ["ios", "macos"] {
            let compiled = compile_path_ported_for_target(&path, target);
            let Ok(contract::PortCompiled::Ordinary(plan, _)) = compiled else {
                panic!("{name} for {target}");
            };
            // The machine that checks the app need not be a Mac.
            let (links, host) = contract::target_links(target, &plan);
            let admission = links.admit_on(host, &plan, |_, _| {}).unwrap();
            assert!(admission.missing.is_empty(), "{:?}", admission.missing);
        }
        for target in ["web", "android", "linux", "windows"] {
            let errors = compile_path_ported_for_target(&path, target).err().unwrap();
            let words = [target, r#"gap="space.sm" padding="space.md""#];
            let message = &errors[0].message;
            assert!(words.iter().all(|w| message.contains(w)), "{message}");
        }
    }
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
        for (target, fits) in [("ios", true), ("web", false), ("android", false)] {
            let checked = contract::check_plan_target(&saved, target, None, path);
            assert_eq!(checked.is_ok(), fits, "{gap} {target}: {checked:?}");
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
