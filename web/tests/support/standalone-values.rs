//! Pages whose turns compare or hold lists, records and options.
use super::standalone_actions::{
    browser_command, compare_in_browser, compare_records, press, read_case,
};
use serde_json::json;

#[test]
#[ignore = "Chrome presses a page whose state starts from a comparison of lists."]
fn standalone_action_runs_where_state_starts_from_a_comparison() {
    compare_in_browser(press(
        "comparison",
        crate::output::tests::COMPARED,
        &["same", "picked", "seen"],
    ));
}

const STATS: &str = r#"type Stats = { average: number }
component App:
  state count = 0
  state saved = false
  state stats = Stats(average=1)
  state best: Stats? = none
  state marks = [1e308, 1e308]
  action keep(value: Stats):
    saved = true
    stats = value
  action keepScore(value: Stats, score: number):
    saved = true
    stats = Stats(average=value.average + score)
  action keepBoth(value: Stats, list: number[]):
    saved = true
    marks = list
  action run:
    saved = true
    WRITE
  action halve:
    count = count / 2
  view:
    column:
      BUTTON
      button "Halve" press=halve
      if saved:
        text "Saved" testId="note"
      text saved.toString() testId="saved"
      text `${stats.average} ${best?.average ?? 0} ${marks.length}` testId="values"

component Saver
  props
    count: number
    name: string
    average: number
    save: action(Stats, number)
  view
    button "Save" press=save(Stats(average=average), 1 / count) testId=name

component Both
  props
    name: string
    save: action()
  view
    button "Save" press=save testId=name

component Frame
  slot
  view
    column
      children
"#;

#[test]
#[ignore = "Chrome and the runner refuse an infinite number inside a value that an action takes or stores."]
fn standalone_action_refuses_an_infinite_number_inside_a_value() {
    let scratch = tempfile::tempdir().unwrap();
    let run = r#"button "Run" press=run testId="run""#;
    let saver = |average| {
        format!("Saver(count=count, average={average}, name=\"run\", save=keepScore)\n      Saver(count=count, average={average}, name=\"other\", save=keepScore)")
    };
    let (child, child_number) = (saver("5 / count"), saver("5"));
    let both = |list| {
        let save = format!("keepBoth(Stats(average=5 / count), {list})");
        format!("Both(name=\"run\", save={save})\n      Both(name=\"other\", save={save})")
    };
    let (curried, argument_order) = (both("[1]"), both("range(count - 1)"));
    let fill = "for row, i in [Stats(average=5 / count)] key=i:\n        Frame():\n          \
                button \"Run\" press=keep(row) testId=\"run\"\n      Frame():\n        text \"Other\"";
    let order = "stats = Stats(average=5 / count)\n    marks = range(count - 1)";
    let cases = [
        (
            "record",
            "stats = Stats(average=5 / count)",
            run,
            "NonFiniteValue",
        ),
        (
            "option",
            "best = some(Stats(average=5 / count))",
            run,
            "NonFiniteValue",
        ),
        (
            "list",
            "marks = marks.concat([5 / count])",
            run,
            "NonFiniteValue",
        ),
        ("sum", "marks = [sum(marks)]", run, "NonFiniteValue"),
        (
            "argument",
            "count = 0",
            r#"button "Run" press=keep(Stats(average=5 / count)) testId="run""#,
            "NonFiniteValue",
        ),
        ("child", "count = 0", &child, "\"value\""),
        ("child_number", "count = 0", &child_number, "\"score\""),
        ("curried", "count = 0", &curried, "\"value\""),
        ("fill", "count = 0", fill, "NonFiniteValue"),
        // The action computes every value before it checks one.
        ("write_order", order, run, "RangeCount"),
        ("argument_order", "count = 0", &argument_order, "RangeCount"),
    ];
    let records = cases.map(|(name, write, button, reason)| {
        let source = STATS.replace("WRITE", write).replace("BUTTON", button);
        let case = press(name, &source, &["saved", "values"]);
        let record = read_case(scratch.path(), case);
        assert!(
            record["turnRefusal"].to_string().contains(reason),
            "{record}"
        );
        record
    });
    compare_records(scratch.path(), &records);
    for mut record in records {
        // These two refuse for another reason, so they hold only the order of the checks.
        if record["name"].as_str().unwrap().ends_with("order") {
            continue;
        }
        let page = &mut record["publications"][0]["html"];
        let mut seeded = page.as_str().unwrap().to_owned();
        for check in ["finite", "$finite"] {
            let check = format!("function {check}(value,name){{");
            seeded = seeded.replace(&check, &format!("{check}return value;"));
        }
        assert_ne!(*page, seeded);
        *page = json!(seeded);
        let output = browser_command(scratch.path(), &json!([record]))
            .output()
            .unwrap();
        let report = String::from_utf8_lossy(&output.stderr);
        assert!(
            report.contains("Unexpected: "),
            "{} passed without its check: {report}",
            record["name"]
        );
    }
}
