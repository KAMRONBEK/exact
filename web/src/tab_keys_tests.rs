use super::*;

#[test]
fn select_detects_unauthored_and_authored_tablists() {
    for (target, handler, keys) in [
        (r#""pane""#, "keyup=remember", Keys::Guarded),
        (r#""pane""#, "", Keys::Panels),
        (r#""hint""#, "", Keys::Tabs),
        (r#""""#, "", Keys::Tabs),
        (r#"(key == "a" ? "hint" : "tip")"#, "", Keys::Tabs),
        (r#"(key == "a" ? "pane" : "tip")"#, "", Keys::Panels),
    ] {
        let compiled = contract::compile(&format!(
            r#"component App:
  state key = ""
  action remember(value: string):
    key = value
  view:
    column:
      row role="tablist":
        button role="tab" aria-controls={target} {handler}:
          text key
      row role="tablist":
        button role="tab":
          text "Two"
      column role="tabpanel" id="pane"
      text "Help" role="tooltip" id="hint"
      text "Tip" role="tooltip" id="tip"
"#
        ))
        .unwrap();
        let selection = select(&Plan::new(&compiled));
        assert_eq!(
            selection.script.and_then(|s| s.keys),
            Some(keys),
            "{target}"
        );
        let authored = if handler.is_empty() {
            BTreeSet::new()
        } else {
            BTreeSet::from([1])
        };
        assert_eq!(selection.authored, authored);
    }
}

#[test]
fn recovery_is_selected_by_the_group_that_can_lose_its_stop() {
    let cases = [
        (
            "tablist",
            r#"button "One" role="tab" disabled=gone"#,
            Some(Keys::Roving),
        ),
        (
            "tablist",
            "if !gone:\n        button \"One\" role=\"tab\"",
            Some(Keys::Roving),
        ),
        (
            "toolbar",
            r#"button "One" tabindex=(gone ? -1 : 0)"#,
            Some(Keys::Roving),
        ),
        ("toolbar", r#"button "One""#, None),
        (
            "radiogroup",
            r#"button "One" role="radio""#,
            Some(Keys::Roving),
        ),
        (
            "menu",
            "button \"Open\"\n      button \"Save\"",
            Some(Keys::Roving),
        ),
        ("group", r#"button "One" disabled=gone tabindex=0"#, None),
    ];
    for (role, children, expected) in cases {
        let compiled = contract::compile(&format!(
            r#"component App:
  state gone = false
  action hide:
    gone = true
  view:
    row role="{role}":
      {children}
      button "Hide" press=hide
"#
        ))
        .unwrap();
        assert_eq!(
            select(&Plan::new(&compiled)).script.and_then(|s| s.keys),
            expected,
            "{role} {children}"
        );
    }
}

#[test]
fn a_selected_arm_takes_precedence_without_changing_the_cached_guard() {
    let compiled = contract::compile(
        r#"component App:
  view:
    column:
      if false:
        row role="tablist":
          button "One" role="tab"
          button "Two" role="tab"
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    assert_eq!(select_arms(&plan, BTreeMap::new()).script, None);
    let selected = BTreeMap::from([(0, 0)]);
    let script = select_arms(&plan, selected).script;
    assert_eq!(script.and_then(|s| s.keys), Some(Keys::Tabs));
    assert_eq!(select_arms(&plan, BTreeMap::new()).script, None);
}

#[test]
fn only_an_automatic_menu_popover_selects_the_menu_exit() {
    for (child, expected) in [
        (r#"text "Docs""#, None),
        (
            "text:\n        text \"Docs\" href=\"/docs\"",
            Some((None, true)),
        ),
        (r#"input aria-label="Find""#, Some((None, true))),
        (
            "row role=\"toolbar\":\n        button \"Bold\"",
            Some((None, true)),
        ),
    ] {
        let text = format!(
            "component App:\n  view:\n    column role=\"menu\" id=\"menu\" popover=\"auto\":\n      {child}\n"
        );
        let script = select(&Plan::new(&contract::compile(&text).unwrap())).script;
        assert_eq!(script.map(|s| (s.keys, s.menu)), expected, "{child}");
    }
    for (menu, expected) in [
        (r#"popover="auto""#, Some((None, true))),
        (r#"popover="manual""#, None),
        (r#"popover="hint""#, None),
        (r#"popover="auto" keydown=key"#, Some((None, true))),
        ("", None),
    ] {
        let compiled = contract::compile(&format!(
            r#"component App:
  state last = ""
  action key(value: string):
    last = value
  view:
    column role="menu" id="menu" {menu}:
      button "Save"
      text last
"#
        ))
        .unwrap();
        let script = select(&Plan::new(&compiled)).script;
        assert_eq!(script.map(|s| (s.keys, s.menu)), expected, "{menu}");
    }
}

#[test]
fn a_menu_of_a_shared_component_selects_the_menu_exit() {
    let source = r#"component App:
  view:
    column role="menu" id="menu" popover="auto":
      Item(name="Cut")
      Item(name="Copy")
component Item:
  props:
    name: string
  view:
    button name
"#;
    let compiled = contract::compile(source).unwrap();
    assert!(!compiled.component_uses.is_empty(), "the item is shared");
    let script = select(&Plan::new(&compiled)).script;
    assert!(script.is_some_and(|s| s.menu));
}
