//! Which popovers an action can open and close on Linux, and what the build says of the others.
use exact_linux_api::{describe, popover_actions, Provider};

const PAGE: &str = r#"component App:
  state shown = false
  action open(name: string):
    showPopover("card", source="here")
  action flip:
    togglePopover("card")
  action close:
    hidePopover("card")
  action told(e: ToggleEvent):
    shown = e.newState == "open"
  view:
    column:
      button "Open" id="here" press=open("card")
      button "Close" press=close
      button "Flip" press=flip
      column id="card" popover="auto" toggle=told:
        text "Card"
"#;

fn check(source: &str) -> Result<Provider, String> {
    let root = tempfile::tempdir().unwrap();
    let manifest = r#"{"app":{"id":"org.example.card","name":"Card"}}"#;
    std::fs::write(root.path().join("app.json"), manifest).unwrap();
    let plan = contract::compile(source).unwrap();
    assert!(popover_actions(&plan), "{source}");
    let app = describe(root.path(), &plan, false).map_err(|e| e.to_string())?;
    Ok(app.provider(&plan))
}

fn with(from: &str, to: &str) -> String {
    let source = PAGE.replace(from, to);
    assert_ne!(source, PAGE, "{from}");
    source
}

#[test]
fn an_action_opens_and_closes_a_popover_that_the_build_can_find() {
    assert_eq!(check(PAGE), Ok(Provider::Commands));
    // A computed name can be that of the popover, and either can be a menu.
    for source in [
        with(r#"showPopover("card", source="here")"#, "showPopover(name)"),
        with(r#"source="here")"#, "source=name)"),
        with(r#"popover="auto""#, r#"popover="manual""#),
        with(r#"popover="auto""#, r#"popover="auto" role="menu""#)
            .replace(r#"text "Card""#, r#"button "Card" role="menuitem""#),
    ] {
        assert_eq!(check(&source), Ok(Provider::Commands), "{source}");
    }
    // So does a button that only opens its popover, or says that it toggles.
    for alone in [
        r#"popovertarget="card" popovertargetaction="show""#,
        r#"popovertarget="card" popovertargetaction="toggle""#,
    ] {
        let source = format!(
            "component App:\n  view:\n    column:\n      button \"Open\" {alone}\n      column id=\"card\" popover=\"auto\":\n        text \"Card\"\n"
        );
        assert_eq!(check(&source), Ok(Provider::Commands), "{alone}");
    }
}

/// `popovertargetaction` is an enumerated attribute of HTML, whose keywords have no letter case.
#[test]
fn a_button_says_what_it_does_in_any_case_of_letters() {
    let root = tempfile::tempdir().unwrap();
    let manifest = r#"{"app":{"id":"org.example.card","name":"Card"}}"#;
    std::fs::write(root.path().join("app.json"), manifest).unwrap();
    for (action, commands) in [
        ("hide", false),
        ("Hide", false),
        ("HIDE", false),
        ("Show", true),
        ("Toggle", true),
    ] {
        let source = format!(
            r#"component App:
  view:
    column:
      button "Open" popovertarget="card"
      button "Act" popovertarget="card" popovertargetaction="{action}"
      column id="card" popover="auto":
        text "Card"
"#
        );
        let plan = contract::compile(&source).unwrap();
        assert_eq!(popover_actions(&plan), commands, "{action}");
        if let Err(refused) = describe(root.path(), &plan, false) {
            panic!("{action}: {refused}");
        }
    }
}

#[test]
fn the_build_names_what_an_action_cannot_open() {
    for (from, to, says) in [
        (
            r#"hidePopover("card")"#,
            r#"hidePopover("cart")"#,
            "the `id` of an element",
        ),
        // A computed source does not hide the name of the popover.
        (
            r#"showPopover("card", source="here")"#,
            r#"showPopover("cart", source=name)"#,
            "the `id` of an element",
        ),
        (
            r#"togglePopover("card")"#,
            r#"togglePopover("cart", source=shown ? "here" : "card")"#,
            "the `id` of an element",
        ),
        (r#"source="here")"#, r#"source="there")"#, "`source` names"),
        (
            r#"source="here")"#,
            r#"source="here", sourceRect=DOMRect(x=1, y=1, width=1, height=1))"#,
            "`sourceRect`",
        ),
    ] {
        let source = with(from, to);
        let refused = check(&source).unwrap_err();
        assert!(refused.contains(says), "{to}: {refused}");
    }
    let hint = with(r#"popover="auto" toggle=told"#, r#"popover="hint""#)
        .replace("press=close", r#"press=close interestfor="card""#);
    assert!(check(&hint).unwrap_err().contains("a hint"));
    // Another popover of the page does not stand in for the hint.
    let mut beside = hint.replace(r#"source="here""#, "source=name");
    for command in ["togglePopover", "hidePopover"] {
        beside = beside.replace(&format!(r#"{command}("card")"#), r#"hidePopover("panel")"#);
    }
    beside.push_str("      column id=\"panel\" popover=\"auto\":\n        text \"Panel\"\n");
    assert!(check(&beside).unwrap_err().contains("a hint"));
    let heard = r#"component App:
  state shown = false
  action told(e: ToggleEvent):
    shown = e.newState == "open"
  view:
    column:
      button "Help" interestfor="tip"
      column id="tip" popover="hint" toggle=told:
        text "Tip"
"#;
    let refused = check(heard).unwrap_err();
    assert!(refused.contains("sends `toggle`"), "{refused}");
}

/// The source can be a row, whose `id` the page computes.
#[cfg(all(feature = "collections", feature = "commands"))]
#[test]
fn a_row_of_a_collection_can_open_a_popover() {
    let source = r#"type Note = { id: string }
collection notes: Note key id origin:
  order (id)
component App:
  state shown = false
  action pick(id: string):
    showPopover("card", source=`row-${id}`)
  action told(e: ToggleEvent):
    shown = e.newState == "open"
  view:
    column:
      list virtualized=true height=200 estimated-item-height=40:
        for note in notes:
          row id=`row-${note.id}` height=40:
            button note.id press=pick(note.id)
      column id="card" popover="auto" toggle=told:
        text "Card"
"#;
    let root = tempfile::tempdir().unwrap();
    let manifest = r#"{"app":{"id":"org.example.card","name":"Card"}}"#;
    std::fs::write(root.path().join("app.json"), manifest).unwrap();
    let entry = root.path().join("app.contract");
    let describe = |source: &str| {
        std::fs::write(&entry, source).unwrap();
        let compiled = contract::compile_path_collection_mapped(&entry).unwrap();
        exact_linux_api::origin::describe(root.path(), compiled.envelope, false).map(|_| ())
    };
    describe(source).unwrap();
    let refused = describe(&source.replace(r#"("card", "#, r#"("cart", "#)).unwrap_err();
    assert!(refused.contains("the `id` of an element"), "{refused}");
}

#[test]
fn every_dialog_command_must_be_supported() {
    let page = with(
        r#"button "Open" id="here" press=open("card")"#,
        r#"button "Open" id="here" press=open("card") command=(shown ? "show-modal" : "close")"#,
    );
    assert_eq!(check(&page), Ok(Provider::Commands));
    let bad = page.replace(r#": "close""#, r#": "toggle-popover""#);
    assert!(check(&bad).unwrap_err().contains("toggle-popover"));
}
