//! `pointerdown`, `pointermove` and `pointerup` without a window (LLP 1271.005 D12).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{Button, Held, Input, Input::*, PointerType};
use exact_windows_app::Standard;

type Display = exact_windows::Display<Standard>;

const NONE: Held = Held::NONE;

fn open_at(source: &str, dpi: u32) -> Display {
    let mut display = support::open(source);
    send(
        &mut display,
        [Resize((200 * dpi / 96, 200 * dpi / 96), dpi), Expose],
    );
    display
}

fn open(source: &str) -> Display {
    open_at(source, 96)
}

fn send<const N: usize>(display: &mut Display, inputs: [Input; N]) {
    for input in inputs {
        support::send(display, input);
    }
}

/// A move with the button down, after more than four layout units.
fn drag(x: i32, y: i32, held: Held) -> Input {
    MouseMove(x, y, held, Button::Dragged)
}

/// What the page heard since the last call.
fn heard(display: &mut Display) -> String {
    let log = display.host.text("log").unwrap_or_default();
    let node = display.host.find("clear").unwrap();
    display.host.set_focus(Some(node));
    send(display, [Stroke("Enter", NONE, false)]);
    assert_eq!(display.host.text("log").unwrap_or_default(), "");
    log.trim_end().to_owned()
}

fn page(body: &str) -> String {
    format!(
        r##"component App:
  state log = ""
  state wide = 100
  action clear:
    log = ""
  action down(e: PointerEvent):
    log = `${{log}}down ${{e.offsetX}},${{e.offsetY}} `
  action move(e: PointerEvent):
    log = `${{log}}move ${{e.offsetX}},${{e.offsetY}} `
  action up(e: PointerEvent):
    log = `${{log}}up ${{e.offsetX}},${{e.offsetY}} `
  action lost(e: PointerEvent):
    log = `${{log}}lost ${{e.offsetX}},${{e.offsetY}} `
  action whole(e: PointerEvent):
    log = `${{log}}${{e.clientX}},${{e.clientY}} ${{e.button}} ${{e.buttons}} ${{e.pressure}} ${{e.pointerType}} ${{e.shiftKey}} ${{e.ctrlKey}} ${{e.altKey}} `
  action inner(e: PointerEvent):
    log = `${{log}}inner `
  action go:
    log = `${{log}}press `
  action slide(e: PointerEvent):
    log = `${{log}}slide `
    wide = 60
  view:
    column align-items="start" width=200 height=200:
{body}
      text log testId="log" position="absolute" top=140 left=0
      button press=clear testId="clear" position="absolute" top=180 left=0 width=40 height=20:
        text "x"
"##
    )
}

/// A button from (20, 10) to (120, 50).
fn handle() -> String {
    page(
        r#"      button press=go pointerdown=down pointermove=move pointerup=up margin-left=20 margin-top=10 width=100 height=40:
        text "Drag""#,
    )
}

#[test]
fn seeded_a_drag_keeps_its_element_and_ends_without_a_press() {
    let mut display = open(&handle());
    send(&mut display, [MouseDown(30, 20, NONE)]);
    send(&mut display, [drag(60, 25, NONE)]);
    // Outside the element, and outside the window.
    send(&mut display, [drag(190, 120, NONE)]);
    send(&mut display, [drag(-20, 400, NONE)]);
    send(&mut display, [MouseUp(-20, 400, NONE)]);
    assert_eq!(
        heard(&mut display),
        "down 10,10 move 40,15 move 170,110 move -40,390 up -40,390"
    );
    // The release is the end. Nothing hears moves outside the element any more.
    send(&mut display, [MouseMove(190, 120, NONE, Button::Up)]);
    assert_eq!(heard(&mut display), "");
}

#[test]
fn seeded_offsets_are_layout_units_at_any_scale() {
    let mut display = open_at(&handle(), 192);
    send(
        &mut display,
        [
            MouseDown(60, 40, NONE),
            drag(120, 50, NONE),
            MouseUp(121, 50, NONE),
        ],
    );
    assert_eq!(heard(&mut display), "down 10,10 move 40,15 up 40.5,15");
}

#[test]
fn seeded_a_click_ends_before_its_press() {
    let mut display = open(&handle());
    // A hand that shakes by up to four units still clicks.
    send(
        &mut display,
        [
            MouseDown(30, 20, NONE),
            MouseMove(33, 20, NONE, Button::Down),
            MouseUp(33, 20, NONE),
        ],
    );
    assert_eq!(heard(&mut display), "down 10,10 move 13,10 up 13,10 press");
    // A drag that returns to where it began is still a drag.
    send(
        &mut display,
        [
            MouseDown(30, 20, NONE),
            drag(60, 20, NONE),
            MouseUp(30, 20, NONE),
        ],
    );
    assert_eq!(heard(&mut display), "down 10,10 move 40,10 up 10,10");
    // Also when one message stands for both of its moves.
    send(
        &mut display,
        [
            MouseDown(30, 20, NONE),
            drag(30, 20, NONE),
            MouseUp(30, 20, NONE),
        ],
    );
    assert_eq!(heard(&mut display), "down 10,10 up 10,10");
}

#[test]
fn seeded_without_pointermove_a_long_way_still_presses() {
    let source = handle().replace(" pointermove=move", "");
    let mut display = open(&source);
    send(
        &mut display,
        [
            MouseDown(30, 20, NONE),
            drag(90, 20, NONE),
            MouseUp(90, 20, NONE),
        ],
    );
    assert_eq!(heard(&mut display), "down 10,10 up 70,10 press");
    // It hears the end outside the window too, but none of the moves.
    send(
        &mut display,
        [
            MouseDown(30, 20, NONE),
            drag(-20, 400, NONE),
            MouseUp(-20, 400, NONE),
        ],
    );
    assert_eq!(heard(&mut display), "down 10,10 up -40,390");
}

#[test]
fn seeded_a_lost_pointer_ends_the_press_once() {
    let told = handle().replace("pointerup=up", "pointerup=up pointercancel=lost");
    for (source, end) in [(handle(), "up"), (told, "lost")] {
        let mut display = open(&source);
        send(
            &mut display,
            [
                MouseDown(30, 20, NONE),
                drag(60, 25, NONE),
                Cancel,
                Cancel,
                MouseUp(60, 25, NONE),
            ],
        );
        let log = format!("down 10,10 move 40,15 {end} 40,15");
        assert_eq!(heard(&mut display), log);
    }
}

/// These places are 3.54 layout pixels apart, and 4.24 after rounding.
#[cfg(windows)]
#[test]
fn seeded_a_short_move_still_clicks_when_places_are_rounded() {
    let mut display = support::painted(&handle(), 192);
    send(
        &mut display,
        [
            MouseDown(61, 41, NONE),
            MouseMove(66, 46, NONE, Button::Down),
            MouseUp(66, 46, NONE),
        ],
    );
    assert_eq!(
        heard(&mut display),
        "down 10.5,10.5 move 13,13 up 13,13 press"
    );
}

#[test]
fn seeded_a_release_that_the_page_moved_under_still_ends_the_press() {
    let mut display = open(&handle());
    send(&mut display, [MouseDown(30, 20, NONE)]);
    let release = display.targets().capture(MouseUp(31, 20, NONE));
    let press = display.targets().capture(MouseDown(31, 20, NONE));
    send(&mut display, [Resize((300, 300), 96), Expose]);
    assert!(display.deliver(release, |frame, _| Ok(frame)).unwrap());
    assert_eq!(heard(&mut display), "down 10,10 up 11,10");
    assert!(display.deliver(press, |frame, _| Ok(frame)).unwrap());
    assert_eq!(heard(&mut display), "");
}

#[test]
fn seeded_the_innermost_element_that_listens_hears_the_pointer() {
    let mut display = open(&page(
        r#"      box pointerdown=down pointermove=move pointerup=up width=200 height=100:
        column align-items="start":
          button press=go margin-left=10 margin-top=10 width=60 height=30 testId="plain":
            text "Plain"
          box pointerdown=inner margin-left=10 width=60 height=30"#,
    ));
    // The button inside keeps its press and the area around it hears the pointer.
    send(
        &mut display,
        [MouseDown(20, 20, NONE), MouseUp(20, 20, NONE)],
    );
    assert_eq!(heard(&mut display), "down 20,20 up 20,20 press");
    send(
        &mut display,
        [MouseDown(20, 50, NONE), MouseUp(20, 50, NONE)],
    );
    assert_eq!(heard(&mut display), "inner");
    // Without a press, a move goes to the innermost element that handles moves. Windows also
    // sends one when a window under a still pointer changes.
    send(
        &mut display,
        [
            MouseMove(21, 50, NONE, Button::Up),
            MouseMove(21, 50, NONE, Button::Up),
            MouseMove(120, 90, NONE, Button::Up),
            MouseMove(120, 110, NONE, Button::Up),
        ],
    );
    assert_eq!(heard(&mut display), "move 21,50 move 120,90");
    // A press that began below the area stays away from it.
    send(
        &mut display,
        [
            MouseDown(120, 120, NONE),
            drag(120, 90, NONE),
            MouseUp(120, 90, NONE),
        ],
    );
    assert_eq!(heard(&mut display), "");
}

#[test]
fn seeded_an_event_has_the_buttons_and_the_keys() {
    let source = handle()
        .replace("pointerdown=down", "pointerdown=whole")
        .replace("pointermove=move", "pointermove=whole")
        .replace("pointerup=up", "pointerup=whole");
    let mut display = open(&source);
    let shift = Held {
        shift: true,
        ..NONE
    };
    let control = Held {
        control: true,
        ..NONE
    };
    send(&mut display, [MouseMove(29, 20, NONE, Button::Up)]);
    assert_eq!(heard(&mut display), "29,20 -1 0 0 mouse false false false");
    send(&mut display, [MouseDown(30, 20, shift)]);
    assert_eq!(heard(&mut display), "30,20 0 1 0.5 mouse true false false");
    send(&mut display, [drag(60, 20, control)]);
    assert_eq!(heard(&mut display), "60,20 -1 1 0.5 mouse false true false");
    send(&mut display, [MouseUp(60, 20, NONE)]);
    assert_eq!(heard(&mut display), "60,20 0 0 0 mouse false false false");
}

#[test]
fn seeded_what_covers_an_element_keeps_the_pointer_from_it() {
    let mut display = open(&page(
        r#"      box pointerdown=down pointermove=move pointerup=up width=200 height=100
      button press=go position="absolute" top=10 left=10 width=60 height=30:
        text "Over""#,
    ));
    send(
        &mut display,
        [
            MouseMove(20, 20, NONE, Button::Up),
            MouseDown(20, 20, NONE),
            MouseUp(20, 20, NONE),
        ],
    );
    assert_eq!(heard(&mut display), "press");
    // A disabled button hears nothing, as on the web.
    let source = handle().replace("press=go", "press=go disabled=true");
    let mut display = open(&source);
    send(
        &mut display,
        [MouseDown(30, 20, NONE), MouseUp(30, 20, NONE)],
    );
    assert_eq!(heard(&mut display), "");
}

#[test]
fn seeded_an_element_over_a_control_keeps_the_pointer_from_it() {
    let over = |control: &str| {
        page(&format!(
            r##"      column width=200 height=100 position="relative":
{control}
        box pointerdown=down pointerup=up position="absolute" top=0 left=0 width=200 height=100"##
        ))
        .replace(
            "  action go:",
            "  action set(v: number):\n    log = `${log}set `\n  action toggled(v: bool):\n    log = `${log}toggled `\n  action go:",
        )
    };
    let button = "        button \"Delete\" press=go width=100 height=40";
    let slider = r#"        input type="range" min=0 max=100 value=5 input=set aria-label="Level" width=100 height=40"#;
    let label = r#"        label width=100 height=40:
          input type="checkbox" checked=false change=toggled
          text "Loud""#;
    for control in [button, slider, label] {
        let mut display = open(&over(control));
        send(
            &mut display,
            [MouseDown(60, 20, NONE), MouseUp(60, 20, NONE)],
        );
        assert_eq!(heard(&mut display), "down 60,20 up 60,20", "{control}");
    }
}

#[test]
fn seeded_a_waiting_press_does_not_reach_a_replacement() {
    let source = page(
        r#"      if wide == 100:
        box pointerdown=down width=100 height=60
      else:
        box pointerdown=inner width=100 height=60
      button press=narrow testId="swap" position="absolute" top=180 left=100 width=40 height=20:
        text "s""#,
    )
    .replace(
        "  action go:",
        "  action narrow:\n    wide = 60\n  action go:",
    );
    let mut display = open(&source);
    let press = display.targets().capture(MouseDown(20, 20, NONE));
    send(
        &mut display,
        [MouseDown(110, 190, NONE), MouseUp(110, 190, NONE), Expose],
    );
    assert!(display.deliver(press, |frame, _| Ok(frame)).unwrap());
    assert_eq!(heard(&mut display), "");
    send(&mut display, [MouseDown(20, 20, NONE)]);
    assert_eq!(heard(&mut display), "inner");
}

#[test]
fn seeded_an_element_that_moves_under_a_drag_measures_from_its_new_place() {
    let mut display = open(&page(
        r#"      row:
        box width=wide height=40
        box pointerdown=down pointermove=slide pointerup=up width=40 height=40"#,
    ));
    send(&mut display, [MouseDown(110, 10, NONE)]);
    send(&mut display, [drag(70, 10, NONE)]);
    // The first move shifted the element from 100 to 60.
    send(&mut display, [MouseUp(70, 10, NONE)]);
    assert_eq!(heard(&mut display), "down 10,10 slide up 10,10");
}

#[test]
fn seeded_a_wheel_or_a_second_button_leaves_a_drag_alone() {
    let source = page(
        r#"      row:
        scroll width=100 height=100:
          box pointerdown=down pointermove=move pointerup=up width=100 height=400
        scroll width=100 height=100:
          box width=100 height=400"#,
    );
    let second = [
        ("wheel", Wheel(20, 30, 20.)),
        ("button", Context(Some((20, 30)), NONE, PointerType::Mouse)),
    ];
    for (name, late) in second {
        let mut display = open(&source);
        send(&mut display, [MouseDown(20, 20, NONE), drag(20, 30, NONE)]);
        // The first turn scrolls the page before the engine reads the second message.
        let waiting = [Wheel(20, 30, 20.), late].map(|input| display.targets().capture(input));
        for message in waiting {
            assert!(display.deliver(message, |frame, _| Ok(frame)).unwrap());
        }
        send(&mut display, [drag(20, 50, NONE), MouseUp(20, 60, NONE)]);
        assert_eq!(
            heard(&mut display),
            "down 20,20 move 20,30 move 20,70 up 20,80",
            "{name}"
        );
    }
}

#[test]
fn seeded_a_removed_element_hears_no_end() {
    let source = page(
        r#"      if wide == 100:
        box pointerdown=down pointermove=slide pointerup=up width=40 height=40"#,
    );
    let mut display = open(&source);
    send(
        &mut display,
        [
            MouseDown(10, 10, NONE),
            drag(20, 10, NONE),
            drag(25, 10, NONE),
            MouseUp(25, 10, NONE),
        ],
    );
    assert_eq!(heard(&mut display), "down 10,10 slide");
}

#[test]
fn seeded_a_text_field_keeps_its_press() {
    let mut display = open(&page(
        r#"      box pointerdown=down pointermove=move pointerup=up padding=10 width=200 height=100:
        input value=log aria-label="Name" testId="name" width=100 height=30"#,
    ));
    send(&mut display, [MouseDown(30, 20, NONE)]);
    assert_eq!(display.host.focus(), display.host.find("name"));
    send(&mut display, [drag(150, 80, NONE), MouseUp(150, 80, NONE)]);
    assert_eq!(heard(&mut display), "");
}

/// A page with a slider of 100 units for 0 to 10, inside an element that listens too.
fn slider(level: u32, more: &str) -> String {
    page(&format!(
        r#"      box pointerdown=inner width=100 height=40:
        input type="range" min=0 max=10 value=level input=offer change=keep{more} aria-label="Level" testId="level" width=100 height=40"#
    ))
    .replace("  state wide", &format!("  state level = {level}\n  state wide"))
    .replace(
        "  action go:",
        "  action offer(v: number):\n    log = `${log}input ${v} `\n    level = v\n  action keep(v: number):\n    log = `${log}change ${v} `\n    level = v\n  action go:",
    )
}

const HEARS: &str = " pointerdown=down pointermove=move pointerup=up pointercancel=lost";

#[test]
fn seeded_a_slider_hears_its_press_and_each_new_value() {
    let steps = [
        MouseDown(50, 20, NONE),
        drag(150, 30, NONE),
        drag(160, 30, NONE),
        MouseUp(160, 30, NONE),
    ];
    let mut display = open(&slider(2, HEARS));
    send(&mut display, steps);
    assert_eq!(
        heard(&mut display),
        "down 50,20 input 5 move 150,30 input 10 move 160,30 up 160,30 change 10"
    );
    // The element around a slider hears nothing of its press.
    let mut display = open(&slider(2, ""));
    send(&mut display, steps);
    assert_eq!(heard(&mut display), "input 5 input 10 change 10");
    let level = display.host.find("level");
    display.host.set_focus(level);
    send(&mut display, [Stroke("ArrowLeft", NONE, false)]);
    assert_eq!(heard(&mut display), "input 9 change 9");
}

#[test]
fn seeded_a_drag_back_to_its_start_changes_nothing() {
    let mut display = open(&slider(5, HEARS));
    send(
        &mut display,
        [
            MouseDown(50, 20, NONE),
            drag(100, 20, NONE),
            // As for a window that fits its content.
            Resize((210, 200), 96),
            drag(50, 20, NONE),
            MouseUp(50, 20, NONE),
        ],
    );
    assert_eq!(
        heard(&mut display),
        "down 50,20 move 100,20 input 10 move 50,20 input 5 up 50,20"
    );
}

/// The page can move the slider while the next messages wait.
#[test]
fn seeded_a_drag_follows_a_slider_that_its_own_value_moves() {
    let source = slider(2, HEARS).replace(
        "width=100 height=40:",
        "margin-left=(level == 2 ? 0 : 20) width=100 height=40:",
    );
    let mut display = open(&source);
    let waiting = [
        MouseDown(50, 20, NONE),
        drag(70, 20, NONE),
        MouseUp(120, 20, NONE),
    ]
    .map(|input| display.targets().capture(input));
    for message in waiting {
        assert!(display.deliver(message, |frame, _| Ok(frame)).unwrap());
    }
    assert_eq!(
        heard(&mut display),
        "down 50,20 input 5 move 50,20 input 10 up 100,20 change 10"
    );
}

#[test]
fn seeded_a_lost_slider_ends_without_a_change() {
    // The page keeps its value until `change`.
    let source = slider(0, HEARS).replace("    level = v\n  action keep", "  action keep");
    for interruption in [Cancel, Stroke("Escape", NONE, false)] {
        let mut display = open(&source);
        let thumb = |display: &Display| -> Vec<_> {
            (0..100).map(|x| support::pixel(display, x, 20)).collect()
        };
        let before = thumb(&display);
        send(&mut display, [MouseDown(50, 20, NONE), drag(100, 20, NONE)]);
        assert_ne!(thumb(&display), before);
        send(
            &mut display,
            [interruption, drag(20, 20, NONE), MouseUp(20, 20, NONE)],
        );
        assert_eq!(thumb(&display), before);
        let log = "down 50,20 input 5 move 100,20 input 10 lost 100,20";
        assert_eq!(heard(&mut display), log);
    }
    // The page takes the slider away, or keeps the person from it.
    let gone = slider(2, HEARS)
        .replace(
            "      box pointerdown",
            "      if level != 10:\n        box pointerdown",
        )
        .replace("        input type", "          input type");
    let held = |more: &str| slider(2, &format!("{HEARS}{more}"));
    let disabled = held(" disabled=(level == 10)");
    let hidden = held(" display=(level == 10 ? \"none\" : \"flex\")");
    let covered = held("")
        .replace(
            "testId=\"level\" width=100 height=40",
            "testId=\"level\" width=100 height=40\n      dialog id=\"ask\" aria-label=\"Ask\":\n        text \"Ask\"",
        )
        .replace(
            "    level = v\n  action keep",
            "    level = v\n    if v == 10:\n      showModal(\"ask\")\n  action keep",
        );
    let lost = " lost 100,20";
    for (source, end) in [
        (gone, ""),
        (disabled, lost),
        (hidden, lost),
        (covered.clone(), lost),
    ] {
        let mut display = open(&source);
        send(
            &mut display,
            [
                MouseDown(50, 20, NONE),
                drag(100, 20, NONE),
                drag(20, 20, NONE),
                MouseUp(20, 20, NONE),
            ],
        );
        let log = format!("down 50,20 input 5 move 100,20 input 10{end}");
        // The page behind a dialog cannot clear its log.
        let heard = display.host.text("log").unwrap();
        assert_eq!(heard.trim_end(), log);
    }
    // The action for the press takes the slider away before it has sent a value.
    for act in ["level = 0", "showModal(\"ask\")"] {
        let source = covered
            .replace(
                "  action offer",
                &format!("  action begin(e: PointerEvent):\n    {act}\n  action offer"),
            )
            .replace(
                "pointerdown=down",
                "display=(level == 0 ? \"none\" : \"flex\") pointerdown=begin",
            );
        let mut display = open(&source);
        send(
            &mut display,
            [MouseDown(50, 20, NONE), MouseUp(50, 20, NONE)],
        );
        assert_eq!(display.host.text("log").unwrap(), "lost 50,20 ", "{act}");
    }
}

/// Kept rows would lose which controls lie under the element that listens.
#[test]
fn seeded_rows_that_listen_are_painted_again() {
    for (event, kept) in [("", true), (" pointerdown=down", false)] {
        let display = open(&format!(
            r#"component App:
  state x = 0
  action down(e: PointerEvent):
    x = e.offsetX
  view:
    scroll width=200 height=200:
      box{event} width=100 height=400:
        text `${{x}}`"#
        ));
        let painted = display.host.stage_static_layers::<true>(Vec::new(), None);
        assert_eq!(painted.has_only_readonly_rows(), kept, "{event}");
    }
}

/// The region that the Windows guide draws over a picture of the displays.
#[test]
fn seeded_the_region_of_the_guide_follows_the_mouse() {
    let guide = include_str!("fixtures/region.contract");
    let mut display = open(&guide.replace("size=1", "size=2"));
    let marked = |display: &Display, places: [(i32, i32); 4]| {
        places.map(|(x, y)| support::pixel(display, x, y) != 0xffffff)
    };
    let corners = [(99, 99), (100, 100), (149, 119), (150, 120)];
    assert_eq!(marked(&display, corners), [false; 4]);
    send(
        &mut display,
        [MouseDown(100, 100, NONE), drag(150, 120, NONE)],
    );
    assert_eq!(marked(&display, corners), [false, true, true, false]);
    // Up and to the left of the press.
    send(&mut display, [drag(40, 50, NONE)]);
    let corners = [(39, 49), (40, 50), (99, 99), (100, 100)];
    assert_eq!(marked(&display, corners), [false, true, true, false]);
    // Out of the window.
    send(&mut display, [drag(-20, 50, NONE), MouseUp(-20, 50, NONE)]);
    let texts = display.host.snapshot().rows::<exact_scene::Text>();
    assert!(texts.iter().any(|(_, t)| t.1 == "240 by 100 pixels"));
}

#[test]
fn seeded_a_scroll_bar_keeps_the_pointer() {
    let mut display = open(&page(
        r#"      scroll width=100 height=100:
        box pointerdown=down pointermove=move pointerup=up width=100 height=400"#,
    ));
    // Beside the thumb, a press moves one page.
    send(
        &mut display,
        [MouseDown(94, 80, NONE), MouseUp(94, 80, NONE)],
    );
    assert_eq!(display.host.presented().unwrap().scrollers[0].offset, 90.);
    assert_eq!(heard(&mut display), "");
    send(&mut display, [Wheel(20, 20, -400.)]);
    send(
        &mut display,
        [
            MouseDown(94, 10, NONE),
            drag(94, 40, NONE),
            MouseUp(94, 40, NONE),
        ],
    );
    assert!(display.host.presented().unwrap().scrollers[0].offset > 0.);
    assert_eq!(heard(&mut display), "");
}

#[test]
fn nested_press_can_stop_at_the_child() {
    for (stop, expected) in [("stopPropagation()", "C"), ("", "CP")] {
        let mut display = open(&format!(
            r#"component App:
  state log = ""
  action child:
    log = `${{log}}C`
    {stop}
  action parent:
    log = `${{log}}P`
  view:
    button press=parent aria-label="Parent":
      button "Child" press=child testId="child"
      button "Plain" testId="plain"
      text log testId="log"
"#
        ));
        support::click(&mut display, "child");
        assert_eq!(display.host.text("log").unwrap(), expected);
        support::click(&mut display, "plain");
        assert_eq!(display.host.text("log").unwrap(), format!("{expected}P"));
    }
}

#[cfg(windows)]
#[test]
fn adjacent_display_pixels_press_the_same_cell_at_distinct_offsets() {
    let mut display = support::painted(
        r#"component App:
  state x = -1
  state start = -1
  action down(e: PointerEvent):
    start = e.offsetX
  action sample(e: MouseEvent):
    x = e.offsetX
  view:
    column:
      button "Pick" pointerdown=down press=sample width=1 height=30 padding=0
      text `${start}` testId="start"
      text `${x}` testId="log"
"#,
        144,
    );
    for pixel in [0, 1] {
        send(
            &mut display,
            [MouseDown(pixel, 5, NONE), MouseUp(pixel, 5, NONE)],
        );
        assert_eq!(display.host.text("start"), display.host.text("log"));
        let offset = display.host.text("log").unwrap().parse::<f32>().unwrap();
        assert_eq!((offset * 1.5).round() as i32, pixel);
    }
}

#[cfg(windows)]
#[test]
fn adjacent_pixels_survive_each_step_of_a_drag() {
    let mut display = support::painted(
        r#"component App:
  state log = ""
  action down(e: PointerEvent):
    log = `down ${floor(e.offsetX * 1.5 + 0.5)}`
  action move(e: PointerEvent):
    log = `${log} move ${floor(e.offsetX * 1.5 + 0.5)}`
  action up(e: PointerEvent):
    log = `${log} up ${floor(e.offsetX * 1.5 + 0.5)}`
  view:
    column:
      box pointerdown=down pointermove=move pointerup=up width=100 height=30
      text log testId="log"
"#,
        144,
    );
    let logs = [0, 1].map(|x| {
        send(
            &mut display,
            [
                MouseDown(x, 5, NONE),
                drag(15, 5, NONE),
                drag(16, 5, NONE),
                MouseUp(30 + x, 5, NONE),
            ],
        );
        display.host.text("log").unwrap()
    });
    assert_eq!(
        logs,
        [
            "down 0 move 15 move 16 up 30",
            "down 1 move 15 move 16 up 31"
        ]
    );
}

#[test]
fn parent_reads_press_in_its_own_padding_box() {
    let mut display = open(
        r#"component App:
  state log = ""
  action child:
    preventDefault()
  action parent(e: MouseEvent):
    log = `${e.offsetX},${e.offsetY},${e.target},${e.defaultPrevented},${e.pointerType}`
  view:
    column:
      button press=parent padding=12 aria-label="Parent":
        button "Child" id="inner" press=child testId="child"
      text log testId="log"
"#,
    );
    let (x, y) = support::middle(&display, "child");
    support::click(&mut display, "child");
    assert_eq!(
        display.host.text("log").unwrap(),
        format!("{x},{y},inner,true,mouse")
    );
}

#[test]
fn buttons_without_handlers_and_dialog_commands_bubble() {
    let mut logs = Vec::new();
    for action in ["", "press=child", "press=stop"] {
        let mut display = open(&format!(
            r#"component App:
  state log = ""
  action parent:
    log = `${{log}}P`
  action child:
    log = `${{log}}C`
  action stop:
    log = `${{log}}S`
    stopPropagation()
  view:
    column:
      button press=parent aria-label="Parent":
        button "Plain" testId="plain"
        button "Open" {action} commandfor="ask" command="show-modal" testId="open"
      dialog id="ask" aria-label="Ask":
        button "Done" commandfor="ask" command="close" testId="done"
      text log testId="log"
"#
        ));
        support::click(&mut display, "plain");
        support::click(&mut display, "open");
        support::click(&mut display, "done");
        logs.push(display.host.text("log").unwrap_or_default().to_owned());
    }
    assert_eq!(logs, ["PP", "PCP", "PS"]);
}

#[test]
fn a_keyboard_press_keeps_the_target_at_the_parent() {
    let mut display = open(
        r#"component App:
  state log = ""
  action parent(e: MouseEvent):
    log = `${e.target}:${e.detail}:${e.pointerType}:${e.isTrusted}`
  view:
    column:
      button press=parent id="outer" aria-label="Parent":
        button "Plain" id="inner" testId="plain"
      text log testId="log"
"#,
    );
    support::click(&mut display, "plain");
    assert_eq!(
        display.host.text("log").as_deref(),
        Some("inner:1:mouse:true")
    );
    display.host.set_focus(display.host.find("plain"));
    send(&mut display, [Stroke("Enter", NONE, false)]);
    assert_eq!(display.host.text("log").as_deref(), Some("inner:0::true"));
}

#[test]
fn mouse_contact_and_movement_use_layout_pixels() {
    let mut display = open_at(
        r#"component App:
  state log = ""
  action hear(e: PointerEvent):
    log = `${log}${e.target} ${e.width}x${e.height} ${e.movementX},${e.movementY};`
  view:
    column:
      box id="rail" height=60 width=200 pointerdown=hear pointermove=hear pointerup=hear:
        box id="thumb" width=50 height=60
      text log testId="log"
"#,
        144,
    );
    send(
        &mut display,
        [
            MouseDown(15, 30, NONE),
            drag(15, 30, NONE),
            MouseUp(15, 30, NONE),
            MouseDown(15, 30, NONE),
            // A batch can end back at the press point, without delivering a move.
            drag(15, 30, NONE),
            drag(30, 15, NONE),
            drag(60, 15, NONE),
            MouseUp(63, 18, NONE),
        ],
    );
    assert_eq!(
        display.host.text("log").unwrap(),
        concat!(
            "thumb 1x1 0,0;thumb 1x1 0,0;",
            "thumb 1x1 0,0;thumb 1x1 10,-10;rail 1x1 20,0;rail 1x1 2,2;"
        )
    );
}

#[test]
fn locks_follow_each_message_without_changing_the_shortcut() {
    let mut display = open(
        r#"component App:
  state log = ""
  action key(k: string, e: KeyboardEvent):
    log = `${log}key ${e.getModifierState("CapsLock")} ${e.getModifierState("NumLock")};`
  action over(inside: bool, e: PointerEvent):
    log = `${log}hover ${e.target} ${e.getModifierState("CapsLock")} ${e.getModifierState("NumLock")} ${e.getModifierState("ScrollLock")};`
  action down(e: PointerEvent):
    log = `${log}down ${e.getModifierState("CapsLock")} ${e.getModifierState("NumLock")} ${e.getModifierState("ScrollLock")};`
  action up(e: PointerEvent):
    log = `${log}up ${e.getModifierState("ScrollLock")};`
  action click(e: MouseEvent):
    log = `${log}press ${e.pointerType} ${e.getModifierState("CapsLock")} ${e.getModifierState("NumLock")};`
  view:
    column keydown=key:
      button "Go" id="go" aria-keyshortcuts="K" width=100 height=60 hover=over pointerdown=down pointerup=up press=click
      text log testId="log"
"#,
    );
    let caps = Held {
        locks: exact_core_plan::CAPS_LOCK,
        ..NONE
    };
    let num = Held {
        locks: exact_core_plan::NUM_LOCK | exact_core_plan::POINTER_SCROLL_LOCK,
        ..NONE
    };
    send(
        &mut display,
        [
            Typed('x', num, false),
            MouseMove(20, 20, num, Button::Up),
            MouseDown(20, 20, caps),
            MouseUp(20, 20, num),
            Typed('k', caps, false),
        ],
    );
    assert_eq!(
        display.host.text("log").unwrap(),
        concat!(
            "key false true;hover go false true true;down true false false;",
            "up true;press mouse false true;press  false false;"
        )
    );
}

#[test]
fn movement_starts_again_on_entry_and_a_new_press() {
    let mut display = open(
        r#"component App:
  state log = ""
  action hear(e: PointerEvent):
    log = `${log}${e.target}:${e.movementX},${e.movementY}:${e.getModifierState("ScrollLock")};`
  view:
    column:
      box id="a" width=100 height=40 pointermove=hear pointercancel=hear
      box id="b" width=100 height=40 pointermove=hear
      text log testId="log"
"#,
    );
    let over = |x, y| MouseMove(x, y, NONE, Button::Up);
    let scroll = Held {
        locks: exact_core_plan::POINTER_SCROLL_LOCK,
        ..NONE
    };
    send(
        &mut display,
        [
            over(10, 20),
            over(14, 15),
            over(10, 50),
            Leave,
            over(12, 52),
            MouseDown(20, 20, NONE),
            drag(27, 17, scroll),
            Cancel,
        ],
    );
    assert_eq!(
        display.host.text("log").unwrap(),
        "a:0,0:false;a:4,-5:false;b:0,0:false;b:0,0:false;a:7,-3:true;a:0,0:true;"
    );
}

#[test]
fn targets_follow_horizontal_scroll_without_a_scroll_handler() {
    let mut targets = Vec::new();
    for (listener, record) in [("pointerdown", "PointerEvent"), ("press", "MouseEvent")] {
        let mut display = open(&format!(
            r##"component App:
  state log = ""
  action hit(e: {record}):
    log = `${{log}}${{e.target}};`
  view:
    column:
      button aria-label="Strip" width=120 height=80 padding=0 border-width=0 {listener}=hit:
        scroll width=120 height=80 overflow-x="scroll" overflow-y="hidden":
          row width=240 height=60:
            box id="first" width=120 height=60
            box id="second" width=120 height=60 background-color="#ff0000"
      text log testId="log"
"##
        ));
        let click = [MouseDown(20, 20, NONE), MouseUp(20, 20, NONE)];
        send(&mut display, click);
        send(&mut display, [Pan(20, 20, 120.)]);
        assert_eq!(support::pixel(&display, 20, 20), 0xff0000);
        send(&mut display, click);
        targets.push(display.host.text("log").unwrap_or_default());
    }
    assert_eq!(targets, ["first;second;", "first;second;"]);
}

#[test]
fn seeded_a_context_menu_says_where_and_how_it_was_asked() {
    // The card is a box from (20, 10) with a border of 2.
    let source = r#"component App:
  state log = ""
  action ask(e: PointerEvent):
    log = `${e.target} ${e.offsetX},${e.offsetY} ${e.clientX},${e.clientY} ${e.button} ${e.buttons} ${e.pressure} ${e.pointerType}${e.isPrimary ? " primary" : ""}${e.shiftKey ? " shift" : ""}${e.getModifierState("ScrollLock") ? " scroll" : ""}`
  action go:
    log = "press"
  view:
    column align-items="start" width=200 height=200:
      scroll width=200 height=120:
        column id="card" margin-left=20 margin-top=10 width=120 height=300 border-width=2 border-style="solid" border-color="black" contextmenu=ask:
          button "Open" id="open" width=60 height=20 press=go
          button "Off" id="off" width=60 height=20 disabled=true press=go
          box id="space" width=60 height=20
      text log testId="log"
"#;
    let held = Held {
        shift: true,
        locks: exact_core_plan::POINTER_SCROLL_LOCK,
        ..NONE
    };
    for (scale, dpi) in [(1, 96), (2, 192)] {
        let mut display = open_at(source, dpi);
        let mut asks = |at: Option<(i32, i32)>, held, pointer| {
            let at = at.map(|(x, y)| (x * scale, y * scale));
            send(&mut display, [Context(at, held, pointer)]);
            display.host.text("log").unwrap()
        };
        assert_eq!(
            asks(Some((30, 20)), held, PointerType::Mouse),
            "open 8,8 30,20 2 0 0 mouse shift scroll"
        );
        assert_eq!(
            asks(Some((30, 40)), NONE, PointerType::Pen),
            "off 8,28 30,40 2 0 0 pen"
        );
        assert_eq!(
            asks(Some((40, 60)), NONE, PointerType::Touch),
            "space 18,48 40,60 -1 0 0 touch"
        );
        // A key asks at the middle of the focused control.
        let open = display.host.find("open").unwrap();
        display.host.set_focus(Some(open));
        send(
            &mut display,
            [Expose, Context(None, held, PointerType::Mouse)],
        );
        assert_eq!(
            display.host.text("log").unwrap(),
            "open 30,10 52,22 -1 0 0 mouse scroll"
        );
        send(&mut display, [Wheel(30 * scale, 60 * scale, 15.)]);
        send(
            &mut display,
            [Context(
                Some((30 * scale, 20 * scale)),
                NONE,
                PointerType::Mouse,
            )],
        );
        assert_eq!(
            display.host.text("log").unwrap(),
            "off 8,23 30,20 2 0 0 mouse",
            "after a scroll"
        );
        // The button lies from -3 to 17, and a key asks in the part that shows.
        send(&mut display, [Context(None, NONE, PointerType::Mouse)]);
        assert_eq!(
            display.host.text("log").unwrap(),
            "open 30,11.5 52,8.5 -1 0 0 mouse"
        );
        // A control that is wholly scrolled away asks for nothing.
        send(
            &mut display,
            [
                Wheel(30 * scale, 60 * scale, 30.),
                Context(None, NONE, PointerType::Pen),
            ],
        );
        assert_eq!(
            display.host.text("log").unwrap(),
            "open 30,11.5 52,8.5 -1 0 0 mouse"
        );
    }
}

#[test]
fn seeded_a_waiting_context_menu_does_not_reach_a_replacement() {
    let source = |after: &str| {
        format!(
            r#"component App:
  state log = "none"
  state old = true
  action ask(what: string):
    log = what
  action change:
    old = false
  view:
    column align-items="start" width=200 height=200:
      if old:
        box width=100 height=40 contextmenu=ask("old")
      if !old:
        {after}
      text log testId="log" position="absolute" top=140 left=0
      button press=change testId="change" position="absolute" top=180 left=0 width=40 height=20:
        text "x"
"#
        )
    };
    let bodies = [
        r#"box width=100 height=40 contextmenu=ask("new")"#,
        r#"box width=60 height=30 contextmenu=ask("new")"#,
    ];
    for body in bodies {
        let mut display = open(&source(body));
        let waiting = Context(Some((20, 20)), NONE, PointerType::Mouse);
        let late = display.targets().capture(waiting);
        let change = display.host.find("change").unwrap();
        display.host.set_focus(Some(change));
        send(&mut display, [Stroke("Enter", NONE, false)]);
        assert!(display.deliver(late, |frame, _| Ok(frame)).unwrap());
        assert_eq!(display.host.text("log").unwrap(), "none", "{body}");
        send(&mut display, [waiting]);
        assert_eq!(display.host.text("log").unwrap(), "new", "{body}");
    }
}

#[test]
fn seeded_a_field_keeps_the_context_menu_from_the_element_around_it() {
    let source = r#"component App:
  state log = "none"
  action ask(what: string):
    log = what
  view:
    column align-items="start" width=200 height=200 contextmenu=ask("page"):
      input value="Note" aria-label="Note" testId="note" width=100 height=30
      textarea value="More" aria-label="More" testId="more" width=100 height=40
      box width=100 height=30
      text log testId="log"
"#;
    let mut display = open(source);
    let press = |y| Context(Some((20, y)), NONE, PointerType::Mouse);
    let key = Context(None, NONE, PointerType::Mouse);
    for (y, field) in [(15, "note"), (50, "more")] {
        send(&mut display, [press(y)]);
        assert_eq!(display.host.text("log").unwrap(), "none", "{field}");
        let node = display.host.find(field).unwrap();
        display.host.set_focus(Some(node));
        send(&mut display, [Expose, press(y), key]);
        assert_eq!(display.host.text("log").unwrap(), "none", "{field} focused");
    }
    send(&mut display, [press(85)]);
    assert_eq!(display.host.text("log").unwrap(), "page");
}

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
        "../../../../apple/tool/tests/gestures/down-capture/app.contract"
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
        // A text field and a slider keep the press and its end, also from a listener further out.
        ((20, 100), "around name 20,20;"),
        ((20, 140), "around level 20,20;"),
        // The box holds the press and hears its end.
        ((200, 100), "around first 200,20; down first 200,20; inner;"),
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
        (20, "around; focus; "),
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
