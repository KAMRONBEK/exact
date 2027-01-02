//! A container hears a press before what is in it, and a press on the controls in it.
use super::*;

/// Press each element of `expected` and compare the log, which one action of the page can restart.
fn presses(display: &mut Display, expected: &[(&str, &str)]) {
    for (id, log) in expected {
        let [x, y, ..] = support::bounds(display, id);
        let at = (x + 60, y + 15);
        send(
            display,
            [MouseDown(at.0, at.1, NONE), MouseUp(at.0, at.1, NONE)],
        );
        assert_eq!(display.host.text("log").unwrap_or_default(), *log, "{id}");
    }
}

#[test]
fn seeded_a_container_hears_a_press_before_its_child() {
    let mut display = open(include_str!(
        "../../../../../apple/tool/tests/gestures/down-capture/app.contract"
    ));
    send(&mut display, [Resize((300, 800), 96), Expose]);
    let expected = [
        ("card", "card M I D P"),
        ("stop", "stop M P"),
        ("prevent", "prevent M I D P"),
        ("off", "off M I D"),
        ("plain", "plain M I"),
        ("scroll", "scroll"),
        ("pass", "pass P"),
        ("blocked", "blocked"),
        ("group", "group"),
        ("move", "move D"),
        ("inside", "inside D"),
    ];
    presses(&mut display, &expected);
}

#[test]
fn seeded_a_container_hears_presses_that_what_is_in_it_keeps() {
    let source = r##"component App:
  state log = ""
  state lower = false
  action clear:
    log = ""
    lower = false
  action hear(what: string, e: PointerEvent):
    log = `${log}${what} ${e.target} ${e.offsetX},${e.offsetY}; `
  action say(what: string):
    log = `${log}${what}; `
  action lowers(e: PointerEvent):
    lower = true
    log = `${log}lowers ${e.offsetY}; `
  view:
    column width=300 height=400:
      column pointerdowncapture=hear("field") width=300 height=40:
        input id="name" aria-label="Name" value="" width=200 height=40
      column pointerdowncapture=hear("range") width=300 height=40:
        input id="level" type="range" value=50 aria-label="Level" pointerdown=hear("level") width=200 height=40
      box id="edge" width=92 height=32 pointerdowncapture=hear("edge") border="4px solid red"
      scroll height=40 width=200 pointerdowncapture=hear("list"):
        box id="tall" width=100 height=40
        box id="second" width=100 height=40 pointerdowncapture=hear("row") pointerdown=hear("down") pointerup=say("up")
      column width=200 height=40 pointerdowncapture=hear("around"):
        button "Fixed" id="fixed" margin-left=210 width=80 height=30 disabled=true
      column width=200 height=40 pointerdowncapture=hear("first") pointerdown=hear("nearest"):
        box id="moves" width=100 height=40 pointerup=say("up")
      column width=200 height=(lower ? 80 : 40) padding-top=(lower ? 40 : 0) pointerdowncapture=lowers:
        box id="low" width=100 height=40 pointerdowncapture=hear("inner") pointerdown=hear("box")
      text log testId="log"
      button press=clear testId="clear" position="absolute" top=380 left=0 width=40 height=20:
        text "x"
"##;
    let mut display = open(source);
    send(&mut display, [Resize((300, 400), 96), Expose]);
    let click = |x, y| [MouseDown(x, y, NONE), MouseUp(x, y, NONE)];
    for (at, log) in [
        // A text field and a slider keep the press, and the container still hears it.
        ((20, 20), "field name 20,20;"),
        ((20, 60), "range level 20,20; level level 20,20;"),
        // The offset starts at the padding edge.
        ((20, 100), "edge edge 16,16;"),
        ((20, 140), "list tall 20,20;"),
        // This button is outside the box of its column.
        ((220, 170), "around fixed 220,10;"),
        // The box holds the press and hears no down, so the nearest listener around it does.
        ((20, 220), "first moves 20,20; nearest moves 20,20; up;"),
        // Each listener keeps its place from before the first action moved it.
        ((20, 260), "lowers 20; inner low 20,20; box low 20,20;"),
    ] {
        send(&mut display, click(at.0, at.1));
        assert_eq!(heard(&mut display), log);
    }
    send(&mut display, [Wheel(20, 140, 400.)]);
    support::show(&mut display);
    send(&mut display, click(20, 140));
    let expected = "list second 20,20; row second 20,20; down second 20,20; up;";
    assert_eq!(heard(&mut display), expected);
}

/// Press a place and then let go elsewhere. The result is what the page heard.
fn press_at(display: &mut Display, (x, y): (i32, i32)) -> String {
    send(display, [MouseDown(x, y, NONE), MouseUp(x, y, NONE)]);
    heard(display)
}

/// The places and the logs are those of Chromium, which the GTK test has too.
#[test]
fn seeded_a_container_hears_a_press_on_each_control_and_its_end() {
    let source = r##"component App:
  state log = ""
  state on = false
  state level = 50
  action clear:
    log = ""
  action hear(what: string, e: PointerEvent):
    log = `${log}${what} ${e.target} ${e.offsetX},${e.offsetY} ${e.buttons}; `
  action picked(files: Picked[]):
    log = "picked"
  view:
    column width=300 height=440:
      column id="all" LISTENS pointerdown=hear("down") pointerup=hear("up") width=300 height=400:
        input type="checkbox" id="check" testId="check" aria-label="Check" bind=on width=40 height=40
        input type="checkbox" role="switch" id="loud" aria-label="Loud" checked=false width=60 height=40
        select id="size" aria-label="Size" value="s" width=100 height=40:
          option "Small" value="s"
          option "Large" value="l"
        input id="name" aria-label="Name" value="" width=200 height=40
        textarea id="notes" aria-label="Notes" value="" width=200 height=40
        input type="range" id="level" aria-label="Level" bind=level width=200 height=40
        input type="file" change=picked id="file" aria-label="File" width=200 height=40
        input type="color" id="hue" aria-label="Hue" value="#336699" width=60 height=40
        button "Off" id="off" disabled=true width=100 height=40
        input id="shut" aria-label="Shut" value="" disabled=true width=100 height=40
      text `On ${on}, ${level}` testId="now"
      text log testId="log"
      button press=clear testId="clear" position="absolute" top=420 left=0 width=40 height=20:
        text "x"
"##;
    let ids = [
        "check", "loud", "size", "name", "notes", "level", "file", "hue", "off", "shut",
    ];
    for (listens, captures) in [("", false), (r#"pointerdowncapture=hear("around")"#, true)] {
        let mut display = open(&source.replace("LISTENS", listens));
        send(&mut display, [Resize((300, 480), 96), Expose]);
        for (row, id) in ids.iter().enumerate() {
            let y = 40 * row as i32 + 20;
            let around = captures.then(|| format!("around {id} 20,{y} 1; "));
            let log = format!("down {id} 20,{y} 1; up {id} 20,{y} 0;");
            let log = around.unwrap_or_default() + &log;
            assert_eq!(press_at(&mut display, (20, y)), log);
        }
        assert_eq!(display.host.text("now").as_deref(), Some("On true, 5"));
    }
}

#[test]
fn seeded_an_element_hears_a_press_in_the_field_that_has_the_focus() {
    let source = page(
        r#"      box pointerdown=down pointermove=move pointerup=up pointercancel=lost pan=slid padding=10 width=200 height=100:
        input bind=words aria-label="Name" testId="name" width=100 height=30"#,
    );
    let source = source
        .replace("  state wide", "  state words = \"\"\n  state wide")
        .replace(
            "  action go:",
            "  action slid(x: number, y: number):\n    log = `${log}slid `\n  action go:",
        );
    let mut display = open(&source);
    send(&mut display, [MouseDown(30, 20, NONE), Lift(30, 20, NONE)]);
    assert_eq!(heard(&mut display), "down 30,20 up 30,20");
    let name = display.host.find("name");
    display.host.set_focus(name);
    send(&mut display, [Expose]);
    assert_eq!(display.host.text("log").unwrap_or_default(), "");
    // The editor of the window acts on the press, and sends this for the page. The field keeps the
    // focus, and its drag selects text and moves no `pan`.
    let steps = [
        FieldDown(30, 20, NONE),
        drag(150, 80, NONE),
        Lift(150, 80, NONE),
        FieldDown(40, 20, NONE),
        Cancel,
    ];
    send(&mut display, steps);
    assert_eq!(display.host.focus(), name);
    let log = display.host.text("log").unwrap();
    assert_eq!(
        log,
        "down 30,20 move 150,80 up 150,80 down 40,20 lost 40,20 "
    );
}

/// As on the web, the press moves the focus after its listener, so the button has it in the end.
#[test]
fn seeded_a_button_whose_listener_moves_the_focus_keeps_its_press() {
    let source = page(
        r#"      button press=go pointerdown=ask pointerup=up pointercancel=lost width=100 height=30:
        text "Ask"
      input id="code" testId="code" aria-label="Code" value="" width=100 height=30"#,
    );
    let source = source.replace(
        "  action go:",
        "  action ask:\n    focus(\"code\")\n  action go:",
    );
    let mut display = open(&source);
    send(&mut display, [MouseDown(10, 10, NONE), Expose]);
    let focus = display.host.focus();
    assert!(focus.is_some() && focus != display.host.find("code"));
    send(&mut display, [MouseUp(10, 10, NONE)]);
    let log = display.host.text("log").unwrap();
    assert_eq!(log, "up 10,10 press ");
}

#[test]
fn seeded_a_down_after_a_capture_listener_has_its_end() {
    let source = r##"component App:
  state log = ""
  action clear:
    log = ""
  action hear(what: string, e: PointerEvent):
    log = `${log}${what} ${e.target} ${e.offsetX},${e.offsetY}; `
  action say(what: string):
    log = `${log}${what}; `
  action stop:
    log = `${log}stop; `
    stopPropagation()
  view:
    column width=300 height=400:
      column width=100 height=40 pointerdowncapture=hear("around") pointerdown=hear("down") pointerup=say("up"):
        button "Out" id="out" margin-left=110 width=80 height=30
      column width=300 height=40 pointer-events="none" pointerdowncapture=hear("around") pointerdown=hear("down") pointerup=say("up"):
        button "Through" id="through" pointer-events="auto" width=80 height=30
      column width=300 height=40 pointerdowncapture=hear("around") pointerdown=hear("down") pointerup=say("up"):
        box id="first" width=300 height=40 pointerup=say("inner"):
          input id="name" aria-label="Name" value="" width=150 height=40
      column width=300 height=40 pointerdowncapture=hear("around") pointerdown=hear("down") pointerup=say("up"):
        box id="second" width=300 height=40 pointerup=say("inner"):
          input id="level" type="range" value=50 aria-label="Level" width=150 height=40
      column width=300 height=40 pointerdowncapture=stop pointerdown=hear("down") pointerup=say("up"):
        button "Off" disabled=true pointerdown=say("own down") pointerup=say("own up") width=150 height=40
      text log testId="log"
      button press=clear testId="clear" position="absolute" top=380 left=0 width=40 height=20:
        text "x"
"##;
    let mut display = open(source);
    send(&mut display, [Resize((300, 400), 96), Expose]);
    for (at, log) in [
        // This button is outside the box of its column, which a press alone would not reach.
        ((150, 20), "around out 150,20; down out 150,20; up;"),
        ((20, 60), "around through 20,20; down through 20,20; up;"),
        // The box holds the press of what is in it, and hears the end in place of the column.
        ((20, 100), "around name 20,20; down name 20,20; inner;"),
        ((20, 140), "around level 20,20; down level 20,20; inner;"),
        // The box holds the press and hears its end.
        ((200, 100), "around first 200,20; down first 200,20; inner;"),
        // As in Chromium, a listener that stops the down stops no up.
        ((20, 180), "stop; own up;"),
    ] {
        assert_eq!(press_at(&mut display, at), log);
    }
}

#[test]
fn seeded_what_is_over_the_page_hears_a_press_where_it_shows() {
    let source = r##"component App:
  state log = ""
  action clear:
    log = ""
  action hear(what: string, e: PointerEvent):
    log = `${log}${what} ${e.target} ${e.offsetX},${e.offsetY}; `
  action who(what: string, e: PointerEvent):
    log = `${log}${what} ${e.target}; `
  action panel:
    showPopover("info", source="source")
  action alert:
    showModal("alert")
  action card:
    showModal("card")
  view:
    column width=400 height=400:
      PAGE
      box id="source" width=40 height=20
      button press=panel testId="open-panel" width=40 height=20:
        text "p"
      button press=alert testId="open-alert" width=40 height=20:
        text "a"
      button press=card testId="open-card" width=40 height=20:
        text "c"
      text log testId="log"
      button press=clear testId="clear" position="absolute" top=380 left=0 width=40 height=20:
        text "x"
      column pointerdowncapture=who("outside") pointerdown=who("outside"):
        column id="info" popover="manual" width=200 height=80 pointerdowncapture=hear("info"):
          button "In" testId="in" id="in" width=100 height=30 pointerdown=hear("down")
          box id="low" width=100 height=30 pointerdowncapture=hear("low")
      dialog id="alert" role="alertdialog" aria-label="Sure?" pointerdowncapture=who("alert"):
        text "This"
        button "Cancel" id="cancel" testId="cancel" commandfor="alert" command="close" pointerdown=hear("down")
        button "Keep" id="keep" testId="keep" press=clear commandfor="alert" command="close" pointerdown=hear("down")
      dialog id="card" aria-label="Card" pointerdowncapture=hear("card"):
        button "Alpha" id="alpha" testId="alpha" width=100 height=30 pointerdown=hear("down")
        button "Beta" id="beta" testId="beta" width=100 height=30 disabled=true
"##;
    let plain = r#"box id="page" width=400 height=100"#;
    let listens = format!(r#"{plain} pointerdowncapture=hear("page")"#);
    for (page, outside) in [(plain, ""), (&listens, "page page 20,20; ")] {
        let opened = |button: &str| {
            let mut display = open(&source.replace("PAGE", page));
            send(&mut display, [Resize((400, 400), 96), Expose]);
            support::click(&mut display, button);
            display
        };
        let down = |display: &mut Display, at: (i32, i32)| {
            let before = display.host.text("log").unwrap_or_default();
            send(display, [MouseDown(at.0, at.1, NONE)]);
            let log = display.host.text("log").unwrap_or_default();
            // Let go elsewhere, which presses no button.
            send(display, [MouseUp(399, 399, NONE)]);
            log.strip_prefix(&before).unwrap().to_owned()
        };
        // The corner of a button as the window shows it.
        let corner = |display: &Display, name: &str| {
            let node = display.host.find(name).unwrap();
            let controls = &display.host.presented().unwrap().controls;
            let rect = controls.iter().find(|c| c.node == node).unwrap().rect;
            (rect.x, rect.y)
        };

        let mut display = opened("open-panel");
        let (x, y) = corner(&display, "in");
        let log = down(&mut display, (x + 10, y + 10));
        assert_eq!(log, "info in 10,10; down in 10,10; ");
        let log = down(&mut display, (x + 10, y + 40));
        assert_eq!(log, "info low 10,40; low low 10,10; ");
        // The page beside an open panel hears its own presses.
        assert_eq!(down(&mut display, (20, 20)), outside);

        let mut display = opened("open-alert");
        for name in ["cancel", "keep"] {
            let (x, y) = corner(&display, name);
            let log = down(&mut display, (x + 5, y + 5));
            assert_eq!(log, format!("alert {name}; down {name} 5,5; "));
        }
        assert_eq!(down(&mut display, (5, 5)), "alert alert; ");

        let mut display = opened("open-card");
        let (x, y) = corner(&display, "alpha");
        let log = down(&mut display, (x + 10, y + 10));
        assert_eq!(log, "card alpha 10,10; down alpha 10,10; ");
        let log = down(&mut display, (x + 10, y + 40));
        assert_eq!(log, "card beta 10,40; ");
    }
}

#[test]
fn seeded_a_capture_listener_runs_before_the_press_moves_the_focus() {
    let source = r##"component App:
  state log = ""
  action say(what: string):
    log = `${log}${what}; `
  action ask:
    showModal("card")
  view:
    column width=300 height=400:
      column width=300 height=80 pointerdowncapture=say("around") pointerdown=say("down"):
        input id="name" aria-label="Name" value="" focus=say("focus") blur=say("blur") width=150 height=40
        box width=300 height=40
      box width=300 height=40 pointerdowncapture=ask
      button "Panel" popovertarget="early" width=150 height=30
      text log testId="log"
      column id="early" popover="auto" width=80 height=40 toggle=say("toggle"):
        text "Early"
      dialog id="card" aria-label="Card" width=200 height=100:
        button "Close" testId="close" commandfor="card" command="close"
"##;
    let mut display = open(source);
    send(&mut display, [Resize((300, 400), 96), Expose]);
    let mut before = String::new();
    for (y, log) in [
        (20, "around; down; focus; "),
        (60, "around; down; blur; "),
        (135, "toggle; "),
        (60, "around; down; toggle; "),
    ] {
        send(
            &mut display,
            [MouseDown(100, y, NONE), MouseUp(100, y, NONE)],
        );
        support::show(&mut display);
        let after = display.host.text("log").unwrap();
        assert_eq!(after.strip_prefix(&before), Some(log), "{y}");
        before = after;
    }
    // The press of a listener that opens a dialog leaves the focus in the dialog.
    let press = [MouseDown(20, 100, NONE), MouseUp(20, 100, NONE)];
    send(&mut display, press);
    support::show(&mut display);
    let close = display.host.find("close");
    assert!(close.is_some() && display.host.focus() == close);
}

#[test]
fn a_press_is_heard_before_it_moves_the_focus() {
    let source = r##"component App:
  state log = ""
  action say(what: string):
    log = `${log}${what}; `
  action ask:
    showModal("card")
  view:
    column width=300 height=400:
      column width=300 height=80 pointerdown=say("down"):
        input id="name" aria-label="Name" value="" focus=say("focus") blur=say("blur") width=150 height=40
        box width=300 height=40
      box width=300 height=40 pointerdown=ask
      button "Panel" popovertarget="early" width=150 height=30
      text log testId="log"
      column id="early" popover="auto" width=80 height=40 toggle=say("toggle"):
        text "Early"
      dialog id="card" aria-label="Card" width=200 height=100:
        button "Close" testId="close" commandfor="card" command="close"
"##;
    let mut display = open(source);
    send(&mut display, [Resize((300, 400), 96), Expose]);
    let mut before = String::new();
    for (y, log) in [
        (20, "down; focus; "),
        (60, "down; blur; "),
        (135, "toggle; "),
        (60, "down; toggle; "),
    ] {
        send(
            &mut display,
            [MouseDown(100, y, NONE), MouseUp(100, y, NONE)],
        );
        support::show(&mut display);
        let after = display.host.text("log").unwrap();
        assert_eq!(after.strip_prefix(&before), Some(log), "{y}");
        before = after;
    }
    // The focus stays in a dialog that the listener opened.
    let press = [MouseDown(20, 100, NONE), MouseUp(20, 100, NONE)];
    send(&mut display, press);
    support::show(&mut display);
    let close = display.host.find("close");
    assert!(close.is_some() && display.host.focus() == close);
}

/// The release of a press that opened a popover is outside it too, so the popover closes, as in
/// Chromium. A manual one stays.
#[test]
fn a_popover_that_a_press_opens_closes_as_the_press_ends() {
    let source = r##"component App:
  state log = ""
  action say(what: string, e: ToggleEvent):
    log = `${log}${what} ${e.newState}; `
  action late:
    showPopover("late", source="box")
  action pinned:
    showPopover("pinned", source="box")
  view:
    column width=300 height=400:
      box id="box" width=300 height=40 EVENT=late
      button "Late" EVENT=late width=150 height=40
      box width=300 height=40 EVENT=pinned
      button "Early" popovertarget="early" width=150 height=40
      box width=300 height=40
      text log testId="log"
      column id="early" popover="auto" position-area="right" width=80 height=40 toggle=say("early"):
        text "Early"
      column id="late" popover="auto" position-area="right" width=80 height=40 toggle=say("late"):
        text "Late"
      column id="pinned" popover="manual" position-area="right" width=80 height=40 toggle=say("pinned"):
        text "Pinned"
"##;
    for event in ["pointerdown", "pointerdowncapture"] {
        let mut display = open(&source.replace("EVENT", event));
        send(&mut display, [Resize((300, 400), 96), Expose]);
        let mut before = String::new();
        for (y, down, up) in [
            (20, "late open; ", "late closed; "),
            (60, "late open; ", "late closed; "),
            (140, "", "early open; "),
            (180, "", "early closed; "),
            (140, "", "early open; "),
            (20, "early closed; late open; ", "late closed; "),
            (140, "", "early open; "),
            (100, "pinned open; ", "early closed; "),
            (180, "", ""),
        ] {
            for (input, log) in [(MouseDown(20, y, NONE), down), (MouseUp(20, y, NONE), up)] {
                send(&mut display, [input]);
                support::show(&mut display);
                let after = display.host.text("log").unwrap();
                assert_eq!(after.strip_prefix(&before), Some(log), "{event}: {y}");
                before = after;
            }
        }
    }
}

/// Chromium dismisses after the listeners of `pointerup`, so a popover that one of them opens
/// closes with that same release.
#[test]
fn a_popover_that_a_release_opens_closes_with_it() {
    let source = r##"component App:
  state log = "log: "
  action say(e: ToggleEvent):
    log = `${log}${e.newState}; `
  action show:
    log = `${log}up; `
    showPopover("card", source="box")
  view:
    column width=300 height=200:
      box id="box" width=300 height=40 pointerup=show
      text log testId="log"
      column id="card" popover="auto" position-area="bottom" width=80 height=40 toggle=say:
        text "Card" testId="card"
"##;
    let mut display = open(source);
    send(&mut display, [Resize((300, 200), 96), Expose]);
    send(
        &mut display,
        [MouseDown(20, 20, NONE), MouseUp(20, 20, NONE)],
    );
    support::show(&mut display);
    let log = display.host.text("log");
    assert_eq!(log.as_deref(), Some("log: up; open; closed; "));
}

#[test]
fn a_slider_that_its_listener_takes_away_ends_the_press() {
    let source = r##"component App:
  state log = ""
  state off = false
  action say(what: string):
    log = `${log}${what}; `
  action moved(what: string, to: number):
    log = `${log}${what}; `
  action down:
    log = `${log}down; `
    off = true
    OPEN
  view:
    column width=300 height=400:
      input type="range" value=50 GONE pointerdown=down pointermove=say("move") pointerup=say("up") pointercancel=say("cancel") input=moved("input") change=moved("change") aria-label="Level" width=200 height=40
      text log testId="log"
      dialog id="over" aria-label="Over":
        button "Close"
"##;
    for (gone, opens) in [
        ("disabled=off", ""),
        (r#"display=(off ? "none" : "flex")"#, ""),
        ("", r#"showModal("over")"#),
    ] {
        let mut display = open(&source.replace("GONE", gone).replace("OPEN", opens));
        send(&mut display, [Resize((300, 400), 96), Expose]);
        send(&mut display, [MouseDown(20, 20, NONE), Expose]);
        send(&mut display, [drag(60, 20, NONE), MouseUp(60, 20, NONE)]);
        let log = display.host.text("log").unwrap();
        assert_eq!(log, "down; cancel; ", "{gone}{opens}");
    }
}
