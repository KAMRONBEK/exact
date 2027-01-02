//! `EXACT_FRAMING_CENSUS=progress` reports a compile while it runs (LLP 1243.002 D4).

use crate::diagnostics::App;
use crate::folder::Folder;
use serde_json::Value;
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// `depth` nested calls that each draw their `children` at four places.
fn page(depth: usize) -> String {
    let calls: String = (0..depth)
        .map(|i| format!("{}Wrap(a=a):\n", "  ".repeat(3 + i)))
        .collect();
    let leaf = "  ".repeat(3 + depth);
    format!(
        "component App:
  state a = false
  view:
    column:
      Badge(label=\"one\")
      Badge(label=\"two\")
{calls}{leaf}text(\"secret words\")
component Badge(label: string):
  view:
    column:
      text(label)
component Wrap(a: bool):
  slot
  view:
    column(role=\"group\", aria-label=\"wrap\"):
      if a:
        children
        children
      else:
        children
        children
"
    )
}

/// `routes` addresses that all open one screen, beside a home tab and an address without a screen.
fn site(routes: usize) -> String {
    let rows: String = (0..routes)
        .map(|i| format!("  r{i} \"/r{i}/:slug\" Screen\n"))
        .collect();
    format!(
        "routes nav:
  home \"/\" Home
  bare \"/bare\"
{rows}
source load(slug: string) -> string:
  url \"https://example.invalid/{{slug}}\"
component App:
  view:
    main:
      outlet
component Home:
  view:
    text \"Home\"
component Screen(slug: string):
  resource item = load(slug) as shape string else empty()
  view:
    column:
      text item
"
    )
}

fn contract(folder: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_contract"));
    command
        .current_dir(folder)
        .args(args)
        .env_remove("EXACT_FRAMING_CENSUS");
    command
}

fn check(source: &str, census: Option<&str>) -> Output {
    let app = Folder::app(&[("app.contract", source)]);
    let mut command = contract(app.parent().unwrap(), &["check", "app.contract", "--json"]);
    if let Some(value) = census {
        command.env("EXACT_FRAMING_CENSUS", value);
    }
    command.output().unwrap()
}

/// The progress records, and the other lines of standard error.
fn split(output: &Output) -> (Vec<Value>, Vec<String>) {
    let mut records = Vec::new();
    let mut others = Vec::new();
    for line in String::from_utf8(output.stderr.clone()).unwrap().lines() {
        match line.strip_prefix("EXACT_FRAMING_PROGRESS ") {
            Some(json) => records.push(serde_json::from_str(json).unwrap()),
            None => others.push(line.to_owned()),
        }
    }
    (records, others)
}

/// The record of the calls that multiply, which follows the loading of the files.
fn at_calls(records: &[Value]) -> &Value {
    assert_eq!(records[1]["ended"], "load", "{records:?}");
    &records[2]
}

#[test]
fn progress_names_each_phase_and_changes_no_other_output() {
    let source = page(5);
    let plain = check(&source, None);
    assert!(plain.status.success(), "{plain:?}");
    assert!(plain.stderr.is_empty(), "{plain:?}");
    let census = check(&source, Some("1"));
    let (none, final_census) = split(&census);
    assert!(none.is_empty(), "{none:?}");
    assert!(!final_census.is_empty());

    let progress = check(&source, Some("progress"));
    let (records, others) = split(&progress);
    assert_eq!(progress.stdout, plain.stdout);
    assert_eq!(census.stdout, plain.stdout);
    assert_eq!(others, final_census);
    assert!(records.iter().all(|r| r["provisional"] == true));
    // The calls that multiply are known before the first expansion.
    let first = at_calls(&records);
    assert_eq!(first["site_product"], 1024);
    let calls = first["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 5);
    for (index, call) in calls.iter().enumerate() {
        assert_eq!(call["name"], "Wrap");
        assert_eq!(call["line"], index + 7);
        let sites = call["sites"].as_array().unwrap();
        assert_eq!(sites.len(), 4);
        for site in sites {
            let line = site["line"].as_u64().unwrap() as usize;
            assert_eq!(source.lines().nth(line - 1).unwrap().trim(), "children");
        }
    }
    let phases: Vec<&str> = records.iter().filter_map(|r| r["phase"].as_str()).collect();
    let before = ["load", "check", "analyze", "evaluate", "admit"];
    assert_eq!(phases[..5], before, "{phases:?}");
    let after = ["lower", "warnings", "finish"];
    assert_eq!(phases[phases.len() - 3..], after, "{phases:?}");
    // Each selective expansion follows the record of its pass.
    let selected = records.iter().position(|r| r["phase"] == "select").unwrap();
    assert_eq!(records[selected]["pass"], 1);
    assert_eq!(records[selected]["retained"], 1);
    assert_eq!(records[selected + 1]["expand"], "App");
    assert!(!String::from_utf8_lossy(&progress.stderr).contains("secret words"));
}

#[test]
fn a_budget_stops_a_repeated_fill_without_replacing_the_copy_limit() {
    let app = Folder::app(&[("app.contract", &page(8))]);
    let run = |n| {
        let args = [
            "check",
            "app.contract",
            "--progress",
            "--json",
            "--max-sites",
            n,
        ];
        let output = contract(app.parent().unwrap(), &args).output().unwrap();
        assert!(!output.status.success());
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        report["diagnostics"][0].clone()
    };
    let refused = run("1200");
    assert_eq!(refused["id"], "compile-budget");
    let budget = &refused["budget"];
    assert!(budget["observed"].as_u64().unwrap() > 1200);
    assert_eq!(budget["components"][0]["name"], "Wrap");
    assert_eq!(run("1000000")["id"], "syntax-inline-copies");
}

#[test]
fn progress_names_what_multiplies_in_a_page_that_is_refused() {
    let source = page(8);
    let refused = check(&source, Some("progress"));
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stdout).contains("syntax-inline-copies"));
    let (records, others) = split(&refused);
    assert!(
        !others.iter().any(|l| l.contains("EXACT_FRAMING_CENSUS")),
        "{others:?}"
    );
    assert_eq!(at_calls(&records)["site_product"], 65_536);
    let sites: Vec<u64> = records
        .iter()
        .take_while(|r| r["expanded"].is_null())
        .filter_map(|r| r["sites"].as_u64())
        .collect();
    assert!(sites.len() > 1, "{records:?}");
    assert!(sites.windows(2).all(|w| w[1] >= 2 * w[0]), "{sites:?}");
    let last = records.iter().rfind(|r| !r["expanded"].is_null()).unwrap();
    assert_eq!(last["expanded"], "App");
    assert_eq!(last["components"][0]["name"], "Wrap");
    let leaf = source.lines().position(|l| l.contains("text(")).unwrap() + 1;
    assert_eq!(last["fills"][0]["line"], leaf);
    assert_eq!(last["fills"][0]["copies"], 4_096);
    assert!(last["fills"].as_array().unwrap().len() <= 5);
}

/// The one record that has `key` with the value `name`.
fn only<'a>(records: &'a [Value], key: &str, name: &str) -> &'a Value {
    let mut found = records.iter().filter(|r| r[key] == name);
    let first = found.next().unwrap_or_else(|| panic!("no {key} {name}"));
    assert!(found.next().is_none(), "two of {key} {name}: {records:?}");
    first
}

/// The names of the phases that ended. Every phase that begins ends, and inner phases end first.
fn ended_phases<'a>(records: &[&'a Value]) -> BTreeSet<&'a str> {
    let mut open = Vec::new();
    let mut names = BTreeSet::new();
    for record in records {
        if cfg!(unix) {
            assert!(record["rss_mib"].as_u64() > Some(0), "{record}");
        }
        if let Some(phase) = record["phase"].as_str() {
            open.push(phase);
        } else if let Some(ended) = record["ended"].as_str() {
            assert_eq!(open.pop(), Some(ended), "{records:?}");
            assert!(record["ms"].is_u64(), "{record}");
            names.insert(ended);
        }
    }
    assert!(open.is_empty(), "{open:?}");
    names
}

#[test]
fn progress_gives_each_phase_its_time_memory_and_counts() {
    let app = Folder::app(&[("app.contract", &site(8))]);
    let build = ["build", "app.contract", "--target", "web", "--dev"];
    let output = ["--json", "-o", "app.plan"];
    let plan = app.parent().unwrap().join("app.plan");
    for args in [
        vec!["check", "app.contract", "--json"],
        [&build[..], &output[..]].concat(),
    ] {
        let plain = contract(app.parent().unwrap(), &args).output().unwrap();
        assert!(plain.status.success(), "{plain:?}");
        assert!(plain.stderr.is_empty(), "{plain:?}");
        let built = std::fs::read(&plan).ok();

        let progress = contract(app.parent().unwrap(), &args)
            .arg("--progress")
            .output()
            .unwrap();
        assert_eq!(progress.status, plain.status, "{progress:?}");
        assert_eq!(progress.stdout, plain.stdout);
        assert_eq!(std::fs::read(&plan).ok(), built);
        let (records, others) = split(&progress);

        let all: Vec<&Value> = records.iter().collect();
        ended_phases(&all);

        let check = only(&records, "phase", "check");
        assert_eq!(check["routes"], 10);
        assert_eq!(check["screens"], 9);
        assert_eq!(check["arms"], 2);
        let checked = only(&records, "ended", "check");
        assert_eq!(checked["resources"], 1);
        let lowered = only(&records, "ended", "lower");
        assert_eq!(lowered["resources"], 1);
        let census = others[0].strip_prefix("EXACT_FRAMING_CENSUS ").unwrap();
        let census: Value = serde_json::from_str(census).unwrap();
        assert_eq!(lowered["nodes"], census["plan_nodes"]);
        only(&records, "ended", "load");
        assert_eq!(
            records.iter().any(|r| r["ended"] == "encode"),
            built.is_some()
        );
    }
}

#[test]
fn a_stopped_compile_keeps_the_records_before_it() {
    // The largest page that is accepted: most of its compile comes after the first count.
    let app = Folder::app(&[("app.contract", &page(6))]);
    let mut child = contract(
        app.parent().unwrap(),
        &["check", "app.contract", "--progress"],
    )
    .stdout(Stdio::null())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();
    let mut lines = BufReader::new(child.stderr.take().unwrap()).lines();
    let mut kept = Vec::new();
    while !kept.iter().any(|l: &String| l.contains("\"expanding\"")) {
        kept.push(lines.next().expect("a count of the expansion").unwrap());
    }
    child.kill().unwrap();
    let status = child.wait().unwrap();
    assert_eq!(status.code(), if cfg!(unix) { None } else { Some(1) });
    let kept = kept.join("\n");
    assert!(kept.contains("\"ended\":\"load\""), "{kept}");
    assert!(kept.contains("\"phase\":\"check\""), "{kept}");
    assert!(!kept.contains("\"ended\":\"check\""), "{kept}");
}

/// The refusal needs neither the copies past the look ahead nor the checks after it. An error
/// found before the limit is still reported, and a request in the children changes nothing.
#[test]
fn a_page_far_past_the_copy_limit_is_refused_after_one_expansion() {
    for child in ["text \"child\"", "Ask()"] {
        let leaf = "text(\"secret words\")";
        let pad = "  ".repeat(3 + 14);
        let wide = format!(
            "column:\n{pad}  {child}\n{}",
            format!("{pad}  {leaf}\n").repeat(8)
        );
        let source = page(14).replace(leaf, wide.trim_end()).replacen(
            "    column:\n",
            "    column:\n      Missing()\n",
            1,
        ) + "type Name = { name: string }
component Ask:
  resource page = load() as shape Name
  view:
    text page.name
";
        let refused = check(&source, Some("progress"));
        assert!(!refused.status.success());
        let answer: Value = serde_json::from_slice(&refused.stdout).unwrap();
        let errors = answer["diagnostics"].as_array().unwrap();
        let ids: Vec<_> = errors.iter().map(|e| e["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["syntax-unknown-component", "syntax-inline-copies"]);
        let line = source.lines().position(|l| l == format!("{pad}column:"));
        assert_eq!(errors[1]["line"], line.unwrap() + 1);
        let message = errors[1]["message"].as_str().unwrap();
        assert!(message.contains("several places: `Wrap`."), "{message}");

        let (records, _) = split(&refused);
        let expansions: Vec<&Value> = records.iter().filter(|r| r["sites"].is_u64()).collect();
        let ended = expansions.iter().filter(|r| !r["expanded"].is_null());
        assert_eq!(ended.count(), 1, "{records:?}");
        assert!(expansions
            .iter()
            .all(|r| r["sites"].as_u64() <= Some(8_192)));
    }
}

/// An app that passes through every phase of the compiler. Its arm for another platform makes a
/// build for one platform compile a second program.
const EVERY_PHASE: &str = r#"type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  view:
    column:
      Wrap(a=true):
        Wrap(a=true):
          text "a"
      row a11y-merge=true:
        text "one"
        text "two"
      Shelf(w=10)
      Shelf(w=20)
      if page.platform == "android":
        text "Android"
      else:
        text "Other"

component Wrap(a: bool):
  slot
  view:
    column:
      if a:
        children
      else:
        children

component Shelf(w: number):
  state open = false
  view:
    column:
      Badge(w=w)
      Badge(w=3)

component Badge(w: number):
  view:
    column width=w:
      text "a"
      text "b"
"#;

#[cfg(unix)]
#[test]
fn progress_covers_every_phase_and_names_the_second_program() {
    let app = App::new();
    app.write("app.contract", EVERY_PHASE);
    app.write("app.ts", "export {}");
    let tools = super::build_refusals::install_driver(&app);
    let output = contract(&app.0, &["build", "app.contract", "--target", "android"])
        .args(["--json", "-o", "app.plan", "--progress"])
        .env("EXACT_TS_TOOLS_DIR", tools)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let (records, _) = split(&output);
    let (selected, whole): (Vec<_>, Vec<_>) = records.iter().partition(|r| !r["program"].is_null());
    assert!(selected.iter().all(|r| r["program"] == "selected"));

    let compile = [
        "check", "analyze", "evaluate", "rewrite", "admit", "inputs", "select", "lower",
        "warnings", "prune", "finish",
    ];
    assert_eq!(ended_phases(&selected), BTreeSet::from(compile));
    let mut all = BTreeSet::from(compile);
    all.extend(["load", "typescript", "encode"]);
    assert_eq!(ended_phases(&whole), all);

    for program in [&whole, &selected] {
        let calls = program.iter().filter(|r| r["site_product"].is_u64());
        assert_eq!(calls.count(), 1, "{program:?}");
    }
    let plan = std::fs::metadata(app.0.join("app.plan")).unwrap();
    let encoded = only(&records, "ended", "encode");
    assert_eq!(encoded["plan_bytes"], plan.len());
}

#[test]
fn a_large_program_gives_its_memory_back_before_the_selected_one_compiles() {
    let condition = "    column:
      if page.platform == \"android\":
        text \"Android\"
      else:
        text \"Other\"
";
    let declared = "  resource page = exactPage() as shape Page\n  state a = false\n";
    let leaf = format!("{}text(\"secret words\")\n", "  ".repeat(8));
    // The second page expands to 1,024 copies of its lines, which is more than 16,384 nodes.
    for (lines, beside) in [(1, true), (16, false)] {
        let source = page(5)
            .replacen(&leaf, &leaf.repeat(lines), 1)
            .replacen("  state a = false\n", declared, 1)
            .replacen("    column:\n", condition, 1);
        let app = App::new();
        app.write(
            "app.contract",
            &format!("type Page = {{ platform: string }}\n{source}"),
        );
        let output = contract(&app.0, &["build", "app.contract", "--target", "android"])
            .args(["--json", "-o", "app.plan", "--progress"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let (records, _) = split(&output);
        let marked = records.iter().any(|r| r["program"] == "selected");
        assert_eq!(marked, beside);
        let alone = records.iter().position(|r| r["phase"] == "selected");
        assert_eq!(alone.is_none(), beside);
        let Some(alone) = alone else { continue };
        let (whole, selected) = records.split_at(alone);
        for program in [whole, selected] {
            let program: Vec<_> = program.iter().collect();
            assert!(ended_phases(&program).is_superset(&BTreeSet::from(["check", "warnings"])));
            let checks = program.iter().filter(|r| r["phase"] == "check");
            assert_eq!(checks.count(), 1);
        }
    }
}

/// The passes that choose the shared components hold each repeated fill once. Only the selection
/// that lowering reads has the nodes of each place.
#[test]
fn the_passes_of_admission_hold_a_repeated_fill_once() {
    let held = |depth: usize| {
        let calls: String = (0..depth)
            .map(|i| format!("{}Two{i}(a=a):\n", "  ".repeat(3 + i)))
            .collect();
        let pad = "  ".repeat(3 + depth);
        // A component with a `role` reads its place and is never shared, so each place needs
        // nodes of its own.
        let wraps: String = (0..depth)
            .map(|i| {
                format!(
                    "component Two{i}(a: bool):
  slot
  view:
    if a:
      row role=\"group\" aria-label=\"wide\":
        children
    else:
      column role=\"group\" aria-label=\"narrow\":
        children
"
                )
            })
            .collect();
        let source = format!(
            "component App:
  state a = false
  view:
    column:
{calls}{pad}Badge(label=\"one\")
{pad}Badge(label=\"two\")
{pad}Row(label=\"three\")
component Badge(label: string):
  view:
    column:
      text label
      text label
component Row(label: string):
  view:
    column role=\"group\" aria-label=label:
      text label
{wraps}"
        );
        let app = App::new();
        app.write("app.contract", &source);
        let output = contract(&app.0, &["build", "app.contract", "--target", "web"])
            .args(["--json", "-o", "app.plan", "--progress"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let (records, _) = split(&output);
        let mut passes = Vec::new();
        let mut places = None;
        for record in &records {
            if record["phase"] == "select" {
                places = record["places"].as_u64();
            } else if record["ended"] == "select" {
                passes.push((places, record["nodes"].as_u64().unwrap()));
            }
        }
        let (last, passes) = passes.split_last().unwrap();
        assert!(!passes.is_empty() && passes.iter().all(|p| p.0 == Some(0)));
        assert_eq!(last.0, Some(1));
        let most = passes.iter().map(|p| p.1).max().unwrap();
        (most, last.1)
    };
    let (five, seven) = (held(5), held(7));
    assert!(seven.0 < 50 && seven.0 - five.0 <= 8, "{five:?} {seven:?}");
    assert!(five.1 > 200 && seven.1 > 3 * five.1, "{five:?} {seven:?}");
}

/// A compile that leaves out a constant arm takes the selection of the compile before it. A large
/// one is freed before the warnings and made again.
#[test]
fn only_a_small_selection_stays_for_the_next_compile() {
    // A `Tile` with a `role` is never shared, so its 200 lines stand in each place.
    let lines = "      text name\n".repeat(200);
    for (tiles, stays) in [(2, true), (90, false)] {
        let calls = "      Tile(name=\"a\")\n".repeat(tiles);
        let source = format!(
            "component App:
  view:
    column:
      Badge(label=\"one\")
      Badge(label=\"two\")
      Choice(on=false)
{calls}component Badge(label: string):
  view:
    column:
      text label
      text label
component Choice(on: bool):
  view:
    column role=\"group\" aria-label=\"choice\":
      if on:
        text \"On\"
      else:
        text \"Off\"
component Tile(name: string):
  view:
    column role=\"group\" aria-label=name:
{lines}"
        );
        let app = App::new();
        app.write("app.contract", &source);
        let output = contract(&app.0, &["build", "app.contract", "--target", "web"])
            .args(["--json", "-o", "app.plan", "--progress"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let (records, _) = split(&output);
        let prune = records.iter().position(|r| r["phase"] == "prune").unwrap();
        let (first, second) = records.split_at(prune);
        let selects = |part: &[Value]| part.iter().filter(|r| r["phase"] == "select").count();
        assert!(selects(first) > 0);
        assert_eq!(selects(second) == 0, stays, "{tiles}: {second:?}");
        let warnings = first.iter().find(|r| r["phase"] == "warnings").unwrap();
        assert_eq!(warnings["kept"].as_u64() > Some(0), stays, "{warnings}");
    }
}

#[test]
fn progress_covers_the_output_of_an_entry() {
    let app = Folder::app(&[
        (
            "app.contract",
            "type Props = { value: string }
component App:
  view:
    text \"App\"
component Card(value: string):
  view:
    column:
      text value
",
        ),
        (
            "app.json",
            r#"{"app":{"id":"dev.exact.test","name":"Test"},
                "widgets":[{"kind":"widget","component":"Card","props":"Props","refresh":"read",
                    "families":["systemSmall"],"preview":{"value":"hello"}}]}"#,
        ),
    ]);
    let args = ["build", "app.contract", "--entry", "widget"];
    let output = contract(app.parent().unwrap(), &args)
        .args(["--json", "-o", "card.plan", "--progress"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let (records, _) = split(&output);
    let plan = app.parent().unwrap().join("card.plan");
    let encoded = only(&records, "ended", "encode");
    assert_eq!(
        encoded["plan_bytes"],
        std::fs::metadata(plan).unwrap().len()
    );

    let refused = contract(app.parent().unwrap(), &args)
        .args(["--json", "-o", "other.plan", "--max-sites", "1"])
        .output()
        .unwrap();
    let errors: Value = serde_json::from_slice(&refused.stdout).unwrap();
    assert_eq!(errors[0]["id"], "compile-budget");
    assert_eq!(errors[0]["budget"]["observed"], 2);
    assert!(!app.parent().unwrap().join("other.plan").exists());

    let twice = contract(app.parent().unwrap(), &args)
        .args(["-o", "card.plan", "--progress", "--progress"])
        .output()
        .unwrap();
    assert_eq!(twice.status.code(), Some(2), "{twice:?}");
}

/// The slot holds a second call, so counting the controls alone would miss a copied fill.
#[test]
fn settled_controls_expand_like_two_single_site_components() {
    let build = |split_controls: bool| {
        let mut source = String::from(
            "component App:\n  state n = 0\n  action tap:\n    n = n + 1\n  view:\n    column:\n      text n.toString()\n",
        );
        for i in 0..200 {
            let call = match (split_controls, i % 2) {
                (true, 0) => "Open(act=tap)",
                (true, _) => "Pick(act=tap)",
                (false, 0) => "Control(kind=\"link\", act=tap)",
                (false, _) => "Control(kind=\"button\", act=tap)",
            };
            source += &format!("      {call}:\n        Caption(label=\"item {i}\")\n");
        }
        source += r#"component Caption(label: string):
  view:
    row role="group" aria-label=label:
      text label
"#;
        source += if split_controls {
            r#"component Open(act: action()):
  slot
  view:
    link href="/help":
      children
component Pick(act: action()):
  slot
  view:
    button press=act:
      children
"#
        } else {
            r#"component Control(kind: enum<"link", "button">, act: action()):
  slot
  view:
    if kind == "link":
      link href="/help":
        children
    else:
      button press=act:
        children
"#
        };
        let app = Folder::app(&[("app.contract", &source)]);
        let output = contract(
            app.parent().unwrap(),
            &["build", "app.contract", "--target", "web"],
        )
        .args(["--json", "-o", "app.plan", "--progress"])
        .output()
        .unwrap();
        assert!(output.status.success(), "{output:?}");
        let (records, _) = split(&output);
        let sites: Vec<_> = records
            .iter()
            .filter(|r| r["expanded"] == "App")
            .map(|r| r["sites"].as_u64().unwrap())
            .collect();
        let nodes = |phase: &str| {
            records
                .iter()
                .filter(|r| r["ended"] == phase)
                .filter_map(|r| r["nodes"].as_u64())
                .collect::<Vec<_>>()
        };
        (sites, nodes("check"), nodes("lower"))
    };
    let split = build(true);
    assert_eq!(split, (vec![602, 402], vec![602], vec![404]));
    assert_eq!(build(false), split);
}

#[test]
fn progress_counts_who_decides_a_branch_that_still_copies_its_fill() {
    let source = r#"component App:
  state open = false
  view:
    column:
      Outer(show=open):
        Frame(wide=true):
          text "one"
        Frame(wide=false):
          text "two"
      Frame(wide=open):
        text "three"
component Frame(wide: bool):
  slot
  view:
    if wide:
      row:
        text "wide"
        children
    else:
      column:
        children
component Outer(show: bool):
  slot
  view:
    if show:
      row:
        children
    else:
      column:
        children
"#;
    let output = check(source, Some("progress"));
    assert!(output.status.success(), "{output:?}");
    let (records, _) = split(&output);
    let first = records.iter().find(|r| r["expanded"] == "App").unwrap();
    assert!(!first["fills"].as_array().unwrap().is_empty());
    let branch = &first["branches"][0];
    assert_eq!(branch["name"], "Frame");
    assert!(first["held"].as_u64().unwrap() < first["sites"].as_u64().unwrap());
    assert_eq!(branch["line"], 15);
    assert_eq!(branch["callers"], 5);
    assert_eq!(branch["settled"], 4);
    // The settled calls share one copy of their text. Only the live one can show either place.
    assert_eq!(branch["kept"], 1);
    assert!(branch["hint"].as_str().unwrap().contains("two components"));
    assert_eq!(output.stdout, check(source, None).stdout);
}

fn web_build(source: &str) -> Vec<Value> {
    let app = App::new();
    app.write("app.contract", source);
    let output = contract(
        &app.0,
        &["build", "app.contract", "--target", "web", "--dev"],
    )
    .args(["--json", "-o", "app.plan", "--progress"])
    .output()
    .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    split(&output).0
}

#[test]
fn finish_skips_a_text_suffix_and_shares_equal_image_calls() {
    let source = r#"fn suffix() -> string = ".svg"
component App:
  view:
    column:
      text suffix()
"#;
    let records = web_build(source);
    assert_eq!(only(&records, "phase", "svg_images")["trace"], 0);
    let finish = records.iter().skip_while(|r| r["phase"] != "finish");
    assert!(finish.clone().next().is_some());
    assert!(!finish
        .take_while(|r| r["ended"] != "finish")
        .any(|r| r["expand"].is_string()));

    // Enough calls to share even after the first 8,192 sites.
    let calls = "      Photo(path=\"assets/picture.svg\")\n".repeat(3_000);
    let records = web_build(&format!(
        "{source}{calls}component Photo(path: string):
  view:
    column:
      image path alt=\"\"
      text \"photo\"
      text \"caption\"
"
    ));
    assert_eq!(only(&records, "phase", "svg_images")["trace"], 1);
    let mut trace = records.iter().skip_while(|r| r["phase"] != "svg_images");
    let root = trace.find(|r| r["expanded"] == "App").unwrap();
    assert!(
        root["held"].as_u64().unwrap() < root["sites"].as_u64().unwrap(),
        "{root}"
    );
    assert_eq!(
        trace.find(|r| r["ended"] == "svg_images").unwrap()["paths"],
        1
    );
}

#[test]
fn selecting_a_nested_status_again_keeps_the_root() {
    let records = web_build(
        r#"component App:
  state shade = "red"
  view:
    column:
      Card()
      Card()
      Outer(tint=shade)
      Outer(tint=shade)
      Mark(tint="red")
      Mark(tint="blue")
component Card:
  view:
    column:
      Badge()
component Badge:
  view:
    row role="status":
      text "Loading"
component Outer(tint: string):
  view:
    column:
      Mark(tint=tint)
component Mark(tint: string):
  view:
    svg width=16 height=16 viewBox="0 0 24 24" color=tint:
      path d="M2 2h20v20H2z" fill="currentColor"
"#,
    );
    let admission = records
        .iter()
        .skip_while(|r| r["phase"] != "admit")
        .take_while(|r| r["ended"] != "admit");
    // Inlining Badge changes only Card. Inlining Outer changes the page,
    // as does selecting just the two Mark calls with literal colors.
    let roots: Vec<_> = admission
        .filter(|r| r["expanded"] == "App")
        .map(|r| r["sites"].as_u64().unwrap())
        .collect();
    assert_eq!(roots, [1, 3, 7]);
    assert_eq!(only(&records, "ended", "lower")["component_uses"], 4);
}

fn layouts(tabs: usize, cards: usize, live: usize) -> String {
    let mut source = String::from(
        r#"routes nav:
  home "/" Home
  help "/help" Help
component App:
  view:
    main:
      outlet
component Help:
  view:
    text "Help"
component Home:
  state kind = "standard"
  state count = 0
  action tap:
    count = count + 1
  view:
    column:
      text count.toString()
"#,
    );
    for i in 0..tabs {
        let variant = if i >= tabs - live {
            "kind"
        } else {
            [
                r#""scrollable""#,
                r#""scrollable""#,
                r#""standard""#,
                r#""full""#,
            ][i % 4]
        };
        let compact = i % 2 == 0;
        source += &format!(
            r#"      Tabs(variant={variant}, compact={compact}):
        link href="/help":
          text "Tab {i}"
"#
        );
    }
    for i in 0..cards {
        let variant = ["link", "button", "surface"][i % 3];
        let href = if i % 3 == 0 {
            r#"some("/help")"#
        } else {
            "none"
        };
        source += &format!(
            r#"      Card(loading=false, variant="{variant}", href={href}, onPress=tap):
        row:
          text "Card {i}"
"#
        );
    }
    source
        + r#"style Small:
  padding=4
  gap=2
style Roll:
  padding=8
  overflow-x="auto"
style Standard:
  padding=12
  display="flex"
style Full:
  padding=16
  width="100%"
component Tabs(variant: string, compact: bool):
  slot
  view:
    if variant == "scrollable" && compact:
      view class=Small:
        children
    elif variant == "scrollable":
      view class=Roll:
        children
    elif variant == "standard":
      view class=Standard:
        children
    else:
      view class=Full:
        children
style Surface:
  padding=12
  border-radius=4
component Card(loading: bool, variant: string, href: string?, onPress: action()):
  slot
  view:
    if loading:
      view height=16
    elif variant == "link":
      link href=(href ?? "/"):
        children
    elif variant == "button":
      button press=onPress:
        children
    else:
      view class=Surface:
        children
"#
}

#[test]
fn settled_layouts_expand_only_the_chosen_outlet() {
    let run = |src: &str| {
        let output = check(src, Some("progress"));
        assert!(output.status.success(), "{output:?}");
        let (records, _) = split(&output);
        let first = records
            .into_iter()
            .find(|r| r["expanded"] == "App")
            .unwrap();
        let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
        (first, answer)
    };
    for (name, source, counts) in [
        ("Tabs", layouts(51, 0, 0), (772, 466)),
        ("Card", layouts(0, 18, 0), (241, 169)),
    ] {
        let (first, _) = run(&source);
        assert_eq!(first["sites"], counts.0, "{name}: {first}");
        assert_eq!(first["held"], counts.1, "{name}: {first}");
        assert!(
            first["branches"].as_array().unwrap().is_empty(),
            "{name}: {first}"
        );
    }
    let (first, answer) = run(&layouts(53, 18, 2));
    assert_eq!(first["sites"], 1036);
    assert_eq!(first["held"], 646);
    let branches = first["branches"].as_array().unwrap();
    assert_eq!(branches.len(), 1);
    assert_eq!(branches[0]["name"], "Tabs");
    assert_eq!(branches[0]["callers"], 53);
    assert_eq!(branches[0]["settled"], 51);
    assert_eq!(branches[0]["kept"], 2);
    let ids: Vec<_> = answer["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| &d["id"])
        .collect();
    assert_eq!(ids, ["lower-width-padding", "lower-flex-on-block"]);
}

/// 53 calls of a tab layout around a button that holds `label`. The last two read the layout from
/// state.
fn buttons(call: &str, label: &str) -> String {
    let mut source = String::from(
        r#"component App:
  state n = 0
  state selected = "a"
  action tap:
    n = n + 1
  view:
    column:
      text n.toString()
"#,
    );
    for i in 0..53 {
        let mode = [r#""a""#, r#""b""#, r#""c""#, r#""d""#][i % 4];
        let mode = if i < 51 { mode } else { "selected" };
        let call = call.replace("MODE", mode);
        source += &format!("      {call}:\n        button press=tap:\n          {label}\n");
    }
    source
        + r#"style Box0:
  padding=4
style Box1:
  padding=8
style Box2:
  padding=12
style Box3:
  padding=16
component Wrap(mode: string):
  slot
  view:
    if mode == "a":
      view class=Box0:
        children
    elif mode == "b":
      view class=Box1:
        children
    elif mode == "c":
      view class=Box2:
        children
    else:
      view class=Box3:
        children
component Pass(mode: string):
  slot
  view:
    Wrap(mode=mode):
      children
component Label:
  view:
    text "Label"
component Title(of: string):
  derive shown = of + "!"
  view:
    text shown
component Switch:
  state on = true
  view:
    text (on ? "on" : "off")
component Asks:
  resource badge = load() as shape Badge
  view:
    text badge.name
component Sends:
  mutation saved as shape Badge
  action save:
    send saved = load()
  view:
    text (pending(saved) ? "Saving" : "Save")
component Ticks:
  state n = 0
  action add:
    n = n + 1
  task count mount:
    every(1000, add)
  view:
    text n.toString()
component Named:
  derive target = localId("label")
  view:
    text "Label" id=target
type Badge = {
  name: string,
}
"#
}

/// A component in the children costs what its view costs written there, in a wrapper that forwards
/// them too. So does one that asks, sends, runs a task or names an element.
#[test]
fn settled_layouts_expand_a_component_in_their_children_once() {
    let first = |call: &str, label: &str| {
        let output = check(&buttons(call, label), Some("progress"));
        assert!(output.status.success(), "{output:?}");
        let (records, _) = split(&output);
        let first = records.into_iter().find(|r| r["expanded"] == "App");
        let first = first.unwrap();
        let [wrap] = &first["branches"].as_array().unwrap()[..] else {
            panic!("{first}");
        };
        let counts = ["callers", "settled", "kept"].map(|count| wrap[count].as_u64().unwrap());
        assert_eq!(counts, [53, 51, 2], "{call} {label}: {first}");
        ["sites", "held"].map(|count| first[count].as_u64().unwrap())
    };
    for call in ["Wrap(mode=MODE)", "Pass(mode=MODE)"] {
        for label in [
            r#"text "Label""#,
            "Label()",
            r#"Title(of="Label")"#,
            "Switch()",
            "Asks()",
            "Sends()",
            "Ticks()",
            "Named()",
        ] {
            assert_eq!(first(call, label), [797, 479], "{call} {label}");
        }
    }
}

/// One card is too few calls for a shared definition. The page is then lowered from the nodes
/// that were checked, and expanded once more without the other arms.
#[test]
fn a_settled_layout_needs_no_second_expansion_to_lower() {
    let output = check(&layouts(0, 1, 0), Some("progress"));
    assert!(output.status.success(), "{output:?}");
    let (records, _) = split(&output);
    let expanded = records.iter().filter(|r| r["expanded"] == "App");
    let counts: Vec<_> = expanded.map(|r| (&r["sites"], &r["held"])).collect();
    assert_eq!(counts.len(), 2, "{counts:?}");
    assert_eq!(*counts[0].0, 20);
    assert_eq!(*counts[0].1, 16);
}

/// The ordinary check expands every outlet. The first pass of compilation
/// can share the chosen one, including when the publisher refuses a class.
#[test]
fn checking_a_settled_layout_agrees_with_publication() {
    use contract_lower::{lower_all, tags::style, Profile};
    let mut seed = 37_u32;
    let mut next = |bound| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 16) as usize % bound
    };
    for case in 0..32 {
        let mut source = layouts(1 + next(4), 1 + next(4), next(2));
        for class in ["Small", "Roll", "Standard", "Full", "Surface"] {
            let tag = ["view", "column", "row"][next(3)];
            source = source.replace(
                &format!("view class={class}"),
                &format!("{tag} class={class}"),
            );
        }
        let change = match case % 4 {
            0 => ("view height=16", "view height=-1"),
            1 => ("class=Full", "class=Missing"),
            2 => ("loading=false", "loading=true"),
            _ => ("compact=true", "compact=false"),
        };
        source = source.replace(change.0, change.1);
        for text in ["Tab", "Card"] {
            for i in 0..4 {
                let label = [
                    format!(r#"text "{text} {i}""#),
                    "Label()".into(),
                    format!(r#"Title(of="{text} {i}")"#),
                    "Switch()".into(),
                    ["Sends()", "Named()"][next(2)].into(),
                    "Tabs(variant=\"full\", compact=false):\n            Label()".into(),
                ];
                source = source.replace(&format!(r#"text "{text} {i}""#), &label[next(6)]);
            }
        }
        source += &buttons("", "")[buttons("", "").find("component Label").unwrap()..];
        let file = contract_syntax::parse(&source).unwrap();
        let compile = |shared| {
            let checked = if shared {
                contract_types::check_all_with_holes(&file, true, style, None).0
            } else {
                contract_types::check_all(&file, true, style, None)
            }
            .unwrap();
            let analysis = contract_analyze::check(&checked).unwrap();
            let mut warnings = Vec::new();
            let plan = lower_all(
                &checked,
                &analysis,
                None,
                true,
                Profile::Web,
                Some(&mut warnings),
            )
            .map(|(plan, _)| plan.encode());
            (plan, warnings)
        };
        let full = compile(false);
        assert_eq!(full.0.is_ok(), case % 4 >= 2, "{source}");
        let shared = compile(true);
        assert!(shared == full, "case {case}\n{source}");
    }
}
