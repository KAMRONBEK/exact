//! An app that chooses the uniform renderer, in its window (LLP 1172.023.007 D11).
use super::*;
use std::io::{Read as _, Write as _};

/// A place in a window of 320 by 240 points, and its blue, green and red.
type Point = ((usize, usize), [u8; 3]);

fn snapshot(window: &Control) -> Picture {
    let out = tempfile::tempdir().unwrap();
    let png = out.path().join("page.png");
    let reply = window.send(&json!({"op": "snapshot", "path": png}).to_string());
    assert_eq!(reply["ok"], true);
    Picture::read(&png)
}

fn assert_shows(window: &Control, what: &str, at: &[Point]) {
    let shown = || {
        let picture = snapshot(window);
        // The screen's profile moves a colour a little.
        let full = |channel: u8| if channel > 127 { 255 } else { 0 };
        let scale = picture.width / 320;
        assert_eq!((picture.width, picture.height), (320 * scale, 240 * scale));
        let points = at
            .iter()
            .map(|((x, y), _)| picture.pixel(x * scale, y * scale).map(full));
        points.collect::<Vec<_>>()
    };
    let wanted: Vec<_> = at.iter().map(|(_, colour)| *colour).collect();
    let asked = Instant::now();
    // The GPU draws a page after the reply to what changed it.
    while shown() != wanted && asked.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(shown(), wanted, "{what}");
}

#[test]
#[ignore = "drives a hidden development window through its control socket"]
fn the_uniform_renderer_draws_every_box_that_moves() {
    let app = tempfile::tempdir().unwrap();
    let id = json!({"id": "com.example.moves", "name": "Moves"});
    let manifest = json!({"name": "Moves", "app": id, "renderer": "uniform"});
    std::fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    // The scroller moves too, and most of what is in it is far from the window at first.
    let page = r##"component Moves:
  view:
    column width="100%" height="100%" background-color="#ffffff":
      scroll testId="pane" width=100 height=200 translate="20px 0" background-color="#ff0000":
        box height=50 flex-shrink=0
        for i in range(40) key=i:
          box width=40 height=40 flex-shrink=0 rotate="90deg" background-color=(i == 39 ? "#00ff00" : "#0000ff")
"##;
    std::fs::write(app.path().join("app.contract"), page).unwrap();
    let cache = workspace_root().join("target/macos-drawn");
    let host = exact_macos::build::build_or_stamp_dev_host(app.path(), &cache).unwrap();
    let window = Control::start(&host.executable, &["--exact-appearance", "light"]);
    window.send(r#"{"op":"resize","width":320,"height":240}"#);
    let (red, green, blue) = ([0, 0, 255], [0, 255, 0], [255, 0, 0]);
    let around = [((10, 100), [255; 3]), ((110, 100), red), ((40, 20), red)];
    let at_first = [&around[..], &[((40, 70), blue), ((40, 180), blue)]].concat();
    assert_shows(&window, "at first", &at_first);
    window.send(r#"{"op":"scroll","testId":"pane","offset":1450}"#);
    let at_end = [&around[..2], &[((40, 140), blue), ((40, 180), green)]].concat();
    assert_shows(&window, "at the end", &at_end);
}

#[test]
#[ignore = "drives a hidden development window through its control socket"]
fn the_uniform_renderer_draws_the_page_beneath_its_views() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/control/uniform");
    let cache = workspace_root().join("target/macos-drawn");
    let host = exact_macos::build::build_or_stamp_dev_host(&app, &cache).unwrap();
    for (scheme, paper) in [("light", 255), ("dark", 0)] {
        let window = Control::start(&host.executable, &["--exact-appearance", scheme]);
        window.send(r#"{"op":"resize","width":320,"height":240}"#);
        let (paper, ink) = ([paper; 3], [255 - paper; 3]);
        let shows =
            |what: &str, at: &[Point]| assert_shows(&window, &format!("{scheme}, {what}"), at);
        // The middle of the card, a corner that its clip cuts, the rows, beside them all, a
        // gradient, a picture and a tinted one, the second item of a loop in a drawing, in a colour of
        // the system's, two letters of the platform's fonts, where a box moves to and from, and a part that
        // is always dark: its ground, a text and a border in it, and a light part in that. The last ones are
        // over the scroller: a box, and a panel with a scroller, a text field and a box over both. A symbol
        // is between them. After them, what is in a box with a material, and over it.
        // Then a box over a symbol, a scroller over that box, a box over a symbol in the scroller, a box over
        // both, and a symbol in it.
        let (red, green, blue) = ([0, 0, 255], [0, 255, 0], [255, 0, 0]);
        let page = |card, row| {
            let points = [
                (50, 40),
                (3, 3),
                (50, 130),
                (200, 40),
                (260, 20),
                (260, 80),
                (300, 80),
                (300, 140),
                (250, 140),
                (260, 190),
                (150, 200),
                (150, 150),
                (145, 25),
                (115, 25),
                (114, 60),
                (130, 100),
                (80, 100),
                (175, 25),
                (175, 90),
                (220, 90),
                (175, 115),
                (175, 150),
                (212, 150),
                (170, 195),
                (190, 190),
                (200, 210),
                (208, 215),
                (220, 195),
            ];
            let colours = [
                card,
                paper,
                row,
                paper,
                blue,
                [255, 0, 255],
                blue,
                [0, 255, 255],
                red,
                green,
                blue,
                paper,
                green,
                [255; 3],
                [0, 255, 255],
                [0; 3],
                green,
                green,
                green,
                paper,
                blue,
                green,
                blue,
                red,
                blue,
                red,
                blue,
                green,
            ];
            points.into_iter().zip(colours).collect::<Vec<_>>()
        };
        shows("at launch", &page(ink, red));
        // A colour of the system's is AppKit's. `windowBackgroundColor` is a dark grey where UIKit's is black.
        let picture = snapshot(&window);
        let scale = picture.width / 320;
        let own = picture.pixel(130 * scale, 130 * scale);
        assert!(own.iter().all(|part| (20..45).contains(part)), "{own:?}");
        window.send(r#"{"op":"scroll","testId":"rows","offset":100}"#);
        shows("scrolled", &page(ink, ink));
        window.send(r#"{"op":"press","testId":"card"}"#);
        shows("pressed", &page(paper, ink));
        // A dialog opens and closes without a new scene.
        window.send(r#"{"op":"press","testId":"open"}"#);
        // The dialog is centered over the page. Its top 60 points are green.
        shows("a dialog", &[((160, 100), green)]);
        window.send(r#"{"op":"press","testId":"close"}"#);
        shows("closed", &page(paper, ink));
        // A field is the platform's own.
        let typed = window.send(r#"{"op":"type","testId":"name","text":"Ada"}"#);
        assert_eq!(typed["ok"], true, "{typed}");
    }
}

#[test]
#[ignore = "drives a hidden development window through its control socket"]
fn the_uniform_renderer_shows_what_is_over_a_list_in_a_card() {
    let page = r##"component Page:
  view:
    column width="100%" height="100%" background-color="#ffffff":
      column position="absolute" top=10 left=10 width=100 height=100 border-radius=20 overflow="hidden":
        scroll width=100 height=100:
          box height=300 flex-shrink=0 background-color="#ff0000":
            image "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR42mNg+M8AAAICAQBF9FLUAAAAAElFTkSuQmCC" width=20 height=20 alt=""
        box position="absolute" top=50 left=0 width=100 height=50 background-color="#0000ff":
          image "symbol:sf/square.fill" width=40 height=40 alt="" color="#00ff00"
      box position="absolute" top=90 left=90 width=40 height=20 background-color="#000000"
      text position="absolute" top=130 left=0 font-size=16:
        text:
          image "symbol:sf/square.fill" width=40 height=40 alt="" color="#ff00ff"
"##;
    let app = tempfile::tempdir().unwrap();
    let id = json!({"id": "com.example.cards", "name": "Cards"});
    let manifest = json!({"name": "Cards", "app": id, "renderer": "uniform"});
    std::fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    std::fs::write(app.path().join("app.contract"), page).unwrap();
    let cache = workspace_root().join("target/macos-drawn-cards");
    let host = exact_macos::build::build_or_stamp_dev_host(app.path(), &cache).unwrap();
    let window = Control::start(&host.executable, &[]);
    window.send(r#"{"op":"resize","width":320,"height":240}"#);
    let png = app.path().join("page.png");
    let request = json!({"op": "snapshot", "path": png}).to_string();
    // The list, an image in it, the bar over it, the symbol in that, a corner that the card cuts, a box over all
    // of them that the card does not cut, and a symbol in an element of a text.
    let (red, green, blue) = ([0, 0, 255], [0, 255, 0], [255, 0, 0]);
    let wanted = [
        ((60, 30), red),
        ((26, 26), green),
        ((80, 80), blue),
        ((30, 80), green),
        ((12, 108), [255; 3]),
        ((120, 100), [0; 3]),
        ((20, 150), [255, 0, 255]),
    ];
    let shown = || {
        assert_eq!(window.send(&request)["ok"], true);
        let picture = Picture::read(&png);
        let scale = picture.width / 320;
        let full = |channel: u8| if channel > 127 { 255 } else { 0 };
        wanted.map(|((x, y), _)| ((x, y), picture.pixel(x * scale, y * scale).map(full)))
    };
    let asked = Instant::now();
    while shown() != wanted && asked.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(shown(), wanted);
}

#[test]
#[ignore = "drives a hidden development window through its control socket"]
fn the_uniform_renderer_draws_the_rows_of_a_collection() {
    let page = r##"type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notes:
  action add:
    write notes.add(Note(title="█"))
  view:
    column width="100%" height="100%" background-color="#ffffff":
      button "Add" press=add testId="add" height=40
      list virtualized=true height=200 estimated-item-height=100 testId="notes":
        for n in notes:
          row height=100 background-color="#00ff00":
            text n.title font-size=80 color="#ff0000"
"##;
    let app = tempfile::tempdir().unwrap();
    let id = format!("com.example.drawn-notes-{}", std::process::id());
    let manifest =
        json!({"name": "Notes", "app": {"id": id, "name": "Notes"}, "renderer": "uniform"});
    std::fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    std::fs::write(app.path().join("app.contract"), page).unwrap();
    let cache = workspace_root().join("target/macos-drawn-notes");
    let host = exact_macos::build::build_or_stamp_dev_host(app.path(), &cache).unwrap();
    let window = Control::start(&host.executable, &[]);
    window.send(r#"{"op":"resize","width":320,"height":240}"#);
    let (white, red, green) = ([255; 3], [0, 0, 255], [0, 255, 0]);
    assert_shows(&window, "no note", &[((20, 90), white), ((300, 90), white)]);
    window.send(r#"{"op":"press","testId":"add"}"#);
    assert_shows(&window, "a note", &[((20, 90), red), ((300, 90), green)]);
    drop(window);
    let data = Path::new(&std::env::var("HOME").unwrap()).join("Library/Application Support");
    std::fs::remove_dir_all(data.join(id)).unwrap();
}

#[test]
#[ignore = "drives a hidden development window through its control socket"]
fn a_spinner_in_a_drawn_button_can_be_seen_on_it() {
    let page = r#"component Page:
  view:
    column width="100%" height="100%":
      button buttonStyle="filled" aria-label="Save" width=60 height=60:
        progress
"#;
    let app = tempfile::tempdir().unwrap();
    let id = json!({"id": "com.example.busy", "name": "Busy"});
    let manifest = json!({"name": "Busy", "app": id, "renderer": "uniform"});
    std::fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    std::fs::write(app.path().join("app.contract"), page).unwrap();
    let cache = workspace_root().join("target/macos-drawn-busy");
    let host = exact_macos::build::build_or_stamp_dev_host(app.path(), &cache).unwrap();
    for scheme in ["light", "dark"] {
        let window = Control::start(&host.executable, &["--exact-appearance", scheme]);
        window.send(r#"{"op":"resize","width":320,"height":240}"#);
        let png = app.path().join("page.png");
        let request = json!({"op": "snapshot", "path": png}).to_string();
        // The button's own colour, and the one in the spinner that differs most from it.
        let shown = || {
            assert_eq!(window.send(&request)["ok"], true);
            let picture = Picture::read(&png);
            let scale = picture.width / 320;
            let [ground, ..] = picture.pixel(10 * scale, 30 * scale);
            let inside = (20 * scale..40 * scale)
                .flat_map(|x| (20 * scale..40 * scale).map(move |y| (x, y)));
            let differs = inside.map(|(x, y)| picture.pixel(x, y)[0].abs_diff(ground));
            (ground, differs.max().unwrap())
        };
        let asked = Instant::now();
        let mut seen = shown();
        while seen.1 < 40 && asked.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
            seen = shown();
        }
        assert_eq!(seen.0 < 128, scheme == "light", "{scheme}: {seen:?}");
        assert!(seen.1 >= 40, "{scheme}: {seen:?}");
    }
}

#[test]
#[ignore = "builds a release app and reads its window"]
fn the_uniform_renderer_draws_what_an_engine_on_its_own_thread_says() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str| dir.path().join(name);
    std::fs::write(
        file("app.json"),
        r#"{"name": "Rows", "app": {"id": "com.example.rows", "name": "Rows"}, "renderer": "uniform"}"#,
    )
    .unwrap();
    // The letters are of the platform's fonts, which the engine's thread finds.
    let rows = r##"component Rows:
  state on = true
  action flip:
    on = !on
  view:
    column width="100%" height="100%" background-color="#ffffff":
      list virtualized=true testId="rows" width="100%" height=200:
        for i in range(80) key=i:
          row height=40:
            text (on ? "🟥" : "🟩") font-size=40 line-height=1
            text "█" font-size=40 line-height=1 font-family="monospace" color=(on ? "#0000ff" : "#00ff00")
      button testId="flip" press=flip:
        text "Flip"
"##;
    std::fs::write(file("app.contract"), rows).unwrap();
    let options = crate::release_in(workspace_root().join("target/macos-drawn-rows"));
    let app = exact_macos::build_app(dir.path(), &options).unwrap();
    for (script, colours) in [
        // Without a script, the picture does not wait for the rows that the engine's thread still makes.
        (Some(""), [[0, 0, 255], [255, 0, 0]]),
        (Some("press:flip"), [[0, 255, 0], [0, 255, 0]]),
    ] {
        let png = file("rows.png");
        let picture = ["--exact-snapshot-png", png.to_str().unwrap()];
        crate::run_with_probe_and_options(&app.executable, &file("probe.json"), script, &picture);
        let picture = Picture::read(&png);
        let full = |channel: u8| if channel > 127 { 255 } else { 0 };
        // The second row's emoji and block, in blue, green and red.
        let shown = [(20, 60), (62, 60)].map(|(x, y)| picture.pixel(x, y).map(full));
        assert_eq!(shown, colours, "{script:?}");
    }
}

#[test]
#[ignore = "asks a list rotor for a heading before reading the window"]
fn list_rotor_reads_drawn_headings() {
    let page = r#"component Page:
  view:
    list testId="list" height=120 -exact-rotor=Rotor(name="Topics", keys=["Alpha", "Beta"]):
      for topic in ["Alpha", "Beta"] key=topic:
        column:
          text topic role="heading" aria-level=2 testId=topic
"#;
    let app = tempfile::tempdir().unwrap();
    let id = json!({"id": "com.example.topics", "name": "Topics"});
    let manifest = json!({"name": "Topics", "app": id, "renderer": "uniform"});
    std::fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    std::fs::write(app.path().join("app.contract"), page).unwrap();
    let out = workspace_root().join("target/macos-rotor-headings");
    crate::exercise_window(
        app.path(),
        &out,
        "Topics",
        include_str!("RotorHeadings.swift"),
        false,
    );
}

#[test]
#[ignore = "reads an AppKit window through accessibility on an unlocked Mac"]
fn the_uniform_renderer_gives_a_text_a_view_when_one_is_asked_for() {
    let session = std::process::Command::new("/usr/sbin/ioreg")
        .args(["-n", "Root", "-d1"])
        .output()
        .unwrap();
    assert!(session.status.success(), "{session:?}");
    let session = String::from_utf8_lossy(&session.stdout);
    if !session.contains(r#""kCGSSessionOnConsoleKey"=Yes"#)
        || session.contains(r#""CGSSessionScreenIsLocked"=Yes"#)
    {
        eprintln!("skipped: log in and unlock the Mac to read the window through accessibility");
        return;
    }
    let page = r#"component Page:
  state on = false
  action flip:
    on = !on
  view:
    column width="100%" height="100%" padding=20 background-color="canvas":
      text (on ? "New title" : "Title") testId="title" font-size=20
      text "A note to select" testId="note"
      text testId="mixed":
        text "Plain and "
        text "bold" font-weight=700 testId="bold"
        text " and " padding-left=3
        if on:
          text "a link" role="link" press=flip testId="link"
      text testId="tabbed":
        text "Reached by " testId="reached"
        if on:
          text "Tab" role="link" press=flip testId="tab"
      list virtualized=true testId="list" width="100%" height=60:
        for i in range(8) key=i:
          row height=20:
            row background-color="canvas" testId=(i == 0 ? "card" : ""):
              text `Row ${i}` testId=(i == 0 ? "row" : "")
              if i == 0:
                image (on ? "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAkAAAAECAIAAADTbYKZAAAAEElEQVR42mNgYPiPG1FfDgC1HSPd01En8wAAAABJRU5ErkJggg==" : "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAYAAAAECAIAAAAiZtkUAAAAEElEQVR42mNg+M+AjsgVAgCM6Rfpy9z/gQAAAABJRU5ErkJggg==") testId="photo" alt="Photo" align-self="start"
              if i == 0:
                image "https://example.invalid/late.png" testId="fading" alt="" fadeDuration=300 width=4 height=4
            box width=4 height=4 background-color="canvas" opacity=0.5 testId=(i == 0 ? "faded" : "")
      button testId="flip" press=flip:
        text "Flip" testId="caption"
      svg width=4 height=4 viewBox="0 0 4 4" -webkit-font-smoothing="antialiased":
        rect width=4 height=4 fill="blue"
      if on:
        text "Later" testId="later"
"#;
    let app = tempfile::tempdir().unwrap();
    let id = json!({"id": "com.example.texts", "name": "Texts"});
    let manifest = json!({"name": "Texts", "app": id, "renderer": "uniform"});
    std::fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    std::fs::write(app.path().join("app.contract"), page).unwrap();
    let out = snapshot_target().join("macos-drawn-texts");
    let exercise = include_str!("UniformTexts.swift");
    crate::exercise_window(app.path(), &out, "Texts", exercise, false);
}

#[test]
#[ignore = "scrolls an AppKit window under a pointer that rests"]
fn a_link_that_passes_under_the_pointer_gets_no_view() {
    let page = r#"component Page:
  state on = false
  action flip:
    on = !on
  view:
    scroll testId="pane" width=300 height=200 background-color="canvas":
      for i in range(50) key=i:
        row testId=`row-${i}` width=300 background-color="canvas":
          :hover:
            background-color="rgb(200, 220, 255)"
          text "•" testId=`mark-${i}` width=20 user-select="none"
          text testId=`line-${i}`:
            text `Line ${i} with `
            text "a link" role="link" press=flip
"#;
    let app = tempfile::tempdir().unwrap();
    let id = json!({"id": "com.example.passing", "name": "Passing"});
    let manifest = json!({"name": "Passing", "app": id, "renderer": "uniform"});
    std::fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    std::fs::write(app.path().join("app.contract"), page).unwrap();
    let out = snapshot_target().join("macos-resting-pointer");
    let exercise = include_str!("RestingPointer.swift");
    crate::exercise_window(app.path(), &out, "Passing", exercise, false);
}

#[test]
#[ignore = "builds a release app and presses a link in its window"]
fn the_uniform_renderer_shows_links_and_columns_that_appkit_keeps() {
    let page = r#"component Page:
  state picked = false
  action pick:
    picked = true
  view:
    column width=200 padding=20 background-color="canvas":
      text "A pear" role="option" aria-selected=picked press=pick testId="option"
      text "Walk with **all** of us to [the lake](https://example.org/lake) and back" markup="markdown" user-select="text" data-markdown-links="true" testId="links"
      text "今日は ABC" height=160 writing-mode="vertical-rl" user-select="text" testId="columns"
"#;
    let app = tempfile::tempdir().unwrap();
    let id = json!({"id": "com.example.walks", "name": "Walks"});
    let manifest =
        json!({"name": "Walks", "app": id, "data": ["markdown-links"], "renderer": "uniform"});
    std::fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    std::fs::write(app.path().join("app.contract"), page).unwrap();
    let out = workspace_root().join("target/macos-drawn-links");
    let exercise = include_str!("DrawnLinks.swift");
    crate::exercise_window(app.path(), &out, "Walks", exercise, false);
}

#[test]
#[ignore = "builds a release app and reads its window while an element is hovered and pressed"]
fn the_uniform_renderer_shows_an_elements_states() {
    let picture = |colour: [u8; 3]| {
        let mut bytes = vec![];
        let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&colour).unwrap();
        writer.finish().unwrap();
        bytes
    };
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap();
    let red = picture([255, 0, 0]);
    // The picture comes once `?go` is asked for, whichever request is here first.
    std::thread::spawn(move || {
        let head = "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nConnection: close";
        let (mut waiting, mut goes) = (vec![], false);
        for asked in server.incoming() {
            let mut asked = asked.unwrap();
            let mut request = [0; 4096];
            let length = asked.read(&mut request).unwrap_or(0);
            goes |= request[..length].windows(3).any(|part| part == b"?go");
            waiting.push(asked);
            if !goes {
                continue;
            }
            for mut asked in waiting.drain(..) {
                let _ = write!(asked, "{head}\r\nContent-Length: {}\r\n\r\n", red.len());
                let _ = asked.write_all(&red);
            }
        }
    });
    let page = r##"keyframes stays:
  from opacity=1
  to opacity=1
style key:
  background-color="#ffffff"
  color="#000000"
  :hover:
    background-color="#0000ff"
  :focus-visible:
    background-color="#000000"
    opacity=0.5
    scale=0.9
  :active:
    background-color="#ff0000"
    scale=0.5
style shy:
  opacity=0
  :hover:
    opacity=1
component Page:
  state on = false
  action flip:
    on = !on
  view:
    column width="100%" height="100%" background-color="#ffffff":
      button tabindex=0 testId="key" press=flip appearance="none" padding=0 width=100 height=80 style=key:
        text "█" font-size=40 line-height=1 font-family="monospace"
      row testId="shy" width=100 height=100 margin-top=20 style=shy:
        box width=100 height=100 background-color="#00ff00"
      view testId="tile" tabindex=0 inert=on width=100 height=40 background-color="#ffffff":
        :focus-visible:
          background-color="#000000"
          opacity=0.5
      box width=100 height=40 background-color="#000000" opacity=0.5
      box position="absolute" left=150 top=0 width=40 height=40 background-color="light-dark(#0000ff, #00ff00)"
      box testId="slow" position="absolute" left=150 top=50 width=40 height=40 background-color="#ffffff" transition="background-color 2s linear":
        :hover:
          background-color="#000000"
      image "http://SERVER/red.png" testId="late" placeholder="assets/green.png" fadeDuration=2000 alt="" position="absolute" left=200 top=0 width=40 height=40
      if !on:
        box testId="goes" position="absolute" left=250 top=0 width=40 height=40 background-color="#00ff00" -exact-exit-animation="stays 9s linear both":
          box width=40 height=20 background-color="#0000ff"
      button "Panel" testId="open" popovertarget="panel"
      column id="panel" popover="manual" width=180 height=80:
        button "Mute" testId="mute" press=flip
"##;
    let app = tempfile::tempdir().unwrap();
    let id = json!({"id": "com.example.states", "name": "States"});
    let manifest = json!({"name": "States", "app": id, "renderer": "uniform"});
    std::fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    let page = page.replace("SERVER", &address.to_string());
    std::fs::write(app.path().join("app.contract"), page).unwrap();
    std::fs::create_dir(app.path().join("assets")).unwrap();
    std::fs::write(app.path().join("assets/green.png"), picture([0, 255, 0])).unwrap();
    let out = workspace_root().join("target/macos-drawn-states");
    let exercise = include_str!("UniformStates.swift");
    crate::exercise_window(app.path(), &out, "States", exercise, false);
}

#[test]
#[ignore = "builds a release app and reads its window with and without the keyboard"]
fn the_uniform_renderer_shows_a_selection_and_no_button_of_the_menu_bar() {
    let page = r##"component Page:
  state count = 0
  action add:
    count = count + 1
  view:
    column width="100%" height="100%" color-scheme="light" background-color="#ffffff" padding=10:
      button -exact-menu="status" aria-label="Tools" press=add:
        text "Tools"
      row width=100 height=80 background-color="SelectedItem":
        text "█" font-size=80 line-height=1 font-family="monospace" color="SelectedItemText" testId="letter"
"##;
    let app = tempfile::tempdir().unwrap();
    let id = json!({"id": "com.example.selection", "name": "Selection"});
    let manifest = json!({"name": "Selection", "app": id, "renderer": "uniform"});
    std::fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    std::fs::write(app.path().join("app.contract"), page).unwrap();
    let out = workspace_root().join("target/macos-drawn-selection");
    let exercise = include_str!("UniformSelection.swift");
    crate::exercise_window(app.path(), &out, "Selection", exercise, false);
}
