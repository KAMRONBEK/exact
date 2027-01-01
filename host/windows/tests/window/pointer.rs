use super::*;

/// The mouse, or the menu key, asks for a context menu.
pub fn asked(at: Option<(i32, i32)>) -> exact_windows::Input {
    Context(at, Held::NONE, exact_windows::PointerType::Mouse)
}

#[cfg(feature = "text-drag")]
#[path = "transfer.rs"]
mod transfer;

#[test]
fn pointer_and_keyboard_reach_the_visible_controls() {
    let mut display = boot();
    let mut frames = Vec::new();
    let mut show = |frame: Frame, _| {
        frames.push(frame.clone());
        Ok(frame)
    };
    display.dispatch(Expose, &mut show).unwrap();
    let button = display.host.presented().unwrap().controls[0].rect;
    let (x, y) = (button.x + 8, button.y + 8);
    let targets = display.targets();
    let pressed = targets.capture(Down(x, y));
    let released = targets.capture(Up(x, y));
    display.deliver(pressed, &mut show).unwrap();
    display.deliver(released, &mut show).unwrap();
    assert_eq!(display.host.text("total").as_deref(), Some("Total: 1"));
    let added = display.host.presented().unwrap().frame.clone();
    display
        .dispatch(Stroke("Enter", Held::default(), true), &mut show)
        .unwrap();
    assert_eq!(display.host.text("total").as_deref(), Some("Total: 1"));
    display
        .dispatch(Stroke("Tab", Held::default(), false), &mut show)
        .unwrap();
    display
        .dispatch(Stroke("Enter", Held::default(), false), &mut show)
        .unwrap();
    assert_eq!(display.host.text("total").as_deref(), Some("Total: 0"));
    display.dispatch(Resize((640, 300), 96), &mut show).unwrap();
    assert_eq!(frames.last().unwrap().width, 640);
    assert_ne!(frames[0], added);
}

#[test]
fn seeded_mouse_record_uses_the_release_in_layout_pixels_and_expires() {
    let source = r#"component App:
  state result = ""
  action choose(id: number, e: MouseEvent):
    result = `${id} ${e.clientX} ${e.clientY} ${e.shiftKey} ${e.ctrlKey} ${e.altKey} ${e.metaKey} ${e.detail} ${e.offsetX} ${e.offsetY}`
  view:
    column:
      button "Open" height=48 press=choose(9)
      button "Disabled" disabled=true height=48 press=choose(2)
      text result testId="result"
"#;
    let mut app = Display::boot(contract::compile(source).unwrap(), (640, 480), 192).unwrap();
    let show = |frame, _| Ok(frame);
    app.dispatch(Expose, show).unwrap();
    let rect = app.host.presented().unwrap().controls[0].rect;
    let (x, y) = (rect.x + 12, rect.y + 18);
    let down = Down(2 * x - 4, 2 * y);
    app.dispatch(down, show).unwrap();
    app.dispatch(Up(2 * x, 2 * y), show).unwrap();
    assert_eq!(
        app.host.text("result"),
        Some(format!("9 {x} {y} false false false false 1 12 18"))
    );
    let held = Held {
        shift: true,
        alt: true,
        ..Held::default()
    };
    let up = MouseUp(2 * x, 2 * y, held);
    app.dispatch(down, show).unwrap();
    app.dispatch(up, show).unwrap();
    assert_eq!(
        app.host.text("result"),
        Some(format!("9 {x} {y} true false true false 2 12 18"))
    );
    app.dispatch(down, show).unwrap();
    app.dispatch(up, show).unwrap();
    assert_eq!(
        app.host.text("result"),
        Some(format!("9 {x} {y} true false true false 3 12 18"))
    );
    let stale = app.targets().capture(up);
    app.dispatch(down, show).unwrap();
    app.dispatch(Cancel, show).unwrap();
    app.dispatch(up, show).unwrap();
    app.dispatch(down, show).unwrap();
    app.dispatch(MouseUp(2 * x, 2 * y + 96, held), show)
        .unwrap();
    app.dispatch(Down(2 * x, 2 * y + 96), show).unwrap();
    app.dispatch(MouseUp(2 * x, 2 * y + 96, held), show)
        .unwrap();
    assert_eq!(
        app.host.text("result"),
        Some(format!("9 {x} {y} true false true false 3 12 18"))
    );
    app.dispatch(down, show).unwrap();
    app.dispatch(up, show).unwrap();
    assert_eq!(
        app.host.text("result"),
        Some(format!("9 {x} {y} true false true false 1 12 18"))
    );
    app.dispatch(Stroke("Enter", Held::default(), false), show)
        .unwrap();
    assert_eq!(
        app.host.text("result").as_deref(),
        Some("9 0 0 false false false false 0 0 0")
    );

    app.dispatch(Resize((640, 480), 120), show).unwrap();
    app.dispatch(Down(10, 15), show).unwrap();
    app.deliver(stale, show).unwrap();
    let held = Held {
        control: true,
        meta: true,
        ..Held::default()
    };
    app.dispatch(MouseUp(15, 20, held), show).unwrap();
    assert_eq!(
        app.host.text("result").as_deref(),
        Some("9 0 0 false false false false 0 0 0")
    );
    app.dispatch(Down(10, 15), show).unwrap();
    app.dispatch(MouseUp(15, 20, held), show).unwrap();
    assert_eq!(
        app.host.text("result").as_deref(),
        Some("9 12 16 false true false true 1 12 16")
    );
}

#[cfg(feature = "button-access")]
#[test]
fn seeded_command_access_alone_keeps_scrolling_content_private() {
    struct Toolbar;
    impl exact_windows::Calls for Toolbar {
        fn call(&mut self, _: &str, _: &[exact_plan::Value], _: exact_windows::Answer) {
            panic!("no calls")
        }
    }
    impl exact_windows::Sources for Toolbar {
        const NAMES: &'static [&'static str] = &[];
        const COMMAND_BUTTONS: bool = true;
    }
    let source = r#"component App:
  state picked = ""
  action pick(label: string):
    picked = label
  view:
    column:
      button "Clear" press=pick("") height=36
      scroll height=60:
        button "Private title" press=pick("title") height=40
        button "Second" press=pick("second") height=40
      text picked
"#;
    let plan = contract::compile(source).unwrap();
    let mut app = Display::with_calls(plan, Toolbar, (640, 480), 96, || {}).unwrap();
    let buttons = app.targets().watch_buttons();
    app.dispatch(Expose, |f, _| Ok(f)).unwrap();
    assert_eq!(buttons.current().len(), 1);
    assert_eq!(buttons.current()[0].name, "Clear");
    #[cfg(feature = "slider")]
    {
        let source = source.replace(
            "      text picked",
            r#"      input type="range" value=5 aria-label="Level" testId="level""#,
        );
        let mut app = Display::with_calls(
            contract::compile(&source).unwrap(),
            Toolbar,
            (640, 480),
            96,
            || {},
        )
        .unwrap();
        let buttons = app.targets().watch_buttons();
        app.dispatch(Expose, |f, _| Ok(f)).unwrap();
        let node = app.host.find("level").unwrap();
        assert!(app.host.slider_value(node).is_some());
        assert!(buttons.sliders().is_empty());
        assert_eq!(buttons.current().len(), 1);
    }
}

#[test]
fn seeded_drag_offer_needs_a_native_transfer_presenter() {
    let source = r#"component App:
  state active = false
  action hide:
    active = false
  view:
    column:
      if active:
        link href="" draggable=true dataTransfer=DataTransfer(text="Harbor"):
          text "Drag text"
"#;
    let plain = source.replace(
        r#" draggable=true dataTransfer=DataTransfer(text="Harbor")"#,
        "",
    );
    let open = |s| Display::boot(contract::compile(s).unwrap(), (320, 240), 96);
    open(&plain).unwrap();
    let target = plain.replace(
        r#"link href="""#,
        r#"row dropAccept="x-exact/item" drop=hide"#,
    );
    for invalid in [source, &target] {
        assert!(open(invalid).err().unwrap().contains("drag and drop"));
    }
}

#[cfg(all(feature = "pointers", feature = "artwork"))]
fn overlay(source: &str) -> Display<impl exact_windows::Sources> {
    struct Overlay;
    impl exact_windows::Calls for Overlay {
        fn call(&mut self, _: &str, _: &[exact_plan::Value], _: exact_windows::Answer) {
            panic!("no calls")
        }
    }
    impl exact_windows::Sources for Overlay {
        const NAMES: &'static [&'static str] = &[];
        const DATA: bool = true;
    }

    Display::with_calls(
        contract::compile(source).unwrap(),
        Overlay,
        (160, 160),
        96,
        || {},
    )
    .unwrap()
}

#[cfg(all(feature = "pointers", feature = "artwork"))]
#[test]
fn cursor_follows_state_and_returns_to_an_arrow_on_the_toolbar() {
    use display::host::pointing::Cursor;
    use exact_windows::Button;

    let source = r#"component App:
  state shape = "crosshair"
  action start(e: PointerEvent):
    shape = shape == "crosshair" ? "move" : "text"
  view:
    column:
      box width=100 height=50 cursor=shape pointerdown=start:
        box width=20 height=20 cursor="nwse-resize"
        box width=20 height=20 pointerdown=start
      box width=100 height=50 cursor="default":
        link "Next" href="/item" width=30 height=30
      row:
        box width=30 height=30 cursor="ns-resize"
        box width=30 height=30 cursor="ew-resize"
        box width=30 height=30 cursor="nesw-resize"
        box width=40 height=30 cursor="crosshair":
          button "Go" width=40 height=30 cursor="default"
"#;
    let mut display = overlay(source);
    let mut send = |event| {
        display.dispatch(event, |frame, _| Ok(frame)).unwrap();
        display.host.cursor()
    };
    let moved = |x, y| MouseMove(x, y, Held::default(), Button::Up);
    send(Expose);
    assert_eq!(send(moved(40, 10)), Cursor::Crosshair);
    assert_eq!(
        [send(moved(10, 30)), send(moved(10, 60))],
        [Cursor::Crosshair, Cursor::Link]
    );
    assert_eq!(send(moved(10, 10)), Cursor::NwseResize);
    send(MouseDown(10, 10, Held::default()));
    send(Up(10, 10));
    assert_eq!(send(moved(40, 10)), Cursor::Move);
    assert_eq!(send(MouseDown(40, 10, Held::default())), Cursor::Text);
    send(Up(40, 10));
    assert_eq!(send(moved(40, 60)), Cursor::Arrow);
    assert_eq!(send(moved(10, 110)), Cursor::NsResize);
    assert_eq!(send(moved(40, 110)), Cursor::EwResize);
    assert_eq!(send(moved(70, 110)), Cursor::NeswResize);
    assert_eq!(send(moved(105, 110)), Cursor::Arrow);
    assert_eq!(send(moved(140, 110)), Cursor::Arrow);
}

#[cfg(all(feature = "pointers", feature = "artwork"))]
#[test]
fn cursor_only_changes_keep_the_drag_and_queued_release() {
    use display::host::pointing::Cursor;
    use exact_windows::Button;
    let source = r#"component App:
  state shape = "auto"
  action start(e: PointerEvent):
    shape = "move"
  action drag(e: PointerEvent):
    shape = "text"
  action finish(e: PointerEvent):
    shape = "auto"
  action over(inside: bool, e: PointerEvent):
    if inside:
      shape = e.pointerType
  view:
    column:
      box width=100 height=50 pointerdown=start pointermove=drag pointerup=finish pointercancel=start:
        box width=20 height=20 cursor="nwse-resize" hover=over
      box width=100 height=50 cursor=shape scale=0.8
      text shape testId="shape"
"#;
    let mut display = overlay(source);
    let show = |frame, _| Ok(frame);
    display.dispatch(Expose, show).unwrap();
    let release = display.targets().capture(Up(10, 10));
    display
        .dispatch(MouseDown(10, 10, Held::default()), show)
        .unwrap();
    assert_eq!(display.host.text("shape").as_deref(), Some("move"));
    display
        .dispatch(MouseMove(15, 10, Held::default(), Button::Dragged), show)
        .unwrap();
    assert_eq!(display.host.text("shape").as_deref(), Some("text"));
    display.deliver(release, show).unwrap();
    assert_eq!(display.host.text("shape").as_deref(), Some("auto"));
    display
        .dispatch(MouseMove(10, 60, Held::default(), Button::Up), show)
        .unwrap();
    assert_eq!(display.host.cursor(), Cursor::Arrow);
}

#[cfg(all(feature = "pointers", feature = "artwork"))]
#[test]
fn cursor_clears_an_unknown_state_value() {
    use display::host::pointing::Cursor;
    use exact_windows::Button;
    let mut display = overlay(
        r#"component App:
  state shape = "move"
  action clear(key: string, e: KeyboardEvent):
    shape = `unknown${key}`
  view:
    box width=100 height=50 cursor=shape keydown=clear
"#,
    );
    let show = |frame, _| Ok(frame);
    display.dispatch(Expose, show).unwrap();
    display
        .dispatch(MouseMove(10, 10, Held::default(), Button::Up), show)
        .unwrap();
    assert_eq!(display.host.cursor(), Cursor::Move);
    display
        .dispatch(Stroke("Enter", Held::default(), false), show)
        .unwrap();
    assert_eq!(display.host.cursor(), Cursor::Arrow);
}

#[cfg(feature = "pointers")]
#[test]
fn cursor_stays_metadata_on_a_display_without_windows_links() {
    let plan =
        contract::compile("component App:\n  view:\n    box width=50 height=50 cursor=\"move\"\n")
            .unwrap();
    let mut window = Display::boot(plan.clone(), (100, 100), 96).unwrap();
    window.dispatch(Expose, |frame, _| Ok(frame)).unwrap();
    window.host.pointer_move(10., 10.).unwrap();
    assert_eq!(window.host.cursor(), display::host::pointing::Cursor::Move);
    let mut host: display::Host = display::Host::boot(plan, "/", (), (), (100, 100)).unwrap();
    host.frame().unwrap();
    host.pointer_move(10., 10.).unwrap();
    assert_eq!(host.cursor(), display::host::pointing::Cursor::Arrow);
}

#[cfg(all(feature = "pointers", feature = "artwork"))]
#[test]
fn cursor_regions_follow_rows_after_scrolling() {
    use display::host::pointing::Cursor;
    use exact_windows::Button;
    let mut display = overlay(
        r#"component App:
  view:
    list listStyle="none" width=100 height=80:
      for n in range(90) key=n:
        box width=100 height=40 flex-shrink=0 cursor=(n == 0 ? "move" : "text")
"#,
    );
    let mut send = |event| {
        display.dispatch(event, |frame, _| Ok(frame)).unwrap();
        display.host.cursor()
    };
    send(Expose);
    let at_top = MouseMove(10, 10, Held::default(), Button::Up);
    assert_eq!(send(at_top), Cursor::Move);
    send(Wheel(10, 10, 80.));
    assert_eq!(send(at_top), Cursor::Text);
    assert!(!display.host.presented().unwrap().has_only_readonly_rows());
}

#[cfg(feature = "pointers")]
#[test]
fn hover_records_follow_the_mouse_in_layout_pixels() {
    use exact_windows::Button;
    let source = r#"component App:
  state result = ""
  action over(inside: bool, e: PointerEvent):
    result = `${inside} ${e.pointerType} ${e.clientX},${e.clientY} ${e.offsetX},${e.offsetY} ${e.button} ${e.buttons} ${e.shiftKey} ${e.ctrlKey} ${e.altKey} ${e.metaKey}`
  view:
    column:
      box width=100 height=60 border="4px solid red" hover=over
      text result testId="result"
"#;
    // Compare display dispatch with direct crossings on the shared display::Host.
    let mut direct = Display::boot(contract::compile(source).unwrap(), (480, 360), 96).unwrap();
    direct.dispatch(Expose, |f, _| Ok(f)).unwrap();
    let node = direct.host.presented().unwrap().hovers[0].node;
    let mut crossing = |x, buttons, inside: bool| {
        let mouse = exact_engine_api::Crossing {
            at: exact_engine_api::MouseRelease {
                client: [x, 16.],
                border: Some([x, 16.]),
                modifiers: 5,
                detail: 1,
            },
            buttons,
        };
        direct
            .host
            .hover(node, inside.then_some([0., 0., 100., 60.]), Some(&mouse))
            .unwrap();
        direct.dispatch(Expose, |f, _| Ok(f)).unwrap();
        direct.host.text("result").unwrap()
    };
    let enter = crossing(50., 0, true);
    let leave = crossing(120., 1, false);
    assert_eq!(enter, "true mouse 50,16 46,12 -1 0 true false true false");
    assert_eq!(
        leave,
        "false mouse 120,16 116,12 -1 1 true false true false"
    );
    for dpi in [96, 144] {
        let mut app = Display::boot(contract::compile(source).unwrap(), (480, 360), dpi).unwrap();
        let held = Held {
            shift: true,
            alt: true,
            ..Held::default()
        };
        let moved = |x, button| MouseMove(x * dpi as i32 / 96, 16 * dpi as i32 / 96, held, button);
        let mut send = |event| {
            app.dispatch(event, |f, _| Ok(f)).unwrap();
            app.host.text("result").unwrap_or_default()
        };
        send(Expose);
        assert_eq!(send(moved(50, Button::Up)), enter);
        assert_eq!(send(moved(120, Button::Down)), leave);
        assert_eq!(
            send(moved(50, Button::Up.with_buttons(6))),
            crossing(50., 6, true)
        );
        send(moved(60, Button::Up));
        assert_eq!(
            send(Leave),
            "false mouse 60,16 56,12 -1 0 true false true false"
        );
    }
}

#[cfg(feature = "semantics")]
#[test]
fn hover_uses_the_line_under_the_mouse() {
    let source = r#"component App:
  state result = "start"
  action over(inside: bool, e: HoverEvent):
    result = `${inside} ${e.x},${e.y} ${e.width},${e.height} ${e.pointerType}`
  view:
    column:
      text width=80:
        text "One two three four five six seven" hover=over
      text result testId="result"
"#;
    let mut app = Display::boot(contract::compile(source).unwrap(), (320, 240), 96).unwrap();
    let show = |f, _| Ok(f);
    app.dispatch(Expose, show).unwrap();
    let parts = &app.host.presented().unwrap().hovers;
    let first = parts[0];
    let r = parts
        .iter()
        .find(|c| c.node == first.node && c.rect.y > first.rect.y)
        .expect("wrapped word")
        .rect;
    app.dispatch(Move(r.x + 1, r.y + 1), show).unwrap();
    assert_eq!(
        app.host.text("result"),
        Some(format!("true {},{} {},{} mouse", r.x, r.y, r.w, r.h))
    );
    app.dispatch(Leave, show).unwrap();
    assert_eq!(
        app.host.text("result").as_deref(),
        Some("false 0,0 0,0 mouse")
    );
}

#[cfg(all(feature = "pointers", feature = "artwork"))]
#[test]
fn hover_follows_a_scrolled_row_only_on_motion() {
    let mut app = overlay(
        r#"component App:
  state report = "start"
  action over(n: number, inside: bool, e: HoverEvent):
    report = `${report} ${n}:${inside}:${e.y}`
  view:
    column:
      list listStyle="none" width=100 height=80:
        for n in range(90) key=n:
          box width=100 height=40 flex-shrink=0 hover=over(n)
      text report testId="report"
"#,
    );
    let mut send = |event| {
        app.dispatch(event, |f, _| Ok(f)).unwrap();
        app.host.text("report").unwrap()
    };
    send(Expose);
    assert_eq!(send(Move(10, 10)), "start 0:true:0");
    assert_eq!(send(Wheel(10, 10, 48.)), "start 0:true:0 0:false:0");
    assert_eq!(send(Move(10, 10)), "start 0:true:0 0:false:0 1:true:-8");
}

#[cfg(feature = "shell")]
#[test]
fn hover_leaves_once_when_disabled_or_covered_and_silently_when_removed() {
    for (body, expected) in [
        (
            r#"button "Disable" width=100 height=60 disabled=changed hover=over"#,
            "in out",
        ),
        (
            r#"box width=100 height=60 hover=over
      if changed:
        box position="absolute" inset=0 background-color="red""#,
            "in out",
        ),
        (
            r#"if !changed:
        box width=100 height=60 hover=over"#,
            "in",
        ),
    ] {
        let source = format!(
            r#"component App:
  state changed = false
  state log = "start"
  action over(inside: bool):
    if inside:
      log = "in"
      changed = true
    else:
      log = log + " out"
  view:
    column position="relative":
      {body}
      text log testId="log"
"#
        );
        let mut app = Display::boot(contract::compile(&source).unwrap(), (320, 240), 96).unwrap();
        for event in [Expose, Move(8, 8), Expose, Leave] {
            app.dispatch(event, |f, _| Ok(f)).unwrap();
            if !matches!(event, Expose) {
                assert_eq!(app.host.text("log").as_deref(), Some(expected), "{body}");
            }
        }
    }
}

#[cfg(feature = "uniform")]
#[test]
fn seeded_an_element_that_ignores_the_mouse_hears_it_over_its_child() {
    let source = r#"component App:
  state log = ""
  action over(inside: bool):
    log = `${log}${inside} `
  view:
    column:
      box width=100 height=80 pointer-events="none" hover=over:
        box width=100 height=40 pointer-events="auto"
      text `Log ${log}` testId="log"
"#;
    let mut app = Display::boot(contract::compile(source).unwrap(), (320, 240), 96).unwrap();
    app.dispatch(Expose, |f, _| Ok(f)).unwrap();
    // Below its child, the box lets the mouse through.
    for (y, log) in [(60, "Log "), (20, "Log true "), (60, "Log true false ")] {
        app.dispatch(Move(8, y), |f, _| Ok(f)).unwrap();
        assert_eq!(app.host.text("log").as_deref(), Some(log), "at {y}");
    }
}

#[cfg(feature = "uniform")]
#[test]
fn hover_ignores_a_plain_sibling() {
    let source = r#"component App:
  state log = false
  action over(inside: bool):
    log = inside
  view:
    column position="relative":
      box width=100 height=40 hover=over
      box position="absolute" inset=0
"#;
    let mut app = Display::boot(contract::compile(source).unwrap(), (320, 240), 96).unwrap();
    for event in [Expose, Move(8, 8)] {
        app.dispatch(event, |f, _| Ok(f)).unwrap();
    }
    assert_eq!(app.host.hovered().count(), 0);
}

#[cfg(feature = "semantics")]
#[test]
fn hover_keeps_only_boxes_that_can_cover_the_word() {
    let source = r#"component App:
  state log = "start"
  action over(inside: bool):
    log = "entered"
  view:
    column position="relative":
      text width=100:
        text "Word" hover=over
      for n in range(40) key=n:
        box height=20 width=100 flex-shrink=0
      box position="absolute" width=100 height=20 top=0 left=0 background-color="red"
      text log testId="log"
"#;
    let mut app = Display::boot(contract::compile(source).unwrap(), (320, 1200), 96).unwrap();
    app.dispatch(Expose, |f, _| Ok(f)).unwrap();
    let count = app.host.presented().unwrap().hovers.len();
    app.dispatch(Move(2, 2), |f, _| Ok(f)).unwrap();
    assert_eq!(app.host.text("log").as_deref(), Some("start"));
    assert_eq!(count, 2);
}

#[test]
fn hover_overlay_keeps_the_click_below_it() {
    let source = r#"component App:
  state log = ""
  action click:
    log = "clicked"
  action over(inside: bool, e: PointerEvent):
    log = e.pointerType
  view:
    column position="relative":
      button "Go" width=100 height=60 press=click
      box position="absolute" inset=0 hover=over
      text log testId="log"
"#;
    let app = Display::boot(contract::compile(source).unwrap(), (320, 240), 96);
    #[cfg(not(feature = "pointers"))]
    {
        assert!(app
            .err()
            .is_some_and(|e| e.contains("hover-pointer") || e.contains("PointerEvent")));
    }
    #[cfg(feature = "pointers")]
    {
        let mut app = app.unwrap();
        let show = |f: Frame, _| Ok(f);
        app.dispatch(Expose, show).unwrap();
        app.dispatch(Move(8, 8), show).unwrap();
        assert_eq!(app.host.text("log").as_deref(), Some("mouse"));
        app.dispatch(Down(8, 8), show).unwrap();
        app.dispatch(Up(8, 8), show).unwrap();
        assert_eq!(app.host.text("log").as_deref(), Some("clicked"));
    }
}

#[cfg(feature = "pointers")]
#[test]
fn moving_hover_overlay_keeps_a_queued_release() {
    let source = r#"component App:
  state log = ""
  state size = 80
  action click:
    log = "clicked"
  action over(inside: bool, e: PointerEvent):
    size = 60
    log = e.pointerType
  view:
    column:
      button "Go" width=100 height=60 press=click
      box width=size height=40 hover=over
      text log testId="log"
"#;
    let mut app = Display::boot(contract::compile(source).unwrap(), (320, 240), 96).unwrap();
    let show = |f: Frame, _| Ok(f);
    app.dispatch(Expose, show).unwrap();
    let release = app.targets().capture(Up(8, 8));
    app.dispatch(Down(8, 8), show).unwrap();
    app.dispatch(Move(8, 70), show).unwrap();
    assert_eq!(app.host.text("log").as_deref(), Some("mouse"));
    app.deliver(release, show).unwrap();
    assert_eq!(app.host.text("log").as_deref(), Some("clicked"));
}
