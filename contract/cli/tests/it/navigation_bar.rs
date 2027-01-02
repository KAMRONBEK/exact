//! LLP 1115.000 D5.2: no navigation bar is something a route says.
//! `navigationBar` is a route's prop, `"none"` or `"auto"`; a literal with
//! any other word is refused, and so is the attribute anywhere but on a
//! route, where no host would read it.

use crate::exact_runner::{DataError, DataSource, Kernel, Runner};
use exact_kernel_style::PropId;
use exact_plan::Value;

struct NoData;

impl DataSource for NoData {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
}

/// A stack of two routes; `root`, `route` and `inner` are attributes of the
/// navigation root, of each route and of a box inside each.
fn stack(root: &str, route: &str, inner: &str) -> String {
    format!(
        "routes nav\n  home \"/\"\n    viewer \"/viewer\"\ncomponent App\n  view\n    main navigationKey=`${{top(nav).id}}` {root}\n      for e in stack(nav) key=e.id\n        column navigationKey=`${{e.id}}` testId=`route-${{e.name}}` position=\"absolute\" inset=0 {route}\n          column {inner}\n            text e.name\n"
    )
}

#[test]
fn a_route_says_it_has_no_bar_and_the_word_reaches_the_host() {
    let src = stack(
        "",
        "navigationBar=(e.name == \"viewer\" ? \"none\" : \"auto\")",
        "",
    );
    let plan = contract::bake(contract::compile(&src).unwrap(), NoData).unwrap();
    let r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/viewer",
    )
    .unwrap();
    let bar = |id: &str| {
        let k = r.kernel();
        k.node_by_key(k.find_by_test_id(id)[0])
            .unwrap()
            .props
            .str(PropId::NavigationBar)
            .map(str::to_string)
    };
    assert_eq!(bar("route-home").as_deref(), Some("auto"));
    assert_eq!(bar("route-viewer").as_deref(), Some("none"));
    // A literal on every route, and none at all (the default).
    for word in ["none", "auto", "transparent", "clear", "opaque"] {
        contract::compile(&stack("", &format!("navigationBar=\"{word}\""), ""))
            .unwrap_or_else(|e| panic!("{word}: {e}"));
    }
    contract::compile(&stack("", "", "")).unwrap();
}

#[test]
fn a_literal_outside_none_and_auto_is_refused() {
    for value in ["hidden", "false", "", "None", "none auto"] {
        let error =
            contract::compile(&stack("", &format!("navigationBar=\"{value}\""), "")).unwrap_err();
        assert_eq!(error.id, "lower-attr-value", "{value:?}: {error}");
        assert!(
            error.message.contains("`navigationBar` takes \"none\"")
                && error.message.contains("\"auto\""),
            "{value:?}: {error}"
        );
    }
}

#[test]
fn off_a_route_the_attribute_is_refused_naming_where_it_belongs() {
    // On the navigation root (a guess at "no bars in this app") and on a box
    // inside a screen, no host reads it: the screen would keep its bar.
    for (root, inner, on) in [
        ("navigationBar=\"none\"", "", "the navigation root"),
        (
            "",
            "navigationBar=\"none\"",
            "an element with no `navigationKey`",
        ),
    ] {
        let error = contract::compile(&stack(root, "", inner)).unwrap_err();
        assert_eq!(error.id, "lower-route-bar", "{error}");
        assert!(
            error.message.contains(on) && error.message.contains("belongs to a route"),
            "{error}"
        );
        assert_eq!(
            error.span.line,
            if inner.is_empty() { 6 } else { 9 },
            "{error}"
        );
    }
    // With no navigation root at all it is as misplaced.
    let error = contract::compile("component App\n  view\n    column navigationBar=\"none\"\n")
        .unwrap_err();
    assert_eq!(error.id, "lower-route-bar", "{error}");
}

/// A button that presses nothing and opens no popover is no item of the iOS bar and is
/// hidden with the header: the warning says so and names a readout's `role="status"`.
#[test]
fn a_header_button_that_presses_nothing_is_named() {
    let header = "header\n            text \"Log\" role=\"heading\" aria-level=2\n            button aria-label=\"Clock\"\n              text \"● Clock\"";
    let src = stack("", "", "").replace("column \n", &format!("{header}\n          column\n"));
    let (result, warnings) = contract::compile_warned(&src);
    result.unwrap();
    let ids: Vec<_> = warnings
        .iter()
        .map(|w| (w.id.as_str(), w.span.line))
        .collect();
    assert_eq!(ids, [("lower-header-unplaced", 11)], "{src}");
    let says = &warnings[0].message;
    assert!(
        says.starts_with(
            "a `button` that presses nothing in this route's `header` is not shown on iOS"
        ),
        "{says}"
    );
    assert!(says.contains("give it `role=\"status\"`"), "{says}");
    assert!(
        says.contains("say `navigationBar=\"none\"` on the route's element and draw the row yourself (`contract vocab chat-header`"),
        "{says}"
    );
    // A disabled one is UIKit's disabled bar item, shown dimmed: no warning.
    let disabled = src.replace("button aria-label", "button disabled=true aria-label");
    let (result, warnings) = contract::compile_warned(&disabled);
    result.unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    // One that says it is not disabled is still no item.
    let enabled = src.replace("button aria-label", "button disabled=false aria-label");
    let (result, warnings) = contract::compile_warned(&enabled);
    result.unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
}

/// A symbol image in the heading's own flex row is drawn in the iOS title,
/// before or after its text (`HeaderTitle`): no warning names it. One in a
/// column, a picture, or one beside a text the title does not take is.
#[test]
fn a_symbol_beside_the_heading_in_its_row_is_the_titles() {
    let header = |row: &str, image: &str, extra: &str| {
        format!("header display=\"flex\" align-items=\"center\"\n            {row}\n              image \"{image}\"\n              text \"Detail\" role=\"heading\" aria-level=2{extra}")
    };
    let unplaced = |header: String| {
        let src = stack("", "", "").replace("column \n", &format!("{header}\n          column\n"));
        let (result, warnings) = contract::compile_warned(&src);
        result.unwrap();
        warnings
            .iter()
            .filter(|w| w.id == "lower-header-unplaced")
            .map(|w| w.span.line)
            .collect::<Vec<_>>()
    };
    assert!(unplaced(header("row align-items=\"center\" gap=6", "symbol:add", "")).is_empty());
    assert!(unplaced(header("box display=\"flex\"", "symbol:add", "")).is_empty());
    assert_eq!(unplaced(header("column", "symbol:add", "")), [11]);
    assert_eq!(unplaced(header("row", "photo.png", "")), [11]);
    let mark = header("row", "assets/mark.png", "").replace(".png\"", ".png\" alt=\"\"");
    assert!(unplaced(mark.clone()).is_empty());
    assert_eq!(unplaced(mark.replace("alt=\"\"", "alt=\"Profile\"")), [11]);
    assert_eq!(unplaced(mark.replace("aria-level=2", "aria-level=1")), [11]);
    for attr in ["row", "alt=\"\"", "aria-level=2"] {
        assert!(unplaced(mark.replace(attr, &format!("{attr} display=\"none\""))).is_empty());
    }
    let pair = "  row\n    image \"assets/mark.png\" alt=\"\"\n    h2 \"Library\"";
    let styled = |style: &str, header: &str| {
        let src = format!("style Title\n  {style}\n{}", route(header));
        let (result, warnings) = contract::compile_warned(&src);
        result.unwrap();
        warnings.iter().any(|w| w.id == "lower-header-unplaced")
    };
    assert!(styled(
        "text-align=\"start\"",
        &format!("{pair} class=Title")
    ));
    let hidden = pair.replace("row", "row class=Title");
    assert!(!styled("display=\"none\"", &format!("{hidden}\n{pair}")));
    let beside = "\n              text \"draft\"";
    assert_eq!(
        unplaced(header("row", "symbol:add", beside)),
        [11],
        "a text in the row is the subtitle"
    );
}

fn route(header: &str) -> String {
    let header: String = header.lines().map(|l| format!("          {l}\n")).collect();
    format!("routes nav\n  home \"/\"\ncomponent App\n  state n = 0\n  action go\n    n = n + 1\n  view\n    main navigationKey=`${{top(nav).id}}` width=\"100%\" height=\"100%\"\n      for e in stack(nav) key=e.id\n        column navigationKey=`${{e.id}}` position=\"absolute\" inset=0\n          header\n{header}          scroll flex=1\n            text \"body\"\n")
}

#[test]
fn a_scope_selector_belongs_to_its_header_search() {
    let app = route(
        r#"  h2 "Find"
  input type="search" id="q" aria-label="Search"
  select value="all" change=choose aria-controls="q" aria-label="Scope" toolbarPlacement="search"
    option "All" value="all""#,
    )
    .replace(
        "  action go",
        "  action choose(value: string)\n    n = n + 1\n  action go",
    );
    assert_eq!(crate::warnings::warned(&app), []);
}

#[test]
fn a_hidden_measurement_box_leaves_the_button_and_subtitle_in_the_bar() {
    let spacer = "  column visibility=\"hidden\"\n    text \"Space\"";
    for header in [
        format!("{spacer}\n  button \"Add\" press=go"),
        format!("  h2 \"Title\"\n{spacer}\n  text \"Subtitle\""),
    ] {
        assert_eq!(crate::warnings::warned(&route(&header)), [], "{header}");
    }
}

#[test]
fn a_header_skips_undisplayed_items_and_subtitles_after_resolving_styles() {
    for (attr, shown) in [
        ("class=Off", false),
        (r#"display="none""#, false),
        (r#"class=Off display="block""#, true),
    ] {
        let warnings = |header: &str| {
            let app = format!("style Off\n  display=\"none\"\n{}", route(header));
            crate::warnings::warned(&app)
        };
        for item in [
            format!("text \"Next\" href=\"/\" {attr}"),
            format!("row {attr}\n    button \"Add\" press=go"),
        ] {
            let header = format!("  text \"Space\" visibility=\"hidden\"\n  {item}");
            let expected = (!shown).then(|| ("lower-header-no-bar".to_owned(), 13));
            assert_eq!(warnings(&header), expected.as_slice(), "{header}");
        }
        let header = format!("  h2 \"Build\"\n  text \"Space\" visibility=\"hidden\"\n  text \"Unavailable\" {attr}\n  text \"Running\"");
        let expected = shown.then(|| ("lower-header-unplaced".to_owned(), 17));
        assert_eq!(warnings(&header), expected.as_slice(), "{header}");
    }
}

#[test]
fn a_role_on_grouped_text_leaves_the_plain_subtitle_for_the_bar() {
    for (attr, line) in [
        (r#"role="alert""#, Some(13)),
        (r#"role="link""#, None),
        (r#"role="link" href="""#, None),
        (r#"href="/""#, None),
        (r#"href="""#, Some(16)),
        (r#"href=(n == 1 ? "/" : "")"#, None),
        (r#"role="status""#, None),
        ("", Some(16)),
    ] {
        let header = format!("  text \"Build\" role=\"heading\"\n  column\n    text \"Space\" visibility=\"hidden\"\n    text \"Notice\" {attr}\n  text \"Running\"");
        let expected: Vec<_> = line
            .into_iter()
            .map(|line| ("lower-header-unplaced".to_string(), line))
            .collect();
        assert_eq!(
            crate::warnings::warned(&route(&header)),
            expected,
            "{header}"
        );
    }
}

#[test]
fn a_linked_row_keeps_its_text_out_of_the_subtitle() {
    for (attr, line) in [
        (r#"href="/""#, None),
        (r#"role="link""#, None),
        (r#"href="""#, Some(16)),
        (r#"href=(n == 1 ? "/" : "")"#, None),
    ] {
        let header = format!("  h2 \"Build\"\n  row {attr}\n    text \"Space\" visibility=\"hidden\"\n    text \"Details\"\n  text \"Running\"");
        let expected: Vec<_> = line
            .into_iter()
            .map(|n| ("lower-header-unplaced".to_owned(), n))
            .collect();
        assert_eq!(
            crate::warnings::warned(&route(&header)),
            expected,
            "{header}"
        );
        for (space, line) in [("", 15), ("    text \"Space\" visibility=\"hidden\"\n", 16)] {
            let heading = format!(
                "  row {attr}\n{space}    h2 \"Build\"\n  text \"Running\"\n  text \"Extra\""
            );
            assert_eq!(
                crate::warnings::warned(&route(&heading)),
                [("lower-header-unplaced".to_string(), line)],
                "{heading}"
            );
        }
    }
}

#[test]
fn an_untitled_bar_keeps_actions_inside_or_beside_a_painted_box() {
    for paint in ["class=Painted", r#"background-color="-exact-system-blue""#] {
        for (extra, no_bar) in [
            ("", false),
            ("    text \"Space\" visibility=\"hidden\"\n", false),
            (
                "    column\n      text \"Space\" visibility=\"hidden\"\n",
                false,
            ),
            ("    text \"Notice\"\n", true),
        ] {
            let expected: Vec<_> = no_bar
                .then(|| ("lower-header-no-bar".to_owned(), 13))
                .into_iter()
                .collect();
            for header in [
                format!("  row {paint}\n{extra}    button \"Add\" press=go"),
                format!("  view {paint} height=1\n{extra}  button \"Add\" press=go"),
            ] {
                let app = format!(
                    "style Painted\n  background-color=\"-exact-system-blue\"\n{}",
                    route(&header)
                );
                assert_eq!(crate::warnings::warned(&app), expected, "{header}");
            }
        }
    }
}

#[test]
fn a_painted_group_of_hidden_labels_warns_at_its_outer_box() {
    let divider = "  text \"Build\" role=\"heading\"\n  view background-color=\"-exact-system-blue\" height=1";
    assert_eq!(crate::warnings::warned(&route(divider)), []);
    let gradient = r#"background-image="linear-gradient(#000, transparent)""#;
    for group in [
        "  column FILL\n    text \"Space\" visibility=\"hidden\"",
        "  column\n    view FILL\n      text \"Space\" visibility=\"hidden\"",
    ] {
        let header = format!("  text \"Build\" role=\"heading\"\n{group}");
        let source = |attr: &str| route(&header.replace("FILL", attr));
        let named = |style: &str, attr: &str| format!("style Gap\n  {style}\n{}", source(attr));
        for paint in [r#"background-color="-exact-system-blue""#, gradient] {
            for (app, line) in [(source(paint), 13), (named(paint, "class=Gap"), 15)] {
                assert_eq!(
                    crate::warnings::warned(&app),
                    [("lower-header-unplaced".to_string(), line)],
                    "{app}"
                );
            }
        }
        for app in [
            named("height=24", "class=Gap"),
            source(r#"background-image="none""#),
            source(r#"background-image="NONE""#),
            named(gradient, r#"class=Gap background-image="none""#),
        ] {
            assert_eq!(crate::warnings::warned(&app), [], "{app}");
        }
        let choice = source("class=(n == 0 ? Painted : Gap)");
        let app = format!("style Painted\n  {gradient}\nstyle Gap\n  height=24\n{choice}");
        assert_eq!(
            crate::warnings::warned(&app),
            [("lower-header-unplaced".to_string(), 17)],
            "{app}"
        );
    }
}

#[test]
fn a_header_of_buttons_alone_is_the_bar_and_one_with_a_text_is_named() {
    let with_button = |before: &str| {
        format!("{before}  button press=go aria-label=\"Add\"\n    image \"symbol:add\"")
    };
    for header in [
        &with_button(""),
        &with_button("  text \"Space\" visibility=\"hidden\"\n"),
        &with_button("  column\n    text \"Space\" visibility=\"hidden\"\n"),
        "  text \"Build\" role=\"heading\"\n  text \"Space\" visibility=\"hidden\"\n  text \"Running\"",
        "  row\n    button press=go aria-label=\"Add\"\n      image \"symbol:add\"\n  view flex=1\n  text \"Live\" role=\"status\"",
    ] {
        assert_eq!(crate::warnings::warned(&route(header)), [], "{header}");
    }
    for spacer in [
        "  text \"Space\" visibility=\"hidden\"\n    text \"Visible\"\n",
        "  text \"Space\" visibility=\"hidden\" tabindex=0\n",
    ] {
        assert_eq!(
            crate::warnings::warned(&route(&with_button(spacer))),
            [("lower-header-no-bar".to_string(), 11)],
            "{spacer}"
        );
    }
    for (style, own) in [
        ("height=24", " visibility=\"hidden\""),
        ("visibility=\"hidden\"", ""),
        ("visibility=\"hidden\"", " visibility=\"hidden\""),
        ("visibility=\"visible\"", " visibility=\"hidden\""),
    ] {
        let gap = format!("  text \"Space\" class=Gap{own}\n");
        for header in [
            with_button(&gap),
            format!("  text \"Build\" role=\"heading\"\n{gap}  text \"Running\""),
        ] {
            let source = format!("style Gap\n  {style}\n{}", route(&header));
            assert_eq!(crate::warnings::warned(&source), [], "{source}");
        }
    }
    let gap = "  text \"Space\" class=(n == 0 ? Gap : Small) visibility=\"hidden\"\n";
    for (header, warning, line) in [
        (with_button(gap), "lower-header-no-bar", 16),
        (
            format!("  text \"Build\" role=\"heading\"\n{gap}  text \"Running\""),
            "lower-header-unplaced",
            19,
        ),
    ] {
        let source = |small: &str| {
            format!(
                "style Gap\n  height=24\nstyle Small\n  {small}\n{}",
                route(&header)
            )
        };
        for small in ["height=16", "visibility=\"visible\""] {
            assert_eq!(crate::warnings::warned(&source(small)), [], "{header}");
        }
        assert_eq!(
            crate::warnings::warned(&source(":disabled\n    opacity=0.5")),
            [(warning.to_owned(), line)],
            "{header}"
        );
    }
    for state in ["disabled", "active"] {
        let label = "  text \"Space\" visibility=\"hidden\"";
        let direct = with_button(&format!("{label}\n    :{state}\n      opacity=0.5\n"));
        let named = with_button(&format!("{label} class=Gap\n"));
        for src in [
            route(&direct),
            format!("style Gap\n  :{state}\n    opacity=0.5\n{}", route(&named)),
        ] {
            let warnings = crate::warnings::warned(&src);
            assert_eq!(
                warnings.iter().any(|(id, _)| id == "lower-header-no-bar"),
                state == "disabled",
                "{src}\n{warnings:?}"
            );
        }
    }
    let named = route(&with_button("  text \"Visible\" class=Gap\n"));
    assert_eq!(
        crate::warnings::warned(&format!("style Gap\n  height=24\n{named}")),
        [("lower-header-no-bar".to_string(), 13)]
    );
    let grouped = "  text \"Build\" role=\"heading\"\n  column\n    text \"Space\" visibility=\"hidden\"\n    text \"Running\"";
    assert_eq!(crate::warnings::warned(&route(grouped)), []);
    let extra = format!("{grouped}\n  text \"Extra\"");
    assert_eq!(
        crate::warnings::warned(&route(&extra)),
        [("lower-header-unplaced".to_string(), 16)]
    );
    let nested = "  column\n    view\n      text \"Space\" visibility=\"hidden\"\n";
    assert_eq!(crate::warnings::warned(&route(&with_button(nested))), []);
    let src = route(&with_button("  text \"Inbox\"\n"));
    let visible = route(&with_button("  column\n    text \"Inbox\"\n"));
    for text in [&src, &visible] {
        assert_eq!(
            crate::warnings::warned(text),
            [("lower-header-no-bar".to_string(), 11)]
        );
    }
    let (_, warnings) = contract::compile_warned(&src);
    let m = &warnings[0].message;
    assert!(
        m.contains("holds no heading, and this text in it is not a bar item")
            && m.contains("one `text role=\"heading\"`")
            && m.contains("a header of buttons alone is the bar"),
        "{m}"
    );
    // A heading is the heading the kernel's bar reads: one is the title, the
    // text after it its subtitle, and two are two headings.
    let heading = "  text \"Inbox\" role=\"heading\"\n";
    let subtitle = format!("{heading}  text \"3 unread\"\n");
    assert_eq!(crate::warnings::warned(&route(&subtitle)), []);
    let (_, warnings) = contract::compile_warned(&route(&heading.repeat(2)));
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].message.contains("holds 2 headings"),
        "{}",
        warnings[0].message
    );
}

/// Two screens that share `Bar`, whose header requires the navigation bar.
fn bars(screen: &str, header: &str) -> String {
    format!(
        "routes nav:\n  home \"/\" Home\n    viewer \"/viewer\" Viewer\n\ncomponent App:\n  view:\n    main:\n      outlet\n\ncomponent Home:\n  view:\n    column:\n      Bar(title=\"Home\")\n      text \"Body\"\n\ncomponent Viewer:\n  state on = false\n  action flip:\n    on = !on\n  view:\n    {screen}\n\ncomponent Bar(title: string):\n  state on = false\n  action flip:\n    on = !on\n  view:\n    {header}\n"
    )
}

const OFF: &str = "style Off:\n  display=\"none\"\n\n";

/// A shared header states once that it is the bar, and each screen that holds it is checked.
#[test]
fn a_header_can_require_the_navigation_bar() {
    let screen = "column:\n      Bar(title=\"Viewer\")\n      text \"Body\"";
    let header = "header requires=\"navigation-bar\":\n      text title role=\"heading\"\n      if on:\n        button \"Done\" press=flip";
    let compile = |screen: &str, header: &str| contract::compile(&bars(screen, header));
    let required = compile(screen, header).unwrap();
    let free = compile(screen, &header.replace(" requires=\"navigation-bar\"", "")).unwrap();
    assert_eq!(required.encode(), free.encode());
    let only_items = "header requires=\"navigation-bar\":\n      button title press=flip";
    compile(screen, only_items).unwrap();
    let chosen = "column:\n      let off = \"Off\"\n      if on:\n        Bar(title=\"On\")\n      else:\n        Bar(title=off)\n      text \"Body\"";
    compile(chosen, header).unwrap();

    for (screen, at, why) in [
        (
            "column:\n      let title = \"Viewer\"\n      view height=8\n      Bar(title=title)",
            "view height=8",
            "`view` comes before it",
        ),
        (
            "column:\n      column:\n        Bar(title=\"Viewer\")",
            "column:\n        Bar",
            "`column` is around it",
        ),
        (
            "column:\n      if on:\n        text \"Loading\"\n      Bar(title=\"Viewer\")",
            "if on:\n        text",
            "a condition or a loop comes before it",
        ),
    ] {
        let source = bars(screen, header);
        let error = contract::compile(&source).unwrap_err();
        assert_eq!(error.id, "lower-route-bar", "{screen}: {error}");
        assert!(error.message.contains(why), "{screen}: {error}");
        let line = source[..source.find(at).unwrap()].matches('\n').count() + 1;
        assert_eq!(error.span.line as usize, line, "{screen}: {error}");
    }
    // A route that says `navigationBar` is one of an authored stack.
    let first = "          header requires=\"navigation-bar\"\n            text \"Title\" role=\"heading\"\n          column\n";
    for (bar, why) in [
        ("navigationBar=\"transparent\"", ""),
        ("navigationBar=\"none\"", "`navigationBar=\"none\"`"),
        (
            "navigationBar=(e.name == \"viewer\" ? \"none\" : \"auto\")",
            "while the app runs",
        ),
    ] {
        let source = stack("", bar, "").replace("          column \n", first);
        match contract::compile(&source) {
            Ok(_) => assert_eq!(why, "", "{bar}"),
            Err(error) => assert!(
                !why.is_empty() && error.message.contains(why),
                "{bar}: {error}"
            ),
        }
    }
    let chrome = bars(screen, header)
        .replace("main:", "main navigationKey=`${top(nav).id}`:")
        .replace("Viewer:\n", "Viewer:\n  chrome:\n    bar = \"none\"\n");
    let error = contract::compile(&chrome).unwrap_err();
    assert!(error.message.contains("`navigationBar="), "{error}");
    let wrapped = bars(screen, header).replace("      outlet", "      column:\n        outlet");
    let error = contract::compile(&wrapped).unwrap_err();
    assert!(error.message.contains("around the `outlet`"), "{error}");
    let named = "header requires=\"navigation-bar\":\n      let shown = title\n      match shown:\n        \"\":\n          text \"None\" role=\"heading\"\n        _:\n          text shown role=\"heading\"";
    compile(screen, named).unwrap();
    for (body, why) in [
        (
            "text title role=\"heading\" class=Off",
            "no `text role=\"heading\"`",
        ),
        ("button title disabled=on", "no `text role=\"heading\"`"),
        ("text title", "no `text role=\"heading\"`"),
        (
            "text title role=\"heading\"\n      text \"B\" role=\"heading\"",
            "2 headings",
        ),
        (
            "if on:\n        text title role=\"heading\"",
            "how many headings",
        ),
    ] {
        let header = format!("header requires=\"navigation-bar\":\n      {body}");
        let source = format!("{OFF}{}", bars(screen, &header));
        let error = contract::compile(&source).unwrap_err();
        assert_eq!(error.id, "lower-route-bar", "{body}: {error}");
        assert!(error.message.contains(why), "{body}: {error}");
    }
    for (from, to, why) in [
        ("navigation-bar", "value-row", "takes `\"navigation-bar\"`"),
        (
            "navigation-bar\"",
            "navigation-bar\" appearance=\"none\"",
            "`appearance`",
        ),
        (
            "navigation-bar\"",
            "navigation-bar\" class=Off",
            "`appearance`",
        ),
        (
            "navigation-bar\"",
            "navigation-bar\" popover=\"auto\"",
            "hidden",
        ),
    ] {
        let source = format!("{OFF}{}", bars(screen, &header.replace(from, to)));
        let error = contract::compile(&source).unwrap_err();
        assert!(error.message.contains(why), "{to}: {error}");
    }
    let unrouted =
        bars(screen, header).replace("      outlet", "      Bar(title=\"Home\")\n      outlet");
    let error = contract::compile(&unrouted).unwrap_err();
    assert!(error.message.contains("no route holds it"), "{error}");
    // Without `routes` a release build links no bar, whatever the keys say.
    for view in [
        "header requires=\"navigation-bar\":\n      text \"A\" role=\"heading\"\n",
        "main navigationKey=\"home\":\n      column navigationKey=\"home\":\n        header requires=\"navigation-bar\":\n          text \"A\" role=\"heading\"\n",
    ] {
        let error = contract::compile(&format!("component App:\n  view:\n    {view}")).unwrap_err();
        assert!(error.message.contains("declares no `routes`"), "{error}");
    }
}

const TOOLS: &str = "          row role=\"toolbar\" toolbarPlacement=\"bottom\" aria-label=\"Actions\"\n            button \"Delete\" press=go\n";
const DIALOG: &str =
    "          dialog aria-label=\"Delete draft?\"\n            text \"Confirm\"\n";

fn toolbar_warnings(source: &str, host: &str) -> Vec<contract::CompileError> {
    let report = contract::CompileSession::new().check_path_source_for_target(
        std::path::Path::new("app.contract"),
        source,
        Some(host),
    );
    assert!(report.ok, "{source}\n{:?}", report.diagnostics);
    report
        .diagnostics
        .into_iter()
        .map(|d| d.error)
        .filter(|w| w.id == "lower-toolbar-order")
        .collect()
}

#[test]
fn a_bottom_toolbar_needs_to_end_the_route() {
    let page = route("  h1 \"Edit\"");
    let footer = "          text \"Footer\"\n";
    let unkeyed = page.replace("navigationKey=`${top(nav).id}`", "navigationBack=\"back\"");
    let source = format!("{unkeyed}{TOOLS}{DIALOG}");
    let warnings = toolbar_warnings(&source, "ios");
    assert_eq!(warnings.len(), 1);
    assert_eq!(contract::warning_rank(&warnings[0]), 0);
    assert_eq!(warnings[0].span.line, page.lines().count() as u32 + 1);
    assert!(warnings[0].message.contains("Move the `dialog` above"));
    for host in ["android", "macos", "web"] {
        assert!(toolbar_warnings(&source, host).is_empty(), "{host}");
    }
    for tail in [footer.to_owned(), format!("{DIALOG}{footer}")] {
        let warnings = toolbar_warnings(&format!("{page}{TOOLS}{tail}"), "ios");
        assert_eq!(warnings.len(), 1);
        assert!(!warnings[0].message.contains("dialog"));
    }
    assert!(toolbar_warnings(&format!("{page}{DIALOG}{TOOLS}"), "ios").is_empty());
    let choice = format!("          if n > 0\n  {footer}");
    assert!(toolbar_warnings(&format!("{page}{TOOLS}{choice}"), "ios").is_empty());
    for (tail, remedy) in [
        (DIALOG, "Move the dialogs above"),
        (&choice, "Move the `dialog` above"),
    ] {
        let warnings = toolbar_warnings(&format!("{source}{tail}"), "ios");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].message.contains(remedy), "{warnings:?}");
    }
}

#[test]
fn an_outlet_checks_only_the_screen_root() {
    let screen = r#"column:
      row role="toolbar" toolbarPlacement="bottom" aria-label="Actions":
        button "Delete" press=flip
      dialog aria-label="Delete draft?":
        text "Confirm""#;
    let app = |view| bars(view, "header:\n      h1 title");
    let warnings = toolbar_warnings(&app(screen), "ios");
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].message.contains("Move the `dialog` above"));
    let nested = format!("column:\n      {}", screen.replace('\n', "\n  "));
    assert!(toolbar_warnings(&app(&nested), "ios").is_empty());
}

#[test]
fn hiding_the_navigation_bar_keeps_the_bottom_toolbar() {
    let page = route("  h1 \"Edit\"").replace("inset=0", "inset=0 navigationBar=\"none\"");
    assert_eq!(
        toolbar_warnings(&format!("{page}{TOOLS}{DIALOG}"), "ios").len(),
        1
    );
}

#[test]
fn a_navigation_root_can_sit_inside_a_wrapper() {
    let source = r#"routes nav:
  home "/"
component App:
  view:
    column:
      main navigationBack="back":
        for e in stack(nav) key=e.id:
          column navigationKey=`${e.id}`:
            row role="toolbar" toolbarPlacement="bottom" aria-label="Actions":
              button "Delete" commandfor="ask" command="show-modal"
            dialog id="ask" aria-label="Delete draft?":
              button "Cancel" commandfor="ask" command="close"
"#;
    assert_eq!(toolbar_warnings(source, "ios").len(), 1);
}

#[test]
fn a_hidden_or_authored_toolbar_needs_no_reordering() {
    let page = route("  h1 \"Edit\"");
    let tools = TOOLS.replace("row ", "row class=Off ");
    for name in ["display", "appearance"] {
        let source = format!("style Off\n  {name}=\"none\"\n{page}{tools}{DIALOG}");
        assert!(toolbar_warnings(&source, "ios").is_empty(), "{name}");
    }
    let visible = tools.replace("class=Off", "class=Off display=\"flex\"");
    assert_eq!(
        toolbar_warnings(&format!("{OFF}{page}{visible}{DIALOG}"), "ios").len(),
        1
    );
}

#[test]
fn let_and_style_blocks_keep_the_toolbar_and_dialog_as_siblings() {
    let page = route("  h1 \"Edit\"");
    let local = "          let label = \"Delete\"\n";
    let tools = TOOLS.replace("\"Delete\"", "label");
    let styled = "          with style(color=\"red\"):\n            dialog aria-label=\"Delete draft?\":\n              text \"Confirm\"\n";
    for body in [
        format!("{local}{tools}{DIALOG}"),
        format!("{TOOLS}{styled}"),
    ] {
        let warnings = toolbar_warnings(&format!("{page}{body}"), "ios");
        assert_eq!(warnings.len(), 1, "{body}");
        assert!(warnings[0].message.contains("Move the `dialog` above"));
    }
}

#[test]
fn a_header_places_a_select_but_keeps_groups_in_the_page() {
    let header = r#"header:
            h2 "Style"
            row role="group":
              select value="system" aria-label="Appearance":
                option "System" value="system""#;
    let src = stack("", "", "").replace("column \n", &format!("{header}\n          column\n"));
    let check = |s: &str| {
        let (result, warnings) = contract::compile_warned(s);
        result.unwrap();
        warnings
            .into_iter()
            .filter(|w| w.id.starts_with("lower-header-"))
            .collect::<Vec<_>>()
    };
    let warnings = check(&src);
    assert!(warnings.is_empty(), "{warnings:?}");
    let grouped = src.replace(
        "option ",
        "optgroup label=\"Modes\":\n                  option ",
    );
    let required =
        |s: &str| contract::compile(&s.replace("header:", r#"header requires="navigation-bar":"#));
    required(&src).unwrap();
    let group = r#"row role="group":"#;
    let matched = src.replace(
        r#"row role="group":
              select value="system" aria-label="Appearance":
                option "System" value="system""#,
        r#"match some(e.name):
              none:
                text "Other"
              some(name):
                select value="system" aria-label=name:
                  optgroup label="Modes":
                    option "System" value="system""#,
    );
    for app in [
        grouped.replace(group, r#"if e.name == "home":"#),
        grouped.replace(group, "for i in range(2) key=i:"),
        matched,
        grouped,
    ] {
        let warnings = check(&app);
        assert_eq!(warnings.len(), 1, "{app}");
        assert_eq!(warnings[0].id, "lower-header-no-bar");
        assert!(warnings[0].message.contains("optgroup") && warnings[0].message.contains("page"));
        assert!(required(&app).unwrap_err().message.contains("optgroup"));
    }
    let invalid = src.replace("select value", "select multiple=false value");
    let (result, warnings) = contract::compile_warned(&invalid);
    assert_eq!(result.unwrap_err().id, "lower-attr-value");
    assert!(!warnings.iter().any(|w| w.id == "lower-header-no-bar"));
}

#[test]
fn title_buttons_need_an_inline_heading() {
    for level in ["aria-level=1", "aria-level=2", "aria-level=3", ""] {
        let app = route(&format!(
            r#"  row role="group" align-items="center"
    button "Previous" press=go
    text "Today" role="heading" {level}
    button "Next" press=go"#
        ));
        let warnings = crate::warnings::warned(&app);
        assert_eq!(
            warnings.iter().any(|(id, _)| id == "lower-header-unplaced"),
            !matches!(level, "" | "aria-level=2"),
            "{warnings:?}"
        );
    }
}

#[test]
fn a_button_that_hides_a_popover_opens_nothing_in_any_case_of_letters() {
    let unplaced = |action: &str| {
        let app = route(&format!(
            "  row role=\"group\"\n    h3 \"Today\"\n    button \"Menu\" popovertarget=\"more\" popovertargetaction=\"{action}\""
        )) + "          column popover=\"auto\" id=\"more\"\n            text \"More\"\n";
        let warnings = crate::warnings::warned(&app);
        warnings.iter().any(|(id, _)| id == "lower-header-unplaced")
    };
    let [show, hide] = ["show", "hide"].map(unplaced);
    assert_ne!(show, hide);
    assert_eq!(["Show", "Hide", "HIDE"].map(unplaced), [show, hide, hide]);
}

#[test]
fn only_title_buttons_need_level_two() {
    for child in [
        r#"button "Menu" popovertarget="more""#,
        r#"button "Menu" press=go contextPopover="more""#,
        r#"text "Subtitle""#,
    ] {
        let app = route(&format!("  row role=\"group\"\n    h3 \"Today\"\n    button \"Next\" press=go\n    {child}"))
            + "          column popover=\"auto\" role=\"menu\" id=\"more\"\n            button \"Later\" press=go popovertarget=\"more\" popovertargetaction=\"hide\"\n";
        let warnings = crate::warnings::warned(&app);
        assert!(
            !warnings.iter().any(|(id, _)| id == "lower-header-unplaced"),
            "{child}: {warnings:?}"
        );
    }
    let app = route("  row role=\"group\"\n    h3 \"Today\"\n    button \"Next\" press=go");
    let (_, warnings) = contract::compile_warned(&app);
    assert!(warnings
        .iter()
        .any(|w| w.id == "lower-header-unplaced" && !w.message.contains("large title")));
}
