//! What the window is told about each `iframe` (LLP 1271.009). No WebView2 runs here.
#![cfg(feature = "web")]
mod support;
use exact_linux::{
    host::pages::{Ask, At, Forms, Told},
    Rect,
};
use exact_plan::EventKind::*;
use exact_windows::{
    frames::{
        holds::{Holds, Paused, Step, Turn},
        Content, Heard, Measured, Shown, Start,
    },
    Display, Held, Input,
};
use exact_windows_api::describe;
use exact_windows_app::Standard;
use std::{cell::RefCell, path::Path, rc::Rc, sync::Arc, time::Duration};
use support::*;

fn page() -> Display<Standard> {
    open("frame")
}

fn open(fixture: &str) -> Display<Standard> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let root = root.join(fixture);
    let source = std::fs::read_to_string(root.join("app.contract")).unwrap();
    let plan = contract::compile(&source).unwrap();
    launch(&root, describe(&root, false).unwrap(), plan, None, || {})
}

fn shown(display: &mut Display<Standard>, name: &str) -> Shown {
    let node = display.host.find(name).unwrap();
    let all: Arc<[Shown]> = display.frames();
    all.iter().find(|s| s.node == node).unwrap().clone()
}

fn html(shown: &Shown) -> &str {
    match &shown.content {
        Content::Html(html) => html,
        other => panic!("{other:?}"),
    }
}

fn measure(display: &mut Display<Standard>, shown: &Shown, height: f32) {
    let (document, width) = (shown.document, shown.width);
    let measured = Measured {
        document,
        width,
        height,
    };
    hear(display, Heard::Measured(measured));
}

fn hear(display: &mut Display<Standard>, heard: Heard) {
    let message = display.targets().heard(heard);
    display.deliver(message, |frame, _| Ok(frame)).unwrap();
}

const fn held(shift: bool) -> Held {
    Held {
        shift,
        ..Held::NONE
    }
}

fn says(display: &mut Display<Standard>, text: &str) -> bool {
    let watch = display.targets().watch();
    show(display);
    let tree = watch.tree();
    tree.items.iter().any(|e| e.name == text)
}

#[test]
fn seeded_a_frame_shows_its_document_where_the_page_puts_it() {
    let mut app = page();
    let terms = shown(&mut app, "terms");
    let [x, y, w, _] = bounds(&app, "terms");
    // The web view is inside the border.
    assert_eq!(
        (terms.area.x, terms.area.y, terms.area.w),
        (x + 1, y + 1, w - 2)
    );
    assert_eq!(terms.width, w as f32);
    let text = html(&terms);
    assert!(text.starts_with(
        "<!doctype html><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none';"
    ));
    assert!(text.contains("Terms of use"), "{text}");
    let note = shown(&mut app, "note");
    assert!(html(&note).ends_with("<p>First note"));

    // The scroll port cuts the frame. Moving it opens nothing again.
    send(&mut app, Input::Wheel(50, 50, 30.));
    let moved = shown(&mut app, "terms");
    assert_eq!(
        (moved.area.y, moved.document),
        (terms.area.y - 30, terms.document)
    );
    let bottom = moved.area.y + moved.area.h;
    assert_eq!(
        moved.clip,
        Rect {
            y: 0,
            h: bottom,
            ..moved.area
        }
    );
}

#[test]
fn seeded_load_runs_once_for_each_document() {
    let mut app = page();
    let terms = shown(&mut app, "terms");
    measure(&mut app, &terms, 384.);
    assert!(says(&mut app, "Terms are ready"));
    // Without a `height`, the frame takes that of its document inside the border.
    assert_eq!(bounds(&app, "terms")[3], 386);
    assert_eq!(shown(&mut app, "terms").document, terms.document);

    let note = shown(&mut app, "note");
    measure(&mut app, &note, 40.);
    measure(&mut app, &note, 50.);
    assert!(says(&mut app, "Notes 1"));
    assert_eq!(bounds(&app, "note")[3], 120);

    click(&mut app, "replace");
    let next = shown(&mut app, "note");
    assert_ne!(next.document, note.document);
    assert!(html(&next).ends_with("<p>Second note"));
    // The first document has gone, so what the window measured there says nothing.
    measure(&mut app, &note, 60.);
    assert!(says(&mut app, "Notes 1"));
    measure(&mut app, &next, 60.);
    assert!(says(&mut app, "Notes 2"));

    // A computed address opens nothing outside the app.
    click(&mut app, "spoil");
    assert_eq!(shown(&mut app, "note").content, Content::Nothing);
}

#[test]
fn a_frame_that_asks_for_the_height_of_its_document_gets_what_it_has_without_asking() {
    let document = r#"iframe "data:text/html,<p>Mail" sandbox="" width=300 max-height=240"#;
    let source = format!(
        "component App:\n  view:\n    column align-items=\"start\":\n      {document} testId=\"plain\"\n      {document} frame-sizing=\"content-height\" testId=\"asks\"\n"
    );
    let folder = tempfile::tempdir().unwrap();
    let app = describe(folder.path(), false).unwrap();
    let plan = contract::compile(&source).unwrap();
    let mut app = launch(folder.path(), app, plan, None, || {});
    for (height, shown) in [(60., 60), (180., 180), (480., 240)] {
        for name in ["plain", "asks"] {
            let frame = self::shown(&mut app, name);
            measure(&mut app, &frame, height);
            assert_eq!(bounds(&app, name)[2..], [300, shown], "{name} {height}");
        }
    }
}

#[test]
fn seeded_what_lies_over_a_frame_is_cut_out_of_it() {
    let mut app = page();
    let terms = shown(&mut app, "terms");
    measure(&mut app, &terms, 384.);
    let terms = shown(&mut app, "terms");
    let [x, y, w, h] = bounds(&app, "replace");
    let button = Rect { x, y, w, h }.intersect(terms.clip);
    assert!(
        !button.is_empty() && terms.covers.contains(&button),
        "{terms:?}"
    );
    let before = [terms.area.x, terms.area.y];
    assert!(!terms
        .covers
        .iter()
        .any(|r| r.contains(before[0], before[1])));

    click(&mut app, "ask-button");
    // Nobody can use the page behind a dialog. Its documents load all the same.
    let note = shown(&mut app, "note");
    assert!(shown(&mut app, "terms").area.is_empty() && note.area.is_empty());
    let placed = Shown {
        area: Rect {
            w: 300,
            ..note.area
        },
        ..note
    };
    measure(&mut app, &placed, 40.);
    click(&mut app, "yes");
    assert_eq!(shown(&mut app, "terms"), terms);
    assert!(says(&mut app, "Notes 1"));
}

#[test]
fn seeded_a_document_with_scripts_talks_with_the_app() {
    let mut app = open("talk");
    let talk = shown(&mut app, "talk");
    let text = html(&talk);
    assert!(text.contains("script-src 'unsafe-inline'") && text.contains("chrome.webview"));
    let still = shown(&mut app, "still");
    assert!(talk.scripts && !still.scripts);
    assert!(!html(&still).contains("script"));

    hear(&mut app, Heard::Said(talk.document, "ready".into()));
    assert!(says(&mut app, "Last: ready") && says(&mut app, "Heard 1"));
    click(&mut app, "greet");
    let post = |document, text: &str| (document, Ask::Post(text.into()));
    assert_eq!(app.asks(), [post(talk.document, "hello")]);
    assert!(app.asks().is_empty());

    // What one action posts goes to the document that it opens. One without scripts hears nothing.
    let first = shown(&mut app, "note").document;
    click(&mut app, "replace");
    let posts = app.asks();
    let second = shown(&mut app, "note").document;
    assert_ne!(first, second);
    assert_eq!(posts, [post(second, "one"), post(second, "two")]);
    hear(&mut app, Heard::Said(first, "late".into()));
    assert!(says(&mut app, "Heard 1"));
    hear(&mut app, Heard::Said(second, "new".into()));
    assert!(says(&mut app, "Last: new"));
    click(&mut app, "spoil");
    let spoiled = shown(&mut app, "note");
    assert!(spoiled.content == Content::Nothing && !spoiled.scripts);
    assert!(app.asks().is_empty());

    hear(&mut app, Heard::Closed(talk.document));
    assert!(says(&mut app, "Ended 1"));
}

#[test]
fn seeded_the_app_loads_a_page_again_and_moves_it() {
    let mut app = open("pages");
    let page = shown(&mut app, "page");
    assert_eq!(page.content, Content::Web("https://pages.test/one".into()));
    assert!(page.scripts);
    hear(&mut app, Heard::Loaded(page.document));
    assert!(says(&mut app, "Loaded 1"));

    // The browser knows where the person has gone since, so the window reloads the page.
    click(&mut app, "again");
    click(&mut app, "fresh");
    let ask = |whole| (page.document, Ask::Reload { whole });
    assert_eq!(app.asks(), [ask(false), ask(true)]);
    assert_eq!(shown(&mut app, "page"), page);
    hear(&mut app, Heard::Loaded(page.document));
    assert!(says(&mut app, "Loaded 2"));

    // Only the web page moves, and only to an address of the web.
    for name in ["go", "far", "halt"] {
        click(&mut app, name);
    }
    let to = Ask::Navigate("https://pages.test/two".into());
    let moves = [to, Ask::Refused, Ask::Traverse(-2), Ask::Stop];
    let moves = moves.map(|ask| (page.document, ask));
    assert_eq!(app.asks(), moves);
    assert_eq!(shown(&mut app, "page"), page);

    click(&mut app, "second");
    let next = shown(&mut app, "page");
    assert_ne!(next.document, page.document);
    hear(&mut app, Heard::Loaded(page.document));
    assert!(says(&mut app, "Loaded 2"));

    // A document of the app opens anew.
    let note = shown(&mut app, "note");
    measure(&mut app, &note, 40.);
    assert!(says(&mut app, "Notes 1"));
    click(&mut app, "renote");
    assert!(app.asks().is_empty());
    let again = shown(&mut app, "note");
    assert!(again.document != note.document && again.content == note.content);
    measure(&mut app, &again, 40.);
    assert!(says(&mut app, "Notes 2"));
}

#[test]
fn seeded_tab_goes_through_the_documents_of_a_page() {
    const TAB: Input = Input::Stroke("Tab", held(false), false);
    const BACK: Input = Input::Stroke("Tab", held(true), false);
    let mut app = open("tab");
    let turn = |app: &mut Display<Standard>, name: &str| {
        let entry = shown(app, name).entry?;
        Some((entry.turn, entry.at))
    };
    let focus = |app: &Display<Standard>, name: &str| app.host.focus() == app.host.find(name);
    let links = shown(&mut app, "links").document;
    let empty = shown(&mut app, "empty").document;
    let left = |document, back| Heard::Left { document, back };
    send(&mut app, TAB);
    assert!(focus(&app, "before") && turn(&mut app, "links").is_none());
    send(&mut app, TAB);
    assert_eq!(turn(&mut app, "links"), Some((1, At::Start)));
    hear(&mut app, Heard::Entered(links));
    hear(&mut app, left(links, false));
    assert_eq!(turn(&mut app, "links"), None);
    assert_eq!(turn(&mut app, "empty"), Some((2, At::Start)));
    hear(&mut app, left(empty, false));
    assert!(focus(&app, "after"));
    send(&mut app, BACK);
    assert_eq!(turn(&mut app, "empty"), Some((3, At::End)));
    hear(&mut app, left(empty, true));
    hear(&mut app, left(links, true));
    assert!(focus(&app, "before"));

    // Tab has left the document, and the person has already pressed something else.
    hear(&mut app, Heard::Entered(links));
    click(&mut app, "after");
    hear(&mut app, left(links, false));
    assert!(focus(&app, "after"));

    // A click gives a document the keyboard. A dialog takes it and gives it back.
    hear(&mut app, Heard::Entered(links));
    assert_eq!(turn(&mut app, "links"), Some((4, At::End)));
    assert_eq!(app.host.page_chords(), ["F8", "Control+K"]);
    send(&mut app, Input::Stroke("F8", held(false), false));
    assert!(focus(&app, "yes") && turn(&mut app, "links").is_none());
    // Tab stays in the dialog.
    send(&mut app, TAB);
    assert!(focus(&app, "yes"));
    send(&mut app, Input::Stroke("Enter", held(false), false));
    assert_eq!(turn(&mut app, "links"), Some((5, At::Last)));

    // The one stop of a page: the page has the keyboard until the next Tab.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tab");
    let source = r#"component App:
  view:
    column:
      iframe src="pages/links.html" sandbox="" width=300 height=60 testId="links"
      iframe src="pages/empty.html" sandbox="" tabindex=-1 width=300 height=60
      box inert=true:
        iframe src="pages/empty.html" sandbox="" width=300 height=60
"#;
    let plan = contract::compile(source).unwrap();
    let mut app = launch(&root, describe(&root, false).unwrap(), plan, None, || {});
    let links = shown(&mut app, "links").document;
    send(&mut app, TAB);
    hear(&mut app, left(links, false));
    assert_eq!(turn(&mut app, "links"), Some((1, At::Start)));
    send(&mut app, TAB);
    assert_eq!(turn(&mut app, "links"), Some((2, At::Start)));
}

#[test]
fn seeded_tab_out_of_a_document_opens_the_hint_of_the_next_button() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tab");
    let source = r#"component App:
  view:
    column:
      button "Before" testId="before"
      iframe src="pages/links.html" sandbox="" width=300 height=60 testId="links"
      button "After" interestfor="tip" testId="after"
      text "Comes after" id="tip" popover="hint"
"#;
    let plan = contract::compile(source).unwrap();
    let mut app = launch(&root, describe(&root, false).unwrap(), plan, None, || {});
    let document = shown(&mut app, "links").document;
    // No key comes before this Tab.
    click(&mut app, "before");
    hear(&mut app, Heard::Entered(document));
    assert!(app.hint(Duration::ZERO, true, true).is_none());
    let left = Heard::Left {
        document,
        back: false,
    };
    hear(&mut app, left);
    assert!(app.host.focus() == app.host.find("after"));
    assert!(app.hint(Duration::ZERO, true, true).is_none());
    let hint = app.hint(Duration::from_millis(500), true, true);
    assert_eq!(hint.unwrap().text, "Comes after");
}

#[test]
fn seeded_the_app_hears_what_a_web_page_does() {
    let mut app = open("browse");
    let page = shown(&mut app, "page");
    assert!(page.listens && !shown(&mut app, "quiet").listens);
    let told = |event, title: &str| Told {
        event,
        url: "https://pages.test/two".into(),
        title: title.into(),
        back: true,
        forward: false,
        loading: true,
        destination: String::new(),
        error: "",
        message: String::new(),
    };
    let tell = |app: &mut Display<Standard>, all: Vec<Told>| {
        let targets = app.targets();
        let sent = all
            .into_iter()
            .filter_map(|told| targets.told(page.document, None, told));
        let mut sent: Vec<_> = sent.collect();
        // One message is enough for all of them.
        assert_eq!(sent.len(), 1);
        let message = sent.pop().unwrap();
        app.deliver(message, |frame, _| Ok(frame)).unwrap();
    };
    let link = Told {
        destination: "https://pages.test/one".into(),
        ..told(Navigate, "Last")
    };
    // Of changes in a row that the app has not read, the last one counts.
    tell(
        &mut app,
        vec![
            told(Currententrychange, "First"),
            told(Currententrychange, "Last"),
            told(Navigatesuccess, "Last"),
            link,
        ],
    );
    assert!(says(&mut app, "Trail +, 1 arrived"));
    assert!(says(
        &mut app,
        r#"At https://pages.test/two "Last" back true forward false loading true"#
    ));
    let link = "Link https://pages.test/one from https://pages.test/two";
    assert!(says(&mut app, link));
    let broken = Told {
        error: "NetworkError",
        message: "HTTP 404".into(),
        back: false,
        forward: true,
        loading: false,
        ..told(Navigateerror, "")
    };
    tell(&mut app, vec![broken]);
    assert!(says(&mut app, "Problem NetworkError: HTTP 404, back false"));
    assert!(says(
        &mut app,
        r#"At https://pages.test/two "" back false forward true loading false"#
    ));

    // The queue was full, so the message for this report is lost. Any other one is as good.
    drop(
        app.targets()
            .told(page.document, None, told(Navigatesuccess, "")),
    );
    show(&mut app);
    assert!(says(&mut app, "Trail +, 2 arrived"));

    // An action has named another page. What the last one did since says nothing.
    let leaves = Told {
        destination: "https://pages.test/leave".into(),
        ..told(Navigate, "")
    };
    tell(&mut app, vec![leaves, told(Navigatesuccess, "")]);
    assert!(says(&mut app, "2 links"));
    let next = shown(&mut app, "page");
    assert_ne!(next.document, page.document);
    tell(&mut app, vec![told(Navigatesuccess, "")]);
    assert!(says(&mut app, "Trail +, 2 arrived"));

    // An address that no web page has goes to the window, which says so in its turn.
    click(&mut app, "refuse");
    assert_eq!(app.asks(), [(next.document, Ask::Refused)]);
}

/// The report of a link of a document.
fn pressed(destination: &str) -> Told {
    Told {
        event: Navigate,
        url: "about:blank".into(),
        title: String::new(),
        back: false,
        forward: false,
        loading: false,
        destination: destination.into(),
        error: "",
        message: String::new(),
    }
}

#[test]
fn only_an_opted_in_document_reports_automatic_navigation() {
    let source = r#"component App
  state count = 0
  state last = ""
  action went(e: FrameNavigation)
    preventDefault()
    count = count + 1
    last = `${e.navigationType} ${e.destination}`
  action again
    reload("mail")
  view
    column
      text `Heard ${count} ${last}`
      button "Again" press=again testId="again"
      iframe id="mail" "data:text/html,<script>onload=()=>setTimeout(()=>location='https://pages.test/script')</script><form action='https://pages.test/send'><button name='q' value='secret'>Send</button></form><a href='https://pages.test/link'>Go</a>" sandbox="allow-scripts" navigate=went -exact-navigation="all" height=140 testId="script"
      iframe "data:text/html,<meta http-equiv='refresh' content='0;url=https://pages.test/refresh'>" sandbox="" navigate=went -exact-navigation="all" height=50 testId="refresh"
      iframe "data:text/html,Mail" sandbox="allow-scripts" navigate=went height=50 testId="plain"
"#;
    let mut app = support::open(source);
    let script = shown(&mut app, "script");
    let refresh = shown(&mut app, "refresh");
    let plain = shown(&mut app, "plain");
    assert!(script.asks && refresh.asks && !plain.asks);
    assert!(html(&script).contains("HTMLFormElement.prototype.submit"));
    assert!(!html(&plain).contains("HTMLFormElement.prototype.submit"));
    let forms = Forms::new();
    assert_eq!(
        forms.navigation("https://pages.test/quiet".into(), false, plain.asks),
        None
    );
    for (index, (frame, kind, path)) in [
        (&script, "automatic", "script"),
        (&refresh, "automatic", "refresh"),
        (&script, "form", "send"),
        (&script, "push", "link"),
    ]
    .into_iter()
    .enumerate()
    {
        let url = format!("https://pages.test/{path}");
        let to = if kind == "form" {
            format!("form\n{url}")
        } else {
            forms
                .navigation(url.clone(), kind == "push", frame.asks)
                .unwrap()
        };
        let told = pressed(&to);
        assert_eq!(told.pressed(), kind != "automatic");
        let message = app.targets().told(frame.document, None, told).unwrap();
        app.deliver(message, |frame, _| Ok(frame)).unwrap();
        assert!(says(&mut app, &format!("Heard {} {kind} {url}", index + 1)));
    }
    assert_eq!(shown(&mut app, "script").document, script.document);
    click(&mut app, "again");
    assert!(app.asks().is_empty());
    let next = shown(&mut app, "script");
    assert!(next.document != script.document && next.asks);
}

#[test]
fn seeded_the_app_takes_the_links_of_a_document() {
    let mut app = open("mail");
    let opened = Rc::new(RefCell::new(Vec::new()));
    let browser = opened.clone();
    let targets = app.targets();
    (app.host).on_browse(move |url| {
        let opened = (url.to_owned(), targets.told_press());
        browser.borrow_mut().push(opened);
    });
    let mail = shown(&mut app, "mail");
    assert!(mail.listens && !shown(&mut app, "quiet").listens);
    let tell = |app: &mut Display<Standard>, link| {
        let message = app.targets().told(mail.document, Some(7), pressed(link));
        app.deliver(message.unwrap(), |frame, _| Ok(frame)).unwrap();
    };
    tell(&mut app, "https://pages.test/two");
    assert!(says(
        &mut app,
        "Link 1 push https://pages.test/two from about:blank"
    ));
    tell(&mut app, "form\nhttps://pages.test/two?list=1");
    assert!(says(
        &mut app,
        "Link 2 form https://pages.test/two?list=1 from about:blank"
    ));
    // The document stays where it is, and the action chooses which links to open. No link of the
    // document has this one, so the test of the real window opens no browser.
    assert_eq!(shown(&mut app, "mail"), mail);
    assert!(opened.take().is_empty());
    // The window opens a link only with the press of its own report, whichever message brings it.
    drop((app.targets()).told(mail.document, Some(8), pressed("https://pages.test/two")));
    assert!((app.targets())
        .told(mail.document, Some(9), pressed("https://pages.test/open"))
        .is_none());
    show(&mut app);
    assert_eq!(
        opened.take(),
        [("https://pages.test/open".to_owned(), Some(9))]
    );
    assert_eq!(app.targets().told_press(), None);

    // A link of a document that the page has replaced says nothing.
    click(&mut app, "next");
    let next = shown(&mut app, "mail");
    assert!(next.listens && next.document != mail.document);
    tell(&mut app, "https://pages.test/late");
    assert!(says(
        &mut app,
        "Link 4 push https://pages.test/open from about:blank"
    ));
}

#[test]
fn seeded_an_app_decides_about_each_step_that_a_page_starts() {
    let link = Start {
        to: "https://pages.test/two",
        app: None,
        stays: false,
        redirected: false,
        pressed: true,
    };
    assert_eq!(link.asks(), Some("push"));
    let script = Start {
        pressed: false,
        ..link
    };
    assert_eq!(script.asks(), Some("automatic"));
    // WebView2 says of a page that the app asks for that the person started it.
    for (to, app) in [
        ("https://pages.test/two", "https://pages.test/two"),
        ("https://pages.test/", "https://PAGES.test"),
        ("about:blank", "about:blank"),
    ] {
        let app = Some(app);
        let start = Start { to, app, ..link };
        assert!(start.ours() && start.asks().is_none(), "{to}");
    }
    // The page can start one of its own before that of the app starts.
    let app = Some("https://pages.test/one");
    assert_eq!(Start { app, ..script }.asks(), Some("automatic"));
    let sent = Start {
        app: Some(link.to),
        redirected: true,
        ..link
    };
    assert_eq!(sent.asks(), Some("redirect"));
    // The app has allowed what the history holds.
    let stays = Start {
        stays: true,
        ..link
    };
    assert_eq!(stays.asks(), None);
    // The page loads again before the page of the app starts, which still needs no answer.
    let app = Some("https://pages.test/one");
    let again = Start { app, ..stays };
    assert!(again.asks().is_none() && !again.ours());
    let to = "https://pages.test/one";
    assert_eq!(Start { to, app, ..link }.asks(), None);
    // An address that no server has is not that of the app.
    let to = "https://person@pages.test/one";
    assert_eq!(
        Start {
            to,
            app: Some(to),
            ..link
        }
        .asks(),
        Some("push")
    );
}

#[test]
fn seeded_the_app_answers_each_step_of_a_web_page_once() {
    let mut app = open("decide");
    let opened = Rc::new(RefCell::new(Vec::new()));
    let browser = opened.clone();
    (app.host).on_browse(move |url| browser.borrow_mut().push(url.to_owned()));
    let page = shown(&mut app, "page");
    assert!(page.listens && page.asks);
    let tell = |app: &mut Display<Standard>, step: &str| {
        let told = Told {
            url: "https://pages.test/ways".into(),
            ..pressed(step)
        };
        if let Some(message) = app.targets().told(page.document, Some(7), told) {
            app.deliver(message, |frame, _| Ok(frame)).unwrap();
        }
    };
    let steps = [
        "push\nhttps://pages.test/two",
        "automatic\nhttps://pages.test/two",
        "redirect\nhttps://pages.test/two",
    ];
    for (count, step) in (1..).zip(steps) {
        tell(&mut app, step);
        let step = step.replace('\n', " ");
        assert!(says(
            &mut app,
            &format!("Asked {count} {step} from https://pages.test/ways")
        ));
        assert!(app.asks().is_empty());
    }
    tell(&mut app, "push\nhttps://pages.test/two?allow");
    let goes = Ask::Navigate("https://pages.test/two?allow".into());
    assert_eq!(app.asks(), [(page.document, goes)]);
    assert!(app.asks().is_empty());
    assert_eq!(shown(&mut app, "page").document, page.document);

    // Only a press lets the action open the browser.
    for step in ["automatic", "redirect", "push"] {
        assert!(opened.borrow().is_empty(), "{step}");
        tell(&mut app, &format!("{step}\nhttps://pages.test/open"));
    }
    assert_eq!(opened.take(), ["https://pages.test/open"]);

    // Of the steps that a page starts by itself, the app gets the last one that it has not read.
    let (targets, script) = (app.targets(), |step: &str| Told {
        url: "https://pages.test/ways".into(),
        ..pressed(step)
    });
    let first = targets.told(
        page.document,
        None,
        script("automatic\nhttps://pages.test/a"),
    );
    let next = targets.told(
        page.document,
        None,
        script("automatic\nhttps://pages.test/b"),
    );
    assert!(next.is_none());
    app.deliver(first.unwrap(), |frame, _| Ok(frame)).unwrap();
    let last = "Asked 8 automatic https://pages.test/b from https://pages.test/ways";
    assert!(says(&mut app, last));

    // The action removes the page, so its answer goes nowhere, and a late report says nothing.
    tell(&mut app, "push\nhttps://pages.test/two?leave");
    assert!(app.frames().is_empty() && app.asks().is_empty());
    tell(&mut app, "push\nhttps://pages.test/two?allow");
    assert!(app.asks().is_empty());
}

#[test]
fn seeded_a_step_waits_with_its_request_until_the_action_has_run() {
    let paused = |request: &str, frame: &str| {
        let event = format!(r#"{{"requestId":"{request}","frameId":"{frame}","request":{{}}}}"#);
        Paused::read(&event).unwrap()
    };
    let step = |to: &str| Step {
        kind: "push",
        to: format!("https://pages.test/{to}"),
        navigation: 7,
    };
    let mut holds = Holds::default();
    // Without its frame nothing tells the page from a frame in it, so no page loads.
    assert!(!holds.knows("") && Paused::read("{}").is_none());
    let tree = r#"{"frameTree":{"frame":{"id":"page"},"childFrames":[{"frame":{"id":"inner"}}]}}"#;
    assert!(holds.knows(tree));
    let asks = |holds: &mut Holds, to: &str, request: &str| {
        assert!(holds.starts(Some(step(to)), false));
        assert_eq!(holds.paused(&paused("0", "inner")), Turn::Goes);
        assert_eq!(holds.paused(&paused(request, "page")), Turn::Asks(step(to)));
        holds.hold(step(to), Some(request.into()))
    };
    let first = asks(&mut holds, "one", "a");
    // An answer counts once, for its own step.
    assert_eq!(holds.answered(first + 1, true), None);
    assert_eq!(holds.answered(first, true).unwrap().request.unwrap(), "a");
    assert_eq!(holds.answered(first, true), None);
    // The browser can start an allowed request over, but no refused one.
    assert_eq!(holds.paused(&paused("b", "page")), Turn::Goes);
    let second = asks(&mut holds, "two", "c");
    assert!(holds.answered(second, false).is_some());
    assert_eq!(holds.paused(&paused("d", "page")), Turn::Stops);
    // A command of the app takes the place of the step, whose request can still be on its way.
    let third = asks(&mut holds, "two", "e");
    assert_eq!(holds.drops().as_deref(), Some("e"));
    assert_eq!(holds.answered(third, true), None);
    assert!(holds.starts(Some(step("two")), false));
    assert_eq!(holds.drops(), None);
    assert_eq!(holds.paused(&paused("f", "page")), Turn::Stops);
    // The page of the app loads without asking, also when another command follows.
    assert!(holds.starts(None, false));
    assert_eq!(holds.drops(), None);
    assert_eq!(holds.paused(&paused("g", "page")), Turn::Goes);

    // A page that is loaded ahead opens without a request, so only a form can wait beside one.
    holds.preloads();
    assert!(!holds.starts(Some(step("ahead")), false));
    assert_eq!(holds.paused(&paused("h", "page")), Turn::Stops);
    assert!(holds.starts(Some(step("send")), true));
    assert_eq!(holds.paused(&paused("i", "page")), Turn::Asks(step("send")));
    assert!(holds.starts(None, false));
    holds.arrives();
    assert!(holds.starts(Some(step("one")), false));
}

#[test]
fn seeded_the_last_request_of_a_page_belongs_to_its_last_step() {
    let paused = |request: &str| {
        let event = format!(r#"{{"requestId":"{request}","frameId":"page"}}"#);
        Paused::read(&event).unwrap()
    };
    let step = |to: &str| Step {
        kind: "push",
        to: format!("https://pages.test/{to}"),
        navigation: 7,
    };
    let mut holds = Holds::default();
    assert!(holds.knows(r#"{"frameTree":{"frame":{"id":"page"}}}"#));
    // The page starts another step before the request of the first one pauses.
    assert!(holds.starts(Some(step("one")), false));
    assert!(holds.starts(Some(step("two")), false));
    assert_eq!(holds.paused(&paused("first")), Turn::Asks(step("two")));
    let number = holds.hold(step("two"), Some("first".into()));
    holds.starts_here();
    // The app is asked once, and its yes lets the request go that the browser still has.
    assert_eq!(holds.paused(&paused("second")), Turn::Waits);
    let held = holds.answered(number, true).unwrap();
    assert_eq!(
        (held.step, held.request.as_deref()),
        (step("two"), Some("second"))
    );
    // A refusal is for the later request too.
    assert!(holds.starts(Some(step("three")), false));
    assert_eq!(holds.paused(&paused("third")), Turn::Asks(step("three")));
    let number = holds.hold(step("three"), Some("third".into()));
    assert!(holds.answered(number, false).is_some());
    assert_eq!(holds.paused(&paused("fourth")), Turn::Stops);
    // To go to a place in the page does not free the step before it. A reload there needs no answer.
    assert!(holds.starts(Some(step("four")), false));
    holds.starts_here();
    assert_eq!(holds.paused(&paused("a")), Turn::Asks(step("four")));
    holds.starts_here();
    assert_eq!(holds.paused(&paused("b")), Turn::Goes);
    assert!(holds.starts(Some(step("window")), false));
    assert_eq!(holds.paused(&paused("c")), Turn::Asks(step("window")));
    // A step that was refused as it came gets no request.
    let number = holds.hold(step("window"), None);
    assert_eq!(holds.paused(&paused("fifth")), Turn::Stops);
    assert_eq!(holds.answered(number, true).unwrap().request, None);
    // A step that starts takes the place of one that waits, also before its own request pauses.
    assert!(holds.starts(Some(step("five")), false));
    assert_eq!(holds.paused(&paused("d")), Turn::Asks(step("five")));
    let number = holds.hold(step("five"), Some("d".into()));
    assert!(holds.starts(Some(step("six")), false));
    assert_eq!(holds.answered(number, true), None);
    assert_eq!(holds.paused(&paused("e")), Turn::Asks(step("six")));
}

#[test]
fn seeded_the_action_answers_the_step_that_waits() {
    let mut app = open("wait");
    let page = shown(&mut app, "page");
    assert!(page.listens && page.asks && page.waits);
    let ask = |app: &mut Display<Standard>, step: &str, number: u64| {
        let told = pressed(&format!("push\nhttps://pages.test/{step}"));
        let message = app.targets().asked(page.document, None, told, Some(number));
        app.deliver(message.unwrap(), |frame, _| Ok(frame)).unwrap();
    };
    let answer = |number, goes| (page.document, Ask::Answer(number, goes));
    ask(&mut app, "two", 1);
    assert_eq!(app.asks(), [answer(1, false)]);
    let allow = app.host.find("allow").unwrap();
    app.host.press(allow).unwrap();
    ask(&mut app, "two", 2);
    assert_eq!(app.asks(), [answer(2, true)]);
    assert!(app.asks().is_empty());
    // The action loads another page in place of the step.
    ask(&mut app, "two?again", 3);
    let again = Ask::Reload { whole: false };
    assert_eq!(app.asks(), [answer(3, false), (page.document, again)]);

    // Of the steps that the app has not read, only the last one can go on.
    let targets = app.targets();
    let told = || pressed("push\nhttps://pages.test/two");
    let first = targets.asked(page.document, None, told(), Some(4)).unwrap();
    assert!(targets
        .asked(page.document, None, told(), Some(5))
        .is_none());
    app.deliver(first, |frame, _| Ok(frame)).unwrap();
    assert_eq!(app.asks(), [answer(5, true)]);
}

#[test]
fn seeded_the_app_takes_the_links_and_the_messages_of_a_document_with_scripts() {
    let mut app = open("chapter");
    let opened = Rc::new(RefCell::new(Vec::new()));
    let browser = opened.clone();
    let targets = app.targets();
    (app.host).on_browse(move |url| {
        let opened = (url.to_owned(), targets.told_press());
        browser.borrow_mut().push(opened);
    });
    let chapter = shown(&mut app, "chapter");
    assert!(chapter.listens && chapter.scripts);
    hear(&mut app, Heard::Said(chapter.document, "turned".into()));
    assert!(says(&mut app, "Said turned"));
    let link = pressed("https://pages.test/open");
    let message = app.targets().told(chapter.document, Some(7), link);
    app.deliver(message.unwrap(), |frame, _| Ok(frame)).unwrap();
    assert!(says(
        &mut app,
        "Link 1 push https://pages.test/open from about:blank"
    ));
    assert_eq!(
        opened.take(),
        [("https://pages.test/open".to_owned(), Some(7))]
    );
    // The scripts go on in the same document.
    assert_eq!(shown(&mut app, "chapter"), chapter);

    // A document without a `message` handler hears the app and reports its links too.
    let notes = shown(&mut app, "notes");
    assert!(notes.listens && notes.scripts);
    assert_eq!(app.asks(), [(notes.document, Ask::Post("Noted".into()))]);
    let link = pressed("https://pages.test/two?notes");
    let message = app.targets().told(notes.document, Some(8), link);
    app.deliver(message.unwrap(), |frame, _| Ok(frame)).unwrap();
    assert!(says(
        &mut app,
        "Link 2 push https://pages.test/two?notes from about:blank"
    ));
}

#[test]
fn seeded_a_frame_can_come_before_an_earlier_button() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tab");
    let source = r#"component App:
  view:
    column:
      button "Before" testId="before"
      iframe src="pages/links.html" sandbox="" tabindex=1 width=300 height=60 border="1px solid black" testId="links"
      iframe src="pages/empty.html" sandbox="" tabindex=0 width=300 height=0 border="1px solid black" testId="hidden"
      button "After" testId="after" tabindex=2
"#;
    let plan = contract::compile(source).unwrap();
    let mut app = launch(&root, describe(&root, false).unwrap(), plan, None, || {});
    let links = shown(&mut app, "links").document;
    assert!(shown(&mut app, "hidden").area.is_empty());
    for (back, at, next) in [(false, At::Start, "after"), (true, At::End, "before")] {
        send(&mut app, Input::Stroke("Tab", held(back), false));
        assert_eq!(shown(&mut app, "links").entry.unwrap().at, at);
        hear(
            &mut app,
            Heard::Left {
                document: links,
                back,
            },
        );
        assert_eq!(app.host.focus(), app.host.find(next));
    }
}

#[test]
fn seeded_a_dialog_opens_at_a_frame_only_when_its_document_has_room() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tab");
    for (height, first) in [(60, "frame"), (0, "after")] {
        let source = format!(
            r#"component App:
  view:
    column:
      button "Ask" testId="open" commandfor="ask" command="show-modal"
      dialog id="ask" aria-label="Ask":
        iframe src="pages/links.html" sandbox="" tabindex=0 width=300 height={height} border="1px solid black" testId="frame"
        button "After" testId="after"
"#
        );
        let plan = contract::compile(&source).unwrap();
        let mut app = launch(&root, describe(&root, false).unwrap(), plan, None, || {});
        click(&mut app, "open");
        assert_eq!(app.host.focus(), app.host.find(first), "{height}");
    }
}
