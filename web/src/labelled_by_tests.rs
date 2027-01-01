//! Native plans bind control names. HTML keeps the author's ID references.
use crate::{prepare, regressions_tests::fixture};
use exact_core_engine::{CoreEngine, HostInputs};
use exact_core_plan::StyleColumn;
use exact_engine_api::{Engine, Event, Verdict, DEFAULT_VIEWPORT};
use exact_scene::{Acknowledgement, Snapshot};
use std::path::Path;

struct Measure;
impl exact_engine_api::StyledPlatform for Measure {
    fn measure(&self, r: &exact_engine_api::Measurement<'_>) -> exact_engine_api::Metrics {
        let len: usize = r.runs.iter().map(|run| run.text.len()).sum();
        exact_engine_api::Metrics::new(len as f32 * 8., 16., 12.)
    }
}

type Names<'a> = &'a [(&'a str, &'a str)];

fn apple(entry: &Path, before: Names, press: &str, after: Names) {
    for (host, column) in [("ios", StyleColumn::Ios), ("macos", StyleColumn::Mac)] {
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(entry, host).unwrap()
        else {
            unreachable!()
        };
        let mut engine = CoreEngine::selected(
            plan,
            1,
            HostInputs {
                viewport: DEFAULT_VIEWPORT,
                platform: Box::new(Measure),
                column,
            },
            exact_core_link::dynamic(column),
        )
        .unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        let first = engine.take_revision().unwrap().unwrap();
        scene.apply(&first).unwrap();
        let tree = engine.style_snapshot().unwrap();
        let node = |id: &str| tree.find_by_test_id(id).unwrap();
        let check = |scene: &Snapshot, expected: Names| {
            for &(id, name) in expected {
                assert_eq!(scene.name(node(id)).as_deref(), Some(name), "{host} {id}");
            }
        };
        check(&scene, before);
        if !press.is_empty() {
            let h = first.header;
            assert_eq!(
                engine.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
                Verdict::Accepted
            );
            assert_eq!(
                engine.post(Event::Press { node: node(press) }),
                Verdict::Queued
            );
            assert_eq!(engine.run(), Verdict::Accepted);
            if let Some(update) = engine.take_revision().unwrap() {
                scene.apply(&update).unwrap();
            }
            check(&scene, after);
        }
    }
}

enum Web<'a> {
    Labels(&'a [&'a str], &'a [&'a str]),
    Mounted(&'a str),
    Refused(&'a str),
}
use Web::*;

fn check(source: &str, before: Names, press: &str, after: Names, web: Web) {
    let (_temp, mut build) = fixture(source);
    let entry = build.app.join("app.contract");
    apple(&entry, before, press, after);
    if matches!(web, Mounted(_)) {
        std::fs::write(
            build.app.join("app.json"),
            r#"{"app":{"id":"dev.exact.test","name":"Test"},"web_mounted_references":true}"#,
        )
        .unwrap();
    }
    for development in [false, true] {
        build.development = development;
        match web {
            Refused(reason) => {
                crate::regressions_tests::refused(&build, reason);
            }
            Mounted(ids) => {
                let site = prepare(&build).unwrap();
                let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
                assert!(html.contains(&format!(r#"data-exact-ref-aria-labelledby="{ids}""#)));
                assert!(!html.contains(" aria-label="));
                assert!(!html.contains("aria-activedescendant"));
            }
            Labels(labels, refs) => {
                let site = prepare(&build).unwrap();
                let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
                for (attr, expected) in [("aria-label", labels), ("aria-labelledby", refs)] {
                    let token = format!(" {attr}=\"");
                    let values: Vec<_> = html
                        .split(&token)
                        .skip(1)
                        .map(|rest| rest.split_once('"').unwrap().0)
                        .collect();
                    assert_eq!(values, expected, "{attr} in {source}");
                }
            }
        }
    }
}

fn form(body: &str) -> String {
    format!("component App:\n  state on = false\n  action flip:\n    on = !on\n  view:\n    column:\n      {body}\n")
}

#[test]
fn grouped_settings_publish_live_and_static_labels() {
    let source = include_str!("../../semantics/corpus/views/labelled-controls.contract");
    check(
        source,
        &[
            ("switch", "Reminders"),
            ("menu", "Units"),
            ("edit", "Notifications"),
            ("field", "Name Profile"),
            ("slider", "Volume"),
        ],
        "edit",
        &[("switch", "Daily reminders"), ("field", "Name")],
        Labels(
            &["Fallback"],
            &["alerts", "units", "action", "name profile", "level"],
        ),
    );
}

/// A browser leaves hidden text out of a label's name; a native host does the same.
#[test]
fn a_label_takes_its_title_from_shown_text() {
    for title in [
        r#"text "Daily" display=(on ? "flex" : "none")"#,
        r#"text "Daily" aria-hidden=(!on)"#,
        "text display=(on ? \"flex\" : \"none\")\n          text \"Daily\"",
        "row display=(on ? \"flex\" : \"none\")\n          text \"Daily\"",
    ] {
        check(
            &form(&format!(
                "label:\n        {title}\n        text \"Reminders\"\n        input testId=\"field\"\n      button \"Show\" press=flip testId=\"flip\""
            )),
            &[("field", "Reminders")],
            "flip",
            &[("field", "Daily Reminders")],
            Labels(&[], &[]),
        );
    }
}

#[test]
fn empty_titles_and_whitespace() {
    for (body, name, labels) in [
        (
            r#"text "" id="a"
      button "Save" aria-labelledby="a" testId="target""#,
            "Save",
            &[][..],
        ),
        (
            r#"text "Label" aria-label="" id="a"
      button "Label" aria-labelledby="a" testId="target""#,
            "Label",
            &[""],
        ),
        (
            r#"text "Label" id="a" aria-label="  "
      button "Label" aria-labelledby="a" testId="target""#,
            "Label",
            &["  "],
        ),
        (
            r#"text "Title" aria-label="Other" id="a"
      button "Title" aria-labelledby="a" testId="target""#,
            "Other",
            &["Other"],
        ),
    ] {
        check(
            &form(body),
            &[("target", name)],
            "",
            &[],
            Labels(labels, &["a"]),
        );
    }
    check(
        &form(
            r#"text "" id="a"
      button "Save" aria-labelledby="a" aria-label="Fallback" testId="target"
      input aria-labelledby="a" aria-label="Direct" testId="field""#,
        ),
        &[("target", "Fallback"), ("field", "Direct")],
        "",
        &[],
        Labels(&["Fallback", "Direct"], &["a", "a"]),
    );
    check(
        &form(
            r#"text "" id="a"
      text "Prefix" id="b"
      button "Save" aria-labelledby="a b" testId="target""#,
        ),
        &[("target", "Prefix")],
        "",
        &[],
        Labels(&[], &["a b"]),
    );
    check(
        &form(
            r#"text "Street   address" id="a"
      input aria-label="Street address" aria-labelledby="a" testId="target"
      text "  East " id="b"
      text " West" id="c"
      button "East West" aria-labelledby="b c" testId="two""#,
        ),
        &[("target", "Street address"), ("two", "East West")],
        "",
        &[],
        Labels(&["Street address"], &["a", "b c"]),
    );
}

#[test]
fn live_titles_restore_labels_and_captions() {
    check(
        &form(
            r#"text (on ? "" : "Title") id="a"
      button "Edit" aria-labelledby="a" aria-label="Fallback" testId="target"
      button "Save" aria-labelledby="a" testId="caption"
      button aria-labelledby="a" testId="nested":
        text "Save"
        text "now"
      input aria-labelledby="a" aria-label="Direct" testId="field"
      button "Toggle" press=flip testId="flip""#,
        ),
        &[
            ("target", "Title"),
            ("caption", "Title"),
            ("nested", "Title"),
            ("field", "Title"),
        ],
        "flip",
        &[
            ("target", "Fallback"),
            ("caption", "Save"),
            ("nested", "Save now"),
            ("field", "Direct"),
        ],
        Labels(&["Fallback", "Direct"], &["a", "a", "a", "a"]),
    );
}

#[test]
fn chained_references_stop_at_the_first_text() {
    for (label, labels) in [("", &[][..]), (r#" aria-label="Original""#, &["Original"])] {
        let body = format!(
            r#"text "Title" id="a"
      text "Original"{label} id="b" aria-labelledby="a"
      button "Original" aria-labelledby="b" testId="target""#
        );
        check(
            &form(&body),
            &[("target", "Original")],
            "",
            &[],
            Labels(labels, &["a", "b"]),
        );
    }
}

#[test]
fn literal_lists_respect_order_visibility_and_control_boundaries() {
    check(
        &form(
            r#"text "Alpha" id="a"
      text "Beta" id="b"
      input aria-labelledby="a" testId="one"
      button "Caption" aria-labelledby="b a" testId="two"
      button "Caption" aria-labelledby="a" aria-label="Mine" testId="own"
      text "Hidden" id="h" display="none"
      input aria-labelledby="h" testId="hidden"
      text "Secret" id="s" aria-hidden=true
      input aria-labelledby="s" testId="secret"
      button "Caption" id="self" aria-labelledby="self" testId="self"
      button "Delete" id="del" aria-labelledby="del a" aria-label="Remove" testId="del"
      button "Caption" aria-labelledby="a a" testId="dup""#,
        ),
        &[
            ("one", "Alpha"),
            ("two", "Beta Alpha"),
            ("own", "Alpha"),
            ("hidden", "Hidden"),
            ("secret", "Secret"),
            ("self", "Caption"),
            ("del", "Remove Alpha"),
            ("dup", "Alpha Alpha"),
        ],
        "",
        &[],
        Labels(
            &["Mine", "Remove"],
            &["a", "b a", "a", "h", "s", "self", "del a", "a a"],
        ),
    );
    check(
        &form(r#"button "Edit" id="me" aria-label="Self" aria-labelledby="me" testId="target""#),
        &[("target", "Self")],
        "",
        &[],
        Labels(&["Self"], &["me"]),
    );
    check(
        &form(
            r#"text "Alpha" id="a"
      button "Remove" id="b" aria-labelledby="b a" testId="first"
      button "Delete" id="c" aria-labelledby="a c" aria-label="Remove" testId="last"
      button press=flip id="d" aria-labelledby="a d" testId="nested":
        row:
          text (on ? "Undo" : "Remove")
          text "item"
      button "Other" aria-labelledby="b a" testId="other""#,
        ),
        &[
            ("first", "Remove Alpha"),
            ("last", "Alpha Remove"),
            ("nested", "Alpha Remove item"),
            ("other", "Other"),
        ],
        "nested",
        &[("nested", "Alpha Undo item")],
        Labels(&["Remove"], &["b a", "a c", "a d", "b a"]),
    );
}

#[test]
fn controls_follow_live_titles() {
    check(
        &form(
            r#"text (on ? "After" : "Before") id="a"
      button "Edit" aria-labelledby="a" press=flip testId="target""#,
        ),
        &[("target", "Before")],
        "target",
        &[("target", "After")],
        Labels(&[], &["a"]),
    );
    check(
        &form(
            r#"text (on ? "Changed" : "Before") id="a"
      input type="checkbox" switch aria-labelledby="a" testId="switch"
      select value="a" aria-labelledby="a" testId="menu":
        option "One" value="a"
      button "Caption" aria-labelledby="a" testId="button"
      input aria-labelledby="a" testId="field"
      input type="range" aria-labelledby="a" testId="slider"
      button "Toggle" press=flip testId="flip""#,
        ),
        &[
            ("switch", "Before"),
            ("menu", "Before"),
            ("button", "Before"),
            ("field", "Before"),
            ("slider", "Before"),
        ],
        "flip",
        &[
            ("switch", "Changed"),
            ("menu", "Changed"),
            ("button", "Changed"),
            ("field", "Changed"),
            ("slider", "Changed"),
        ],
        Labels(&[], &["a"; 5]),
    );
    check(
        &form(
            r#"text (on ? "" : "Title") id="a"
      button "Caption" aria-labelledby="a" aria-label="Fallback" testId="target"
      if on:
        text "On"
      button "Toggle" press=flip testId="flip""#,
        ),
        &[("target", "Title")],
        "flip",
        &[("target", "Fallback")],
        Labels(&["Fallback"], &["a"]),
    );
    check(
        &form(
            r#"text (on ? "East" : "West") id="a"
      text (on ? "One" : "Two") id="b"
      button "Caption" aria-labelledby="a b" testId="target"
      button "Toggle" press=flip testId="flip""#,
        ),
        &[("target", "West Two")],
        "flip",
        &[("target", "East One")],
        Labels(&[], &["a b"]),
    );
}

#[test]
fn component_titles_and_repeated_rows() {
    check(
        &form(
            r#"Heading(word="Outside")
      button "Caption" aria-labelledby="a" testId="target"

component Heading(word: string):
  view:
    text word id="a""#,
        ),
        &[("target", "Outside")],
        "",
        &[],
        Labels(&[], &["a"]),
    );
    check(
        &form(
            r#"text "Outside" id="a"
      Child()

component Child:
  view:
    button "Caption" aria-labelledby="a" testId="target""#,
        ),
        &[("target", "Outside")],
        "",
        &[],
        Labels(&[], &["a"]),
    );
    check(
        &form(
            r#"Field(word="Local")

component Field(word: string):
  view:
    row:
      text word id="a"
      button "Caption" aria-labelledby="a" testId="target""#,
        ),
        &[("target", "Local")],
        "",
        &[],
        Labels(&[], &["a"]),
    );
    check(
        &form(
            r#"Heading(word="Outside")
      button "Caption" aria-labelledby="a" testId="target"

component Heading(word: string):
  state active = false
  action go:
    active = !active
  view:
    column:
      text (active ? "Changed" : word) id="a"
      button "Change" press=go testId="change""#,
        ),
        &[("target", "Outside")],
        "change",
        &[("target", "Changed")],
        Labels(&[], &["a"]),
    );
    check(
        &form(
            r#"for word in ["East", "West"] key=word:
        row:
          text word id="title"
          input aria-labelledby="title" testId=word"#,
        ),
        &[("East", "East"), ("West", "West")],
        "",
        &[],
        Labels(&[], &["title@3", "title@6"]),
    );
    check(
        r#"component App:
  view:
    column:
      text "Outer" id="title"
      for word in ["East", "West"] key=word:
        row:
          text word id="title"
          input aria-labelledby="title" testId=word
      input aria-labelledby="missing" aria-label="Fallback" testId="missing"
      input aria-labelledby="title title" testId="once"
      input aria-labelledby="  " aria-label="Plain" testId="blank"
      input aria-labelledby="title" testId="parent"
"#,
        &[
            ("East", "East"),
            ("West", "West"),
            ("missing", "Fallback"),
            ("once", "Outer Outer"),
            ("blank", "Plain"),
            ("parent", "Outer"),
        ],
        "",
        &[],
        Refused("missing"),
    );
}

#[test]
fn conditional_controls_follow_enclosing_titles() {
    check(
        r#"component App:
  state enabled = true
  state locked = false
  state daily = false
  action rename:
    daily = !daily
  view:
    column:
      text (daily ? "Daily notifications" : "Notifications") id="caption"
      if enabled:
        input type="checkbox" switch checked=enabled aria-labelledby="caption" testId="alerts"
        if locked:
          text "Locked"
        else:
          button "Caption" aria-labelledby="action caption" testId="target"
      text "Edit" id="action"
      button "Rename" press=rename testId="rename""#,
        &[
            ("alerts", "Notifications"),
            ("target", "Edit Notifications"),
        ],
        "rename",
        &[
            ("alerts", "Daily notifications"),
            ("target", "Edit Daily notifications"),
        ],
        Labels(&[], &["caption", "action caption"]),
    );
}

#[test]
fn a_conditional_button_cannot_use_a_duplicate_id_to_name_itself() {
    check(
        &form(
            r#"text "Outer" id="remove"
      text "Draft" id="title"
      if !on:
        button "Remove" id="remove" aria-labelledby="remove title" testId="target""#,
        ),
        &[("target", "Remove")],
        "",
        &[],
        Refused("declared more than once"),
    );
}

#[test]
fn names_outside_the_current_scope_keep_the_caption() {
    let caption = &[("target", "Caption")];
    check(
        &form(
            r#"text "Outside" id="a"
      for part in ["x", "y"] key=part:
        button "Caption" aria-labelledby="a" testId=part"#,
        ),
        &[("x", "Caption"), ("y", "Caption")],
        "",
        &[],
        Labels(&[], &["a", "a"]),
    );
    check(
        &form(
            r#"text id="a":
        text "First "
        strong "Last"
      button "Caption" aria-labelledby="a" testId="target""#,
        ),
        caption,
        "",
        &[],
        Labels(&[], &["a"]),
    );
    let conditional = form(
        r#"if on:
        text "Here" id="a"
      button "Caption" aria-labelledby="a" testId="target"
      button "Toggle" press=flip testId="flip""#,
    );
    check(
        &conditional,
        caption,
        "flip",
        caption,
        Refused("conditional"),
    );
    check(&conditional, caption, "flip", caption, Mounted("a"));
    check(
        &form(
            r#"if on:
        text "Yes" id="a"
      text "Root" id="r"
      button "Caption" aria-labelledby="r a" testId="target"
      button "Toggle" press=flip testId="flip""#,
        ),
        caption,
        "flip",
        caption,
        Refused("conditional"),
    );
    for (body, ids) in [
        (
            r#"button "Caption" aria-labelledby="missing" testId="target""#,
            "missing",
        ),
        (
            r#"text "Alpha" id="a"
      button "Caption" aria-labelledby="a missing" testId="target""#,
            "a missing",
        ),
    ] {
        check(&form(body), caption, "", &[], Refused("missing"));
        check(&form(body), caption, "", &[], Mounted(ids));
    }
    check(
        &form(
            r#"text (on ? "Now" : "Before") id="a"
      button "Caption" aria-labelledby="a missing" testId="target"
      button "Toggle" press=flip testId="flip""#,
        ),
        caption,
        "flip",
        caption,
        Refused("missing"),
    );
}

#[test]
fn computed_ids_keep_the_caption() {
    let caption = &[("target", "Caption")];
    let ids = form(
        r#"text "Alpha" id="a"
      text "Beta" id="b"
      button "Caption" aria-labelledby=(on ? "b a" : "a") testId="target"
      button "Toggle" press=flip testId="flip""#,
    );
    check(&ids, caption, "flip", caption, Labels(&[], &["a"]));
    check(&ids, caption, "flip", caption, Mounted("a"));
    let visible = ids.replace(
        "      button \"Toggle\"",
        "      if on:\n        text \"Switched\"\n      button \"Toggle\"",
    );
    check(&visible, caption, "flip", caption, Labels(&[], &["a"]));
    let fixed = r#"component App:
  state on = false
  state ids = "b a"
  action flip:
    on = !on
  view:
    column:
      text "Alpha" id="a"
      text "Beta" id="b"
      button "Caption" aria-labelledby=ids testId="target"
"#;
    let (_temp, mut request) = fixture(fixed);
    apple(&request.app.join("app.contract"), caption, "", &[]);
    crate::regressions_tests::refused(&request, "id reference is not constant");
    request.development = false;
    let site = prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    assert!(html.contains(r#" aria-labelledby="b a""#), "{html}");
    assert!(!html.contains(" aria-label="));

    let (_temp, mut request) = fixture(&fixed.replace("b a", "missing a"));
    request.development = false;
    crate::regressions_tests::refused(&request, "missing");
}

#[test]
fn implicit_titles_follow_changes_and_yield_to_explicit_names() {
    check(
        r#"component App:
  state on = false
  action rename:
    on = !on
  view:
    column:
      text "External" id="title"
      label:
        text (on ? "Later" : "Reminders")
        input type="checkbox" switch bind=on testId="auto"
      label:
        text "Title"
        input aria-label="Direct" testId="direct"
      label:
        text "Frequency"
        select aria-labelledby="title" aria-label="Other" testId="choice":
          option "Daily"
      button "Rename" press=rename testId="rename"
"#,
        &[
            ("auto", "Reminders"),
            ("direct", "Direct"),
            ("choice", "External"),
        ],
        "rename",
        &[("auto", "Later")],
        Labels(&["Direct", "Other"], &["title"]),
    );
}

#[test]
fn ordinary_settings_keep_direct_and_indirect_names() {
    check(
        r#"component App:
  state reminders = true
  state units = "metric"
  state profile = ""
  state volume = 5
  action rename:
    reminders = !reminders
  view:
    list listStyle="inset-grouped" width="100%" height="100%":
      section:
        header:
          text "Settings"
        row:
          text "Reminders" id="reminder-label"
          input type="checkbox" switch bind=reminders aria-labelledby="reminder-label" testId="reminders"
        row:
          text "Units" id="units-label"
          select bind=units aria-labelledby="units-label" testId="units":
            option "Metric" value="metric"
            option "Imperial" value="imperial"
        row:
          text "Notifications" id="button-label"
          button press=rename aria-labelledby="button-label" testId="edit":
            text "Edit"
        row:
          text "Profile name" id="name-label"
          input bind=profile aria-labelledby="name-label" testId="profile" width=160
        row:
          text "Volume" id="slider-label"
          input type="range" min=0 max=10 bind=volume aria-labelledby="slider-label" testId="volume" width=150
      section:
        header:
          text "Direct labels"
        row:
          text "Reminders"
          input type="checkbox" switch bind=reminders aria-label="Reminders" testId="direct-switch"
        row:
          text "Units"
          select bind=units aria-label="Units" testId="direct-menu":
            option "Metric" value="metric"
            option "Imperial" value="imperial"
"#,
        &[
            ("reminders", "Reminders"),
            ("units", "Units"),
            ("edit", "Notifications"),
            ("profile", "Profile name"),
            ("volume", "Volume"),
            ("direct-switch", "Reminders"),
            ("direct-menu", "Units"),
        ],
        "",
        &[],
        Labels(
            &["Reminders", "Units"],
            &[
                "_exact_group_2",
                "reminder-label",
                "units-label",
                "button-label",
                "name-label",
                "slider-label",
                "_exact_group_25",
            ],
        ),
    );
}

const ALERTS: &str = r#"      for n in [1, 2] key=n:
        dialog role="alertdialog":
          text "Delete note?"
          text "This cannot be undone."
          button "Cancel"
"#;

const ENTRIES: &str = r#"      Entry(title="Front", labelID="a-label")
      Entry(title="Back", labelID="b-label")
"#;

fn entries(before: &str, body: &str) -> String {
    format!(
        r#"component App:
  view:
    column:
{before}{ENTRIES}{ALERTS}
component Entry(title: string, labelID: string):
  view:
    column:
      {body}
"#
    )
}

fn alert_targets(html: &str) -> std::collections::BTreeSet<&str> {
    let mut ids = std::collections::BTreeSet::new();
    for dialog in html.split("<dialog ").skip(1) {
        let (attrs, body) = dialog.split_once('>').unwrap();
        let mut parts = body.split(" id=\"").skip(1);
        for attr in ["aria-labelledby", "aria-describedby"] {
            let id = parts.next().unwrap().split_once('"').unwrap().0;
            assert!(ids.insert(id), "duplicate alert id {id}");
            assert_eq!(html.matches(&format!(r#" id="{id}""#)).count(), 1);
            assert!(attrs.contains(&format!(r#"{attr}="{id}""#)), "{attrs}");
        }
    }
    assert_eq!(ids.len(), 4);
    ids
}

fn refused(source: &str, reason: &str) {
    let (_temp, mut request) = fixture(source);
    for development in [false, true] {
        request.development = development;
        let result = crate::build_unmeasured(&request);
        assert_eq!(result.exit_code, 1, "{source}");
        assert!(
            result
                .findings
                .iter()
                .any(|d| d.id == "web.static-required" && d.message.contains(reason)),
            "{source}\n{:?}",
            result.findings
        );
        assert!(!request.out.exists());
    }
}

#[test]
fn alert_ids_are_reserved_before_a_branch_or_row_mounts() {
    for view in [
        "if shown:\n        text \"Other\" id=\"_exact_alert_2\"",
        r#"text "Other" id=(shown ? "_exact_alert_2" : "normal")"#,
        r#"text "Other" id=`_exact_${shown ? "alert_2" : "normal"}`"#,
        "for key in rows key=key:\n        text key id=`_exact_alert_${key}`",
    ] {
        let source = format!(
            r#"component App:
  state shown = false
  state rows: string[1] = []
  action show:
    shown = true
    rows = ["2"]
  view:
    column:
      button "Show" press=show
      {view}
"#
        );
        let (_temp, request) = fixture(&source);
        let entry = request.app.join("app.contract");
        let findings = crate::check_source(&entry, &source);
        assert!(
            findings.iter().any(|d| d.message.contains("_exact_alert_")),
            "{findings:?}"
        );
        assert!(crate::check_source(&entry, &source.replace("_exact_", "notice-")).is_empty());
    }
}

#[test]
fn repeated_alerts_reference_their_own_title_and_message() {
    let duplicate = r#"component App:
  view:
    column:
      text "One" id="_exact_alert_x"
      text "Two" id="_exact_alert_x"
"#;
    refused(duplicate, "reserved for alert");
    let source = format!("component App:\n  view:\n    column:\n{ALERTS}");
    let (_temp, mut build) = fixture(&source);
    for development in [false, true] {
        build.development = development;
        let site = prepare(&build).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        let ids = alert_targets(html);
        assert!(ids.contains("_exact_alert_2") && ids.contains("_exact_alert_3"));
        for id in ids {
            let collision = format!("{source}      text \"Other\" id=\"{id}\"\n");
            let (_temp, mut request) = fixture(&collision);
            request.development = development;
            crate::regressions_tests::refused(&request, "reserved for alert");
        }
    }
}

#[test]
fn shared_calls_and_alerts_use_one_document_id_space() {
    let labels = "      text \"Front\" id=\"a-label\"\n      text \"Back\" id=\"b-label\"\n";
    let external = entries(labels, "input aria-labelledby=labelID");
    let (_temp, mut request) = fixture(&external);
    request.development = false;
    let site = prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    assert!(!html.contains("<script"));
    for id in ["a-label", "b-label"] {
        for attr in ["id", "aria-labelledby"] {
            assert_eq!(html.matches(&format!(r#" {attr}="{id}""#)).count(), 1);
        }
    }
    alert_targets(html);
    request.development = true;
    crate::regressions_tests::refused(&request, "id reference is not constant");

    let labels = entries("", "text title id=labelID");
    refused(&labels.replace("b-label", "a-label"), "matches 2 elements");
}

const FIELD: &str = "text title id=labelID\n      input aria-labelledby=labelID";

#[test]
fn shared_labels_resolve_each_call_and_keep_the_alert_targets() {
    let combined = entries("", FIELD);
    let source = combined.replace(ALERTS, "");
    let heading = source.replace(
        "text title id=labelID",
        "Label(title=title, target=labelID)",
    )
        + "\ncomponent Label(title: string, target: string):\n  view:\n    h2 title id=target\n";
    let forwarded = form(
        r#"button "Flip" press=flip
      Entry(title=(on ? "Updated" : "Front"), prefix="a")
      Entry(title="Back", prefix="b")

component Entry(title: string, prefix: string):
  view:
    column:
      Field(title=title, prefix=prefix)

component Field(title: string, prefix: string):
  view:
    column:
      text title id=`${prefix}-label`
      input aria-labelledby=`${prefix}-label`"#,
    );
    for valid in [&combined, &source, &heading, &forwarded] {
        let (_temp, mut request) = fixture(valid);
        for development in [false, true] {
            request.development = development;
            let site = prepare(&request).unwrap_or_else(|err| panic!("{valid}\n{err:?}"));
            let body = std::str::from_utf8(&site.files["index.html"]).unwrap();
            if !development && valid != &forwarded {
                assert!(!body.contains("<script"));
            }
            if valid == &combined {
                alert_targets(body);
            }
            let mut fields = body.split("<input ").skip(1);
            for (id, name) in [("a-label", "Front"), ("b-label", "Back")] {
                let target = format!(r#" id="{id}""#);
                assert_eq!(body.matches(&target).count(), 1);
                let (_, tag) = body.split_once(&target).unwrap();
                let (_, label) = tag.split_once('>').unwrap();
                assert!(label.starts_with(&format!("{name}</")), "{label}");
                let input = fields.next().unwrap().split_once('>').unwrap().0;
                assert!(
                    input.contains(&format!(r#"aria-labelledby="{id}""#)),
                    "{input}"
                );
            }
            assert!(fields.next().is_none());
        }
    }
}

#[test]
fn shared_labels_cannot_overlap_a_light_dom_mount_prefix() {
    let row = |keys: &str, id: &str| {
        let other = format!("      for k in {keys} key=k:\n        text \"Other\" id={id}\n");
        entries(&other, FIELD)
    };
    for (keys, id) in [
        (r#"["ex1"]"#, "`${k}-a-label`"),
        (r#"["x1-a-"]"#, "`e${k}label`"),
        (r#"["ex"]"#, "`${k}12-a-label`"),
        (r#"["ex1-"]"#, "`${k}a-label`"),
        (r#"["ex1-a-label"]"#, "k"),
        (r#"["other", "ex1-a-label"]"#, "k"),
        ("[1]", "`ex${k}-a-label`"),
    ] {
        refused(&row(keys, id), "non-constant id could take the same value");
    }
    for valid in [
        row(r#"["ex1"]"#, "`${k}-other-a-label`"),
        row(r#"["x", "y"]"#, "`${k}-label`"),
        row("[1, 2]", "`${k}-label`"),
    ] {
        let (_temp, mut request) = fixture(&valid);
        for development in [false, true] {
            request.development = development;
            let site = prepare(&request).unwrap();
            if !development {
                assert!(!std::str::from_utf8(&site.files["index.html"])
                    .unwrap()
                    .contains("<script"));
            }
        }
    }
}

/// The document prints the first rows of a virtual list. The rest take their ids when they mount.
#[test]
fn a_row_of_a_virtual_list_cannot_take_a_component_label() {
    let rows = |last: &str| {
        let keys: String = (0..60).map(|i| format!("\"{i}\", ")).collect();
        let list = format!("      list virtualized=true height=200 estimated-item-height=20:\n        for k in [{keys}\"{last}\"] key=k:\n          text \"Row\" height=20 id=`${{k}}-label`\n");
        entries(&list, FIELD)
    };
    refused(&rows("a"), "declared more than once");
    let (_temp, request) = fixture(&rows("z"));
    prepare(&request).unwrap();
}

#[test]
fn a_changing_key_cannot_take_a_component_label() {
    let source = form(
        r#"for k in ["other"] key=(on ? "a-label" : k):
        text "Other" id=(on ? "a-label" : k)
      button "Flip" press=flip
      Entry(labelID="a-label")
      Entry(labelID="b-label")

component Entry(labelID: string):
  view:
    column:
      text "Name" id=labelID
      input aria-labelledby=labelID"#,
    );
    refused(&source, "non-constant id could take the same value");
}

#[test]
fn shared_labels_require_unconditional_calls_and_distinct_targets() {
    let source = entries("", FIELD);
    refused(&source.replace("b-label", "a-label"), "target repeats");
    let other = entries("      text \"Other\" id=\"a-label\"\n", FIELD);
    refused(&other, "declared more than once");
    let open = entries("      text \"Other\" id=name\n", FIELD).replacen(
        "  view:",
        "  state name = \"other\"\n  view:",
        1,
    );
    refused(&open, "non-constant id could take the same value");
    refused(
        &open.replace("id=name", "id=`ex1-${name}`"),
        "matches target sites []",
    );

    let competing = entries(
        "      Extra(target=\"a-label\")\n      Extra(target=\"other\")\n",
        FIELD,
    )
        + "\ncomponent Extra(target: string):\n  view:\n    text \"Other\" id=target\n";
    refused(&competing, "declared more than once");
    for id in ["_exact_alert_2", "exact-root", "row@2", "ex1-b-label"] {
        refused(
            &source.replacen("a-label", id, 1),
            "matches target sites []",
        );
    }
    for invalid in [
        entries("      text \"Other\" id=\"ex1-a-label\"\n", FIELD),
        source.replace("id=labelID", "id=title"),
        source.replacen(
            "      Entry",
            "      for n in [1, 2] key=n:\n        Entry",
            1,
        ),
        source.replacen("      Entry", "      if true:\n        Entry", 1),
        source.replace("text title", "if true:\n        text title"),
        source.replace("\"a-label\"", "name").replacen(
            "  view:",
            "  state name = \"a-label\"\n  view:",
            1,
        ),
    ] {
        refused(&invalid, "matches target sites []");
    }
}

#[test]
fn site_and_viewport_references() {
    check(
        include_str!("../../contract/reference/docs/patterns/site/app.contract"),
        &[("kind", "Kind")],
        "",
        &[],
        Refused("loadDetails"),
    );
    let (_temp, mut build) = fixture(include_str!(
        "../tests/fixtures/viewport/references.contract"
    ));
    // The static SVG in this fixture is outside the scene reader's subset.
    // Check the plan for the field and alert labels alone.
    for host in ["ios", "macos"] {
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&build.app.join("app.contract"), host)
                .unwrap()
        else {
            unreachable!()
        };
        let labels = crate::plan::Plan::new(&plan)
            .view_bindings()
            .filter(|b| {
                b.kind == exact_plan::BindingKind::Prop
                    && b.id == exact_kernel_style::PropId::AccessibilityLabel as u16
            })
            .map(|b| crate::plan::literal_string(&plan, b.expr))
            .collect::<Vec<_>>();
        assert_eq!(labels, [Some("Field"), Some("Alert title")], "{host}");
    }
    for development in [false, true] {
        build.development = development;
        let site = prepare(&build).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(html.contains(r#"'aria-labelledby':"title""#));
        assert!(!html.contains(r#"'aria-label':"Title""#));
    }
}

#[test]
fn edits_collapse_words_and_restore_the_control_label() {
    check(
        r#"component App:
  state title = "  Street   address "
  action clear:
    title = "   "
  view:
    column:
      text title id="label"
      button "Save" aria-labelledby="label" press=clear testId="target"
"#,
        &[("target", "Street address")],
        "target",
        &[("target", "Save")],
        Labels(&[], &["label"]),
    );
}

#[test]
fn empty_explicit_names_restore_the_implicit_title() {
    let source = form(
        r#"text (on ? "" : "External") id="title"
      label:
        text "Frequency"
        input aria-labelledby="title" testId="reference"
      label:
        text "Direct"
        input aria-labelledby="title" aria-label="  Fallback  " testId="both"
      label:
        text "Reminders"
        input aria-label=(on ? "  " : "Daily") testId="blank"
      button "Clear" press=flip testId="clear""#,
    );
    let (_temp, build) = fixture(&source);
    apple(
        &build.app.join("app.contract"),
        &[
            ("reference", "External"),
            ("both", "External"),
            ("blank", "Daily"),
        ],
        "clear",
        &[
            ("reference", "Frequency"),
            ("both", "Fallback"),
            ("blank", "Reminders"),
        ],
    );
}

#[test]
fn label_runs_name_the_enclosed_field() {
    for (title, sibling) in [
        ("text:\n          text \"Reminders\"", ""),
        ("Title()", ""),
        ("row:\n          Title()", "\n      Title()"),
    ] {
        let source = form(&format!(
            r#"label:
        {title}
        input testId="field"{sibling}

component Title:
  view:
    text "Reminders""#
        ));
        check(
            &source,
            &[("field", "Reminders")],
            "",
            &[],
            Labels(&[], &[]),
        );
    }
}

#[test]
fn an_id_with_a_space_is_refused_in_every_form_of_a_row() {
    let field = "component Field(id: string, label: string):\n  view:\n    column:\n      text label id=id\n      input aria-labelledby=id\n";
    let inline = "column:\n          text name id=name\n          input aria-labelledby=name";
    let shared = "Field(id=name, label=name)";
    let rows = |row: &str| {
        format!(
            "component App:\n  state names = [\"FIRST\", \"other\"]\n  action go:\n    names = [\"other\"]\n  view:\n    column:\n      button \"Go\" press=go\n      for name in names key=name:\n        {row}\n{field}"
        )
    };
    let forms = [
        rows(inline),
        rows(shared),
        format!("component App:\n  view:\n    column:\n      Field(id=\"FIRST\", label=\"One\")\n      Field(id=\"other\", label=\"Two\")\n{field}"),
        "component App:\n  view:\n    column:\n      text \"One\" id=\"FIRST\"\n      input aria-labelledby=\"FIRST\"\n      text \"Two\" id=\"other\"\n      input aria-labelledby=\"other\"\n".into(),
    ];
    for source in &forms {
        let (_temp, mut build) = fixture(&source.replace("FIRST", "first"));
        for development in [false, true] {
            build.development = development;
            let site = prepare(&build).unwrap();
            let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
            for id in ["first", "other"] {
                assert!(html.contains(&format!(" id=\"{id}\"")), "{html}");
                assert!(
                    html.contains(&format!(" aria-labelledby=\"{id}\"")),
                    "{html}"
                );
            }
        }
        let (_temp, mut build) = fixture(&source.replace("FIRST", "two words"));
        for development in [false, true] {
            build.development = development;
            crate::regressions_tests::refused(&build, "such as \"two-words\"");
        }
    }
    // The words of a list that is nobody's id still name one element each.
    let both = "component App:\n  view:\n    column:\n      text \"One\" id=\"two\"\n      text \"Two\" id=\"words\"\n      input aria-labelledby=\"two words\"\n";
    let (_temp, build) = fixture(both);
    prepare(&build).unwrap();
}

#[test]
fn repeated_alert_actions_do_not_need_scoped_ids() {
    let source = r#"component App:
  state name = ""
  view:
    column:
      for x in ["a", "b"] key=x:
        dialog role="alertdialog" aria-label="Rename":
          input bind=name aria-label="Name"
          button "Cancel"
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    assert!(!crate::projection::nodes::scoped_ids(&plan));
}

#[test]
fn duplicate_ids_name_the_mounted_calls_or_rows() {
    let component = r#"component Item(value: string):
  view:
    text value id=`menu-${value}`
component Box(names: string[]):
  slot
  view:
    column:
      for name in names key=name:
        children
"#;
    for (body, lines) in [
        ("Item(value=\"one\")\n      Item(value=\"one\")", [4, 5]),
        (
            r#"Box(names=["a"]):
        Item(value="one")
      Box(names=["b"]):
        Item(value="one")"#,
            [4, 6],
        ),
        (
            r#"Box(names=["a"]):
        Item(value="one")
        Item(value="one")
      Box(names=["b"]):
        Item(value="two")"#,
            [5, 6],
        ),
        (
            r#"Box(names=["a", "b"]):
        Item(value="one")
      Box(names=["c"]):
        Item(value="two")"#,
            [10, 10],
        ),
    ] {
        let source = format!("component App:\n  view:\n    column:\n      {body}\n{component}");
        let (_temp, request) = fixture(&source);
        let result = crate::build_unmeasured(&request);
        let finding = result
            .findings
            .iter()
            .find(|d| d.message.contains("id \"menu-one\" matches 2 elements"))
            .unwrap_or_else(|| panic!("{source}: {:?}", result.findings));
        assert_eq!(
            [
                finding.range.as_ref().unwrap().line,
                finding.related[0].range.line
            ],
            lines,
            "{source}"
        );
        if lines[0] == lines[1] {
            assert!(finding.related[0].note.contains(r#"Rows "a" and "b""#));
        }
        assert!(!request.out.exists());
    }
}

#[test]
fn an_id_that_nothing_refers_to_can_stand_on_several_elements() {
    for body in [
        "if on:\n        text \"One\" id=\"menu\"\n      else:\n        text \"Two\" id=\"menu\"",
        "for item in [\"a\", \"b\"] key=item:\n        text item id=\"menu\"",
        "text \"One\" id=\"menu\"\n      text \"Two\" id=\"menu\"",
    ] {
        let app = |user: &str| {
            let source = format!("component App:\n  state on = true\n  view:\n    column:\n      button \"Go\"{user}\n      {body}\n");
            let (_temp, request) = fixture(&source);
            crate::build_unmeasured(&request).findings
        };
        assert_eq!(app(""), [], "{body}");
        let refused = app(" aria-controls=\"menu\"");
        assert!(!refused.is_empty(), "{body}");
    }
}

#[test]
fn local_commands_keep_their_row_targets_and_sources_distinct() {
    let source = r#"component App:
  action edit:
    showPopover("tip", source="anchor")
    setRangeText("entry", "x")
    setSelectionRange("entry", 0, 1)
    scrollBy("box", 0, 20)
  view:
    column:
      for item in ["first", "second"] key=item:
        button item id="anchor" press=edit
        input id="entry" aria-label="Entry"
        scroll id="box" height=60:
          text item
        column id="tip" popover="manual":
          text item
"#;
    let (_dir, request) = fixture(source);
    let site = prepare(&request).unwrap();
    let page = String::from_utf8_lossy(&site.files["index.html"]);
    for name in ["tip", "anchor", "entry", "box"] {
        assert_eq!(
            page.matches(&format!(r#"id="{name}@"#)).count(),
            2,
            "{name}"
        );
    }
}

#[test]
fn context_popovers_and_computed_commands_use_the_invoking_row() {
    let source = r#"component App:
  state target = "entry"
  state panel = "tip"
  action edit:
    focus(target)
    showPopover(panel, source=target)
  view:
    column:
      for item in ["first", "second"] key=item:
        button item contextPopover="menu"
        column id="menu" popover="manual":
          text item
      for item in ["first", "second"] key=item:
        button item press=edit
        input id="entry" aria-label="Entry"
        column id="tip" popover="manual":
          text item
"#;
    let (_dir, request) = fixture(source);
    let site = prepare(&request).unwrap();
    let page = String::from_utf8_lossy(&site.files["index.html"]);
    for name in ["menu", "entry", "tip"] {
        assert_eq!(page.matches(&format!(r#"id="{name}@"#)).count(), 2);
    }
}
