//! What is checked or chosen once for a shared body.
use super::*;

#[test]
fn repeated_styles_share_the_verdict_across_components() {
    for (style, valid) in [("margin-top=(gap + 1)", true), ("widows=gap", false)] {
        let source = format!(
            r#"component App
  view
    column
      Tag(gap=0)
      Tag(gap=0)
      Badge(gap=0)
      Badge(gap=0)
component Tag(gap: number)
  view
    text "Tag" {style}
component Badge(gap: number)
  view
    text "Badge" {style}
"#
        );
        let (names, work) = kept(&contract_syntax::parse(&source).unwrap());
        assert_eq!(names.len(), if valid { 2 } else { 0 }, "{style}");
        assert_eq!(work.style_checks, 1, "{style}");
    }
}

/// Each choice has a subject and two arms. Only the first read should prepare them.
#[test]
fn style_checks_prepare_a_shared_choice_once() {
    let parts = |gap: &str, style: &str| {
        let source = format!(
            r#"component App:
  state n = 0
  state size: number? = none
  view:
    column:
      Badge(gap=({gap}))
      Badge(gap=4)
component Badge(gap: number):
  view:
    text "Badge" {style}
"#
        );
        let (names, work) = kept(&contract_syntax::parse(&source).unwrap());
        assert_eq!(names, ["Badge"], "{style}");
        work.style_parts
    };
    let four = "margin-top=gap margin-bottom=(gap + 1) margin-left=gap margin-right=gap";
    for (gap, expected) in [("n == 0 ? 1 : n == 1 ? 2 : 3", 6), ("size ?? 1", 3)] {
        assert_eq!(parts(gap, "margin-top=gap"), expected, "{gap}");
        assert_eq!(parts(gap, four), expected, "{gap}");
    }
}

/// A state that a color reads starts from what its component is given, so the props that its start
/// value reads count as the color's own. A length can stay in a shared body.
#[test]
fn a_color_reads_the_props_that_its_state_starts_from() {
    for (start, style, shared) in [
        ("name", "background-color", 0),
        ("(size > 1 ? \"red\" : name)", "background-color", 0),
        ("\"red\"", "background-color", 2),
        ("name", "height", 2),
    ] {
        let source = format!(
            r#"component App:
  view:
    column:
      Dot(name="red", size=1)
      Dot(name="blue", size=2)
component Dot(name: string, size: number):
  state start = {start}
  state room = size
  view:
    column width=room {style}=start
"#
        );
        let (plan, _) = lower_with_census(&source, None, crate::ComponentTier::Frames, false);
        assert_eq!(plan.component_uses.len(), shared, "{start} {style}");
    }
}

#[test]
fn publication_reuses_each_selection_and_literal_style() {
    let icon = r##"  view:
    svg width=16 height=16 viewBox="0 0 24 24" color=tint:
      path d="M2 2h20v20H2z" fill="currentColor""##;
    // Badge loses both calls to dynamic tints before Icon loses just one.
    for (extra, expansions) in [
        ("", 1),
        ("      Icon(tint=shade)", 2),
        (
            "      Icon(tint=shade)\n      Badge(tint=shade)\n      Badge(tint=shade)",
            3,
        ),
    ] {
        let source = format!(
            r##"component App:
  state shade = "red"
  view:
    column width=321:
      Icon(tint="red")
      Icon(tint="blue")
{extra}
      Label(flag=false)
component Label(flag: bool):
  view:
    column:
      if flag:
        text "Discard"
      else:
        text "Keep"
component Icon(tint: string):
{icon}
component Badge(tint: string):
{icon}
"##
        );
        crate::components_admit::EXPANSIONS.set(0);
        crate::cx::STYLE_PROBES.set(0);
        let (plan, _) = lower_with_census(&source, None, crate::ComponentTier::Frames, false);
        assert_eq!(plan.component_uses.len(), 2);
        assert!(!plan.strings.iter().any(|s| s == "Discard"));
        assert_eq!(crate::components_admit::EXPANSIONS.get(), expansions);
        // The column width and both SVG dimensions are checked once each.
        assert_eq!(crate::cx::STYLE_PROBES.get(), 3);
    }
}

#[test]
fn literal_helper_calls_keep_only_the_chosen_text() {
    let source = r#"fn label(n: number) -> string = n < 0 ? "Below" : "Above"
component App:
  view:
    text label(-2)
"#;
    let (plan, _) = lower_with_census(source, None, crate::ComponentTier::Inline, false);
    let labels: Vec<_> = plan
        .strings
        .iter()
        .filter(|s| matches!(*s, "Below" | "Above"))
        .collect();
    assert_eq!(labels, ["Below"]);
}

#[test]
fn settled_grouped_labels_keep_the_else_text() {
    for (condition, written) in [
        ("flag", "false"),
        ("!enabled", "!true"),
        (r#"name == "b""#, r#""a" == "b""#),
    ] {
        for tag in ["header", "footer"] {
            let source = format!(
                r#"component App:
  view:
    Labels(flag=false, enabled=true, name="a")
component Labels(flag: bool, enabled: bool, name: string):
  view:
    list listStyle="inset-grouped":
      section:
        {tag}:
          if {condition}:
            text "Excluded"
          else:
            text "Visible"
      section:
        {tag}:
          if {written}:
            text "Other"
          else:
            text "Written"
"#
            );
            let file = designed(&source, None);
            let mut checked = contract_types::check(&file, crate::is_module_tag).unwrap();
            assert!(checked.expanded.decided_arms);
            for publish in [false, true] {
                checked.expanded.decided_arms = publish;
                let analysis = contract_analyze::check(&checked).unwrap();
                let plan = crate::lower(&checked, &analysis, None).unwrap();
                assert!(plan.strings.iter().any(|s| s == "Written"), "{source}");
                assert!(plan.strings.iter().any(|s| s == "Visible"), "{source}");
                assert_eq!(
                    plan.strings.iter().any(|s| s == "Excluded"),
                    !publish,
                    "{source}"
                );
            }
        }
    }
}

/// Two feeds, or four where an `if` is at the root, whose windowed list has the rows `size`.
fn feeds(size: &str, ty: &str, calls: &[&str]) -> String {
    let calls: String = (calls.iter().enumerate())
        .map(|(i, h)| format!("      Feed(count={}, h={h})\n", 20 + i))
        .collect();
    let list = |size: &str, pad: &str| {
        format!(
            r#"{pad}list virtualized=true listStyle="none" {size} estimated-item-height=44:
{pad}  for i in range(count) key=i:
{pad}    text `${{i}}` height=44
"#
        )
    };
    let view = match size.split_once(" | ") {
        Some((then, otherwise)) => format!(
            "    if h == \"\":\n{}    else:\n{}",
            list(then, "      "),
            list(otherwise, "      ")
        ),
        None => list(size, "    "),
    };
    format!(
        r#"component App:
  view:
    column height=400:
{calls}component Feed(count: number, h: {ty}):
  view:
{view}"#
    )
}

/// The reason that `Feed` has a copy for each call, or `None` where all share one body.
fn feed_copied(source: &str, web_target: bool) -> Option<String> {
    let mut options = crate::LowerOptions::default();
    options.capture_framing_census = true;
    options.web_target = web_target;
    let (_, census) = lower_with_options(source, None, crate::ComponentTier::Frames, options);
    let census = census.unwrap();
    let feed = census.components.iter().find(|c| c.name == "Feed").unwrap();
    assert_eq!(
        feed.rejection_reason.is_none(),
        feed.remaining_inline_uses == 0,
        "{source}"
    );
    feed.rejection_reason.clone()
}

#[test]
fn a_window_shares_its_body_however_its_height_is_given() {
    let fill = "flex=1 min-height=0";
    let either = format!("{fill} | height=h");
    for (size, ty, calls) in [
        ("height=88", "number", &["88", "88"][..]),
        ("height=h", "number", &["88", "88"]),
        ("height=h", "number", &["88", "132"]),
        ("height=h", "string", &["\"88px\"", "\"132px\""]),
        ("height=\"100%\"", "number", &["88", "88"]),
        (fill, "number", &["88", "88"]),
        ("class=fill", "number", &["88", "88"]),
        (
            &either,
            "string",
            &["\"\"", "\"\"", "\"132px\"", "\"88px\""],
        ),
    ] {
        let source = feeds(size, ty, calls) + "style fill:\n  flex=1\n  min-height=0\n";
        for web in [false, true] {
            assert_eq!(feed_copied(&source, web), None, "web {web}: {source}");
        }
    }
}

#[test]
fn a_window_that_a_call_leaves_without_an_end_stays_with_its_call() {
    for (size, ty, calls) in [
        // The page scrolls such a list on the web, so its rows depend on the boxes around the call.
        ("max-height=\"none\"", "number", &["1", "2"]),
        ("max-height=h", "string", &["\"none\"", "\"90px\""]),
        // A strip needs a height above zero, which only the call shows.
        ("display=\"flex\" height=h", "number", &["88", "88"]),
        ("class=strip height=h", "number", &["88", "88"]),
        // Only the call shows whether the list can shrink to its share.
        ("flex=1 min-height=h", "number", &["0", "0"]),
    ] {
        let source = feeds(size, ty, calls).replace(" height=44\n", " height=44 width=44\n");
        let source = if size.contains("flex\"") || size.contains("strip") {
            source.replace("estimated-item-height", "estimated-item-width")
        } else {
            source
        };
        let source = source + "style strip:\n  display=\"flex\"\n";
        assert!(feed_copied(&source, true).is_some(), "{source}");
    }
}

#[test]
fn web_buttons_share_a_drawing_beside_the_label_slot() {
    let lower = |source: &str| {
        let options = crate::LowerOptions {
            web_target: true,
            capture_framing_census: true,
            ..Default::default()
        };
        let (plan, census) =
            lower_with_options(source, None, crate::ComponentTier::Frames, options);
        for row in census.unwrap().components {
            assert_eq!(row.rejection_reason, None, "{}", row.name);
            assert_eq!(row.remaining_inline_uses, 0);
            assert_eq!(row.final_defs.len(), 1);
        }
        (plan.nodes.len(), plan.encode().len())
    };
    for (ty, fill, colors) in [
        (
            "Tone",
            r##"tone == "primary" ? "#2563eb" : "#475569""##,
            ["primary", "secondary"],
        ),
        ("string", "tone", ["#2563eb", "#475569"]),
    ] {
        for count in [4, 60] {
            let calls = (0..count)
                .map(|i| {
                    format!(
                        "      WrapperButton(label=\"Action {i}\", tone=\"{}\", press=inc)\n",
                        colors[i % 2]
                    )
                })
                .collect::<String>();
            let source = format!(
                r#"enum Tone = "primary" | "secondary"
component App:
  state count = 0
  action inc:
    count = count + 1
  view:
    column gap=8 padding=16:
{calls}      text `${{count}}`
component WrapperButton(label: string, tone: {ty}, press: action()):
  view:
    ActionButton(tone=tone, press=press):
      text label
component ActionButton(tone: {ty}, press: action(), id: string = ""):
  slot
  state down = false
  action onDown:
    down = true
  action onUp:
    down = false
  derive activeR = down ? 8 : 20
  derive fill = {fill}
  view:
    button id=id press=press pointerdown=onDown pointerup=onUp appearance="none"
      position="relative"
      background-color=(down ? fill : "transparent")
      DRAW
      row position="relative" pointer-events="none":
        children
"#
            );
            let drawing = r#"svg position="absolute" width="100%" height="100%" aria-hidden=true:
        rect x=0 y=0 width="100%" height="100%" rx=activeR ry=activeR fill=fill transition="rx 200ms ease, ry 200ms ease""#;
            let inline = source.replace("DRAW", drawing);
            let split = source.replace("DRAW", "ShapeBackdrop(activeR=activeR, tone=tone)")
                + &format!("component ShapeBackdrop(activeR: number, tone: {ty}):\n  derive fill = {fill}\n  view:\n    {}\n", drawing.replace("\n        ", "\n      "));
            let (nodes, bytes) = lower(&inline);
            let (control, size) = lower(&split);
            assert_eq!((nodes, control), (7, 7));
            assert!(bytes <= size + 128, "{ty} {count}: {bytes} vs {size}");
        }
    }
}

#[test]
fn slots_and_named_shapes_inside_a_web_drawing_need_the_call() {
    let slot = r#"component App:
  view:
    column:
      Drawing():
        circle r=4
      Drawing():
        circle r=8
component Drawing():
  slot
  view:
    row:
      svg width=20 height=20:
        g:
          children
"#;
    let named = r#"component App:
  view:
    column:
      Drawing(size=4)
      Drawing(size=8)
component Drawing(size: number):
  view:
    row:
      svg width=20 height=20:
        circle r=size
        Dot()
component Dot():
  view:
    circle id="dot" r=2
"#;
    for (source, reason) in [(slot, "svg-children"), (named, "computed-svg")] {
        let options = crate::LowerOptions {
            web_target: true,
            capture_framing_census: true,
            ..Default::default()
        };
        let (_, census) = lower_with_options(source, None, crate::ComponentTier::Frames, options);
        let census = census.unwrap();
        let drawing = census
            .components
            .iter()
            .find(|c| c.name == "Drawing")
            .unwrap();
        assert_eq!(drawing.rejection_reason.as_deref(), Some(reason));
        assert_eq!(drawing.remaining_inline_uses, 2);
    }
}

#[test]
fn local_commands_share_one_action_for_all_calls() {
    let calls: String = (0..12)
        .map(|i| format!("      Item(id=\"a{i}\")\n"))
        .collect();
    let page = format!(
        r#"component App:
  view:
    column:
{calls}
component Item(id: string):
  action go:
    copyText(id)
  view:
    button id press=go appearance="none"
"#
    );
    for command in [
        "showPopover(id)",
        r#"showPopover(id, source="trigger")"#,
        "hidePopover(id)",
        "scrollIntoView(id)",
        r#"scrollIntoView(id, block="end", behavior="instant")"#,
        "preventDefault()",
        "stopPropagation()",
        "copyText(id)",
    ] {
        let source = page.replace("copyText(id)", command);
        let (plan, _) = lower_with_options(
            &source,
            None,
            crate::ComponentTier::Frames,
            crate::LowerOptions {
                web_target: true,
                ..Default::default()
            },
        );
        assert_eq!(plan.component_defs.len(), 1, "{command}");
        assert_eq!(plan.component_uses.len(), 12, "{command}");
        assert_eq!(plan.actions.len(), 1, "{command}");
    }
    let completion = page.replace("copyText(id)", "scrollIntoView(id, then=done)").replace(
        "  action go:",
        "  state result = \"\"\n  action done(outcome: string):\n    result = outcome\n  action go:",
    );
    let (plan, _) = lower_with_census(&completion, None, crate::ComponentTier::Frames, false);
    assert!(plan.component_uses.is_empty());
    assert_eq!(plan.reveal_actions().len(), 12);
}

#[test]
fn a_literal_status_shares_outside_a_header() {
    let page = r#"component App:
  view:
    column:
      header:
        Readout(label="Top")
      Readout(label="One")
      Readout(label="Two")
component Readout(label: string):
  view:
    text label role="status"
"#;
    let row = page.replace(
        "text label role=\"status\"",
        "row role=\"status\":\n      text label",
    );
    for source in [page, &row] {
        let (plan, _) = lower_with_census(source, None, crate::ComponentTier::Frames, false);
        assert_eq!(plan.component_uses.len(), 2, "{source}");
    }
    let group = page.replace("status", "group");
    let (plan, _) = lower_with_census(&group, None, crate::ComponentTier::Frames, false);
    assert!(plan.component_defs.is_empty());
}

#[test]
fn a_status_inside_one_shared_parent_needs_no_second_frame() {
    let source = r#"component App:
  view:
    column:
      Panel(label="One")
      Panel(label="Two")
component Panel(label: string):
  view:
    column:
      Readout(label=label)
component Readout(label: string):
  view:
    row role="status":
      text label
"#;
    let (plan, _) = lower_with_census(source, None, crate::ComponentTier::Frames, false);
    assert_eq!(plan.component_defs.len(), 1);
    assert_eq!(plan.component_uses.len(), 2);
}

#[test]
fn only_exclusive_windows_can_share_the_same_rows() {
    let calls = [true, false, true, false]
        .map(|end| format!("      Feed(end={end}):\n        for n in range(60) key=n:\n          text `${{n}}` height=30\n"))
        .concat();
    let source = format!(
        r#"component App:
  view:
    column:
{calls}component Feed(end: bool):
  slot
  view:
    if end:
      list virtualized=true height=90 estimated-item-height=30 listStyle="none" scrollFollowEnd=true:
        children
    else:
      list virtualized=true height=90 estimated-item-height=30 listStyle="none":
        children
"#
    );
    let stateful = source.replace("text `${n}` height=30", "Counter()")
        + r#"component Counter:
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    button `${taps}` height=30 appearance="none" press=tap
"#;
    let padded = source.replace(
        "scrollFollowEnd=true",
        "scrollFollowEnd=true padding-left=8",
    );
    let both_padded = source.replace("height=90", "height=90 padding-left=8");
    let ends = stateful
        .replace("Feed(end: bool)", "Feed(end: bool, more: action)")
        .replace(
            "scrollFollowEnd=true",
            "scrollFollowEnd=true reachstart=more",
        )
        .replace("listStyle=\"none\":", "listStyle=\"none\" reachend=more:")
        .replace("end=true", "more=load, end=late")
        .replace("end=false", "more=load, end=!late")
        .replace(
            "  view:\n    column:",
            "  state late = false\n  action load:\n    late = !late\n  view:\n    column:",
        );
    let marked = stateful
        .replacen(
            "        children",
            "        view height=1\n        children",
            1,
        )
        .replace(
            "listStyle=\"none\":\n        children",
            "listStyle=\"none\":\n        children\n        view height=1",
        );
    assert_eq!(feed_copied(&marked, true), None);
    // Each pair gives the first list `one` and the second `other`.
    let differ = |one: &str, other: &str| {
        source.replace("scrollFollowEnd=true", one).replace(
            "listStyle=\"none\":",
            &format!("listStyle=\"none\" {other}:"),
        )
    };
    let reordered = differ(
        "padding=8 border-width=1 padding-bottom=4",
        "border-width=1 padding=8 padding-bottom=4",
    );
    let together = source
        .replace("if end:", "column:")
        .replace("    else:\n", "");
    for web in [true, false] {
        assert_eq!(feed_copied(&source, web), None);
        assert_eq!(feed_copied(&stateful, web), None);
        assert_eq!(feed_copied(&both_padded, web), None);
        assert_eq!(feed_copied(&ends, web), None);
        assert_eq!(feed_copied(&reordered, web), None);
        for page in [
            padded.clone(),
            differ("border-width=2", ""),
            differ("border-top-width=1", "border-top-width=2"),
            differ("padding-top=8", "padding-bottom=8"),
            differ("padding=0 padding-left=8", "padding-left=8 padding=0"),
            differ("scroll-start=\"end\"", ""),
            source.replacen("item-height=30", "item-height=55", 1),
        ] {
            assert_eq!(
                feed_copied(&page, web).as_deref(),
                Some("virtual-lists-differ"),
                "{page}"
            );
        }
        assert_eq!(
            feed_copied(&together, web).as_deref(),
            Some("virtual-list-children-in-multiple-places")
        );
    }
}

#[test]
fn the_census_names_the_wrapper_that_forwards_virtual_rows() {
    let call =
        "      Feed():\n        for i in range(100) key=i:\n          text `${i}` height=30\n";
    let source = format!(
        r#"component App:
  view:
    column:
{}component Feed:
  slot
  view:
    Inner():
      children
component Inner:
  slot
  view:
    list height=90 virtualized=true estimated-item-height=30 listStyle="none":
      children
"#,
        call.repeat(4)
    );
    let sibling = source.replace(
        "    Inner():\n      children",
        "    column:\n      Other()\n      Inner():\n        children",
    );
    let unkept = sibling.clone() + "component Other:\n  view:\n    text \"Other\" role=\"group\"\n";
    let injected = sibling.replace(
        "component App:",
        "component App:\n  provide:\n    label = \"Hi\"",
    ) + "component Other:\n  inject:\n    label: string\n  view:\n    text label\n";
    for web in [true, false] {
        assert_eq!(
            feed_copied(&source, web).as_deref(),
            Some("virtual-list-forwarded-children")
        );
        for page in [&unkept, &injected] {
            assert_eq!(feed_copied(page, web).as_deref(), Some("nested-dag-pruned"));
        }
    }
}
