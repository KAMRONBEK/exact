//! `visitVisible()` in the `when` of a task and of a request (LLP 1212.000 D2).
use super::*;
use exact_engine_api::Deadlines;

/// `seen` counts while its page is on screen, and `all` during the whole visit.
const READER: &str = r#"
type Item = { title: string }
source loadItem() -> Item:
  url "https://notes.example/item"
source loadFeed() -> Item:
  url "https://notes.example/feed"

routes nav:
  tab home "/" Home:
    reader "/reader" split width=300 minWidth=700 Reader:
      note "/note" Note
    about "/about" modal About
    player "/player" fullscreen Player
  tab other "/other" Other

component App:
  action select(name: string):
    nav = select(nav, name)
  view:
    main navigationKey=`${top(nav).id}` navigationBack="back" width="100%" height="100%":
      column position="relative" height=600:
        outlet
      row role="tablist":
        button "Home" role="tab" aria-controls="panel-home" press=select("home") testId="home"
        button "Other" role="tab" aria-controls="panel-other" press=select("other") testId="other"

component Home:
  view:
    text "Home"

component Reader:
  state draft = ""
  resource item = loadItem() when visitVisible() as shape Item else empty()
  resource feed = loadFeed() as shape Item else empty()
  action go(url: string):
    nav = push(nav, url)
  view:
    column:
      input testId="draft" bind=draft aria-label="Draft"
      text draft testId="written"
      text `${item.title}${feed.title}`
      Timer(name="seen", visible=true)
      Timer(name="all", visible=false)
      button "Note" press=go("/note") testId="open"
      button "About" press=go("/about") testId="about"
      button "Player" press=go("/player") testId="player"

component Timer(name: string, visible: bool):
  state beats = 0
  action beat:
    beats = beats + 1
  task clock when !visible || visitVisible():
    every(1000, beat)
  view:
    text `${beats}` testId=name

component Note:
  view:
    text "Note"

component About:
  view:
    text "About"

component Player:
  view:
    text "Player"

component Other:
  view:
    text "Other"
"#;

fn open(source: &str, url: &str, width: f32) -> CoreEngine {
    let plan = Plan::decode(&contract::compile(source).unwrap().encode()).unwrap();
    let mut engine = CoreEngine::new(&plan, 1, host(width)).unwrap();
    engine.open(url).unwrap();
    engine
}

fn send(engine: &mut CoreEngine, event: Event) {
    assert_eq!(engine.post(event), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
}

fn press(engine: &mut CoreEngine, name: &str) {
    let node = find_node(engine, name);
    send(engine, Event::Press { node });
}

/// Lets `seconds` pass, and gives how often each timer has run.
fn after(engine: &mut CoreEngine, seconds: u32) -> [u32; 2] {
    let by_ms = Some(f64::from(seconds) * 1000.);
    send(engine, Event::Clock { by_ms });
    ["seen", "all"].map(|name| {
        let node = find_node(engine, name);
        match engine.sync(Question::Text { node }).unwrap() {
            Answered::Texts(texts) => texts.concat().parse().unwrap(),
            other => panic!("{other:?}"),
        }
    })
}

fn resize(engine: &mut CoreEngine, width: f32) {
    assert_eq!(engine.resize(host(width).viewport), Verdict::Accepted);
}

fn asked(engine: &mut CoreEngine) -> Vec<String> {
    let work = engine.take_work();
    work.iter().map(|work| work.url.clone()).collect()
}

#[test]
fn a_covered_page_pauses_one_timer_and_keeps_its_visit() {
    let mut engine = open(READER, "/reader", 500.);
    let node = find_node(&mut engine, "draft");
    let text = "kept".into();
    send(&mut engine, Event::Text { node, text });
    let mounted = find_node(&mut engine, "seen");
    assert_eq!(after(&mut engine, 3), [3, 3]);
    press(&mut engine, "open");
    assert_eq!(after(&mut engine, 5), [3, 8]);
    send(&mut engine, Event::Back);
    // The timer starts again from here, with no ticks for the time away.
    assert_eq!(after(&mut engine, 0), [3, 8]);
    assert_eq!(after(&mut engine, 1), [4, 9]);
    assert_eq!(find_node(&mut engine, "seen"), mounted);
    let node = find_node(&mut engine, "written");
    let Ok(Answered::Texts(draft)) = engine.sync(Question::Text { node }) else {
        panic!("no draft")
    };
    assert_eq!(draft.concat(), "kept");
}

#[test]
fn a_split_pane_pauses_while_a_narrow_window_hides_it() {
    let mut engine = open(READER, "/reader", 900.);
    press(&mut engine, "open");
    let page = |engine: &mut CoreEngine| (engine.back_top_visit(), find_node(engine, "seen"));
    let before = page(&mut engine);
    assert_eq!(after(&mut engine, 2), [2, 2]);
    resize(&mut engine, 500.);
    assert_eq!(after(&mut engine, 4), [2, 6]);
    resize(&mut engine, 900.);
    assert_eq!(after(&mut engine, 0), [2, 6]);
    assert_eq!(after(&mut engine, 1), [3, 7]);
    assert_eq!(page(&mut engine), before);
}

#[test]
fn a_page_pauses_while_another_tab_is_selected() {
    let mut engine = open(READER, "/reader", 500.);
    press(&mut engine, "other");
    assert_eq!(after(&mut engine, 2), [0, 2]);
    press(&mut engine, "home");
    assert_eq!(after(&mut engine, 2), [2, 4]);
}

#[test]
fn a_sheet_leaves_the_page_on_screen_and_a_full_screen_page_covers_it() {
    for (page, seen) in [("about", 2), ("player", 0)] {
        let mut engine = open(READER, "/reader", 500.);
        press(&mut engine, page);
        assert_eq!(after(&mut engine, 2), [seen, 2], "{page}");
    }
}

/// A host reports a swipe back when it completes, and names the page that it left. Until the
/// engine accepts it, the page below stays covered.
#[test]
fn a_cancelled_swipe_back_does_not_resume_the_page() {
    let mut engine = open(READER, "/reader", 500.);
    let reader = engine.back_top_visit();
    press(&mut engine, "open");
    engine.post_back_fenced(reader);
    engine.run();
    assert_eq!(engine.url(), "/note");
    assert_eq!(after(&mut engine, 2), [0, 2]);
    send(&mut engine, Event::Back);
    assert_eq!(after(&mut engine, 2), [2, 4]);
}

#[test]
fn a_covered_page_asks_for_nothing_until_it_shows() {
    let mut engine = open(READER, "/note", 500.);
    let feed = "https://notes.example/feed";
    assert_eq!(asked(&mut engine), [feed]);
    send(&mut engine, Event::Back);
    assert_eq!(asked(&mut engine), ["https://notes.example/item"]);
    press(&mut engine, "open");
    send(&mut engine, Event::Back);
    // Each return asks again, and the request without the call does not.
    assert_eq!(asked(&mut engine), ["https://notes.example/item"]);

    let mut wide = open(READER, "/note", 900.);
    assert_eq!(asked(&mut wide).len(), 2);
}

#[test]
fn each_window_decides_for_its_own_pages() {
    let plan = Plan::decode(&contract::compile(READER).unwrap().encode()).unwrap();
    let app = ExactApp::new(plan);
    let mut windows = [900., 500.].map(|width| {
        let mut window = CoreEngine::new(app.plan(), width as u64, host(width)).unwrap();
        window.attach_app(app.clone(), width == 900., || {});
        window.open("/note").unwrap();
        window
    });
    let counts = windows.each_mut().map(|window| after(window, 2));
    assert_eq!(counts, [[2, 2], [0, 2]]);
}

#[test]
fn a_page_pauses_while_a_person_hides_its_pane() {
    let actions = "component App:\n  action hide:\n    hidePane(\"reader\")\n  action show:\n    showPane(\"reader\")\n";
    let buttons = "        button \"Hide\" press=hide testId=\"hide\"\n        button \"Show\" press=show testId=\"show\"\n        button \"Home\"";
    let source =
        READER
            .replace("component App:\n", actions)
            .replacen("        button \"Home\"", buttons, 1);
    // Back leaves the list hidden only when the empty pane can still be shown.
    let empty = source.replace("700 Reader:", "700 Reader empty=Note:");
    for (app, beats) in [(&source, 2), (&empty, 0)] {
        let mut engine = open(app, "/reader", 900.);
        press(&mut engine, "open");
        press(&mut engine, "hide");
        send(&mut engine, Event::Back);
        assert_eq!(engine.column_rects()[0].visible, beats == 2);
        assert_eq!(after(&mut engine, 2), [beats, 2]);
    }
    let mut engine = open(&source, "/reader", 900.);
    press(&mut engine, "open");
    press(&mut engine, "hide");
    assert_eq!(after(&mut engine, 2), [0, 2]);
    press(&mut engine, "show");
    assert_eq!(after(&mut engine, 1), [1, 3]);
    // The system's own control names the route from one, and its pane by a width.
    for (width, times) in [(0, [1, 5]), (u32::MAX, [3, 7])] {
        assert_eq!(engine.set_split_width(2, width), Verdict::Accepted);
        assert_eq!(after(&mut engine, 2), times);
    }
}

#[test]
fn a_page_pauses_when_a_dual_screen_folds() {
    let mut engine = open(READER, "/note", 560.);
    engine.set_dual_screen(true);
    assert_eq!(after(&mut engine, 2), [2, 2]);
    engine.set_dual_screen(false);
    assert_eq!(after(&mut engine, 2), [2, 4]);
}

/// A host that sees the same owner keeps the wake that it has.
#[test]
fn a_resize_that_resumes_a_timer_asks_for_another_wake() {
    let source = READER.replacen("every(1000, beat)", "every(visible ? 1000 : 9000, beat)", 1);
    let mut engine = open(&source, "/note", 500.);
    let before = engine.armed_deadline().unwrap();
    assert_eq!(before.time.at_ms, 9000.);
    resize(&mut engine, 900.);
    let after = engine.armed_deadline().unwrap();
    assert_eq!(after.time.at_ms, 1000.);
    assert_ne!(after.owner, before.owner);
}

/// Until its turn ends, a page has not said how it is presented.
#[test]
fn a_page_that_asks_to_be_a_sheet_uncovers_the_page_below() {
    let source = READER.replace(
        "component Note:\n  view:\n    text \"Note\"",
        "component Note:\n  state sheet = false\n  action turn:\n    sheet = !sheet\n  view:\n    column navigationPresentation=(sheet ? \"modal\" : \"\"):\n      button \"Sheet\" press=turn testId=\"sheet\"",
    );
    assert_ne!(source, READER);
    let mut engine = open(&source, "/note", 500.);
    assert_eq!(after(&mut engine, 2), [0, 2]);
    press(&mut engine, "sheet");
    assert_eq!(after(&mut engine, 2), [2, 4]);
    press(&mut engine, "sheet");
    assert_eq!(after(&mut engine, 2), [2, 6]);
}

/// The page that offers a draft to the page above it can ask too.
#[test]
fn a_page_that_provides_a_draft_can_pause_its_request() {
    let source = READER
        .replacen(
            "component Reader:\n",
            "component Reader:\n  provide:\n    draft\n",
            1,
        )
        .replace(
            "component Note:\n  view:\n    text \"Note\"",
            "component Note:\n  inject:\n    draft: string\n  view:\n    text draft testId=\"shared\"",
        );
    let mut engine = open(&source, "/reader", 500.);
    assert_eq!(asked(&mut engine).len(), 2);
    let node = find_node(&mut engine, "draft");
    let text = "kept".into();
    send(&mut engine, Event::Text { node, text });
    press(&mut engine, "open");
    let node = find_node(&mut engine, "shared");
    let Ok(Answered::Texts(shared)) = engine.sync(Question::Text { node }) else {
        panic!("no draft")
    };
    assert_eq!(shared.concat(), "kept");
    assert_eq!(after(&mut engine, 2), [0, 2]);
    assert_eq!(asked(&mut engine), [""; 0]);
    send(&mut engine, Event::Back);
    assert_eq!(after(&mut engine, 2), [2, 4]);
    assert_eq!(asked(&mut engine), ["https://notes.example/item"]);
}

/// A guard at launch decides which page is on screen before any page asks.
#[test]
fn a_guard_at_launch_decides_before_a_request_asks() {
    let source = READER
        .replace(
            "      note \"/note\" Note",
            "      note \"/note\" Note:\n        when allowed else redirect reader",
        )
        .replace(
            "component App:\n",
            "component App:\n  state allowed = ALLOWED\n",
        );
    for (allowed, requests, seen) in [("true", 1, 0), ("false", 2, 2)] {
        let mut engine = open(&source.replace("ALLOWED", allowed), "/note", 500.);
        assert_eq!(asked(&mut engine).len(), requests, "{allowed}");
        assert_eq!(after(&mut engine, 2), [seen, 2], "{allowed}");
    }
}

/// The turn that takes a refused page away also uncovers the page below it.
#[test]
fn a_page_resumes_when_a_guard_closes_the_page_above() {
    let source = READER
        .replace(
            "      note \"/note\" Note",
            "      note \"/note\" Note:\n        when allowed else redirect reader",
        )
        .replace(
            "component App:\n",
            "component App:\n  state allowed = true\n  action close:\n    allowed = false\n",
        )
        .replacen(
            "        button \"Home\"",
            "        button \"Close\" press=close testId=\"close\"\n        button \"Home\"",
            1,
        );
    let mut engine = open(&source, "/reader", 500.);
    press(&mut engine, "open");
    assert_eq!(after(&mut engine, 2), [0, 2]);
    press(&mut engine, "close");
    assert_eq!(engine.url(), "/reader");
    let [seen, _] = after(&mut engine, 2);
    assert_eq!(seen, 2);
}

#[test]
fn only_an_app_that_asks_links_the_code() {
    use exact_plan::code_links::VISIT_VISIBLE;
    let plain = READER
        .replace(" when visitVisible()", "")
        .replace("!visible || visitVisible()", "visible || !visible");
    for (source, asks) in [(READER, true), (plain.as_str(), false)] {
        let plan = contract::compile(source).unwrap();
        let archive = exact_core_link::archive_code(&plan);
        assert_eq!(archive.links(VISIT_VISIBLE), asks);
        let links = exact_core_link::emit_uikit(&plan, false, false, true, true).unwrap();
        assert_eq!(links.contains(VISIT_VISIBLE), asks);
        let android = exact_core_link::emit_android(&plan);
        assert_eq!(
            android.err().as_deref(),
            asks.then_some(Plan::VISIT_SPLIT_REMEDY)
        );
    }
}

/// Only the mounted page tells that it fills the screen, or that it hides its own pane.
#[test]
fn a_page_that_a_mounted_page_covers_at_launch_does_not_ask() {
    let full = READER.replace(
        "component Note:\n  view:\n    text \"Note\"",
        "component Note:\n  view:\n    column navigationPresentation=\"fullscreen\":\n      text \"Note\"",
    );
    let hidden = READER.replacen(
        "  view:\n    column:\n      input",
        "  view:\n    column navigationSplit=(draft == \"\" ? \"collapsed\" : \"\"):\n      input",
        1,
    );
    let item = "https://notes.example/item";
    for (source, width) in [(full, 500.), (hidden, 900.)] {
        assert_ne!(source, READER);
        let mut engine = open(&source, "/note", width);
        assert_eq!(asked(&mut engine), ["https://notes.example/feed"]);
        assert!(engine.cancelled_work().is_empty());
        assert_eq!(after(&mut engine, 2), [0, 2]);
        send(&mut engine, Event::Back);
        assert_eq!(asked(&mut engine), [item]);
        assert_eq!(after(&mut engine, 2), [2, 4]);
        press(&mut engine, "open");
        assert_eq!(after(&mut engine, 2), [2, 6]);
    }
}

/// The page below keeps its request and the time that its timer has waited.
#[test]
fn a_page_that_opens_as_a_sheet_leaves_the_page_below_alone() {
    let source = READER.replace(
        "component Note:\n  view:\n    text \"Note\"",
        "component Note:\n  view:\n    column navigationPresentation=\"modal\":\n      text \"Note\"",
    );
    assert_ne!(source, READER);
    let mut engine = open(&source, "/reader", 500.);
    assert_eq!(asked(&mut engine).len(), 2);
    send(&mut engine, Event::Clock { by_ms: Some(600.) });
    press(&mut engine, "open");
    assert_eq!(asked(&mut engine), [""; 0]);
    assert!(engine.cancelled_work().is_empty());
    send(&mut engine, Event::Clock { by_ms: Some(400.) });
    assert_eq!(after(&mut engine, 0), [1, 1]);
}

/// A hinge folds the first of three columns away only where it divides the outlet.
#[test]
fn a_hinge_beside_the_outlet_hides_no_column() {
    let page = "text \"Page\"";
    let source = format!(
        r#"
routes nav:
  library "/" split width=200 minWidth=700 Library:
    book "/book" split width=200 minWidth=700 Book:
      page "/page" Page
component App:
  view:
    main navigationKey=`${{top(nav).id}}` navigationBack="back" position="relative" margin-left=LEFT width=480 height="100%":
      outlet
component Library:
  view:
    column:
      Timer()
component Book:
  view:
    {page}
component Page:
  view:
    {page}
component Timer:
  state beats = 0
  action beat:
    beats = beats + 1
  task clock when visitVisible():
    every(1000, beat)
  view:
    text `${{beats}}` testId="seen"
"#
    );
    let empty = source.replace("700 Book:", "700 Book empty=Page:");
    for (app, url, left, beats) in [
        (&source, "/page", "260", "0"),
        (&source, "/page", "520", "2"),
        (&source, "/book", "260", "2"),
        (&empty, "/book", "260", "0"),
    ] {
        let mut engine = open(&app.replace("LEFT", left), url, 1000.);
        engine.set_fold_geometry(true, 490, 20);
        let shown = engine.column_rects()[0].visible;
        assert_eq!(shown, beats == "2", "{left}");
        send(&mut engine, Event::Clock { by_ms: Some(2000.) });
        let node = find_node(&mut engine, "seen");
        let Ok(Answered::Texts(text)) = engine.sync(Question::Text { node }) else {
            panic!("no timer")
        };
        assert_eq!(text.concat(), beats, "{left}");
    }
}

#[test]
fn a_timer_in_an_option_arm_of_a_page_runs() {
    let source = READER
        .replace(
            "  state draft = \"\"\n",
            "  state draft = \"\"\n  state pick: option<string> = some(\"a\")\n",
        )
        .replace(
            "      Timer(name=\"seen\", visible=true)\n",
            "      match pick:\n        some(x):\n          Timer(name=\"seen\", visible=true)\n        none:\n          text \"none\"\n",
        );
    assert_ne!(source, READER);
    let mut engine = open(&source, "/reader", 500.);
    assert_eq!(after(&mut engine, 2), [2, 2]);
    press(&mut engine, "open");
    assert_eq!(after(&mut engine, 2), [2, 4]);
}

#[test]
fn each_reader_runs_its_own_clock_until_popped() {
    let source = r#"
routes nav:
  home "/" Home:
    reader "/reader/:book: uint" Reader
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      outlet
component Home:
  view:
    text "Home"
component Reader(book: number):
  state seconds = 0
  action tick:
    seconds = seconds + book
  action next:
    nav = push(nav, "/reader/2")
  task clock when visitVisible():
    every(1000, tick)
  view:
    column:
      text `${seconds} s` testId=`book${book}`
      button "Next" press=next testId="next"
"#;
    let mut engine = open(source, "/reader/1", 500.);
    fn read(engine: &mut CoreEngine, seconds: f64, book: &str) -> String {
        send(
            engine,
            Event::Clock {
                by_ms: Some(seconds * 1000.),
            },
        );
        let node = find_node(engine, book);
        let Ok(Answered::Texts(text)) = engine.sync(Question::Text { node }) else {
            panic!("missing reading time")
        };
        text.concat()
    }
    assert_eq!(read(&mut engine, 0., "book1"), "0 s");
    assert_eq!(read(&mut engine, 3., "book1"), "3 s");
    press(&mut engine, "next");
    assert_eq!(read(&mut engine, 0., "book2"), "0 s");
    assert_eq!(read(&mut engine, 5., "book2"), "10 s");
    send(&mut engine, Event::Back);
    assert_eq!(read(&mut engine, 0., "book1"), "3 s");
    assert_eq!(read(&mut engine, 1., "book1"), "4 s");
    send(&mut engine, Event::Back);
    assert!(engine.armed_deadline().is_none());
}

#[test]
fn unread_timer_inputs_take_effect_on_the_press() {
    for (task, expected) in [
        ("when input == 2:\n    after(1000, tick)", 1100.),
        ("when true key=input:\n    after(1000, tick)", 1100.),
        ("when true key=input:\n    after(input * 1000, tick)", 2100.),
    ] {
        for child in [
            "  view:\n    column:\n      Timer()\ncomponent Timer:\n",
            "",
        ] {
            let source = format!(
                r#"
routes nav:
  reader "/" Reader
component App:
  view:
    main navigationKey=`${{top(nav).id}}`:
      outlet
component Reader:
{child}  state input = 1
  state ticks = 0
  action update:
    input = 2
  action tick:
    ticks = ticks + 1
  task clock {task}
  view:
    column:
      text `${{ticks}}`
      button "Update" press=update testId="update"
"#
            );
            let mut engine = open(&source, "/", 500.);
            send(&mut engine, Event::Clock { by_ms: Some(100.) });
            press(&mut engine, "update");
            assert_eq!(
                engine.armed_deadline().map(|d| d.time.at_ms),
                Some(expected),
                "{task} in {source}"
            );
        }
    }
}

#[test]
fn a_detached_child_does_not_start_its_providers_clock() {
    let source = r#"
routes nav:
  home "/" Home
  reader "/reader" Reader:
    note "/note" Note
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      outlet
component Home:
  view:
    text "Home"
component Reader:
  state seconds = 0
  action skip:
    nav = replace(nav, "/note")
  provide:
    elapsed = seconds
  action tick:
    seconds = seconds + 1
  task clock mount:
    every(1000, tick)
  view:
    button `${seconds}` press=skip testId="skip"
component Note:
  inject:
    elapsed: number
  view:
    text `${elapsed}` testId="note"
"#;
    let frame = source.replace(
        "  action tick:",
        "  view:
    Frame(skip=skip)
component Frame(skip: action):
  state seconds = 0
  action tick:",
    );
    for app in [source, &frame] {
        let mut engine = open(app, "/reader", 500.);
        assert!(engine.armed_deadline().is_some());
        press(&mut engine, "skip");
        find_node(&mut engine, "note");
        assert!(engine.armed_deadline().is_none(), "{app}");
    }
}

/// Each beat of a component's timer also counts in the root, which outlives the visit.
#[test]
fn the_timer_of_a_component_on_a_page_ends_with_the_visit() {
    let mut engine = open(
        r#"
routes nav:
  home "/" Home
  timed "/timed" Timed
component App:
  state all = 0
  action count:
    all = all + 1
  provide:
    count = count
  view:
    main:
      text `${all}` testId="all"
      outlet
component Home:
  action start:
    nav = push(nav, "/timed")
  view:
    button "Open" press=start testId="open"
component Timed:
  view:
    Clock()
component Clock:
  inject:
    count: action
  state beats = 0
  action beat:
    beats = beats + 1
    count()
  task clock mount:
    every(1000, beat)
  view:
    text `${beats}` testId="seen"
"#,
        "/",
        500.,
    );
    press(&mut engine, "open");
    assert_eq!(after(&mut engine, 2), [2, 2]);
    send(&mut engine, Event::Back);
    let by_ms = Some(5000.);
    send(&mut engine, Event::Clock { by_ms });
    // A new visit starts at zero, and the root has counted no beat in between.
    press(&mut engine, "open");
    assert_eq!(after(&mut engine, 1), [1, 3]);
}
