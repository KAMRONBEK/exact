use super::package::Control;
use super::workspace_root;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

mod dials;
mod lines;
mod platform_paint;
mod steps;
mod uniform;

/// A picture as rows of blue, green and red.
struct Picture {
    bytes: Vec<u8>,
    width: usize,
    height: usize,
    /// A bitmap with a positive height stores its bottom row first.
    upward: bool,
}

impl Picture {
    fn read(png: &Path) -> Self {
        let bmp = png.with_extension("bmp");
        let run = std::process::Command::new("/usr/bin/sips")
            .args(["-s", "format", "bmp"])
            .arg(png)
            .arg("--out")
            .arg(&bmp)
            .output()
            .unwrap();
        assert!(run.status.success(), "{run:?}");
        let mut bytes = std::fs::read(bmp).unwrap();
        let word = |at: usize| i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let (first, width, height) = (word(10), word(18), word(22));
        assert!(width > 0 && height != 0);
        bytes.drain(..first as usize);
        Self {
            bytes,
            width: width as usize,
            height: height.unsigned_abs() as usize,
            upward: height > 0,
        }
    }

    /// The colour at a point from the top left corner.
    fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let row = self.bytes.len() / self.height;
        let y = if self.upward { self.height - 1 - y } else { y };
        let at = y * row + x * (row / self.width);
        self.bytes[at..at + 3].try_into().unwrap()
    }
}

fn node(reply: &Value, name: &str) -> Value {
    let nodes = reply["nodes"].as_array().unwrap();
    let found = nodes.iter().find(|node| node["testId"] == name);
    found
        .unwrap_or_else(|| panic!("no {name} in {reply}"))
        .clone()
}

#[test]
fn window_snapshot_uses_filter_pixels_and_refuses_changed_windows() {
    let server = include_str!("../../swift/ControlServer.swift");
    let start = server.find("  @MainActor private var lastRequest").unwrap();
    let end = server
        .find("  @MainActor\n  private func handleRequest")
        .unwrap();
    let source = include_str!("WindowSnapshot.swift").replace("// CAPTURE", &server[start..end]);
    run_snapshot_probe(source);
}

#[test]
#[ignore = "runs the AppKit capture and WebKit navigation callbacks"]
fn native_pictures_lifetime() {
    let host = include_str!("../../swift/NativeViews.swift");
    let guide = std::fs::read_to_string(workspace_root().join("modules/AUTHORING.md")).unwrap();
    let page = &guide[guide.find("private final class NotePage:").unwrap()..];
    let source = include_str!("NativePictures.swift")
        .replace(
            "// CAPTURE",
            &host[host
                .find("@MainActor private final class MacNativePictures")
                .unwrap()..],
        )
        .replace(
            "// NOTE",
            &page.split_once("```").unwrap().0.replacen(
                "NotePage: WKWebView",
                "NotePage: SnapshotWebView",
                1,
            ),
        );
    run_snapshot_probe(source);
}

fn run_snapshot_probe(source: String) {
    let dir = tempfile::tempdir().unwrap();
    let probe = dir.path().join("Snapshot.swift");
    let bin = dir.path().join("probe");
    std::fs::write(&probe, source).unwrap();
    let compiled = std::process::Command::new("xcrun")
        .args(["--sdk", "macosx", "swiftc", "-parse-as-library", "-target"])
        .arg(exact_macos::select::swift_target_triple("14.0"))
        .arg(probe)
        .arg("-o")
        .arg(&bin)
        .status()
        .unwrap();
    assert!(compiled.success());
    let run = std::process::Command::new(bin)
        .arg(dir.path().join("picture.png"))
        .status()
        .unwrap();
    assert!(run.success());
}

fn snapshot_target() -> PathBuf {
    std::env::var_os("EXACT_HOURLY_PRIVATE_TARGET")
        .map(PathBuf::from)
        .unwrap_or_else(|| workspace_root().join("target"))
}

#[test]
#[ignore = "captures an AppKit toolbar on an unlocked display"]
fn window_snapshot_includes_toolbar_search_and_first_row() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(app.path().join("app.json"), include_str!("app.json")).unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        include_str!("toolbar.contract").replace("SERVER", "127.0.0.1"),
    )
    .unwrap();
    let cache = snapshot_target().join("macos-control");
    let host = exact_macos::build::build_or_stamp_dev_host(app.path(), &cache).unwrap();
    let window = Control::visible(&host.executable);
    let layout = window.send(r#"{"op":"layout"}"#);
    let field = node(&layout, "find");
    let echo = node(&layout, "echo");
    let capture = |scope: &str| {
        let path = app.path().join(format!("{scope}.png"));
        let request = json!({"op":"snapshot", "scope":scope, "path":path});
        (window.send(&request.to_string()), path)
    };
    let (reply, page) = capture("page");
    assert_eq!(reply["ok"], true, "{reply}");
    let (reply, picture) = capture("window");
    window.close();
    assert_eq!(reply["ok"], true, "{reply}");
    let page = Picture::read(&page);
    let picture = Picture::read(&picture);
    assert!(page.width.abs_diff(picture.width) <= 1);
    assert!(picture.height > page.height);
    let scale = picture.width as f64 / layout["width"].as_f64().unwrap();
    let top = (picture.height - page.height) as f64 / scale;
    // A blank strip above the page has the right size but none of the controls.
    let has_ink = |x: f64, y: f64, w: f64, h: f64| {
        let px = |v: f64| (v * scale) as usize;
        let mut light = 0;
        let mut dark = u8::MAX;
        for j in px(y)..px(y + h).min(picture.height) {
            for i in px(x)..px(x + w).min(picture.width) {
                let [b, g, r] = picture.pixel(i, j);
                let value = ((u16::from(b) + u16::from(g) + u16::from(r)) / 3) as u8;
                light = light.max(value);
                dark = dark.min(value);
            }
        }
        light.saturating_sub(dark) > 32
    };
    assert!(top > 10.0);
    assert!(has_ink(10.0, 5.0, 65.0, top - 10.0), "window buttons");
    for item in [field, echo] {
        let n = |key: &str| item[key].as_f64().unwrap();
        let y = top + n("y");
        assert!(
            n("x") >= 0.0
                && n("x") + n("width") <= picture.width as f64 / scale
                && y >= 0.0
                && y + n("height") <= picture.height as f64 / scale,
            "{item}"
        );
        assert!(has_ink(n("x"), y, n("width"), n("height")), "{item}");
    }
}

#[test]
#[ignore = "drives a hidden development window through its control socket"]
fn a_control_socket_captures_and_measures_a_hidden_window() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/control");
    let cache = workspace_root().join("target/macos-control");
    let host = exact_macos::build::build_or_stamp_dev_host(&app, &cache).unwrap();
    let out = tempfile::tempdir().unwrap();
    for (scheme, paper) in [("light", 255), ("dark", 0)] {
        let window = Control::start(
            &host.executable,
            &[
                "--exact-appearance",
                scheme,
                "--exact-scroller-style",
                "overlay",
            ],
        );
        assert_eq!(
            window.send(r#"{"op":"resize","width":640,"height":440}"#),
            json!({"ok": true, "width": 640, "height": 440})
        );
        let all = window.send(r#"{"op":"layout"}"#);
        assert_eq!(
            node(&all, "add"),
            json!({"testId": "add", "x": 0, "y": 0, "width": 160, "height": 40, "hidden": false})
        );
        assert_eq!(
            node(&all, "rows"),
            json!({"testId": "rows", "x": 0, "y": 40, "width": 640, "height": 400, "hidden": false,
                "offsetX": 0, "offsetY": 0, "contentWidth": 640, "contentHeight": 2000,
                "viewportWidth": 640, "viewportHeight": 400})
        );
        // A plain box has no view of its own.
        assert_eq!(
            node(&all, "tall"),
            json!({"testId": "tall", "x": 0, "y": 40, "width": 640, "height": 2000, "hidden": false})
        );
        let offset = |scroll: Value| {
            let mut request = json!({"op": "scroll", "testId": "rows"});
            request
                .as_object_mut()
                .unwrap()
                .extend(scroll.as_object().unwrap().clone());
            assert_eq!(window.send(&request.to_string())["ok"], true, "{request}");
            let one = window.send(r#"{"op":"layout","testId":"rows"}"#);
            assert_eq!(one["nodes"].as_array().unwrap().len(), 1);
            node(&one, "rows")["offsetY"].as_f64().unwrap()
        };
        assert_eq!(offset(json!({"deltaY": 120})), 120.0);
        assert_eq!(offset(json!({"deltaY": -50})), 70.0);
        assert_eq!(offset(json!({"deltaY": 9000})), 1600.0);
        assert_eq!(offset(json!({"offset": 30})), 30.0);

        let png = out.path().join(format!("{scheme}.png"));
        for (request, reason) in [
            (
                json!({"op": "snapshot", "path": png, "scope": "window"}),
                "show the window before taking a window snapshot",
            ),
            (
                json!({"op": "snapshot", "path": png, "scope": "desktop"}),
                "scope must be page or window",
            ),
            (
                json!({"op": "scroll", "testId": "rows", "deltaY": true}),
                "deltaY must be a number",
            ),
            (
                json!({"op": "scroll", "testId": "rows", "offset": "30"}),
                "offset must be a number",
            ),
            (
                json!({"op": "scroll", "testId": "rows", "deltaY": 10, "offset": 30}),
                "give only one of deltaY, offset and y",
            ),
            (
                json!({"op": "layout", "testId": 42}),
                "testId must be a string",
            ),
            (
                json!({"op": "resize", "width": "800", "height": 600}),
                "width and height must be numbers from 1 to 16384",
            ),
            (
                json!({"op": "resize", "width": 800, "height": 0}),
                "width and height must be numbers from 1 to 16384",
            ),
            (
                json!({"op": "layout", "testId": "nothing"}),
                "unknown testId",
            ),
            (
                json!({"op": "snapshot", "path": "shot.png"}),
                "path must be absolute",
            ),
            (
                json!({"op": "snapshot", "path": "/"}),
                "cannot write a picture to /",
            ),
        ] {
            assert_eq!(
                window.send(&request.to_string()),
                json!({"ok": false, "error": reason})
            );
        }
        assert_eq!(
            window.send(&json!({"op": "snapshot", "path": png}).to_string()),
            json!({"ok": true, "path": png, "images_pending": false})
        );
        let picture = Picture::read(&png);
        assert_eq!(picture.pixel(0, picture.height - 1), [paper; 3], "{scheme}");
        assert!(picture.width >= 640 && picture.width * 440 == picture.height * 640);

        let pressed = window.send(r#"{"op":"press","testId":"add"}"#);
        assert_eq!(pressed["texts"][0], "Count 1");
        let metrics = window.send(r#"{"op":"metrics"}"#);
        assert_eq!(
            (&metrics["ok"], &metrics["window_width"]),
            (&json!(true), &json!(640))
        );
        assert_eq!(metrics["view_count"], pressed["view_count"]);
        window.close();
    }
}

#[test]
#[ignore = "reads Metal frames of a hidden development window through its control socket"]
fn a_control_socket_captures_each_size_of_a_metal_world() {
    let app = workspace_root().join("apps/plant-life");
    let cache = workspace_root().join("target/macos-control-world");
    let host = exact_macos::build::build_or_stamp_dev_host(&app, &cache).unwrap();
    let out = tempfile::tempdir().unwrap();
    let window = Control::start(&host.executable, &[]);
    let mut stale = false;
    for (width, height) in [(900, 640), (700, 500), (1000, 420), (560, 640), (860, 480)] {
        let size = json!({"op": "resize", "width": width, "height": height});
        assert_eq!(window.send(&size.to_string())["ok"], true);
        let png = out.path().join(format!("{width}.png"));
        let request = json!({"op": "snapshot", "path": png}).to_string();
        // Metal compiles the shaders when the app first runs on a Mac.
        let limit = Instant::now() + Duration::from_secs(120);
        loop {
            let reply = window.send(&request);
            if reply["ok"] == true {
                break;
            }
            stale |= width != 900;
            assert_eq!(
                reply["error"],
                "a Metal world has not drawn a frame at this size yet"
            );
            assert!(!png.exists() && Instant::now() < limit, "{reply}");
            std::thread::sleep(Duration::from_millis(50));
        }
        let world = window.send(r#"{"op":"layout","testId":"world-canvas"}"#);
        let world = node(&world, "world-canvas");
        let picture = Picture::read(&png);
        let scale = picture.width as f64 / f64::from(width);
        let at = |key: &str| world[key].as_f64().unwrap() * scale;
        let (left, right) = (at("x") as usize, (at("x") + at("width")) as usize);
        let middle = (at("y") + at("height") / 2.0) as usize;
        let colors: std::collections::BTreeSet<_> =
            (left..right).map(|x| picture.pixel(x, middle)).collect();
        assert!(
            colors.len() > 16,
            "the world is blank at {width}x{height}: {colors:?}"
        );
    }
    // A request normally arrives before the display draws the resized world.
    let request = json!({"op": "snapshot", "path": out.path().join("stale.png")}).to_string();
    for width in 600..700 {
        if stale {
            break;
        }
        let size = json!({"op": "resize", "width": width, "height": 480});
        assert_eq!(window.send(&size.to_string())["ok"], true);
        stale = window.send(&request)["ok"] == false;
    }
    assert!(stale, "a frame from before a resize filled a picture");
    window.close();
}

/// Sends a request until its reply passes.
fn until(window: &Control, request: &Value, passes: impl Fn(&Value) -> bool) -> Value {
    let limit = Instant::now() + Duration::from_secs(20);
    loop {
        let reply = window.send(&request.to_string());
        if passes(&reply) {
            return reply;
        }
        assert!(Instant::now() < limit, "{request} still gives {reply}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
#[ignore = "drives a hidden development window through its control socket"]
fn a_picture_of_a_hidden_window_shows_its_open_dialog() {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    write("app.json", include_str!("app.json"));
    write(
        "app.contract",
        r##"component App:
  view:
    column:
      button "Open" commandfor="ask" command="show-modal" testId="open"
      dialog id="ask" aria-label="Ask":
        column width=200 height=80 background-color="#ff0000" testId="memo"
"##,
    );
    let cache = workspace_root().join("target/macos-control");
    let host = exact_macos::build::build_or_stamp_dev_host(app.path(), &cache).unwrap();
    let window = Control::start(&host.executable, &["--exact-appearance", "light"]);
    assert_eq!(window.send(r#"{"op":"press","testId":"open"}"#)["ok"], true);
    let memo = until(
        &window,
        &json!({"op": "layout", "testId": "memo"}),
        |found| found["ok"] == true && found["nodes"][0]["hidden"] == false,
    );
    let png = app.path().join("picture.png");
    let request = json!({"op": "snapshot", "path": png}).to_string();
    assert_eq!(window.send(&request)["ok"], true);
    let picture = Picture::read(&png);
    let scale = picture.width as f64 / memo["width"].as_f64().unwrap();
    assert_eq!(
        picture.height as f64,
        scale * memo["height"].as_f64().unwrap(),
        "expected the whole page, got {} × {}",
        picture.width,
        picture.height
    );
    let middle = |at: &str, size: f64| {
        let start = memo["nodes"][0][at].as_f64().unwrap();
        ((start + size / 2.0) * scale) as usize
    };
    let [blue, green, red] = picture.pixel(middle("x", 200.0), middle("y", 80.0));
    assert!(red > 200 && green < 90 && blue < 90, "{memo}");
    // The dialog is at least 240 points wide and stands out from the dimmed page.
    let beside = picture.pixel(middle("x", 420.0), middle("y", 80.0));
    assert!(beside.iter().all(|part| *part > 220), "{beside:?}");
}

#[test]
#[ignore = "drives a hidden development window through its control socket"]
fn a_menu_opens_again_with_the_appearance_of_its_page() {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    write("app.json", include_str!("app.json"));
    write(
        "app.contract",
        r##"component App:
  view:
    column:
      button "Open" popovertarget="menu" testId="open"
      column popover="auto" role="menu" id="menu":
        button "One" testId="one"
"##,
    );
    let cache = workspace_root().join("target/macos-control");
    let host = exact_macos::build::build_or_stamp_dev_host(app.path(), &cache).unwrap();
    for (appearance, light) in [("light", true), ("dark", false)] {
        let window = Control::start(&host.executable, &["--exact-appearance", appearance]);
        let press = || {
            let sent = window.send(r#"{"op":"press","testId":"open"}"#);
            assert_eq!(sent["ok"], true, "{sent}");
        };
        let one = |hidden: bool| {
            until(
                &window,
                &json!({"op": "layout", "testId": "one"}),
                |found| found["ok"] == true && found["nodes"][0]["hidden"] == hidden,
            )
        };
        one(true);
        for _ in 0..2 {
            press();
            let shown = one(false);
            let png = app.path().join("picture.png");
            let request = json!({"op": "snapshot", "path": png}).to_string();
            assert_eq!(window.send(&request)["ok"], true);
            let picture = Picture::read(&png);
            let scale = picture.width as f64 / shown["width"].as_f64().unwrap();
            let at = |key: &str, off: f64| {
                ((shown["nodes"][0][key].as_f64().unwrap() + off) * scale) as usize
            };
            // The menu is at least 180 by 80 points, and its one row is at the top.
            let ground = picture.pixel(at("x", 150.0), at("y", 60.0));
            let agrees = |part: &u8| if light { *part > 220 } else { *part < 90 };
            assert!(ground.iter().all(agrees), "{appearance} {ground:?} {shown}");
            press();
            one(true);
        }
    }
}

#[test]
#[ignore = "drives a hidden development window with a toolbar, a sheet and a slow image"]
fn a_control_socket_measures_a_toolbar_a_sheet_and_a_zoomed_page() {
    // The server takes the request and holds its answer.
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let app = tempfile::tempdir().unwrap();
    let mut manifest: Value = serde_json::from_str(include_str!("app.json")).unwrap();
    manifest["host"]["macos"]["window"]["background"] =
        json!({"light": "#304050", "dark": "#000000"});
    std::fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        include_str!("toolbar.contract")
            .replace("SERVER", &server.local_addr().unwrap().to_string()),
    )
    .unwrap();
    let cache = workspace_root().join("target/macos-control");
    let host = exact_macos::build::build_or_stamp_dev_host(app.path(), &cache).unwrap();
    let window = Control::start(&host.executable, &[]);
    let layout = |name: &str| json!({"op": "layout", "testId": name});
    let press = |window: &Control, name: &str| {
        let request = json!({"op": "press", "testId": name}).to_string();
        assert_eq!(window.send(&request)["ok"], true);
    };
    let of = |window: &Control, name: &str| node(&window.send(&layout(name).to_string()), name);
    let number = |node: &Value, key: &str| node[key].as_f64().unwrap();

    let (field, echo) = (of(&window, "find"), of(&window, "echo"));
    assert_eq!(field["hidden"], false, "{field}");
    assert!(
        number(&field, "width") > 40.0 && number(&field, "height") > 10.0,
        "{field}"
    );
    assert!(
        number(&field, "y") + number(&field, "height") <= number(&echo, "y"),
        "{field} {echo}"
    );

    // A distance along one axis keeps the other.
    let down = json!({"op": "scroll", "testId": "pane", "deltaY": 50});
    assert_eq!(window.send(&down.to_string())["ok"], true);
    let pane = of(&window, "pane");
    assert_eq!(
        (&pane["offsetX"], &pane["offsetY"]),
        (&json!(120), &json!(50))
    );

    let png = app.path().join("picture.png");
    let request = json!({"op": "snapshot", "path": png});
    let reply = |pending: bool| json!({"ok": true, "path": png, "images_pending": pending});
    assert_eq!(window.send(&request.to_string()), reply(false));
    let scale = Picture::read(&png).width as f64 / 900.0;
    press(&window, "show");
    let limit = Instant::now() + Duration::from_secs(20);
    let mut image = loop {
        match server.accept() {
            Ok((stream, _)) => break stream,
            Err(e) => assert!(
                e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < limit,
                "{e}"
            ),
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(window.send(&request.to_string()), reply(true));
    std::io::Write::write_all(
        &mut image,
        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n",
    )
    .unwrap();
    until(&window, &request, |found| *found == reply(false));

    // The frame of a box in a sheet names its place in the picture of the sheet.
    press(&window, "open");
    let memo = until(&window, &layout("memo"), |found| {
        found["ok"] == true && found["nodes"][0]["hidden"] == false
    });
    let memo = node(&memo, "memo");
    assert_eq!(
        (&memo["x"], &memo["width"], &memo["height"]),
        (&json!(20), &json!(200), &json!(40)),
        "{memo}"
    );
    assert_eq!(window.send(&request.to_string()), reply(false));
    let sheet = Picture::read(&png);
    let red = |x: f64, y: f64| {
        let [blue, green, red] = sheet.pixel(
            ((number(&memo, "x") + x) * scale) as usize,
            ((number(&memo, "y") + y) * scale) as usize,
        );
        red > 200 && green < 90 && blue < 90
    };
    assert!(red(3.0, 3.0) && red(197.0, 37.0), "{memo}");
    assert!(!red(-3.0, 3.0) && !red(203.0, 37.0), "{memo}");
    window.close();

    // This page has no background of its own, so a trace shows the window's.
    let window = Control::start(&host.executable, &["--exact-appearance", "light"]);
    let dir = app.path().join("trace");
    let start = json!({"op": "trace", "action": "start", "dir": dir, "width": 90});
    assert_eq!(window.send(&start.to_string())["width"], 90);
    let stop = r#"{"op":"trace","action":"stop"}"#;
    assert_eq!(window.send(stop)["ok"], true);
    let gray = std::fs::read(dir.join("frames.gray")).unwrap();
    assert!(
        (55..=70).contains(&gray[89]),
        "the window's background is {}",
        gray[89]
    );

    // Page zoom scales the window and leaves every number as the page sees it.
    press(&window, "zoom");
    assert_eq!(
        window.send(r#"{"op":"resize","width":450,"height":320}"#),
        json!({"ok": true, "width": 450, "height": 320})
    );
    assert_eq!(of(&window, "pane")["width"], 200);
    assert_eq!(window.send(&request.to_string()), reply(false));
    assert_eq!(Picture::read(&png).width as f64, 900.0 * scale);
    window.close();
}

#[test]
#[ignore = "traces the commits of a hidden development window through its control socket"]
fn a_control_socket_traces_each_commit() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/control");
    let cache = workspace_root().join("target/macos-control");
    let host = exact_macos::build::build_or_stamp_dev_host(&app, &cache).unwrap();
    let out = tempfile::tempdir().unwrap();
    let dir = out.path().join("trace");
    let window = Control::start(&host.executable, &["--exact-appearance", "light"]);
    let send = |request: Value| window.send(&request.to_string());
    send(json!({"op": "resize", "width": 640, "height": 440}));
    let start = |dir: &Path| json!({"op": "trace", "action": "start", "dir": dir, "width": 320});
    let stop = json!({"op": "trace", "action": "stop"});
    let press = || assert_eq!(send(json!({"op": "press", "testId": "add"}))["ok"], true);
    for (action, dir, width, reason) in [
        ("stop", "/", 320.0, "no trace is running"),
        ("pause", "/", 320.0, "action must be start or stop"),
        ("start", "trace", 320.0, "dir must be absolute"),
        (
            "start",
            "/",
            0.5,
            "width must be a whole number from 16 to 3840",
        ),
        (
            "start",
            "/dev/null",
            320.0,
            "cannot write a trace to /dev/null",
        ),
    ] {
        let request = json!({"op": "trace", "action": action, "dir": dir, "width": width});
        assert_eq!(send(request), json!({"ok": false, "error": reason}));
    }
    // A refused trace leaves what is there, also while another app writes to the same files.
    for case in ["index", "pixels", "link", "busy"] {
        let taken = tempfile::tempdir().unwrap();
        let (pixels, index) = (
            taken.path().join("frames.gray"),
            taken.path().join("frames.json"),
        );
        let other = taken.path().join("other");
        std::fs::write(&other, "mine").unwrap();
        match case {
            "index" => std::fs::create_dir(&index).unwrap(),
            _ => std::fs::write(&index, "mine").unwrap(),
        }
        match case {
            "pixels" => std::fs::create_dir(&pixels).unwrap(),
            "link" => std::os::unix::fs::symlink(&other, &pixels).unwrap(),
            _ => std::fs::write(&pixels, "mine").unwrap(),
        }
        let busy = std::fs::File::open(&pixels).unwrap();
        if case == "busy" {
            busy.lock().unwrap();
        }
        assert_eq!(send(start(taken.path()))["ok"], false, "{case}");
        assert!(index.exists(), "{case}");
        assert!(
            pixels.is_dir() || std::fs::read(&pixels).unwrap() == b"mine",
            "{case}"
        );
    }
    // One picture of this shape would take more than a gigabyte.
    let shape = |width: u32, height: u32| {
        assert_eq!(
            send(json!({"op": "resize", "width": width, "height": height}))["ok"],
            true
        );
    };
    shape(100, 16_384);
    let huge = json!({"op": "trace", "action": "start", "dir": dir, "width": 3_840});
    assert_eq!(send(huge)["ok"], true);
    assert_eq!(
        send(stop.clone()),
        json!({"ok": true, "frames": 0, "dropped": 1})
    );
    shape(640, 440);

    // The queue holds four pictures, so let each one reach the disk.
    let drawn = |count: u64| {
        let limit = Instant::now() + Duration::from_secs(20);
        while std::fs::metadata(dir.join("frames.gray")).unwrap().len() < count * 320 * 220 {
            assert!(Instant::now() < limit, "picture {count} is missing");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let now = || {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        now.unwrap().as_secs_f64() * 1000.0
    };
    let size = json!({"ok": true, "width": 320, "height": 220});
    let before = now();
    assert_eq!(send(start(&dir)), size);
    let after = now();
    assert_eq!(send(start(&dir))["error"], "a trace is running");
    // Each press also moves the list, which mounts its rows in a second update of the same turn.
    let mut spans = vec![(before, after)];
    for count in 1..=3 {
        drawn(count);
        let before = now();
        press();
        spans.push((before, now()));
    }
    drawn(4);
    // This scroll updates nothing, but the window shows another picture.
    let scroll = |name: &str, by: u32| {
        send(json!({"op": "scroll", "testId": name, "deltaY": by}))["ok"] == true
    };
    assert!(!scroll("add", 100));
    assert!(scroll("rows", 100));
    drawn(5);
    // This one mounts other rows.
    assert!(scroll("lines", 800));
    let reply = send(stop.clone());
    let count = reply["frames"].as_u64().unwrap() as usize;
    assert_eq!((count, &reply["dropped"]), (6, &json!(0)));

    let index = |dir: &Path| -> Value {
        serde_json::from_slice(&std::fs::read(dir.join("frames.json")).unwrap()).unwrap()
    };
    let first = index(&dir);
    for (key, value) in [
        ("width", 320),
        ("height", 220),
        ("frames", 6),
        ("dropped", 0),
    ] {
        assert_eq!(first[key], value, "{key}");
    }
    let began = first["startWallMs"].as_f64().unwrap();
    let times: Vec<f64> = serde_json::from_value(first["times"].clone()).unwrap();
    assert!(times.len() == count && times.is_sorted());
    for (time, (before, after)) in times.iter().zip(spans) {
        // The two clocks of the app drift by less than this.
        assert!((before - 5.0..=after + 5.0).contains(&(began + time)));
    }
    let gray = std::fs::read(dir.join("frames.gray")).unwrap();
    let frames: Vec<&[u8]> = gray.chunks(320 * 220).collect();
    assert_eq!((gray.len(), frames.len()), (count * 320 * 220, count));
    for (i, pair) in frames.windows(2).enumerate() {
        assert!(pair[0] != pair[1], "picture {} repeats", i + 2);
    }
    // One point of a picture is two of the window, whose rows start at 40.
    let dark = |frame: &[u8], x: usize, y: usize| {
        (0..10).any(|down| (0..10).any(|right| frame[(y + down) * 320 + x + right] < 100))
    };
    for (i, frame) in frames[..4].iter().enumerate() {
        assert_eq!(dark(frame, 30, 75), i % 2 == 0, "the box in picture {i}");
        assert_eq!(dark(frame, 30, 105), i % 2 == 0, "the text in picture {i}");
        assert_eq!(frame[219 * 320], 255, "the page is white");
    }

    // Nobody reads this pipe, so one picture stays in the writer and three wait behind it.
    let held = out.path().join("held");
    std::fs::create_dir(&held).unwrap();
    let pipe = held.join("frames.gray");
    let made = std::process::Command::new("/usr/bin/mkfifo")
        .arg(&pipe)
        .status();
    assert!(made.unwrap().success());
    let mut pipe = std::fs::File::options()
        .read(true)
        .write(true)
        .open(pipe)
        .unwrap();
    assert_eq!(send(start(&held)), size);
    for _ in 0..5 {
        press();
    }
    let reader = std::thread::spawn(move || {
        std::io::Read::read_exact(&mut pipe, &mut vec![0; 4 * 320 * 220]).unwrap();
    });
    assert_eq!(send(stop), json!({"ok": true, "frames": 4, "dropped": 2}));
    reader.join().unwrap();

    // Closing the app finishes a trace that still runs. Its pictures keep their scale. The box has
    // scrolled up by 100.
    assert_eq!(send(start(&dir)), size);
    assert!(!dir.join("frames.json").exists());
    drawn(1);
    send(json!({"op": "resize", "width": 320, "height": 220}));
    drawn(2);
    window.close();
    let count = index(&dir)["frames"].as_u64().unwrap() as usize;
    let gray = std::fs::read(dir.join("frames.gray")).unwrap();
    assert_eq!(gray.len(), count * 320 * 220);
    for frame in gray.chunks(320 * 220) {
        assert!(dark(frame, 30, 25) && !dark(frame, 90, 25) && !dark(frame, 30, 40));
    }
}

#[test]
#[ignore = "opens two generations of a background AppKit development app"]
fn attached_mac_window() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    std::fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.attached","name":"Attached"}}"#,
    )
    .unwrap();
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port().to_string();
    let cache = app.join(".exact/dev-macos");
    for label in ["First", "Edited"] {
        let source = r#"type Photo = {
  id: number,
}
source photos() -> Photo[]:
  url "http://127.0.0.1:PORT/rows"
component App:
  resource rows = photos() as shape Photo[] else empty()
  state on = false
  state notes = ""
  state name = "Initial"
  state count = 0
  action add:
    count = count + 1
  view:
    column:
      text("LABEL", testId="caption")
      input(maxlength=7, bind=name, testId="name", aria-label="Name")
      text(name, testId="echo")
      button("Add", press=add, testId="add")
      text(count, testId="count")
      input type="checkbox" bind=on aria-label="Check" testId="box"
      input type="checkbox" switch bind=on aria-label="Switch" testId="toggle"
      text(on ? "yes" : "no", testId="status")
      textarea bind=notes aria-label="Notes" testId="notes"
      text(notes, testId="copy")
      text(rows.length, testId="total")
"#;
        std::fs::write(
            app.join("app.contract"),
            source.replace("LABEL", label).replace("PORT", &port),
        )
        .unwrap();
        let host = exact_macos::build::build_or_stamp_dev_host(app, &cache).unwrap();
        let window = Control::launch(&host.executable, &[], "--host-socket");
        let show = window.send(r#"{"texts":""}"#);
        assert_eq!(show["active"], false, "{show}");
        assert!(show["platformTexts"][0]
            .as_str()
            .unwrap()
            .starts_with("Window "));
        let ask = |record: &str| {
            let reply = window.send(record);
            assert_eq!(reply["active"], false, "{record}: {reply}");
            reply["result"]["Ok"].clone()
        };
        assert_eq!(ask(r#"{"texts":"caption"}"#)["texts"], json!([label]));
        assert_eq!(ask(r#"{"texts":"name"}"#)["texts"], json!(["Initial"]));
        assert_eq!(
            ask(r#"{"inspect":"caption"}"#)["inspected"]["file"],
            "app.contract"
        );
        let requests = ask(r#""requests""#)["requests"].clone();
        let work: Vec<exact_engine_api::Work<exact_engine_api::CapabilityInfo>> =
            serde_json::from_value(requests.clone()).unwrap();
        assert_eq!(work.len(), 1);
        assert_eq!(work[0].url, format!("http://127.0.0.1:{port}/rows"));
        assert_eq!(ask(r#""requests""#)["requests"], requests);
        for (id, state) in [("box", "yes"), ("toggle", "no")] {
            assert_eq!(
                ask(&json!({"press": id}).to_string())["input"]["through"],
                "platform"
            );
            assert_eq!(ask(r#"{"texts":"status"}"#)["texts"], json!([state]));
        }
        ask(r#"{"type":{"test_id":"notes","text":"two\nlines"}}"#);
        assert_eq!(ask(r#"{"texts":"copy"}"#)["texts"], json!(["two\nlines"]));
        let refused = window.send(r#"{"type":{"test_id":"name","text":"sensitive"}}"#);
        assert_eq!(refused["error"], "The field holds 7 characters.");
        assert!(!refused.to_string().contains("sensiti"));
        assert_eq!(ask(r#"{"press":"add"}"#)["input"]["through"], "platform");
        assert_eq!(ask(r#"{"texts":"count"}"#)["texts"], json!(["1"]));
        ask(r#"{"type":{"test_id":"name","text":"Changed"}}"#);
        assert_eq!(ask(r#"{"texts":"echo"}"#)["texts"], json!(["Changed"]));
        assert!(window.send(r#"{"op":"close"}"#)["error"].is_string());
    }
}

#[test]
#[ignore = "reads text in a release AppKit window"]
fn scaled_fonts_keep_the_authored_point_size_on_the_mac() {
    let app = tempfile::tempdir_in(workspace_root().join("target")).unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Scaled","id":"org.example.scaled"}}"#,
    )
    .unwrap();
    let page = r#"component App:
  view:
    column align-items="flex-start":
      text "東京駅" font-family="serif" lang="ja" font-size="-exact-scaled(20px, -exact-title2)" testId="title"
      text "東京駅" font-family="serif" lang="ja" font-size=20 testId="reference"
      text "東京駅" font-family="MissingFace, serif" lang="ja" font-size="-exact-scaled(21px, -exact-headline)" testId="fallback"
"#;
    std::fs::write(app.path().join("app.contract"), page).unwrap();
    let check = r#"extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    NSApp.finishLaunching()
    guard let host = sessionView else { fatalError("no session") }
    let deadline = Date().addingTimeInterval(10)
    while host.testIds.count < 3, Date() < deadline {
      _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
    }
    let snapshot = host.snapshot!
    func id(_ name: String) -> UInt32 { host.testIds.first { $0.value == name }!.key }
    precondition(snapshot.font(id("title")) == 20)
    precondition(snapshot.font(id("fallback")) == 21)
    let title = host.placement(id("title"), in: snapshot).frame.size
    let reference = host.placement(id("reference"), in: snapshot).frame.size
    precondition(title.width > 0 && title == reference)
    print("Title and 20-point reference: \(title)")
  }
}"#;
    let out = workspace_root().join("target/macos-scaled");
    crate::exercise_window(app.path(), &out, "Scaled", check, false);
}

#[test]
#[ignore = "builds the guide's WebKit module and captures a hidden AppKit window"]
fn native_pictures_in_background_page_captures() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    let module = app.join("modules/note");
    std::fs::create_dir_all(module.join("apple")).unwrap();
    let guide = std::fs::read_to_string(workspace_root().join("modules/AUTHORING.md")).unwrap();
    let note = guide.split_once("### Fit a short HTML note").unwrap().1;
    let block = |start: &str| {
        note.split_once(start)
            .unwrap()
            .1
            .split_once("```")
            .unwrap()
            .0
    };
    std::fs::write(module.join("module.contract"), block("```text\n")).unwrap();
    std::fs::write(module.join("apple/Note.swift"), block("```swift\n")).unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"name":"Note","app":{"id":"test.native.note","name":"Note"},"packages":["local/note"]}"#,
    ).unwrap();
    std::fs::write(
        app.join("app.contract"),
        r#"use inline-note from "local/note"

component App:
  view:
    column padding=24:
      inline-note html="<div style='background:blue;height:30px'></div>" width=320 height=60
"#,
    )
    .unwrap();
    let cache = workspace_root().join("target/macos-native-pictures");
    let host = exact_macos::build::build_or_stamp_dev_host(&app, &cache).unwrap();
    let launch = dir.path().join("launch.png");
    crate::run_with_probe_and_options(
        &host.executable,
        &dir.path().join("report.json"),
        None,
        &["--exact-snapshot-png", launch.to_str().unwrap()],
    );
    let control = Control::start(&host.executable, &[]);
    let socket = dir.path().join("socket.png");
    let reply = control.send(&json!({"op":"snapshot","path":socket}).to_string());
    control.close();
    assert_eq!(reply["ok"], true, "{reply}");
    let colors = [launch, socket].map(|path| {
        let picture = Picture::read(&path);
        [36, 70].map(|y| {
            let scale = picture.width / 900;
            let [b, g, r] = picture.pixel(48 * scale, y * scale);
            b > 200 && g < 80 && r < 80
        })
    });
    assert_eq!(colors, [[true, false]; 2]);
}
