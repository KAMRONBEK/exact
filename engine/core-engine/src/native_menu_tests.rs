#[test]
fn bar_menu_projects_checked_rows_and_routes_the_selected_press() {
    use crate::failure_tests::{Host, Op};
    let source = r#"routes nav:
  home "/"
  detail "/detail"
component App:
  state checked = false
  action toggle:
    checked = !checked
  action next:
    nav = push(nav, "/detail")
  view:
    main navigationBack="back":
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
          button press=next testId="next":
            text "Next"
"#;
    let menu = source.replace(r#"h2 "Page""#, "view");
    let check = |fixture: String, count, legal| {
        let mut plan = contract::compile(&fixture).unwrap();
        assert_eq!(plan.component_uses.len(), count);
        for reversed in [false, true] {
            if reversed {
                plan.component_uses.reverse();
                for frame in &mut plan.component_use_frames {
                    frame.use_id.0 = count as u32 - 1 - frame.use_id.0;
                }
            }
            let wire = exact_plan::Plan::decode(&plan.encode()).unwrap();
            let mut host = Host::new(&wire);
            let opened = host.apply(&Op::Open("/"));
            let taken = host.apply(&Op::Present);
            assert!(
                taken.starts_with("taken"),
                "{fixture}, reversed {reversed}: {opened}, {taken}"
            );
            let (button, menu) = (host.node("open"), host.node("menu"));
            // UIKit has no bar for some headers. Their button opens the menu from the page.
            let in_bar = host.scene.row::<exact_scene::ChromeItem>(button).is_some();
            assert_eq!(in_bar, legal, "{fixture}, reversed {reversed}");
            let invocation = host.scene.row::<exact_scene::Invocation>(button).unwrap().0;
            assert_eq!(invocation.target, menu);
        }
    };
    let show = source.replacen("testId=", r#"popovertargetaction="show" testId="#, 1);
    check(show, 0, true);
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
        check(fixture, 2, legal);
    }
    let space = "\ncomponent Space:\n  view:\n    text \"Space\" visibility=\"hidden\"\n";
    for (place, legal) in [("header:", false), ("column id=", true)] {
        let fixture = menu.replace(
            place,
            &format!("Space()\n          Space()\n          {place}"),
        ) + space;
        check(fixture, 2, legal);
    }
    let both = menu
        .replace("header:", "Space()\n          header:")
        .replace("column id=", "Space()\n          column id=")
        + space;
    check(both, 2, false);
    for (href, item) in [(r#""""#, false), (r#""/""#, true)] {
        let calls = menu.replace(
            "button popovertarget=",
            "Space()\n              Space()\n              button popovertarget=",
        ) + space;
        let link = calls.replace(
            "header:",
            &format!("header:\n            text \"Note\" href={href}"),
        );
        let row = calls.replace(r#"row role="group""#, &format!("row href={href}"));
        check(link, 2, item);
        check(row, 2, !item);
    }
    let shared = menu
        .replace(
            "button popovertarget=",
            "Space()\n              button popovertarget=",
        )
        .replace(
            "column id=",
            "column:\n            Space()\n          column id=",
        );
    for (visibility, legal) in [("", false), (r#" visibility="hidden""#, true)] {
        check(format!("{shared}\ncomponent Space:\n  view:\n    column:\n      text \"Space\"{visibility}\n"), 2, legal);
    }
    let hidden = r#"text "Note" visibility="hidden""#;
    check(
        format!("{shared}\ncomponent Space:\n  view:\n    column:\n      view height=4\n      {hidden}\n"),
        2,
        true,
    );
    for page in ["Panel()", "Panel():\n              text \"Page\""] {
        let calls = shared
            .replacen("Space()", "Panel()", 1)
            .replace("Space()", page);
        check(
            format!("{calls}\ncomponent Panel:\n  slot\n  view:\n    column:\n      children\n"),
            2,
            true,
        );
    }
    let visible = r#"text "Note""#;
    for (bar, page, legal) in [(hidden, visible, true), (visible, hidden, false)] {
        for (page, count) in [
            (page.to_owned(), 2),
            (format!("Panel():\n                {page}"), 3),
        ] {
            let calls = shared
                .replacen("Space()", &format!("Panel():\n                {bar}"), 1)
                .replace("Space()", &format!("Panel():\n              {page}"));
            check(
                format!(
                    "{calls}\ncomponent Panel:\n  slot\n  view:\n    column:\n      children\n"
                ),
                count,
                legal,
            );
        }
    }
    let sibling = source.replace(
        "column id=",
        "  row href=(checked ? \"/\" : \"\") testId=\"note\":\n              text \"Note\"\n          column id=",
    );
    let plan = contract::compile(&sibling).unwrap();
    let mut h = Host::new(&plan);
    let opened = h.apply(&Op::Open("/"));
    let taken = h.apply(&Op::Present);
    assert!(taken.starts_with("taken"), "{opened}, {taken}");
    let button = h.node("open");
    let menu = h.node("menu");
    let lake = h.node("Lake");
    for checked in [false, true] {
        let note = h.node("note");
        assert_eq!(
            h.scene.row::<exact_scene::ChromeItem>(note).is_some(),
            checked
        );
        let chrome = h
            .scene
            .all_reading_order()
            .into_iter()
            .find_map(|id| h.scene.row::<exact_scene::Chrome>(id))
            .unwrap()
            .0;
        assert_eq!(
            h.scene
                .row::<exact_scene::Text>(chrome.subtitle)
                .map(|(_, value)| value.as_str()),
            (!checked).then_some("Note")
        );
        assert!(h.scene.row::<exact_scene::ChromeItem>(button).is_some());
        assert!(h.scene.accepts_target(&exact_scene::Target::new(
            h.scene.header.revision,
            button,
            h.scene.item(button).unwrap().node.generation
        )));
        assert_eq!(
            h.scene
                .row::<exact_scene::Invocation>(button)
                .unwrap()
                .0
                .target,
            menu
        );
        assert_eq!(
            h.scene
                .row::<exact_scene::DialogPart>(lake)
                .unwrap()
                .0
                .owner,
            menu
        );
        assert_eq!(
            h.scene.row::<exact_scene::Authored>(lake).unwrap().0.state
                & exact_scene::state::CHECKED
                != 0,
            checked
        );
        assert!(h.scene.accepts_target(&exact_scene::Target::new(
            h.scene.header.revision,
            lake,
            h.scene.item(lake).unwrap().node.generation
        )));
        h.apply(&Op::Press("Lake"));
        assert!(h.apply(&Op::Present).starts_with("taken"));
    }

    h.apply(&Op::Press("next"));
    assert!(h.apply(&Op::Present).starts_with("taken"));
    let pairs: Vec<_> = h
        .scene
        .all_reading_order()
        .into_iter()
        .filter_map(|id| {
            let bar = h.scene.row::<exact_scene::ChromeItem>(id)?.0;
            let target = h.scene.row::<exact_scene::Invocation>(id)?.0.target;
            assert_eq!(h.scene.parent(target), Some(bar.route));
            Some((bar.route, target))
        })
        .collect();
    assert_eq!(pairs.len(), 2);
    assert_ne!(pairs[0].1, pairs[1].1);
}

#[test]
fn context_menu_aims_before_reading_nested_checks() {
    use crate::failure_tests::{Host, Op};
    use exact_engine_api::*;
    use exact_scene::{Authored, ContextMenu, Invocation, NativeEvent, Target};
    let source = r#"routes nav:
  home "/"
component App:
  state aimed = ""
  state saved = ""
  action aim(item: string):
    aimed = item
  action save:
    saved = aimed
  view:
    main navigationBack="back":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          for item in ["Lake", "City"] key=item:
            link href="/" contextmenu=aim(item) contextPopover=`card-${e.id}` testId=item:
              text item
          column id=`card-${e.id}` popover="auto" role="menu" testId="root":
            button appearance="none" contextPreview=true press=save testId="preview":
              text aimed
            button press=save popovertarget=`card-${e.id}` popovertargetaction="hide":
              image "symbol:heart"
              text "Save"
            button popovertarget=`inner-${e.id}` testId="opener":
              text "Collections"
            column id=`inner-${e.id}` popover="auto" role="menu" testId="inner":
              button role="menuitemcheckbox" aria-checked=(saved == aimed) press=save popovertarget=`inner-${e.id}` popovertargetaction="hide" testId="Trip":
                text "Trip"
"#;
    for press in ["", "press=aim(item)"] {
        let refused = source
            .replace("  home \"/\"", "  home \"/\"\n  item \"/item/:id\"")
            .replace("href=\"/\"", &format!("href=path(\"item\", aimed) {press}"));
        let plan = contract::compile(&refused).unwrap();
        let mut h = Host::new(&plan);
        h.apply(&Op::Open("/"));
        let taken = h.apply(&Op::Present);
        assert!(taken.starts_with("taken"), "{taken}");
        let lake = h.node("Lake");
        assert!(h.scene.row::<ContextMenu>(lake).is_none());
        if !press.is_empty() {
            assert!(h.apply(&Op::Press("Lake")).contains("Accepted"));
            h.apply(&Op::Take);
            h.apply(&Op::Present);
            assert!(h.scene.row::<ContextMenu>(lake).is_some());
        }
    }
    let preview_row = "            button appearance";
    for mutation in [
        source.replace("testId=\"preview\"", "popovertargetaction=\"hide\""),
        source.replace(
            "button popovertarget=`inner-",
            "button contextPreview=true popovertarget=`inner-",
        ),
        source.replace("testId=\"preview\"", "popovertarget=`card-${e.id}`"),
        source
            .replace(
                preview_row,
                "            column role=\"group\":\n              button appearance",
            )
            .replace("              text aimed", "                text aimed"),
        source.replace(
            preview_row,
            r#"            button appearance="none" contextPreview=true press=save:
              text aimed
            button appearance"#,
        ),
        source.replace(
            "contextPopover=`card-${e.id}`",
            "contextPopover=`other-${e.id}`",
        ),
        source.replace(
            "button popovertarget=`inner-${e.id}`",
            "button popovertarget=`card-${e.id}`",
        ),
        source.replace("action=\"hide\"", "action=\"show\""),
    ] {
        let plan = contract::compile(&mutation).unwrap();
        let mut h = Host::new(&plan);
        h.apply(&Op::Open("/"));
        assert!(
            h.apply(&Op::Present).contains("UIKit requires"),
            "{mutation}"
        );
    }
    let plan = contract::compile(source).unwrap();
    let mut h = Host::new(&plan);
    let opened = h.apply(&Op::Open("/"));
    let taken = h.apply(&Op::Present);
    assert!(taken.starts_with("taken"), "{opened}, {taken}");
    let root = h.node("root");
    let opener = h.node("opener");
    let inner = h.node("inner");
    let button = h.node("preview");
    let preview = h.scene.row::<exact_scene::DialogPart>(button).unwrap().0;
    assert_eq!((preview.owner, preview.preferred), (root, 1));
    let trip = h.node("Trip");
    for (card, saved) in [
        ("Lake", false),
        ("Lake", true),
        ("City", false),
        ("Lake", true),
    ] {
        let id = h.node(card);
        assert_eq!(h.scene.row::<ContextMenu>(id).unwrap().0.target, root);
        assert_eq!(h.scene.row::<Invocation>(opener).unwrap().0.target, inner);
        let target = Target::new(
            h.scene.header.revision,
            id,
            h.scene.item(id).unwrap().node.generation,
        );
        assert_eq!(
            h.engine.post(Event::Native {
                target,
                kind: NativeEvent::Contextmenu,
                request: 0,
                value: String::new()
            }),
            Verdict::Queued
        );
        assert_eq!(h.engine.run(), Verdict::Accepted);
        let before = h.scene.header.revision;
        let applied = h.apply(&Op::Present);
        // A repeated aim needs no revision. The host still presents the menu.
        if h.scene.header.revision == before {
            assert_eq!(applied, "Ok(None) None");
            assert!(saved);
        } else {
            assert!(applied.starts_with("taken"), "{card} {saved} {applied}");
        }
        assert_eq!(
            h.scene.row::<Authored>(trip).unwrap().0.state & exact_scene::state::CHECKED != 0,
            saved
        );
        if card == "Lake" && !saved {
            h.apply(&Op::Press("Trip"));
            assert!(h.apply(&Op::Present).starts_with("taken"));
        }
    }
}

#[test]
fn bar_menu_resolves_sibling_radio_groups_in_the_opening_visit() {
    use crate::failure_tests::{Host, Op};
    let source = r#"routes nav:
  home "/"
  detail "/detail"
component App:
  state selected = "automatic"
  action choose(value: string):
    selected = value
  action next:
    nav = push(nav, "/detail")
  view:
    main navigationBack="back":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header:
            h2 "Page"
            button popovertarget=`options-${e.id}` testId="open":
              text "Options"
          column id=`options-${e.id}` popover="auto" role="menu" testId="menu":
            button popovertarget=`scroll-${e.id}` role="menuitem" aria-haspopup="menu" testId="scroll":
              text "Scroll"
              text "›" aria-hidden=true
            button popovertarget=`area-${e.id}` role="menuitem" aria-haspopup="menu" testId="area":
              text "Safe area"
          column id=`scroll-${e.id}` popover="auto" role="menu" testId="scroll-menu":
            button press=choose("primary") popovertarget=`options-${e.id}` popovertargetaction="hide" role="menuitemradio" aria-checked=(selected == "primary") testId="primary":
              text "Primary"
          column id=`area-${e.id}` popover="auto" role="menu" testId="area-menu":
            button press=choose("enabled") popovertarget=`options-${e.id}` popovertargetaction="hide" role="menuitemradio" aria-checked=(selected == "enabled") testId="enabled":
              text "Enabled"
          button press=next testId="next":
            text "Next"
"#;
    for invalid in [
        source.replace("id=`area-", "id=`options-"),
        source.replace(
            "popovertarget=`options-${e.id}` popovertargetaction",
            "popovertarget=`scroll-${e.id}` popovertargetaction",
        ),
        source.replace(
            "button popovertarget=`area-",
            "button popovertarget=`options-",
        ),
    ] {
        let plan = contract::compile(&invalid).unwrap();
        let mut h = Host::new(&plan);
        h.apply(&Op::Open("/"));
        assert!(h.apply(&Op::Present).contains("UIKit requires"));
    }
    let plan = contract::compile(source).unwrap();
    let mut h = Host::new(&plan);
    let opened = h.apply(&Op::Open("/"));
    let taken = h.apply(&Op::Present);
    assert!(taken.starts_with("taken"), "{opened}, {taken}");
    for (button, menu) in [
        ("open", "menu"),
        ("scroll", "scroll-menu"),
        ("area", "area-menu"),
    ] {
        let id = h.node(button);
        let target = h.node(menu);
        assert_eq!(
            h.scene.row::<exact_scene::Invocation>(id).unwrap().0.target,
            target
        );
    }
    let enabled = h.node("enabled");
    for expected in [false, true] {
        let state = h
            .scene
            .row::<exact_scene::Authored>(enabled)
            .unwrap()
            .0
            .state;
        assert_eq!(state & exact_scene::state::CHECKED != 0, expected);
        if !expected {
            h.apply(&Op::Press("enabled"));
            assert!(h.apply(&Op::Present).starts_with("taken"));
        }
    }
    h.apply(&Op::Press("next"));
    assert!(h.apply(&Op::Present).starts_with("taken"));
    let mut children = 0;
    for id in h.scene.all_reading_order() {
        if let Some((part, _)) = h.scene.row::<exact_scene::DialogPart>(id) {
            if let Some((binding, _)) = h.scene.row::<exact_scene::Invocation>(id) {
                assert_eq!(h.scene.parent(part.owner), h.scene.parent(binding.target));
                children += 1;
            }
        }
    }
    assert_eq!(children, 4);
}

#[test]
fn button_invocations_open_and_dismiss_an_ordinary_uikit_popover() {
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r#"component App:
  view:
    main:
      button "Open" popovertarget="details" testId="open"
      column id="details" popover="auto" width=240 height=120 testId="details":
        text "Details"
        button "Done" popovertarget="details" popovertargetaction="hide" testId="close"
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    let opened = host.apply(&Op::Open("/"));
    let taken = host.apply(&Op::Present);
    assert!(taken.starts_with("taken"), "{opened}, {taken}");
    let details = host.node("details");
    assert_eq!(
        host.scene
            .row::<exact_scene::Dialog>(details)
            .unwrap()
            .0
            .kind,
        3
    );
    for (id, command) in [("open", "toggle-popover"), ("close", "hide-popover")] {
        let button = host.node(id);
        let row = host.scene.row::<exact_scene::Invocation>(button).unwrap().0;
        assert_eq!(row.target, details);
        assert_eq!(row.command, exact_scene::native_command(command).unwrap());
    }
}

#[test]
fn page_button_opens_the_menu_beside_it_and_routes_the_choice() {
    use crate::failure_tests::{Host, Op};
    let source = r#"component App:
  state picked = "First"
  action pick(value: string):
    picked = value
  view:
    main:
      row:
        button popovertarget="picker" testId="open":
          text "Choose"
        column id="picker" popover="auto" role="menu" testId="menu":
          for a in ["First", "Second"] key=a:
            button press=pick(a) popovertarget="picker" popovertargetaction="hide" role="menuitemradio" aria-checked=(a == picked) testId=a:
              text a
      text picked testId="picked"
"#;
    let persistent = source.replace(r#"popovertarget="picker" popovertargetaction="hide" "#, "");
    page_menu_routes_the_choice(&persistent.replace("menuitemradio", "menuitemcheckbox"));
    page_menu_routes_the_choice(&persistent.replace(
        r#"role="menuitemradio" aria-checked=(a == picked)"#,
        r#"role="menuitem""#,
    ));
    for shared in [
        source.replace(
            "        button popovertarget=",
            "        button \"More\" popovertarget=\"picker\"\n        button popovertarget=",
        ),
        source.replace("        column id=", "      row:\n        column id="),
        source.replace(
            "role=\"menuitemradio\"",
            "appearance=\"none\" role=\"menuitemradio\"",
        ),
    ] {
        page_menu_routes_the_choice(&shared);
    }
    for invalid in [
        source.replace("action=\"hide\"", "action=\"show\""),
        source.replace(
            "testId=\"open\"",
            "appearance=\"none\" role=\"menuitem\" testId=\"open\"",
        ),
    ] {
        let plan = contract::compile(&invalid).unwrap();
        let mut h = Host::new(&plan);
        h.apply(&Op::Open("/"));
        assert!(
            h.apply(&Op::Present).contains("UIKit requires"),
            "{invalid}"
        );
    }
    for face in ["", "appearance=\"none\" ", "backgroundMaterial=\"glass\" "] {
        page_menu_routes_the_choice(
            &source.replace("testId=\"open\"", &format!("{face}testId=\"open\"")),
        );
    }
}

fn page_menu_routes_the_choice(source: &str) {
    use crate::failure_tests::{Host, Op};
    use exact_engine_api::*;
    use exact_scene::{Authored, DialogPart, Invocation, NativeEvent, Role, Target};
    let plan = contract::compile(source).unwrap();
    let mut h = Host::new(&plan);
    let opened = h.apply(&Op::Open("/"));
    let taken = h.apply(&Op::Present);
    assert!(taken.starts_with("taken"), "{opened}, {taken}");
    let (open, menu, second) = (h.node("open"), h.node("menu"), h.node("Second"));
    let invocation = h.scene.row::<Invocation>(open).unwrap().0;
    assert_eq!(invocation.target, menu);
    assert_eq!(
        invocation.command,
        exact_scene::native_command("toggle-popover").unwrap()
    );
    assert_eq!(h.scene.role(menu), Some(Role::Menu));
    let target = |id| {
        Target::new(
            h.scene.header.revision,
            id,
            h.scene.item(id).unwrap().node.generation,
        )
    };
    assert!(h.scene.accepts_target(&target(open)));
    assert_eq!(h.scene.row::<DialogPart>(second).unwrap().0.owner, menu);
    assert_eq!(
        h.scene.row::<DialogPart>(second).unwrap().0.part,
        if source.contains("popovertargetaction") {
            4
        } else {
            6
        }
    );
    let checked = |h: &Host| {
        h.scene.row::<Authored>(second).unwrap().0.state & exact_scene::state::CHECKED != 0
    };
    assert!(!checked(&h));
    assert_eq!(
        h.engine.post(Event::Native {
            target: target(second),
            kind: NativeEvent::Activate,
            request: 0,
            value: String::new(),
        }),
        Verdict::Queued
    );
    assert_eq!(h.engine.run(), Verdict::Accepted);
    assert!(h.apply(&Op::Present).starts_with("taken"));
    assert_eq!(checked(&h), source.contains("aria-checked"));
}

#[test]
fn a_page_button_opens_a_menu_with_submenus() {
    use crate::failure_tests::{Host, Op};
    use exact_scene::{DialogPart, Invocation, Text};
    let source = r#"component App:
  state picked = "none"
  action move(deck: string):
    picked = deck
  view:
    main:
      button "Actions" popovertarget="card-menu" testId="open"
      column id="card-menu" popover="auto" role="menu" testId="menu":
        button "Move to deck" popovertarget="deck-menu" testId="row"
      column id="deck-menu" popover="auto" role="menu" testId="submenu":
        button "Core" press=move("core") popovertarget="deck-menu" popovertargetaction="hide" testId="core"
      text picked testId="picked"
"#;
    let row = r#"        button "Move to deck" popovertarget="deck-menu" testId="row"
"#;
    let from = source.find("      column id=\"deck-menu\"").unwrap();
    let submenu = &source[from..source.find("      text picked").unwrap()];
    let indent = |text: &str| {
        let lines = text.lines().map(|line| format!("  {line}\n"));
        lines.collect::<String>()
    };
    let without = source.replace(submenu, "");
    let inside = format!("{row}{}", indent(submenu));
    let section = format!("        column role=\"group\":\n{}", indent(&inside));
    for source in [
        source.to_owned(),
        source.replace(
            "\"deck-menu\" popovertargetaction",
            "\"card-menu\" popovertargetaction",
        ),
        source.replace(
            row,
            &format!("{row}        button \"Also move\" popovertarget=\"deck-menu\"\n"),
        ),
        source.replace(
            submenu,
            &format!("{submenu}      button \"Decks\" popovertarget=\"deck-menu\"\n"),
        ),
        without.replace(row, &inside),
        without.replace(row, &section),
    ] {
        let plan = contract::compile(&source).unwrap();
        let mut h = Host::new(&plan);
        let opened = h.apply(&Op::Open("/"));
        let taken = h.apply(&Op::Present);
        assert!(taken.starts_with("taken"), "{opened}, {taken}\n{source}");
        let [open, menu, row, submenu, core] =
            ["open", "menu", "row", "submenu", "core"].map(|name| h.node(name));
        let target = |id| h.scene.row::<Invocation>(id).unwrap().0.target;
        let owner = |id| h.scene.row::<DialogPart>(id).unwrap().0.owner;
        assert_eq!((target(open), owner(row)), (menu, menu));
        assert_eq!((target(row), owner(core)), (submenu, submenu));
        h.apply(&Op::Press("core"));
        assert!(h.apply(&Op::Present).starts_with("taken"));
        let picked = h.node("picked");
        assert_eq!(h.scene.row::<Text>(picked).unwrap().1, "core");
    }
    // The first menu keeps another row while the one with the submenu is away.
    let away = source.replace(
        "\"deck-menu\" popovertargetaction",
        "\"card-menu\" popovertargetaction",
    );
    let away = away.replace(
        row,
        &format!(
            "        button \"Top\" press=move(\"top\") popovertarget=\"card-menu\" popovertargetaction=\"hide\" testId=\"top\"\n        if picked != \"top\":\n  {row}"
        ),
    );
    let plan = contract::compile(&away).unwrap();
    let mut h = Host::new(&plan);
    h.apply(&Op::Open("/"));
    assert!(h.apply(&Op::Present).starts_with("taken"));
    h.apply(&Op::Press("top"));
    let taken = h.apply(&Op::Present);
    assert!(taken.starts_with("taken"), "{taken}\n{away}");
    for invalid in [
        source.replace(row, &row.replace("deck-menu", "other")),
        source.replace(
            submenu,
            &format!("{submenu}        button \"Back\" popovertarget=\"card-menu\"\n"),
        ),
        source.replace(submenu, &submenu.repeat(2)),
    ] {
        let plan = contract::compile(&invalid).unwrap();
        let mut h = Host::new(&plan);
        h.apply(&Op::Open("/"));
        let refused = h.apply(&Op::Present);
        assert!(refused.contains("UIKit requires"), "{refused}\n{invalid}");
    }
}

#[test]
fn a_menu_row_names_the_dialog_it_opens() {
    use crate::failure_tests::{Host, Op};
    use exact_scene::{Dialog, DialogPart, Invocation, Text};
    let source = r#"component App:
  state asked = 0
  action ask:
    asked = asked + 1
  view:
    main:
      button "Options" popovertarget="item" testId="open"
      column id="item" popover="auto" role="menu" testId="menu":
        column role="group" aria-label="Item":
          button "Delete" commandfor="confirm" command="show-modal" destructive=true testId="row"
      dialog id="confirm" role="alertdialog" aria-label="Delete this item?" testId="dialog":
        text "It cannot be undone."
        button "Cancel" commandfor="confirm" command="close"
        button "Remove" commandfor="confirm" command="close" press=ask
      text asked testId="asked"
"#;
    for face in ["", "press=ask ", "press=ask appearance=\"none\" "] {
        let source = source.replace(
            "commandfor=\"confirm\" command=\"show",
            &format!("{face}commandfor=\"confirm\" command=\"show"),
        );
        let plan = contract::compile(&source).unwrap();
        let mut h = Host::new(&plan);
        let opened = h.apply(&Op::Open("/"));
        let taken = h.apply(&Op::Present);
        assert!(taken.starts_with("taken"), "{face}: {opened}, {taken}");
        let (menu, row, dialog) = (h.node("menu"), h.node("row"), h.node("dialog"));
        let part = h.scene.row::<DialogPart>(row).unwrap().0;
        assert_eq!((part.owner, part.part, part.style), (menu, 4, 2), "{face}");
        let command = h.scene.row::<Invocation>(row).unwrap().0;
        assert_eq!(command.target, dialog, "{face}");
        assert_eq!(
            command.command,
            exact_scene::native_command("show-modal").unwrap()
        );
        assert_eq!(h.scene.row::<Dialog>(dialog).unwrap().0.kind, 0);
        if face.is_empty() {
            continue;
        }
        h.apply(&Op::Press("row"));
        assert!(h.apply(&Op::Present).starts_with("taken"));
        let asked = h.node("asked");
        assert_eq!(h.scene.row::<Text>(asked).unwrap().1, "1", "{face}");
    }
    let close = source.replace("command=\"show-modal\"", "command=\"close\"");
    let plan = contract::compile(&close).unwrap();
    let mut h = Host::new(&plan);
    h.apply(&Op::Open("/"));
    assert!(h.apply(&Op::Present).contains("UIKit requires"));
}

/// The menu of a hold belongs to the visit that showed it.
#[test]
fn a_button_acts_on_a_tap_and_keeps_its_menu_for_a_hold() {
    use crate::failure_tests::{Host, Op};
    use exact_engine_api::*;
    use exact_scene::{Authored, ContextMenu, Invocation, NativeEvent, Target};
    let source = r#"routes nav:
  home "/"
  detail "/detail"
component App:
  state at = "C"
  action go(to: string):
    at = to
  action next:
    nav = push(nav, "/detail")
  action close:
    nav = back(nav)
  view:
    main:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header:
            h2 "Page"
            button "Back" press=go("B") contextPopover="history" testId=`${e.name}-back`
          column id="history" popover="auto" role="menu" testId=`${e.name}-menu`:
            for page in ["B", "A"] key=page:
              button role="menuitemradio" aria-checked=(at == page) press=go(page) popovertarget="history" popovertargetaction="hide" testId=`${e.name}-${page}`:
                text page
          button "Next" press=next testId=`${e.name}-next`
          button "Close" press=close testId=`${e.name}-close`
"#;
    let row = source.replace("            h2 \"Page\"\n", "");
    for (source, legal) in [
        (source.to_owned(), true),
        (
            source.replace("main:", "main navigationKey=`${top(nav).id}`:").replace(
                "            h2 \"Page\"\n            button",
                "            row role=\"group\":\n              h2 \"Page\"\n              button",
            ),
            true,
        ),
        // A page's buttons share the menu that is in none of their boxes.
        (row.replace("header:", "column:"), true),
        (
            row.replace("header:", "column:")
                .replace("            button \"Back\"", "          button \"Back\"")
                .replace("          column:\n", ""),
            true,
        ),
        (
            source.replace("contextPopover=\"history\"", "contextPopover=\"other\""),
            false,
        ),
        (
            row.replace("header:", "column:").replace(
                "button \"Next\"",
                "button \"Next\" contextPopover=\"history\"",
            ),
            true,
        ),
    ] {
        let mut h = Host::new(&contract::compile(&source).unwrap());
        let opened = h.apply(&Op::Open("/"));
        let taken = h.apply(&Op::Present);
        assert_eq!(
            taken.starts_with("taken"),
            legal,
            "{source}: {opened}, {taken}"
        );
        if !legal {
            assert!(taken.contains(super::POPOVER_ERR), "{source}: {taken}");
            continue;
        }
        let back = h.node("home-back");
        if source.contains("row role=") {
            let item = h.scene.row::<exact_scene::ChromeItem>(back).unwrap().0;
            assert_eq!(item.flags & ((1 << 26) | 1), 1);
        }
        let menu = h.node("home-menu");
        assert_eq!(h.scene.row::<ContextMenu>(back).unwrap().0.target, menu);
        assert!(h.scene.row::<Invocation>(back).is_none());
        let next = h.node("home-next");
        let next = h.scene.row::<ContextMenu>(next);
        let shares = source.contains("\"Next\" contextPopover");
        assert_eq!(next.map(|(row, _)| row.target), shares.then_some(menu));

        let rows = ["home-B", "home-A"].map(|name| h.node(name));
        let checked = |h: &Host| {
            rows.map(|id| {
                h.scene.row::<Authored>(id).unwrap().0.state & exact_scene::state::CHECKED != 0
            })
        };
        let choose = |h: &mut Host, target| {
            let posted = h.engine.post(Event::Native {
                target,
                kind: NativeEvent::Activate,
                request: 0,
                value: String::new(),
            });
            (posted == Verdict::Queued).then(|| h.engine.run())
        };
        let target = |h: &Host, id| {
            let generation = h.scene.item(id).unwrap().node.generation;
            Target::new(h.scene.header.revision, id, generation)
        };
        h.apply(&Op::Press("home-back"));
        assert!(h.apply(&Op::Present).starts_with("taken"));
        assert_eq!(checked(&h), [true, false]);
        let chosen = target(&h, rows[1]);
        assert_eq!(choose(&mut h, chosen), Some(Verdict::Accepted));
        assert!(h.apply(&Op::Present).starts_with("taken"));
        assert_eq!(checked(&h), [false, true]);

        h.apply(&Op::Press("home-next"));
        assert!(h.apply(&Op::Present).starts_with("taken"));
        let old = h.node("detail-B");
        let stale = target(&h, old);
        for press in ["detail-close", "home-next"] {
            h.apply(&Op::Press(press));
            assert!(h.apply(&Op::Present).starts_with("taken"));
        }
        assert_ne!(choose(&mut h, stale), Some(Verdict::Accepted));
        h.apply(&Op::Present);
        assert_eq!(checked(&h), [false, true]);
    }
}

/// The native bar covers the button of a tab, which still opens its menu and takes a drop.
#[test]
fn a_tab_under_the_native_bar_opens_its_menu_and_takes_a_drop() {
    use crate::failure_tests::{Host, Op};
    use exact_engine_api::*;
    use exact_scene::{ContextMenu, NativeEvent, Target};
    let source = r#"routes nav:
  tab library "/"
  tab review "/review"
component App:
  state log = "start"
  action pick(name: string):
    nav = select(nav, name)
  action add(word: string):
    log = `${log} ${word}`
  view:
    main height="100%" navigationKey=`${top(nav).id}`:
      column flex=1 navigationKey=`${top(nav).id}`:
        text log testId="log"
        text (nav.tab) testId="tab"
      column id="options" popover="auto" role="menu" testId="options":
        button "Settings" press=add("settings") popovertarget="options" popovertargetaction="hide"
      row role="tablist":
        button role="tab" aria-selected=(nav.tab == "library") press=pick("library"):
          image "symbol:book"
          text "Library"
        button role="tab" aria-selected=(nav.tab == "review") press=pick("review") contextmenu=add("aim") contextPopover="options" dropAccept="x-exact/card" dragenter=add("enter") drop=add("drop") testId="review":
          image "symbol:star"
          text "Review"
"#;
    let without = source.replace("press=pick(\"review\") ", "");
    let mut h = Host::new(&contract::compile(&without).unwrap());
    h.apply(&Op::Open("/"));
    assert!(h.apply(&Op::Present).contains(super::POPOVER_ERR));

    for disabled in [false, true] {
        let tab = format!("testId=\"review\" disabled={disabled}");
        let source = source.replace("testId=\"review\"", &tab);
        let mut h = Host::new(&contract::compile(&source).unwrap());
        h.apply(&Op::Open("/"));
        let taken = h.apply(&Op::Present);
        assert!(taken.starts_with("taken"), "{taken}");
        let review = h.node("review");
        assert!(h.scene.inert(review), "the bar covers its row");
        let menu = h
            .scene
            .row::<ContextMenu>(review)
            .map(|(row, _)| row.target);
        assert_eq!(menu, Some(h.node("options")));
        let drop = "x-exact/card\n1\n1\n1\n1\nc1";
        for (kind, value) in [
            (NativeEvent::Contextmenu, ""),
            (NativeEvent::LocalEnter, drop),
            (NativeEvent::LocalDropPreviewed, drop),
        ] {
            let generation = h.scene.item(review).unwrap().node.generation;
            h.engine.post(Event::Native {
                target: Target::new(h.scene.header.revision, review, generation),
                kind,
                request: 0,
                value: value.into(),
            });
            h.engine.run();
            h.apply(&Op::Present);
        }
        let (log, tab) = (h.node("log"), h.node("tab"));
        let shown = |id| &*h.scene.row::<exact_scene::Text>(id).unwrap().1;
        let heard = ["start aim enter drop", "start"][usize::from(disabled)];
        assert_eq!([shown(log), shown(tab)], [heard, "library"]);
    }
}

#[test]
fn removing_the_last_action_leaves_a_live_page_with_an_empty_menu() {
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r#"component App:
  state done = false
  action finish:
    done = true
  view:
    main:
      button "More" popovertarget="choices"
      column id="choices" popover="auto" role="menu":
        view role="separator" testId="line"
        if !done:
          button role="menuitem" press=finish popovertarget="choices" popovertargetaction="hide" testId="last" aria-label="Finish":
            image "symbol:checkmark"
            text "Done"
            text "Save changes"
        hr testId="rule"
      hr testId="outside"
      text (done ? "Saved" : "Ready") testId="status"
"#,
    ).unwrap();
    let mut h = Host::new(&plan);
    h.apply(&Op::Open("/"));
    let first = h.apply(&Op::Present);
    assert!(first.starts_with("taken"), "{first}");
    for line in ["line", "rule"] {
        let node = h.node(line);
        assert_eq!(h.scene.role(node), Some(exact_scene::Role::Separator));
    }
    let outside = h.node("outside");
    assert!(h.scene.row::<exact_scene::Authored>(outside).is_none());
    let last = h.node("last");
    assert_eq!(h.scene.name(last).as_deref(), Some("Finish"));
    h.apply(&Op::Press("last"));
    assert!(h.apply(&Op::Present).starts_with("taken"));
    let status = h.node("status");
    assert_eq!(h.scene.row::<exact_scene::Text>(status).unwrap().1, "Saved");
}

#[test]
fn a_page_menu_publishes_its_title_sections_and_order() {
    use crate::failure_tests::{Host, Op};
    use exact_scene::{DialogPart, Invocation, Role};
    let source = r#"component App:
  state picked = "title"
  action pick(v: string):
    picked = v
  view:
    column:
      button "Sort" popovertarget="m" menuOrder=(picked == "title" ? "fixed" : picked == "date" ? "priority" : "automatic") testId="open"
      column id="m" role="menu" popover="auto" aria-label=`Sorting by ${picked}` testId="menu":
        row role="group" aria-label="Library" testId="library":
          button press=pick("title") popovertarget="m" popovertargetaction="hide" testId="title" flex-direction=(picked == "date" ? "column" : "row"):
            text "Title"
            text "A to Z"
          hr testId="rule"
          button press=pick("date") popovertarget="m" popovertargetaction="hide" testId="date":
            text "Date"
            text "Newest"
            image "symbol:sf/calendar" alt=""
        column role="group" aria-labelledby="mine" testId="presets":
          text "Your presets" id="mine"
          button press=pick("any") popovertarget="m" popovertargetaction="hide" testId="any" appearance="none" flex-direction="row":
            image "symbol:sf/folder" alt="Folder"
            text "Any"
            text "folder"
        button popovertarget="n" testId="more" flex-direction="row":
          text "Other"
          text "orders"
      column id="n" role="menu" popover="auto":
        button "Size" press=pick("size") popovertarget="n" popovertargetaction="hide"
      button press=pick("title") testId="outside" flex-direction="row":
        text "First"
        text "Second"
"#;
    for (from, to) in [
        ("action=\"hide\" testId=\"date\"", "action=\"show\""),
        ("id=\"mine\"", "id=\"other\""),
        ("aria-labelledby=\"mine\"", "aria-label=\"Mine\""),
    ] {
        assert!(source.contains(from), "{from}");
        let refused = source.replace(from, to);
        let mut h = Host::new(&contract::compile(&refused).unwrap());
        h.apply(&Op::Open("/"));
        assert!(h.apply(&Op::Present).contains("UIKit requires"), "{to}");
    }

    let mut h = Host::new(&contract::compile(source).unwrap());
    h.apply(&Op::Open("/"));
    let taken = h.apply(&Op::Present);
    assert!(taken.starts_with("taken"), "{taken}");
    let (open, menu) = (h.node("open"), h.node("menu"));
    for (group, title) in [("library", Some("Library")), ("presets", None)] {
        let group = h.node(group);
        assert_eq!(h.scene.role(group), Some(Role::Group));
        assert_eq!(h.scene.parent(group), Some(menu));
        let state = h.scene.row::<exact_scene::Authored>(group).unwrap().0.state;
        assert_eq!(
            state & exact_scene::state::HORIZONTALGROUP != 0,
            group == h.node("library")
        );
        assert_eq!(
            h.scene
                .row::<exact_scene::Label>(group)
                .map(|(_, s)| s.as_str()),
            title
        );
    }
    let rule = h.node("rule");
    assert_eq!(h.scene.role(rule), Some(Role::Separator));
    let presets = h.node("presets");
    let heading = h.scene.item(presets).unwrap().children[0];
    assert_eq!(
        h.scene.row::<exact_scene::Text>(heading).unwrap().1,
        "Your presets"
    );
    let any = h.node("any");
    assert_eq!(
        h.scene.item(any).unwrap().node.kind,
        exact_scene::Kind::Pressable as u32
    );
    // Only a written row joins two texts. The symbol after the texts of a block does not.
    let horizontal = |h: &mut Host, id: &str| {
        let node = h.node(id);
        let face = h.scene.row::<exact_scene::ButtonFace>(node);
        face.is_some_and(|(face, _)| face.flags & 256 != 0)
    };
    assert!(horizontal(&mut h, "any") && horizontal(&mut h, "more"));
    assert!(!horizontal(&mut h, "outside"));
    for (choice, order) in [("title", 1), ("date", 2), ("any", 0), ("title", 1)] {
        let row = h.node(choice);
        assert_eq!(h.scene.row::<DialogPart>(row).unwrap().0.owner, menu);
        h.apply(&Op::Press(choice));
        h.apply(&Op::Present);
        let opener = h.scene.row::<Invocation>(open).unwrap().0;
        assert_eq!((opener.target, opener.menu_order), (menu, order));
        assert!(!horizontal(&mut h, "date"));
        assert_eq!(horizontal(&mut h, "title"), choice != "date");
        assert_eq!(h.scene.name(menu), Some(format!("Sorting by {choice}")));
        assert_eq!(h.scene.name(open).as_deref(), Some("Sort"));
    }
}

#[test]
fn a_link_changes_its_menu_order_without_a_new_menu() {
    use crate::failure_tests::{Host, Op};
    use exact_scene::ContextMenu;
    let source = r#"routes nav:
  home "/"
component App:
  state aimed = ""
  state fixed = true
  action aim(item: string):
    aimed = item
  action flip:
    fixed = !fixed
  view:
    main navigationBack="back":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          button "Flip" press=flip testId="flip"
          link href="/" contextmenu=aim("Lake") contextPopover="card" menuOrder=(fixed ? "fixed" : "priority") testId="lake":
            text "Lake"
          column id="card" popover="auto" role="menu" testId="root":
            button press=flip popovertarget="card" popovertargetaction="hide":
              text "Save"
            button popovertarget="inner":
              text "Collections"
            column id="inner" popover="auto" role="menu":
              column role="group" aria-label="Trips":
                button press=flip popovertarget="inner" popovertargetaction="hide":
                  text "Trip"
                hr
                button press=flip popovertarget="inner" popovertargetaction="hide":
                  text "Route"
"#;
    let mut h = Host::new(&contract::compile(source).unwrap());
    h.apply(&Op::Open("/"));
    let taken = h.apply(&Op::Present);
    assert!(taken.starts_with("taken"), "{taken}");
    let (link, menu) = (h.node("lake"), h.node("root"));
    for order in [1, 2, 1] {
        let row = h.scene.row::<ContextMenu>(link).unwrap().0;
        assert_eq!((row.target, row.menu_order), (menu, order));
        h.apply(&Op::Press("flip"));
        h.apply(&Op::Present);
    }
}

#[test]
fn an_open_row_menu_follows_its_row() {
    use crate::failure_tests::{Host, Op};
    use exact_engine_api::*;
    use exact_scene::{Invocation, NativeEvent, Target};
    let plan = contract::compile(
        r#"component App:
  state rows = ["A", "B"]
  state saved = ""
  action save(id: string):
    saved = `${saved}${id}`
  action set(next: string[]):
    rows = next
  view:
    column:
      for id in rows key=id:
        row:
          button "More" popovertarget=`menu-${id}` testId=`more-${id}`
          column id=`menu-${id}` popover="auto" role="menu" testId=`menu-${id}`:
            button "Save" press=save(id) popovertarget=`menu-${id}` popovertargetaction="hide" testId=`save-${id}`
      button "Move" press=set(["B", "A"]) testId="move"
      button "Remove" press=set(["A"]) testId="remove"
      text `saved=${saved}` testId="saved"
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.apply(&Op::Open("/"));
    assert!(host.apply(&Op::Present).starts_with("taken"));
    let [more, menu, save] = ["more-B", "menu-B", "save-B"].map(|name| host.node(name));
    let generation = host.scene.item(save).unwrap().node.generation;
    let choose = |host: &mut Host| {
        let target = Target::new(host.scene.header.revision, save, generation);
        let accepts = host.scene.accepts_target(&target);
        host.engine.post(Event::Native {
            target,
            kind: NativeEvent::Activate,
            request: 0,
            value: String::new(),
        });
        host.engine.run();
        host.apply(&Op::Present);
        let saved = host.node("saved");
        let text = host
            .scene
            .row::<exact_scene::Text>(saved)
            .unwrap()
            .1
            .clone();
        (accepts, text)
    };
    let opens = |host: &Host| host.scene.row::<Invocation>(more).map(|row| row.0.target);
    assert_eq!(opens(&host), Some(menu));

    host.apply(&Op::Press("move"));
    assert!(host.apply(&Op::Present).starts_with("taken"));
    assert_eq!(host.node("more-B"), more);
    assert_eq!(opens(&host), Some(menu));
    assert_eq!(choose(&mut host), (true, "saved=B".into()));

    host.apply(&Op::Press("remove"));
    assert!(host.apply(&Op::Present).starts_with("taken"));
    assert_eq!(opens(&host), None);
    assert_eq!(choose(&mut host), (false, "saved=B".into()));
}

/// Two pages in a stack with rows and a button for one menu, which `menu` places.
fn shared_menu_app(menu: &str) -> String {
    let column = r#"column id="rows" popover="auto" role="menu" testId="menu""#;
    let choice = r#"button press=choose popovertarget="rows" popovertargetaction="hide""#;
    let (inside, around) = match menu {
        "inside" => (format!("          {column}:\n"), String::new()),
        _ => (String::new(), format!("      {column}:\n")),
    };
    let body = |indent: &str| {
        format!(
            "{indent}{choice} testId=\"pick\":\n{indent}  text `Pick ${{aimed}}`\n\
             {indent}column role=\"group\" aria-label=\"More\":\n{indent}  {choice}:\n{indent}    text \"Other\"\n"
        )
    };
    let inside = if inside.is_empty() {
        inside
    } else {
        inside + &body("            ")
    };
    let around = if around.is_empty() {
        around
    } else {
        around + &body("        ")
    };
    format!(
        r#"routes nav:
  home "/"
  detail "/detail"
component App:
  state aimed = ""
  state items: string[] = []
  action aim(value: string):
    aimed = value
  action choose:
    aimed = `${{aimed}} chosen`
  action fill:
    items = ["First", "Second"]
  view:
    main:
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}`:
          for item in items key=item:
            link href="/detail" contextmenu=aim(item) contextPopover="rows" testId=item:
              text item
          button "Fill" press=fill testId="fill"
          if items.length > 0:
            row:
              button popovertarget="rows" testId="open":
                text "Open"
{inside}{around}"#
    )
}

#[test]
fn rows_and_a_button_share_one_menu_that_waits_for_them() {
    use crate::failure_tests::{Host, Op};
    use exact_scene::{ContextMenu, DialogPart, Invocation};
    for (place, opener) in [
        ("inside", r#"link href="/detail""#),
        ("around", r#"link href="/detail""#),
        ("inside", "row"),
        ("around", "column"),
    ] {
        let source = shared_menu_app(place).replace(r#"link href="/detail""#, opener);
        let plan = contract::compile(&source).unwrap();
        let mut h = Host::new(&plan);
        h.apply(&Op::Open("/"));
        let empty = h.apply(&Op::Present);
        assert!(empty.starts_with("taken"), "{place}: {empty}");
        h.apply(&Op::Press("fill"));
        let filled = h.apply(&Op::Present);
        assert!(filled.starts_with("taken"), "{place}: {filled}");
        let (menu, pick) = (h.node("menu"), h.node("pick"));
        for name in ["First", "Second"] {
            let link = h.node(name);
            assert_eq!(h.scene.row::<ContextMenu>(link).unwrap().0.target, menu);
        }
        let open = h.node("open");
        assert_eq!(h.scene.row::<Invocation>(open).unwrap().0.target, menu);
        let part = h.scene.row::<DialogPart>(pick).unwrap().0;
        assert_eq!((part.owner, part.part), (menu, 4));
        // Two menus of that name in one entry leave the rows without a certain target.
        let second = r#"column id="rows" popover="auto" role="menu":"#;
        let twice = source.replace(
            "          button \"Fill\"",
            &format!("          for n in [1, 2] key=n:\n            {second}\n              button press=choose popovertarget=\"rows\" popovertargetaction=\"hide\":\n                text \"Pick\"\n          button \"Fill\""),
        );
        let plan = contract::compile(&twice).unwrap();
        let mut h = Host::new(&plan);
        h.apply(&Op::Open("/"));
        h.apply(&Op::Present);
        h.apply(&Op::Press("fill"));
        let refused = h.apply(&Op::Present);
        assert!(refused.contains(super::POPOVER_ERR), "{place}: {refused}");
    }
}

#[test]
fn a_bar_button_opens_the_menu_in_its_own_box() {
    use crate::failure_tests::{Host, Op};
    let pair = |name: &str, pad: &str| {
        format!(
            r#"{pad}button "{name}" popovertarget="choices" testId="open {name}"
{pad}column id="choices" popover="auto" role="menu" testId="menu {name}":
{pad}  button "Pick" press=pick popovertarget="choices" popovertargetaction="hide"
"#
        )
    };
    let bar = pair("Bar", "              ");
    // The other menu is in a box of the page, or beside the header.
    for page in [
        format!("          column:\n{}", pair("Page", "            ")),
        pair("Page", "          "),
    ] {
        let source = format!(
            r#"routes nav:
  home "/"
component App:
  state last = ""
  action pick:
    last = "picked"
  view:
    main navigationBack="back":
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}`:
          header:
            h2 "Title"
            row:
{bar}{page}          text last
"#
        );
        let mut h = Host::new(&contract::compile(&source).unwrap());
        h.apply(&Op::Open("/"));
        let taken = h.apply(&Op::Present);
        assert!(taken.starts_with("taken"), "{taken}\n{source}");
        for name in ["Bar", "Page"] {
            let button = h.node(&format!("open {name}"));
            let bar = h.scene.row::<exact_scene::ChromeItem>(button).is_some();
            assert_eq!(bar, name == "Bar");
            let invocation = h.scene.row::<exact_scene::Invocation>(button).unwrap().0;
            let menu = h.node(&format!("menu {name}"));
            assert_eq!(invocation.target, menu, "{name}\n{source}");
        }
    }
}

/// UIKit and AppKit draw the header of a page in a bar and cover it. A layer written in the
/// header is presented over the page, so its buttons act. A button that the bar leaves out,
/// here a tab of a second tab list, does not.
#[test]
fn a_layer_in_a_covered_header_takes_the_press_of_its_buttons() {
    use crate::failure_tests::{Host, Op};
    let source = r#"routes nav:
  home "/"
component App:
  state edits = 0
  action edit:
    edits = edits + 1
  view:
    main navigationBack="back" width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` navigationBar="auto":
          header testId="header":
            h2 "Page"
            button "More" aria-haspopup="menu" popovertarget="more"
            row role="tablist":
              button "One" role="tab" aria-selected=true press=edit
            row role="tablist":
              button "Two" role="tab" aria-selected=true press=edit testId="aside"
            column id="more" popover="auto" role="menu":
              button "Edit" press=edit popovertarget="more" popovertargetaction="hide" testId="edit"
          text `${edits} edits` testId="edits"
"#;
    // UIKit has no `hint`.
    let mode = if cfg!(exact_host_appkit) {
        "hint"
    } else {
        "auto"
    };
    let panel = source
        .replace(" aria-haspopup=\"menu\"", "")
        .replace("\"auto\" role=\"menu\"", &format!("\"{mode}\""));
    let dialog = source
        .replace(
            "aria-haspopup=\"menu\" popovertarget=\"more\"",
            "command=\"show-modal\" commandfor=\"more\"",
        )
        .replace(
            "column id=\"more\" popover=\"auto\" role=\"menu\"",
            "dialog id=\"more\"",
        )
        .replace(" popovertarget=\"more\" popovertargetaction=\"hide\"", "");
    for source in [source, &panel, &dialog] {
        let plan = contract::compile(source).unwrap();
        let mut h = Host::new(&plan);
        let opened = h.apply(&Op::Open("/"));
        let taken = h.apply(&Op::Present);
        assert!(taken.starts_with("taken"), "{source}: {opened}, {taken}");
        let header = h.node("header");
        assert!(h.scene.row::<exact_scene::Covered>(header).is_some());
        // The host asks its scene before it sends a press.
        for (button, taken) in [("aside", false), ("edit", true)] {
            let node = h.node(button);
            let generation = h.scene.item(node).unwrap().node.generation;
            let target = exact_scene::Target::new(h.scene.header.revision, node, generation);
            assert_eq!(
                h.scene.accepts_target(&target),
                taken,
                "{button} in {source}"
            );
        }
        h.apply(&Op::Press("edit"));
        h.apply(&Op::Present);
        let edits = h.node("edits");
        assert_eq!(
            h.scene.row::<exact_scene::Text>(edits).unwrap().1,
            "1 edits"
        );
    }
}

#[test]
fn list_menu_resolves_the_panel_in_each_keyed_component() {
    use crate::failure_tests::{Host, Op};
    use exact_engine_api::{Engine, Event, Verdict};
    use exact_scene::{ContextMenu, NativeEvent, Target};
    let source = r#"component App:
  view:
    column:
      for name in ["x", "y"] key=name:
        Deck(name=name)
component Deck(name: string):
  state selected: string[] = []
  state saved = ""
  action archive(e: ListActionEvent):
    saved = e.keys.join(",")
  view:
    column:
      text saved testId=`saved-${name}-${saved}`
      column id="actions" role="menu" popover="auto" testId=`menu-${name}`:
        button "Archive" press=archive testId=`file-${name}` popovertarget="actions" popovertargetaction="hide"
      list virtualized=true bind=selected contextPopover="actions" height=60 testId=name:
        for id in ["A", "B"] key=id:
          row height=20 testId=`${name}-${id}`:
            text id
"#;
    let plan = contract::compile(source).unwrap();
    let mut h = Host::new(&plan);
    h.apply(&Op::Open("/"));
    let frame = h.apply(&Op::Present);
    assert!(frame.starts_with("taken"), "{frame}");
    for (list, menu) in [("x", "menu-x"), ("y", "menu-y")] {
        let name = list;
        let list = h.node(list);
        let menu = h.node(menu);
        assert_eq!(h.scene.row::<ContextMenu>(list).unwrap().0.target, menu);
        for (button, kind) in [
            (format!("{name}-A"), NativeEvent::Contextmenu),
            (format!("file-{name}"), NativeEvent::Activate),
        ] {
            let id = h.node(&button);
            let target = Target::new(
                h.scene.header.revision,
                id,
                h.scene.item(id).unwrap().node.generation,
            );
            assert_eq!(
                h.engine.post(Event::Native {
                    target,
                    kind,
                    request: 0,
                    value: String::new(),
                }),
                Verdict::Queued
            );
            assert_eq!(h.engine.run(), Verdict::Accepted);
            h.apply(&Op::Present);
        }
        h.node(&format!("saved-{name}-A"));
    }
}
