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
        ("toolbar", r#"button "One""#, Some(Keys::Roving)),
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
        (
            "menu",
            "select aria-label=\"Kind\":\n        option \"A\" value=\"a\"",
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

// The radio group keeps roving focus on the page even when the other group supplies its own keys.
fn group_beside_a_radio(view: &str) -> exact_plan::Plan {
    contract::compile(&format!(
        r#"component App:
  state key = ""
  action hear(value: string):
    key = value
  view:
    column:
      {view}
      row role="radiogroup":
        button "One" role="radio"
      text key
"#
    ))
    .unwrap()
}

#[test]
fn a_group_ships_only_the_keys_it_takes() {
    use Keys::{Menus, Roving};

    for (role, attrs, keys, ends, pages) in [
        ("menu", "", Roving, true, true),
        ("menu", r#"popover="auto""#, Menus, true, true),
        ("menu", "keydown=hear", Roving, false, false),
        ("toolbar", "keydown=hear", Roving, false, false),
        ("toolbar", "", Roving, true, false),
        ("grid", "", Roving, true, false),
    ] {
        let list = format!(
            r#"row role="{role}" {attrs}:
        button "Open" tabindex=0
        button "Save" tabindex=0"#
        );
        let compiled = group_beside_a_radio(&list);
        let script = select(&Plan::new(&compiled)).script.unwrap();
        assert_eq!(script.keys, Some(keys), "{list}");
        let groups: serde_json::Value = serde_json::from_str(&rules(script)).unwrap();
        for group in ["toolbar", "radiogroup", "menu", "tablist"] {
            assert_eq!(
                groups.get(group).is_some(),
                group == role || group == "radiogroup",
                "{list} {group}"
            );
        }
        for fragment in [false, true] {
            let script = install(script, fragment);
            assert_eq!(
                script.contains("p.role==='toolbar'"),
                role == "toolbar",
                "{list}"
            );
            for token in ["Home", "End", "scrollIntoView"] {
                assert_eq!(script.contains(token), ends, "{list} {token}");
            }
            for key in ["PageUp", "PageDown"] {
                assert_eq!(script.contains(key), pages, "{list} {key}");
            }
            let opens = ends && keys == Keys::Menus;
            assert_eq!(script.contains("enters=i<4&&"), opens, "{list}");
            assert!(!script.contains("/*"), "{list}");
        }
    }
}

#[test]
fn only_groups_without_authored_keys_or_a_controlling_field_get_arrow_keys() {
    let toolbar = |body: &str| format!("row role=\"toolbar\":\n        {body}");
    let grid =
        |body: &str| format!("column role=\"grid\":\n        row role=\"row\":\n          {body}");
    let two = "button \"One\"\n        button \"Two\"";
    for (view, widgets, grids) in [
        (r#"column role="listbox":
        text "Bold" role="option""#.into(), true, false),
        (r#"column role="tree":
        text "Folder" role="treeitem""#.into(), true, false),
        (r#"column role="tree":
        text "Folder" role="treeitem" keydown=hear"#.into(), false, false),
        (r#"input aria-label="Type" aria-controls="popup"
      column role="listbox" id="popup":
        text "Bold" role="option""#.into(), false, false),
        (r#"list virtualized=true role="tree" height=96 estimated-item-height=24:
        for i in range(200) key=i:
          text `${i}` role="treeitem""#.into(), false, false),
        (r#"list virtualized=false role="tree":
        for i in range(200) key=i:
          text `${i}` role="treeitem""#.into(), true, false),
        (r#"list virtualized=true role="listbox" height=96 estimated-item-height=24:
        for i in range(200) key=i:
          text `${i}` role="option""#.into(), true, false),
        (toolbar(two), true, false),
        (toolbar("button \"One\"\n        text \"Two\" role=\"button\" press=hear(\"press\")"), true, false),
        (toolbar("for n in [1, 2] key=n:\n          button `${n}`"), true, false),
        (toolbar("button \"One\"\n        text \"Two\""), false, false),
        (toolbar("button \"One\"\n        input type=\"checkbox\" aria-label=\"Two\""), true, false),
        // The arrows stay with a select and a slider, so one button has nowhere to go.
        (toolbar("button \"One\"\n        select aria-label=\"Two\":\n          option \"A\" value=\"a\"\n        input type=\"range\" aria-label=\"Three\""), false, false),
        (toolbar("button \"One\"\n        button \"Two\" keydown=hear"), false, false),
        (toolbar("button \"One\"\n        button \"Two\"\n        input aria-label=\"Find\" keydown=hear"), true, false),
        (toolbar(&format!("column keydown=hear:\n          {}", two.replace('\n', "\n  "))), false, false),
        (toolbar(two).replace("role=", "keydown=hear role="), false, false),
        (toolbar(&format!("{two}\n        column popover=\"auto\":\n          column role=\"grid\" keydown=hear:\n            text \"One\" role=\"gridcell\"")), true, false),
        (toolbar(two).replace("\"toolbar\"", "\"group\""), false, false),
        (grid("text \"One\" role=\"gridcell\""), true, true),
        (grid("text \"One\" role=\"rowheader\" keydown=hear"), false, false),
        (grid("text \"One\" role=\"gridcell\"").replace("\"grid\"", "\"grid\" keydown=hear"), false, false),
        (grid("text \"One\" role=\"cell\"").replace("\"grid\"", "\"table\""), false, false),
    ] {
        let compiled = group_beside_a_radio(&view);
        let plan = Plan::new(&compiled);
        let selection = select(&plan);
        let script = selection.script.unwrap();
        assert_eq!((script.widgets, script.grid), (widgets, grids), "{view}");
        let marked = (0..plan.nodes.len() as u32)
            .filter(|&site| selection.marker(site) == Some("data-exact-arrows"));
        assert_eq!(marked.count(), usize::from(widgets), "{view}");
        let page = install(script, false);
        assert_eq!(page.contains("data-exact-arrows"), widgets, "{view}");
        assert!(!page.contains("cancelBubble"), "{view}");
        assert_eq!(page.contains("gridcell"), grids, "{view}");
        assert_eq!(page.contains("typedOn"), script.listbox || script.tree, "{view}");
        // Only a virtualized listbox looks for an option outside its window.
        let searches = view.contains("virtualized=true role=\"listbox\"");
        assert_eq!(page.contains(".item(i)"), searches, "{view}");
        // A line comment would hide the rest of the script, whose lines are joined.
        assert!(!page.contains("/*") && !page.contains("//"), "{view}");
    }
}

#[test]
fn dialog_recovery_and_modal_group_boundaries_are_selected_separately() {
    let dialog = r#"dialog id="confirm" aria-label="Confirm""#;
    let toolbar = r#"row role="toolbar":
        button "One"
        button "Two" commandfor="confirm" command="show-modal""#;
    let emits = |view: &str, arms| {
        let compiled = group_beside_a_radio(view);
        let script = select_arms(&Plan::new(&compiled), arms).script.unwrap();
        let js = install(script, false);
        (js.contains("openers"), js.contains("dialog:modal"))
    };
    let check = |view: &str| emits(view, BTreeMap::new());
    let guarded = format!("{toolbar}\n      if false:\n        {dialog}");
    let sibling = format!("{toolbar}\n      {dialog}");
    let nested = format!("{toolbar}\n        {dialog}");
    let plain = r#"row role="toolbar":
        button "One"
        button "Two""#;
    assert_eq!(check(plain), (false, false));
    assert_eq!(check(dialog), (false, false));
    assert_eq!(check(&guarded), (false, false));
    assert_eq!(emits(&guarded, BTreeMap::from([(0, 0)])), (true, false));
    assert_eq!(check(&sibling), (true, false));
    let mixed = group_beside_a_radio(&format!(
        r#"{sibling}
      column role="listbox":
        text "Bold" role="option""#
    ));
    let script = select(&Plan::new(&mixed)).script.unwrap();
    assert!(script.listbox && script.returns);
    assert!(install(script, false).contains("!choice(p)&&supplied(p)"));
    assert_eq!(check(&nested), (true, true));
    assert_eq!(check(&format!("{plain}\n      {dialog}")), (false, false));
    let outside = r#"button "Open" commandfor="confirm" command="show-modal""#;
    assert_eq!(
        check(&format!("{plain}\n      {outside}\n      {dialog}")),
        (false, false)
    );
}

#[test]
fn a_page_looks_for_the_field_of_a_popup_only_where_the_names_are_computed() {
    for (id, controls, looks) in [
        ("", "aria-controls=`options-${count}`", false),
        ("id=\"popup\"", "", false),
        ("id=\"popup\"", "aria-controls=\"other\"", false),
        ("id=\"popup\"", "aria-controls=`options-${count}`", true),
        (
            "id=`options-${count}`",
            "aria-controls=`options-${count}`",
            true,
        ),
        ("id=`options-${count}`", "", false),
    ] {
        let compiled = contract::compile(&format!(
            r#"component App:
  state count = 0
  action add:
    count = count + 1
  view:
    column:
      button "Add" press=add
      input aria-label="Type" {controls}
      column role="listbox" {id}:
        text "Bold" role="option"
"#
        ))
        .unwrap();
        let script = select(&Plan::new(&compiled)).script.unwrap();
        let page = install(script, false);
        assert_eq!(page.contains("[aria-controls~="), looks, "{id} {controls}");
    }
}

#[test]
fn a_field_of_another_route_does_not_take_the_keys_of_a_listbox() {
    let compiled = contract::compile(
        r#"routes nav:
  home "/"
  second "/second"
component App:
  view:
    column:
      if top(nav).name == "home":
        input aria-label="Type" aria-controls="items"
        column id="items" role="listbox":
          text "Popup" role="option"
      if top(nav).name == "second":
        column id="items" role="listbox":
          text "Bold" role="option"
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    // Each route shows the first arm of its own condition.
    for (route, shown, keys) in [("home", [0, 1], false), ("second", [1, 0], true)] {
        let arms = shown.into_iter().enumerate();
        let selection = select_arms(&plan, arms.map(|(id, arm)| (id as u32, arm)).collect());
        assert_eq!(!selection.supplied.is_empty(), keys, "{route}");
    }
    // A page that changes its route in place asks which field is there.
    assert!(select(&plan).script.unwrap().popups);
}

#[test]
fn authored_widgets_need_no_grid_boundary() {
    let compiled = group_beside_a_radio(
        r#"row role="toolbar" keydown=hear:
        button "First"
        button "Next"
        column role="grid" keydown=hear:
          button "Cell" role="gridcell""#,
    );
    let page = install(select(&Plan::new(&compiled)).script.unwrap(), false);
    assert!(!page.contains("\"grid\""), "{page}");
}

#[test]
fn a_single_wrapped_button_needs_no_local_listener() {
    for role in ["menu", "toolbar"] {
        let compiled = group_beside_a_radio(&format!(
            r#"column keydown=hear:
        row role="{role}":
          button "Only""#,
        ));
        assert!(
            !select(&Plan::new(&compiled)).script.unwrap().own_groups,
            "{role}"
        );
    }
}

#[test]
fn only_a_group_inside_a_keydown_action_hears_the_arrows_itself() {
    for (around, list, item, local) in [
        (" keydown=hear", "", "", true),
        ("", "", "", false),
        (" keyup=hear", "", "", false),
        (" keydown=hear", " keydown=hear", "", false),
        (" keydown=hear", "", " keydown=hear", false),
    ] {
        let compiled = contract::compile(&format!(
            r#"component App:
  state key = ""
  action hear(value: string):
    key = value
  view:
    column{around}:
      List()
      text key
component List:
  state key = ""
  action hear(value: string):
    key = value
  view:
    row role="tablist"{list}:
      button "One" role="tab"{item}
      button "Two" role="tab"{item}
"#
        ))
        .unwrap();
        let script = select(&Plan::new(&compiled)).script;
        assert_eq!(
            script.is_some_and(|s| s.own_groups),
            local,
            "{around} {list} {item}"
        );
        let listens = |s| install(s, false).contains("cancelBubble");
        assert_eq!(script.is_some_and(listens), local, "{around} {list} {item}");
        if let Some(script) = script.filter(|s| s.own_groups) {
            assert!(!install(script, false).contains(r#"addEventListener("keydown",arrows,true)"#));
        }
    }
}

#[test]
fn a_tab_that_names_a_panel_and_can_leave_its_list_selects_replacement() {
    let first = r#"button "One" role="tab" aria-controls="panel""#;
    let other = r#"button "Two" role="tab" aria-controls="panel""#;
    let conditional =
        format!("if !gone:\n        column:\n          {first}\n      else:\n        {other}");
    for (list, tabs, expected) in [
        ("", conditional.clone(), true),
        (" keydown=remember", conditional, false),
        ("", format!("{first} disabled=gone"), false),
        ("", first.to_owned(), false),
        (
            "",
            "if !gone:\n        button \"One\" role=\"tab\"".into(),
            false,
        ),
        (
            "",
            "for name in [\"One\", \"Two\"] key=name:\n        Tab(name=name)".into(),
            true,
        ),
    ] {
        let compiled = contract::compile(&format!(
            r#"component App:
  state gone = false
  state key = ""
  action hide:
    gone = true
  action remember(value: string):
    key = value
  view:
    column:
      row role="tablist"{list}:
        {}
      column role="tabpanel" id="panel"
      button "Hide" press=hide
      text key

component Tab(name: string):
  view:
    button name role="tab" aria-controls="panel"
"#,
            tabs.replace('\n', "\n  ")
        ))
        .unwrap();
        let script = select(&Plan::new(&compiled)).script;
        assert_eq!(script.is_some_and(|s| s.replace), expected, "{list} {tabs}");
    }
}

#[test]
fn a_menu_with_one_item_selects_recovery_where_it_can_take_focus() {
    for (popover, expected) in [
        ("", None),
        (r#" popover="manual""#, None),
        (r#" popover="hint""#, None),
        (r#" popover=(kept ? "manual" : "hint")"#, None),
        (r#" popover="""#, Some(Keys::Menus)),
        (r#" popover="auto""#, Some(Keys::Menus)),
        (r#" popover="AUTO""#, Some(Keys::Menus)),
        (r#" popover=(kept ? "manual" : "auto")"#, Some(Keys::Menus)),
        (" popover=kind", Some(Keys::Menus)),
    ] {
        let compiled = contract::compile(&format!(
            r#"component App:
  state kept = false
  state kind = "auto"
  action keep:
    kept = true
    kind = "manual"
  view:
    column:
      button "Sort" press=keep popovertarget="sort"
      column id="sort" role="menu"{popover}:
        button "Name" role="menuitem" press=keep
"#
        ))
        .unwrap();
        assert_eq!(
            select(&Plan::new(&compiled)).script.and_then(|s| s.keys),
            expected,
            "{popover}"
        );
    }
}

#[test]
fn a_menu_button_hears_arrows_inside_keydown_and_leaves_them_to_keyup() {
    let row = r#" role="toolbar""#;
    let (target, command) = (
        r#"popovertarget="sort""#,
        r#"commandfor="sort" command="toggle-popover""#,
    );
    for (toolbar, menu, button, kept, local) in [
        (format!("{row} keydown=remember"), target, "", false, true),
        (format!("{row} keyup=remember"), target, "", true, false),
        (" keyup=remember".into(), target, "", false, false),
        (row.into(), target, " keydown=remember", false, false),
        (row.into(), target, " keyup=remember", true, false),
        (String::new(), target, " keyup=remember", true, false),
        (String::new(), command, " keyup=remember", true, false),
        (" keydown=remember".into(), command, "", false, true),
        (
            " keydown=remember".into(),
            r#"popovertarget="info""#,
            "",
            false,
            false,
        ),
    ] {
        let compiled = contract::compile(&format!(
            r#"component App:
  state key = ""
  action remember(value: string):
    key = value
  view:
    column:
      row{toolbar}:
        button "Sort" {menu}{button}
        button "Hide" popovertarget="sort" popovertargetaction="hide" keyup=remember
        button "Info" popovertarget="info" keyup=remember
        button "Filter" commandfor="filter" command="show-modal" keyup=remember
      column id="info" popover="auto":
        text "Details"
      dialog id="filter" aria-label="Filter":
        text "Filter"
      column id="sort" role="menu" popover="auto":
        button "Name" role="menuitem"
      text key
"#
        ))
        .unwrap();
        let plan = Plan::new(&compiled);
        let selection = select(&plan);
        assert!(selection.authored.is_empty());
        assert_eq!(
            selection.script.unwrap().own_groups,
            local,
            "{toolbar} {menu}{button}"
        );
        let opener = selection.guarded_openers.iter().map(|id| {
            let names = |prop| props::direct(&plan, *id as usize, prop);
            names(PropId::Popovertarget).or(names(PropId::Commandfor))
        });
        assert!(
            opener.eq(kept.then_some(Some("sort"))),
            "{toolbar} {menu}{button}"
        );
    }
}

#[test]
fn a_grid_or_a_vertical_toolbar_with_authored_keys_keeps_both_arrows() {
    let vertical = r#" aria-orientation="vertical""#;
    for (role, attrs, inner, kept) in [
        ("grid", " keyup=hear", "", true),
        ("grid", " keycapture=hear", "", true),
        ("grid", "", " keyup=hear", true),
        ("grid", "", " keycapture=hear", true),
        ("toolbar", &format!("{vertical} keycapture=hear"), "", true),
        ("toolbar", vertical, " keyup=hear", true),
        ("toolbar", " keycapture=hear", "", false),
        ("group", " keyup=hear", "", false),
        ("group", " keycapture=hear", "", false),
    ] {
        let compiled = group_beside_a_radio(&format!(
            r#"column role="{role}"{attrs}:
        row{inner}:
          button "Sort" popovertarget="sort"
      column id="sort" role="menu" popover="auto":
        button "Name""#
        ));
        let selection = select(&Plan::new(&compiled));
        assert_eq!(selection.script.unwrap().keys, Some(Keys::Menus));
        assert_eq!(
            !selection.guarded_openers.is_empty(),
            kept,
            "{role}{attrs}{inner}"
        );
    }
}

#[test]
fn a_keyed_row_reserves_the_arrows_of_its_own_buttons() {
    // A button marks itself unless it also stands outside the group. Its row does then, and the
    // script tests the button's place.
    for (outside, marked) in [
        ("", ("button", "data-exact-keyup")),
        ("Tool()", ("row", "data-exact-group-keys")),
    ] {
        let compiled = contract::compile(&format!(
            r#"component App:
  state key = ""
  action hear(value: string):
    key = value
  view:
    column:
      column role="grid":
        row role="row" keycapture=hear:
          Tool()
        row role="row":
          button "Free" popovertarget="sort"
        row role="row":
          button "Own" popovertarget="sort" keycapture=hear
      {outside}
      column id="sort" role="menu" popover="auto":
        button "Name"
      text key
component Tool:
  view:
    button "Sort" popovertarget="sort"
"#
        ))
        .unwrap();
        let plan = Plan::new(&compiled);
        let selection = select(&plan);
        let found: Vec<_> = (0..plan.nodes.len())
            .filter_map(|id| {
                let direct = |prop| props::direct(&plan, id, prop);
                let site = direct(PropId::AccessibilityRole)
                    .or(direct(PropId::Popovertarget).and(Some("button")));
                site.zip(selection.marker(id as u32))
            })
            .collect();
        assert_eq!(found, [marked], "{outside}");
        assert_eq!(selection.script.unwrap().group_keys, !outside.is_empty());
    }
}

#[test]
fn a_group_that_keeps_both_arrows_needs_no_menu_button_listener() {
    let local = [
        ("grid", "", "gridcell"),
        ("toolbar", r#" aria-orientation="vertical""#, "button"),
        ("tablist", "", "tab"),
        ("radiogroup", "", "radio"),
        ("menu", "", "menuitem"),
    ]
    .map(|(group, attrs, member)| {
        let compiled = group_beside_a_radio(&format!(
            r#"column keydown=hear:
        row role="{group}"{attrs} keydown=hear:
          button "Sort" role="{member}" popovertarget="sort"
      column id="sort" role="menu" popover="auto":
        button "Name""#
        ));
        let script = select(&Plan::new(&compiled)).script.unwrap();
        assert_eq!(script.keys, Some(Keys::Menus));
        script.own_groups
    });
    assert_eq!(local, [false; 5]);
}

#[test]
fn an_opener_with_keyup_or_an_authored_menu_needs_no_local_listener() {
    let local = [
        r#"popovertarget="sort" keyup=hear"#,
        r#"popovertarget="custom""#,
    ]
    .map(|attrs| {
        let compiled = group_beside_a_radio(&format!(
            r#"row keydown=hear:
        button "Sort" {attrs}
      column id="sort" role="menu" popover="auto":
        button "Name"
      column id="custom" role="menu" popover="auto":
        button "Date" keydown=hear"#
        ));
        let script = select(&Plan::new(&compiled)).script.unwrap();
        assert_eq!(script.keys, Some(Keys::Menus));
        script.own_groups
    });
    assert_eq!(local, [false, false]);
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
        (r#"popover="auto""#, Some((Some(Keys::Menus), true))),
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
fn a_toolbar_keeps_the_arrows_of_a_shared_menu_button() {
    let source = r#"component App:
  state key = ""
  action remember(value: string):
    key = value
  view:
    column:
      row role="toolbar" keyup=remember:
        Tool(name="Sort")
        Tool(name="Order")
      column id="menu" role="menu" popover="auto":
        button "Name" role="menuitem"
      text key
component Tool:
  props:
    name: string
  view:
    button name popovertarget="menu"
"#;
    let compiled = contract::compile(source).unwrap();
    assert!(!compiled.component_uses.is_empty(), "the button is shared");
    let plan = Plan::new(&compiled);
    let selection = select(&plan);
    let marked = |id: &u32| {
        let role = props::direct(&plan, *id as usize, PropId::AccessibilityRole);
        role == Some("toolbar") && selection.marker(*id) == Some("data-exact-keyup")
    };
    assert!(selection.guarded_openers.iter().any(marked));
}

#[test]
fn a_menu_of_a_shared_component_selects_the_menu_entry_and_exit() {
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
    let expected = Script {
        keys: Some(Keys::Menus),
        groups: std::array::from_fn(|i| ROLE_KEYS[i].role == "menu"),
        menu: true,
        fieldset: false,
        inert: Default::default(),
        dialogs: false,
        returns: false,
        replace: false,
        menu_ends: true,
        widgets: false,
        tree: false,
        listbox: false,
        rows: false,
        popups: false,
        grid: false,
        own_grid: false,
        own_groups: false,
        group_keys: false,
        segments: false,
        press: false,
    };
    assert_eq!(script, Some(expected));

    let labels = contract::compile(&source.replace("button name", "text name")).unwrap();
    assert!(!labels.component_uses.is_empty());
    assert_eq!(select(&Plan::new(&labels)).script, None);
}

#[test]
fn a_menu_leaves_its_arrows_to_a_shared_item_that_hears_them() {
    for keys in [
        "keydown=hears",
        "keyup=hears",
        r#"keydown=hears popovertarget="menu" popovertargetaction="hide""#,
        r#"keydown=hears commandfor="menu" command="hide-popover""#,
        r#"keydown=hears popovertarget="details""#,
        r#"keyup=hears popovertarget="details""#,
    ] {
        let source = format!(
            r#"component App:
  state key = ""
  action remember(value: string):
    key = value
  view:
    column:
      column role="menu" id="menu" popover="auto":
        Item(name="Cut", hears=remember)
        Item(name="Copy", hears=remember)
      column id="details" popover="auto":
        text key
component Item:
  props:
    name: string
    hears: action(value: string)
  view:
    button name {keys}
"#
        );
        let compiled = contract::compile(&source).unwrap();
        assert!(!compiled.component_uses.is_empty(), "the item is shared");
        let plan = Plan::new(&compiled);
        let selection = select(&plan);
        let script = selection.script.expect("Tab closes the menu");
        assert!(script.menu);
        assert_eq!(script.keys, None, "{keys}");
    }
}

#[test]
fn only_a_reachable_non_native_press_selects_widget_keys() {
    for (body, wanted) in [
        (r#"button "Add" press=pick"#, false),
        (r#"link "Open" href="/" press=pick"#, false),
        (r#"text "Add" role="button""#, false),
        (
            "if false:\n        text \"Add\" role=\"button\" press=pick",
            false,
        ),
        (r#"text "Add" role="button" press=pick"#, true),
        (r#"text "▸" aria-hidden=true press=pick"#, true),
    ] {
        let app = contract::compile(&format!(
            "component App:\n  state n = 0\n  action pick:\n    n = n + 1\n  view:\n    column:\n      {body}\n"
        )).unwrap();
        let script = select(&Plan::new(&app)).script;
        assert_eq!(script.is_some_and(|s| s.press), wanted, "{body}");
    }
}

#[test]
fn only_changing_slot_members_need_focus_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.contract");
    let button = r#"button "One" role="tab""#;
    let link = r#"link "One" role="tab" href="https://example.com/""#;
    for (place, first, outlet, expected) in [
        ("legend", button, "children", Keys::Tabs),
        ("column", button, "children", Keys::Roving),
        ("column", link, "children", Keys::Tabs),
        (
            "legend",
            "if show:\n              button \"One\" role=\"tab\"",
            "children",
            Keys::Roving,
        ),
        ("legend", button, "if open:\n        children", Keys::Roving),
    ] {
        let source = format!(
            r#"component App:
  state show = true
  view:
    fieldset disabled=true:
      {place}:
        row role="tablist":
          Panel(open=show):
            {first}
          Panel(open=true):
            link "Two" role="tab" href="https://example.com/"
component Panel:
  props:
    open: bool
  slot
  view:
    column:
      {outlet}
"#
        );
        std::fs::write(&path, source).unwrap();
        let (raw, _) = contract::compile_path_mapped_with_omissions(&path, false).unwrap();
        assert_eq!(raw.component_uses.len(), 2);
        let script = select(&Plan::new(&raw)).script.unwrap();
        assert_eq!(script.keys, Some(expected), "{place} {first} {outlet}");
    }
}

#[test]
fn nested_menu_calls_count_both_items_in_the_first_legend() {
    let source = r#"component App:
  view:
    column:
      fieldset disabled=true:
        legend:
          column role="menu":
            Pair(a="First", b="Second")
      Pair(a="Other", b="Last")
component Pair:
  props:
    a: string
    b: string
  view:
    column:
      Item(label=a)
      Item(label=b)
component Item:
  props:
    label: string
  view:
    button label
"#;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.contract");
    std::fs::write(&path, source).unwrap();
    let (raw, _) = contract::compile_path_mapped_with_omissions(&path, false).unwrap();
    assert_eq!(raw.component_defs.len(), 2);
    let script = select(&Plan::new(&raw)).script.expect("menu arrow keys");
    assert_eq!(script.keys, Some(Keys::Roving));
    assert!(script.fieldset);
}

#[test]
fn groups_can_change_role_or_come_from_the_editor() {
    let source = group_beside_a_radio(
        r#"row role=(key == "a" ? "tablist" : "toolbar"):
        button "Open" role="tab"
        button "Save" role="tab""#,
    );
    let mut plan = Plan::new(&source);
    let emitted = |plan: &Plan| rules(select(plan).script.unwrap());
    let groups = emitted(&plan);
    assert!(groups.contains("\"tablist\":") && groups.contains("\"toolbar\":"));
    assert!(!groups.contains("\"menu\":"));
    plan.facts.replies.handle_sites.insert(0);
    assert!(emitted(&plan).contains("\"menu\":"));
}

#[test]
fn an_unknown_role_keeps_the_rules_of_every_group() {
    let group = |role: &str| {
        let source = group_beside_a_radio(&format!(
            "row role={role}:\n        button \"Open\" role=\"tab\" press=hear(\"menu\")"
        ));
        let script = select(&Plan::new(&source)).script.unwrap();
        (script.groups, rules(script))
    };
    let (groups, emitted) = group("key");
    assert_eq!(groups, [true; ROLE_KEYS.len()]);
    for role in ["toolbar", "radiogroup", "menu", "tablist"] {
        assert!(emitted.contains(&format!("\"{role}\":")), "{emitted}");
    }
    let (groups, emitted) = group("\"tablist\"");
    assert_ne!(groups, [true; ROLE_KEYS.len()]);
    assert!(!emitted.contains("\"menu\":"), "{emitted}");
}

#[test]
fn tab_rel_only_accepts_known_words_and_never_reaches_a_button() {
    let page = |rel: &str| {
        crate::expr_tests::build(&format!(
            r#"component App:
  state on = false
  action choose:
    on = !on
  view:
    button "Find" role="tab" rel={rel} aria-selected=on press=choose
"#
        ))
    };
    for value in [
        r#""""#,
        r#""Search""#,
        r#""search action""#,
        r#""action search""#,
        r#""search action action""#,
        r#"(on ? "search action" : "")"#,
    ] {
        let html = page(value).unwrap();
        let button = html
            .split_once("<button")
            .unwrap()
            .1
            .split_once('>')
            .unwrap()
            .0;
        assert!(!button.contains(" rel="), "{button}");
    }
    for value in [r#""action""#, r#""search other""#, r#"(on ? "other" : "")"#] {
        let why = page(value).unwrap_err();
        assert!(why.contains("rel") && why.contains("any order"), "{why}");
    }
}

#[test]
fn return_presses_reaches_the_container_around_a_slot() {
    let source = r#"component App:
  view:
    column:
      Frame():
        button "Add"
      Frame():
        link "Open" href="https://example.org/"
component Frame:
  slot
  view:
    row -exact-return-presses="descendants":
      children
"#;
    for value in ["descendants", "none"] {
        let source = source.replace("descendants", value);
        let html = crate::expr_tests::build(&source).unwrap();
        assert!(html.contains("<button") && html.contains("<a href="));
    }
}

#[test]
fn return_presses_requires_a_control_that_enter_can_activate() {
    let page =
        |body: &str| crate::expr_tests::build(&format!("component App:\n  view:\n    {body}\n"));
    for body in [
        r#"input aria-label="Name""#,
        r#"input type="checkbox" aria-label="Ready""#,
        r#"text "Just a label""#,
        r#"textarea aria-label="Note""#,
    ] {
        let why = page(&format!(r#"{body} -exact-return-presses="descendants""#)).unwrap_err();
        assert!(
            why.contains("-exact-return-presses") && why.contains("Return"),
            "{why}"
        );
    }
    let paragraph = r#"text -exact-return-presses="descendants":
      text "Open" href="https://example.org/""#;
    assert!(page(paragraph).unwrap().contains("<a href="));
    let link = r#"link "Open" href="https://example.org/""#;
    for value in ["descendants", "none"] {
        let html = page(&format!(r#"{link} -exact-return-presses="{value}""#)).unwrap();
        assert_eq!(html, page(link).unwrap());
    }
}

#[test]
fn enum_and_fixed_row_roles_select_only_their_keyboard_groups() {
    let sources = [
        r#"enum Group = "tablist" | "toolbar"
component App:
  state kind: Group = "tablist"
  action change:
    kind = "toolbar"
  view:
    row role=kind:
      button "First" role="tab" press=change
      button "Second" role="tab"
"#,
        r#"type Tile = { kind: string, size: string }
component App:
  view:
    column:
      for tile in [Tile(kind="tablist", size="12px"), Tile(kind="toolbar", size="24px")] key=tile.kind:
        row role=tile.kind padding=tile.size:
          button "First" role="tab"
          button "Second" role="tab"
"#,
    ];
    for source in sources {
        let raw = contract::compile(source).unwrap();
        let script = select(&Plan::new(&raw)).script.expect(source);
        assert!(script.keys.is_some());
        assert_eq!(
            script.groups,
            std::array::from_fn(|i| matches!(ROLE_KEYS[i].role, "tablist" | "toolbar")),
            "{source}"
        );
    }
}

#[test]
fn only_radio_actions_and_header_tabs_need_drag_selection() {
    for (container, group, role, action, expected) in [
        ("column", "radiogroup", "radio", "press=pick", true),
        ("column", "radiogroup", "radio", "", false),
        ("header", "tablist", "tab", "press=pick", true),
        ("column", "tablist", "tab", "press=pick", false),
    ] {
        let compiled = contract::compile(&format!(
            r#"component App:
  state second = false
  action pick:
    second = true
  view:
    {container}:
      row role="{group}":
        button "One" role="{role}"
        button "Two" role="{role}" {action}
      text (second ? "Two" : "One")
"#
        ))
        .unwrap();
        let script = select(&Plan::new(&compiled)).script.unwrap();
        assert_eq!(
            install(script, false).contains("pointerdown"),
            expected,
            "{container} {group} {action}"
        );
    }
}
