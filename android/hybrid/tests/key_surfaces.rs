//! The keys that a focused canvas or box sends to the session.
#![cfg(all(exact_native, exact_key_routes, exact_field_commands))]

mod wire;

use exact_android::{FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, DEFAULT_VIEWPORT};

const TERMINAL: &str = r#"component App:
  state log = ""
  state opens = true
  action hear(key: string, e: KeyboardEvent):
    log = `${log}${e.ctrlKey ? "^" : ""}${key}${e.repeat ? "*" : ""} `
    if e.key == "Tab" && !e.shiftKey:
      preventDefault()
    if e.key == "Escape":
      stopPropagation()
  action outer(key: string):
    log = `${log}(${key}) `
  action toggle:
    opens = !opens
    focus("screen")
  view:
    column keydown=outer:
      canvas id="screen" testId="screen" tabindex=0 keydown=hear inputmode=(opens ? "text" : "none") aria-label="Terminal" height=60
      view testId="box" tabindex=0 keydown=outer role="group" aria-label="Box" height=20
      view role="button" testId="card" press=toggle keydown=outer:
        text "Card"
      view role="button" testId="row" tabindex=0 press=toggle keydown=outer:
        text "Row"
      button "Keyboard" testId="toggle" press=toggle
      text log testId="log"
"#;

const TAKES_KEYS: u32 = 1 << 14 | 1 << 2;
const OPENS_KEYBOARD: u32 = 1 << 8;

fn start() -> (Session, wire::Mirror) {
    open(TERMINAL)
}

fn open(source: &str) -> (Session, wire::Mirror) {
    let plan = contract::compile(source).unwrap();
    let mut session = Session::boot(
        &plan.encode(),
        1,
        DEFAULT_VIEWPORT,
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut scene = wire::Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    (session, scene)
}

#[test]
fn keys_keep_their_order_and_answer_whether_the_app_took_them() {
    let (mut session, mut scene) = start();
    let screen = scene.by_test_id("screen").unwrap();
    let (shown, generation) = (scene.revision, scene.nodes[&screen].generation);
    let mut send = |key: &str| session.key(shown, screen, generation, key.into(), 1);
    // The canvas still shows the revision of the first key when a person types the next ones.
    for key in ["l", "s", " ", "Enter"] {
        assert!(!send(&format!("{key}\n\nfalse\nfalse")), "{key}");
    }
    assert!(!send("Control+c\nKeyC\nfalse\nfalse"));
    assert!(!send("Backspace\nBackspace\nfalse\nfalse"));
    assert!(!send("Backspace\nBackspace\ntrue\nfalse"));
    assert!(send("Tab\nTab\nfalse\nfalse"), "the app keeps Tab");
    assert!(!send("Shift+Tab\nTab\nfalse\nfalse"));
    assert!(!send("Escape\nEscape\nfalse\nfalse"));
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let log = &scene.nodes[&scene.by_test_id("log").unwrap()].text;
    let keys = [
        "l",
        "s",
        " ",
        "Enter",
        "^c",
        "Backspace",
        "Backspace*",
        "Tab",
        "Tab",
    ];
    let around = |key: &&str| format!("{key} ({}) ", key.trim_matches(['^', '*']));
    let heard: String = keys.iter().map(around).collect();
    assert_eq!(*log, format!("{heard}Escape "));
}

#[test]
fn a_key_for_a_mount_that_is_gone_is_not_taken() {
    let (mut session, scene) = start();
    let screen = scene.by_test_id("screen").unwrap();
    let generation = scene.nodes[&screen].generation + 1;
    assert!(!session.key(
        scene.revision,
        screen,
        generation,
        "Tab\nTab\nfalse\nfalse".into(),
        1
    ));
    assert!(session.take_and_acknowledge_delta().is_none());
}

#[test]
fn the_scene_says_which_elements_take_keys_and_which_opens_the_keyboard() {
    let (mut session, mut scene) = start();
    let flags = |scene: &wire::Mirror, name: &str| {
        scene.nodes[&scene.by_test_id(name).unwrap()].flags & (TAKES_KEYS | OPENS_KEYBOARD)
    };
    assert_eq!(flags(&scene, "screen"), TAKES_KEYS | OPENS_KEYBOARD);
    assert_eq!(flags(&scene, "box"), TAKES_KEYS);
    assert_eq!(flags(&scene, "row"), TAKES_KEYS);
    for no_tabindex in ["card", "toggle"] {
        assert_ne!(flags(&scene, no_tabindex) & TAKES_KEYS, TAKES_KEYS);
    }
    let toggle = scene.by_test_id("toggle").unwrap();
    let generation = scene.nodes[&toggle].generation;
    assert!(session.press(scene.revision, toggle, generation, 1));
    let delta = session.take_and_acknowledge_delta().unwrap();
    let screen = scene.by_test_id("screen").unwrap();
    let focus: Vec<u8> = [0x4558_5256, 1, screen, 3]
        .iter()
        .flat_map(|w| w.to_le_bytes())
        .collect();
    assert!(delta.windows(focus.len()).any(|part| part == focus));
    scene.apply(&delta);
    assert_eq!(flags(&scene, "screen"), TAKES_KEYS);
}

/// The host names the lock keys before the modifiers of a chord, and gives a press its pointer
/// after them.
#[cfg(all(exact_event_facts, exact_press_detail))]
#[test]
fn a_key_and_a_press_say_what_they_were_meant_for_and_what_sent_them() {
    let plan = contract::compile(
        r#"component App:
  state log = ""
  action first(key: string, e: KeyboardEvent):
    if key == "ArrowDown":
      preventDefault()
  action last(key: string, e: KeyboardEvent):
    log = `${log}${key} ${e.target}${e.defaultPrevented ? " prevented" : ""}${e.getModifierState("CapsLock") ? " caps" : ""}${e.getModifierState("NumLock") ? " num" : ""}${e.shiftKey ? " shift" : ""};`
  action pressed(e: MouseEvent):
    log = `${log}${e.target}[${e.pointerType}]${e.getModifierState("CapsLock") ? " caps" : ""};`
  view:
    column keydown=last:
      column keydown=first:
        view id="grid" testId="grid" tabindex=0 keydown=last role="group" aria-label="Grid" height=60
      button id="save" testId="save" press=pressed width=200 height=100 box-sizing="border-box" border-width=0 padding=0 appearance="none" aria-label="Save":
        view id="left" testId="left" width=60 height=40
      text log testId="log"
"#,
    )
    .unwrap();
    let mut session = Session::boot(
        &plan.encode(),
        1,
        DEFAULT_VIEWPORT,
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut scene = wire::Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let grid = scene.by_test_id("grid").unwrap();
    let (shown, generation) = (scene.revision, scene.nodes[&grid].generation);
    for key in [
        "CapsLock+Shift+A\nKeyA",
        "CapsLock+NumLock+ArrowDown\nArrowDown",
        "b\nKeyB",
    ] {
        session.key(shown, grid, generation, format!("{key}\nfalse\nfalse"), 1);
    }
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let save = scene.by_test_id("save").unwrap();
    let kind = exact_scene::NativeEvent::Activate as u32;
    let [x, y, ..] = scene.nodes[&scene.by_test_id("left").unwrap()].frame;
    let inner = format!("90,90,80,1,{},{}", x + 5., y + 5.);
    let edge = "199,99,32,1,199,99".to_owned();
    for value in [inner, edge, String::new()] {
        let (shown, generation) = (scene.revision, scene.nodes[&save].generation);
        assert!(session.native_event(shown, save, generation, kind, value, 1));
        scene.apply(&session.take_and_acknowledge_delta().unwrap());
    }
    assert_eq!(
        scene.nodes[&scene.by_test_id("log").unwrap()].text,
        concat!(
            "A grid caps shift;A grid caps shift;",
            "ArrowDown grid caps num;ArrowDown grid prevented caps num;",
            "b grid;b grid;left[touch] caps;save[pen];save[];"
        )
    );
}

/// Android has no default to prevent for a press, so nothing takes that `preventDefault()` away.
#[cfg(exact_event_facts)]
#[test]
fn a_key_does_not_inherit_the_answer_to_a_press() {
    let plan = contract::compile(
        r#"component App:
  state log = ""
  action pressed:
    preventDefault()
  action heard(key: string, e: KeyboardEvent):
    log = `${log}${key}${e.defaultPrevented ? " prevented" : ""};`
    if key == "a":
      preventDefault()
  view:
    column:
      view id="grid" testId="grid" tabindex=0 keydown=heard role="group" aria-label="Grid" height=60
      button "Save" testId="save" press=pressed
      text log testId="log"
"#,
    )
    .unwrap();
    let mut session = Session::boot(
        &plan.encode(),
        1,
        DEFAULT_VIEWPORT,
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut scene = wire::Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let [grid, save] = ["grid", "save"].map(|id| scene.by_test_id(id).unwrap());
    let shown = scene.revision;
    assert!(session.press(shown, save, scene.nodes[&save].generation, 1));
    for (key, taken) in [("a", true), ("b", false)] {
        let key = format!("{key}\n\nfalse\nfalse");
        assert_eq!(
            session.key(shown, grid, scene.nodes[&grid].generation, key, 1),
            taken
        );
    }
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let log = scene.by_test_id("log").unwrap();
    assert_eq!(scene.nodes[&log].text, "a;b;");
}

const FORM: &str = r#"component App:
  state log = ""
  state covered = false
  action note(kind: string, key: string, e: KeyboardEvent):
    log = `${log}${kind}${e.ctrlKey ? "^" : ""}${key}${e.repeat ? "*" : ""}${e.isComposing ? "~" : ""} `
  action pressed:
    log = "pressed"
  action down(key: string, e: KeyboardEvent):
    log = `${log}+${key}${e.repeat ? "*" : ""}${e.isComposing ? "~" : ""} `
    covered = key == "p"
  action up(key: string, e: KeyboardEvent):
    log = `${log}-${key}${e.ctrlKey ? "^" : ""} `
  view:
    column:
      column keydown=note("outer") keyup=note("outer up "):
        view testId="hint" inert=covered tabindex=0 keydown=down keyup=up role="group" aria-label="Hint" height=20
        input testId="name" keydown=down keyup=up aria-label="Name"
        input testId="deaf" aria-label="Deaf"
      column keycapture=note("capture ") keyup=note("around up "):
        input testId="inside" aria-label="Inside"
      view testId="release" tabindex=0 keyup=up role="group" aria-label="Release" height=20
      view testId="passed" tabindex=-1 keydown=down role="group" aria-label="Passed" height=20
      button "Plain" testId="plain" press=pressed keyup=up
      text log testId="log"
"#;

/// Tab passes this element by.
const PASSED_BY: u32 = 1 << 16;

/// Send a key to an element and return what the page logged for it.
fn key(session: &mut Session, scene: &mut wire::Mirror, name: &str, key: &str) -> String {
    let log = scene.by_test_id("log").unwrap();
    let before = scene.nodes[&log].text.len();
    let node = scene.any_by_test_id(name)[0];
    session.key(
        scene.revision,
        node,
        scene.nodes[&node].generation,
        key.into(),
        1,
    );
    if let Some(delta) = session.take_and_acknowledge_delta() {
        scene.apply(&delta);
    }
    scene.nodes[&log].text[before..].to_owned()
}

#[test]
fn a_field_and_a_surface_hear_a_press_and_its_release() {
    let (mut session, mut scene) = open(FORM);
    for (name, sent, heard) in [
        ("hint", " \nSpace\nfalse\nfalse", "+  outer  "),
        ("hint", " \nSpace\ntrue\nfalse", "+ * outer * "),
        ("hint", " \nSpace\nfalse\nfalse\nup", "-  outer up   "),
        ("name", "a\nKeyA\nfalse\ntrue", "+a~ outera~ "),
        (
            "name",
            "Control+a\nKeyA\nfalse\nfalse\nup",
            "-a^ outer up ^a ",
        ),
        ("inside", "a\nKeyA\nfalse\nfalse", "capture a "),
        ("inside", "a\nKeyA\nfalse\nfalse\nup", "around up a "),
        ("release", "a\nKeyA\nfalse\nfalse", ""),
        ("release", "a\nKeyA\nfalse\nfalse\nup", "-a "),
    ] {
        assert_eq!(
            key(&mut session, &mut scene, name, sent),
            heard,
            "{name} {sent}"
        );
    }
}

#[test]
fn the_scene_marks_each_element_that_a_key_goes_to() {
    let (_, scene) = open(FORM);
    for (name, hears, passed) in [
        ("hint", true, false),
        ("name", true, false),
        ("deaf", false, false),
        ("inside", true, false),
        ("release", true, false),
        ("passed", true, true),
        ("plain", false, false),
    ] {
        let flags = scene.nodes[&scene.by_test_id(name).unwrap()].flags;
        assert_eq!(flags & (1 << 14) != 0, hears, "{name}");
        assert_eq!(flags & PASSED_BY != 0, passed, "{name}");
    }
}

#[test]
fn a_release_reaches_an_element_that_takes_no_more_presses() {
    let (mut session, mut scene) = open(FORM);
    let press = "p\nKeyP\nfalse\nfalse";
    assert_eq!(key(&mut session, &mut scene, "hint", press), "+p ");
    assert_eq!(
        key(&mut session, &mut scene, "hint", press),
        "",
        "the hint is inert"
    );
    let release = format!("{press}\nup");
    assert_eq!(
        key(&mut session, &mut scene, "hint", &release),
        "-p outer up p "
    );
}

#[test]
fn the_field_of_an_open_alert_hears_a_press_and_its_release() {
    let (mut session, mut scene) = open(
        r#"component App:
  state log = ""
  action hear(key: string):
    log = `${log}${key} `
  action ask:
    showModal("rename")
  view:
    column:
      button "Rename" testId="ask" press=ask
      text log testId="log"
      dialog id="rename" role="alertdialog" aria-label="Rename deck":
        input testId="name" keydown=hear keyup=hear aria-label="Name"
        button "Save" press=ask commandfor="rename" command="close"
        button "Cancel" commandfor="rename" command="close"
"#,
    );
    let ask = scene.by_test_id("ask").unwrap();
    assert!(session.press(scene.revision, ask, scene.nodes[&ask].generation, 1));
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    for sent in ["a\nKeyA\nfalse\nfalse", "a\nKeyA\nfalse\nfalse\nup"] {
        assert_eq!(key(&mut session, &mut scene, "name", sent), "a ");
    }
}

/// Android moves its focus first, so each event names the other element of the move.
#[cfg(exact_focus_pairs)]
#[test]
fn a_canvas_and_a_box_hear_the_focus_like_a_field() {
    let (mut session, mut scene) = open(
        r#"component App:
  state log = ""
  action hear(key: string):
    log = `${log}${key} `
  action came(name: string, e: FocusEvent):
    log = `${log}${name}<${match e.relatedTarget { case some(id) => id, case none => "none" }} `
  action went(name: string, e: FocusEvent):
    log = `${log}${name}>${match e.relatedTarget { case some(id) => id, case none => "none" }} `
  action around:
    log = `${log}in `
  view:
    column focusin=around:
      canvas id="screen" testId="screen" tabindex=0 keydown=hear focus=came("screen") blur=went("screen") aria-label="Terminal" height=60
      view id="box" testId="box" tabindex=0 autofocus=true keydown=hear focus=came("box") blur=went("box") role="group" aria-label="Box" height=20
      view testId="plain" tabindex=0 keydown=hear role="group" aria-label="Plain" height=20
      text log testId="log"
"#,
    );
    const FOCUS: u32 = 4;
    const BLUR: u32 = 5;
    const LISTENS: u32 = 3 << 12;
    let ids = ["screen", "box"].map(|name| scene.by_test_id(name).unwrap());
    let [canvas, group] = ids;
    assert_eq!(ids.map(|id| scene.nodes[&id].flags & LISTENS), [LISTENS; 2]);
    let plain = scene.by_test_id("plain").unwrap();
    // Only the column around it hears this one, and only its focus.
    assert_eq!(scene.nodes[&plain].flags & LISTENS, 1 << 12);
    assert_eq!(ids.map(|id| scene.nodes[&id].autofocus), [false, true]);
    let named = |id: u32| format!("{id} {}", scene.nodes[&id].generation);
    let (to_canvas, to_group) = (named(canvas), named(group));
    for (node, kind, other) in [
        (group, FOCUS, ""),
        (group, BLUR, &to_canvas),
        (canvas, FOCUS, &to_group),
        (canvas, BLUR, ""),
    ] {
        let generation = scene.nodes[&node].generation;
        let sent = session.native_event(scene.revision, node, generation, kind, other.into(), 1);
        assert!(sent, "{node} {kind}");
    }
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let log = &scene.nodes[&scene.by_test_id("log").unwrap()].text;
    assert_eq!(log, "box<none in box>screen screen<box in screen>none ");
}

#[cfg(exact_focus_groups)]
#[test]
fn a_listener_outside_a_vertical_toolbar_hears_the_source() {
    let (mut session, mut scene) = open(
        r#"component App:
  state log = ""
  action hear(k: string):
    log = log + k
  action clear:
    log = ""
  view:
    column keydown=hear testId="outside":
      column role="toolbar" aria-label="Format" aria-orientation="vertical" testId="tools":
        button "Bold" testId="bold" press=clear
        button "Italic" testId="italic" keyup=hear press=clear
      text log testId="log"
"#,
    );
    let flags = |name| scene.nodes[&scene.any_by_test_id(name)[0]].flags;
    assert_ne!(flags("outside") & (1 << 5), 0);
    assert_eq!(flags("tools") & (1 << 5), 0);
    assert_ne!(flags("tools") & (1 << 17), 0);
    assert_ne!(flags("italic") & (1 << 17), 0);
    assert_eq!(
        key(
            &mut session,
            &mut scene,
            "italic",
            "ArrowUp\nArrowUp\nfalse\nfalse\nup"
        ),
        "ArrowUp"
    );
    assert_eq!(
        key(
            &mut session,
            &mut scene,
            "bold",
            "ArrowDown\nArrowDown\nfalse\nfalse"
        ),
        "ArrowDown"
    );
}

#[cfg(exact_focus_groups)]
#[test]
fn a_nested_group_ends_toolbar_routing() {
    for role in ["dialog", "menu", "radiogroup"] {
        let (mut session, mut scene) = open(&format!(
            r#"component App:
  state log = ""
  action hear(k: string):
    log = log + k
  view:
    column keydown=hear:
      row role="toolbar" aria-label="Format":
        column role="{role}" aria-label="Choose":
          button "Bold" testId="bold" press=hear("Bold")
      text log testId="log"
"#
        ));
        assert_eq!(
            key(&mut session, &mut scene, "bold", "a\nKeyA\nfalse\nfalse"),
            "",
            "{role}"
        );
    }
}

#[cfg(exact_focus_groups)]
#[test]
fn a_toolbar_button_can_cancel_navigation_and_activation() {
    for index in ["", "tabindex=0"] {
        check_button_keys(index);
    }
}

#[cfg(exact_focus_groups)]
fn check_button_keys(index: &str) {
    let (mut session, scene) = open(&format!(
        r#"component App:
  state label = "Bold"
  action hear(k: string):
    if k == "ArrowRight" || k == "Enter" || k == " ":
      preventDefault()
  action pick:
    label = "Selected"
  view:
    row role="toolbar" aria-label="Format":
      button label testId="bold" {index} keydown=hear press=pick
      button "Italic" press=pick
"#
    ));
    let node = scene.any_by_test_id("bold")[0];
    let flags = scene.nodes[&node].flags;
    assert_ne!(flags & (1 << 5), 0);
    let mut send = |key: &str| {
        let code = if key == " " { "Space" } else { key };
        session.key(
            scene.revision,
            node,
            scene.nodes[&node].generation,
            format!("{key}\n{code}\nfalse\nfalse"),
            1,
        )
    };
    assert!(send("ArrowRight"));
    assert!(!send("ArrowLeft"));
    assert!(send("Enter"));
    assert!(send(" "));
}

#[cfg(exact_choice_keys)]
#[test]
fn a_listbox_and_a_tree_say_how_they_take_their_keys() {
    const HORIZONTAL: u32 = 1 << 17;
    const RTL: u32 = 1 << 8;
    const APP: u32 = HORIZONTAL | RTL;
    let (mut session, mut scene) = open(
        r#"component App:
  state field = false
  state log = ""
  action hear(k: string):
    log = log + k
  action toggle:
    field = !field
  view:
    column:
      column role="listbox" testId="column":
        button "One" role="option" press=toggle
      row role="listbox" aria-orientation="horizontal" testId="row":
        button "One" role="option" press=toggle
      row role="listbox" aria-orientation="horizontal" direction="rtl" testId="row-rtl":
        button "One" role="option" press=toggle
      column role="tree" testId="tree":
        button "One" role="treeitem" press=toggle
      column role="tree" direction="rtl" testId="tree-rtl":
        button "One" role="treeitem" press=toggle
      column role="listbox" aria-activedescendant="active" testId="active-list":
        button "One" id="active" role="option" press=toggle
      column role="listbox" keycapture=hear testId="own":
        button "One" role="option" press=toggle
      column id="popup" role="listbox" testId="popup":
        button "One" role="option" press=toggle
      button "Field" testId="toggle" press=toggle
      if field:
        input aria-label="Find" role="combobox" aria-controls="popup"
"#,
    );
    let bits = |scene: &wire::Mirror, name| {
        scene.nodes[&scene.any_by_test_id(name)[0]].flags & (HORIZONTAL | RTL)
    };
    for (name, expected) in [
        ("column", 0),
        ("row", HORIZONTAL),
        ("row-rtl", RTL),
        ("tree", 0),
        ("tree-rtl", RTL),
        ("active-list", APP),
        ("popup", 0),
    ] {
        assert_eq!(bits(&scene, name), expected, "{name}");
    }
    let own = scene.nodes[&scene.any_by_test_id("own")[0]].flags;
    assert_ne!(own & (1 << 5), 0, "the app hears the keys of this listbox");

    // The field takes the keys of the listbox while it is there.
    for expected in [APP, 0] {
        let toggle = scene.any_by_test_id("toggle")[0];
        assert!(session.press(scene.revision, toggle, scene.nodes[&toggle].generation, 1));
        scene.apply(&session.take_and_acknowledge_delta().unwrap());
        assert_eq!(bits(&scene, "popup"), expected);
    }
}

#[cfg(exact_choice_keys)]
#[test]
fn a_listener_around_an_option_or_a_tree_item_hears_its_keys_first() {
    for (group, item) in [("listbox", "option"), ("tree", "treeitem")] {
        let (mut session, scene) = open(&format!(
            r#"component App:
  action hear(k: string):
    if k == "ArrowDown":
      preventDefault()
  action pick:
    focus("bold")
  view:
    column keydown=hear:
      column role="{group}":
        button "Bold" id="bold" testId="bold" role="{item}" press=pick
"#
        ));
        let node = scene.any_by_test_id("bold")[0];
        let mut send = |key: &str| {
            let sent = format!("{key}\n{key}\nfalse\nfalse");
            session.key(scene.revision, node, scene.nodes[&node].generation, sent, 1)
        };
        assert!(send("ArrowDown"), "{group}");
        assert!(!send("ArrowUp"), "{group}");
    }
}

#[cfg(exact_choice_keys)]
#[test]
fn a_choice_key_mounts_its_destination_before_the_canvas_gets_focus() {
    let (mut session, mut scene) = open(
        r#"component App:
  state picked = 0
  action pick(i: number):
    picked = i
  view:
    list virtualized=true role="tree" testId="files" height=120 estimated-item-height=40:
      for i in range(500) key=i:
        button (i == 401 ? "Zoom" : i == 420 ? "Zebra" : i.toString()) role="treeitem" testId=i.toString() height=40 disabled=(i == 499) press=pick(i)
"#,
    );
    let list = scene.by_test_id("files").unwrap();
    assert_ne!(
        scene.nodes[&list].flags & exact_scene::flag::FIELDREADONLY,
        0
    );
    let mut focused = scene.by_test_id("0").unwrap();
    for (key, name) in [
        ("PageDown", "2"),
        ("PageUp", "0"),
        ("End", "498"),
        ("Home", "0"),
        ("type z", "401"),
        ("type ze", "420"),
    ] {
        if !key.starts_with("Page") {
            assert!(scene.by_test_id(name).is_none());
        }
        assert!(session.native_event(
            scene.revision,
            focused,
            scene.nodes[&focused].generation,
            20,
            format!("choice {key}"),
            1,
        ));
        scene.apply(&session.take_and_acknowledge_delta().unwrap());
        focused = scene.by_test_id(name).unwrap();
        assert_eq!(
            scene.reveals.last().map(|r| (r[0], r[1])),
            Some((focused, 12))
        );
        #[cfg(exact_list_reveals)]
        assert_eq!(scene.reveals[0][..2], [focused, 1]);
    }
}
