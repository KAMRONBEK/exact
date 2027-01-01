//! A resource whose identifying arguments change every launch (LLP 1027.005):
//! its kept answer can never be shown, and the warning names the `with` repair.

use super::warnings::warned;

#[test]
fn an_identifying_argument_of_the_launch_is_named_with_with() {
    let library = |call: &str| {
        format!("type Time = {{\n  epochAtZero: number,\n  seed: number,\n  utcOffset: number,\n}}\ntype Library = {{\n  ready: bool,\n}}\nfn start(t: Time) -> number = t.epochAtZero\ncomponent App\n  resource time = exactTime() as shape Time\n  resource recording = saved() as shape Time\n  derive origin = time.epochAtZero\n  derive clock = time\n  state minute = 0\n  derive now = time.epochAtZero + minute * 60000\n  state since = 0\n  resource lib = {call} as shape Library\n  action begin\n    if minute > 0\n      since = time.epochAtZero\n  view\n    button \"x\" press=begin\n")
    };
    const KEPT: &str = "the source receives it where it did";
    const MOVED: &str = "so change `library`'s parameters to that order too";
    for (call, said, declaration, order) in [
        (
            "library(time.epochAtZero)",
            "time.epochAtZero",
            "library() with time.epochAtZero",
            KEPT,
        ),
        (
            "library(time.seed)",
            "time.seed",
            "library() with time.seed",
            KEPT,
        ),
        ("library(origin)", "origin", "library() with origin", KEPT),
        (
            "library(start(time))",
            "start(time)",
            "library() with start(time)",
            KEPT,
        ),
        ("library(since)", "since", "library() with since", KEPT),
        // Equal to the epoch at launch, as the runner finds it: `minute`
        // starts at 0 (the Linear Port's `now`).
        ("library(now)", "now", "library() with now", KEPT),
        (
            "library(time.epochAtZero + minute)",
            "…",
            "library() with …",
            KEPT,
        ),
        ("library([time.seed])", "…", "library() with …", KEPT),
        (
            "library(clock.seed)",
            "clock.seed",
            "library() with clock.seed",
            KEPT,
        ),
        (
            "library(minute, time.epochAtZero)",
            "time.epochAtZero",
            "library(minute) with time.epochAtZero",
            KEPT,
        ),
        (
            "library(time.epochAtZero) with minute",
            "time.epochAtZero",
            "library() with time.epochAtZero, minute",
            KEPT,
        ),
        (
            "library(time.epochAtZero, minute, \"all\")",
            "time.epochAtZero",
            "library(minute, \"all\") with time.epochAtZero",
            MOVED,
        ),
    ] {
        let (result, warnings) = contract::compile_warned(&library(call));
        result.unwrap();
        let ids: Vec<_> = warnings
            .iter()
            .map(|w| (w.id.as_str(), w.span.line))
            .collect();
        assert_eq!(ids, [("lower-resource-launch-identity", 18)], "{call}");
        let message = &warnings[0].message;
        assert!(
            message.contains(&format!("because `{said}` changes every launch"))
                && message.contains(&format!("(`resource lib = {declaration}`)"))
                && message.contains(order),
            "{message}"
        );
    }
    // After `with`; a time made from the epoch that differs from it at
    // launch; what stays from one launch to the next; and a field of that
    // name on the app's own record.
    for call in [
        "library() with time.epochAtZero, time.seed",
        "library(time.epochAtZero + 60000)",
        "library(time.epochAtZero - minute * 0 + 1)",
        "library(time.utcOffset)",
        "library(minute)",
        "library(recording.epochAtZero)",
        "library(recording.seed)",
        "library(start(recording))",
    ] {
        assert_eq!(warned(&library(call)), [], "{call}");
    }
}

#[test]
fn keep_resource_gated_by_is_ok_or_not_pending_warns_1240_002() {
    let app = r#"type Reply = { title: string, subtitle: string? }
source item() -> Reply:
  url "https://example.org/item"

component App:
  resource product = item() as shape Reply else empty() keep
  derive ready = !pending(product)
  derive title = product.title
  derive caption = ready ? title : "…"
  state flag: bool = true
  derive show = flag ? !pending(product) : false
  derive exported = !pending(product)
  provide:
    exported
    title
  state saved: string = ""
  action save(s: string):
    saved = s
  view:
    column:
"#;
    let gates =
        format!("{app}      if ready:\n        text title\n      if ready:\n        text title\n");
    let lines: Vec<_> = warned(&gates)
        .into_iter()
        .filter(|(id, _)| id == "lower-keep-gated-by-pending")
        .map(|(_, line)| line)
        .collect();
    assert_eq!(lines, [21, 23]);
    let count = |source: &str| {
        warned(source)
            .iter()
            .filter(|(id, _)| id == "lower-keep-gated-by-pending")
            .count()
    };
    for (view, expected) in [
        ("text title\n      match product.ok:\n        case some(_):\n          text \"Ready\"\n        case none:\n          text \"Waiting\"", 0),
        ("match product.ok:\n        case some(p):\n          text p.title\n        case none:\n          text \"Waiting\"", 1),
        ("if exported:\n        text title", 1),
        ("if show:\n        text product.title", 1),
        ("if (flag ? ready : true):\n        text title", 0),
        ("if ready:\n        text title\n      else:\n        match product.subtitle:\n          case some(s):\n            text \"Waiting\"\n          case none:\n            text \"…\"", 1),
        ("if ready:\n        text title\n      else:\n        match product.subtitle:\n          case some(s):\n            text s\n          case none:\n            text \"…\"", 0),
        ("text product.title\n      text (ready ? \"Ready\" : \"Refreshing\")", 0),
        ("text product.title\n      text (!pending(product) ? \"Ready\" : \"Refreshing\")", 0),
        ("let label = product.title\n      if !pending(product):\n        text label", 1),
        ("let done = !pending(product)\n      if done:\n        text product.title", 1),
        ("if ready:\n        text product.title\n      else:\n        for product in [\"a\"] key=product:\n          text product", 1),
        ("if ready:\n        text product.title\n      else:\n        text ([\"a\"].map(product => product).join(\",\"))", 1),
        ("if ready:\n        text product.title\n      else:\n        if product.title != \"\":\n          text \"Waiting\"", 1),
        ("if ready:\n        button \"Save\" press=save(product.title)", 0),
        ("text caption", 1),
        ("if product is Ok:\n        text \"Ready\"", 0),
        ("if product.title != \"\":\n        text title", 0),
        ("if ready:\n        text (current(product) ? \"Ready\" : \"…\")", 0),
        ("if ready:\n        text product.title", 1),
        ("if pending(product):\n        text \"…\"\n      else:\n        text title", 1),
        ("if product is Ok:\n        Title(value=title)", 1),
        ("text (!pending(product) ? product.title : \"…\")", 1),
        ("text (ready ? title : product.title)", 0),
        ("text (pending(product) ? title : \"…\")", 0),
        ("match product:\n        case Ok(p):\n          text p.title\n        case _:\n          text \"…\"", 1),
        ("text (match product { case Ok(p) => p.title, case _ => \"…\" })", 1),
        ("text (match product { case Ok(p) => \"Ready\", case _ => \"…\" })", 0),
    ] {
        let source = format!("{app}      {view}
component Title(value: string):
  view:
    text value
");
        assert_eq!(count(&source), expected, "{view}");
    }

    let cards = "      Card(show=true):\n        text \"Other\"\n".repeat(7);
    for last in [
        "Card(show=ready):\n        text product.title",
        "if ready:\n        text title\n      else:\n        Card(show=false):\n          text title",
    ] {
        let source = format!(
            "{app}{cards}      {last}
component Card(show: bool):
  slot
  view:
    column:
      if show:
        children
"
        );
        assert_eq!(count(&source), 1, "{last}");
    }

    let calls = "      Title(show=true, value=\"Other\")\n".repeat(7);
    let source = format!(
        "{app}{calls}      Title(show=ready, value=product.title)
component Title(show: bool, value: string):
  view:
    column:
      if show:
        text value
"
    );
    assert_eq!(count(&source), 1);
}

#[test]
fn a_repeated_resource_gets_one_repair_using_its_own_parameters() {
    let src = r#"type Clock = {
  epochAtZero: number,
}
type ResultInfo = {
  ready: bool,
}
component App
  resource clock = exactTime() as shape Clock
  view
    column
      Row(time=clock, item=3)
      Row(time=clock, item=4)
component Row
  props
    time: Clock
    item: number
  resource result = fetchPage(item, time.epochAtZero) as shape ResultInfo
  view
    text "Row"
"#;
    let (plan, warnings) = contract::compile_warned(src);
    plan.unwrap();
    let rows: Vec<_> = warnings
        .iter()
        .filter(|w| w.id == "lower-resource-launch-identity")
        .collect();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].span.line, 17);
    assert!(
        rows[0]
            .message
            .contains("resource result = fetchPage(item) with time.epochAtZero"),
        "{rows:?}"
    );
}

#[test]
fn each_file_reports_its_own_gate_on_a_kept_answer() {
    let dir = crate::folder::Folder::new();
    let path = dir.write(
        "app.contract",
        r#"use Draft from "./draft.contract"
use Entry from "./entry.contract"
type Reply = { title: string }
source item() -> Reply:
  url "https://example.org/item"
component App:
  resource product = item() as shape Reply else empty() keep
  derive ready = !pending(product)
  view:
    column:
      Draft(show=ready, label=product.title)
      Entry(show=ready, label=product.title)
"#,
    );
    for name in ["Draft", "Entry"] {
        dir.write(
            &format!("{}.contract", name.to_lowercase()),
            &format!("component {name}(show: bool, label: string):\n  view:\n    if show:\n      text label\n"),
        );
    }
    let (result, warnings) = contract::compile_path_all_warned(&path, false);
    result.unwrap();
    let mut files: Vec<_> = warnings
        .iter()
        .filter(|w| w.id == "lower-keep-gated-by-pending")
        .map(|w| (w.file.as_deref().unwrap(), w.span.line))
        .collect();
    files.sort_unstable();
    assert_eq!(
        files,
        [
            (dir.join("draft.contract").as_path(), 3),
            (dir.join("entry.contract").as_path(), 3)
        ]
    );
}
