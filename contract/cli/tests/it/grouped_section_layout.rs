//! A grouped list's section is laid out by the platform: UIKit's list draws
//! its rows one under another across the card. Lowering refuses a section's
//! own layout other than the space above and below it and whether it shows,
//! written on it or given by its class.

#[path = "../../../../plan/tests/support/digests.rs"]
mod digests;

/// `body` under a 402-point column, with `style` before the component.
fn app(style: &str, body: &str) -> String {
    let body = body
        .lines()
        .map(|l| format!("      {l}\n"))
        .collect::<String>();
    format!(
        "{style}component App\n  state on = true\n  view\n    column width=402 height=874\n{body}"
    )
}

#[test]
fn a_sections_layout_is_the_platforms() {
    for (style, section, named) in [
        (
            "",
            "section display=\"flex\" flex-direction=\"row\"",
            "display",
        ),
        ("", "section display=(on ? \"block\" : \"flex\")", "display"),
        ("", "section height=300", "height"),
        ("", "section padding=12", "padding"),
        ("", "section margin=8", "margin"),
        (
            "style Wide\n  width=\"50%\"\n",
            "section class=Wide",
            "width",
        ),
    ] {
        let src = app(style, &format!("list listStyle=\"inset-grouped\" flex=1\n  {section}\n    row min-height=\"50%\"\n      text \"Mon\""));
        let e = contract::compile(&src).unwrap_err();
        assert_eq!(e.id, "lower-grouped-list", "{section}: {}", e.message);
        assert!(
            e.message.contains(&format!("`{named}`")),
            "{section}: {}",
            e.message
        );
    }
    for section in [
        "section margin-top=20 margin-bottom=0",
        "section display=\"none\"",
        "section display=(on ? \"block\" : \"none\")",
        "section font-size=13 color=\"gray\"",
        "section class=(on ? Hidden : Quiet)",
    ] {
        let src = app(
            "style Hidden\n  display=\"none\"\nstyle Quiet\n  color=\"gray\"\n",
            &format!(
                "list listStyle=\"inset-grouped\" flex=1\n  {section}\n    row\n      text \"Mon\""
            ),
        );
        assert!(contract::compile(&src).is_ok(), "{section}");
    }
}

#[test]
fn automatic_card_inset_keeps_the_encoded_sheet() {
    let source = r#"component App:
  view:
    list listStyle="inset-grouped" margin-left=16 margin-right=16:
      section:
        header:
          text "Amount"
        text "One serving"
        footer:
          text "Per person"
"#;
    let explicit = source.replace("list listStyle", r#"list cardInset="automatic" listStyle"#);
    let plan = contract::compile(source).unwrap();
    assert_eq!(
        contract::compile(&explicit).unwrap().encode(),
        plan.encode()
    );
    // The list owns the closing gap after its last footer (LLP 1245.000 S3).
    assert_eq!(
        contract::plan_digest(&digests::without_digests(plan.encode())),
        "d271341c141b653acc0c2d09be8495d95bd82041bac902ca1f98ea16bec93cb4"
    );
}

#[test]
fn card_inset_requires_a_nonnegative_literal_on_a_grouped_list() {
    for attrs in [
        "column cardInset=8",
        "list cardInset=8",
        r#"list listStyle="plain" cardInset=8"#,
        r#"list listStyle="none" cardInset=8"#,
        r#"list listStyle="inset-grouped" cardInset=-1"#,
        r#"list listStyle="inset-grouped" cardInset="8px""#,
        r#"list listStyle="inset-grouped" cardInset=(on ? 8 : 0)"#,
    ] {
        let error = contract::compile(&app("", attrs)).unwrap_err();
        assert_eq!(error.id, "lower-grouped-list", "{attrs}: {error}");
        assert!(error.message.contains("cardInset"), "{attrs}: {error}");
    }
}

#[test]
fn a_setting_names_one_control() {
    let label = |body: &str| {
        app(
            "",
            &format!("list listStyle=\"grouped\"\n  section\n    label\n      {body}"),
        )
    };
    let input = r#"input type="checkbox" bind=on"#;
    let titled = format!("text \"Reminders\"\n      {input}");
    contract::compile(&label(&format!(
        "image \"symbol:star\" alt=\"\"\n      {titled}"
    )))
    .unwrap();
    contract::compile(&label(&format!(
        "text \"Reminders\"\n      row\n        {input}"
    )))
    .unwrap();
    for other in [
        "label\n        text \"Nested\"",
        "select\n        option \"Daily\"",
        "link href=\"/details\"\n        text \"Details\"",
        "row\n        button \"Edit\"",
    ] {
        let err = contract::compile(&label(&format!("{titled}\n      {other}"))).unwrap_err();
        assert!(err.message.contains("separate"), "{other}: {err}");
    }
    for body in [
        "text \"Name\"",
        input,
        "text \" \"\n      select\n        option \"Daily\"",
    ] {
        let err = contract::compile(&label(body)).unwrap_err();
        assert!(err.message.contains("label"), "{err}");
    }
}

#[test]
fn only_standard_destinations_gain_a_disclosure() {
    for (row, count) in [
        ("text \"Details\"", 1),
        ("image \"symbol:star\" alt=\"\"\n      text \"Details\"", 2),
        (
            "text \"Details\"\n      image \"symbol:forward-chevron\" alt=\"\"",
            1,
        ),
        ("text \"Details\"\n      text \"More\"", 0),
    ] {
        let source = app(
            "",
            &format!(
                "list listStyle=\"grouped\"\n  section\n    link href=\"/details\"\n      {row}"
            ),
        );
        let plan = contract::compile(&source).unwrap();
        let images = plan
            .nodes
            .iter()
            .filter(|node| node.node_type == exact_kernel_style::NodeType::Image as u8);
        assert_eq!(images.count(), count, "{row}");
    }
}

#[test]
fn grouped_headers_can_stack_text_above_the_card() {
    let source = r#"component App:
  view:
    list listStyle="inset-grouped":
      section:
        header:
          column:
            text "Title"
            text "Source" font-weight=400
        row:
          text "Amount"
"#;
    contract::compile(source).unwrap();
    for other in [
        source.replace("text \"Title\"", "button \"Edit\""),
        source.replace("column:", "row:"),
        source
            .replace("header:", "footer:")
            .replace("        row:\n          text \"Amount\"\n", "")
            .replace(
                "      section:",
                "      section:\n        row:\n          text \"Amount\"",
            ),
    ] {
        assert_eq!(
            contract::compile(&other).unwrap_err().id,
            "lower-grouped-list"
        );
    }
}

/// `requires="value-row"` refuses a row whose title and value left the platform's layout, at
/// the part that moved, and leaves nothing in the plan.
#[test]
fn a_row_can_require_the_title_and_value_layout() {
    let list = |row: &str| {
        let src = app(
            "",
            &format!("list listStyle=\"inset-grouped\"\n  section\n    {row}"),
        )
        .replace("  view\n", "  action gone\n    on = false\n  view\n");
        (contract::compile(&src), src)
    };
    let pair = "text \"Meaning\"\n      text \"Cat\"";
    for body in [
        pair,
        "image \"symbol:star\"\n      text \"Meaning\"\n      if on\n        text \"Cat\"",
    ] {
        let required = list(&format!("row requires=\"value-row\"\n      {body}")).0;
        let free = list(&format!("row\n      {body}")).0;
        assert_eq!(required.unwrap().encode(), free.unwrap().encode(), "{body}");
    }
    for row in [
        "for i in range(3) key=i\n      row requires=\"value-row\"\n        text \"A\"\n        text \"B\"",
        "if on\n      row requires=\"value-row\"\n        text \"A\"\n        text \"B\"",
        "link requires=\"value-row\" href=\"/x\"\n      text \"A\"\n      text \"B\"",
    ] {
        list(row).0.unwrap();
    }
    for (row, at, why) in [
        (
            "row requires=\"value-row\" delete=gone\n      text \"A\"\n      if on\n        text \"B\"",
            "row requires",
            "the swipe actions",
        ),
        (
            "row requires=\"value-row\" display=\"grid\"\n      text \"A\"\n      text \"B\"",
            "display",
            "a `display` of its own",
        ),
        (
            "row requires=\"value-row\"\n      column\n        text \"Meaning\"\n      text \"Cat\"",
            "column",
            "direct text children",
        ),
        (
            "row requires=\"value-row\"\n      text \"A\"",
            "row requires",
            "both a title and a value",
        ),
        (
            "row requires=\"value-row\"\n      text \"A\"\n      text \"B\"\n      text \"C\"",
            "text \"C\"",
            "only one value",
        ),
        (
            "row requires=\"value-row\" flex-direction=\"column\"\n      text \"A\"\n      text \"B\"",
            "row requires",
            "vertically",
        ),
        (
            "row requires=\"subtitle-row\"\n      text \"A\"",
            "requires",
            "takes",
        ),
    ] {
        let (compiled, src) = list(row);
        // The column that holds the whole list comes first.
        let start = src.find("requires").unwrap();
        let named = src[src[..start].rfind('\n').unwrap()..].find(at).unwrap();
        let error = compiled.unwrap_err();
        assert_eq!(error.id, "lower-grouped-list", "{row}: {error}");
        assert!(error.message.contains(why), "{row}: {error}");
        let line = src[..src[..start].rfind('\n').unwrap() + named].matches('\n').count() + 1;
        assert!(error.to_string().contains(&format!("{line}:")), "{row}: {error}");
    }
    let outside = contract::compile(&app("", &format!("row requires=\"value-row\"\n  {pair}")));
    assert!(outside.unwrap_err().message.contains("grouped `listStyle`"));
}

/// A reusable row states the layout once, and each use is checked where it stands.
#[test]
fn a_component_can_require_the_title_and_value_layout() {
    let src = |place: &str, title: &str| {
        format!(
            "component App\n  view\n    {place}\n        Setting(name=\"A\", value=\"1\")\n        Setting(name=\"B\", value=\"2\")\n\ncomponent Setting(name: string, value: string)\n  view\n    row requires=\"value-row\"\n      {title}\n      text value\n"
        )
    };
    let grouped = "list listStyle=\"inset-grouped\"\n      section";
    contract::compile(&src(grouped, "text name")).unwrap();
    let wrapped = contract::compile(&src(grouped, "column\n        text name")).unwrap_err();
    assert!(wrapped.to_string().contains("11:7"), "{wrapped}");
    let plain = contract::compile(&src("column\n      column", "text name")).unwrap_err();
    assert!(plain.message.contains("grouped `listStyle`"), "{plain}");
}
