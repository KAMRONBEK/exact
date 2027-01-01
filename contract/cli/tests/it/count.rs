//! `Count` of `exact:content` (LLP 1084 D4): the number at the end of a link's row.

use crate::exact_runner::{DataError, DataSource, Frame, Kernel, Offer, Runner, Value};
use exact_kernel_style::{style::roles::role, Color, ColorValue, PropId, StyleId};
use std::path::Path;

struct NoData;
impl DataSource for NoData {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
}

const HOSTS: [&str; 6] = ["web", "android", "ios", "macos", "linux", "windows"];

const SWIPE: &str = r#"scroll swipeContent="r" swipeTrailing="pin" overflow-x="scroll" overflow-y="hidden" scroll-snap-type="x mandatory"
  link id="r" href="/a" testId="swiped" width="100%" flex-shrink=0
    text "Notes"
    Count(value=5)
  button "Pin" id="pin" press=flip"#;

/// The row stands in a wrapper and in one arm.
const WRAPPED_SWIPE: &str = r#"scroll swipeContent="r" swipeTrailing="pin" overflow-x="scroll" overflow-y="hidden" scroll-snap-type="x mandatory"
  row width="100%" flex-shrink=0
    if on
      link id="r" href="/a" width="100%"
        text "Notes"
        Count(value=5)
  button "Pin" id="pin" press=flip"#;

/// `rows` in a section of an inset-grouped list, and `more` after the list.
fn app(rows: &str, more: &str) -> String {
    let indent = |text: &str, by: &str| {
        let lines = text.lines().map(|line| format!("{by}{line}\n"));
        lines.collect::<String>()
    };
    format!(
        "use Badge, Count from \"exact:content\"\ncomponent App\n  state on = true\n  state waiting: option<number> = some(6)\n  action flip\n    on = !on\n  view\n    column testId=\"root\"\n      list listStyle=\"inset-grouped\" flex=1\n        section\n{}{}",
        indent(rows, "          "),
        indent(more, "      ")
    )
}

/// What `exact check` refuses on `host`, with the text at each place.
fn refused(source: &str, host: Option<&str>) -> Vec<(String, String)> {
    let report = contract::CompileSession::new().check_path_source_for_target(
        Path::new("app.contract"),
        source,
        host,
    );
    let errors = report
        .diagnostics
        .iter()
        .filter(|d| d.error.id == "lower-count");
    let found: Vec<_> = errors
        .map(|d| {
            let span = d.error.span;
            let line = source.lines().nth(span.line as usize - 1).unwrap();
            let at = &line[span.col as usize - 1..];
            (at.to_owned(), d.error.message.clone())
        })
        .collect();
    let all = &report.diagnostics;
    assert_eq!(report.ok, found.is_empty(), "{host:?}: {source}\n{all:?}");
    found
}

#[test]
fn the_title_gives_way_and_the_count_keeps_its_digits() {
    let rows = r#"link href="/long" testId="long"
  image "symbol:star" alt=""
  text "Notes about the garden"
  Count(value=128)
link href="/none" testId="none"
  text "Tasks"
  Count(value=0)
link href="/plain" testId="plain"
  text "Tasks"
link href="/lines" testId="lines"
  column flex=1 min-width=0
    text "Notes"
    text "Garden"
  Count(value=7)
  image "symbol:forward-chevron" alt=""
link href="/pair" testId="pair"
  dl
    dt
      text "Notes"
    dd
      text "Shared"
  Count(value=9)
link href="/badge" testId="badge"
  text "Drafts" flex=1 min-width=0
  Badge(label="0", tint=none)
"#;
    let source = app(&format!("{rows}{SWIPE}"), "");
    let plan = contract::compile_path_source(Path::new("app.contract"), &source).unwrap();
    let mut runner = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let mut digits = Vec::new();
    for width in [600.0, 260.0, 200.0] {
        let kernel = runner.kernel_mut();
        let root = kernel
            .node_by_key(kernel.find_by_test_id("root")[0])
            .unwrap()
            .id;
        kernel
            .compute_layout(root, Offer::definite(width, 800.0))
            .unwrap();
        let kernel = runner.kernel();
        let parts = |id: &str| {
            let row = kernel.node_by_key(kernel.find_by_test_id(id)[0]).unwrap();
            let children = row
                .children()
                .into_iter()
                .map(|id| kernel.node(id).unwrap());
            children.collect::<Vec<_>>()
        };
        let end = |frame: &Frame| frame.x + frame.width;
        let long = parts("long");
        let [_, title, count, chevron] = long.as_slice() else {
            panic!("a symbol, a title, a count and a chevron: {}", long.len())
        };
        assert_eq!(count.props.str(PropId::Text), Some("128"));
        assert_eq!(
            count.style.text_color,
            ColorValue::Role(role("-exact-secondary-label").unwrap())
        );
        assert!(end(&title.frame) <= count.frame.x, "{width}");
        assert!(end(&count.frame) <= chevron.frame.x, "{width}");
        assert!(title.style.mask.has(StyleId::TextOverflow));
        digits.push(count.frame.width);
        // One line each, so the row has the height of any other.
        let height = |id: &str| {
            let key = kernel.find_by_test_id(id)[0];
            kernel.node_by_key(key).unwrap().frame.height
        };
        assert_eq!(height("long"), height("plain"), "{width}");
        // Zero is a row without a count, not one with an empty box.
        let frames = |id| {
            parts(id)
                .iter()
                .map(|n| (n.frame.x, n.frame.width))
                .collect::<Vec<_>>()
        };
        assert_eq!(frames("none"), frames("plain"), "{width}");
        assert_eq!(parts("none").len(), 2);
        assert_eq!(parts("lines").len(), 3);
        assert_eq!(parts("lines")[1].props.str(PropId::Text), Some("7"));
        let pair = parts("pair");
        assert_eq!(
            pair.len(),
            3,
            "a title with its value, a count and a chevron"
        );
        assert_eq!(pair[1].props.str(PropId::Text), Some("9"));
        let swiped = parts("swiped");
        assert_eq!(swiped.len(), 3, "a title, a count and a chevron");
        assert_eq!(swiped[1].props.str(PropId::Text), Some("5"));
        let mut badge = parts("badge").remove(1);
        while let Some(inner) = badge.children().first() {
            badge = kernel.node(*inner).unwrap();
        }
        assert_eq!(badge.props.str(PropId::Text), Some("0"));
    }
    assert!(digits.iter().all(|width| *width == digits[0]), "{digits:?}");
}

#[test]
fn a_desktop_badge_is_drawn_in_every_arm_and_grows_with_the_root_font() {
    let rows = r#"link href="/plain" testId="plain"
  text "Notes"
  Count(value=5)
link href="/if" testId="if"
  text "Notes"
  if on
    Count(value=5)
link href="/option" testId="option"
  text "Notes"
  match waiting
    case some(n)
      Count(value=n)
    case none
      Count(value=1)
link href="/arms" testId="arms"
  text "Notes"
  match pick
    case "open"
      Count(value=5)
    case "done"
      if on
        Count(value=6)
    case "all"
      Count(value=7)"#;
    let source = app(rows, "").replace(
        "  action flip",
        "  state pick: enum<\"open\", \"done\", \"all\"> = \"done\"\n  action flip",
    );
    for (host, plan) in crate::button_role::each_target(&source) {
        if !["linux", "windows"].contains(&host) {
            continue;
        }
        let mut runner = Runner::boot(
            plan.unwrap(),
            NoData,
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        let mut sizes = Vec::new();
        for root in [16.0, 32.0] {
            runner.set_root_font_size(root).unwrap();
            let kernel = runner.kernel_mut();
            let page = kernel
                .node_by_key(kernel.find_by_test_id("root")[0])
                .unwrap()
                .id;
            kernel
                .compute_layout(page, Offer::definite(600.0, 800.0))
                .unwrap();
            let kernel = runner.kernel();
            let badges = ["plain", "if", "option", "arms"].map(|id| {
                let row = kernel.node_by_key(kernel.find_by_test_id(id)[0]).unwrap();
                let badge = kernel.node(row.children()[1]).unwrap();
                (
                    badge.style.background_color,
                    badge.style.text_color,
                    badge.style.font_size,
                    badge.frame.height,
                )
            });
            assert!(badges[0].0.is_some(), "{host}: {badges:?}");
            assert!(badges.iter().all(|b| *b == badges[0]), "{host}: {badges:?}");
            let digits = if host == "linux" { 13.33 } else { 11.0 };
            assert!((badges[0].2 as f64 * 16.0 / root - digits).abs() < 0.01);
            sizes.push(badges[0].3);
        }
        assert!(
            (sizes[1] / sizes[0] - 2.0).abs() < 0.01,
            "{host}: {sizes:?}"
        );
    }
}

#[test]
fn every_host_takes_a_count() {
    let source = app("link href=\"/a\"\n  text \"A\"\n  Count(value=3)", "");
    for host in [None].into_iter().chain(HOSTS.map(Some)) {
        assert_eq!(refused(&source, host), [], "{host:?}");
    }
}

#[test]
fn a_count_stands_after_the_title_of_a_links_row() {
    for row in [
        "link href=\"/a\"\n  text \"A\"\n  Count(value=3)",
        "link href=\"/a\"\n  text \"A\"\n  Count(value=3)\n  image \"symbol:forward-chevron\" alt=\"\"",
        "link href=\"/a\" requires=\"value-row\"\n  text \"A\"\n  text \"B\"\n  Count(value=3)",
        "for i in range(2) key=i\n  link href=\"/a\"\n    text \"A\"\n    if on\n      Count(value=i)",
        "link href=\"/a\"\n  text \"A\"\n  if on\n    Count(value=3)\n  else\n    Count(value=4)",
        "link href=\"/a\"\n  text \"A\"\n  match waiting\n    some(n)\n      Count(value=n)\n    none",
        SWIPE,
        WRAPPED_SWIPE,
    ] {
        assert_eq!(refused(&app(row, ""), None), [], "{row}");
    }
    // A swipe's class takes the link out of the row's place only with a leading padding.
    for (class, refusals) in [
        ("Clear", 0),
        ("(on ? Clear : none)", 0),
        ("Padded", 1),
        ("(on ? Clear : Padded)", 1),
    ] {
        let row = SWIPE.replacen("scroll", &format!("scroll class={class}"), 1);
        let source = app(&row, "").replacen(
            "component App",
            "style Clear\n  background-color=\"transparent\"\nstyle Padded\n  padding-left=8\ncomponent App",
            1,
        );
        assert_eq!(refused(&source, None).len(), refusals, "{class}");
    }
    for (row, more) in [
        ("row\n  text \"A\"\n  Count(value=3)", ""),
        ("button press=flip\n  text \"A\"\n  Count(value=3)", ""),
        ("link href=\"/a\"\n  Count(value=3)", ""),
        ("link href=\"/a\"\n  Count(value=3)\n  text \"A\"", ""),
        ("link href=\"/a\"\n  text \"A\"\n  Count(value=3)\n  text \"B\"", ""),
        ("link href=\"/a\"\n  row\n    text \"A\"\n    Count(value=3)", ""),
        (
            "link href=\"/a\" display=\"flex\" flex-direction=\"column\"\n  text \"A\"\n  Count(value=3)",
            "",
        ),
        (
            "link href=\"/a\"\n  text \"A\"\n  if on\n    Count(value=3)\n  else\n    text \"B\"\n    text \"C\"",
            "",
        ),
        ("text \"A\"", "Count(value=3)"),
        ("text \"A\"", "link href=\"/a\"\n  text \"A\"\n  Count(value=3)"),
    ] {
        for host in [None].into_iter().chain(HOSTS.map(Some)) {
            let found = refused(&app(row, more), host);
            assert_eq!(found.len(), 1, "{host:?}: {row}\n{more}: {found:?}");
            assert!(found[0].0.starts_with("Count"), "{found:?}");
            assert!(found[0].1.starts_with("Put `Count` directly in a `link`"));
        }
    }
}

/// `Count` where it works and its replacement elsewhere, with `count` in the first arm.
fn by_platform(count: &str) -> String {
    let row = format!(
        "link href=\"/notes\" testId=\"notes\"
  text \"Notes\"
  if page.platform != \"linux\" && page.platform != \"windows\"
{count}
  else
    if on
      text \"three\"
    image \"symbol:forward-chevron\" alt=\"\""
    );
    let page = "component App\n  resource page = exactPage() as shape Page\n";
    app(&row, "").replace("component App\n", page) + "type Page = { platform: string }\n"
}

#[test]
fn an_arm_for_the_platform_holds_the_count_where_it_works() {
    let source = by_platform("    Count(value=3)");
    for host in [None].into_iter().chain(HOSTS.map(Some)) {
        assert_eq!(refused(&source, host), [], "{host:?}");
    }
    for host in HOSTS {
        let path = Path::new("app.contract");
        let mut session = contract::CompileSession::new();
        session.set_contract_overlay(path, source.as_str());
        let admitted = session.check_target(path, Some(host), &mut Default::default());
        let plan = match admitted.unwrap_or_else(|e| panic!("{host}: {e:?}")) {
            contract::PortCompiled::Ordinary(plan, _) => plan,
            _ => panic!("{host}: one program"),
        };
        let counts = ["web", "android", "ios", "macos"].contains(&host);
        let replaced = plan.strings.iter().any(|s| s == "three");
        assert_eq!(replaced, !counts, "{host}");
    }
    // The count must still be in its place in the arm that shows it.
    let wrong = by_platform("    Count(value=3)\n    text \"more\"");
    for host in [None, Some("web"), Some("android"), Some("ios")] {
        assert_eq!(refused(&wrong, host).len(), 1, "{host:?}");
    }
}

#[test]
fn count_prominence_keeps_the_number_and_changes_its_backing() {
    let source = app(
        r#"link href="/a" testId="plain"
  text "Inbox"
  Count(value=128)
link href="/b" testId="strong"
  text "Due today"
  Count(value=128, prominence="increased")
link href="/c" testId="quiet"
  text "Archived"
  Count(value=128, prominence="decreased")
link href="/d" testId="standard"
  text "Later"
  Count(value=128, prominence="standard")"#,
        "",
    );
    for (host, plan) in crate::button_role::each_target(&source) {
        if host == "test" {
            continue;
        }
        let runner = Runner::boot(
            plan.unwrap(),
            NoData,
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        let kernel = runner.kernel();
        let [plain, strong, quiet, standard] = ["plain", "strong", "quiet", "standard"].map(|id| {
            let row = kernel.node_by_key(kernel.find_by_test_id(id)[0]).unwrap();
            let digits = kernel.node(row.children()[1]).unwrap();
            assert_eq!(digits.props.str(PropId::Text), Some("128"), "{host}");
            let style = &digits.style;
            (
                style.background_color,
                style.text_color,
                style.border_radius_top_left.clone(),
            )
        });
        assert_eq!(standard, plain, "{host}");
        assert!(matches!(quiet.0, None | Some(ColorValue::Fixed(Color(0)))));
        assert_eq!(
            quiet.1,
            ColorValue::Role(role("-exact-secondary-label").unwrap())
        );
        assert!(strong.0.is_some());
        assert_ne!(strong.2, quiet.2);
        assert_eq!(
            strong.1,
            if matches!(host, "ios" | "macos" | "linux") {
                ColorValue::Fixed(Color(0xffffffff))
            } else {
                ColorValue::Role(role("AccentColorText").unwrap())
            },
            "{host}"
        );
        assert_ne!(strong.0, quiet.0, "{host}");
        assert_eq!(
            &plain,
            if matches!(host, "windows" | "linux") {
                &strong
            } else {
                &quiet
            },
            "{host}"
        );
        if matches!(host, "ios" | "macos") {
            assert_eq!(
                strong.0,
                Some(ColorValue::Role(role("-exact-system-red").unwrap()))
            );
        }
    }
}

#[test]
fn computed_prominence_is_refused_only_where_the_count_appears() {
    let row = r#"    Count(value=3, prominence=(on ? "increased" : "decreased"))"#;
    let source = by_platform(row);
    let found = refused(&source, Some("ios"));
    assert_eq!(found.len(), 1);
    assert!(found[0].1.contains("prominence as a literal"));
    assert_eq!(refused(&source, Some("linux")), []);
    let both = app(
        &format!("link href=\"/a\"\n  text \"A\"\n{}", &row[2..]),
        "Count(value=4)",
    );
    let all = refused(&both, None);
    assert_eq!(all.len(), 2, "{all:?}");
    assert!(all.iter().any(|(at, _)| at.starts_with("Count(value=4)")));
}

#[test]
fn a_component_can_forward_a_literal_prominence() {
    let source = app(
        "link href=\"/a\"\n  text \"A\"\n  Notes(p=\"increased\")",
        "",
    ) + r#"component Notes:
  props:
    p: enum<"standard", "increased", "decreased">
  view:
    Count(value=3, prominence=p)
"#;
    assert_eq!(refused(&source, None), []);
}

#[test]
fn a_dynamic_row_look_outside_count_is_not_a_count() {
    let source = app(
        r#"text "A" -exact-row-look=(on ? "platform" : "platform")"#,
        "",
    );
    assert_eq!(refused(&source, None), []);
}
