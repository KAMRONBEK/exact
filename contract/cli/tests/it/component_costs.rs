//! The cost file describes only the plan chosen for publication (LLP 1243.002 D4).
use super::diagnostics::{diagnostics, App};
use serde_json::Value;
use std::{fs, process::Command};

fn rows(app: &App) -> Vec<Value> {
    let text = fs::read_to_string(app.0.join("costs.jsonl")).unwrap();
    let rows: Vec<Value> = text
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(rows[0]["version"], 1);
    assert_eq!(rows.last().unwrap()["kind"], "total");
    rows
}

fn row<'a>(rows: &'a [Value], kind: &str, name: &str) -> &'a Value {
    let mut matches = rows
        .iter()
        .filter(|r| r["kind"] == kind && r["name"] == name);
    let first = matches
        .next()
        .unwrap_or_else(|| panic!("missing {kind} {name} in {rows:?}"));
    assert_eq!(matches.next(), None);
    first
}

#[test]
fn costs_follow_the_chosen_plan_and_the_blocking_child() {
    let app = App::new();
    let source = r#"component App:
  provide:
    accent = "blue"
  view:
    column:
      Wrap(active=true):
        Box(pad="8px")
        Box(pad="12px")
        Scope(tag="x")
        Scope(tag="y")
component Wrap(active: bool):
  slot
  view:
    if active:
      column padding=4:
        children
    else:
      column padding=8:
        children
component Box(pad: string):
  view:
    column padding=pad:
      text "ok"
component Scope(tag: string):
  provide:
    accent = tag
  view:
    Mid()
component Mid:
  view:
    Leaf()
component Leaf:
  inject:
    accent: string
  view:
    text accent
"#;
    for (provider, reason) in [
        ("accent", "local-provider"),
        ("other", "provider-not-state"),
    ] {
        app.write(
            "app.contract",
            &source.replace("accent = tag", &format!("{provider} = tag")),
        );
        let mut args = vec![
            "app.contract",
            "--target",
            "web",
            "--json",
            "--map",
            "-o",
            "a.plan",
        ];
        let plain = app.run(&args);
        assert!(diagnostics(&plain, 0).is_empty());
        let plan = fs::read(app.0.join("a.plan")).unwrap();
        args.extend(["--costs", "costs.jsonl"]);
        let built = app.run(&args);
        assert!(diagnostics(&built, 0).is_empty());
        assert_eq!(fs::read(app.0.join("a.plan")).unwrap(), plan);
        let rows = rows(&app);
        let mid = row(&rows, "component", "Mid");
        assert_eq!(mid["copied"], 2);
        assert_eq!(mid["reason"], "nested-dag-pruned");
        assert_eq!(row(&rows, "size", "Mid")["bytes"], 0);
        let child = &mid["blocker"];
        assert_eq!(child["name"], "Leaf");
        assert_eq!(child["line"], 31);
        assert_eq!(child["reason"], reason);
        assert_eq!(child["input"]["name"], "accent");
        assert_eq!(child["input"]["line"], 34);
        assert_eq!(row(&rows, "call", "Mid")["copied"], 2);
        let style = &row(&rows, "component", "Box")["blocker"];
        assert_eq!(style["name"], "padding");
        assert_eq!(style["argument"], "pad");
        assert_eq!(style["line"], 22);
        let first = rows
            .iter()
            .find(|r| r["kind"] == "call" && r["line"] == 7)
            .unwrap();
        assert_eq!(first["argument"]["name"], "pad");
        assert_eq!(first["argument"]["line"], 7);
        let scope = &row(&rows, "component", "Scope")["blocker"];
        assert_eq!(scope["name"], provider);
        assert_eq!(scope["line"], 26);
        assert_eq!(row(&rows, "component", "Leaf")["shared"], 2);
        let leaf = row(&rows, "size", "Leaf");
        assert_eq!(leaf["body"], "shared");
        assert_eq!(leaf["nodes"], 1);
        assert!(leaf["bytes"].as_u64().unwrap() > 0);
        assert_eq!(row(&rows, "size", "Box")["nodes"], 4);
        let total = rows.last().unwrap();
        assert_eq!(total["bytes"], plan.len());
        assert_eq!(
            total["nodes"],
            exact_plan::Plan::decode(&plan).unwrap().nodes.len()
        );
        for field in ["nodes", "bytes"] {
            let sum: u64 = rows[..rows.len() - 1]
                .iter()
                .filter_map(|r| r[field].as_u64())
                .sum();
            assert_eq!(sum, total[field]);
        }
    }
}

#[test]
fn check_costs_locate_an_import_and_keep_json_separate() {
    let app = App::new();
    app.write(
        "app.contract",
        "use Card from \"./card.contract\"\ncomponent App:\n  view:\n    Card()\n",
    );
    app.write(
        "card.contract",
        "component Card:\n  view:\n    text \"ok\"\n",
    );
    let check = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_contract"))
            .current_dir(&app.0)
            .args(["check", "app.contract", "--json"])
            .args(args)
            .output()
            .unwrap()
    };
    let plain = check(&[]);
    assert!(plain.status.success(), "{plain:?}");
    let with = check(&["--costs", "costs.jsonl"]);
    assert!(with.status.success(), "{with:?}");
    assert_eq!(plain.stdout, with.stdout);
    assert!(with.stderr.is_empty());
    let rows = rows(&app);
    let card = row(&rows, "component", "Card");
    assert_eq!(card["file"], "card.contract");
    assert_eq!(card["line"], 1);
    let call = row(&rows, "call", "Card");
    assert_eq!(call["file"], "app.contract");
    assert_eq!(call["line"], 4);
    assert_eq!(call["decision"], "copied");
    assert!(!check(&["--costs", "--json"]).status.success());
    assert!(!check(&["--costs", "app.contract"]).status.success());
    assert!(check(&[]).status.success());
}

#[test]
fn a_lowering_refusal_leaves_only_the_new_admission() {
    let app = App::new();
    let source = "component App:\n  view:\n    column:\n      Card()\n      Card()\ncomponent Card:\n  view:\n    text \"Hi\" width=8\n";
    let run = || {
        app.run(&[
            "app.contract",
            "--target",
            "web",
            "--json",
            "--errors-only",
            "--costs",
            "costs.jsonl",
        ])
    };
    app.write("app.contract", source);
    assert!(diagnostics(&run(), 0).is_empty());
    rows(&app);
    app.write(
        "app.contract",
        &source.replace("8", "\"oops\"").replace("Card", "Broken"),
    );
    assert_eq!(diagnostics(&run(), 1)[0]["id"], "lower-attr-value");
    let text = fs::read_to_string(app.0.join("costs.jsonl")).unwrap();
    let partial: Vec<Value> = text
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(partial[0]["version"], 1);
    assert_eq!(row(&partial, "component", "Broken")["shared"], 2);
    assert_eq!(partial.last().unwrap()["kind"], "call");
    assert_eq!(partial.len(), 5);
    app.write("app.contract", "bad\n");
    assert_eq!(
        diagnostics(&run(), 1)[0]["id"],
        "syntax-expected-declaration"
    );
    let header = fs::read_to_string(app.0.join("costs.jsonl")).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&header).unwrap(), partial[0]);
}

#[test]
fn a_call_in_another_placement_can_be_the_only_copy() {
    let app = App::new();
    app.write(
        "app.contract",
        r#"component App:
  view:
    column:
      Card()
      Card()
      column id="test" popover="manual":
        Card()
component Card:
  view:
    text "Hi"
"#,
    );
    let out = app.run(&[
        "app.contract",
        "--target",
        "web",
        "--json",
        "--costs",
        "costs.jsonl",
    ]);
    assert!(diagnostics(&out, 0).is_empty());
    let rows = rows(&app);
    let card = row(&rows, "component", "Card");
    assert_eq!(card["decision"], "mixed");
    assert_eq!(card["shared"], 2);
    assert_eq!(card["copied"], 1);
    let copy = rows
        .iter()
        .find(|r| r["kind"] == "call" && r["copied"] == 1)
        .unwrap();
    assert_eq!(copy["line"], 7);
    assert_eq!(copy["reason"], "insufficient-context-uses");
    for body in ["copied", "shared"] {
        let size = rows
            .iter()
            .find(|r| r["kind"] == "size" && r["body"] == body)
            .unwrap();
        assert_eq!(size["nodes"], 1);
    }
}

/// The target build, and the number of calls its plan stores.
fn built(app: &App, source: &str) -> (Vec<Value>, exact_plan::Plan) {
    app.write("app.contract", source);
    let args = ["app.contract", "--target", "web", "--json", "-o", "a.plan"];
    let out = app.run(&[&args[..], &["--costs", "costs.jsonl"]].concat());
    assert!(diagnostics(&out, 0).is_empty());
    let plan = exact_plan::Plan::decode(&fs::read(app.0.join("a.plan")).unwrap()).unwrap();
    (rows(app), plan)
}

#[test]
fn equal_arguments_of_many_calls_count_once() {
    let app = App::new();
    let call = "      Card(a=\"one\", b=\"two\", c=\"three\", d=\"four\")\n";
    let card = "component Card(a: string, b: string, c: string, d: string):\n  view:\n    column:\n      text a\n      text b\n      text c\n      text d\n";
    let source = |calls| {
        format!(
            "component App:\n  view:\n    column:\n{}{card}",
            call.repeat(calls)
        )
    };
    let call_bytes = |calls| {
        let (rows, plan) = built(&app, &source(calls));
        assert_eq!(plan.component_uses.len(), calls);
        assert_eq!(plan.args.len(), 4);
        row(&rows, "size", "Card")["call_bytes"].as_u64().unwrap()
    };
    let (some, more) = (call_bytes(10), call_bytes(200));
    // Each further call stores its own record and no arguments.
    let record = exact_plan::ComponentUsesRow::WIRE_BYTES as u64;
    assert_eq!(more - some, 190 * record);
}

#[test]
fn a_body_compiled_for_two_placements_counts_its_calls_as_stored() {
    let app = App::new();
    let (rows, plan) = built(
        &app,
        r#"component App:
  view:
    column:
      Card(a="1")
      Card(a="2")
      Card(a="3")
      column id="test" popover="manual":
        Card(a="4")
        Card(a="5")
        Card(a="6")
component Card(a: string):
  view:
    column:
      Leaf(a=a)
      Leaf(a="x")
component Leaf(a: string):
  view:
    column:
      text a
      text a
"#,
    );
    // `Card` has a body for each placement, and both call `Leaf` twice.
    assert_eq!(plan.component_defs.len(), 3);
    assert_eq!(row(&rows, "component", "Leaf")["shared"], 4);
    let shared: u64 = ["Card", "Leaf"]
        .iter()
        .map(|name| row(&rows, "component", name)["shared"].as_u64().unwrap())
        .sum();
    assert_eq!(shared, plan.component_uses.len() as u64);
}

#[test]
fn a_call_pays_for_the_arguments_of_the_action_it_passes() {
    let app = App::new();
    let (rows, plan) = built(
        &app,
        r#"component App:
  state taps = 0
  action add(step: number):
    taps = taps + step
  view:
    column:
      text `${taps}`
      Retry(label="A", retry=add(2))
      Retry(label="B", retry=add(5))
component Retry(label: string, retry: action):
  view:
    button press=retry appearance="none":
      text label
"#,
    );
    // Each call passes a label and a step, and no other use has the same ones.
    let call = exact_plan::ComponentUsesRow::WIRE_BYTES
        + exact_plan::ComponentUseFramesRow::WIRE_BYTES
        + exact_plan::ComponentUseActionsRow::WIRE_BYTES
        + 2 * exact_plan::ArgsRow::WIRE_BYTES;
    assert_eq!(plan.component_use_actions.len(), 2);
    assert_eq!(row(&rows, "size", "Retry")["call_bytes"], 2 * call);
}

#[test]
fn a_refused_arm_keeps_the_selected_costs_provisional() {
    let app = App::new();
    let source = r#"type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
  view:
    column:
      if page.platform == "web":
        text "Web"
      else:
        text "Other" width="oops"
"#;
    built(&app, &source.replace(" width=\"oops\"", ""));
    app.write("app.contract", source);
    let out = app.run(&[
        "app.contract",
        "--target",
        "web",
        "--json",
        "--costs",
        "costs.jsonl",
    ]);
    assert_eq!(diagnostics(&out, 1)[0]["id"], "lower-attr-value");
    let text = fs::read_to_string(app.0.join("costs.jsonl")).unwrap();
    assert!(text
        .as_bytes()
        .starts_with(contract_lower::CostOutput::HEADER));
    for line in text.lines() {
        let row: Value = serde_json::from_str(line).unwrap();
        assert!(
            matches!(row["kind"].as_str(), Some("version" | "component" | "call")),
            "{row}"
        );
    }
}

#[test]
fn a_blocking_import_has_its_declared_name_and_its_own_reason() {
    let app = App::new();
    app.write(
        "leaf.contract",
        "component Leaf:\n  provide:\n    accent = \"red\"\n  view:\n    text \"ok\"\n",
    );
    let (rows, _) = built(
        &app,
        r#"use Leaf as Kid from "./leaf.contract"
component App:
  view:
    column:
      Parent()
      Parent()
component Parent:
  view:
    Kid()
component Leaf:
  view:
    text "local"
"#,
    );
    let leaf = rows
        .iter()
        .find(|r| r["kind"] == "component" && r["file"] == "leaf.contract")
        .unwrap();
    let parent = row(&rows, "component", "Parent");
    assert_eq!(parent["reason"], "nested-dag-pruned");
    let child = &parent["blocker"];
    assert_eq!(child["name"], "Leaf");
    assert_eq!(child["id"], leaf["id"]);
    assert_eq!(child["reason"], leaf["reason"]);
    assert_eq!(child["line"], 9);
}

/// `Wrap` forwards to `Core`. Two calls share in a `column`, and one stands in `place` on line 10.
fn placed(place: &str) -> String {
    format!(
        r#"component App:
  state n = 0
  action go:
    n = n + 1
  view:
    column:
      text `${{n}}`
      Wrap(label="a")
      Wrap(label="b")
      {place}:
        Wrap(label="c")
component Wrap(label: string):
  view:
    Core(label=label)
component Core(label: string):
  view:
    row:
      text label
"#
    )
}

#[test]
fn a_copied_call_names_the_element_and_the_attribute_around_it() {
    let app = App::new();
    // The attribute, and whether the element has it. Without one the platform draws its own look.
    for (place, tag, attribute, written, reason) in [
        ("list", "list", "listStyle", false, "tainted"),
        ("button press=go", "button", "appearance", false, "tainted"),
        (
            "column -exact-control-size=\"small\"",
            "column",
            "-exact-control-size",
            true,
            "tainted",
        ),
        (
            "column id=\"menu\" popover=\"manual\"",
            "column",
            "popover",
            true,
            "forwarded-root-placement",
        ),
        (
            "row a11y-merge=true",
            "row",
            "a11y-merge",
            true,
            "missing-a11y-template",
        ),
    ] {
        let (rows, _) = built(&app, &placed(place));
        let calls = rows.iter().filter(|r| r["kind"] == "call");
        let copied: Vec<_> = calls.filter(|r| r["copied"] == 1).collect();
        // `Wrap` in this place, and the one line of `Core`, which also stands in the shared body.
        assert_eq!(copied.len(), 2, "{place}: {rows:?}");
        for call in copied {
            let around = &call["blocker"];
            assert_eq!(around["kind"], "element", "{place}: {call}");
            assert_eq!(around["name"], tag, "{place}");
            assert_eq!(around["line"], 10, "{place}");
            assert_eq!(around["file"], "app.contract", "{place}");
            assert_eq!(around["attribute"]["name"], attribute, "{place}");
            assert_eq!(around["attribute"]["line"] == 10, written, "{place}");
        }
        assert_eq!(row(&rows, "component", "Wrap")["reason"], reason, "{place}");
    }
}

/// One line can stand in several copies of its caller, each with something else around it.
#[test]
fn a_line_copied_for_several_reasons_lists_each() {
    let app = App::new();
    let source = placed("list").replace(
        "component Wrap(",
        "      list:\n        Wrap(label=\"d\")\n      button press=go:\n        Wrap(label=\"e\")\ncomponent Wrap(",
    );
    let (rows, _) = built(&app, &source);
    let core = row(&rows, "call", "Core");
    assert_eq!((&core["shared"], &core["copied"]), (&1.into(), &3.into()));
    let causes = core["causes"].as_array().unwrap();
    let lines: Vec<_> = causes.iter().map(|c| &c["blocker"]["line"]).collect();
    assert_eq!(lines, [10, 12, 14]);
    assert!(causes
        .iter()
        .all(|c| c["calls"] == 1 && c["reason"] == "tainted"));
}

#[test]
fn a_call_whose_children_hold_state_says_so() {
    let app = App::new();
    let (rows, _) = built(
        &app,
        r#"component App:
  view:
    column:
      Box():
        text "a"
      Box():
        text "b"
      Box():
        Counter()
component Box:
  slot
  view:
    column padding=4:
      children
component Counter:
  state n = 0
  action up:
    n = n + 1
  view:
    button press=up appearance="none":
      text `${n}`
"#,
    );
    let copied: Vec<_> = rows
        .iter()
        .filter(|r| r["kind"] == "call" && r["copied"] == 1 && r["name"] == "Box")
        .collect();
    let [call] = copied[..] else {
        panic!("{rows:?}")
    };
    assert_eq!(call["line"], 8);
    assert_eq!(call["reason"], "children-own-state");
}
