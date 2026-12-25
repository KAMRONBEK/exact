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
        ("right span-bottom", "top"),
        ("popover=\"auto\"", "popover=\"manual\""),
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
