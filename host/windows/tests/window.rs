use exact_windows::{Display, Frame, Held, Input::*};

#[path = "window/close.rs"]
mod close;
#[cfg(all(feature = "paired-fields", feature = "range-text"))]
#[path = "window/fields.rs"]
mod fields;
#[cfg(feature = "global-shortcuts")]
#[path = "window/hotkey.rs"]
mod hotkey;
#[path = "window/navigation.rs"]
mod navigation;
#[path = "window/slider.rs"]
mod slider;
#[path = "window/spare.rs"]
mod spare;

fn boot() -> Display {
    let plan = contract::compile(include_str!("tally.contract")).unwrap();
    Display::boot(
        exact_plan::Plan::decode(&plan.encode()).unwrap(),
        (320, 240),
        96,
    )
    .unwrap()
}

#[path = "window/pointer.rs"]
mod pointer;
use pointer::asked;

#[test]
fn haptic_cues_leave_each_press_free_to_update_the_page() {
    let source = include_str!("tally.contract").replace(
        "count = count + 1",
        "haptic(\"success\")\n    count = count + 1",
    );
    let mut display = Display::boot(contract::compile(&source).unwrap(), (320, 240), 96).unwrap();
    display.dispatch(Expose, |f, _| Ok(f)).unwrap();
    for expected in ["Total: 1", "Total: 2"] {
        let button = display.host.presented().unwrap().controls[0].rect;
        let (x, y) = (button.x + 8, button.y + 8);
        for input in [Down(x, y), Up(x, y)] {
            display.dispatch(input, |f, _| Ok(f)).unwrap();
        }
        assert_eq!(display.host.text("total").as_deref(), Some(expected));
    }
}

const TITLE: &str = "head title=`来場者 ${count}`";

fn tally_with(head: &str) -> String {
    format!(
        "{}\n      {head}\n",
        include_str!("tally.contract").trim_end()
    )
}

#[test]
fn seeded_caption_cannot_depend_on_mount_order() {
    let with = |head| contract::compile(&tally_with(head)).unwrap();
    let mut display = Display::boot(with(TITLE), (320, 240), 96).unwrap();
    display.dispatch(Expose, |f, _| Ok(f)).unwrap();
    assert_eq!(display.host.title(), Some("来場者 0"));
    for invalid in [
        "head title=\"A\"\n      head title=\"B\"",
        "if count == 1\n        head title=\"A\"",
        "head title=\"A\" description=\"B\"",
    ] {
        assert!(
            Display::boot(with(invalid), (320, 240), 96).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn seeded_keyboard_record_keeps_the_key_modifiers_and_repeat() {
    let source = r#"component App:
  state result = ""
  action readKey(key: string, e: KeyboardEvent):
    result = `${key} ${e.key} ${e.shiftKey} ${e.ctrlKey} ${e.altKey} ${e.metaKey} ${e.repeat}`
    preventDefault()
  view:
    column keydown=readKey:
      text result testId="result"
"#;
    let mut app = Display::boot(contract::compile(source).unwrap(), (640, 480), 96).unwrap();
    app.dispatch(Expose, |f, _| Ok(f)).unwrap();
    for ([shift, control, alt, meta, repeat], flags) in [
        (
            [true, false, false, false, true],
            "true false false false true",
        ),
        (
            [false, true, true, false, false],
            "false true true false false",
        ),
        (
            [false, false, true, true, true],
            "false false true true true",
        ),
        ([false; 5], "false false false false false"),
    ] {
        let held = Held {
            shift,
            control,
            alt,
            meta,
            locks: 0,
        };
        app.dispatch(Stroke("ArrowDown", held, repeat), |f, _| Ok(f))
            .unwrap();
        assert_eq!(
            app.host.text("result"),
            Some(format!("ArrowDown ArrowDown {flags}"))
        );
    }
}

#[test]
fn seeded_context_request_uses_the_presented_control_without_pressing() {
    let source = r#"component App:
  state result = 0
  action choose(n: number):
    result = n
  view:
    column:
      button "Open" height=48 press=choose(9) contextmenu=choose(1)
      button "Copy" height=48 press=choose(8) contextmenu=choose(2)
      button "Unavailable" height=48 disabled=true contextmenu=choose(3)
      text `Selected: ${result}` testId="result"
"#;
    let mut app = Display::boot(contract::compile(source).unwrap(), (640, 480), 192).unwrap();
    let show = |f, _| Ok(f);
    app.dispatch(Expose, show).unwrap();
    let at = |n: usize| {
        let r = app.host.presented().unwrap().controls[n].rect;
        asked(Some((2 * r.x + 12, 2 * r.y + 20)))
    };
    let (second, disabled) = (at(1), at(2));
    app.dispatch(Stroke("Tab", Held::default(), false), show)
        .unwrap();
    app.dispatch(second, show).unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("Selected: 2"));
    app.dispatch(disabled, show).unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("Selected: 2"));
    app.dispatch(asked(None), show).unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("Selected: 1"));
    let stale = app.targets().capture(second);
    app.dispatch(Resize((680, 480), 192), show).unwrap();
    app.deliver(stale, show).unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("Selected: 1"));
    app.dispatch(second, show).unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("Selected: 2"));
}

#[test]
#[cfg(feature = "shortcut-menu")]
fn seeded_shortcut_uses_the_current_selection_exactly_once() {
    let source = r#"component App:
  state selected = "None"
  state result = ""
  action select:
    selected = "Tea"
  action save:
    result = `${result}${selected}`
  action refresh:
    selected = "Water"
  view:
    column:
      button "Open" height=40 press=refresh contextmenu=select contextPopover="actions"
      text `Result: ${result}` testId="result"
      column id="actions" role="menu" popover="auto":
        button `Save ${selected}` press=save popovertarget="actions" popovertargetaction="hide"
        button "Disabled" press=save disabled=true popovertarget="actions" popovertargetaction="hide"
"#;
    let mut app = Display::boot(contract::compile(source).unwrap(), (640, 480), 96).unwrap();
    let show = |f, _| Ok(f);
    app.dispatch(Expose, show).unwrap();
    let request = asked(Some((12, 12)));
    app.dispatch(request, show).unwrap();
    let first = app.host.shortcut().unwrap();
    assert_eq!(
        first.actions,
        [("Save Tea".into(), true), ("Disabled".into(), false)]
    );
    app.host.invoke_shortcut(&first, 1).unwrap();
    app.dispatch(request, show).unwrap();
    let replaced = app.host.shortcut().unwrap();
    for event in [Down(12, 12), Up(12, 12)] {
        app.dispatch(event, show).unwrap();
    }
    app.host.invoke_shortcut(&replaced, 0).unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("Result: "));
    app.dispatch(request, show).unwrap();
    let live = app.host.shortcut().unwrap();
    app.host.invoke_shortcut(&live, 0).unwrap();
    app.host.invoke_shortcut(&live, 0).unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("Result: Tea"));

    for unsupported in [
        source.replace("role=\"menu\"", "role=\"group\""),
        source.replace("action select:", "action select:\n    preventDefault()"),
        source.replace("Disabled", &"x".repeat(257)),
        source.replace(
            "popovertargetaction=\"hide\"",
            "popovertargetaction=\"show\"",
        ),
    ] {
        let mut other =
            Display::boot(contract::compile(&unsupported).unwrap(), (640, 480), 96).unwrap();
        other.dispatch(Expose, show).unwrap();
        other.dispatch(request, show).unwrap();
        assert!(other.host.shortcut().is_none(), "opened {unsupported}");
    }
}

#[test]
#[cfg(feature = "shortcut-menu")]
fn a_shortcut_runs_the_closest_action_and_opens_the_closest_menu() {
    let source = r#"component App:
  state target = ""
  action aim(name: string):
    target = name
  action keep:
    target = target
  view:
    column:
      column contextmenu=aim("row") contextPopover="actions":
        button "Own" height=40 press=keep contextmenu=aim("own")
        button "Plain" height=40 press=keep
        button "Disabled" height=40 disabled=true contextmenu=aim("disabled")
      column contextmenu=aim("outside"):
        button "Menu" height=40 press=keep contextPopover="actions"
      column id="actions" role="menu" popover="auto":
        button `Save ${target}` press=keep popovertarget="actions" popovertargetaction="hide"
"#;
    let mut app = Display::boot(contract::compile(source).unwrap(), (640, 480), 96).unwrap();
    let show = |f, _| Ok(f);
    app.dispatch(Expose, show).unwrap();
    for (y, target) in [(12, "own"), (52, "row"), (92, "row"), (132, "outside")] {
        app.dispatch(asked(Some((12, y))), show).unwrap();
        let menu = app.host.shortcut().unwrap();
        assert_eq!(menu.actions, [(format!("Save {target}"), true)]);
    }
    // The menu key opens the menu of the column at the control with focus.
    app.dispatch(Stroke("Tab", Held::default(), false), show)
        .unwrap();
    app.dispatch(asked(None), show).unwrap();
    let focus = app.host.presented().unwrap().controls[0].node;
    assert_eq!(app.host.shortcut().unwrap().anchor, focus);
}

#[test]
fn seeded_lost_capture_and_failed_present() {
    let mut display = boot();
    display.dispatch(Expose, |f, _| Ok(f)).unwrap();
    let button = display.host.presented().unwrap().controls[0].rect;
    let (x, y) = (button.x + 8, button.y + 8);
    for input in [Down(x, y), Cancel, Up(x, y)] {
        display.dispatch(input, |f, _| Ok(f)).unwrap();
    }
    assert_eq!(display.host.text("total").as_deref(), Some("Total: 0"));
    display
        .dispatch(Resize((320, 240), 96), |_, _| panic!("idle repaint"))
        .unwrap();
    let refused = display.dispatch(Resize((640, 300), 96), |_, _| Err("lost surface".into()));
    assert_eq!(refused.unwrap_err(), "lost surface");
    assert_eq!(display.host.presented().unwrap().frame.width, 320);
    assert!(display.host.stale());
}

#[test]
fn seeded_queued_click_never_activates_the_replacement_at_the_same_pixel() {
    let plan = contract::compile(
        r#"component App
  state picked = 0
  action setRow(n: number)
    picked = n
  view
    column
      text `Selected: ${picked}` testId="picked"
      scroll height=80
        for n in [1, 2, 3, 4, 5, 6] key=n
          button `Item ${n}` height=40 press=setRow(n)
"#,
    )
    .unwrap();
    let mut display = Display::boot(plan, (640, 480), 192).unwrap();
    display.dispatch(Expose, |f, _| Ok(f)).unwrap();
    let first = display.host.presented().unwrap().controls[0].rect;
    let (x, y) = (2 * (first.x + 10), 2 * (first.y + 10));
    let targets = display.targets();
    let queued = [targets.capture(Down(x, y)), targets.capture(Up(x, y))];
    display.dispatch(Wheel(x, y, 40.0), |f, _| Ok(f)).unwrap();
    for event in queued {
        display.deliver(event, |f, _| Ok(f)).unwrap();
    }
    assert_eq!(display.host.text("picked").as_deref(), Some("Selected: 0"));
    for event in [Down(x, y), Up(x, y)] {
        display.dispatch(event, |f, _| Ok(f)).unwrap();
    }
    assert_eq!(display.host.text("picked").as_deref(), Some("Selected: 2"));
    let expected = display.host.presented().unwrap().frame.clone();
    let mut replay = None;
    display
        .dispatch(Expose, |frame, _| {
            replay = Some(frame.clone());
            Ok(frame)
        })
        .unwrap();
    assert_eq!(replay.as_ref(), Some(&expected));
    assert!(!display
        .dispatch(Close, |_, _| panic!("paint on exit"))
        .unwrap());
}

#[test]
fn seeded_an_action_shows_the_button_it_focuses() {
    let plan = contract::compile(
        r#"component App:
  action seek:
    focus("last")
  view:
    column:
      button "Seek" height=40 press=seek
      scroll height=80:
        column:
          box height=300 flex-shrink=0
          button "Last" id="last" height=40 press=seek
"#,
    )
    .unwrap();
    let mut display = Display::boot(plan, (320, 240), 96).unwrap();
    let press = [Expose, Down(10, 10), Up(10, 10)];
    for input in press {
        display.dispatch(input, |f, _| Ok(f)).unwrap();
    }
    let shown = display.host.presented().unwrap();
    assert_eq!(shown.scrollers[0].offset, 260.);
}

#[test]
fn seeded_inactive_editor_is_refused_at_boot() {
    let plan = contract::compile(
        r#"routes nav:
  home "/":
    edit "/edit"
component App:
  state name = ""
  action rename(v: string):
    name = v
  action open:
    nav = push(nav, "/edit")
  view:
    column:
      button "Edit" press=open
      if top(nav).name == "edit":
        input value=name input=rename aria-label="Name"
"#,
    )
    .unwrap();
    refused(plan, "no text field");
}

fn refused(plan: exact_plan::Plan, reason: &str) {
    match Display::boot(plan, (320, 240), 96) {
        Err(error) => assert!(error.contains(reason), "expected {reason} in {error}"),
        Ok(_) => panic!("admitted a plan without {reason}"),
    }
}

#[test]
fn seeded_directory_answer_wakes_only_its_linked_display() {
    use exact_plan::Value;
    use exact_windows::{Answer, Calls, Sources};
    use std::sync::mpsc::{channel, Sender};

    struct Folder(Sender<Answer>);
    impl Calls for Folder {
        fn call(&mut self, name: &str, args: &[Value], answer: Answer) {
            assert_eq!(name, "folder");
            assert!(args.is_empty());
            self.0.send(answer).unwrap();
        }
    }
    impl Sources for Folder {
        const NAMES: &'static [&'static str] = &["folder"];
    }
    let source = r#"type Folder = { name: string }
component App:
  resource root = folder() as shape Folder else empty()
  view:
    text (pending(root) ? "Opening" : root.name) testId="name"
"#;
    let plan = contract::compile(source).unwrap();
    refused(plan.clone(), "folder");
    let (tx, answers) = channel();
    let (waker, wakes) = channel();
    let mut display = Display::with_calls(
        plan.clone(),
        Folder(tx.clone()),
        (320, 240),
        96,
        move || {
            waker.send(()).unwrap();
        },
    )
    .unwrap();
    let show = |f, _| Ok(f);
    display.dispatch(Expose, show).unwrap();
    assert_eq!(display.host.text("name").unwrap(), "Opening");
    let answer = answers.try_recv().unwrap();
    std::thread::spawn(move || answer.give(Ok(Value::record(vec![Value::str("Sketches")]))))
        .join()
        .unwrap();
    wakes.try_recv().expect("worker stayed asleep");
    let mut painted = false;
    display
        .dispatch(Tick, |f, _| {
            painted = true;
            Ok(f)
        })
        .unwrap();
    assert!(painted);
    assert_eq!(display.host.text("name").unwrap(), "Sketches");
    display
        .dispatch(Tick, |_, _| panic!("idle repaint"))
        .unwrap();
    let closed = Display::with_calls(plan, Folder(tx.clone()), (320, 240), 96, || {
        panic!("an answer woke a closed window")
    })
    .unwrap();
    let late = answers.try_recv().unwrap();
    drop(closed);
    late.give(Ok(Value::record(vec![Value::str("Retired")])));
    assert_eq!(display.host.text("name").unwrap(), "Sketches");
    let wrong = contract::compile(&source.replace("folder()", "other()")).unwrap();
    assert!(Display::with_calls(wrong, Folder(tx), (320, 240), 96, || {}).is_err());
    assert!(answers.try_recv().is_err());
}

#[test]
fn seeded_computed_list_estimate_explains_the_required_height() {
    let source = r#"component App:
  state height = 42
  view:
    list virtualized=true estimated-item-height=height height=120:
      for item in ["A", "B"] key=item:
        text item height=42
"#;
    refused(
        contract::compile(source).unwrap(),
        "Give the row estimate a positive number",
    );
    let fixed = source.replace("estimated-item-height=height", "estimated-item-height=42");
    Display::boot(contract::compile(&fixed).unwrap(), (320, 240), 96).unwrap();
}

#[test]
fn seeded_unlinked_sources_and_images_are_refused_at_boot() {
    let source = r#"type Word = { word: string }
component App:
  resource label = lookup() as shape Word else empty()
  view:
    text label.word
"#;
    refused(contract::compile(source).unwrap(), "lookup");
    refused(
        contract::compile(include_str!(
            "../../../apps/web-fixture/requests/scalar.contract"
        ))
        .unwrap(),
        "HTTP",
    );
    refused(
        contract::compile(
            "component App:\n  view:\n    image \"cover.png\" aria-label=\"Cover\"\n",
        )
        .unwrap(),
        "picture",
    );
}

#[test]
fn seeded_monitor_change_preserves_the_tally_and_targets_the_displayed_button() {
    let mut display = boot();
    display.dispatch(Expose, |f, _| Ok(f)).unwrap();
    let original = display.host.presented().unwrap().frame.clone();
    let button = display.host.presented().unwrap().controls[0].rect;
    for (dpi, pixels) in [(120, (400, 300)), (144, (480, 360)), (192, (640, 480))] {
        let mut shown = Vec::new();
        display
            .dispatch(Resize(pixels, dpi), |frame, dest| {
                assert!(frame == original, "layout changed at {dpi} DPI");
                shown.push(dest);
                Ok(frame)
            })
            .unwrap();
        assert_eq!(shown, [pixels]);
        display
            .dispatch(Resize(pixels, dpi), |_, _| panic!("unchanged client"))
            .unwrap();
    }
    // The unscaled coordinates are above the button at double density.
    let (x, y) = (button.x + 8, button.y + 8);
    for input in [Down(x, y), Up(x, y), Down(x * 2, y * 2), Up(-1, y * 2)] {
        display.dispatch(input, |f, _| Ok(f)).unwrap();
    }
    assert_eq!(display.host.text("total").as_deref(), Some("Total: 0"));
    for input in [Down(x * 2, y * 2), Up(x * 2, y * 2)] {
        display.dispatch(input, |f, _| Ok(f)).unwrap();
    }
    display
        .dispatch(Resize((0, 0), 96), |_, _| panic!("empty client"))
        .unwrap();
    display
        .dispatch(Resize((640, 480), 96), |f, _| Ok(f))
        .unwrap();
    assert_eq!(display.host.size(), (640, 480));
    assert_eq!(display.host.text("total").as_deref(), Some("Total: 1"));
}

#[test]
fn fractional_scale_covers_the_last_pixel_and_refuses_an_unknown_dpi() {
    let plan = contract::compile(include_str!("tally.contract")).unwrap();
    let mut display = Display::boot(plan, (401, 299), 120).unwrap();
    assert_eq!(display.host.size(), (321, 239));
    display
        .dispatch(Expose, |f, dest| {
            assert_eq!(dest, (401, 299));
            Ok(f)
        })
        .unwrap();
    assert!(display
        .dispatch(Resize((400, 300), 0), |_, _| panic!("invalid DPI"))
        .is_err());
    assert_eq!(display.host.size(), (321, 239));
}

#[test]
fn seeded_failed_scale_only_present_can_be_retried() {
    let mut display = boot();
    display.dispatch(Expose, |frame, _| Ok(frame)).unwrap();
    let scaled = || Resize((480, 360), 144);
    let lost = display.dispatch(scaled(), |_, _| Err("lost frame".into()));
    assert_eq!(lost.unwrap_err(), "lost frame");
    let mut retried = false;
    display
        .dispatch(scaled(), |frame, dest| {
            assert_eq!(dest, (480, 360));
            retried = true;
            Ok(frame)
        })
        .unwrap();
    assert!(retried);
}

#[cfg(windows)]
mod desktop;

#[test]
fn seeded_colour_change_repaints_only_its_window_and_rechecks_opaque_panels() {
    let plan = contract::compile(
        r##"component App:
  view:
    column width=32 height=24:
      column position="relative" width=32 height=12:
        box width=16 height=12 background-color="#ff0000" tabindex=0
        box position="absolute" inset=0 z-index=2 background-color="light-dark(#0000ff,#0000ff80)"
      box width=32 height=12 color-scheme="light" background-color="light-dark(#00ff00,#ff0000)"
"##,
    )
    .unwrap();
    let start = || Display::boot(plan.clone(), (32, 24), 96).unwrap();
    let show = |frame, _| Ok(frame);
    let mut a = start();
    let mut b = start();
    a.dispatch(Expose, show).unwrap();
    b.dispatch(Expose, show).unwrap();
    let light = b.host.presented().unwrap();
    assert!(light.controls.is_empty());
    assert_eq!(light.frame.pixel(4, 4), Some(0xff00_00ff));
    a.host.set_dark(true);
    a.dispatch(Tick, show).unwrap();
    let dark = a.host.presented().unwrap();
    assert_eq!(dark.controls.len(), 1);
    assert_eq!(dark.frame.pixel(4, 4), Some(0xff7f_0080));
    assert_eq!(dark.frame.pixel(4, 16), Some(0xff00_ff00));
    assert_eq!(b.host.stage().frame, light.frame);
    a.host.set_dark(true);
    a.dispatch(Tick, |_, _| panic!("unchanged scheme")).unwrap();
    a.host.set_dark(false);
    a.dispatch(Tick, show).unwrap();
    assert_eq!(a.host.presented().unwrap().frame, light.frame);
    assert!(a.host.presented().unwrap().controls.is_empty());
}

#[test]
fn seeded_dark_quads_remain_dark_on_resize_and_expose() {
    let plan = contract::compile(
        r##"component App:
  view:
    column width="100%" height="100%" background-color="light-dark(#ffffff,#123456)":
      box width=8 height=8 background-color="light-dark(#eeeeee,#456789)"
"##,
    )
    .unwrap();
    let mut app = Display::boot(plan, (32, 24), 96).unwrap();
    app.host.set_dark(true);
    let mut paints = 0;
    for event in [Tick, Resize((64, 48), 96), Expose] {
        let captured = app.targets().capture(event);
        app.composed(captured, None, |frame, quads, _| {
            paints += 1;
            assert!(frame.pixels.is_empty());
            assert!(quads.iter().any(|q| q.rgba == 0x123456ff));
            assert!(quads.iter().any(|q| q.rgba == 0x456789ff));
            Ok((frame, quads))
        })
        .unwrap();
    }
    assert_eq!(paints, 3);
}

#[cfg(feature = "script")]
#[test]
fn seeded_script_checks_exports_and_wakes_a_display_for_typed_results() {
    use exact_windows::{Answer, Calls, Script, Sources};
    use std::{sync::mpsc, time::Duration};
    struct App(Script);
    impl Sources for App {
        const NAMES: &'static [&'static str] = &["total"];
    }
    impl Calls for App {
        fn call(&mut self, name: &str, args: &[exact_plan::Value], answer: Answer) {
            self.0.call(name, args, answer);
        }
    }
    let source = r#"component App:
  resource amount = total(6, 7) as shape number
  view:
    text `Total: ${amount}` testId="result"
"#;
    let plan = contract::compile(source).unwrap();
    let module = |s| {
        exact_js_ibex_compile::compile_module("app.ts", s)
            .unwrap()
            .bytes
    };
    let valid = module("export function total(n: number, price: number) { return n * price }");
    assert!(Script::verified(&plan, vec![1, 2, 3], &[]).is_err());
    assert!(Script::verified(&plan, module("export function wrong() {return 42}"), &[]).is_err());
    assert!(Script::verified(&plan, valid.clone(), &["unknown".into()]).is_err());
    assert!(Display::boot(plan.clone(), (420, 320), 96).is_err());
    let app = App(Script::verified(&plan, valid, &[]).unwrap());
    let (send, recv) = mpsc::channel();
    let mut display = Display::with_calls(plan, app, (420, 320), 96, move || {
        let _ = send.send(());
    })
    .unwrap();
    display.dispatch(Expose, |frame, _| Ok(frame)).unwrap();
    while display.host.unanswered() != 0 {
        recv.recv_timeout(Duration::from_secs(10)).unwrap();
        display.dispatch(Tick, |frame, _| Ok(frame)).unwrap();
    }
    assert_eq!(display.host.text("result").as_deref(), Some("Total: 42"));
}

#[test]
fn seeded_keydown_can_suppress_the_default_without_enabling_other_commands() {
    let src = r#"component App:
  state count = 0
  action handle(key: string):
    if key == "Enter":
      count = count + 1
      preventDefault()
  action increment:
    count = count + 10
  view:
    column keydown=handle:
      text `${count}` testId="total"
      button "Increment" press=increment
"#;
    let compile = |body: &str| contract::compile(&src.replace("preventDefault()", body)).unwrap();
    for (body, expected) in [("preventDefault()", "1"), ("", "11")] {
        let mut display = Display::boot(compile(body), (320, 240), 96).unwrap();
        for input in [
            Expose,
            Stroke("Tab", Held::default(), false),
            Stroke("Enter", Held::default(), false),
        ] {
            display.dispatch(input, |f, _| Ok(f)).unwrap();
        }
        assert_eq!(display.host.text("total").as_deref(), Some(expected));
    }
    refused(compile("preventDefault()\n      focus()"), "focus");
    refused(compile("focus(\"total\")\n      blur()"), "blur");
}

#[cfg(feature = "copy-text")]
#[test]
fn seeded_a_loose_or_ungranted_plan_cannot_copy() {
    let plan = contract::compile(
        r#"component App:
  action copy:
    copyText("test")
  view:
    button "Copy" press=copy
"#,
    )
    .unwrap();
    refused(plan.clone(), "copyText");
    struct Ungranted;
    impl exact_windows::Calls for Ungranted {
        fn call(&mut self, _: &str, _: &[exact_plan::Value], _: exact_windows::Answer) {
            panic!("no app sources")
        }
    }
    impl exact_windows::Sources for Ungranted {
        const NAMES: &'static [&'static str] = &[];
        const MANIFEST: Option<&'static str> = Some(r#"{"grants":[]}"#);
    }
    let error = Display::with_calls(plan, Ungranted, (320, 240), 96, || {})
        .err()
        .unwrap();
    assert!(error.contains("clipboard.write"), "{error}");
}

#[cfg(feature = "text-export")]
#[test]
fn seeded_save_file_needs_a_chosen_document_grant_and_text() {
    struct App<const GRANTED: bool>;
    impl<const GRANTED: bool> exact_windows::Calls for App<GRANTED> {
        fn call(&mut self, _: &str, _: &[exact_plan::Value], _: exact_windows::Answer) {
            panic!("no app sources")
        }
    }
    impl<const GRANTED: bool> exact_windows::Sources for App<GRANTED> {
        const TEXT_EXPORT: bool = true;
        const NAMES: &'static [&'static str] = &[];
        const MANIFEST: Option<&'static str> = Some(if GRANTED {
            r#"{"grants":["fs.write doc:/"]}"#
        } else {
            r#"{"grants":["clipboard.write"]}"#
        });
    }
    let compile = |args| {
        contract::compile(&format!(
            r#"component App:
  action save:
    saveFile("export", {args})
  view:
    button "Export" press=save
"#
        ))
        .unwrap()
    };
    let text = compile(r#"text="茶", suggestedName="Tea.tsv""#);
    let path = compile(r#""app:/tea", "Tea.tsv""#);
    refused(text.clone(), "saveFile");
    let boot = |p, app| Display::with_calls(p, app, (320, 240), 96, || {});
    assert!(boot(path, App::<true>).is_err());
    let error = Display::with_calls(text.clone(), App::<false>, (320, 240), 96, || {})
        .err()
        .unwrap();
    assert!(error.contains("fs.write doc:/"), "{error}");
    let mut display = boot(text, App::<true>).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    display.host.on_text_export(move |name, body| {
        tx.send((name.to_owned(), body.to_owned())).unwrap();
    });
    for input in [Expose, Tick, Stroke("Tab", Held::default(), false)] {
        display.dispatch(input, |f, _| Ok(f)).unwrap();
    }
    assert!(rx.try_recv().is_err());
    for input in [Stroke("Enter", Held::default(), false), Tick, Expose] {
        display.dispatch(input, |f, _| Ok(f)).unwrap();
    }
    assert_eq!(rx.try_recv().unwrap(), ("Tea.tsv".into(), "茶".into()));
    assert!(rx.try_recv().is_err());
}

#[cfg(feature = "copy-text")]
#[path = "../src/win32/copies.rs"]
mod copies;

#[cfg(feature = "player")]
use exact_windows::PlaylistNames;

#[cfg(feature = "player")]
#[path = "player/export.rs"]
mod playlist_export;

#[cfg(feature = "text-export")]
#[test]
fn seeded_export_expires_and_writes_one_new_file_verbatim() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("東京.tsv");
    let text = "茶\t5\t=B1*3\t\n🦊\t\t\t";
    let mut pending = copies::Pending::default();
    let press = Some(pending.interval());
    let name = "Table.tsv";
    assert!(!pending.offer(None, name, text, || true));
    assert!(!pending.offer(press, name, text, || false));
    assert!(pending.offer(press, name, text, || true));
    assert!(!pending.offer(press, name, text, || true));
    pending.cancel();
    assert!(!pending.offer(press, name, text, || true));
    assert!(pending.begin().is_none());
    let press = Some(pending.interval());
    assert!(!pending.offer(press, "../x.tsv", text, || true));
    for bad in ["C:x.tsv", "Table.cmd", "CON.tsv", "a.tsv:out.tsv"] {
        assert!(!pending.offer(press, bad, text, || true));
        assert!(copies::extension(bad).is_none());
    }
    assert!(!pending.offer(press, name, &"x".repeat(65537), || true));
    assert!(!pending.offer(press, name, "a\0b", || true));
    assert!(pending.offer(press, name, text, || true));
    assert_eq!(pending.begin().unwrap(), (name.to_owned(), text.to_owned()));
    assert!(pending.begin().is_none());
    assert!(copies::write_new(&output, "md", text).is_err());
    copies::write_new(&output, "tsv", text).unwrap();
    assert!(copies::write_new(&output, "tsv", "replace").is_err());
    assert_eq!(std::fs::read_to_string(output).unwrap(), text);
    assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    let json = dir.path().join("Conversation.JSON");
    assert!(pending.busy);
    pending.busy = false;
    assert!(pending.offer(press, "Conversation.json", "{}", || true));
    assert_eq!(pending.begin().unwrap().1, "{}");
    assert!(copies::write_new(&json, "md", "{}").is_err());
    copies::write_new(&json, "json", "{}").unwrap();
    assert!(copies::write_new(&json, "json", "[]").is_err());
    assert_eq!(std::fs::read_to_string(json).unwrap(), "{}");
}

#[cfg(feature = "outside")]
#[test]
fn a_late_preview_expires_and_only_a_live_press_wakes_the_window() {
    let queue = std::sync::Mutex::new(copies::Pending::default());
    let press = queue.lock().unwrap().interval();
    queue.lock().unwrap().cancel();
    let never = || panic!("launched a stale preview");
    let error =
        copies::preview(&queue, press, never, || panic!("woke a stale window")).unwrap_err();
    assert!(error.contains("expired"));
    let current = queue.lock().unwrap().interval();
    assert!(copies::preview(&queue, current, never, || false).is_err());
    assert!(queue.lock().unwrap().take().is_none());
    copies::preview(&queue, current, never, || true).unwrap();
    let ready = queue.lock().unwrap().take().unwrap();
    assert!(ready.for_window(false).is_none());
    copies::preview(&queue, current, never, || true).unwrap();
    queue.lock().unwrap().cancel();
    assert!(queue.lock().unwrap().take().is_none());
    let current = queue.lock().unwrap().interval();
    let (send, receive) = std::sync::mpsc::channel();
    copies::preview(
        &queue,
        current,
        move || send.send(()).unwrap(),
        || {
            let Some(copies::Output::Preview(open)) = queue.try_lock().unwrap().take() else {
                panic!("woke before the preview was ready");
            };
            open();
            true
        },
    )
    .unwrap();
    receive.try_recv().unwrap();
}

#[cfg(feature = "copy-text")]
#[path = "window/writes.rs"]
mod writes;

#[cfg(feature = "fields")]
#[path = "window/entry.rs"]
mod entry;

#[cfg(windows)]
#[path = "../src/win32/keys.rs"]
mod keys;

#[cfg(windows)]
#[test]
fn seeded_display_keys_reach_the_app_outside_an_editor() {
    use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
    let plain = Held::default();
    for key in VK_NUMPAD0..=VK_NUMPAD9 {
        let name = (key - VK_NUMPAD0).to_string();
        assert_eq!(keys::name(WM_KEYDOWN, key, plain), Some(name.as_str()));
        assert_eq!(keys::name(WM_SYSKEYDOWN, key, plain), None);
        // Any of Caps Lock, Num Lock and Scroll Lock can be on.
        #[cfg(feature = "forms")]
        for locks in 0..8 {
            let digit = char::from(b'0' + (key - VK_NUMPAD0) as u8);
            let heard = keys::before_field(key, Held { locks, ..plain });
            let heard = heard.map(|key| key.text(&mut [0; 4]).to_owned());
            assert_eq!(heard, Some(digit.to_string()), "{locks}");
        }
    }
    for (key, name) in [(VK_DELETE, "Delete"), (VK_F3, "F3")] {
        for shift in [false, true] {
            let held = Held { shift, ..plain };
            assert_eq!(keys::name(WM_KEYDOWN, key, held), Some(name));
            assert_eq!(keys::name(WM_SYSKEYDOWN, key, held), None);
        }
    }
}

/// The queue of this thread stands for that of the window.
#[cfg(all(windows, feature = "tray"))]
#[test]
fn seeded_a_typed_key_has_the_character_that_windows_made() {
    use display::keymap::Value;
    use std::ptr::null_mut;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    use Value::Character;
    let typed = || keys::typed(null_mut());
    // The first look makes the queue.
    assert_eq!(typed(), None);
    let hat = (WM_DEADCHAR, "^");
    for (queue, want) in [
        (vec![(WM_CHAR, "a")], Some(Character('a'))),
        (vec![hat], Some(Value::DEAD)),
        (vec![(WM_CHAR, "ê")], Some(Character('ê'))),
        (vec![(WM_CHAR, "^x")], Some(Character('x'))),
        (vec![(WM_CHAR, "🦊")], Some(Character('🦊'))),
        (vec![(WM_CHAR, " ")], Some(Character(' '))),
        (vec![(WM_CHAR, "\r")], None),
    ] {
        for unit in queue.iter().flat_map(|(message, text)| {
            let units = text.encode_utf16();
            units.map(|unit| (*message, usize::from(unit)))
        }) {
            let sent = unsafe { PostThreadMessageW(GetCurrentThreadId(), unit.0, unit.1, 1) };
            assert_ne!(sent, 0);
        }
        assert_eq!(typed(), want, "{queue:?}");
        assert_eq!(typed(), None, "{queue:?} left something");
    }
    // The end of the program is not lost.
    unsafe { PostQuitMessage(2) };
    assert_eq!(typed(), None);
    let mut msg = MSG::default();
    let any = unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) };
    assert_eq!((any, msg.message, msg.wParam), (1, WM_QUIT, 2));
}

#[cfg(windows)]
#[test]
fn seeded_control_shortcuts_forward_every_letter_on_the_display() {
    use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
    let plain = Held::default();
    let ctrl = Held {
        control: true,
        ..plain
    };
    for key in VK_A..=VK_Z {
        let letter = char::from(key as u8).to_ascii_lowercase().to_string();
        for shift in [false, true] {
            let held = Held { shift, ..ctrl };
            assert_eq!(keys::name(WM_KEYDOWN, key, held), Some(letter.as_str()));
        }
        assert_eq!(keys::name(WM_KEYDOWN, key, plain), None);
        let alt_gr = Held { alt: true, ..ctrl };
        assert_eq!(keys::name(WM_KEYDOWN, key, alt_gr), None);
        assert_eq!(keys::name(WM_SYSKEYDOWN, key, alt_gr), None);
    }
    let alt = Held { alt: true, ..plain };
    assert_eq!(keys::name(WM_SYSKEYDOWN, VK_LEFT, alt), Some("ArrowLeft"));
    assert_eq!(keys::name(WM_SYSKEYDOWN, VK_RIGHT, alt), Some("ArrowRight"));
    for (key, name) in [
        (VK_BROWSER_BACK, "BrowserBack"),
        (VK_BROWSER_FORWARD, "BrowserForward"),
    ] {
        assert_eq!(keys::name(WM_KEYDOWN, key, ctrl), Some(name));
    }
}

#[test]
fn a_window_admits_set_mode_without_a_canvas() {
    let root = tempfile::tempdir().unwrap();
    let design = "forma t\n\naxes\n  palette = calm | vivid\n";
    std::fs::write(root.path().join("app.forma"), design).unwrap();
    let entry = root.path().join("app.contract");
    std::fs::write(
        &entry,
        r#"component App:
  action change:
    setMode("palette", "vivid")
  view:
    button "Vivid" press=change
"#,
    )
    .unwrap();
    exact_windows::Program::admit(contract::compile_path(&entry).unwrap(), "/").unwrap();
}
