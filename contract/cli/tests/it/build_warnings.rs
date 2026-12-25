//! Warning output and error-only CI gates.

use super::diagnostics::{diagnostics, App};
use serde_json::Value;

/// LLP 1116 D6: a warning is a diagnostic of severity `"warning"` after
/// every refusal, in the same array or on the same stream; it never fails
/// the build, and a refusal says `"severity": "error"`.
#[test]
fn warnings_follow_the_refusals_and_never_fail_the_build() {
    let app = App::new("warnings");
    let source = "type Ack = {\n  ok: bool,\n}\ncomponent App:\n  mutation wrote as shape Ack\n  action save:\n    send wrote = keep(performanceNow())\n  view:\n    button \"save\" press=save\n";
    app.write("app.contract", source);
    let warnings = diagnostics(&app.run(&["app.contract", "--json", "-o", "out.plan"]), 0);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(diagnostics(&app.run(&["app.contract", "--json", "--errors-only"]), 0).is_empty());
    assert_eq!(warnings[0]["id"], "type-performance-now-persisted");
    assert_eq!(warnings[0]["severity"], "warning");
    assert_eq!(warnings[0]["file"], "app.contract");
    assert_eq!(
        (&warnings[0]["line"], &warnings[0]["col"]),
        (&7.into(), &23.into())
    );
    assert!(app.0.join("out.plan").exists(), "a warning writes the plan");
    let human = app.run(&["app.contract"]);
    assert!(human.status.success(), "{human:?}");
    assert!(String::from_utf8_lossy(&human.stdout).contains("nodes,"));
    let stderr = String::from_utf8_lossy(&human.stderr);
    assert!(
        stderr.starts_with("app.contract:7:23 warning [type-performance-now-persisted] "),
        "{stderr}"
    );
    // Beside a refusal: the refusal first, the warning after, and the
    // refusal's exit status.
    app.write(
        "app.contract",
        &source.replace("button \"save\"", "button widht=3 \"save\""),
    );
    let errors = diagnostics(&app.run(&["app.contract", "--json", "--errors-only"]), 1);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0]["severity"], "error");
    let both = diagnostics(&app.run(&["app.contract", "--json"]), 1);
    let ids: Vec<(&Value, &Value)> = both.iter().map(|d| (&d["severity"], &d["id"])).collect();
    assert_eq!(
        ids,
        [
            (&"error".into(), &"lower-unknown-attr".into()),
            (&"warning".into(), &"type-performance-now-persisted".into())
        ]
    );
    let human = app.run(&["app.contract"]);
    assert_eq!(human.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&human.stderr);
    // Each diagnostic, then its line and a caret under its columns.
    let lines: Vec<&str> = stderr.lines().collect();
    assert!(
        lines.len() == 6
            && lines[0].contains("[lower-unknown-attr]")
            && lines[1] == " 9 |     button widht=3 \"save\" press=save"
            && lines[2] == "   |            ^^^^^"
            && lines[3].contains(" warning [")
            && lines[4].starts_with(" 7 |     send wrote = keep(performanceNow())"),
        "{stderr}"
    );
}

#[test]
fn clock_warnings_point_to_each_module_argument() {
    let app = App::new("module-clock-warnings");
    app.write(
        "app.json",
        r#"{"app":{"id":"org.example.clock","name":"Clock"},"packages":["local/timer"]}"#,
    );
    app.write(
        "modules/timer/module.contract",
        "module:\n  async save(start: number, end: number, elapsed: number) -> string\n",
    );
    let source = r#"use save from "local/timer"
component App:
  mutation result as shape string
  action commit:
    let reading = performanceNow()
    send result = save(start=reading, end=performanceNow(), elapsed=performanceNow() - reading)
  view:
    button "Save" press=commit
"#;
    let path = app.write("app.contract", source);
    let report = contract::check_path(&path);
    assert!(report.ok, "{:?}", report.diagnostics);
    let mut locations: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.error.id == "type-performance-now-persisted")
        .map(|d| (d.error.span.line, d.error.span.col))
        .collect();
    locations.sort_unstable();
    assert_eq!(locations, [(6, 30), (6, 43)]);
}

#[test]
fn imports_at_the_same_coordinates_each_report_a_clock_warning() {
    let app = App::new("import-clock-warnings");
    app.write(
        "app.contract",
        r#"use Draft from "./draft.contract"
use Entry from "./entry.contract"
component App:
  view:
    column:
      Draft()
      Entry()
      Draft()
"#,
    );
    for (component, file, source) in [
        ("Draft", "draft.contract", "keep"),
        ("Entry", "entry.contract", "post"),
    ] {
        app.write(
            file,
            &format!(
                r#"type {component}Ack = {{ ok: bool }}
component {component}:
  mutation wrote as shape {component}Ack
  action save:
    send wrote = {source}(performanceNow())
  view:
    button "Save" press=save
"#
            ),
        );
    }

    let warnings = diagnostics(&app.run(&["app.contract", "--json"]), 0);
    let mut files = Vec::new();
    for w in &warnings {
        assert_eq!(w["id"], "type-performance-now-persisted");
        assert_eq!(w["line"], 5);
        assert_eq!(w["col"], 23);
        let path = std::path::Path::new(w["file"].as_str().unwrap());
        files.push(path.file_name().unwrap());
    }
    files.sort_unstable();
    assert_eq!(files, ["draft.contract", "entry.contract"]);
}

#[test]
fn a_serialized_check_report_uses_the_fixes_from_its_source_revision() {
    let app = App::new("check-fixes-source");
    let text = "component App\n  view\n    bobcat\n";
    app.write("app.contract", text);
    let path = app.0.join("app.contract");
    let report = contract::edits::check_path_source(&path, text);
    let [diagnostic] = report.diagnostics.as_slice() else {
        panic!("expected one unknown tag");
    };
    assert_eq!(diagnostic.error.id, "lower-unknown-tag");
    assert!(diagnostic.fixes.is_empty());
    let json = report.to_json_value();
    app.write("app.contract", &text.replace("bobcat", "hstack"));
    assert_eq!(report.to_json_value(), json);
}

#[test]
fn check_reports_an_open_list_bound_once_for_each_input_with_its_places() {
    let app = App::new("render-list-bounds");
    let path = app.write(
        "app.contract",
        r#"source entries() -> number[]:
  url "https://bounds.example/entries"

component Bounds:
  resource items = entries() as shape number[] else empty()
  resource more = entries() as shape number[] else empty()
  view:
    column:
      text `${items.map(n => n).length}`
      text `${items.map(n => n).length}`
      text `${more.map(n => n).length}`
"#,
    );
    let report = contract::check_path(&path);
    assert!(report.ok, "{:?}", report.diagnostics);
    let bounds: Vec<_> = report.diagnostics.iter().map(|d| &d.error).collect();
    let [items, more] = bounds.as_slice() else {
        panic!("{bounds:#?}")
    };
    for (error, line) in [(items, 9), (more, 11)] {
        assert_eq!(
            (error.id.as_str(), error.span.line),
            ("lower-termination-bound", line)
        );
        assert!(error.is_warning() && error.file.is_some());
    }
    assert!(
        items.message.starts_with("The reply to `items`: nothing limits the resulting rows or list steps at 2 places: app.contract:9:"),
        "{items}"
    );
    assert!(items.message.contains(", app.contract:10:"), "{items}");
    assert!(more.message.contains(" at app.contract:11:"), "{more}");
}
