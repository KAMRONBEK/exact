use super::{build, bytes, engine, pages, row_fixture, rows, unused};

const _: &str = include_str!("../ratchets/expr_days.toml");

pub(crate) const BUILD_ROUTE: &str = "routes nav:\n  home \"/\" render=build\n";
// At epoch zero this offset puts the clock just short of 1 AM.
pub(crate) const TIMESTAMP_BUTTON: &str = r#"component App:
  state stamp = 84600000
  action reset:
    stamp = 0
  view:
    column:
      text formatTime(stamp, 59.99999999999999, "short") testId="time"
      text formatDate(stamp, 59.99999999999999, "iso") testId="date"
      text formatDate(stamp, 60, "weekday") testId="weekday"
      text formatDate(stamp, 60, "weekday-short") testId="short"
      text formatDate(stamp, -60, "month") testId="month"
      text formatDate(stamp, -60, "month-short") testId="brief"
      text formatDateRange(formatDate(stamp, 60, "iso"), "1970-01-09", "medium") testId="range"
      text formatDate(formatDate(stamp, 60, "iso"), -720, "weekday-narrow") testId="narrow"
      button "Reset" press=reset testId="run"
"#;

#[test]
fn timestamp_bindings_match_the_runner_with_and_without_a_route() {
    use crate::expr::Helper;
    for route in ["", BUILD_ROUTE] {
        for (call, expected) in [
            (r#"formatTime(stamp, 60, "short")"#, [1, 0, 0]),
            (r#"formatDate(stamp, 60, "iso")"#, [0, 1, 0]),
        ] {
            let source = format!(
                r#"{route}component App:
  state stamp = 84600000
  action reset:
    stamp = 0
  view:
    button press=reset:
      text {call} testId="label"
"#
            );
            let html = build(&source).unwrap();
            let text = &engine(&source, &["label".into()])["label"];
            assert!(html.contains(&format!(">{text}<")), "{source}");
            assert!(!html.contains(Helper::Weekday.source()));
            let counts = [Helper::Time, Helper::Date, Helper::Day]
                .map(|helper| html.matches(helper.source()).count());
            assert_eq!(counts, expected, "{source}");
            assert!(!html.contains(Helper::UtcOffsetAt.source()));
            let dead = unused(&html);
            assert!(dead.is_empty(), "unused helpers {dead:?} in {source}");
        }
    }
}

#[test]
fn english_months_share_the_utc_date_table() {
    let html = build(TIMESTAMP_BUTTON).unwrap();
    assert_eq!(html.matches("'January'").count(), 1);
    assert!(!html.contains("Intl.DateTimeFormat"));
}

#[test]
fn a_range_ships_its_helper_only_in_a_page_that_changes_it() {
    use crate::expr::Helper;
    for route in ["", BUILD_ROUTE] {
        let source = format!(
            r#"{route}component App:
  state last = "2026-09-03"
  action next:
    last = "2026-09-09"
  view:
    button press=next:
      text formatDateRange("2026-09-03", last, "medium") testId="label"
"#
        );
        let html = build(&source).unwrap();
        assert_eq!(engine(&source, &["label".into()])["label"], "Sep 3, 2026");
        assert!(html.contains(">Sep 3, 2026<"));
        let counts = [Helper::Date, Helper::DateRange, Helper::Weekday]
            .map(|helper| html.matches(helper.source()).count());
        assert_eq!(counts, [1, 1, 0]);
        let dead = unused(&html);
        assert!(dead.is_empty(), "unused helpers {dead:?} in {source}");
        let fixed = source
            .replace("last = \"2026-09-03\"", "last = \"2026-09-09\"")
            .replace("  action next:\n    last = \"2026-09-09\"\n", "")
            .replace("button press=next", "column");
        let html = build(&fixed).unwrap();
        assert!(html.contains(">Sep 3 – 9, 2026<") && !html.contains("<script"));
    }
}

#[test]
fn a_live_range_reads_as_the_runner_prints_it() {
    let days = [
        "2026-09-03",
        "2026-09-09",
        "2026-12-29",
        "2027-09-03",
        "0000-01-01",
        "2026-02-30",
    ];
    let mut source = row_fixture();
    let mut ids = Vec::new();
    for style in ["medium", "month-year", "month-day"] {
        for from in days {
            for to in days {
                // A part of the row keeps the publisher from computing the text.
                let case = format!("{style}-{from}-{to}");
                source.push_str(&format!(
                    "        text formatDateRange(`${{r.id.slice(0, 0)}}{from}`, \"{to}\", \"{style}\") testId=`{case}-${{r.id}}`\n"
                ));
                for row in rows().as_array().unwrap() {
                    ids.push(format!("{case}-{}", row["id"].as_str().unwrap()));
                }
            }
        }
    }
    let expected = engine(&source, &ids);
    let label = &expected["medium-2026-09-09-2026-09-03-a"];
    assert_eq!(label, "Sep 9 – 3, 2026");
    assert_eq!(pages(&[build(&source).unwrap()], &ids)[0], expected);
}

#[test]
fn read_only_timestamp_bindings_ship_no_script() {
    for route in ["", BUILD_ROUTE] {
        let source = format!(
            r#"{route}component App:
  state stamp = 84600000
  view:
    column:
      text formatTime(stamp, 60, "short")
      text formatDate(stamp, 60, "iso")
      text formatDate(stamp, 60, "month")
      text formatDate(stamp, 60, "month-short")
      text formatDate(stamp, 60, "weekday-short")
"#
        );
        let html = build(&source).unwrap();
        assert!(html.contains(">12:30 AM<") && html.contains(">1970-01-02<"));
        for label in ["January", "Jan", "Fri"] {
            assert!(html.contains(&format!(">{label}<")));
        }
        assert!(!html.contains("<script"));
    }
}

const CASES: [(&str, &str); 4] = [
    ("section", "r.n * 86400000, 0, 0"),
    // With r.m = 0 the wall time is just short of the first minute.
    ("list", "-r.m * 86400000, 0, 0.9999999999999999"),
    ("day", "r.m * 86400000, 0, -60"),
    ("day-time", "r.n, 0, 330"),
];

pub(super) fn source() -> String {
    let mut source = row_fixture();
    for (style, args) in CASES {
        source.push_str(&format!(
            "        text formatDay({args}, \"{style}\") testId=`{style}-${{r.id}}`\n"
        ));
    }
    source
}

pub(super) fn ids() -> Vec<String> {
    let mut ids = vec![];
    let rows = rows();
    for (style, _) in CASES {
        for row in rows.as_array().unwrap() {
            ids.push(format!("{style}-{}", row["id"].as_str().unwrap()));
        }
    }
    ids
}

#[test]
fn day_labels_match_the_runner() {
    let source = source();
    let ids = ids();
    let html = build(&source).unwrap();
    assert!(unused(&html).is_empty());
    let shown = pages(std::slice::from_ref(&html), &ids).remove(0);
    assert_eq!(shown, engine(&source, &ids));
    let failures = bytes("expr_days", &html);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

pub(crate) const CALENDAR_ADD: &str =
    include_str!("../../semantics/corpus/text/calendar-add.contract");

#[test]
fn calendar_add_ships_only_for_live_additions() {
    let fixed = build(
        r#"component App:
  view:
    text (calendarAdd("2028-02-28", 1, "days") ?? "")
"#,
    )
    .unwrap();
    assert!(fixed.contains(">2028-02-29<") && !fixed.contains("<script"));
    let helper = crate::expr::Helper::CalendarAdd.source();
    assert!(!build(&calendar().0).unwrap().contains(helper));
    assert_eq!(build(CALENDAR_ADD).unwrap().matches(helper).count(), 1);
}

pub(super) fn offsets() -> String {
    row_fixture()
        + r#"        text `${utcOffsetAt(1772953200000 + r.n, "America/New_York") ?? 1} ${utcOffsetAt(r.n, "UTC") ?? 2} ${utcOffsetAt(r.n, "Mars/Olympus") ?? 3}` testId=r.id
"#
}

#[test]
fn named_offsets_match_at_the_transition_and_refuse_invalid_inputs() {
    let source = offsets();
    let ids = rows()
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    let expected = engine(&source, &ids);
    assert_eq!(expected["c"], "-300 0 3");
    assert_eq!(expected["a"], "-240 0 3");
    assert_eq!(expected["d"], "1 2 3");
    let html = build(&source).unwrap();
    assert_eq!(pages(&[html], &ids)[0], expected);
}

#[test]
fn only_changing_offsets_need_a_script() {
    use crate::expr::Helper;
    for route in ["", BUILD_ROUTE] {
        let source = format!(
            r#"{route}component App:
  state at = 7273756800000
  action reset:
    at = 0
  view:
    column:
      text `${{utcOffsetAt(at, "America/New_York") ?? 0}} ${{utcOffsetAt(at, "Asia/Kathmandu") ?? 0}}` testId="summer"
"#
        );
        let html = build(&source).unwrap();
        assert!(html.contains(">-240 345<") && !html.contains("<script"));
        let live = source + "      button \"Reset\" press=reset\n";
        let html = build(&live).unwrap();
        assert_eq!(html.matches(Helper::UtcOffsetAt.source()).count(), 1);
    }
}

#[test]
fn offset_limits_apply_after_truncation_and_exclude_nonfinite_instants() {
    // Row a supplies zero at runtime. Both fractions truncate to the nearest legal endpoint.
    let cases = [
        ("-62135596800001 + r.n", 1),
        ("-62135596800000 + r.n", 0),
        ("-62135596800000.75 + r.n", 0),
        ("253402300799999 + r.n", 0),
        ("253402300799999.75 + r.n", 0),
        ("253402300800000 + r.n", 1),
        ("r.n / r.n", 1),
        ("1 / r.n", 1),
        ("-1 / r.n", 1),
    ];
    let mut source = row_fixture();
    let mut ids = Vec::new();
    for (index, (ms, _)) in cases.iter().enumerate() {
        source.push_str(&format!(
            "        text `${{utcOffsetAt({ms}, \"utc\") ?? 1}}` testId=`{index}-${{r.id}}`\n"
        ));
        for row in rows().as_array().unwrap() {
            ids.push(format!("{index}-{}", row["id"].as_str().unwrap()));
        }
    }
    let expected = engine(&source, &ids);
    for (index, (ms, value)) in cases.iter().enumerate() {
        assert_eq!(expected[&format!("{index}-a")], value.to_string(), "{ms}");
    }
    assert_eq!(pages(&[build(&source).unwrap()], &ids)[0], expected);
}

#[test]
fn fixed_and_inert_offsets_keep_the_direct_counter_script() {
    let counter = r#"component App:
  state n = 0
  state at = 1772944200000
  action inc:
    n = n + 1
  view:
    column:
      text `${n} ${OFFSET}` testId="label"
      button "Advance" press=inc
"#;
    for (lookup, value) in [
        (r#"utcOffsetAt(0, "america/new_york") ?? 0"#, "-300"),
        (r#"utcOffsetAt(at, "America/New_York") ?? 0"#, "-300"),
        (
            r#"utcOffsetAt(-2208988800000, "America/New_York") ?? 0"#,
            "-300",
        ),
        (r#"utcOffsetAt(at + 100, "America/New_York") ?? 0"#, "-300"),
        (r#"utcOffsetAt(0, "Z") ?? 22"#, "22"),
    ] {
        let html = build(&counter.replace("OFFSET", lookup)).unwrap();
        assert!(html.contains(&format!(">0 {value}<")), "{lookup}");
        assert!(!html.contains("function turn("), "{lookup}");
        assert!(!html.contains("longOffset"), "{lookup}");
    }
    let inert = counter.replace("OFFSET", "0").replace(
        "column:",
        r#"column glassGroup=(utcOffsetAt(n, "UTC") ?? 12):"#,
    );
    assert!(!build(&inert).unwrap().contains("function turn("));
}

pub(super) fn offset_pages() -> serde_json::Value {
    let branches = [
        r#"utcOffsetAt(0, "UTC") ?? (flag ? 1 : 2)"#,
        r#"flag ? (utcOffsetAt(0, "UTC") ?? 0) : 1"#,
        r#"flag ? 1 : (utcOffsetAt(0, "Mars/Olympus") ?? 0)"#,
    ]
    .map(offset_page);
    let names = [
        "Z",
        "z",
        "GMT+5",
        "UTC+05:00",
        "+05:00",
        "SystemV/EST5",
        "CST",
        "US/Pacific-New",
        "Canada/East-Saskatchewan",
        "Mars/Olympus",
        "America/New_York ",
        "america/new_york",
        "US/Eastern",
        "Etc/GMT+5",
        "utc",
    ];
    let calls = names
        .map(|name| format!(r#"utcOffsetAt(flag ? 1772955000000 : 1772944200000, "{name}") ?? 1"#));
    let changing =
        names.map(|name| format!(r#"utcOffsetAt(1772944200000, flag ? "{name}" : "UTC") ?? 1"#));
    let literal = offset_page(&calls.join("} ${"));
    assert!(!literal["html"].as_str().unwrap().contains("$zones"));
    serde_json::json!({"branches": branches, "names": [literal, offset_page(&changing.join("} ${"))]})
}

fn offset_page(expression: &str) -> serde_json::Value {
    let source = r#"component App:
  state flag = false
  action flip:
    flag = !flag
  view:
    column:
      text `${flag} ${EXPR}` testId="value"
      button "Flip" press=flip
"#
    .replace("EXPR", expression);
    let label = |s| engine(s, &["value".into()])["value"].clone();
    serde_json::json!({
        "html": build(&source).unwrap(),
        "labels": [label(&source), label(&source.replace("= false", "= true"))],
    })
}

pub(crate) fn calendar() -> (String, Vec<String>) {
    let mut source = String::from(
        r#"fn show(n: number?) -> string = match n { case some(v) => v.toString(), case none => "none" }
component App:
  state day = "2024-02-29"
  action edit(s: string):
    day = s
  view:
    main:
      input value=day input=edit aria-label="Day" testId="run"
"#,
    );
    let mut ids = Vec::new();
    for date in [
        "2024-02-29",
        "2025-02-28",
        "2025-03-01",
        "2028-02-29",
        "2024-01-31",
        "2024-03-01",
        "2024-04-30",
        "1990-06-15",
        "2026-06-14",
        "2026-06-15",
        "0000-01-01",
        "9999-12-31",
        "2025-02-29",
        "2024-13-01",
        "2024-1-01",
        "",
        "2026-03-07",
    ] {
        for unit in ["days", "months", "years"] {
            let id = format!("case{}", ids.len());
            source.push_str(&format!(
                "      text show(calendarDiff(\"{date}\", day, \"{unit}\")) testId=\"{id}\"\n"
            ));
            ids.push(id);
        }
    }
    (source, ids)
}
