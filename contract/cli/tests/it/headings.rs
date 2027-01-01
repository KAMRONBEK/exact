//! LLP 1115 D3: a heading is the platform's text style for its level (1
//! `title1`, 2 `title2`, 3 `title3`, 4 and on `headline`), read from the
//! schema's ramp at the root font size (the platform's body size), so it
//! follows Dynamic Type as Apple's own ramp does. Native hosts keep the
//! text style's weight; web, neutral and terminal looks emphasize titles.
//! An authored `font`, `font-size` or `font-weight` wins over its defaults.
use crate::exact_runner::Kernel;
use crate::exact_runner::{DataError, DataSource, Runner, Value};
use exact_kernel_style::{RowValue, StyleId};

struct NoData;

impl DataSource for NoData {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
}

const SOURCE: &str = r#"component App
  view
    column font-size=30 font-weight=300
      text testId="h1" role="heading" aria-level=1 "One"
      text testId="h2" role="heading" "Two"
      text testId="h3" role="heading" aria-level=3 "Three"
      text testId="h5" role="heading" aria-level=5 "Five"
      text testId="chosen" role="heading" aria-level=(1 > 2 ? 1 : 3) "Chosen"
      text testId="sized" role="heading" aria-level=1 font-size=20 "Sized"
      text testId="weighted" role="heading" aria-level=1 font-weight=800 "Weighted"
      text testId="plain" "Plain"
      text testId="caption" font="-exact-caption1" "Caption"
      text testId="footnote" font="-apple-system-footnote" font-weight=500 "Footnote"
"#;

fn number(r: &Runner<NoData>, id: &str, row: StyleId) -> f64 {
    let key = r.kernel().find_by_test_id(id)[0];
    match r.kernel().node_by_key(key).unwrap().computed(row) {
        RowValue::Number(n) => n,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_heading_is_its_levels_text_style_at_the_root_size_unless_written() {
    let plan = contract::compile(SOURCE).unwrap_or_else(|e| panic!("{e}"));
    let mut r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let size = |r: &Runner<NoData>, id| number(r, id, StyleId::FontSize);
    let weight = |r: &Runner<NoData>, id| number(r, id, StyleId::FontWeight);
    // iOS at the default Dynamic Type: body 17.
    assert!(r.set_root_font_size(17.0).unwrap().is_some());
    assert_eq!(size(&r, "h1"), 28.0);
    assert_eq!(size(&r, "h2"), 22.0, "ARIA's default level is 2");
    // And said, so a host that reads the level (iOS's header-shaped route) sees it.
    let level = exact_kernel_style::PropId::from_name("accessibilityHeadingLevel").unwrap();
    let node = |id| {
        r.kernel()
            .node_by_key(r.kernel().find_by_test_id(id)[0])
            .unwrap()
    };
    assert_eq!(
        node("h2").props.get(level),
        Some(&exact_kernel_style::PropValue::Int(2))
    );
    assert_eq!(
        node("h3").props.get(level),
        Some(&exact_kernel_style::PropValue::Int(3))
    );
    assert_eq!(size(&r, "h3"), 20.0);
    assert_eq!(size(&r, "h5"), 17.0);
    assert_eq!(size(&r, "chosen"), 20.0, "a choice of levels, of styles");
    assert_eq!(
        weight(&r, "h1"),
        700.0,
        "a title's emphasized weight, not the parent's"
    );
    assert_eq!(weight(&r, "h2"), 700.0);
    assert_eq!(
        weight(&r, "h3"),
        600.0,
        "Apple's emphasized Title 3 is semibold"
    );
    assert_eq!(weight(&r, "chosen"), 600.0, "the chosen level's weight");
    assert_eq!(weight(&r, "h5"), 600.0, "headline is semibold");
    assert_eq!(size(&r, "sized"), 20.0, "the author's size wins");
    assert_eq!(weight(&r, "sized"), 700.0);
    assert_eq!(size(&r, "weighted"), 28.0);
    assert_eq!(weight(&r, "weighted"), 800.0, "the author's weight wins");
    assert_eq!(size(&r, "plain"), 30.0, "a non-heading inherits");
    assert_eq!(size(&r, "caption"), 12.0);
    assert_eq!(weight(&r, "caption"), 400.0);
    assert_eq!(size(&r, "footnote"), 13.0);
    assert_eq!(
        weight(&r, "footnote"),
        500.0,
        "a longhand after `font` wins"
    );
    // AX5: Apple's ramp, not a ratio of the body size.
    assert!(r.set_root_font_size(53.0).unwrap().is_some());
    assert_eq!(size(&r, "h1"), 58.0);
    assert_eq!(size(&r, "h5"), 53.0);
    // The Mac's body, 13.
    assert!(r.set_root_font_size(13.0).unwrap().is_some());
    assert_eq!(size(&r, "h1"), 22.0);
    assert_eq!(size(&r, "h2"), 17.0);
    assert_eq!(size(&r, "h3"), 15.0);
}

// LLP 1116.007 D3.2: a heading's level is its aria-level.
#[test]
fn a_text_styles_number_may_follow_a_hyphen() {
    let mut src = String::from("component App\n  view\n    column\n");
    for (i, name) in ["title1", "title2", "title3", "caption1", "caption2"]
        .iter()
        .enumerate()
    {
        let (head, number) = name.split_at(name.len() - 1);
        src += &format!(
            "      text testId=\"a{i}\" font=\"-exact-{name}\" \"x\"\n      text testId=\"b{i}\" font=\"-exact-{head}-{number}\" \"x\"\n      text testId=\"c{i}\" font-size=\"-exact-{head}-{number}\" \"x\"\n"
        );
    }
    let plan = contract::compile(&src).unwrap_or_else(|e| panic!("{e}"));
    let mut r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert!(r.set_root_font_size(17.0).unwrap().is_some());
    for (i, size) in [28.0, 22.0, 20.0, 12.0, 11.0].into_iter().enumerate() {
        for prefix in ["a", "b", "c"] {
            let id = format!("{prefix}{i}");
            assert_eq!(number(&r, &id, StyleId::FontSize), size, "{id}");
        }
        assert_eq!(
            number(&r, &format!("b{i}"), StyleId::FontWeight),
            number(&r, &format!("a{i}"), StyleId::FontWeight),
            "b{i}"
        );
    }
}

#[test]
fn font_takes_only_a_text_style() {
    for value in [
        "\"bold 16px Helvetica\"",
        "16",
        "\"-exact-title9\"",
        "\"-exact-title-4\"",
    ] {
        let src = format!("component App\n  view\n    text font={value} \"x\"\n");
        let e = contract::compile(&src).expect_err(value).to_string();
        assert!(
            e.contains("`font` takes a platform text style"),
            "{value}: {e}"
        );
    }
}

/// `font="inherit"`, the common reset's: every font longhand is a written
/// clear, which takes the surrounding text's value past a platform control's
/// start, as `color="inherit"` does.
#[test]
fn font_inherit_clears_every_font_longhand() {
    let src = "component App\n  view\n    column font-size=20 font-weight=600\n      button testId=\"reset\" appearance=\"none\" font=\"inherit\" \"Sort\"\n";
    let plan = contract::compile(src).unwrap_or_else(|e| panic!("{e}"));
    let r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let node = r
        .kernel()
        .node_by_key(r.kernel().find_by_test_id("reset")[0])
        .unwrap();
    for row in [
        StyleId::FontStyle,
        StyleId::FontWeight,
        StyleId::FontSize,
        StyleId::LineHeight,
        StyleId::FontFamily,
        StyleId::FontVariantNumeric,
        StyleId::FontVariantLigatures,
    ] {
        assert!(
            node.style.written.has(row) && !node.style.mask.has(row),
            "{row:?}"
        );
        assert!(!node.starts(row), "{row:?}");
    }
    assert_eq!(number(&r, "reset", StyleId::FontSize), 20.0);
    assert_eq!(number(&r, "reset", StyleId::FontWeight), 600.0);
    // The longhand alone, as a reset also writes it.
    let src = "component App\n  view\n    column font-family=\"Georgia\"\n      button testId=\"field\" font-family=\"inherit\" \"Sort\"\n";
    let plan = contract::compile(src).unwrap_or_else(|e| panic!("{e}"));
    let r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let node = r
        .kernel()
        .node_by_key(r.kernel().find_by_test_id("field")[0])
        .unwrap();
    assert!(
        node.style.written.has(StyleId::FontFamily) && !node.style.mask.has(StyleId::FontFamily)
    );
}

/// Web headings retain their emphasized weights; an authored weight wins
/// at every level.
#[test]
fn each_heading_level_has_its_emphasized_weight() {
    let mut src = String::from("component App\n  view\n    column font-weight=300\n");
    for level in 1..=6 {
        src += &format!("      text testId=\"h{level}\" role=\"heading\" aria-level={level} \"x\"\n      text testId=\"w{level}\" role=\"heading\" aria-level={level} font-weight=400 \"x\"\n");
    }
    let plan = contract::compile(&src).unwrap_or_else(|e| panic!("{e}"));
    let r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let weights: Vec<f64> = (1..=6)
        .map(|l| number(&r, &format!("h{l}"), StyleId::FontWeight))
        .collect();
    assert_eq!(weights, [700.0, 700.0, 600.0, 600.0, 600.0, 600.0]);
    let written: Vec<f64> = (1..=6)
        .map(|l| number(&r, &format!("w{l}"), StyleId::FontWeight))
        .collect();
    assert_eq!(written, [400.0; 6], "a written weight wins");
}

#[test]
fn computed_heading_takes_and_releases_its_text_style() {
    let source = r#"component App:
  state active = true
  action toggle:
    active = !active
  view:
    column font-size=30 font-weight=300:
      button "Toggle" press=toggle testId="toggle"
      text "Title" role=(active ? "heading" : "none") testId="title"
      text "Title" role=(active ? "heading" : "none") aria-level=3 font-size=20 testId="custom"
      text "Body" role=(active ? "heading" : "none") font-size="-exact-body" testId="body"
"#;
    let mut r = Runner::boot(
        contract::compile(source).unwrap(),
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    r.set_root_font_size(13.0).unwrap();
    let toggle = r.kernel().find_by_test_id("toggle")[0];
    for active in [true, false, true] {
        assert_eq!(
            number(&r, "title", StyleId::FontSize),
            if active { 17. } else { 30. }
        );
        assert_eq!(
            number(&r, "title", StyleId::FontWeight),
            if active { 700. } else { 300. }
        );
        assert_eq!(number(&r, "custom", StyleId::FontSize), 20.);
        assert_eq!(
            number(&r, "custom", StyleId::FontWeight),
            if active { 600. } else { 300. }
        );
        assert_eq!(
            number(&r, "body", StyleId::FontWeight),
            if active { 700. } else { 300. },
            "a named size inherits weight again when the heading turns off"
        );
        r.dispatch(toggle, crate::exact_runner::Event::Press)
            .unwrap();
    }
}

const HEADER_ROW: &str = r#"component App:
  state filter = "all"
  action pick(value: string):
    filter = value
  action clear:
    filter = "cleared"
  view:
    list listStyle="inset-grouped" width=390 height=600:
      section:
        header:
          text "Books" testId="plain"
        row:
          text "One"
      section:
        header:
          row align-items="baseline" gap=8:
            text "Books" testId="title"
            box flex=1
            TRAILING
        row:
          text filter testId="result"
"#;

#[test]
fn grouped_header_row_keeps_the_title_style_and_heading_role() {
    use crate::exact_runner::Event;
    use exact_kernel_style::PropId::{AccessibilityLabel, AccessibilityRole, Text};
    let source = HEADER_ROW;
    for (trailing, expected) in [
        (r#"text "3 of 8" font-size=11 testId="end""#, None),
        (
            r#"select value=filter change=pick aria-label="Filter" testId="end":
              option "All" value="all"
              option "New" value="new""#,
            Some("combobox"),
        ),
        (r#"button "Clear" press=clear testId="end""#, Some("button")),
    ] {
        let plan = contract::compile(&source.replace("TRAILING", trailing)).unwrap();
        let mut r = Runner::boot(
            plan,
            NoData,
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        for style in [StyleId::FontSize, StyleId::FontWeight] {
            assert_eq!(number(&r, "title", style), number(&r, "plain", style));
        }
        let role = |id| {
            r.kernel()
                .node_by_key(r.kernel().find_by_test_id(id)[0])
                .unwrap()
                .props
                .str(AccessibilityRole)
        };
        assert_eq!(role("title"), Some("heading"));
        assert_eq!(role("end"), expected);
        let end = r.kernel().find_by_test_id("end")[0];
        let (event, result) = match expected {
            Some("combobox") => {
                assert_eq!(
                    r.kernel()
                        .node_by_key(end)
                        .unwrap()
                        .props
                        .str(AccessibilityLabel),
                    Some("Filter")
                );
                (Event::Change("new".into()), "new")
            }
            Some("button") => (Event::Press, "cleared"),
            _ => continue,
        };
        r.dispatch(end, event).unwrap();
        let row = r.kernel().find_by_test_id("result")[0];
        assert_eq!(
            r.kernel().node_by_key(row).unwrap().props.str(Text),
            Some(result)
        );
    }
    let count = source.replace("TRAILING", "text \"3 of 8\"");
    for bad in [
        count.replace("flex=1", "flex=2"),
        count.replace("box flex=1", "box flex=1:\n              text \"Extra\""),
        count.replace("text \"3 of 8\"", "image \"symbol:info\""),
        count.replace("text \"3 of 8\"", "text \"3\"\n            text \"8\""),
    ] {
        let error = contract::compile(&bad).unwrap_err();
        assert_eq!(error.id, "lower-grouped-list");
        assert!(error.message.contains("box flex=1"));
    }
}

#[test]
fn grouped_header_respects_authored_roles_and_fonts() {
    use exact_kernel_style::PropId::AccessibilityRole;
    for (attrs, role, size, weight) in [
        (r#"role="heading""#, "heading", None, None),
        (
            r#"role="heading" font-size=21 font-weight=800"#,
            "heading",
            Some(21.),
            Some(800.),
        ),
        (r#"role="none""#, "none", None, None),
        (
            r#"role=(filter == "all" ? "none" : "heading")"#,
            "none",
            None,
            None,
        ),
    ] {
        let src = HEADER_ROW
            .replace("TRAILING", "text \"Count\"")
            .replace("testId=\"title\"", &format!("testId=\"title\" {attrs}"));
        let r = Runner::boot(
            contract::compile(&src).unwrap(),
            NoData,
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        let title = r.kernel().find_by_test_id("title")[0];
        let props = &r.kernel().node_by_key(title).unwrap().props;
        assert_eq!(props.str(AccessibilityRole), Some(role));
        for (style, expected) in [(StyleId::FontSize, size), (StyleId::FontWeight, weight)] {
            assert_eq!(
                number(&r, "title", style),
                expected.unwrap_or_else(|| number(&r, "plain", style))
            );
        }
    }
}

#[test]
fn grouped_header_spacer() {
    let src = HEADER_ROW
        .replace("TRAILING", "text \"Count\"")
        .replace("flex=1", r#"flex="1" aria-hidden=true testId="space""#);
    contract::compile(&src).unwrap();
}

#[test]
fn grouped_header_conditional() {
    let source = |alternative| {
        format!(
            r#"component App:
  state shown = true
  view:
    list listStyle="inset-grouped":
      section:
        header:
          if shown:
            row:
              text "Books" aria-level=3
              box flex=1
              text "3 of 8"{alternative}
        row:
          text "One"
"#
        )
    };
    let (result, warnings) = contract::compile_warned(&source(""));
    result.unwrap();
    assert!(!warnings
        .iter()
        .any(|w| w.id == "lower-level-without-heading"));
    let alternative = r#"
          else:
            row:
              text "Authors"
              box flex=1
              text "2 of 6""#;
    let error = contract::compile(&source(alternative)).unwrap_err();
    assert_eq!(error.id, "lower-grouped-list");
    assert!(
        error.message.contains("box flex=1") && error.message.contains("one condition"),
        "{error}"
    );
}

#[test]
fn only_a_direct_header_button_discloses_the_section() {
    use exact_core_plan::{presentation, AdmissionHost};
    let nested = HEADER_ROW.replace(
        "TRAILING",
        r#"button "Filter" aria-expanded=(filter == "all") press=clear"#,
    );
    let direct = include_str!("../../../../apps/apple-list/disclosure.contract");
    for (source, expected) in [(nested.as_str(), false), (direct, true)] {
        let plan = contract::compile(source).unwrap();
        assert_eq!(presentation::has_section_disclosures(&plan), expected);
        for host in [AdmissionHost::UIKit, AdmissionHost::AppKit] {
            let rows = presentation::resolve_for(&plan, None, host);
            assert_eq!(
                rows.iter()
                    .any(|(_, row)| row.grouped_edges & presentation::SECTION_DISCLOSURE != 0),
                expected
            );
        }
    }
}

#[test]
fn grouped_header_level_belongs_to_the_title_only() {
    let source = HEADER_ROW
        .replace("testId=\"title\"", "aria-level=3")
        .replace("TRAILING", "text \"Count\" aria-level=3");
    let (result, warnings) = contract::compile_warned(&source);
    result.unwrap();
    let lines: Vec<_> = warnings
        .iter()
        .filter(|w| w.id == "lower-level-without-heading")
        .map(|w| w.span.line)
        .collect();
    assert_eq!(lines, [19]);
}

#[test]
fn a_heading_after_shared_calls_keeps_its_role() {
    let source = r#"component App
  view
    column
      Cell()
      Cell()
      Cell()
      Books()
component Cell
  view
    column
      Small()
      Small()

component Books
  view
    list listStyle="inset-grouped"
      section
        header
          row
            text "Books" aria-level=3
            box flex=1
            text "3 of 8" aria-level=3
        row
          text "One"
component Small
  view
    text "Cell"
"#;
    let (plan, warnings) = contract::compile_warned(source);
    plan.unwrap();
    let lines: Vec<_> = warnings
        .iter()
        .filter(|w| w.id == "lower-level-without-heading")
        .map(|w| w.span.line)
        .collect();
    assert_eq!(lines, [22]);
}
