//! `lower-row-inset`: a list row that native apps set in though the box inside it has its own margins.

use std::path::Path;

fn warned(row: &str, list: &str, host: Option<&str>) -> usize {
    named(&source(row, list), host)
}

fn source(row: &str, list: &str) -> String {
    format!(
        "style Padded\n  padding=12\n\nstyle Red\n  background-color=\"red\"\n\ncomponent App\n  state names = [\"a\", \"b\"]\n  view\n    list virtualized=true height=300 estimated-item-height=40{list}\n      for name in names key=name\n{row}"
    )
}

fn named(source: &str, host: Option<&str>) -> usize {
    let report = contract::CompileSession::new().check_path_source_for_target(
        Path::new("app.contract"),
        source,
        host,
    );
    assert!(report.ok, "{source}\n{:?}", report.diagnostics);
    let found = report.diagnostics.iter();
    found.filter(|d| d.error.id == "lower-row-inset").count()
}

const DOUBLED: &str = "        column\n          row padding=12\n            text name\n";

#[test]
fn a_row_whose_box_has_its_own_margins_is_named_on_native_hosts_alone() {
    for host in ["ios", "macos", "android", "linux", "windows"] {
        assert_eq!(warned(DOUBLED, "", Some(host)), 1, "{host}");
    }
    assert_eq!(warned(DOUBLED, "", Some("web")), 0);
    assert_eq!(warned(DOUBLED, "", None), 0);
    for card in [
        "        column\n          column background-color=\"red\"\n            text name\n",
        "        column\n          column class=Padded\n            text name\n",
    ] {
        assert_eq!(warned(card, "", Some("ios")), 1, "{card}");
    }
    // A list that builds every row sets them in too.
    let eager =
        source(DOUBLED, "").replace(" virtualized=true height=300 estimated-item-height=40", "");
    assert_eq!(named(&eager, Some("ios")), 1, "{eager}");
}

/// The type pass leaves a component with eight calls unexpanded.
#[test]
fn a_row_that_a_component_draws_is_read_in_its_body() {
    let rows = |calls: usize, call: &str, body: &str| {
        let source = source(&call.repeat(calls), "");
        let source = source.replace(" virtualized=true height=300 estimated-item-height=40", "");
        named(
            &format!("{source}\ncomponent Line(name: string)\n{body}"),
            Some("ios"),
        )
    };
    for calls in [1, 9] {
        let line = "        Line(name=name)\n";
        let doubled = "  view\n    column\n      row padding=12\n        text name\n";
        assert_eq!(rows(calls, line, doubled), 1, "{calls}");
        let plain = doubled.replace("    column\n", "    column padding=0\n");
        assert_eq!(rows(calls, line, &plain), 0, "{calls}");
        // What a call holds stands inside the body's box, so it is no row.
        let filled = format!(
            "{line}          column\n            row padding=12\n              text name\n"
        );
        let around = "  slot\n  view\n    column padding=0\n      text name\n      children\n";
        assert_eq!(rows(calls, &filled, around), 0, "{calls}");
    }
}

/// The engine pads each side that the outermost element leaves out.
#[test]
fn a_row_that_writes_one_side_is_read_at_the_other() {
    for (outer, inner, named) in [
        ("padding-left=0", "padding=12", 1),
        ("padding-inline-end=8", "padding=12", 1),
        ("padding-left=0", "background-color=\"red\"", 1),
        ("padding-left=0", "padding-left=12", 0),
        ("padding-right=0", "padding-left=12", 1),
        ("padding-left=0 padding-right=0", "padding=12", 0),
        (
            "padding-inline-start=0 padding-inline-end=0",
            "padding=12",
            0,
        ),
    ] {
        let row = format!("        column {outer}\n          row {inner}\n            text name\n");
        assert_eq!(warned(&row, "", Some("ios")), named, "{row}");
    }
}

#[test]
fn a_border_that_a_later_row_takes_back_is_no_card() {
    let card = |rest: &str| {
        let row =
            format!("        column\n          column class=Card {rest}\n            text name\n");
        let source = source(&row, "");
        let card = "style Card\n  border=\"1px solid red\"\n\ncomponent App";
        named(&source.replace("component App", card), Some("ios"))
    };
    assert_eq!(card(""), 1);
    assert_eq!(card("border-style=\"none\""), 0);
    assert_eq!(card("border-width=0"), 0);
    assert_eq!(card("border-width=0 border-left=\"1px solid red\""), 1);
    assert_eq!(card("border-width=0 background-color=\"red\""), 1);
}

#[test]
fn a_row_that_says_its_padding_or_wants_the_inset_is_quiet() {
    assert_eq!(warned(DOUBLED, " listStyle=\"none\"", Some("ios")), 0);
    // A strip's items are no rows, so no host sets them in.
    let strip = source(DOUBLED, " display=\"flex\"");
    let strip = strip.replace("estimated-item-height", "estimated-item-width");
    assert_eq!(named(&strip, Some("ios")), 0, "{strip}");
    for row in [
        "        column\n          row padding=0\n            text name\n",
        "        column\n          row width=320 background-color=\"red\"\n            text name\n",
        "        column\n          row padding=\"8px 0\"\n            text name\n",
        "        column\n          column class=Padded padding=0\n            text name\n",
        "        column\n          column class=Red background-color=\"transparent\"\n            text name\n",
        "        text name\n",
        "        row\n          text name\n          button \"Open\" padding=8\n",
        "        column padding=0\n          row padding=12\n            text name\n",
        "        column class=Padded\n          row padding=12\n            text name\n",
    ] {
        assert_eq!(warned(row, "", Some("ios")), 0, "{row}");
    }
}
