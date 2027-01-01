//! The keys of the keyboard groups in a direct Wayland window.
use super::*;

#[test]
fn radio_arrows_press_once_and_leave_other_buttons_their_keys_on_wayland() {
    let mut window = Window::open(crate::desktop::groups::RADIOS, 1);
    window.host.window_focus(true);
    window.host.focus(window.find("Before"));
    let pressed = |window: &mut Window, log: &str| {
        while !window.host.frame.controls.iter().any(|c| c.title == log) {
            window.next();
        }
    };
    window.key("Tab");
    assert_eq!(window.host.focused, window.find("B"));
    window.key("Right");
    pressed(&mut window, "Picked A");
    assert_eq!(window.host.focused, window.find("A"));
    for (key, label) in [
        ("Tab", "More"),
        ("shift+Tab", "A"),
        ("Tab", "More"),
        ("Down", "C"),
    ] {
        window.key(key);
        assert_eq!(window.host.focused, window.find(label), "{key}");
    }
    window.key("Right");
    pressed(&mut window, "Picked A D");
    assert_eq!(window.host.focused, window.find("D"));
}

#[test]
fn keys_move_in_groups_on_wayland() {
    // This presenter leaves an app with `direction` to GTK, so the radio buttons run left to right.
    let source = crate::desktop::groups::EXAMPLE.replace(" direction=\"rtl\"", "");
    let mut window = Window::open(&source, 1);
    window.host.window_focus(true);
    let mut shown = access::Shown::default();
    let update = shown.tree(&window.host, &HashMap::new(), HashMap::new());
    let side = update.nodes.iter().find(|(_, n)| n.label() == Some("Side"));
    let upright = Some(accesskit::Orientation::Vertical);
    assert_eq!(side.unwrap().1.orientation(), upright);
    let mut links = update.nodes.iter();
    let link = links.find(|(_, n)| n.label() == Some("Left page"));
    assert_eq!(link.unwrap().1.role(), accesskit::Role::Link);
    window.host.focus(window.find("Before"));
    for (at, &(name, words)) in crate::desktop::groups::KEYS.iter().enumerate() {
        let name = if words == "Thick" { "Right" } else { name };
        window.key(name);
        while name == "space" && window.find("Beta").is_some() {
            window.next();
        }
        let focused = window.host.focused;
        assert_eq!(focused, window.find(words), "{name} to {words}, step {at}");
    }
}

#[test]
fn keys_move_in_listboxes_and_trees_on_wayland() {
    use crate::desktop::groups::choices;
    // This presenter leaves `direction`, `aria-activedescendant` and `tabindex` to GTK, so the
    // groups run left to right, a group with one item has keys, and the button that Tab does not
    // reach is off.
    let source = [
        r#" direction="rtl""#,
        r#" aria-activedescendant="apple""#,
        r#" aria-activedescendant="other""#,
    ];
    let page = choices::PAGE.replace("tabindex=-1", "disabled=true");
    let source = (source.iter()).fold(page, |page, out| page.replace(out, ""));
    let mut window = Window::open(&source, 1);
    window.host.window_focus(true);
    window.host.focus(window.find("Before"));
    let mut mirrored = false;
    for (at, step) in choices::steps().iter().enumerate() {
        mirrored |= step[1] == "One";
        match step[0].strip_prefix('@') {
            Some(name) => window.host.focus(window.find(name)),
            None => {
                for key in choices::keys(step) {
                    window.key(match key {
                        "Left" if mirrored => "Right",
                        "Right" if mirrored => "Left",
                        key => key,
                    });
                }
            }
        }
        let shows = |window: &Window, text: &str| {
            let mut controls = window.host.frame.controls.iter();
            controls.any(|c| c.title == text || c.name == text)
        };
        while step
            .get(2)
            .is_some_and(|text| !text.is_empty() && !shows(&window, text))
            || step.get(3).is_some_and(|text| shows(&window, text))
        {
            window.next();
        }
        let focused = window.host.focused;
        assert_eq!(focused, window.find(&step[1]), "{step:?}, step {at}");
    }
}

#[test]
fn keys_reach_the_rows_that_are_not_mounted_on_wayland() {
    use crate::desktop::groups::choices;
    // This presenter leaves `visibility` and sliders to GTK, so the last rows are disabled buttons.
    let hidden = choices::ROWS.replace(r#"visibility="hidden""#, "disabled=true");
    let slider = r#"input type="range" role="treeitem" aria-label="Item size" value=1 min=0 max=9"#;
    let button = r#"button "Item size" role="treeitem" height=24 disabled=true"#;
    // It leaves a `dialog` to GTK too. An element with that role ends the group as well.
    let notes = r#"column role="dialog" aria-label="Notes":"#;
    let source = hidden
        .replace(slider, button)
        .replace(r#"dialog aria-label="Notes":"#, notes);
    let mut window = Window::open(&source, 1);
    window.host.window_focus(true);
    window.host.focus(window.find("Before"));
    let focused = |window: &Window| {
        let Some(Hit::Control(target)) = window.host.focused else {
            return String::new();
        };
        let mut controls = window.host.frame.controls.iter();
        let c = controls.find(|c| c.target == target).unwrap();
        if c.name.is_empty() { &c.title } else { &c.name }.clone()
    };
    for step in choices::row_steps() {
        for key in choices::keys(&step) {
            window.key(key);
        }
        while focused(&window) != step[1] {
            window.next();
        }
        let Some(Hit::Control(target)) = window.host.focused else {
            unreachable!()
        };
        window.host.settle();
        let placed = window.host.placement(target).unwrap();
        assert_eq!(placed.clip, placed.rect, "{step:?} is out of view");
    }
}

#[test]
fn a_toolbar_that_turns_has_the_other_arrows_on_wayland() {
    let mut window = Window::open(crate::desktop::groups::TURNS, 1);
    window.host.window_focus(true);
    window.key("Tab");
    window.key("Down");
    assert_eq!(window.host.focused, window.find("Two"));
    window.host.hover(20., 20.);
    window.next();
    for (key, name) in [("Down", "Two"), ("Right", "One")] {
        window.key(key);
        assert_eq!(window.host.focused, window.find(name), "{key} to {name}");
    }
}

#[test]
fn an_app_without_a_group_searches_for_none_on_wayland() {
    let source = r#"component App:
  state n = 0
  action add:
    n = n + 1
  view:
    column:
      button "Add" press=add
      row role="ROLE":
        button "Other"
      text n
"#;
    for (role, searches) in [("group", false), ("toolbar", true)] {
        let mut window = Window::open(&source.replace("ROLE", role), 1);
        window.host.window_focus(true);
        for key in ["Tab", "space", "Tab", "Left", "Down", "Tab"] {
            window.key(key);
            if key == "space" {
                window.next();
            }
        }
        assert_eq!(window.host.scans.get() > 0, searches, "{role}");
    }
}

#[test]
fn keys_move_in_a_virtual_list_on_wayland() {
    use crate::desktop::groups::choices;
    let mut window = Window::open(&choices::FILES.replace(" keydown=hear", ""), 1);
    window.host.window_focus(true);
    window.host.focus(window.find("File 0"));
    for (key, target) in choices::MOVES {
        if !key.starts_with("Page") {
            assert!(window.find(target).is_none());
        }
        let previous = window.host.focused;
        window.key(key);
        while window.host.focused.is_none() || window.host.focused == previous {
            window.next();
        }
        assert_eq!(window.host.focused, window.find(target), "{key}");
    }
}
