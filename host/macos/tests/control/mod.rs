use super::package::Control;
use super::workspace_root;
use serde_json::{json, Value};
use std::path::Path;
use std::time::{Duration, Instant};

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
#[ignore = "drives a hidden development window through its control socket"]
fn a_control_socket_captures_and_measures_a_hidden_window() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/control");
    let cache = workspace_root().join("target/macos-control");
    let host = exact_macos::build::build_or_stamp_dev_host(&app, &cache).unwrap();
    let out = tempfile::tempdir().unwrap();
    for (scheme, paper) in [("light", 255), ("dark", 0)] {
        let window = Control::start(&host.executable, &["--exact-appearance", scheme]);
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
#[ignore = "drives a hidden development window with a toolbar, a sheet and a slow image"]
fn a_control_socket_measures_a_toolbar_a_sheet_and_a_zoomed_page() {
    // The server takes the request and holds its answer.
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let app = tempfile::tempdir().unwrap();
    std::fs::write(app.path().join("app.json"), include_str!("app.json")).unwrap();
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

    // Page zoom scales the window and leaves every number as the page sees it.
    let window = Control::start(&host.executable, &[]);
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
