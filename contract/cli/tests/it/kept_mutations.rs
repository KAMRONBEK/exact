use super::diagnostics::App;

const APP: &str = r#"source buy() -> string:
  url "https://shop.example/orders/{operation}"
  method "POST"
component App:
  mutation bought as shape string keep 5m
  derive reference = operation(bought)?.id ?? ""
  action buy:
    send bought = buy()
  view:
    text reference
"#;

#[test]
fn hosts_without_a_folder_refuse_kept_mutations_at_the_declaration() {
    let app = App::new();
    let path = app.write("app.contract", APP);
    for target in ["tvos"] {
        let errors = contract::CompileSession::new()
            .check_target(&path, Some(target), &mut Default::default())
            .err()
            .expect(target);
        assert_eq!(errors.len(), 1, "{target}: {errors:?}");
        let e = &errors[0];
        assert_eq!(e.id, "lower-keep-target", "{target}: {e:?}");
        assert_eq!(e.span.line, 5, "{target}: {e:?}");
        assert!(e.message.contains("Remove `keep`"));
    }
    let plan = contract::compile(APP).unwrap();
    let errors = contract::check_plan_target(&plan, "watchos", None, &path).unwrap_err();
    assert_eq!(errors[0].id, "lower-keep-target");
}

#[test]
fn hosts_with_a_folder_accept_kept_mutations() {
    let app = App::new();
    let path = app.write("app.contract", APP);
    for target in ["web", "linux", "ios", "macos", "windows", "android"] {
        contract::CompileSession::new()
            .check_target(&path, Some(target), &mut Default::default())
            .unwrap_or_else(|error| panic!("{target}: {error:?}"));
    }
}

#[test]
fn sign_in_requires_an_owner_and_accepts_the_repair() {
    let app = App::new();
    let path = app.write("app.contract", APP);
    app.write(
        "app.json",
        include_str!("../../../tests/fixtures/account/app.json"),
    );
    let report = contract::check_path(&path);
    let e = &report
        .diagnostics
        .iter()
        .find(|d| !d.error.is_warning())
        .expect("owner required")
        .error;
    assert_eq!(e.id, "type-keep-owner-required", "{e:?}");
    assert_eq!(e.span.line, 5);
    assert!(e.message.contains("Add `for`"));
    let repaired = APP.replace("keep 5m", "keep 5m for some(\"account\")");
    app.write("app.contract", &repaired);
    let report = contract::check_path(&path);
    assert!(report.ok, "{:?}", report.diagnostics);
}

#[test]
fn authored_operation_names_keep_their_meaning() {
    for src in [
        "fn operation(value: string) -> string = value\ncomponent App:\n  view:\n    text operation(\"ok\")\n",
        "component App:\n  state item = \"ok\"\n  action operation(value: string):\n    item = value\n  view:\n    button \"Go\" press=operation(item)\n",
        "component App:\n  state item = \"\"\n  action go(value: string):\n    item = value\n  view:\n    Child(operation=go)\ncomponent Child:\n  props:\n    operation: action(string)\n  view:\n    button \"Go\" press=operation(\"ok\")\n",
        "component operation:\n  view:\n    text \"ok\"\n",
    ] {
        contract::compile(src).unwrap_or_else(|e| panic!("{src}: {e:?}"));
        let with_mutation = src.replacen(
            "  view:",
            "  mutation saved as shape string keep 1s\n  view:",
            1,
        );
        contract::compile(&with_mutation).unwrap_or_else(|e| panic!("{with_mutation}: {e:?}"));
    }
}

#[test]
fn an_operation_parameter_is_an_ordinary_request_argument() {
    let source = r#"source read(operation: string) -> string:
  url "https://shop.example/{operation}"
component App:
  resource value = read("item") as shape string
  view:
    text value
"#;
    let plan = contract::compile(source).unwrap();
    contract::check_plan_target(&plan, "ios", None, std::path::Path::new("app.plan")).unwrap();
    let request = plan.fetch_named("read").unwrap();
    assert_eq!(plan.str(request.url), "https://shop.example/{operation}");
    assert_eq!(
        plan.fetch_parts(request.params).collect::<Vec<_>>(),
        [("operation", "")]
    );
}

#[test]
fn a_root_kept_mutation_has_the_same_plan_with_a_component_scenario() {
    let before = contract::compile(APP).unwrap();
    let source = format!(
        "{APP}\ncomponent Counter:\n  view:\n    text \"Counter\"\nassert Counter():\n  expect true\n"
    );
    let after = contract::compile(&source).unwrap();
    assert_eq!(before.encode(), after.encode());
}

#[test]
fn a_saved_plan_cannot_drop_its_kept_rows() {
    let mut plan = contract::compile(APP).unwrap();
    plan.kept_mutations.clear();
    for slot_only in [false, true] {
        if slot_only {
            let literal = plan.strings.iter().position(|s| s == "buy").unwrap();
            for fetch in &mut plan.fetches {
                fetch.url = exact_plan::StrId(literal as u32);
            }
        } else {
            for slot in &mut plan.slots {
                slot.name = plan.mutations[0].name;
            }
        }
        let errors =
            contract::check_plan_target(&plan, "ios", None, std::path::Path::new("app.plan"))
                .unwrap_err();
        assert_eq!(errors[0].id, "lower-keep-plan");
        plan = contract::compile(APP).unwrap();
        plan.kept_mutations.clear();
    }
}

#[test]
fn a_drawer_named_operation_keeps_its_arguments() {
    let src = "type Hud = {frames: number}\ncomponent App:\n  state level = 2\n  resource status = exactSurface(\"operation\") as shape Hud\n  view:\n    canvas surface=operation(level) width=10 height=10\n";
    let plan = contract::compile(src).unwrap();
    assert_eq!(plan.str(plan.surfaces[0].name), "operation");
    assert_eq!(plan.surfaces[0].args.len, 1);
    assert!(
        exact_plan::bytecode::instructions(plan.code(plan.surface_args[0].expr))
            .flatten()
            .any(|s| s.op == exact_plan::Opcode::LoadSlot)
    );
}

#[test]
fn a_preview_keeps_the_authored_root() {
    let app = App::new();
    let path = app.write("app.contract", APP);
    let src = format!("{APP}\npreview \"App\":\n  App()\n");
    let report = contract::verify_previews_path_json(&path, None, Some(&src)).unwrap();
    assert_eq!(report["ok"], true, "{report}");
}

#[test]
fn a_terminal_refuses_kept_mutations() {
    let app = App::new();
    let path = app.write("terminal.contract", APP);
    let errors = contract::compile_path_terminal(&path).unwrap_err();
    assert_eq!(errors[0].id, "lower-keep-target", "{errors:?}");
}

#[test]
fn hostless_authored_tests_accept_kept_mutations() {
    let app = App::new();
    let path = app.write("app.contract", APP);
    let mut session = contract::CompileSession::for_test(None);
    session.compile_path_mapped(&path).unwrap();
    session
        .compile_path_captured(&path, contract_lower::CaptureSites::Verification)
        .unwrap();
}

#[test]
fn operation_reads_in_action_requires() {
    let src = APP.replace(
        "  action buy:\n",
        "  action buy:\n    requires operation(bought) == none\n",
    );
    contract::compile(&src).unwrap();
}

#[test]
fn operation_reads_in_timer_time() {
    let src = APP.replace(
        "  view:\n",
        "  task later mount:\n    after(operation(bought)?.since ?? 1, buy)\n  view:\n",
    );
    contract::compile(&src).unwrap();
}

#[test]
fn a_root_inject_default_supplies_the_owner() {
    let src = APP
        .replace(
            "component App:\n",
            "component App:\n  inject:\n    accountId: string = \"account\"\n",
        )
        .replace("keep 5m", "keep 5m for accountId");
    let plan = contract::compile(&src).unwrap();
    let ops: Vec<_> = exact_plan::bytecode::instructions(plan.code(plan.kept_mutations[0].owner))
        .map(Result::unwrap)
        .collect();
    assert_eq!(ops[0].op, exact_plan::Opcode::Str);
    assert_eq!(
        plan.str(exact_plan::StrId(ops[0].args[0] as u32)),
        "account"
    );
}

#[test]
fn a_kept_send_refuses_a_graphql_subscription() {
    let app = App::new();
    let src = APP.replace("method \"POST\"", "graphql \"subscription { bought }\"");
    let path = app.write("app.contract", &src);
    let error = contract::compile_path(&path).unwrap_err();
    assert_eq!(error.id, "type-keep-source", "{error:?}");
}

#[test]
fn the_component_query_omits_operation_slots() {
    let file = contract_syntax::parse(APP).unwrap();
    assert_eq!(
        contract::why_json(&file, "App")["matches"][0]["states"],
        serde_json::json!([])
    );
}

#[test]
fn kept_secrets_are_headers_only() {
    let app = App::new();
    for (source, expected) in [
        (
            APP.replace(
                "/orders/{operation}",
                "/orders/{secret:device.key}/{operation}",
            ),
            "never the URL",
        ),
        (
            APP.replace(
                "  method \"POST\"",
                "  method \"POST\"\n  body \"{secret:device.key}\"",
            ),
            "only body",
        ),
    ] {
        let path = app.write("app.contract", &source);
        let errors = contract::CompileSession::new()
            .check_target(&path, Some("linux"), &mut Default::default())
            .err()
            .expect("the source is refused");
        assert!(
            errors.iter().any(|e| e.message.contains(expected)),
            "{errors:?}"
        );
    }
}
