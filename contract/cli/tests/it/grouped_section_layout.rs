//! A grouped list's section is laid out by the platform: UIKit's list draws
//! its rows one under another across the card. Lowering refuses a section's
//! own layout other than the space above and below it and whether it shows,
//! written on it or given by its class.

use crate::folder::Folder;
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
fn a_section_without_its_card_takes_a_class_that_paints_no_background() {
    let styles = "style Apart
  margin-top=20
style Clear
  background-color=\"transparent\"
style Imageless
  background-image=\"none\"
style Immaterial
  backgroundMaterial=\"none\"
style Filled
  background-color=\"red\"
style Faded
  background-image=\"linear-gradient(red, blue)\"
style Glass
  backgroundMaterial=\"glass\"
style Hovered
  :hover
    background-color=\"red\"
";
    let section = |class: &str| format!("section background-color=\"transparent\" class={class}");
    let source = |class: &str| {
        let section = section(class);
        app(
            styles,
            &format!(
                "list listStyle=\"inset-grouped\" flex=1\n  {section}\n    row\n      text \"Mon\""
            ),
        )
    };
    for class in [
        "Apart",
        "Clear",
        "(on ? Clear : none)",
        "(on ? Apart : Clear)",
        "(on ? Imageless : none)",
        "Immaterial",
    ] {
        let compiled = contract::compile(&source(class));
        assert!(compiled.is_ok(), "{class}: {:?}", compiled.err());
    }
    for (class, row) in [
        ("Filled", "background-color"),
        ("(on ? Clear : Filled)", "background-color"),
        ("(on ? Apart : Faded)", "background-image"),
        ("Glass", "backgroundMaterial"),
        ("(on ? Immaterial : Glass)", "backgroundMaterial"),
        ("Hovered", ":hover background-color"),
    ] {
        let source = source(class);
        let error = contract::compile(&source).unwrap_err();
        assert_eq!(error.id, "lower-grouped-list", "{class}");
        assert!(
            error.message.contains(&format!("`{row}`")),
            "{class}: {}",
            error.message
        );
        // It points at the `class`, not at a row of an arm that paints nothing.
        let line = source.lines().nth(error.span.line as usize - 1).unwrap();
        assert!(
            line[error.span.col as usize - 1..].starts_with("class="),
            "{class}"
        );
    }
}

/// The lines of a stack are a title and a subtitle unless its class says their size or colour.
#[test]
fn a_stacks_class_keeps_the_subtitle_unless_it_styles_the_text() {
    use exact_kernel_style::StyleId;
    let subtitles = |attrs: &str, body: &str| {
        let plan = contract::compile(&app(
            "style Clear\n  background-color=\"transparent\"\nstyle Small\n  font-size=9\nstyle Tinted\n  color=\"red\"\n",
            &format!(
                "list listStyle=\"inset-grouped\" flex=1\n  section\n    {}",
                body.replace("column", &format!("column {attrs}"))
            ),
        ))
        .unwrap();
        [StyleId::FontSize, StyleId::TextColor].map(|row| {
            let of_row = plan
                .bindings
                .iter()
                .filter(|b| b.kind == exact_plan::BindingKind::Style && b.id == row as u16);
            of_row.count()
        })
    };
    for body in [
        // The row itself, its subtitle cell, and a stack beside a value.
        "column\n      text \"Title\"\n      text \"Line\"",
        "row\n      column\n        text \"Title\"\n        text \"Line\"",
        "row\n      column\n        text \"Title\"\n        text \"Line\"\n        text \"More\"\n      text \"Value\"",
    ] {
        for (class, own) in [
            ("Clear", "background-color=\"transparent\""),
            ("Small", "font-size=9"),
            ("Tinted", "color=\"red\""),
        ] {
            assert_eq!(
                subtitles(&format!("class={class}"), body),
                subtitles(own, body),
                "{class}: {body}"
            );
        }
    }
}

#[test]
fn a_section_checks_logical_edges_before_filling_an_optional_margin() {
    for attrs in [
        "class=Tight margin-top=(on ? 4 : none)",
        "margin-top=(on ? 4 : none) margin-block=8",
    ] {
        let src = app(
            "style Tight\n  margin-block=8\n",
            &format!("list listStyle=\"inset-grouped compact\" flex=1\n  section {attrs}\n    row\n      text \"Mon\""),
        );
        let error = contract::compile(&src)
            .err()
            .expect("conflicting top margins");
        assert_eq!(error.id, "lower-attr-value");
        assert!(error.message.contains("margin-block") && error.message.contains("margin-top"));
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
        "7c90ad194cd104eafc0e05ce434145688699dd33114cfc41859b274e9450b638"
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
    let beside = |other: &str| {
        let line = format!("row gap=5:\n              text \"Title\"\n              {other}");
        source.replace("text \"Title\"", &line)
    };
    let picture = "image \"symbol:info\" width=14 height=14";
    let plan = contract::compile(&beside(picture)).unwrap();
    assert_eq!(
        plan.nodes
            .iter()
            .filter(|node| node.node_type == exact_kernel_style::NodeType::Image as u8)
            .count(),
        1
    );
    for other in [
        beside("button \"Edit\""),
        beside("text \"Second\""),
        source.replace("text \"Title\"", &format!("row:\n              {picture}")),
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
        .replace(
            "  view\n",
            "  state mode = \"grid\"\n  action gone\n    on = false\n    mode = \"flex\"\n  view\n",
        );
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
        "row requires=\"value-row\"\n      column width=30 height=30 aria-hidden=true\n        image \"symbol:star\"\n      text \"A\"\n      text \"B\"",
        "row requires=\"value-row\"\n      image \"/tile.png\" width=30 height=30\n      text \"A\"\n      text \"B\"",
        "row requires=\"value-row\"\n      if on\n        text \"A\"\n      else\n        text \"C\"\n      text \"B\"",
        "row requires=\"value-row\" delete=gone\n      text \"A\"\n      if on\n        text \"B\"",
    ] {
        list(row).0.unwrap();
    }
    for (row, at, why) in [
        (
            "row requires=\"value-row\"\n      column width=30 height=30\n        image \"symbol:star\"\n      text \"A\"",
            "row requires",
            "both a title and a value",
        ),
        (
            "row requires=\"value-row\"\n      text \"A\"\n      text \"B\"\n      column width=30 height=30\n        image \"symbol:star\"",
            "column",
            "only an accessory can follow",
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
            "row requires=\"value-row\"\n      row\n        text \"NEW\"\n      text \"A\"\n      text \"B\"",
            "row\n",
            "direct text children",
        ),
        (
            "row requires=\"value-row\"\n      text \"A\" flex=1\n      text \"B\" flex=1",
            "row requires",
            "of their own",
        ),
        (
            "row requires=\"value-row\" display=(on ? \"grid\" : \"flex\")\n      text \"A\"\n      text \"B\"",
            "display",
            "a `display` of its own",
        ),
        (
            "row requires=\"value-row\" display=mode\n      text \"A\"\n      text \"B\"",
            "display",
            "a `display` of its own",
        ),
        (
            "row requires=\"value-row\" flex-direction=\"row-reverse\"\n      text \"A\"\n      text \"B\"",
            "flex-direction",
            "a `flex-direction` of its own",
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

const PAIR: &str = "dl\n  dt\n    text \"Meaning\"\n  dd\n    text \"Cat\" line-clamp=1";

fn in_section(row: &str) -> String {
    let row = row.replace('\n', "\n    ");
    app(
        "",
        &format!("list listStyle=\"inset-grouped\"\n  section\n    {row}"),
    )
}

/// The plan's images and the `semanticTag`s of a description list.
fn images_and_terms(plan: &exact_plan::Plan) -> (usize, usize) {
    use exact_core_plan::BindingKey as _;
    let images = plan
        .nodes
        .iter()
        .filter(|node| node.node_type == exact_kernel_style::NodeType::Image as u8);
    let terms = plan.bindings.iter().filter(|b| {
        b.is_prop(exact_kernel_style::PropId::SemanticTag)
            && matches!(b.direct_text(plan), Some("dl" | "dt" | "dd"))
    });
    (images.count(), terms.count())
}

#[test]
fn a_description_pair_is_a_value_row() {
    let nested = PAIR.replace('\n', "\n  ");
    for (row, images) in [
        (PAIR.to_owned(), 0),
        (format!("link href=\"/meaning\"\n  {nested}"), 1),
        (
            format!("link href=\"/meaning\"\n  image \"symbol:star\" alt=\"\"\n  {nested}"),
            2,
        ),
        (
            format!("link href=\"/meaning\"\n  {nested}\n  image \"symbol:forward-chevron\" alt=\"\""),
            1,
        ),
        (
            format!("link href=\"/meaning\"\n  {nested}\n  if on\n    image \"symbol:forward-chevron\" alt=\"\""),
            1,
        ),
        (format!("row\n  image \"symbol:star\" alt=\"\"\n  {nested}"), 1),
    ] {
        let plan = contract::compile(&in_section(&row)).unwrap();
        assert_eq!(images_and_terms(&plan), (images, 0), "{row}");
        let (first, rest) = row.split_once('\n').unwrap();
        let required = format!("{first} requires=\"value-row\"\n{rest}");
        let required = contract::compile(&in_section(&required)).unwrap();
        assert_eq!(required.encode(), plan.encode(), "{row}");
    }
}

#[test]
fn other_description_lists_keep_their_elements() {
    let two = format!("{PAIR}\n  dt\n    text \"Gender\"\n  dd\n    text \"Feminine\"");
    let grid = PAIR.replacen("dl", "dl display=\"grid\"", 1);
    let button = PAIR.replace("text \"Cat\" line-clamp=1", "button \"Cat\"");
    for (row, terms) in [(two, 5), (grid, 3), (button, 3)] {
        let plan = contract::compile(&in_section(&row)).unwrap();
        assert_eq!(images_and_terms(&plan), (0, terms), "{row}");
    }
    let outside = contract::compile(&app("", PAIR)).unwrap();
    assert_eq!(images_and_terms(&outside), (0, 3));
}

#[test]
fn a_link_stands_around_its_description_list() {
    let inside = "dl\n  link href=\"/meaning\"\n    text \"Meaning\"";
    let error = contract::compile(&in_section(inside)).unwrap_err();
    assert_eq!(error.id, "lower-dl-content");
    assert!(error.message.contains("put the `link` around"), "{error}");
}

/// The three-day history of a dictionary, one row a day.
fn history(style: &str, title: &str) -> String {
    app(
        "",
        &format!(
            "list listStyle=\"{style}\" flex=1\n  section\n    header\n      {title}\n    row\n      text \"Word\"\n  for day in [\"Yesterday\", \"Monday\"] key=day\n    section\n      header\n        text day\n      row\n        text \"Word\""
        ),
    )
}

#[test]
fn a_list_style_takes_the_words_that_fit_it() {
    let text = "text \"Today\"";
    for style in [
        "inset-grouped compact",
        "grouped compact",
        "plain readable",
        " grouped  compact ",
    ] {
        contract::compile(&history(style, text)).unwrap_or_else(|e| panic!("{style}: {e}"));
    }
    for (style, remedy) in [
        ("compact", "is not a list style; styles: inset-grouped"),
        (
            "compact grouped",
            "is not a list style; styles: inset-grouped",
        ),
        ("none compact", "is not a list style; styles: inset-grouped"),
        ("plain compact", "write `listStyle=\"plain\"`"),
        (
            "inset-grouped readable",
            "write `listStyle=\"inset-grouped\"`",
        ),
        ("grouped compact compact", "write `compact` once"),
        (
            "grouped tight",
            "write `compact` after `inset-grouped` or `grouped`",
        ),
    ] {
        let error = contract::compile(&history(style, text)).unwrap_err();
        assert_eq!(error.id, "lower-grouped-list", "{style}: {error}");
        assert!(error.message.contains(remedy), "{style}: {error}");
    }
}

#[test]
fn a_class_choice_cannot_change_a_list_styles_words() {
    let source = history("grouped", "text \"Today\"").replacen(
        "listStyle=\"grouped\"",
        "class=(on ? Close : Wide)",
        1,
    );
    let styles =
        "style Close:\n  listStyle=\"grouped compact\"\nstyle Wide:\n  listStyle=\"grouped\"\n";
    let error = contract::compile(&format!("{styles}{source}")).unwrap_err();
    assert!(
        error.message.contains("`listStyle` is a literal"),
        "{error}"
    );
}

/// The hosts read the style by itself, so a word changes no host's own list code.
#[test]
fn a_plan_names_the_style_without_its_words() {
    let plan = contract::compile(&history("inset-grouped compact", "strong \"Today\"")).unwrap();
    let strings: Vec<_> = plan.strings.iter().collect();
    assert!(strings.contains(&"inset-grouped"), "{strings:?}");
    assert!(!strings.contains(&"inset-grouped compact"), "{strings:?}");
}

#[test]
fn grouped_looks_are_admitted_from_source_and_saved_plans() {
    let path = std::path::Path::new("app.contract");
    for style in [
        "inset-grouped compact",
        "grouped compact",
        "grouped",
        "plain readable",
    ] {
        let source = history(style, r#"strong "Today""#);
        let (plan, map) = contract::compile_path_source_mapped(path, &source).unwrap();
        let saved = exact_plan::Plan::decode(&plan.encode()).unwrap();
        for target in ["ios", "macos", "android", "linux", "windows", "web"] {
            for (plan, map) in [(&plan, Some(&map)), (&saved, None)] {
                contract::check_plan_target(plan, target, map, path).unwrap_or_else(|errors| {
                    panic!("{style} on {target}, mapped {}: {errors:?}", map.is_some())
                });
            }
        }
    }
}

#[test]
fn a_prominent_heading_is_one_strong_in_a_header() {
    contract::compile(&history("grouped", "strong (on ? \"Today\" : \"Now\")")).unwrap();
    for (title, footer) in [
        ("strong \"Today\"\n      strong \"Again\"", false),
        ("strong \"Today\"", true),
    ] {
        let mut source = history("grouped", title);
        if footer {
            source = source.replacen("header\n", "footer\n", 1);
        }
        let error = contract::compile(&source).unwrap_err();
        assert_eq!(error.id, "lower-grouped-list", "{title}: {error}");
        assert!(footer || error.message.contains("one `strong`"), "{error}");
    }
}

#[test]
fn a_condition_chooses_between_strong_headings_as_between_texts() {
    let chosen = |tags: [&str; 2]| {
        let title = format!(
            "if on\n        {} \"Today\"\n      else\n        {} \"Now\"",
            tags[0], tags[1]
        );
        history("grouped", &title)
    };
    let folded = contract::compile(&chosen(["strong", "strong"])).unwrap();
    let by_hand =
        contract::compile(&history("grouped", "strong (on ? \"Today\" : \"Now\")")).unwrap();
    assert_eq!(folded.encode(), by_hand.encode());
    let mixed = contract::compile(&chosen(["strong", "text"])).unwrap_err();
    assert!(mixed.message.contains("write one `strong (cond"), "{mixed}");
    let footer = chosen(["strong", "strong"]).replacen("header\n", "footer\n", 1);
    contract::compile(&footer).unwrap_err();
}

#[test]
fn a_section_disclosure_needs_both_the_state_and_the_action() {
    let source = include_str!("../../../../apps/apple-list/disclosure.contract");
    contract::compile(source).unwrap();
    for missing in [" aria-expanded=favorites", " press=toggleFavorites"] {
        let error = contract::compile(&source.replace(missing, "")).unwrap_err();
        assert_eq!(error.id, "lower-grouped-list");
        assert!(error.message.contains("aria-expanded") && error.message.contains("press"));
    }
}

#[test]
fn a_mac_sidebar_is_a_source_list() {
    use exact_core_plan::{node_bindings, BindingKey};
    use exact_kernel_style::{NodeType, PropId, StyleId};
    let source = |style: &str| {
        format!(
            r#"routes nav:
  library "/" split Library:
    deck "/deck" Deck
component App:
  view:
    main navigationBack="back" width="100%" height="100%":
      outlet
component Library:
  state named = true
  view:
    column navigationScroll="decks":
      list id="decks" listStyle="{style}":
        section:
          header:
            if named:
              text "Decks"
          link href="/deck":
            image "symbol:sf/folder" alt=""
            text "Study"
            image "symbol:forward-chevron" alt=""
          link "Trees" href="/deck?name=trees"
component Deck:
  view:
    text "Study"
"#
        )
    };
    let dir = Folder::new();
    let path = dir.join("app.contract");
    let compile = |style: &str, host: &str| {
        std::fs::write(&path, source(style)).unwrap();
        contract::compile_path_ported_for_target(&path, host)
    };
    // The separators, the disclosures and the height of the rows.
    let look = |host: &str| {
        let plan = match compile("sidebar", host) {
            Ok(contract::PortCompiled::Ordinary(plan, _)) => plan,
            Ok(_) => panic!("{host} has another plan"),
            Err(errors) => panic!("{host}: {errors:?}"),
        };
        let plan = if host == "macos" {
            use exact_plan::{Plan, Value};
            contract::check(&plan).unwrap();
            let baked = contract::bake(plan, ()).unwrap();
            let size = Plan::SIDEBAR_SIZE;
            let row = baked
                .resources
                .iter()
                .find(|r| baked.str(r.name) == size)
                .unwrap();
            assert_eq!(row.initial.len, 0);
            let snapshot = exact_core_engine::project_static_snapshot(&baked, &[]).unwrap();
            let medium = Value::record(vec![Value::Bool(false); 2]);
            assert_eq!(snapshot.resource(size), Some(&medium));
            assert!(!snapshot.resource_is_placeholder(size));
            baked
        } else {
            plan
        };
        let links: Vec<_> = plan
            .nodes
            .iter()
            .filter(|node| node_bindings(&plan, node).any(|b| b.is_prop(PropId::Href)))
            .collect();
        assert_eq!(links.len(), 2);
        let height = node_bindings(&plan, &links[0])
            .find(|b| b.is_style(StyleId::MinHeight))
            .and_then(|b| exact_core_plan::literal_value(&plan, &b));
        let images = plan
            .nodes
            .iter()
            .filter(|node| node.node_type == NodeType::Image as u8);
        (
            exact_core_plan::presentation::has_grouped_rows(&plan),
            images.count(),
            height.is_none()
                && plan
                    .resources
                    .iter()
                    .any(|r| plan.str(r.name) == exact_plan::Plan::SIDEBAR_SIZE),
        )
    };
    assert_eq!(look("ios"), (true, 3, false));
    assert_eq!(look("macos"), (false, 1, true));
    for style in ["plain", "sidebar"] {
        let label = source(style).replace("header:", r#"header margin-inline="-exact-card":"#);
        std::fs::write(&path, label).unwrap();
        let errors = contract::compile_path_ported_for_target(&path, "macos")
            .err()
            .expect("only grouped cards supply label margins");
        assert_eq!(errors[0].id, "lower-grouped-list", "{style}");
        assert!(errors[0].message.contains("-exact-card"), "{errors:?}");
    }
    for host in ["web", "android", "linux", "windows"] {
        assert!(compile("sidebar", host).is_err(), "{host}");
        assert!(compile("inset-grouped", host).is_ok(), "{host}");
    }
}
