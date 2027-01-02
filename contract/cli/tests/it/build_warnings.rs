//! Warning output and error-only CI gates.

use super::diagnostics::{diagnostics, App};
use serde_json::Value;

/// LLP 1116 D6: a warning is a diagnostic of severity `"warning"` after
/// every refusal, in the same array or on the same stream; it never fails
/// the build, and a refusal says `"severity": "error"`.
#[test]
fn warnings_follow_the_refusals_and_never_fail_the_build() {
    let app = App::new();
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
    let app = App::new();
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
    let app = App::new();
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
    let app = App::new();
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
    let app = App::new();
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
        items.message.starts_with("On iOS, macOS, Android, Linux and Windows the page can stop updating or show nothing here at about 65,000 rows of `items`; a published web page only gets slow. The reply to `items`: nothing limits the resulting rows or list steps at 2 places: app.contract:9:"),
        "{items}"
    );
    assert!(items.message.contains(", app.contract:10:"), "{items}");
    assert!(more.message.contains(" at app.contract:11:"), "{more}");
}

#[test]
fn advice_about_ios_is_for_an_app_that_ships_it() {
    let app = App::new();
    let source = super::fixed_beside::route(
        "list flex=1 min-height=0\n  text \"row\"\nrow\n  text \"320 messages\"",
    );
    let path = app.write("app.contract", &source);
    let found = |hosts: &str| {
        let manifest =
            format!(r#"{{"app":{{"id":"example.inbox","name":"Inbox"}},"host":{{{hosts}}}}}"#);
        app.write("app.json", &manifest);
        let (plan, warnings) = contract::compile_path_all_warned(&path, false);
        plan.unwrap_or_else(|e| panic!("{e:?}"));
        let named = |w: &&contract::CompileError| w.id == "lower-list-beside-fixed";
        warnings.iter().filter(named).count()
    };
    let (mac, ios) = (
        r#""macos":{"minimumOS":"14.0"}"#,
        r#""ios":{"minimumOS":"17.0"}"#,
    );
    assert_eq!(found(mac), 0);
    assert_eq!(found(&format!("{mac},{ios}")), 1);
    // An app that names no host can ship any.
    assert_eq!(found(""), 1);
}

#[test]
fn check_reports_inputs_that_meet_at_the_same_places_in_one_warning() {
    let app = App::new();
    let steps: String = (0..8)
        .map(|n| format!("  action keep{n}:\n    if kept.split(\"|\").length > {n}:\n      kept = `${{who}}|${{draft}}`\n"))
        .collect();
    let presses: String = (0..8)
        .map(|n| format!("      button \"{n}\" press=keep{n}\n"))
        .collect();
    let path = app.write(
        "app.contract",
        &format!(
            r#"component App:
  state kept = ""
  state who = ""
  state draft = ""
  derive open = kept.split("|").length
{steps}  action type(v: string):
    draft = v
  view:
    column:
      input value=draft input=type aria-label="Draft"
      text `${{open}}`
      Kept(rows=kept.split("|").slice(0, 16), name="All")
      Kept(rows=kept.split(",").slice(0, 16), name="Open")
{presses}component Kept(rows: string[16], name: string):
  view:
    column:
      text name
      for r in rows key=r:
        text r
"#
        ),
    );
    let report = contract::check_path(&path);
    let bounds: Vec<_> = report.diagnostics.iter().map(|d| &d.error).collect();
    let [kept] = bounds.as_slice() else {
        panic!("{bounds:#?}")
    };
    // At the derive, where an edit helps, and not at a place that only shows the rows.
    assert_eq!(kept.span.line, 5, "{kept}");
    for part in [
        "Carried state `kept`: nothing limits",
        " 12 places: app.contract:5:3 derive `open`, app.contract:6:3 action `keep0`, ",
        ", and 6 more. `split` and `graphemes` can",
        " These have no limit there either: Carried state `who`, Carried state `draft`, Input `v` to action `type`.",
    ] {
        assert!(kept.message.contains(part), "missing {part:?}: {kept}");
    }
}

#[test]
fn check_reports_the_places_that_pass_the_list_step_limit_once_for_each_repeated_derive() {
    let app = App::new();
    let path = app.write(
        "app.contract",
        r#"component App:
  state on = false
  state rows: string[200] = []
  state terms: string[450] = []
  action start:
    on = !on
  view:
    column:
      button "Start" press=start
      if on:
        Desk(rows=rows, terms=terms)

component Desk(rows: string[200], terms: string[450]):
  derive whole = rows.map(r => r.trim()).join(" ")
  derive found = terms.filter(t => whole.includes(t))
  derive pairs = terms.map(t => rows.map(r => r + t).length)
  view:
    column:
      for t in found key=t:
        text `${t} ${whole.length} ${pairs.length}`
"#,
    );
    let report = contract::check_path(&path);
    let bounds: Vec<_> = (report.diagnostics.iter().map(|d| &d.error))
        .filter(|e| e.id == "lower-termination-bound")
        .collect();
    let [whole, pairs] = bounds.as_slice() else {
        panic!("{bounds:#?}")
    };
    // Each is full at its worst place and names the others, a named one before the view's.
    assert_eq!((whole.span.line, pairs.span.line), (15, 16), "{bounds:#?}");
    for part in [
        "derive `found` takes 180,450 list steps. The limit is 65,536.",
        "Derive `whole` is charged again for each item",
        " Also over the limit: app.contract:19:7 render loop (180,450 steps).",
    ] {
        assert!(whole.message.contains(part), "missing {part:?}: {whole}");
    }
    assert!(!pairs.message.contains("charged again"), "{pairs}");
}

/// The place of a derive in a component that is compiled once, beside other derives.
#[test]
fn a_derive_of_an_imported_component_is_named_in_its_own_file() {
    let app = App::new();
    app.write(
        "stage.contract",
        r#"type Mark = { id: string, x: number }
component Stage(id: string, extra: number):
  inject:
    marks: Mark[1000]
  derive one = extra + 1
  derive crowd = marks.filter(m => marks.some(n => n.x == m.x && n.id != m.id)).length + one
  view:
    text `${crowd}` testId=id
"#,
    );
    let path = app.write(
        "app.contract",
        r#"use Stage, Mark from "./stage.contract"
source entries() -> Mark[]:
  url "https://bounds.example/entries"

component App:
  resource got = entries() else empty()
  state n = 0
  derive marks = got.slice(0, 1000)
  derive a = n + 1
  derive b = a + 1
  derive c = b + 1
  derive d = c + 1
  derive e = d + 1
  action bump:
    n = e
  provide:
    marks
  view:
    column:
      button "Bump" press=bump
      text `${a} ${b} ${c} ${d} ${e}`
      Stage(id="a", extra=n)
      Stage(id="b", extra=1)
"#,
    );
    let report = contract::check_path(&path);
    let bounds: Vec<_> = (report.diagnostics.iter().map(|d| &d.error))
        .filter(|e| e.id == "lower-termination-bound")
        .collect();
    let [bound] = bounds.as_slice() else {
        panic!("{bounds:#?}")
    };
    assert!(bound.message.contains("derive `crowd`"), "{bound}");
    let file = bound.file.as_ref().expect("a file");
    assert!(file.ends_with("stage.contract"), "{bound:?}");
    assert_eq!((bound.span.line, bound.span.col), (6, 3), "{bound:?}");
}

/// No edit limits the visits that an `outlet` keeps, so a check leaves them to `exact verify`.
#[test]
fn a_check_names_retained_visits_only_where_the_app_walks_them() {
    let app = App::new();
    let source = r#"routes nav:
  home "/" Home
  item "/item/:id" Item
source words(id: string) as shape string[8]
  url "https://words.example/{id}"
component App:
  view:
    column:
      WALK
      outlet
component Home:
  view:
    text "Home"
component Item(id: string):
  resource list = words(id) as shape string[8] else empty()
  view:
    column:
      for word, i in list key=i:
        text word
"#;
    let bounds = |walk: &str| {
        let path = app.write("app.contract", &source.replace("WALK", walk));
        let report = contract::check_path(&path);
        assert!(report.ok, "{:?}", report.diagnostics);
        let bounds = report.diagnostics.into_iter().map(|d| d.error);
        bounds.map(|e| e.message).collect::<Vec<_>>()
    };
    assert_eq!(bounds("text top(nav).name"), [""; 0]);
    let walked = bounds("text stack(nav).map(v => v.name).join(\" \")");
    let [visits] = walked.as_slice() else {
        panic!("{walked:#?}")
    };
    assert!(visits.contains("cap it, for example `stack(nav).slice(-20)`"));
    assert!(visits.contains("pages in `routes` is no limit, because each `push` adds a visit"));
}

/// Text says a warning of one style once, with its other places, and JSON has each place.
#[test]
fn a_warning_with_several_places_is_said_once_with_each_place() {
    let app = App::new();
    app.write(
        "looks.contract",
        "style Card:\n  width=\"100%\"\n  padding=16\n",
    );
    let card = "      view class=Card:\n        text \"a\"\n".repeat(3);
    app.write(
        "app.contract",
        &format!(
            "use Card from \"./looks.contract\"\ncomponent App:\n  view:\n    column:\n{card}"
        ),
    );
    for command in ["build", "check"] {
        let human = std::process::Command::new(env!("CARGO_BIN_EXE_contract"))
            .args([command, "app.contract"])
            .current_dir(&app.0)
            .output()
            .unwrap();
        assert!(human.status.success(), "{human:?}");
        let stderr = String::from_utf8_lossy(&human.stderr);
        assert_eq!(stderr.matches("[lower-width-padding]").count(), 1);
        let style = "This comes from `style Card`, line 2 of another file\n";
        assert!(stderr.contains(style), "{stderr}");
        let others = "\n  also at app.contract:7:7, app.contract:9:7\n";
        assert!(stderr.ends_with(others), "{stderr}");
    }
    let json = diagnostics(&app.run(&["app.contract", "--json"]), 0);
    let lines: Vec<_> = json.iter().map(|d| d["line"].as_u64().unwrap()).collect();
    assert_eq!(lines, [5, 7, 9]);
}

/// The place is the use that passes the long list, for a component with a body for each use and
/// for one that is compiled once.
#[test]
fn an_argument_over_the_limit_is_named_where_it_is_passed() {
    let app = App::new();
    let bounds = |body: &str| {
        let path = app.write(
            "app.contract",
            &format!(
                r#"component App:
  state rows: string[450] = []
  view:
    column:
      Pick(options=rows.map(r => r.trim()), id="short")
      Pick(options=rows.filter(r => !rows.some(o => o == r + "!")), id="long")

component Pick(options: string[], id: string):
  view:
    column testId=id:
      {body}
"#
            ),
        );
        let report = contract::check_path(&path);
        let bounds = (report.diagnostics.into_iter().map(|d| d.error))
            .filter(|e| e.id == "lower-termination-bound");
        bounds.collect::<Vec<_>>()
    };
    let once = "text `${options.length}`";
    let each = "for o in options key=o:\n        text o";
    for body in [once, each] {
        let found = bounds(body);
        let [bound] = &found[..] else {
            panic!("{found:#?}")
        };
        let argument = "In the worst case argument `options` takes ";
        assert!(bound.message.contains(argument), "{bound}");
        assert_eq!((bound.span.line, bound.span.col), (6, 7), "{bound:?}");
    }
}

/// A style of another file is not in scope, and a span's name is a value that only runs.
#[test]
fn a_field_without_the_decorations_of_another_file_names_both_files() {
    let app = App::new();
    app.write("app.contract", "use { Note } from \"./note.contract\"\ndecoration mention color=\"#d52052\"\ncomponent App:\n  view:\n    Note()\n");
    let note = "component Note:\n  state note = \"hi\"\n  action typed(v: string):\n    note = v\n  view:\n    textarea value=note input=typed aria-label=\"Note\" decorations=TextDecorations(value=note, spans=[TextDecorationSpan(name=\"mention\", start=0, end=2)])\n";
    app.write("note.contract", note);
    let warnings = diagnostics(&app.run(&["app.contract", "--json"]), 0);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0]["id"], "lower-decoration-unseen");
    let file = warnings[0]["file"].as_str().unwrap();
    assert!(file.ends_with("note.contract"), "{file}");
    let message = warnings[0]["message"].as_str().unwrap();
    for part in ["`note.contract`", "`app.contract`", "use { mention } from"] {
        assert!(message.contains(part), "{message}");
    }
    let own = format!("decoration mention color=\"#d52052\"\n{note}");
    app.write("note.contract", &own);
    assert!(diagnostics(&app.run(&["app.contract", "--json"]), 0).is_empty());
}
