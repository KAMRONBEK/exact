use super::exact_runner::{Event, Kernel, Runner};
use exact_plan::{bytecode::instructions, Opcode, Plan, Value};
use std::path::Path;

fn boot(plan: Plan) -> Runner {
    Runner::boot(plan, (), Kernel::with_monospace(), Default::default(), "/").unwrap()
}

fn press(runner: &mut Runner, button: &str) {
    let key = runner.kernel().find_by_test_id(button)[0];
    let view = runner.kernel().node_by_key(key).unwrap().id;
    runner.dispatch(view, Event::Press).unwrap();
}

#[test]
fn an_action_can_add_a_photo_to_a_picked_file_list() {
    let source = r#"component App:
  state taken: Picked[] = []
  action addTaken(p: Picked):
    taken = taken.concat([p with { name: "cover.jpg" }])
  action addOne(path: string):
    addTaken(Picked(name="a.jpg", path=path, type="image/jpeg", size=10, width=none, height=none, duration=none))
  view:
    button "Add" press=addOne("app:/tmp/a.jpg") testId="add"
"#;
    let mut runner = boot(contract::compile(source).unwrap());
    press(&mut runner, "add");
    let file = Value::record(vec![
        Value::str("app:/tmp/a.jpg"),
        Value::str("cover.jpg"),
        Value::str("image/jpeg"),
        Value::Number(10.),
        Value::Option(None),
        Value::Option(None),
        Value::Option(None),
    ]);
    assert_eq!(runner.slot("taken"), Some(&Value::list(vec![file])));

    let measurements = "width=none, height=none, duration=none";
    let short = source.replace(&format!(", {measurements}"), "");
    let error = contract::compile(&short).unwrap_err();
    assert_eq!(error.id, "type-record-missing", "{error}");
    assert!(error.message.contains(measurements), "{error}");
    let error = contract::compile(&short.replace(", size=10", "")).unwrap_err();
    assert!(error.message.contains("`size`"), "{error}");
    assert!(!error.message.contains("size=none"), "{error}");
}

#[test]
fn picked_actions_still_bind_positional_arguments_beside_named_fields() {
    let source = r#"component App:
  state label = ""
  action Picked(prefix: string, file: Picked):
    label = prefix + file.name
  provide:
    save = Picked("Saved ")
  view:
    Form()
component Form:
  inject:
    save: action(Picked)
  view:
    Photo(Picked=save, path="app:/photo.jpg")
component Photo(Picked: action(Picked), path: string):
  view:
    button "Save" testId="save" press=Picked(Picked(path=path, name="b.jpg", type="image/jpeg", size=4, width=some(2), height=some(1), duration=none))
"#;
    let mut runner = boot(contract::compile(source).unwrap());
    press(&mut runner, "save");
    assert_eq!(runner.slot("label"), Some(&Value::str("Saved b.jpg")));
    let lean = contract::lean::lean_components(source, "photo").unwrap();
    assert!(lean.contains(r#"("save", (.call "Picked" ["#), "{lean}");
    assert!(lean.contains(r#"(.record "Picked" .none"#), "{lean}");
}

const NESTED: &str = r#"component App:
  state result = 0
  action accept(n: number):
    result = n
  view:
    column:
      Parent(value=2, callback=accept)
      Parent(value=7, callback=accept)

component Parent:
  props:
    value: number
    callback: action
  state count = 0
  action forward(n: number):
    let next = n + count
    count = count + 1
    callback(next)
  view:
    Child(value=value, callback=forward)

component Child:
  props:
    value: number
    callback: action
  action tap:
    callback(value)
  view:
    button press=tap testId=`tap-${value}`:
      text "Tap"
"#;

#[test]
fn lean_distinguishes_action_props_from_value_captures() {
    let typed = NESTED.replace("callback: action", "callback: action(number)");
    for source in [NESTED, &typed] {
        let emitted = contract::lean::lean_components(source, "nested").unwrap();
        assert_eq!(emitted.matches("action := true").count(), 2);
        assert_eq!(emitted.matches("action := false").count(), 2);
    }
}

#[test]
fn only_dispatchable_lifted_actions_need_their_own_bodies() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../corpus/nested.contract");
    let (plan, map) = contract::compile_path_source_mapped(&path, NESTED).unwrap();
    let plan = Plan::decode(&plan.encode()).unwrap();
    assert_eq!(plan.actions.len(), 3);
    let mut ranges = std::collections::HashSet::new();
    plan.each_code(&mut |code| {
        ranges.insert(code);
    });
    assert_eq!(
        ranges.iter().map(|c| c.len as usize).sum::<usize>(),
        plan.code.len()
    );
    assert_eq!(plan.str(plan.actions[0].name), "accept");
    for handler in &plan.handlers {
        let action = plan.action(handler.action);
        assert!(plan.str(action.name).starts_with("tap#"));
        let mut lines = Vec::new();
        for op in instructions(plan.code(action.body)).map(Result::unwrap) {
            if op.op == Opcode::StoreSlot {
                let pc = (u64::from(handler.action.0) << 32) | op.pc as u64;
                let (_, (start, _)) = map.write(pc).unwrap();
                lines.push(start.line);
            }
        }
        assert_eq!(lines, [17, 4]);
    }
    let mut runner = boot(plan);
    for (button, expected) in [("tap-2", 2.), ("tap-7", 7.), ("tap-2", 3.)] {
        press(&mut runner, button);
        assert_eq!(runner.slot("result"), Some(&Value::Number(expected)));
    }
}

#[test]
fn forwarded_parameters_do_not_need_a_second_local() {
    let source = NESTED
        .replace(
            "component App:",
            "fn twice(x: number) -> number = x * 2\ncomponent App:",
        )
        .replace("callback(value)", "callback(twice(value))");
    let plan = contract::compile(&source).unwrap();
    let action = plan.action(plan.handlers[0].action);
    let ops: Vec<_> = instructions(plan.code(action.body))
        .map(|op| op.unwrap().op)
        .collect();
    // The function result and the computed sum each need one binding.
    assert_eq!(
        ops.iter().filter(|&&op| op == Opcode::BindLocal).count(),
        2,
        "{ops:?}"
    );
}

#[test]
fn framed_handlers_and_local_calls_retain_their_lifted_targets() {
    let source = r#"component App:
  view:
    column:
      Panel(label="left")
      Panel(label="right")

component Panel:
  props:
    label: string
  state count = 0
  action unused:
    count = 100
  action bump:
    count = count + 1
  view:
    column role="group":
      Control(label=label, go=bump)
      text `${count}`

component Control:
  props:
    label: string
    go: action()
  action forward:
    go()
  view:
    column:
      button press=go testId=label:
        text label
      button "Forward" press=forward
"#;
    let plan = Plan::decode(&contract::compile(source).unwrap().encode()).unwrap();
    assert_eq!(plan.actions.len(), 4);
    assert_eq!(plan.component_use_actions.len(), 2);
    let prop = plan.handlers[0].action;
    assert!(plan.component_action_prop(prop).is_some());
    let forward = plan.action(plan.handlers[1].action);
    let call = instructions(plan.code(forward.body))
        .map(Result::unwrap)
        .find(|op| op.op == Opcode::CallActionProp)
        .unwrap();
    assert_eq!(call.args[0], u64::from(prop.0));
    for (index, arg) in plan.component_use_actions.iter().enumerate() {
        assert_eq!(
            plan.str(plan.action(arg.target).name),
            format!("bump#{}", index + 1)
        );
    }
}

#[test]
fn mutation_completions_and_send_locations_survive_compaction() {
    let source = r#"component App:
  view:
    column:
      Form(amount=2)
      Form(amount=3)
component Form:
  props:
    amount: number
  mutation saved as shape string then finish
  state count = 0
  action finish:
    count = count + amount
  action submit:
    send saved = save(amount)
  view:
    button press=submit:
      text `${count}`
"#;
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../corpus/form.contract");
    let (plan, map) = contract::SourceMap::compile_path_source_capturing(
        &path,
        source,
        contract_lower::CaptureSites::Admission,
    )
    .unwrap();
    let map = map.unwrap();
    let plan = Plan::decode(&plan.encode()).unwrap();
    assert_eq!(plan.actions.len(), 4);
    for (i, mutation) in plan.mutations.iter().enumerate() {
        let then = plan.action(mutation.then.unwrap());
        assert_eq!(plan.str(then.name), format!("@then:saved#{}", i + 1));
        let id = plan.handlers[i].action;
        let send = instructions(plan.code(plan.action(id).body))
            .map(Result::unwrap)
            .find(|op| op.op == Opcode::Send)
            .unwrap();
        assert_eq!(send.args[0] as usize, i);
        assert_eq!(map.command(id, send.pc).unwrap().1.line, 14);
    }
}

#[test]
fn lifted_actions_capture_only_the_inputs_their_calls_read() {
    let source = r#"component App:
  state result = ""
  action record(tag: string, value: number):
    result = `${tag}=${value}`
  provide:
    scale = 3
    unused = 99
  view:
    column:
      Panel(step=2, base=5, save=record("save"), reset=record("reset"))
      text result

component Panel:
  props:
    step: number
    base: number
    save: action
    reset: action
  inject:
    scale: number
    unused: number
  state count = 0
  derive scaled = base * scale
  derive total = scaled + 1
  action bump:
    count = count + step
  action submit:
    if total > 0:
      commit(total)
  action commit(base: number):
    bump()
    save(base)
  action clear:
    reset(0)
  view:
    column:
      button press=bump testId="bump":
        text `${count}` testId="count"
      Leaf(run=submit)
      button "Clear" press=clear testId="clear"
      button "Submit" press=submit
      button "Commit" press=commit(0)

component Leaf:
  props:
    run: action
  action go:
    run()
  view:
    button "Go" press=go testId="go"
"#;
    let plan = Plan::decode(&contract::compile(source).unwrap().encode()).unwrap();
    let params = |name: &str| {
        let action = plan
            .actions
            .iter()
            .find(|a| plan.str(a.name) == name)
            .unwrap();
        action
            .params
            .iter()
            .map(|id| plan.str(plan.param(id).name))
            .collect::<Vec<_>>()
    };
    assert_eq!(params("bump#1"), ["@capture:1:0"]);
    assert_eq!(
        params("submit#1"),
        [
            "@capture:1:0",
            "@capture:1:1",
            "@capture:1:2",
            "@capture:1:a2:0"
        ]
    );
    let commit = params("commit#1");
    assert_eq!(commit.len(), 3);
    assert_eq!(commit[..2], ["@capture:1:0", "@capture:1:a2:0"]);
    assert_eq!(params("clear#1"), ["@capture:1:a3:0"]);
    assert_eq!(params("go#2").len(), 4);
    assert_eq!(
        plan.handlers.iter().map(|h| h.args.len).collect::<Vec<_>>(),
        [1, 4, 1, 4, 3]
    );
    let mut runner = boot(plan);
    for (id, result) in [("bump", ""), ("go", "save=16"), ("clear", "reset=0")] {
        press(&mut runner, id);
        assert_eq!(runner.slot("result"), Some(&Value::str(result)));
    }
    assert_eq!(runner.slot("count#1"), Some(&Value::Number(4.0)));
}

const LIST_ACTION: &str = r#"component App:
  state cards = ["A", "B"]
  state count = 0
  mutation saved as shape string
  action archive(e: ListActionEvent):
    send saved = archiveCards(e.keys)
  view:
    list:
      for card in cards key=card:
        button "Archive" id="archive" press=archive
"#;

#[test]
fn saved_list_actions_need_an_apple_target() {
    let path = Path::new("app.plan");
    for source in [
        LIST_ACTION.to_owned(),
        LIST_ACTION.replace("send saved = archiveCards(e.keys)", "count = e.keys.length"),
    ] {
        let bytes = contract::compile(&source).unwrap().encode();
        let plan = Plan::decode(&bytes).unwrap();
        for host in ["ios", "macos", "android", "linux", "windows", "web"] {
            let result = contract::check_plan_target(&plan, host, None, path);
            if matches!(host, "ios" | "macos") {
                result.unwrap();
            } else {
                let errors = result.expect_err(host);
                assert!(
                    errors.iter().any(|e| e.message.contains("ListActionEvent")),
                    "{errors:?}"
                );
            }
        }
    }
}

#[test]
fn web_reports_both_unsupported_declarations() {
    let path = Path::new("app.contract");
    let mut session = contract::CompileSession::new();
    let source = LIST_ACTION
        .replace("  state count = 0", "  state note = \"\"")
        .replace(
            "    list:",
            r#"    list:
      textarea bind=note keyboardDismissMode="interactive" aria-label="Note""#,
        );
    session.set_contract_overlay(path, source);
    let errors = session
        .check_target(path, Some("web"), &mut Default::default())
        .err()
        .unwrap();
    for name in ["ListActionEvent", "keyboardDismissMode"] {
        assert!(
            errors.iter().any(|e| e.message.contains(name)),
            "{errors:?}"
        );
    }
}

#[test]
fn repeated_list_buttons_keep_the_callers_row() {
    let source = LIST_ACTION
        .replace("    list:", "    list listStyle=\"none\":")
        .replace(
            r#"        button "Archive" id="archive" press=archive"#,
            r#"        row:
          Cell(onArchive=archive)
          Cell(onArchive=archive)
component Cell:
  props:
    onArchive: action(ListActionEvent)
  view:
    button "Archive" press=onArchive"#,
        );
    let local = source.replace("onArchive=archive", "").replace(
        "props:\n    onArchive: action(ListActionEvent)",
        "state count = 0\n  action onArchive(e: ListActionEvent):\n    count = e.keys.length",
    );
    for app in [source, local] {
        contract::compile_at_tier(&app, contract::ComponentTier::Frames).unwrap();
    }
}

#[test]
fn list_action_requires_a_direct_send() {
    let source = LIST_ACTION.replace(
        "send saved = archiveCards(e.keys)",
        "save(e.keys)\n  action save(keys: string[]):\n    send saved = archiveCards(keys)",
    );
    let error = contract::compile(&source).unwrap_err();
    assert!(error.message.contains("directly"), "{error}");
}

#[test]
fn list_action_requires_a_keyed_button_and_one_completion() {
    let path = std::path::Path::new("app.contract");
    let mut session = contract::CompileSession::new();
    let source = LIST_ACTION;
    session.set_contract_overlay(path, source);
    for host in ["ios", "macos", "web", "android", "windows", "linux"] {
        let result = session.check_target(path, Some(host), &mut Default::default());
        if matches!(host, "ios" | "macos") {
            result.unwrap();
        } else {
            let errors = result.err().expect("unsupported host");
            assert!(
                errors.iter().any(|e| e.message.contains("ListActionEvent")
                    && e.message.contains("press=archive(card.id)")),
                "{host} {errors:?}"
            );
        }
    }
    let send = "send saved = archiveCards(e.keys)";
    for body in [
        format!("if count == 0:\n      {send}"),
        format!("{send}\n    count = 1"),
    ] {
        let error = contract::compile(&source.replace(send, &body)).unwrap_err();
        assert!(
            error.message.contains("one terminal") && error.message.contains("synchronous"),
            "{error}"
        );
    }
    for mode in ["queue", "parallel"] {
        let error =
            contract::compile(&source.replace("shape string", &format!("shape string {mode}")))
                .unwrap_err();
        assert!(error.message.contains("one terminal"), "{error}");
    }
    let shared = source.replace(
        "  view:",
        "  action other:\n    send saved = archiveCards(cards)\n  view:",
    );
    assert!(contract::compile(&shared)
        .unwrap_err()
        .message
        .contains("own mutation"));
    let unkeyed = source.replace("list:\n      for card in cards key=card:\n        ", "");
    assert!(contract::compile(&unkeyed)
        .unwrap_err()
        .message
        .contains("keyed list row"));
    contract::compile(&source.replace(send, "count = e.keys.length")).unwrap();
    for assigning in [
        source.replace(
            send,
            &format!("if count == 0:\n      saved = none\n    {send}"),
        ),
        source.replace("  view:", "  action clear:\n    saved = none\n  view:"),
    ] {
        let error = contract::compile(&assigning).unwrap_err();
        assert!(error.message.contains("own mutation"), "{error}");
    }
    session.set_contract_overlay(path, source.replace(" press=archive", ""));
    let errors = session
        .check_target(path, Some("android"), &mut Default::default())
        .err()
        .expect("unused list action");
    assert!(errors.iter().any(|e| e.message.contains("ListActionEvent")));
    let styled = source.replace("        button", "        row:\n          button").trim_end().to_owned() + " background-color=\"-exact-system-red\":\n            :disabled:\n              opacity=0.5\n";
    session.set_contract_overlay(path, styled.clone());
    session
        .check_target(path, Some("ios"), &mut Default::default())
        .unwrap();
    assert!(!contract::compile_warned(&styled)
        .1
        .iter()
        .any(|w| w.id == "lower-state-dead"));
    let nested = source.replace(
        "        button",
        r#"        scroll height=68 swipeContent="row" swipeTrailing="archive":
          row id="row"
          for item in cards key=item:
            button"#,
    );
    assert!(contract::compile(&nested)
        .unwrap_err()
        .message
        .contains("keyed list row"));
}

#[test]
fn a_forwarded_list_action_withdraws_and_renews_the_delete_request() {
    use exact_engine_api::{Engine, Reply, Verdict, Viewport};
    use exact_kernel_style::PropId;
    let source = r#"source archiveCards(keys: string[]) -> string:
  url "https://example.invalid/archive"
  method "POST"
  body json
component App:
  mutation saved as shape string
  action archive(e: ListActionEvent):
    send saved = archiveCards(e.keys)
  view:
    list listStyle="inset-grouped" height=200:
      for sectionKey in ["S"] key=sectionKey:
        section:
          for card in ["B"] key=card:
            Card(onDelete=archive)
component Card:
  props:
    onDelete: action
  view:
    row delete=onDelete testId="card":
      text "B"
      button "Also" press=onDelete testId="also"
"#;
    let unkeyed = source.replace("          for card in [\"B\"] key=card:\n  ", "");
    assert!(contract::compile(&unkeyed)
        .unwrap_err()
        .message
        .contains("keyed list row"));
    let plan = contract::compile(source).unwrap();
    let close = plan
        .bindings
        .iter()
        .find(|b| b.kind == exact_plan::BindingKind::Prop && b.id == PropId::ScrollLeft as u16)
        .unwrap()
        .expr;
    let mut engine = super::exact_runner::from_plan_viewport(
        plan,
        1,
        Viewport {
            width: 390.,
            height: 600.,
            font: 16.,
        },
    )
    .unwrap();
    engine.open("/").unwrap();
    let closed = |engine: &exact_core_engine::CoreEngine| {
        let styles = engine.style_snapshot().unwrap();
        let row = styles
            .view_node(styles.find_views_by_test_id("card")[0])
            .unwrap();
        styles.eval_at_view(row.parent.unwrap(), close).unwrap()
    };
    for button in ["card-delete", "also"] {
        assert_eq!(closed(&engine), Value::some(Value::Number(0.)));
        engine
            .dispatch_test_id_event(button, exact_plan::EventKind::Press, None)
            .unwrap();
        assert_eq!(closed(&engine), Value::Option(None));
        let [work] = engine.take_work().try_into().ok().expect("one request");
        assert_eq!(work.body, br#"{"keys":["B"]}"#);
        let failed = Reply::Response {
            status: 500,
            headers: vec![],
            body: vec![],
        };
        assert_eq!(engine.deliver(&work.capability, failed), Verdict::Accepted);
        assert_eq!(closed(&engine), Value::some(Value::Number(0.)));
    }
}
