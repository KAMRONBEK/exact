//! A box or a text with a `press` in a window that the host draws.
use super::*;

#[test]
fn a_box_with_a_press_is_a_control_that_holds_its_own() {
    let mut window = Window::open(
        r#"component App:
  state n = 0
  action press:
    n = n + 1
  action inner:
    n = n + 100
  view:
    column width=300 height=200:
      row role="switch" aria-checked=(n == 1) press=press width=300 height=40:
        text "Wi-Fi" width=100
        button "Details" press=inner width=100 height=40
      text `${n} presses`
"#,
        1,
    );
    let shows = |window: &Window, words: &str| {
        let mut controls = window.host.frame.controls.iter();
        controls.any(|c| c.title == words)
    };
    window.click(10., 10.);
    assert!(shows(&window, "1 presses"));
    window.click(150., 20.);
    assert!(shows(&window, "101 presses"));
    for name in ["Wi-Fi Details", "Details"] {
        window.key("Tab");
        assert_eq!(window.host.focused, window.find(name));
    }
}

#[test]
fn seeded_space_does_not_press_a_link() {
    let mut window = Window::open(
        r#"component App:
  state log = "Pressed"
  action press(name: string):
    log = `${log} ${name}`
  view:
    column width=300 height=200:
      row role="link" press=press("link") height=30:
        text "Album"
      a href="https://example.com" press=press("address") height=30:
        text "Site"
      button role="link" press=press("button") height=30:
        text "More"
      row role="button" press=press("box") height=30:
        text "Play"
      text "Next" role="button" press=press("text") height=20
      text log
"#,
        1,
    );
    for name in ["Album", "Site", "More", "Play", "Next"] {
        window.key("Tab");
        assert_eq!(window.host.focused, window.find(name));
        window.key("space");
        if ["More", "Play", "Next"].contains(&name) {
            window.next();
        }
    }
    let shows = |window: &Window, words: &str| {
        let mut controls = window.host.frame.controls.iter();
        controls.any(|c| c.title == words)
    };
    assert!(shows(&window, "Pressed button box text"));
    window.host.focus(window.find("Site"));
    window.key("Return");
    window.next();
    assert!(shows(&window, "Pressed button box text address"));
}

#[test]
fn seeded_a_reader_gets_each_box_or_text_as_a_control_with_its_state() {
    use accesskit::{Action, Role, Toggled};
    let checked = [
        "checkbox",
        "switch",
        "radio",
        "menuitemcheckbox",
        "menuitemradio",
    ];
    let selected = ["tab", "option", "treeitem"];
    let roles = [
        ("button", Role::Button),
        ("link", Role::Link),
        ("checkbox", Role::CheckBox),
        ("switch", Role::Switch),
        ("radio", Role::RadioButton),
        ("tab", Role::Tab),
        ("option", Role::ListBoxOption),
        ("treeitem", Role::TreeItem),
        ("menuitem", Role::MenuItem),
        ("menuitemcheckbox", Role::MenuItemCheckBox),
        ("menuitemradio", Role::MenuItemRadio),
    ];
    let boxed =
        |attributes: &str, name: &str| format!("row {attributes}:\n        text \"{name}\"");
    let text = |attributes: &str, name: &str| format!("text \"{name}\" {attributes}");
    for element in [&boxed as &dyn Fn(&str, &str) -> String, &text] {
        let mut source = String::from(
            "component App:\n  state on = false\n  action press:\n    on = !on\n  view:\n    column width=300:\n",
        );
        for (role, _) in roles {
            let state = match role {
                _ if checked.contains(&role) => "aria-checked=on",
                _ if selected.contains(&role) => "aria-selected=on",
                _ => "",
            };
            let attributes = format!("role=\"{role}\" {state} press=press height=20");
            source += &format!("      {}\n", element(&attributes, &format!("The {role}")));
        }
        let mut window = Window::open(&source, 1);
        for on in [false, true] {
            let mut shown = access::Shown::default();
            let update = shown.tree(&window.host, &HashMap::new(), HashMap::new());
            for (name, role) in roles {
                let label = format!("The {name}");
                let mut nodes = update.nodes.iter().map(|(_, n)| n);
                let node = nodes
                    .find(|n| n.role() == role && n.label() == Some(&label))
                    .unwrap_or_else(|| panic!("no {name}"));
                for action in [Action::Click, Action::Focus] {
                    assert!(node.supports_action(action), "{name}: {action:?}");
                }
                let toggled = checked.contains(&name).then(|| Toggled::from(on));
                assert_eq!(node.toggled(), toggled, "{name}");
                let says = selected.contains(&name).then_some(on);
                assert_eq!(node.is_selected(), says, "{name}");
            }
            window.click(10., 10.);
        }
    }
}

/// The names and the items are those of Chromium for the same page, without the text inside each item.
#[test]
fn seeded_a_reader_hears_the_labels_in_a_box_once() {
    use accesskit::Role;
    let window = Window::open(
        r#"component App:
  state n = 0
  action press:
    n = n + 1
  view:
    column width=300 height=300:
      row role="option" press=press width=300 height=30:
        text "Song"
        button "Share" press=press width=60 height=30
      column role="treeitem" press=press width=300 height=60:
        text "Fruit"
        column role="group":
          row role="treeitem" height=30:
            text "Apple"
          row role="treeitem" press=press height=20:
            text "Pear"
      row role="row" press=press width=300 height=30:
        text "Ada" role="cell"
        row role="gridcell" press=press:
          text "Lind"
"#,
        1,
    );
    let mut shown = access::Shown::default();
    let update = shown.tree(&window.host, &HashMap::new(), HashMap::new());
    let named = update.nodes.iter().filter_map(|(_, n)| {
        let name = n.label().or(n.value())?;
        (n.role() != Role::Window).then_some((n.role(), name))
    });
    // The buttons of the title bar come first.
    let named = named.skip_while(|&(role, _)| role == Role::Button);
    assert_eq!(
        named.collect::<Vec<_>>(),
        [
            (Role::ListBoxOption, "Song Share"),
            (Role::Button, "Share"),
            (Role::TreeItem, "Fruit"),
            (Role::TreeItem, "Apple"),
            (Role::TreeItem, "Pear"),
            (Role::Row, "Ada Lind"),
            (Role::Cell, "Ada"),
            (Role::GridCell, "Lind"),
        ]
    );
}

#[test]
fn seeded_the_arrow_keys_of_each_group_stop_at_a_box_on_wayland() {
    let mut window = Window::open(
        r#"component App:
  state log = "Picked"
  state italic = true
  action pick(name: string):
    log = `${log} ${name}`
  action remove:
    italic = false
  view:
    column width=300:
      row role="radiogroup" aria-label="Size":
        row role="radio" aria-checked=false width=40 height=30 press=pick("A"):
          text "A"
        row role="radio" aria-checked=true width=40 height=30 press=pick("B"):
          text "B"
      row role="tablist":
        row role="tab" aria-selected=true width=40 height=30 press=pick("One"):
          text "One"
        row role="tab" aria-selected=false width=40 height=30 press=pick("Two"):
          text "Two"
      row role="toolbar" aria-label="Format":
        row role="button" width=60 height=30 press=pick("Bold"):
          text "Bold"
        if italic:
          row role="button" width=60 height=30 press=remove:
            text "Italic"
        row role="button" width=60 height=30 press=pick("Under"):
          text "Under"
      text log
"#,
        1,
    );
    window.host.window_focus(true);
    // Tab enters at the checked button. An arrow picks the next radio button and the next tab, and only moves in a toolbar.
    for (key, focus, picks) in [
        ("Tab", "B", false),
        ("Right", "A", true),
        ("Tab", "One", false),
        ("Right", "Two", true),
        ("Tab", "Bold", false),
        ("Right", "Italic", false),
    ] {
        window.key(key);
        if picks {
            window.next();
        }
        assert_eq!(window.host.focused, window.find(focus), "{key}");
        assert!(window.host.focused.is_some(), "{focus}");
    }
    let mut controls = window.host.frame.controls.iter();
    assert!(controls.any(|c| c.title == "Picked A Two"));
    // The box takes itself away, and the focus goes to the one beside it.
    window.key("space");
    window.next();
    assert_eq!(window.find("Italic"), None);
    assert_eq!(window.host.focused, window.find("Under"));
}
