use super::*;
use exact_linux::{Held, Host};

const SOURCE: &str = r#"component App:
  state chosen = "small"
  state ticks = 0
  action choose(value: string):
    chosen = value
  action tick:
    ticks = ticks + 1
  view:
    column keydown=choose:
      button "Layout" popovertarget="layout" testId="open"
      button "Tick" press=tick aria-keyshortcuts="Escape" testId="tick"
      text chosen testId="selection"
      text `Ticks ${ticks}` testId="count"
      column id="layout" popover="auto" role="menu" position="absolute":
        button role="menuitem" popovertarget="size" aria-haspopup="menu" testId="more":
          text "Sizes"
          text "›" aria-hidden=true
      column id="size" popover="auto" role="menu" position="absolute" position-area="right span-bottom" aria-label="Sizes":
        button press=choose("small") role="menuitemradio" aria-checked=(chosen == "small") popovertarget="layout" popovertargetaction="hide" testId="small":
          text "Small"
        button press=choose("large") role="menuitemradio" aria-checked=(chosen == "large") popovertarget="layout" popovertargetaction="hide" testId="large":
          text "Large"
"#;

fn menu_host(source: &str, size: (u32, u32)) -> Host {
    let plan = contract::compile(source).unwrap();
    let mut host =
        Host::boot_product(plan, "/", (), (), size, exact_linux_api::desktop_links()).unwrap();
    host.frame().unwrap();
    host
}

#[test]
fn desktop_escape_and_back_dismiss_one_menu_per_press() {
    let mut host = menu_host(SOURCE, (360, 280));
    let plain = Held::default();
    let alt = Held { alt: true, ..plain };
    let levels = ["more", "large"].map(|id| host.find(id).unwrap());
    for (key, held) in [
        ("Escape", plain),
        ("BrowserBack", plain),
        ("ArrowLeft", alt),
    ] {
        for id in ["open", "more"] {
            host.press(host.find(id).unwrap()).unwrap();
            host.frame().unwrap();
        }
        for (repeat, expected) in [
            (true, [true, true]),
            (false, [true, false]),
            (true, [true, false]),
            (false, [false, false]),
        ] {
            host.stroke(key, held, repeat).unwrap();
            assert_eq!(host.stale(), !repeat, "{key}");
            let stage = host.stage();
            let shown = levels.map(|node| stage.controls.iter().any(|c| c.node == node));
            assert_eq!(shown, expected, "{key}, repeat={repeat}");
            host.present(stage).unwrap();
        }
    }
    assert_eq!(host.text("count").as_deref(), Some("Ticks 0"));
    assert_eq!(host.text("selection").as_deref(), Some("small"));
    host.stroke("Escape", plain, false).unwrap();
    host.frame().unwrap();
    assert_eq!(host.text("count").as_deref(), Some("Ticks 1"));
    assert_eq!(host.text("selection").as_deref(), Some("small"));
    host.stroke("BrowserBack", plain, false).unwrap();
    assert_eq!(host.text("selection").as_deref(), Some("BrowserBack"));
}

#[test]
fn seeded_hidden_menu_items_cannot_act() {
    let mut host = menu_host(SOURCE, (360, 280));
    let large = host.find("large").unwrap();
    assert!(!host.stage().controls.iter().any(|c| c.node == large));
    host.press(large).unwrap();
    host.frame().unwrap();
    assert_eq!(host.text("selection").as_deref(), Some("small"));
    for name in ["open", "more", "large"] {
        let n = host.find(name).unwrap();
        assert!(host.stage().controls.iter().any(|c| c.node == n), "{name}");
        host.press(n).unwrap();
        host.frame().unwrap();
    }
    assert_eq!(host.text("selection").as_deref(), Some("large"));
    assert!(!host.stage().controls.iter().any(|c| c.node == large));
}

#[test]
fn seeded_unsupported_menu_placement_refused_on_reload() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("app.json"),
        r#"{"name":"Menus","app":{"id":"org.exact.fixture.menus","name":"Menus"}}"#,
    )
    .unwrap();
    let plan = contract::compile(SOURCE).unwrap();
    let app = describe(root.path(), &plan, false).unwrap();
    decode(&encode(&app, &plan).unwrap()).unwrap();
    for (before, after) in [
        (
            r#""right span-bottom""#,
            r#"(ticks == 0 ? "top" : "bottom")"#,
        ),
        ("popover=\"auto\"", "popover=\"manual\""),
        // The `popover-commands` feature admits it.
        #[cfg(not(feature = "popover-commands"))]
        (
            "popovertargetaction=\"hide\"",
            "popovertargetaction=\"show\"",
        ),
    ] {
        let changed = contract::compile(&SOURCE.replace(before, after)).unwrap();
        assert!(describe(root.path(), &changed, false).is_err(), "{after}");
        assert!(decode(&encode(&app, &changed).unwrap()).is_err(), "{after}");
    }
}

#[test]
fn seeded_retarget_retires_the_menu_but_unrelated_state_does_not() {
    for (target, keep) in [
        (r#""layout""#, true),
        (r#"(ticks == 0 ? "layout" : "size")"#, false),
    ] {
        let source = SOURCE.replacen(
            r#"popovertarget="layout""#,
            &format!("popovertarget={target}"),
            1,
        );
        let mut host = menu_host(&source, (140, 103));
        let large = host.find("large").unwrap();
        let more = host.find("more").unwrap();
        for name in ["open", "more", "tick"] {
            host.press(host.find(name).unwrap()).unwrap();
            host.frame().unwrap();
        }
        let stage = host.stage();
        let rect = |n| stage.controls.iter().find(|c| c.node == n).map(|c| c.rect);
        assert_eq!(rect(large).is_some(), keep);
        if keep {
            let choice = rect(large).unwrap();
            let anchor = rect(more).unwrap();
            assert_eq!(choice.x, anchor.x + anchor.w);
            assert!(choice.y + choice.h <= 103);
            host.key(exact_linux::Key::Named("Escape")).unwrap();
            let stage = host.stage();
            assert!(!stage.controls.iter().any(|c| c.node == large));
            assert!(stage.controls.iter().any(|c| c.node == more));
            host.key(exact_linux::Key::Back).unwrap();
            assert!(!host.stage().controls.iter().any(|c| c.node == more));
        }
    }
}

#[test]
fn seeded_persistent_toolbar_cannot_keep_a_menu_across_tabs() {
    let source = r#"routes nav:
  tab home "/"
  tab saved "/saved"
component App:
  action pick(name: string):
    nav = select(nav, name)
  view:
    column width="100%" height="100%":
      main navigationBack="back" width="100%" flex=1:
        for e in stack(nav) key=e.id:
          column navigationKey=`${e.id}` position="absolute" inset=0 navigationBar="none":
            text e.name
      row:
        button "Home" press=pick("home") testId="home"
        button "Saved" press=pick("saved") testId="saved"
        button "Open" popovertarget="shared" testId="open"
      column id="shared" popover="auto" role="menu" position="absolute":
        button "Dismiss" role="menuitem" popovertarget="shared" popovertargetaction="hide" testId="close"
"#;
    let mut host = menu_host(source, (390, 410));
    for (action, visible) in [
        ("open", true),
        ("saved", false),
        ("open", true),
        ("home", false),
    ] {
        host.press(host.find(action).unwrap()).unwrap();
        host.frame().unwrap();
        assert_eq!(
            host.stage()
                .controls
                .iter()
                .any(|c| Some(c.node) == host.find("close")),
            visible,
            "{action}"
        );
    }
}

#[test]
fn seeded_disabled_or_ambiguous_target_must_not_dispatch() {
    for source in [
        SOURCE.replace(
            "press=choose(\"large\")",
            "disabled=true press=choose(\"large\")",
        ),
        SOURCE.replace(
            "column id=\"size\"",
            "column id=(ticks == 0 ? \"layout\" : \"size\")",
        ),
    ] {
        let mut host = menu_host(&source, (340, 400));
        for id in ["open", "more", "large"] {
            host.press(host.find(id).unwrap()).unwrap();
            host.frame().unwrap();
        }
        assert_eq!(host.text("selection").as_deref(), Some("small"));
    }
}

#[test]
fn a_button_in_any_visit_opens_and_closes_a_window_menu() {
    let source = r#"routes nav:
  home "/"
  item "/item"
component App:
  state count = 0
  action choose:
    count = count + 1
  view:
    column width="100%" height="100%":
      main navigationBack="back" width="100%" flex=1:
        for e in stack(nav) key=e.id:
          column navigationKey=`${e.id}` position="absolute" inset=0 navigationBar="none":
            button "Open" popovertarget="shared" testId=`open-${e.name}`
            link "Next" href="/item" testId=`next-${e.name}`
      text `Chosen ${count}` testId="count"
      column id="shared" popover="auto" role="menu" position="absolute":
        button "Choose" role="menuitem" press=choose popovertarget="shared" popovertargetaction="hide" testId="choice"
"#;
    let mut host = menu_host(source, (390, 410));
    for (count, page) in ["home", "item"].into_iter().enumerate() {
        for (action, visible, count) in [
            (format!("open-{page}"), true, count),
            ("choice".into(), false, count + 1),
            (format!("open-{page}"), true, count + 1),
            ("Escape".into(), false, count + 1),
        ] {
            if action == "Escape" {
                host.key(exact_linux::Key::Named("Escape")).unwrap();
            } else {
                host.press(host.find(&action).unwrap()).unwrap();
            }
            host.frame().unwrap();
            assert_eq!(
                host.text("count").as_deref(),
                Some(&*format!("Chosen {count}"))
            );
            assert_eq!(
                host.stage()
                    .controls
                    .iter()
                    .any(|c| Some(c.node) == host.find("choice")),
                visible,
                "{page} {action}"
            );
        }
        host.press(host.find(&format!("next-{page}")).unwrap())
            .unwrap();
        host.frame().unwrap();
    }
}

#[test]
fn a_window_submenu_closes_only_the_page_menu_that_opened_it() {
    let source = r#"routes nav:
  home "/"
  item "/item"
component App:
  state count = 0
  action choose:
    count = count + 1
  view:
    column width="100%" height="100%":
      main navigationBack="back" width="100%" flex=1:
        for e in stack(nav) key=e.id:
          column navigationKey=`${e.id}` position="absolute" inset=0 navigationBar="none":
            button "Layout" popovertarget="layout" testId=`open-${e.name}`
            link "Next" href="/item" testId=`next-${e.name}`
            column id="layout" popover="auto" role="menu" position="absolute":
              button "Sizes" role="menuitem" popovertarget="size" testId=`more-${e.name}`
      text `Chosen ${count}` testId="count"
      button "Sizes" popovertarget="size" testId="outside"
      column id="size" popover="auto" role="menu" position="absolute":
        button "Large" role="menuitem" press=choose popovertarget="layout" popovertargetaction="hide" testId="large"
"#;
    let mut host = menu_host(source, (390, 410));
    let mut count = 0;
    for page in ["home", "item"] {
        let press = |host: &mut Host, id: &str| {
            host.press(host.find(id).unwrap()).unwrap();
            host.frame().unwrap();
        };
        let shown = |host: &mut Host| {
            let stage = host.stage();
            [format!("more-{page}"), "large".into()].map(|id| {
                let node = host.find(&id);
                stage.controls.iter().any(|c| Some(c.node) == node)
            })
        };
        press(&mut host, &format!("open-{page}"));
        press(&mut host, &format!("more-{page}"));
        assert_eq!(shown(&mut host), [true, true], "{page}");
        press(&mut host, "large");
        count += 1;
        assert_eq!(shown(&mut host), [false, false], "{page}");
        assert_eq!(
            host.text("count"),
            Some(format!("Chosen {count}")),
            "{page}"
        );
        // Opened from the window, the submenu leads to no page's menu.
        press(&mut host, "outside");
        assert_eq!(shown(&mut host), [false, true], "{page}");
        press(&mut host, "large");
        assert_eq!(
            host.text("count"),
            Some(format!("Chosen {count}")),
            "{page}"
        );
        host.key(exact_linux::Key::Named("Escape")).unwrap();
        press(&mut host, &format!("next-{page}"));
    }
}

#[test]
fn an_open_menu_tracks_logical_alignment() {
    let source = r#"component App:
  state rtl = false
  action turn:
    rtl = !rtl
  view:
    column width="100%" align-items="center" direction=(rtl ? "rtl" : "ltr"):
      button "Open" direction="ltr" popovertarget="panel" testId="open" width=80 height=40
      column id="panel" popover="auto" role="menu" position="absolute" position-area="block-end span-inline-end" width=180 height=80:
        button "Turn" direction="ltr" role="menuitem" press=turn testId="turn" width=180 height=80
"#;
    let mut host = menu_host(source, (640, 480));
    let open = host.find("open").unwrap();
    let turn = host.find("turn").unwrap();
    host.press(open).unwrap();
    for rtl in [false, true, false] {
        host.frame().unwrap();
        let stage = host.stage();
        let rect = |node| stage.controls.iter().find(|c| c.node == node).unwrap().rect;
        let (button, menu) = (rect(open), rect(turn));
        assert_eq!(menu.y, button.y + button.h);
        assert_eq!(menu.x, button.x + if rtl { button.w - menu.w } else { 0 });
        host.press(turn).unwrap();
    }
}

#[test]
fn a_menu_opens_at_the_box_that_position_anchor_names() {
    let source = include_str!("anchors.contract");
    let page = "column width=400 height=400";
    assert!(source.contains(page));
    let mirrored = source.replace(page, &format!("{page} direction=\"rtl\""));
    for (source, rtl) in [(source, false), (&mirrored, true)] {
        let mut host = menu_host(source, (400, 400));
        // The place of a button from the edge where a line starts.
        let place = |host: &Host, name: &str| {
            let node = host.find(name).unwrap();
            let stage = host.stage();
            let rect = stage.controls.iter().find(|c| c.node == node).unwrap().rect;
            (if rtl { 400 - rect.x - rect.w } else { rect.x }, rect.y)
        };
        let press = |host: &mut Host, name: &str| {
            host.press(host.find(name).unwrap()).unwrap();
            host.frame().unwrap();
        };
        for (row, y) in [("A", 40), ("B", 80), ("A", 40)] {
            press(&mut host, &format!("open-{row}"));
            assert_eq!(place(&host, &format!("item-{row}")), (0, y));
            host.key(exact_linux::Key::Named("Escape")).unwrap();
            host.frame().unwrap();
        }
        press(&mut host, "open-late");
        assert_eq!(place(&host, "item-late"), (90, 120));
        // Without its box the open menu goes to the button.
        press(&mut host, "item-late");
        assert_eq!(place(&host, "item-late"), (0, 120));
        // A box outside its scroll port does not show.
        press(&mut host, "open-below");
        let (x, y) = place(&host, "open-below");
        assert_eq!(place(&host, "item-below"), (x, y + 40));
        host.key(exact_linux::Key::Named("Escape")).unwrap();
        host.frame().unwrap();
        // The box can lie in the button itself.
        press(&mut host, "open-inside");
        assert_eq!(place(&host, "item-inside"), (100, y + 80));
    }
}

#[test]
fn seeded_context_menus_are_admitted_where_a_window_draws_them() {
    let (dir, _) = super::app("hello");
    let source = SOURCE.replace(
        "text chosen testId=\"selection\"",
        "text chosen testId=\"selection\" contextmenu=tick contextPopover=\"layout\"",
    );
    assert_ne!(source, SOURCE);
    let plan = contract::compile(&source).unwrap();
    let app = describe(&dir, &plan, false).unwrap();
    decode(&encode(&app, &plan).unwrap()).unwrap();

    // Only the window with commands carries the code. An older presenter would never run the action.
    let header = |source: &str| {
        let source = source.replace(" aria-keyshortcuts=\"Escape\"", "");
        let plan = contract::compile(&source).unwrap();
        let app = describe(&dir, &plan, false).unwrap();
        let bytes = encode(&app, &plan).unwrap();
        let protocol = bytes[32..].split(|b| *b == b'\n').next().unwrap();
        let protocol = String::from_utf8(protocol.to_vec()).unwrap();
        (app.provider(&plan), protocol.contains("-context\""))
    };
    let action = source.replace(" contextPopover=\"layout\"", "");
    assert_eq!(header(SOURCE), (Provider::Plain, false));
    assert_eq!(header(&action), (Provider::Commands, true));
    assert_eq!(header(&source), (Provider::Commands, true));
}

#[test]
fn a_hint_is_admitted_with_its_delays() {
    let source = r#"component App:
  view:
    column:
      button "Save" interestfor="tip" aria-describedby="tip"
      text "Saves a copy" id="tip" role="tooltip" popover="hint" position-area="top"
      button "Layout" popovertarget="menu"
      column id="menu" popover="auto" role="menu":
        button "Small" role="menuitem"
"#;
    let root = tempfile::tempdir().unwrap();
    let describe = |source: &str, tooltips: &str| {
        let json = format!(r#"{{"app":{{"id":"org.example.hints","name":"Hints"}}{tooltips}}}"#);
        std::fs::write(root.path().join("app.json"), json).unwrap();
        let plan = contract::compile(source).unwrap();
        describe(root.path(), &plan, false).map(|app| (app, plan))
    };
    let delays = r#","web_tooltips":{"hover_delay_ms":200}"#;
    let (app, plan) = describe(source, delays).unwrap();
    let read = decode(&encode(&app, &plan).unwrap()).unwrap().0;
    assert_eq!(read.hint_delays, [Some(200), None]);
    describe(&source.replace(r#""hint""#, r#""manual""#), "").unwrap();
    let refused = |source: &str, tooltips: &str| describe(source, tooltips).unwrap_err();
    let error = refused(source, r#","web_tooltips":{"focus_delay_ms":65536}"#);
    assert!(error.contains("web_tooltips.focus_delay_ms"), "{error}");
    for settings in ["\"bad\"", "null", "[]"] {
        let error = refused(source, &format!(r#","web_tooltips":{settings}"#));
        assert!(error.contains("Check web_tooltips in app.json"), "{error}");
    }
    let named = source.replace("\"Layout\"", "\"Layout\" anchor-name=\"--layout\"");
    describe(&named, "").unwrap();
    let hint = named.replace(
        r#"popover="hint""#,
        r#"popover="hint" position-anchor="--layout""#,
    );
    let error = refused(&hint, "");
    assert!(error.contains("Remove position-anchor"), "{error}");
    let target = |value: &str| {
        let source = source.replace("popovertarget=\"menu\"", &format!("popovertarget={value}"));
        source.replace("  view:\n", "  state n = 0\n  view:\n")
    };
    describe(&target(r#"(n == 0 ? "menu" : "other")"#), "").unwrap();
    for (value, why) in [
        (r#""tip""#, "only `interestfor` opens a hint"),
        (
            r#"(n == 0 ? "menu" : "tip")"#,
            "only `interestfor` opens a hint",
        ),
        ("`menu${n}`", "can name a hint"),
    ] {
        let error = refused(&target(value), "");
        assert!(
            error.contains("popovertarget") && error.contains(why),
            "{error}"
        );
    }

    // An app without a hint carries no delays.
    let plain = source.replace(r#" interestfor="tip""#, "");
    let plain = plain.replace(r#" popover="hint" position-area="top""#, "");
    let (app, _) = describe(&plain, delays).unwrap();
    assert!(!serde_json::to_string(&app).unwrap().contains("hint_delays"));
}

#[test]
fn seeded_only_an_app_with_a_status_item_can_hide_its_window() {
    let (dir, _) = super::app("hello");
    let source = |item: &str| {
        format!(
            "component App:\n  action away:\n    hideWindow()\n  view:\n    column:\n      button{item} \"Away\" press=away\n"
        )
    };
    let read = |item: &str| {
        let plan = contract::compile(&source(item)).unwrap();
        describe(&dir, &plan, false).map(|app| (app, plan))
    };
    let refusal = read("").err().unwrap();
    assert!(
        refusal.contains("put -exact-menu=\"status\" on a button"),
        "{refusal}"
    );
    assert!(read(" -exact-menu=\"file\"").is_err());
    let (app, plan) = read(" -exact-menu=\"status\"").unwrap();
    assert_eq!(app.provider(&plan).runner(), "exact-linux-commands");
    decode(&encode(&app, &plan).unwrap()).unwrap();
}

#[test]
fn seeded_a_press_that_renames_its_button_still_opens_and_closes_its_menu() {
    let source = r#"component App:
  state name = "Options"
  state first = true
  state saved = "nothing"
  action rename:
    name = name == "Options" ? "Choices" : "Options"
  action swap:
    first = false
  action save:
    saved = name
  view:
    column:
      button name press=rename popovertarget="tools" testId="open"
      if first:
        button "Swap" press=swap popovertarget="tools" testId="swap"
      else:
        button "Swapped" popovertarget="tools"
      text saved testId="saved"
      column id="tools" popover="auto" role="menu" position="absolute":
        button "Save" role="menuitem" press=save popovertarget="tools" popovertargetaction="hide" testId="save"
"#;
    let mut host = menu_host(source, (360, 280));
    let save = host.find("save").unwrap();
    let mut press = |id: &str| {
        host.press(host.find(id).unwrap()).unwrap();
        let stage = host.stage();
        let shown = stage.controls.iter().any(|c| c.node == save);
        host.present(stage).unwrap();
        (shown, host.text("saved").unwrap())
    };
    let nothing = |shown| (shown, "nothing".to_owned());
    assert_eq!(press("open"), nothing(true));
    assert_eq!(press("open"), nothing(false), "the same button closes it");
    assert_eq!(press("open"), nothing(true));
    assert_eq!(press("save"), (false, "Choices".to_owned()));
    // The action replaces the button, so nothing opens for the new one.
    assert!(!press("swap").0);
}

/// A date picker beside its field, as in the guide.
const PANEL: &str = r#"component App:
  state day = "none"
  action pick(name: string):
    day = name
  view:
    column width=400 height=300 align-items="flex-start":
      row anchor-name="--start" width=300 height=40:
        text `Day ${day}` testId="day"
        button "Choose" popovertarget="calendar" testId="open"
      button "Close" popovertarget="calendar" popovertargetaction="hide" testId="outer"
      column id="calendar" popover="auto" position-anchor="--start" width=200 height=120:
        input aria-label="Filter" testId="filter"
        button "Monday" press=pick("Monday") testId="monday"
"#;

#[cfg(feature = "shortcut-menu")]
#[test]
fn a_panel_opens_at_its_box_and_closes_by_its_kind() {
    for (kind, stays) in [("auto", false), ("manual", true)] {
        let mut host = menu_host(
            &PANEL.replace("\"auto\"", &format!("\"{kind}\"")),
            (400, 300),
        );
        let [open, outer, monday] = ["open", "outer", "monday"].map(|id| host.find(id).unwrap());
        let shown = |host: &mut Host| {
            host.frame().unwrap();
            host.stage().controls.iter().any(|c| c.node == monday)
        };
        let press = |host: &mut Host, node| {
            host.press(node).unwrap();
            shown(host)
        };
        assert!(
            !press(&mut host, outer),
            "{kind}: a closed panel stays closed"
        );
        assert!(press(&mut host, open));
        assert!(press(&mut host, monday), "{kind}: a choice leaves it open");
        assert_eq!(host.text("day").as_deref(), Some("Day Monday"));
        assert!(
            !press(&mut host, outer),
            "{kind}: a button outside closes it"
        );
        assert!(press(&mut host, open));
        assert!(!press(&mut host, open), "{kind}: its own button closes it");
        press(&mut host, open);
        host.key(exact_linux::Key::Named("Escape")).unwrap();
        assert_eq!(shown(&mut host), stays, "{kind}");
    }
}

#[test]
fn a_panel_is_admitted_where_a_window_shows_one() {
    let (dir, _) = super::app("hello");
    let read = |source: &str| {
        let plan = contract::compile(source).unwrap();
        describe(&dir, &plan, false).map(|app| {
            let bytes = encode(&app, &plan).unwrap();
            decode(&bytes).unwrap();
            let protocol = bytes[32..].split(|b| *b == b'\n').next().unwrap().to_vec();
            let named = String::from_utf8(protocol).unwrap().contains("-panels\"");
            (app.provider(&plan), named)
        })
    };
    // Only the window with commands carries the code, and a menu needs none of it.
    assert_eq!(read(PANEL), Ok((Provider::Commands, true)));
    let menu = PANEL.replace("popover=\"auto\"", "popover=\"auto\" role=\"menu\"");
    let menu = menu.replace(
        "        input aria-label=\"Filter\" testId=\"filter\"\n",
        "",
    );
    assert_eq!(read(&menu), Ok((Provider::Plain, false)));
    let spaced = menu.replace("\"menu\"", "\" menu \"");
    assert_eq!(read(&spaced), Ok((Provider::Plain, false)));
    for attributes in [
        "popover=\"manual\"",
        "popover=\"auto\" role=\"dialog\" aria-label=\"Day\"",
        "popover=\"auto\" background-color=\"#ffffff\" position-area=\"right\"",
    ] {
        read(&PANEL.replace("popover=\"auto\"", attributes)).unwrap();
    }
    for (from, to) in [
        ("popover=\"auto\"", "popover=\"hint\""),
        ("popover=\"auto\"", "popover=\"auto\" role=\"tooltip\""),
        ("popover=\"auto\"", "popover=\"manual\" role=\"menu\""),
        // The window reads each word of a role, so the build does too.
        (
            "popover=\"auto\"",
            "popover=\"manual\" role=\" menu dialog\"",
        ),
        (
            "popover=\"auto\"",
            "popover=\"auto\" role=\"tooltip dialog\"",
        ),
        (
            "popover=\"auto\"",
            "popover=\"auto\" role=(day == \"none\" ? \"menu\" : \"dialog\")",
        ),
        // The `popover-commands` feature admits it.
        #[cfg(not(feature = "popover-commands"))]
        (
            "popovertargetaction=\"hide\"",
            "popovertargetaction=\"show\"",
        ),
        (
            "popovertarget=\"calendar\" testId",
            "popovertarget=\"calendar\" aria-haspopup=\"menu\" press=pick(\"\") href=\"/\" testId",
        ),
    ] {
        let source = PANEL.replace(from, to);
        assert_ne!(source, PANEL);
        let Ok(plan) = contract::compile(&source) else {
            continue;
        };
        let error = describe(&dir, &plan, false).err().expect(to).to_string();
        assert!(
            error.contains("popover=\"auto\"") && error.contains("popovertarget"),
            "{to}: {error}"
        );
        assert!(error.contains("`interestfor`"), "{to}: {error}");
    }
}
