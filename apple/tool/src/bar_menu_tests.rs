use super::*;

const BAR_MENU: &str = r#"routes nav:
  home "/"
component App:
  state checked = false
  action toggle:
    checked = !checked
  view:
    main:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header:
            h2 "Page"
            row role="group":
              button popovertarget="choices" testId="open":
                text "Collections"
          column id="choices" popover="auto" role="menu" testId="menu":
            for i in ["Lake", "City"] key=i:
              button role="menuitemcheckbox" aria-checked=checked press=toggle popovertarget="choices" popovertargetaction="hide" testId=i:
                text i
"#;

fn call_orders(mut plan: Plan) -> impl Iterator<Item = (bool, Plan)> {
    [false, true].into_iter().map(move |reversed| {
        if reversed {
            plan.component_uses.reverse();
            for frame in &mut plan.component_use_frames {
                frame.use_id.0 = plan.component_uses.len() as u32 - 1 - frame.use_id.0;
            }
        }
        (reversed, Plan::decode(&plan.encode()).unwrap())
    })
}

#[test]
fn bar_menu_checks_the_header_of_a_route_shared_by_two_parents() {
    // The compiler inlines routes. A decoded plan can share one route
    // between an outer panel's fill and a second, direct caller.
    let source = BAR_MENU
        .replace(
            "for e in stack(nav) key=e.id:",
            "column:\n        Panel():\n          Screen()\n      column:\n        Screen()\n      if checked:",
        )
        .replace("`${e.id}`", "\"page\"")
        .replace(
            "button popovertarget=",
            "Panel()\n              button popovertarget=",
        )
        + "\ncomponent Screen:\n  slot\n  view:\n    column:\n      children\ncomponent Panel:\n  slot\n  view:\n    column:\n      children\n";
    for nested in [false, true] {
        let fixture = if nested {
            source.replacen("Screen()", "Screen():\n            Screen()", 1)
        } else {
            source.clone()
        };
        let (dir, mut plan) = compile_ios_plan(&fixture);
        let route = plan
            .nodes
            .iter()
            .find(|n| last_prop(&plan, n, PropId::Popover).is_some())
            .unwrap()
            .parent
            .unwrap();
        let header = plan
            .nodes
            .iter()
            .position(|n| n.parent == Some(route) && n.order == 0)
            .unwrap();
        let header = NodesId(header as u32);
        let arm = plan.node(route).arm.unwrap();
        let panel = plan
            .component_uses
            .iter()
            .find(|u| u.arm == Some(arm))
            .unwrap()
            .def;
        let screen = plan
            .component_uses
            .iter()
            .find(|u| u.def != panel)
            .unwrap()
            .def;
        // Keep the old body in a component region so it cannot mount as a conditional.
        plan.component_defs.push(plan.component_def(screen).clone());
        plan.component_defs[screen.0 as usize].arm = arm;
        let region = plan.arm(arm).region;
        plan.regions[region.0 as usize].parent = None;
        let slot = plan
            .component_slots
            .iter_mut()
            .find(|s| s.def == screen)
            .unwrap();
        slot.parent = Some(header);
        slot.arm = Some(arm);
        for (_, wire) in call_orders(plan) {
            let mut parents = BTreeSet::new();
            let mut index = exact_core_plan::ComponentCache::default();
            let mounts = exact_core_plan::Mounts::<{ u32::MAX }>::new(&wire, &mut index);
            mounts.visit_child_sites(|child, parent, _| {
                if child == route {
                    parents.insert(parent);
                }
            });
            assert_eq!(parents.len(), if nested { 3 } else { 2 });
            assert_eq!(parents.contains(&header), nested);
            let session = exact_core_link::boot(
                &wire,
                1,
                Default::default(),
                exact_core_plan::StyleColumn::Ios,
            )
            .unwrap();
            let reader = session.reader();
            assert_eq!(
                (0..reader.len())
                    .filter(|&i| reader.node_at(i).unwrap().text == "Collections")
                    .count(),
                parents.len()
            );
            let stamp = popovers::inspect(&wire, |_, _| false);
            assert_eq!(stamp.refused.is_empty(), !nested, "{:?}", stamp.refused);
            for origin in [false, true] {
                let admitted = admit_ios_plan(&wire, dir.path(), origin);
                if nested {
                    assert!(admitted
                        .unwrap_err()
                        .iter()
                        .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")));
                } else {
                    admitted.unwrap();
                }
            }
        }
    }
}

#[test]
fn an_inline_heading_alone_can_select_navigation_chrome() {
    let source = r#"routes nav:
  home "/"
component App:
  view:
    main:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header:
            h2 "Notes" text-align="start"
"#;
    let (dir, plan) = compile_ios_plan(source);
    assert!(!crate::selection::navigation_chrome(&plan));
    assert!(crate::selection::leading_titles(&plan));
    assert!(crate::selection::uikit_navigation_chrome(&plan));
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    let selects = |header: &str| {
        let fixture = source.replace("header:\n            h2", header);
        let (_, plan) = compile_ios_plan(&fixture);
        crate::selection::uikit_navigation_chrome(&plan)
    };
    assert!(selects(
        "head title=\"History\"\n          header:\n            h2"
    ));
    assert!(selects(
        "if e.name == \"home\":\n            header:\n              h2"
    ));
    let other = ["column", "dialog id=\"sheet\""]
        .map(|parent| selects(&format!("{parent}:\n            header:\n              h2")));
    assert_eq!(other, [false, false]);
    assert!(!selects("text \"Body\"\n          header:\n            h2"));
}

#[test]
fn a_header_selects_the_bar_of_each_page_that_uikit_presents() {
    let selects = |root: &str, page: &str, header: &str| {
        let header = header.replace('\n', "\n          ");
        let (_, plan) = compile_ios_plan(&format!(
            r#"routes nav:
  home "/"
component App:
  action close:
    nav = back(nav)
  view:
    main {root}
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}` {page}:
          {header}
          text "Body"
"#
        ));
        crate::selection::headers::presented(&plan)
    };
    let close = r#"header:
  button press=close aria-label="Close":
    image "symbol:close"
  h2 "Settings""#;
    let title = "header:\n  h1 \"Settings\"";
    let key = "navigationKey=`${top(nav).id}`:";
    let named = key.replace(':', " navigationBack=\"back\":");
    let sheet = "navigationPresentation=\"modal\" position=\"absolute\" inset=0";
    for header in [
        close,
        &close.replace("button", "button id=\"back\""),
        title,
        "header:\n  h2 \"Not Found\"",
        "if e.name == \"home\":\n  header:\n    h1 \"Settings\"",
    ] {
        for (root, page) in [(key, ""), (key, sheet), (&*named, ""), (&*named, sheet)] {
            assert!(selects(root, page, header), "{root} {page} {header}");
        }
    }
    // An author can give a page the test id of the page that Contract adds.
    for header in [close, "header:\n  h2 \"Not Found\""] {
        assert!(selects(key, "testId=\"not-found\"", header), "{header}");
    }
    let missing = "header:\n  h2 \"Missing\"\ncolumn:\n  h1 \"None\" testId=\"not-found-title\"";
    assert!(selects(key, "testId=\"not-found\"", missing));

    let shared = format!("{key}\n      header:\n        h1 \"Shared\"");
    for (root, header) in [
        // Without a navigation root, UIKit has no bar.
        (":", close),
        // UIKit presents the pages of a root, not the root.
        (&*shared, "text \"Above\""),
        // The page that Contract adds for an unknown address has a header too.
        (key, "text \"Above\""),
        (key, &format!("text \"Above\"\n{title}")),
        (key, "header appearance=\"none\":\n  h1 \"Settings\""),
    ] {
        assert!(!selects(root, "", header), "{root} {header}");
    }
}

#[test]
fn bar_menu_needs_a_local_target_and_actionable_rows() {
    let source = BAR_MENU;
    let (dir, plan) = compile_ios_plan(source);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    let entry = dir.path().join("app.contract");
    let compile = |source: &str| {
        contract::compile_path_source_mapped(&entry, source)
            .unwrap()
            .0
    };
    let history = source.replace("header:", "head title=\"History\"\n          header:");
    let conditional = source.replace(
        "h2 \"Page\"",
        "if checked:\n              head title=\"Checked\"\n            h2 \"Page\"",
    );
    let search = source.replace(
        "h2 \"Page\"",
        "h2 \"Page\"\n            if checked:\n              input type=\"search\" aria-label=\"Search\"",
    );
    let rich = source
        .replace("for i in", "hr\n            for i in")
        .replace(
            "text i",
            "image (checked ? \"symbol:heart\" : \"symbol:star\")\n                text i\n                text \"Details\"",
        );
    assert!(!crate::selection::leading_titles(&plan));
    let large = source.replace("h2 ", r#"h1 text-align="start" "#);
    assert!(!crate::selection::leading_titles(&compile(&large)));
    for (attr, selected) in [
        (r#""left""#, true),
        (r#"(checked ? "start" : "center")"#, true),
        (r#""right""#, false),
    ] {
        let fixture = source.replace("h2 ", &format!("h2 text-align={attr} "));
        assert_eq!(
            crate::selection::leading_titles(&compile(&fixture)),
            selected,
            "{attr}"
        );
    }
    let empty = source.split_once("for i in").unwrap().0.to_owned() + "hr\n";
    assert!(admit_ios_plan(&compile(&empty), dir.path(), false).is_err());
    for fixture in [history, conditional, search, rich] {
        let plan = compile(&fixture);
        admit_ios_plan(&plan, dir.path(), false).unwrap();
    }
    let radio = source.replace("menuitemcheckbox", "menuitemradio");
    let plan = compile(&radio);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    for invalid in [
        radio.replace("aria-checked=checked ", ""),
        radio.replace(
            "role=\"menu\"",
            "role=\"group\" position-area=\"right span-bottom\"",
        ),
        radio.replace("action=\"hide\"", "action=\"show\""),
    ] {
        let plan = compile(&invalid);
        assert!(admit_ios_plan(&plan, dir.path(), false).is_err());
    }
    for (from, to) in [
        ("popover=\"auto\"", "popover=\"manual\""),
        ("press=toggle ", ""),
        (
            "popovertarget=\"choices\" testId",
            "popovertarget=\"other\" testId",
        ),
        ("action=\"hide\"", "action=\"show\""),
        ("header:", "column:"),
        ("h2 \"Page\"", "h2 \"Page\"\n            h2 \"More\" display=(checked ? \"flex\" : \"none\")"),
        ("h2 \"Page\"", "for name in [\"Lake\", \"City\"] key=name:\n              h2 name"),
        ("h2 \"Page\"", "h2 \"Page\"\n            h2 \"Second\""),
        ("main:", "main:\n      column contextmenu=toggle contextPopover=\"choices\":\n        text \"Context\""),
        ("navigationKey=", "navigationBar=\"none\" navigationKey="),
        ("header:", "header display=\"none\":"),
        (
            "button popovertarget=",
            "button press=toggle popovertarget=",
        ),
        ("text i", "text i\n                text i\n                text i"),
    ] {
        let plan = compile(&source.replace(from, to));
        assert!(
            admit_ios_plan(&plan, dir.path(), false).is_err(),
            "{from} -> {to}"
        );
    }
}

#[test]
fn bar_menu_checks_retained_spacers_and_slot_fills() {
    let source = BAR_MENU;
    let (dir, _) = compile_ios_plan(source);
    let entry = dir.path().join("app.contract");
    let compile = |source: &str| {
        contract::compile_path_source_mapped(&entry, source)
            .unwrap()
            .0
    };
    let untitled = source.replace(
        r#"role="menu" testId"#,
        r#"role="menu" position-area="right span-bottom" testId"#,
    );
    let header = |spacer: &str| untitled.replace(r#"h2 "Page""#, spacer);
    let menu = header("view");
    let check_mounts = |fixture: &str, count, legal| {
        let plan = compile(fixture);
        assert_eq!(plan.component_uses.len(), count);
        for (reversed, wire) in call_orders(plan) {
            let stamped = exact_apple_stamp::popovers::inspect(&wire, |_, _| false);
            let admitted = admit_ios_plan(&wire, dir.path(), false);
            assert_eq!(
                (stamped.refused.is_empty(), admitted.is_ok()),
                (legal, legal),
                "{fixture}, reversed {reversed}: {admitted:?}"
            );
            if !legal {
                assert!(admitted
                    .unwrap_err()
                    .iter()
                    .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")));
            }
        }
    };
    let (root, route) = menu.split_once("key=e.id:\n").unwrap();
    for (visibility, legal) in [(" visibility=\"hidden\"", true), ("", false)] {
        let body = route.replace(
            "button popovertarget=",
            &format!("Panel():\n                text \"Space\"{visibility}\n              button popovertarget="),
        );
        let nested: String = body.lines().map(|s| format!("    {s}\n")).collect();
        let fixture = format!(
            "{root}key=e.id:\n        column:\n          Panel():\n{nested}component Panel:\n  slot\n  view:\n    column:\n      children\n"
        );
        check_mounts(&fixture, 2, legal);
    }
    let space = "\ncomponent Space:\n  view:\n    text \"Space\" visibility=\"hidden\"\n";
    for (place, legal) in [("header:", false), ("column id=", true)] {
        for calls in [
            "Space()\n          Space()",
            "if true:\n            Space()\n            Space()",
        ] {
            let fixture = menu.replace(place, &format!("{calls}\n          {place}")) + space;
            check_mounts(&fixture, 2, legal);
        }
    }
    let both = menu
        .replace("header:", "Space()\n          header:")
        .replace("column id=", "Space()\n          column id=")
        + space;
    check_mounts(&both, 2, false);
    check_mounts(
        &header("column visibility=\"hidden\":\n              text \"Space\""),
        0,
        true,
    );
    let hidden = header(r#"text "Space" visibility="hidden""#);
    for child in [
        "text \"Visible\"",
        "if false:\n                text \"Later\"",
    ] {
        let invalid = header(&format!(
            "text \"Space\" visibility=\"hidden\":\n              {child}"
        ));
        let plan = compile(&invalid);
        let popovers = exact_apple_stamp::popovers::inspect(&plan, |_, _| false);
        assert!(
            popovers.menus.is_empty() && !popovers.refused.is_empty(),
            "{child}"
        );
        for refused in [
            exact_apple_stamp::classify::uikit_style_refusals(&plan),
            crate::selection::style_refusals(&plan),
        ] {
            assert!(
                refused.iter().any(|&(_, key)| key == "visibility"),
                "{refused:?}"
            );
        }
        for origin in [false, true] {
            assert!(admit_ios_plan(&plan, dir.path(), origin).is_err());
        }
    }
    let two_parents = hidden
        .replace(
            "button popovertarget=",
            "Note()\n              button popovertarget=",
        )
        .replace(
            "column id=",
            "column:\n            Note()\n          column id=",
        );
    for (note, legal) in [
        (r#"text "Note""#, false),
        (r#"text "Note" visibility="hidden""#, true),
        ("column:\n      text \"Note\" visibility=\"hidden\"", true),
        ("column:\n      text \"Note\"", false),
        (
            "column:\n      text \"Note\" visibility=\"hidden\"\n      text \"Visible\"",
            false,
        ),
    ] {
        let fixture = format!("{two_parents}\ncomponent Note:\n  view:\n    {note}\n");
        check_mounts(&fixture, 2, legal);
    }
    for page in ["Panel()", "Panel():\n              text \"Page\""] {
        let calls = two_parents
            .replacen("Note()", "Panel()", 1)
            .replace("Note()", page);
        check_mounts(
            &format!("{calls}\ncomponent Panel:\n  slot\n  view:\n    column:\n      children\n"),
            2,
            true,
        );
    }
    let hidden_note = r#"text "Note" visibility="hidden""#;
    let visible_note = r#"text "Note""#;
    for (bar, page, legal) in [
        (hidden_note, visible_note, true),
        (visible_note, hidden_note, false),
    ] {
        for (page, count) in [
            (page.to_owned(), 2),
            (format!("Panel():\n                {page}"), 3),
        ] {
            let calls = two_parents
                .replacen("Note()", &format!("Panel():\n                {bar}"), 1)
                .replace("Note()", &format!("Panel():\n              {page}"));
            for outlet in ["children", "view:\n        children"] {
                let fixture = format!(
                    "{calls}\ncomponent Panel:\n  slot\n  view:\n    column:\n      {outlet}\n"
                );
                check_mounts(&fixture, count, legal);
            }
        }
    }
    let nested = hidden.replace(
        "button popovertarget=",
        "Panel():\n                Panel():\n                  text \"Note\"\n              button popovertarget=",
    ) + "\ncomponent Panel:\n  slot\n  view:\n    column:\n      children\n";
    for fixture in [
        nested.clone(),
        nested.replace(r#"text "Note""#, r#"text "Note" visibility="hidden""#),
    ] {
        let plan = compile(&fixture);
        assert_eq!(plan.component_uses.len(), 2);
        let panel = plan.component_slots[0].parent.unwrap();
        let mut parents = std::collections::BTreeSet::new();
        let mut index = exact_core_plan::ComponentCache::default();
        let mounts = exact_core_plan::Mounts::<{ u32::MAX }>::new(&plan, &mut index);
        mounts.visit_child_sites(|child, parent, _| {
            if child == panel {
                parents.insert(parent);
            }
        });
        assert!(parents.len() > 1 && parents.contains(&panel));
        assert!(exact_apple_stamp::popovers::inspect(&plan, |_, _| false)
            .menus
            .is_empty());
        assert!(admit_ios_plan(&plan, dir.path(), false)
            .unwrap_err()
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")));
    }
    let calls = header("").replace(
        r#"row role="group":"#,
        "row role=\"group\":\n              Space()\n              Space()",
    );
    let spaces = |body: &str| format!("{calls}\ncomponent Space:\n  view:\n    {body}\n");
    let label = r#"text "Space" visibility="hidden""#;
    let shared = spaces(label);
    for (href, item, group) in [
        (r#""""#, false, true),
        (r#""/""#, true, false),
        (r#"(checked ? "/" : "/detail")"#, true, false),
        (r#"(checked ? "" : "/")"#, false, false),
    ] {
        let link = shared.replace(
            "header:",
            &format!("header:\n            text \"Note\" href={href}"),
        );
        let row = shared.replace(r#"row role="group""#, &format!("row href={href}"));
        check_mounts(&link, 2, item);
        check_mounts(&row, 2, group);
    }
    let target = r#"(checked ? "/" : "")"#;
    let titled = shared.replace("header:", "header:\n            h2 \"Page\"");
    let note = format!("row href={target}:\n              text \"Note\"");
    let sibling = titled.replace("column id=", &format!("  {note}\n          column id="));
    check_mounts(&sibling, 2, true);
    let group = format!("row href={target}");
    check_mounts(&titled.replace(r#"row role="group""#, &group), 2, false);
    let heading = shared.replace(
        r#"row role="group":"#,
        &format!("{group}:\n              h2 \"Page\""),
    );
    check_mounts(&heading, 2, true);
    let boxed = spaces(&format!("column:\n      {label}"));
    let nested_boxes = spaces(&format!("column:\n      view:\n        {label}"));
    let sibling = spaces(&format!("column:\n      view height=4\n      {label}"));
    for extra in [
        "text \"Note\"",
        "button \"Action\" popovertarget=\"choices\"",
        "view tabindex=0",
        "view autofocus=true",
    ] {
        check_mounts(&format!("{boxed}      {extra}\n"), 2, false);
    }
    // A decoded spacer can carry an observer even though Contract only
    // accepts selectionchange on text and fields.
    let mut observed = compile(&boxed);
    let arm = observed.component_defs[0].arm;
    let spacer = observed
        .nodes
        .to_mut()
        .iter_mut()
        .find(|n| n.arm == Some(arm) && n.parent.is_none())
        .unwrap();
    spacer.handlers = exact_plan::HandlersRange {
        start: observed.handlers.len() as u32,
        len: 1,
    };
    let mut observer = observed.handlers[0].clone();
    observer.event = exact_plan::EventKind::Selectionchange;
    observed.handlers.push(observer);
    let wire = Plan::decode(&observed.encode()).unwrap();
    assert!(popovers::inspect(&wire, |_, _| false).menus.is_empty());
    for (fixture, calls) in [
        (hidden, 0),
        (shared, 2),
        (boxed, 2),
        (sibling, 2),
        (nested_boxes, 2),
    ] {
        let plan = compile(&fixture);
        assert_eq!(plan.component_uses.len(), calls);
        let refused = crate::selection::style_refusals(&plan);
        assert!(refused.is_empty(), "{refused:?}");
        assert!(exact_apple_stamp::popovers::inspect(&plan, |_, _| false)
            .refused
            .is_empty());
        for origin in [false, true] {
            admit_ios_plan(&plan, dir.path(), origin).unwrap();
        }
    }
    for shown in [r#"text "Space""#, r#"text "Space" visibility="visible""#] {
        let plan = compile(&header(shown));
        assert!(exact_apple_stamp::popovers::inspect(&plan, |_, _| false)
            .menus
            .is_empty());
        assert!(admit_ios_plan(&plan, dir.path(), false)
            .unwrap_err()
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")));
    }
}

#[test]
fn a_titled_section_keeps_the_rules_of_its_menu() {
    let page = r#"component App:
  state picked = ""
  action pick(v: string):
    picked = v
  view:
    column:
      button "Sort" popovertarget="m"
      column id="m" role="menu" popover="auto":
        column role="group" aria-label="Library":
          button "Title" press=pick("title") popovertarget="m" popovertargetaction="hide"
      text picked
"#;
    let titled = page.replace(
        "aria-label=\"Library\":\n",
        "aria-labelledby=\"library\":\n          text \"Library\" id=\"library\"\n",
    );
    let bar = BAR_MENU
        .replace(
            "            for i in",
            "            column role=\"group\" aria-label=\"Library\":\n             for i in",
        )
        .replace("              button role", "               button role")
        .replace("                text i", "                 text i");
    let check = |source: &str| {
        let (dir, plan) = compile_ios_plan(source);
        admit_ios_plan(&plan, dir.path(), false)
    };
    for source in [page, &titled, &bar] {
        check(source).unwrap_or_else(|e| panic!("{source}\n{e:?}"));
    }
    let row = page
        .lines()
        .find(|line| line.contains("press=pick"))
        .unwrap();
    for (source, from, to) in [
        (page, "action=\"hide\"", "action=\"show\""),
        (page, "role=\"group\"", "role=\"list\""),
        (page, row, "          hr"),
        (page, row, "          text \"Title\""),
        (
            page,
            row,
            &format!("          column role=\"group\":\n  {row}"),
        ),
        (&titled, "id=\"library\"", "id=\"other\""),
    ] {
        assert!(source.contains(from), "{from}");
        let errors = check(&source.replace(from, to)).expect_err(to);
        assert!(
            errors
                .iter()
                .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")),
            "{to}: {errors:?}"
        );
    }
}

#[test]
fn a_link_menu_has_the_separators_and_sections_of_a_button_menu() {
    for (rows, legal) in [
        ("hr", true),
        (
            r#"column role="group" aria-label="Trips":|  ROW|  hr"#,
            true,
        ),
        (
            r#"column role="group" aria-label="Trips":|  ROW|  text "Stray""#,
            false,
        ),
    ] {
        let rows = rows.replace('|', "\n            ").replace(
            "ROW",
            r#"button "Trip" press=pick("trip") popovertarget="card" popovertargetaction="hide""#,
        );
        let source = format!(
            r#"routes nav:
  home "/"
component App:
  state picked = ""
  action pick(v: string):
    picked = v
  view:
    main:
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}`:
          link href="/" contextmenu=pick("aim") contextPopover="card":
            text "Lake"
          column id="card" popover="auto" role="menu":
            button "Save" press=pick("save") popovertarget="card" popovertargetaction="hide"
            {rows}
            button popovertarget="inner":
              text "Collections"
            column id="inner" popover="auto" role="menu":
              button "Summer" press=pick("summer") popovertarget="inner" popovertargetaction="hide"
"#
        );
        let (dir, plan) = compile_ios_plan(&source);
        let admitted = admit_ios_plan(&plan, dir.path(), false);
        assert_eq!(admitted.is_ok(), legal, "{rows}: {admitted:?}");
    }
}

#[test]
fn each_row_can_open_its_own_menu() {
    let source = r#"component App:
  state saved = ""
  action save(id: string):
    saved = id
  view:
    column:
      for id, n in ["A", "B"] key=id:
        row:
          text id id=`title-${id}`
          button "More" popovertarget=`menu-${id}`
          column id=`menu-${id}` popover="auto" role="menu":
            button "Save" press=save(id) popovertarget=`menu-${id}` popovertargetaction="hide"
      text saved
"#;
    let menu = &source[source.find("          button \"More\"").unwrap()
        ..source.find("      text saved").unwrap()];
    let indented: String = menu.lines().map(|line| format!("  {line}\n")).collect();
    let nested = |list: &str, target: &str| {
        source.replace(
            "            button \"Save\" press=save(id) popovertarget=`menu-${id}`",
            &format!("            for {list} in [\"X\", \"Y\"] key=x:\n              button \"Save\" press=save(x) popovertarget={target}"),
        )
    };
    let grouped = |id: &str| {
        let rows: String = source
            [source.find("      for id, n").unwrap()..source.find("      text saved").unwrap()]
            .lines()
            .map(|line| format!("    {line}\n"))
            .collect();
        source
            .replace(
                &source[source.find("      for id, n").unwrap()
                    ..source.find("      text saved").unwrap()],
                &format!("      for g, m in [\"X\", \"Y\"] key=g:\n        column:\n{rows}"),
            )
            .replace("`menu-${id}`", id)
    };
    let numbered = |s: String| s.replace("`menu-${id}`", "`menu-${n}`");
    let admitted = |source: &str| {
        let (dir, plan) = compile_ios_plan(source);
        admit_ios_plan(&plan, dir.path(), false).is_ok()
    };
    let card = |id: &str, target: &str| {
        format!(
            r#"component App:
  state saved = ""
  action save(id: string):
    saved = id
  view:
    column:
      for id in ["A", "B"] key=id:
        Card(id={id}, save=save)
      text saved
component Card:
  props:
    id: string
    save: action(string)
  view:
    row:
      button "More" popovertarget=id
      column id=id popover="auto" role="menu":
        for x in ["X", "Y"] key=x:
          button x press=save(x) popovertarget={target} popovertargetaction="hide"
"#
        )
    };
    for valid in [
        source.to_owned(),
        numbered(source.to_owned()),
        source.replace(menu, &format!("          if saved != id:\n{indented}")),
        nested("x", "`menu-${id}`"),
        numbered(nested("x", "`menu-${n}`")),
        source
            .replace("title-${id}", "${id}-title")
            .replace("menu-${id}", "${id}-menu"),
        source
            .replace("`menu-${id}`", "`menu-${saved}`")
            .replace("for id, n in [\"A\", \"B\"] key=id:", "if saved == \"\":")
            .replace("text id id=`title-${id}`", "text \"A\"")
            .replace("save(id)", "save(\"A\")"),
        card("`menu-${id}`", "id"),
        grouped("`menu-${g}-${id}`"),
        grouped("`menu-${m}-${n}`"),
    ] {
        assert!(admitted(&valid), "{valid}");
    }
    for invalid in [
        // The rows would share one id, an empty id or one parent.
        source.replace("`menu-${id}`", "\"menu\""),
        source.replace("`menu-${id}`", "`menu-${saved}`"),
        source.replace("`menu-${id}`", "id"),
        source
            .replace("        row:\n", "")
            .replace("\n          ", "\n        "),
        // Another element could take the id.
        source.replace("title-", "menu-"),
        source.replacen(menu, &format!("{menu}{menu}"), 1),
        // The action names a menu of another row.
        nested("x", "`menu-${x}`"),
        numbered(nested("x, n", "`menu-${n}`")),
        card("`menu-${id}`", "`menu-${x}`"),
        // The forwarded id is the same in every row.
        card("`menu-${saved}`", "id"),
        // One of two loops is missing from the id, so its rows repeat the id.
        grouped("`menu-${n}`"),
        grouped("`menu-${id}`"),
        grouped("`menu-${g}`"),
    ] {
        assert_ne!(invalid, source);
        assert!(!admitted(&invalid), "{invalid}");
    }
}

#[test]
fn a_menu_and_its_opener_can_have_equal_guards() {
    let opener = "\ncomponent Opener:\n  props:\n    target: string\n  view:\n    button \"More\" popovertarget=target\n";
    let page = r#"component App:
  state show = true
  state saved = ""
  action save(id: string):
    saved = id
  view:
    column:
      for id in ["A", "B"] key=id:
        row:
          if show:
            OPENER
          if show:
            column id=`menu-${id}` popover="auto" role="menu":
              button "Save" press=save(id) popovertarget=`menu-${id}` popovertargetaction="hide"
      text saved
"#
    .replace("OPENER", "button \"More\" popovertarget=`menu-${id}`");
    let bar = BAR_MENU
        .replace(
            "              button popovertarget=\"choices\" testId=\"open\":\n                text \"Collections\"\n",
            "              if checked:\n                button \"More\" popovertarget=`menu-${e.id}`\n",
        )
        .replace("          column id=\"choices\"", "          if checked:\n            column id=\"choices\"")
        .replace("            for i in", "              for i in")
        .replace("              button role=", "                button role=")
        .replace("                text i\n", "                  text i\n")
        .replace("\"choices\"", "`menu-${e.id}`");
    for source in [page, bar] {
        let forwarded = source.replace("button \"More\" popovertarget=", "Opener(target=");
        let forwarded = forwarded
            .lines()
            .map(|line| match line.trim_start().starts_with("Opener(") {
                true => format!("{line})\n"),
                false => format!("{line}\n"),
            })
            .collect::<String>()
            + opener;
        for source in [source, forwarded] {
            let (dir, plan) = compile_ios_plan(&source);
            let admitted = admit_ios_plan(&plan, dir.path(), false);
            assert!(admitted.is_ok(), "{source}\n{admitted:?}");
        }
    }
}

#[test]
fn a_row_menu_id_visits_each_shared_value_once() {
    // A decoded plan can read each value twice from the next, which is 2^40 paths to the first.
    use exact_plan::{Code, Opcode};
    let (_dir, mut plan) = compile_ios_plan(
        r#"component App:
  state saved = "A"
  view:
    column:
      for id in ["A", "B"] key=id:
        Card(x=`${saved}!`)
component Card:
  props:
    x: string
  view:
    row:
      button "More" popovertarget=`menu-${x}`
      column id=`menu-${x}` popover="auto" role="menu":
        button "Save" popovertarget=`menu-${x}` popovertargetaction="hide"
"#,
    );
    let load = |id: u32| [&[Opcode::LoadDerive as u8], &id.to_le_bytes()[..]].concat();
    let first = plan.derives.len() as u32 - 1;
    for id in first..first + 40 {
        let end = [Opcode::Concat as u8, Opcode::Return as u8];
        let body = [load(id), load(id), end.to_vec()].concat();
        let mut row = plan.derives[id as usize].clone();
        row.body = Code {
            offset: plan.code_len() as u32,
            len: body.len() as u32,
        };
        plan.code_mut().extend(body);
        plan.derives.push(row);
    }
    let ids: Vec<_> = (0..plan.nodes.len() as u32)
        .filter_map(|n| popovers::last_prop(&plan, &plan.node(NodesId(n)), PropId::Id))
        .collect();
    let [id] = ids[..] else { panic!("{ids:?}") };
    let body = id.expr.offset as usize..(id.expr.offset + id.expr.len) as usize;
    let code = &mut plan.code_mut()[body];
    let at = code.windows(5).position(|w| w == load(first)).unwrap();
    code[at..at + 5].copy_from_slice(&load(first + 40));
    let plan = Plan::decode(&plan.encode()).unwrap();
    assert!(popovers::inspect(&plan, |_, _| false).menus.is_empty());
}

#[test]
fn a_row_menu_in_a_component_reads_every_loop_around_it() {
    // A second call makes the component compile once, with a slot for each call's content.
    let app = |loops: &str, id: &str, outlet: &str| {
        let source = format!(
            r#"component App:
  state saved = ""
  action save(id: string):
    saved = id
  view:
    column:
      {loops}
            row:
              button "More" popovertarget={id}
              column id={id} popover="auto" role="menu":
                button "Save" press=save("x") popovertarget={id} popovertargetaction="hide"
      Card():
        text "Other"
      text saved
component Card:
  slot
  view:
    column:
      {outlet}
"#
        );
        let (dir, plan) = compile_ios_plan(&source);
        assert_eq!(plan.component_uses.len(), 2, "{source}");
        admit_ios_plan(&plan, dir.path(), false).is_ok()
    };
    let one = "for g, m in [\"X\", \"Y\"] key=g:\n        Card():\n          if saved != g:";
    let two = "for g, m in [\"X\", \"Y\"] key=g:\n        Card():\n          for id, n in [\"A\", \"B\"] key=id:";
    let outlet_loop = "for x in [\"A\", \"B\"] key=x:\n        view:\n          children";
    for (loops, id, outlet, legal) in [
        (one, "`menu-${g}`", "children", true),
        (one, "`menu-${m}`", "children", true),
        (one, "`menu-${saved}`", "children", false),
        (one, "`menu-${g}`", outlet_loop, false),
        (two, "`menu-${g}-${id}`", "children", true),
        (two, "`menu-${m}-${n}`", "children", true),
        (two, "`menu-${id}`", "children", false),
        (two, "`menu-${g}`", "children", false),
        (two, "`menu-${g}-${id}`", outlet_loop, false),
    ] {
        assert_eq!(app(loops, id, outlet), legal, "{loops} {id} {outlet}");
    }
}
