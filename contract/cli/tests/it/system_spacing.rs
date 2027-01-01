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
        r#"column -exact-default-gap=" -exact-system ""#,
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

#[test]
fn stack_defaults_cross_components_and_stop_at_a_reset() {
    use exact_core_plan::BindingKey;
    use exact_kernel_style::StyleId;
    let source = r#"style Joined:
  gap=0
component App:
  state saved = false
  action cancel:
    saved = false
  action save:
    saved = true
  view:
    column:
      column DEFAULT:
        Heading()
        row AUTO:
          button "Cancel" press=cancel
          button "Save" press=save
        column gap=0:
          row class=Joined
          row column-gap=3
          row AUTO
        row role="radiogroup" aria-label="Choice":
          button "One" role="radio" aria-checked=saved press=save
          button "Two" role="radio" aria-checked=(!saved) press=cancel
        row role="tablist":
          button "First" role="tab" aria-selected=saved press=save
          button "Second" role="tab" aria-selected=(!saved) press=cancel
        view RESET:
          row
        row AUTO
      row

component Heading:
  view:
    column AUTO:
      text "Account" font="-exact-headline"
      text "Visible to other members" font="-exact-caption1"
"#;
    let implicit = source
        .replace(" DEFAULT", r#" -exact-default-gap="-exact-system""#)
        .replace(" RESET", " -exact-default-gap=0")
        .replace(" AUTO", "");
    let explicit = source
        .replace(" DEFAULT", " AUTO")
        .replace(" RESET", "")
        .replace(" AUTO", r#" gap="-exact-system""#);
    let files = crate::diagnostics::App::new();
    let inherited = files.write("implicit.contract", &implicit);
    let written = files.write("written.contract", &explicit);
    for target in ["ios", "macos", "web", "android", "linux", "windows"] {
        let build = |path: &std::path::Path| {
            let contract::PortCompiled::Ordinary(mut plan, _) =
                compile_path_ported_for_target(path, target)
                    .unwrap_or_else(|e| panic!("{target}: {e:?}"))
            else {
                panic!()
            };
            // The default supplies the same bindings, marked as implied.
            for row in plan.bindings.to_mut() {
                if row.is_style(StyleId::RowGap) || row.is_style(StyleId::ColumnGap) {
                    row.written = false;
                }
            }
            plan.encode()
        };
        assert!(build(&written) == build(&inherited), "{target}");
    }
}

#[test]
fn stack_default_requires_a_literal_and_checks_the_inherited_gap() {
    for (boxes, remedy) in [
        ("view -exact-default-gap=size", "-exact-default-gap=0"),
        (
            r#"column -exact-default-gap="-exact-system" flex-wrap="wrap""#,
            r#"flex-wrap="nowrap""#,
        ),
    ] {
        let error = compile(&app(boxes)).err().unwrap();
        assert!(error.message.contains(remedy), "{error}");
    }
}

fn spaced_nodes(source: &str) -> Vec<usize> {
    use exact_core_plan::BindingKey;
    use exact_kernel_style::StyleId;
    let plan = compile(source).unwrap_or_else(|e| panic!("{e}"));
    plan.nodes
        .iter()
        .enumerate()
        .filter_map(|(i, node)| {
            node.bindings
                .iter()
                .any(|id| {
                    let b = plan.binding(id);
                    b.is_style(StyleId::RowGap) && b.direct_text(&plan) == Some("-exact-system")
                })
                .then_some(i)
        })
        .collect()
}

#[test]
fn keyed_stack_takes_the_callers_default() {
    let source = r#"component App:
  state selected = "account"
  view:
    view -exact-default-gap="-exact-system":
      Heading() key=selected
      view -exact-default-gap=0:
        Heading() key="other"

component Heading:
  state count = 0
  view:
    column:
      text "Account"
      text `Members: ${count}`
"#;
    assert_eq!(spaced_nodes(source), [2]);
}

#[test]
fn keyed_container_passes_its_default_to_the_fill() {
    let source = r#"component App:
  state selected = "account"
  view:
    column:
      Group() key=selected:
        column:
          text "Account"
          text "Members"

component Group:
  slot
  state count = 0
  view:
    view -exact-default-gap="-exact-system":
      children
"#;
    assert_eq!(spaced_nodes(source), [1]);
}

#[test]
fn repeated_unkeyed_calls_pass_the_default_to_their_fills() {
    let source = r#"component App:
  view:
    column:
      Group():
        column:
          text "Account"
          text "Members"
      Group():
        row:
          text "A"
          text "B"
component Group:
  slot
  view:
    view -exact-default-gap="-exact-system":
      children
"#;
    assert_eq!(spaced_nodes(source), [2, 6]);
}

#[test]
fn a_type_error_does_not_make_the_default_gap_unknown() {
    let src = r#"component App:
  state n = 1 + "a"
  view:
    column -exact-default-gap="-exact-system"
"#;
    let report = contract::check_path_source(std::path::Path::new("app.contract"), src);
    let ids: Vec<_> = report
        .diagnostics
        .iter()
        .map(|d| d.error.id.as_str())
        .collect();
    assert_eq!(ids, ["type-operand"]);
}

#[test]
fn leaf_elements_refuse_a_stack_default() {
    for leaf in [
        r#"text "One""#,
        "hr",
        r#"image "https://example.com/a.png" alt="""#,
    ] {
        let src = format!("component App:\n  view:\n    {leaf} -exact-default-gap=0\n");
        let error = compile(&src).unwrap_err();
        assert!(error.message.contains("container"), "{error}");
    }
}

#[test]
fn generated_stacks_keep_their_spacing() {
    let files = crate::diagnostics::App::new();
    for (target, body) in [
        (
            "ios",
            r#"details open=wide toggle=changed:
        summary "More"
        text "A"
        text "B""#,
        ),
        (
            "ios",
            r#"list listStyle="inset-grouped" height=300:
        section background-color="transparent":
          text "A"
          text "B""#,
        ),
        (
            "ios",
            r#"list listStyle="inset-grouped" height=300:
        section:
          dl:
            dt:
              text "Name"
            dd:
              text "Account""#,
        ),
        (
            "ios",
            r#"button "Ask" commandfor="ask" command="show-modal"
      dialog id="ask" role="alertdialog" aria-label="Remove?":
        text "Gone forever."
        button "Remove" press=remove commandfor="ask" command="close"
        button "Cancel" commandfor="ask" command="close""#,
        ),
        (
            "web",
            r#"button "Sort" popovertarget="ways"
      view id="ways" popover="auto" role="menu":
        button role="menuitemcheckbox" aria-checked=wide popovertarget="ways" popovertargetaction="hide":
          text "By name"
          text "Ascending""#,
        ),
    ] {
        let build = |default: &str| {
            let src = format!("component App:\n  state wide = false\n  action changed(e: ToggleEvent):\n    wide = e.newState == \"open\"\n  action remove:\n    wide = false\n  view:\n    view{default}:\n      {body}\n");
            let path = files.write("wrapper.contract", &src);
            let contract::PortCompiled::Ordinary(plan, _) =
                compile_path_ported_for_target(&path, target)
                    .unwrap_or_else(|e| panic!("{body}: {e:?}"))
            else {
                panic!()
            };
            plan.encode()
        };
        assert!(
            build("") == build(r#" -exact-default-gap="-exact-system""#),
            "{body}"
        );
    }
}

#[test]
fn inherited_gap_points_to_the_stack() {
    for style in [r#"flex-wrap="wrap""#, r#"display="block""#] {
        let src = format!("component App:\n  view:\n    view -exact-default-gap=\"-exact-system\":\n      column {style}\n");
        assert_eq!(compile(&src).err().unwrap().span.line, 4);
    }
}

#[test]
fn control_faces_can_set_the_stack_default() {
    for face in [
        "button press=toggle",
        r#"link href="/""#,
        "details open=wide toggle=changed:\n      summary",
    ] {
        let src = format!("component App:\n  state wide = false\n  action toggle:\n    wide = !wide\n  action changed(e: ToggleEvent):\n    wide = !wide\n  view:\n    {face} -exact-default-gap=\"-exact-system\":\n        row:\n          text \"One\"\n          text \"Two\"\n");
        assert_eq!(spaced_nodes(&src).len(), 1, "{face}");
    }
}

#[test]
fn a_conditional_control_group_keeps_its_spacing() {
    for role in ["radiogroup", "tablist"] {
        let src = app(&format!(
            r#"row role=(wide ? "{role}" : "group") -exact-default-gap="-exact-system""#
        ));
        assert!(spaced_nodes(&src).is_empty());
    }
}
