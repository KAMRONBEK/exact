#[test]
fn compiled_package_calls_keep_their_full_records_without_contract_calls() {
    use exact_module_schema::local;
    let app = crate::diagnostics::App::new();
    app.write("app.json", r#"{"app":{"id":"test.notify","name":"Reminders"},"packages":["@exact/notifications","@exact/clipboard"],"grants":["notifications.deliver","clipboard.write"]}"#);
    app.write(
        "app.rs",
        "use exact_packages::notifications::schedule_local;
use exact_packages::clipboard::write_text;
",
    );
    let entry = app.write(
        "app.contract",
        "component App:
  resource val = remind() as shape string
  view:
    text val
",
    );
    let plan = contract::compile_path(&entry).unwrap();
    for (op, width) in [("scheduleLocal", 11), ("writeText", 4)] {
        let row = plan
            .modules
            .iter()
            .find(|m| plan.str(m.declared) == op)
            .unwrap();
        let param = plan.source(row.source).params.iter().next().unwrap();
        let ty = plan.source_params[param.0 as usize].ty;
        assert_eq!(plan.types[ty.0 as usize].fields.len, width, "{op}");
    }
    assert!(local::routed_reminders(&plan));
    assert!(local::timed_reminders(&plan));
}

#[test]
fn a_compiled_module_uses_the_library_source_and_keeps_its_declared_types() {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"test.cards","name":"Cards"},"packages":["local/cards"]}"#,
    );
    app.write(
        "modules/cards/module.contract",
        "type Card = { title: string }\nmodule:\n  read lookup(query: string) -> Card\n",
    );
    app.write(
        "modules/cards/app.rs",
        "exact_app::export!(Cards: lookup);\n",
    );
    let entry = app.write("app.contract", "use lookup, Card from \"local/cards\"\ntype CardRow = { id: number }\ncomponent App:\n  resource card = lookup(query=\"abc\") as shape Card\n  view:\n    text card.title\n");
    let plan = contract::compile_path(&entry).unwrap();
    assert!(
        plan.modules.is_empty(),
        "a library call must not open a platform provider"
    );
    for host in ["ios", "android", "web"] {
        contract::compile_path_for_build(&entry, Default::default(), Some(host)).unwrap();
    }
    let plans = contract::app_code_plans(&app.0, Some(&plan), None).unwrap();
    let generated =
        exact_library_build::codegen::types_source(&app.0.join("modules/cards"), &plans).unwrap();
    assert!(!generated.contains("pub id: f64"));
    assert!(generated.contains("struct LookupOptions"));
    assert!(generated.contains("struct Card"));
    assert_eq!(
        exact_library_build::sources(&app.0, exact_library_build::Host::Hostless).unwrap(),
        ["local/cards.lookup"]
    );
}

#[test]
fn two_rust_providers_link_beside_the_apps_own_library() {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"test.cards","name":"Cards"},"packages":["local/deck","local/score"]}"#,
    );
    app.write("app.rs", "exact_app::export!(App: player);\n");
    for (name, fun) in [("deck", "deal"), ("score", "points"), ("unused", "unused")] {
        app.write(
            &format!("modules/{name}/module.contract"),
            &format!("module:\n  read {fun}() -> number\n"),
        );
        app.write(
            &format!("modules/{name}/app.rs"),
            &format!("exact_app::export!(Provider: {fun});\n"),
        );
    }
    assert_eq!(
        exact_library_build::sources(&app.0, exact_library_build::Host::Hostless).unwrap(),
        ["player", "local/deck.deal", "local/score.points"]
    );
}

#[test]
fn a_provider_keeps_the_declared_stream_capacity() {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"test.counter","name":"Counter"},"packages":["local/counter"]}"#,
    );
    app.write(
        "modules/counter/module.contract",
        "module:\n  stream ticks: number lossless(3)\n",
    );
    app.write("modules/counter/app.rs", "exact_app::export!(Counter: ticks);\nimpl Counter { async fn ticks(&self, out: EveryStream<f64>) {} }");
    let entry = app.write("app.contract", "use ticks from \"local/counter\"\ncomponent App:\n  resource tick = ticks() as shape number\n  view:\n    text `${tick}`\n");
    let plan = contract::compile_path(&entry).unwrap();
    let plans = contract::app_code_plans(&app.0, Some(&plan), None).unwrap();
    let generated =
        exact_library_build::codegen::types_source(&app.0.join("modules/counter"), &plans).unwrap();
    assert!(generated.contains("open_with_capacity(3)"));

    app.write("modules/counter/app.rs", "exact_app::export!(Counter: ticks);\nimpl Counter { async fn ticks(&self, out: Stream<f64>) {} }");
    let why = exact_library_build::codegen::types_source(&app.0.join("modules/counter"), &plans)
        .unwrap_err();
    assert!(
        why.contains("ticks") && why.contains("EveryStream"),
        "{why}"
    );
}

#[test]
fn a_module_must_answer_its_own_operations() {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"test.cards","name":"Cards"},"packages":["local/deck","local/score"]}"#,
    );
    for (name, operation, wrong) in [("deck", "deal", "points"), ("score", "points", "deal")] {
        app.write(
            &format!("modules/{name}/module.contract"),
            &format!("module:\n  read {operation}() -> number\n"),
        );
        app.write(
            &format!("modules/{name}/app.rs"),
            &format!("exact_app::export!(Provider: {wrong});\n"),
        );
    }
    app.write(
        "app.contract",
        "use deal from \"local/deck\"\ncomponent App:\n  resource card = deal() as shape number\n  view:\n    text card\n",
    );
    let why = contract::app_code_plans(&app.0, None, None)
        .err()
        .expect("providers exchanged");
    assert!(why.contains("local/deck") && why.contains("deal"), "{why}");
}

#[test]
fn compiled_operations_require_the_grants_in_their_declaration() {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"test.cards","name":"Cards"},"packages":["local/deck"]}"#,
    );
    app.write(
        "modules/deck/module.contract",
        "module:\n  requires clipboard.write\n  read deal() -> number\n",
    );
    app.write("modules/deck/app.rs", "exact_app::export!(Deck: deal);\n");
    let entry = app.write("app.contract", "use deal from \"local/deck\"\ncomponent App:\n  resource card = deal() as shape number\n  view:\n    text card\n");
    for host in ["ios", "android", "macos", "windows", "linux", "web"] {
        let errors = contract::compile_path_for_build(&entry, Default::default(), Some(host))
            .err()
            .unwrap_or_default();
        assert!(
            errors.iter().any(|e| e.code == "manifest-grant-missing"
                && e.name.as_deref() == Some("clipboard.write")),
            "{host}: {errors:?}"
        );
    }
    app.write("app.json", r#"{"app":{"id":"test.cards","name":"Cards"},"packages":["local/deck"],"grants":["clipboard.write"]}"#);
    contract::compile_path_for_build(&entry, Default::default(), Some("web")).unwrap();
}

#[test]
fn a_module_cannot_answer_an_undeclared_app_source() {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"test.cards","name":"Cards"},"packages":["local/deck"]}"#,
    );
    app.write(
        "modules/deck/module.contract",
        "module:\n  read deal() -> number\n",
    );
    app.write(
        "modules/deck/app.rs",
        "exact_app::export!(Deck: deal, player);\n",
    );
    app.write("app.contract", "use deal from \"local/deck\"\ncomponent App:\n  resource card = deal() as shape number\n  resource name = player() as shape string\n  view:\n    text name\n");
    let why = contract::app_code_plans(&app.0, None, None)
        .err()
        .expect("undeclared export");
    assert!(
        why.contains("local/deck") && why.contains("player"),
        "{why}"
    );
}

#[test]
fn the_same_operation_in_two_packages_keeps_two_owners() {
    let app = crate::diagnostics::App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"test.cards","name":"Cards"},"packages":["local/deck","local/hand"]}"#,
    );
    for name in ["deck", "hand"] {
        app.write(
            &format!("modules/{name}/module.contract"),
            "module:\n  read deal() -> number\n",
        );
        app.write(
            &format!("modules/{name}/app.rs"),
            "exact_app::export!(Deck: deal);\n",
        );
    }
    let entry = app.write("app.contract", "use deal as left from \"local/deck\"\nuse deal as right from \"local/hand\"\ncomponent App:\n  resource first = left() as shape number\n  resource second = right() as shape number\n  view:\n    text first + second\n");
    let plan = contract::compile_path(&entry).unwrap();
    let names = exact_library_build::sources(&app.0, exact_library_build::Host::Hostless).unwrap();
    assert_eq!(names, ["local/deck.deal", "local/hand.deal"]);
    let plans = contract::app_code_plans(&app.0, Some(&plan), None).unwrap();
    for name in names {
        assert!(plan
            .app_sources()
            .any(|source| plan.str(source.name) == name));
        let (package, _) = name.split_once('.').unwrap();
        let root = app
            .0
            .join("modules")
            .join(package.strip_prefix("local/").unwrap());
        let generated = exact_library_build::codegen::types_source(&root, &plans).unwrap();
        assert!(generated.contains(&name));
    }
}

#[test]
fn installed_process_keeps_the_exact_program_list_for_dynamic_calls() {
    let app = crate::diagnostics::App::new();
    app.write("app.json", r#"{"app":{"id":"test.build","name":"Builder"},"packages":["local/process"],"grants":["process.run git","process.run /usr/bin/node"]}"#);
    for (file, text) in exact_module_schema::local::install::files("process").unwrap() {
        app.write(&format!("modules/process/{file}"), &text);
    }
    let entry = app.write(
        "app.contract",
        include_str!("../../../../../modules/schema/src/local/install/process/build.contract")
            .replace("command=\"node\"", "command=\"/usr/bin/node\"")
            .as_str(),
    );
    let plan = contract::compile_path(&entry).unwrap();
    assert!(plan.modules.is_empty());
    let plans = contract::app_code_plans(&app.0, Some(&plan), Some("linux")).unwrap();
    let types =
        exact_library_build::codegen::types_source(&app.0.join("modules/process"), &plans).unwrap();
    assert!(types.contains("struct CloseInputOptions"));
    assert!(types.contains("struct WriteInputOptions"));
    assert!(types.contains(r#"PROCESS_PROGRAMS: &[&str] = &["git", "/usr/bin/node"]"#));
}

#[test]
fn a_compiled_unit_call_runs_as_a_send() {
    let app = crate::diagnostics::App::new();
    app.write("app.json", r#"{"app":{"id":"test.sums","name":"Sums"},"packages":["local/process"],"grants":["process.run bc"]}"#);
    for (file, text) in exact_module_schema::local::install::files("process").unwrap() {
        app.write(&format!("modules/process/{file}"), &text);
    }
    let entry = app.write(
        "app.contract",
        include_str!("../../../../../modules/schema/src/local/install/process/sums.contract"),
    );
    let plan = contract::compile_path(&entry).unwrap();
    let sent = plan
        .actions
        .iter()
        .flat_map(|action| exact_plan::bytecode::instructions(plan.code(action.body)))
        .flatten()
        .any(|instruction| {
            instruction.op == exact_plan::Opcode::Send
                && plan.str(exact_plan::StrId(instruction.args[1] as u32))
                    == "local/process.closeInput"
        });
    assert!(sent);
}
