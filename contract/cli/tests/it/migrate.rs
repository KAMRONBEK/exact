//! End-to-end migration of retired dialect spellings.

use super::diagnostics::{diagnostics, App};
use std::process::Command;

fn migrate(file: &std::path::Path) {
    let output = Command::new(env!("CARGO_BIN_EXE_contract"))
        .arg("migrate")
        .arg(file)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

fn refused(app: &App, source: &str) -> String {
    let path = app.write("app.contract", source);
    let output = Command::new(env!("CARGO_BIN_EXE_contract"))
        .args(["migrate", "app.contract"])
        .current_dir(&app.0)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(std::fs::read_to_string(path).unwrap(), source);
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn migration_distinguishes_a_conditional_mutation_from_a_misplaced_task() {
    let app = App::new("migrate-child-tasks");
    let source = r#"component App:
  view:
    if true:
      Field()

component Field:
  mutation saved as shape string
  task reveal mount:
    after(10, selectField)
  action selectField:
    focus("entry")
  action save:
    send saved = store()
  view:
    column:
      input(id="entry")
      button("Save", press=save)
      for row in [1, 2] key=row:
        Result()

component Result:
  resource label = load() as shape string
  view:
    column:
      text(label)
      Clock()

component Clock:
  state ticks = 0
  task refresh mount:
    every(1000, tick, wait=idle)
  action tick:
    ticks = ticks + 1
  view:
    text(ticks.toString())
"#;
    let supported = source.replace(", wait=idle", "");
    let path = app.write("app.contract", &supported);
    assert!(contract::CompileSession::new()
        .migration_task_warnings(&path, [])
        .is_empty());
    app.write("app.contract", source);
    let warnings = contract::CompileSession::new().migration_task_warnings(&path, []);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("`task refresh`"), "{warnings:?}");

    // The converted `shape` takes a line more than the authored one.
    let before = format!("shape Note\n  id: string\n{source}");
    let after = contract::migrate_source(&before).unwrap();
    let line = 1 + before
        .lines()
        .position(|l| l == "  task refresh mount:")
        .unwrap();
    let edit = (path.clone(), before, after);
    let warnings = contract::CompileSession::new().migration_task_warnings(&path, [edit]);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].starts_with(&format!("app.contract:{line}:3: ")),
        "{warnings:?}"
    );
}

#[test]
fn migrate_resolves_nested_record_copies_in_the_named_file() {
    let app = App::new("migrate-records");
    app.write("model.contract", "type Entry = { label: string }\n");
    let before = r#"use Entry from "./model.contract"
component App
  state first = Entry(label="old")
  derive label = Entry(Entry(Entry(first, label="é"), label="b"), label="c").label
  view
    text label
"#;
    let path = app.write("app.contract", before);
    migrate(&path);
    let after = std::fs::read_to_string(&path).unwrap();
    assert_eq!(after.matches(" with {").count(), 3, "{after}");
    assert!(after.contains("Entry(label=\"old\")") && after.contains("é"));
    assert!(diagnostics(&app.run(&["app.contract", "--json"]), 0).is_empty());
    migrate(&path);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), after);

    let invalid = after.replace("Entry(label=\"old\")", "Entry(42, label=\"old\")");
    app.write("app.contract", &invalid);
    migrate(&path);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), invalid);

    let row = before.replace("component App", "component Row");
    let imported = app.write("row.contract", &row);
    let root = "use Row from \"./row.contract\"\ncomponent App:\n  view:\n    Row()\n";
    app.write("app.contract", root);
    let report = contract::check_path(&path);
    assert!(report
        .diagnostics
        .iter()
        .any(|d| d.error.id == "type-legacy-record-copy"));
    migrate(&path);
    assert_eq!(std::fs::read_to_string(path).unwrap(), root);
    assert_eq!(std::fs::read_to_string(imported).unwrap(), row);
}

#[test]
fn migrate_checks_exported_functions_with_their_imports_and_localization_tables() {
    let app = App::new("migrate-functions");
    app.write("model.contract", "type Entry = { label: string }\n");
    let functions = app.write(
        "labels.contract",
        "use Entry from \"./model.contract\"\nfn rename(entry: Entry) -> Entry = Entry(entry, label=\"new\")\n",
    );
    migrate(&functions);
    assert!(std::fs::read_to_string(functions)
        .unwrap()
        .contains("entry with { label: \"new\" }"));

    app.write(
        "app.json",
        r#"{"app":{"id":"com.exact.labels","name":"Labels"},"strings":{"base":"fr"}}"#,
    );
    app.write("strings/fr.json", r#"{"label":"Étiquette"}"#);
    let localized = r#"use Entry from "./model.contract"
fn rename(entry: Entry) -> Entry = Entry(entry, label=t("label"))
"#;
    let labels = app.write("labels.contract", localized);
    let policy = contract::WorkspacePolicy::new(&app.0, 1024, 4096).unwrap();
    let preview = contract::CompileSession::with_workspace_policy(policy)
        .migrate_path_source(&labels, localized)
        .unwrap();
    assert!(
        preview.contains("entry with { label: t(\"label\") }"),
        "{preview}"
    );
    assert_eq!(std::fs::read_to_string(&labels).unwrap(), localized);
    migrate(&labels);
    assert_eq!(std::fs::read_to_string(&labels).unwrap(), preview);

    app.write(
        "strings/fr.json",
        &format!(r#"{{"label":"{}"}}"#, "é".repeat(128)),
    );
    let bounded = contract::WorkspacePolicy::new(&app.0, 128, 4096).unwrap();
    let preview = contract::CompileSession::with_workspace_policy(bounded)
        .migrate_path_source(&labels, localized)
        .unwrap();
    assert_eq!(preview, localized);
}

#[test]
fn retired_spellings_are_reported_together_and_migrated_in_one_command() {
    let app = App::new("migrate");
    let before = r#"// list<string>, trim(x), when and each in comments stay.
type Board = {
  values: list<list<string>>,
}
component App
  state value = " each "
  state xs: list<string> = ["a"]
  derive count = length(xs)
  derive title = trim(toUpperCase(value))
  view
    column
      when count > 0
        each x in xs key=x
          text `${trim(x)} when list<string>`
      else when count == 0
        text "trim(x)"
"#;
    let path = app.write("app.contract", before);
    let all = diagnostics(&app.run(&["app.contract", "--json"]), 1);
    assert_eq!(all.len(), 10, "{all:?}");
    for id in [
        "syntax-list-type",
        "syntax-method-form",
        "syntax-view-keyword",
        "syntax-else-keyword",
    ] {
        assert!(all.iter().any(|e| e["id"] == id), "{all:?}");
    }
    let migrated = Command::new(env!("CARGO_BIN_EXE_contract"))
        .arg("migrate")
        .arg(&path)
        .output()
        .unwrap();
    assert!(migrated.status.success(), "{migrated:?}");
    let after = std::fs::read_to_string(&path).unwrap();
    assert!(after.contains("// list<string>, trim(x), when and each in comments stay."));
    assert!(after.contains("values: string[][]"));
    assert!(after.contains(" when list<string>`"));
    let expected = r#"type Board = {
  values: string[][],
}
component App:
  state value = " each "
  state xs: string[] = ["a"]
  derive count = xs.length
  derive title = value.toUpperCase().trim()
  view:
    column:
      if count > 0:
        for x in xs key=x:
          text `${x.trim()} when list<string>`
      elif count == 0:
        text "trim(x)"
"#;
    assert_eq!(
        contract::compile(&after).unwrap().encode(),
        contract::compile(expected).unwrap().encode()
    );
    assert!(diagnostics(&app.run(&["app.contract", "--json"]), 0).is_empty());
    assert_eq!(contract_syntax::migrate::migrate(&after).unwrap(), after);
    // A custom function is a function, including inside a template.
    let custom =
        "fn trim(x: string) -> string = x\ncomponent App:\n  view:\n    text `${trim(\"a\")}`\n";
    assert_eq!(contract_syntax::migrate::migrate(custom).unwrap(), custom);
    // Another malformed construct prevents a write even if earlier edits were safe.
    app.write("app.contract", &(before.to_owned() + "broken\n"));
    let failed = Command::new(env!("CARGO_BIN_EXE_contract"))
        .arg("migrate")
        .arg(&path)
        .output()
        .unwrap();
    assert!(!failed.status.success());
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        before.to_owned() + "broken\n"
    );
}

#[test]
fn a_multiline_match_ends_before_the_next_action() {
    let src = r#"component App
  state n = 0
  derive v = (n == 0 ? 2 : match [1].at(0) {
    case some(x) => x,
    case none => 0 })
  action inc
    if n == 0
      n = 1
    else if n == 1
      n = 2
  view
    button press=inc
      text (v == 2 ? "Go" : "Stop")
"#;
    let nested = src.replace(
        "=> x,",
        r#"=> match ["}"].at(0) {
      case some(_) => x,
      case none => 1 },"#,
    );
    let unwrapped = |s: &str| {
        s.replace("(n == 0 ? 2 : match", "match")
            .replace("0 })", "0 }")
    };
    for input in [src, &nested, &unwrapped(src), &unwrapped(&nested)] {
        let control = contract::migrate_source(&input.replace("0 }", "0\n  }")).unwrap();
        let after = contract::migrate_source(input).unwrap();
        assert_eq!(contract::migrate_source(&after).unwrap(), after);
        assert_eq!(
            contract::compile(&after).unwrap().encode(),
            contract::compile(&control).unwrap().encode()
        );
    }
}

#[test]
fn retired_spellings_are_not_cut_off_at_the_diagnostic_limit() {
    let app = App::new("many-retired");
    let mut src = "component App\n".to_string();
    for i in 0..35 {
        src.push_str(&format!("  derive value{i} = trim(\"a\")\n"));
    }
    src.push_str("  view\n    text value0\n");
    app.write("app.contract", &src);
    let all = diagnostics(&app.run(&["app.contract", "--json"]), 1);
    assert_eq!(all.len(), 35);
    assert!(all.iter().all(|e| e["id"] == "syntax-method-form"));
    contract::compile(&contract_syntax::migrate::migrate(&src).unwrap()).unwrap();
}

#[test]
fn migration_preserves_compound_receivers_multiline_arguments_and_utf8_templates() {
    let before = r#"component App
  state text = "é a"
  derive clipped = slice(
    true ? trim(text) : "x",
    0, 1)
  derive joined = join(map(["a", "b"], x => trim(x)), ",")
  view
    text `é ${length(trim(text))} ${includes(text, "a")}`
"#;
    let expected = r#"component App
  state text = "é a"
  derive clipped = (true ? text.trim() : "x").slice(0, 1)
  derive joined = ["a", "b"].map(x => x.trim()).join(",")
  view
    text `é ${text.trim().length} ${text.includes("a")}`
"#;
    let after = contract_syntax::migrate::migrate(before).unwrap();
    assert_eq!(
        contract::compile(&after).unwrap().encode(),
        contract::compile(expected).unwrap().encode()
    );
}

#[test]
fn check_fixes_both_method_calls_without_losing_the_comment_or_receiver() {
    let src = r#"component App
  state a = " a "
  derive v = (trim // receiver
    (a))
  derive w = trim(a)
  view
    text `${v} ${w}`
"#;
    let app = App::new("method-trivia");
    let path = app.write("app.contract", src);
    let (report, _) = contract::check_and_fix_path(&path).unwrap();
    assert!(report.ok, "{:?}", report.diagnostics);
    let fixed = std::fs::read_to_string(&path).unwrap();
    assert!(fixed.contains("// receiver"));
    assert_eq!(fixed.matches(".trim()").count(), 2, "{fixed}");
}

#[test]
fn migration_preserves_call_and_type_trivia_and_accepts_trailing_commas() {
    let before = r#"fn first(xs: list // type-name trivia
  <list // inner-type-name trivia
    <string>>) -> string = (trim // function-name trivia
      (" é ", // receiver trailing trivia
      ))
component App
  state value = " é "
  derive size = length(value,)
  derive nested = (length // outer-name trivia
    (trim // inner-name trivia
      (value, // inner trailing trivia
      ), // outer trailing trivia
    ))
  derive piece = slice(value, 0, 1, // argument trailing trivia
  )
  view
    text `${size} ${nested} ${piece}`
"#;
    let expected = r#"fn first(xs: string[][]) -> string = " é ".trim()
component App:
  state value = " é "
  derive size = value.length
  derive nested = value.trim().length
  derive piece = value.slice(0, 1)
  view:
    text `${size} ${nested} ${piece}`
"#;
    let after = contract_syntax::migrate::migrate(before).unwrap();
    let comments = |source: &str| {
        source
            .lines()
            .filter_map(|line| line.split_once("//").map(|(_, text)| text.to_owned()))
            .collect::<Vec<_>>()
    };
    assert_eq!(comments(&after), comments(before));
    assert_eq!(
        contract::compile(&after).unwrap().encode(),
        contract::compile(expected).unwrap().encode()
    );
    assert_eq!(contract_syntax::migrate::migrate(&after).unwrap(), after);
}

#[test]
fn list_projection_matches_the_current_plan_after_migration() {
    for (old, style) in [
        (
            r#"appearance="auto" listStyle="inset-grouped""#,
            "inset-grouped",
        ),
        (r#"listStyle="grouped" appearance="auto""#, "grouped"),
        (r#"appearance="auto" listStyle="plain""#, "plain"),
        (r#"appearance="auto""#, "inset-grouped"),
        (r#"appearance="none""#, "none"),
        (r#"appearance=(("auto"))"#, "inset-grouped"),
        (r#"appearance=("none")"#, "none"),
        (r#"appearance=("auto") listStyle=("plain")"#, "plain"),
    ] {
        let body = if style == "none" {
            "text \"Own\""
        } else {
            "section\n        row\n          text \"Mount Fuji\""
        };
        let list = |attrs: &str| {
            format!(
                "component App\n  view\n    list id=\"pages\" {attrs} height=300\n      {body}\n"
            )
        };
        let migrated = contract_syntax::migrate::migrate(&list(old)).unwrap();
        let expected = list(&format!(r#"listStyle="{style}""#));
        assert_eq!(
            contract::compile(&migrated).unwrap().encode(),
            contract::compile(&expected).unwrap().encode(),
            "{old}"
        );
    }
}

#[test]
fn migration_preserves_module_inputs_in_legacy_files() {
    let source = r#"shape Note
  id: string
component App:
  view:
    map-view --2-axis="horizontal"
"#;
    let after = contract::migrate_source(source).unwrap();
    assert!(
        after.contains(r#"map-view --2-axis="horizontal""#),
        "{after}"
    );
}

#[test]
fn migration_keeps_element_properties_and_their_reads() {
    let app = App::new("migrate-properties");
    let before = r##"shape Mark
  id: string
component App
  state progress = 42
  state wide = true
  state dark = false
  state tint = "#112233"
  view
    column --rail="200px" width="var(--rail)" // the rail
      column --slider-thumb-position=`${progress}%`
        box width="var(--slider-thumb-position, 0%)"
        Rating(value=3)
      column --carousel-progress=(wide and not dark ? "75%" : "25%")
        Fill()
      box --color-picker-color=tint background-color="var(--color-picker-color)"
      column --frame-ink="var(--ink)" --ink="#445566"
        Frame()
          text "var(--ink) and é" color="var(--frame-ink)"
component Rating
  props
    value: number
  view
    row --rating-fill=(value > 2 or value == 0 ? value * 20 : 0)
      box width="calc(var(--rating-fill) * 1%)"
component Fill
  view
    box width="var(--carousel-progress)"
component Frame
  slot
  view
    column --ink="#ffffff"
      children
"##;
    let expected = r##"type Mark = {
  id: string,
}
component App:
  state progress = 42
  state wide = true
  state dark = false
  state tint = "#112233"
  view:
    column --rail="200px" width="var(--rail)": // the rail
      column --slider-thumb-position=`${progress}%`:
        box width="var(--slider-thumb-position, 0%)"
        Rating(value=3)
      column --carousel-progress=(wide && !dark ? "75%" : "25%"):
        Fill()
      box --color-picker-color=tint background-color="var(--color-picker-color)"
      column --frame-ink="var(--ink)" --ink="#445566":
        Frame():
          text "var(--ink) and é" color="var(--frame-ink)"
component Rating:
  props:
    value: number
  view:
    row --rating-fill=(value > 2 || value == 0 ? value * 20 : 0):
      box width="calc(var(--rating-fill) * 1%)"
component Fill:
  view:
    box width="var(--carousel-progress)"
component Frame:
  slot
  view:
    column --ink="#ffffff":
      children
"##;
    let path = app.write("app.contract", before);
    for _ in 0..2 {
        migrate(&path);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
    }
    let mut session = contract::CompileSession::default();
    for host in ["web", "ios", "android"] {
        session
            .check_target(&path, Some(host), &mut Default::default())
            .unwrap();
    }
}

#[test]
fn migration_locates_a_property_declared_outside_an_element() {
    let app = App::new("migrate-misplaced-property");
    for (source, position) in [
        (
            "shape Note\n  id: string\nstyle Card\n  color=\"red\"\n  --ink=\"red\"\ncomponent App\n  view\n    box --ink=\"red\" class=Card\n",
            "5:3",
        ),
        (
            "shape Note\n  id: string\ncomponent App\n  state on = true\n  view\n    box --ink=\"red\"\n    button \"été\" disabled=(not on and on)\n      :hover\n        --ink=\"red\"\n",
            "9:9",
        ),
        (
            "shape Note\n  id: string\ncomponent App\n  view\n    box --ink=\"red\"\n      @media (min-width: 700px)\n        --ink=\"red\"\n",
            "7:9",
        ),
    ] {
        let error = refused(&app, source);
        assert!(
            error.starts_with(&format!(
                "app.contract:{position} [syntax-expected-attr] `--ink` cannot be declared in "
            )) && error.contains("Write it on the element"),
            "{error}"
        );
    }
}

#[test]
fn migration_omits_the_source_position_for_a_converted_error() {
    let app = App::new("migrate-converted");
    let error = refused(
        &app,
        "component App\n  view\n    button(\"é\", -exact-press-scale=0.5, padding=4)\n",
    );
    assert!(
        error.starts_with("app.contract: [syntax-expected-expression] At line ")
            && error.contains(" after the syntax conversion, "),
        "{error}"
    );
}

#[test]
fn press_feedback_keeps_block_children_and_trailing_attributes() {
    let source = r#"component App
  state n = 0
  derive enabled = n >= 0 and n < 9
  action inc
    n = n + 1
  view
    button disabled=(not enabled) press=inc PAINT
      text "Go"
"#;
    let paint = "-exact-press-scale=(enabled ? 0.97 : 1)";
    let expected = source.replace(
        "PAINT",
        "padding=4\n      :active\n        scale=(enabled ? 0.97 : 1)",
    );
    let expected = contract::compile(&contract::migrate_source(&expected).unwrap())
        .unwrap()
        .encode();
    for attrs in [format!("{paint} padding=4"), format!("padding=4 {paint}")] {
        let after = contract::migrate_source(&source.replace("PAINT", &attrs)).unwrap();
        assert_eq!(contract::migrate_source(&after).unwrap(), after);
        assert_eq!(contract::compile(&after).unwrap().encode(), expected);
    }
}

#[test]
fn migration_warns_when_a_row_cannot_keep_its_timer() {
    let app = App::new("migrate-row-frames");
    let rows = include_str!("../compiled_components/bells.contract");
    for source in [
        rows.replace("    text ", "    scroll:\n      text "),
        rows.replace(
            "component Bell:",
            "      list:\n        for id in range(2) key=id:\n          Bell()\ncomponent Bell:",
        ),
    ] {
        assert_eq!(
            contract::compile(&source).unwrap_err().id,
            "syntax-child-request-place"
        );
        let path = app.write("app.contract", &source);
        let warnings = contract::CompileSession::new().migration_task_warnings(&path, []);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("`task bell`"));
    }
}

#[test]
fn migration_reports_placement_and_frame_errors_together() {
    let app = App::new("migrate-two-row-timers");
    let rows = include_str!("../compiled_components/bells.contract");
    let source = rows
        .replace("        Bell()", "        Idle()\n        Bell()")
        .replace("    text ", "    scroll:\n      text ")
        + &rows[rows.find("component Bell:").unwrap()..]
            .replace("Bell", "Idle")
            .replace("bell mount", "pause mount")
            .replace("100, ring", "100, ring, wait=idle");
    let path = app.write("app.contract", &source);
    let warnings = contract::CompileSession::new().migration_task_warnings(&path, []);
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings.iter().any(|w| w.contains("`task pause`")));
    assert!(warnings.iter().any(|w| w.contains("`task bell`")));
}

#[test]
fn migration_task_warnings_count_characters_in_the_authored_line() {
    let app = App::new("migrate-task-column");
    for name in ["éé", "🪴"] {
        let after = include_str!("../compiled_components/bells.contract")
            .replace("    text ", "    scroll:\n      text ")
            .replace(
                "  task bell",
                &format!("  state name = \"{name}\"\n  task bell"),
            );
        let before = after.replace("\"\n  task bell", "\"; task bell");
        let path = app.write("app.contract", &before);
        let edit = (path.clone(), before, after);
        let warnings = contract::CompileSession::new().migration_task_warnings(&path, [edit]);
        let col = 20 + name.chars().count();
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0].starts_with(&format!("app.contract:10:{col}: ")),
            "{warnings:?}"
        );
    }
}
