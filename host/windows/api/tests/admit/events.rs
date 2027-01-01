use super::{admit, plan, refused, App, Runner};

const RUNNERS: [(&str, Runner); 2] = [
    ("", Runner::Plain),
    ("input aria-label=\"Name\"", Runner::Standard),
];

#[test]
fn windows_admits_stopping_presses_and_keys_but_not_pointer_events() {
    for (extra, runner) in RUNNERS {
        for (binding, parameter) in [
            ("press", ""),
            ("keydown", "(key: string)"),
            ("pointerdowncapture", "(e: PointerEvent)"),
            ("pointerdown", "(e: PointerEvent)"),
        ] {
            let p = plan(&format!(
                r#"component App:
  action stop{parameter}:
    stopPropagation()
  view:
    column:
      button "Stop" {binding}=stop
      {extra}
"#
            ));
            if binding == "pointerdown" {
                let why = refused(&p);
                assert!(why.contains("stopPropagation"), "{runner:?}: {why}");
            } else {
                let expected = if binding != "press" {
                    Runner::Standard
                } else {
                    runner
                };
                assert_eq!(admit(&p, &App::default()).unwrap(), expected, "{binding}");
            }
        }
    }
}

#[test]
fn windows_admits_reachstart_on_a_virtualized_list() {
    for (extra, runner) in RUNNERS {
        let p = plan(&format!(
            r#"component App:
  state visits = 0
  action reach:
    visits = visits + 1
  view:
    column:
      list virtualized=true reachstart=reach estimated-item-height=40 height=80:
        for n in [1,2,3,4] key=n:
          text `${{n}}` height=40
      {extra}
"#
        ));
        assert_eq!(admit(&p, &App::default()).unwrap(), runner);
    }
}

#[test]
fn show_file_never_skips_the_read_grant() {
    let file = plan("component App:\n  action read:\n    showFile(\"app:/data/plan.pdf\")\n  view:\n    button \"Read\" press=read\n");
    let app = App {
        id: "org.example.plan".into(),
        ..App::default()
    };
    let errors = admit(&file, &app).unwrap_err();
    assert!(errors.iter().any(|e| e.message.contains("showFile")));
}

#[test]
fn text_fields_report_their_focus_and_nothing_else_does() {
    let page = |control: &str| {
        plan(&format!(
            "component App:\n  state on = false\n  action enter:\n    on = true\n  view:\n    column:\n      {control} aria-label=\"A\"\n"
        ))
    };
    for field in ["input", "input type=\"password\"", "textarea"] {
        admit(
            &page(&format!("{field} focus=enter blur=enter")),
            &App::default(),
        )
        .unwrap();
    }
    for other in [
        "button width=40 height=40",
        "input type=\"color\"",
        "input type=\"checkbox\"",
    ] {
        for event in ["focus", "blur"] {
            let why = refused(&page(&format!("{other} {event}=enter")));
            assert!(why.contains("only from a text `input`"), "{other}: {why}");
        }
    }
    // The number is read as the field loses the focus.
    let source = "component App:\n  state speed = 1.25\n  view:\n    input bind=speed inputmode=\"decimal\" aria-label=\"Speed\"\n";
    admit(&plan(source), &App::default()).unwrap();
}

#[test]
fn a_card_can_stop_a_swipe() {
    for stop in [r#""always""#, r#"(on ? "always" : "normal")"#] {
        let page = plan(&format!(
            "component App:\n  state on = false\n  view:\n    scroll height=100 scroll-snap-type=\"y mandatory\":\n      view height=100 scroll-snap-align=\"start\" scroll-snap-stop={stop}\n"
        ));
        admit(&page, &App::default()).unwrap();
    }
}

#[test]
fn text_fields_hear_a_paste_and_nothing_else_does() {
    let page = |field: &str, body: &str| {
        plan(&format!(
            "component App:\n  state held = \"\"\n  action pasted(e: ClipboardEvent):\n    {body}\n  view:\n    column:\n      {field} paste=pasted aria-label=\"A\"\n"
        ))
    };
    let formatted = "held = e.html ?? e.text\n    preventDefault()";
    for field in ["input", "input type=\"email\"", "textarea"] {
        let runner = admit(&page(field, formatted), &App::default()).unwrap();
        assert_eq!(runner, Runner::Standard, "{field}");
    }
    for other in [
        "input type=\"password\"",
        "input type=\"search\"",
        "input type=\"email\" multiple=true",
        "input type=\"color\" value=\"#ff0000\"",
        "column tabindex=0 width=40 height=40",
    ] {
        let why = refused(&page(other, "held = e.text"));
        assert!(why.contains("only from a `textarea`"), "{other}: {why}");
    }
    for (body, word) in [
        ("held = `${e.files.length}`", "no files"),
        ("held = `${e.items.length}`", "`items`"),
    ] {
        let why = refused(&page("input", body));
        assert!(why.contains(word), "{body}: {why}");
    }
}

#[test]
fn only_the_field_that_reads_items_is_refused() {
    let page = plan("component App:\n  state held = \"\"\n  action text(e: ClipboardEvent):\n    held = e.text\n  action items(e: ClipboardEvent):\n    held = `${e.items.length}`\n  view:\n    column:\n      input paste=text aria-label=\"A\"\n      input paste=items aria-label=\"B\"\n");
    let refusals = admit(&page, &App::default()).err().unwrap();
    let sites: Vec<_> = refusals.iter().flat_map(|r| &r.sites).collect();
    assert_eq!(sites.len(), 1, "{sites:?}");
}

#[test]
fn blur_can_name_the_field_that_it_leaves() {
    let page = plan("component App:\n  action leave:\n    blur(\"draft\")\n  view:\n    column:\n      input id=\"draft\" aria-label=\"Draft\"\n      button \"Done\" press=leave\n");
    assert_eq!(admit(&page, &App::default()).unwrap(), Runner::Standard);
}

#[test]
fn a_scroller_tells_where_it_is_and_where_it_rests() {
    for (extra, runner) in RUNNERS {
        for element in ["scroll", "list virtualized=true estimated-item-height=80"] {
            let page = plan(&format!(
                r#"component App:
  state at = 0
  state card = ""
  action moved(x: number, y: number, e: ScrollEvent):
    at = y
  action settled(e: SnapEvent):
    card = e.snapTargetBlock?.id ?? ""
  action ended:
    at = round(at)
  view:
    column:
      {element} height=80 scroll-snap-type="y mandatory" scroll=moved scrollsnapchange=settled scrollend=ended:
        for n in [1, 2] key=n:
          view id="card" height=80 scroll-snap-align="start"
      {extra}
"#
            ));
            assert_eq!(admit(&page, &App::default()).unwrap(), runner, "{element}");
        }
    }
}

#[test]
fn only_a_program_with_the_refresh_control_accepts_the_attributes() {
    for (hears, runner) in [
        ("", Runner::Plain),
        ("refresh=reload", Runner::Standard),
        ("refreshing=busy", Runner::Standard),
        ("refresh=reload refreshing=busy", Runner::Standard),
    ] {
        let page = plan(&format!(
            "component App:\n  state busy = false\n  action reload:\n    busy = true\n  view:\n    scroll height=200 {hears}:\n      button \"Load\" press=reload\n"
        ));
        if hears.is_empty() || cfg!(feature = "pull-refresh") {
            assert_eq!(admit(&page, &App::default()).unwrap(), runner, "{hears}");
        } else {
            let why = refused(&page);
            assert!(why.contains("pull-refresh"), "{hears}: {why}");
        }
    }
}

#[test]
fn a_page_hears_the_focus_the_size_and_the_keys_around_its_field() {
    let page = |events: &str| {
        plan(&format!(
            r#"component App:
  state note = ""
  state focused = false
  state width = 0
  action onKey(e: string):
    note = e
  action onFocusIn:
    focused = true
  action onFocusOut:
    focused = false
  action onResize(w: number, h: number):
    width = w
  view:
    main {events}:
      button "Filled" press=onFocusIn
      input type="text" aria-label="Note" bind=note
"#
        ))
    };
    let events = [
        "keycapture=onKey",
        "focusin=onFocusIn",
        "focusout=onFocusOut",
        "resize=onResize",
    ];
    for event in events.into_iter().chain([events.join(" ").as_str()]) {
        let runner = admit(&page(event), &App::default()).unwrap();
        assert_eq!(runner, Runner::Standard, "{event}");
    }
}

#[test]
fn a_size_is_heard_by_the_standard_program() {
    let page = plan("component App:\n  state w = 0\n  action sized(width: number, height: number):\n    w = width\n  view:\n    column resize=sized:\n      text `${w}`\n");
    assert_eq!(admit(&page, &App::default()).unwrap(), Runner::Standard);
}
