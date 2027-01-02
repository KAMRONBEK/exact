//! Lines drawn by a box around a text in a window.
use super::*;

const PAGE: &str = r##"component Lines:
  state moved = false
  action move:
    moved = !moved
  view:
    column width=300 height=400 background-color="#ffffff":
      button "Move" press=move testId="move" height=40 color="#ffffff"
      column testId="box" width=300 height=100 font-size=60 padding-top=(moved ? 20 : 0) text-decoration=(moved ? "underline #ff0000" : "underline #00ff00"):
        text "HHH" width=200 height=50 font-size=20 color="#000000" text-decoration="underline #0000ff"WRAP
      column testId="day" color-scheme="light" background-color="#ffffff" width=300 height=100 font-size=60 text-decoration="underline":
        text "HHH" width=200 height=50 font-size=20 color="#00ff00" text-decoration="underline #0000ff"WRAP
      column testId="night" color-scheme="dark" background-color="#000000" width=300 height=100 font-size=60 text-decoration="underline":
        text "HHH" width=200 height=50 font-size=20 color="#00ff00" text-decoration="underline #0000ff"WRAP
"##;

#[test]
#[ignore = "draws underlines in a hidden AppKit window"]
fn the_line_of_a_box_follows_a_moving_text_and_the_scheme() {
    // Labels and shaped lines have painters of their own.
    for wrap in ["", r#" text-wrap-style="balance""#] {
        let app = tempfile::tempdir().unwrap();
        std::fs::write(
            app.path().join("app.json"),
            r#"{"app":{"id":"org.example.lines","name":"Lines"}}"#,
        )
        .unwrap();
        std::fs::write(app.path().join("app.contract"), PAGE.replace("WRAP", wrap)).unwrap();
        let cache = workspace_root().join("target/macos-lines");
        let host = exact_macos::build::build_or_stamp_dev_host(app.path(), &cache).unwrap();
        for scheme in ["light", "dark"] {
            let window = Control::start(&host.executable, &["--exact-appearance", scheme]);
            // The first point below the top of a box where one colour crosses the letters.
            let line = |id: &str, colour: [u8; 3]| {
                let layout = window.send(r#"{"op":"layout"}"#);
                let png = app.path().join("lines.png");
                let shot = window.send(&json!({"op": "snapshot", "path": png}).to_string());
                assert_eq!(shot["ok"], true, "{shot}");
                let picture = Picture::read(&png);
                let scale = picture.width as f64 / layout["width"].as_f64().unwrap();
                let top = node(&layout, id)["y"].as_f64().unwrap();
                (0..99).find(|y| {
                    let y = ((top + f64::from(*y) + 0.5) * scale) as usize;
                    (0..(20.0 * scale) as usize).all(|x| {
                        let pixel = picture.pixel(x, y);
                        pixel.iter().zip(colour).all(|(a, b)| a.abs_diff(b) < 48)
                    })
                })
            };
            let case = format!("{scheme}{wrap}");
            let rest = line("box", [0, 255, 0]).unwrap_or_else(|| panic!("no green line, {case}"));
            // The label colour over white and over black.
            for (id, ink) in [("day", [38; 3]), ("night", [217; 3])] {
                assert_eq!(line(id, ink), Some(rest), "{id}, {case}");
            }
            window.send(r#"{"op":"press","testId":"move"}"#);
            assert_eq!(line("box", [0, 0, 255]), Some(rest + 20), "red, {case}");
            assert_eq!(line("box", [0, 255, 0]), None, "green, {case}");
            window.close();
        }
    }
}

#[test]
#[ignore = "reads the pixels of a hidden AppKit window"]
fn a_strike_keeps_its_owners_font_and_colour() {
    let page = r##"component Lines:
  view:
    column width=300 height=620 background-color="#ffffff" font-size=48:
      column height=380 color="#00ff00":
        text "HHH" testId="single" height=65 text-decoration="line-through"
        column testId="nested" height=65 text-decoration="line-through":
          text "HHH" font-size=24 color="#000000"
        column testId="both" height=65 text-decoration="line-through":
          text "HHH" font-size=24 color="#000000" text-decoration="underline #0000ff"
        column testId="apart" height=65 position="relative" text-decoration="line-through":
          text "HHH" position="absolute" font-size=24 color="#000000"
        column testId="wrap" height=120 text-decoration="line-through":
          text "HHH HHH" width=65 font-size=24 color="#000000"
      column testId="reader" height=50 text-decoration="line-through #00ff00":
        text "[HHH](https://example.org/)" markup="markdown" data-markdown-links="true" user-select="text" font-size=24
      column testId="edge" height=60 padding-top=30 font-size=96 text-decoration="line-through #00ff00":
        text "HHHHHH" font-size=12 color="#000000"
      column testId="day" height=50 color-scheme="light" text-decoration="line-through":
        text "HHH" font-size=24 width=200 color="#00ff00" text-wrap-style="balance"
      column testId="night" height=50 color-scheme="dark" background-color="#000000" text-decoration="line-through":
        text "HHH" font-size=24 width=200 color="#00ff00" text-wrap-style="balance"
"##;
    for text in [
        page.replace(r#" text-wrap-style="balance""#, ""),
        page.to_owned(),
    ] {
        check_strikes(&text);
    }
}

fn check_strikes(page: &str) {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"org.example.lines","name":"Lines"},"data":["markdown-links"]}"#,
    )
    .unwrap();
    std::fs::write(app.path().join("app.contract"), page).unwrap();
    let cache = workspace_root().join("target/macos-strikes");
    let host = exact_macos::build::build_or_stamp_dev_host(app.path(), &cache).unwrap();
    let window = Control::start(&host.executable, &["--exact-appearance", "light"]);
    let layout = window.send(r#"{"op":"layout"}"#);
    let png = app.path().join("lines.png");
    let shot = window.send(&json!({"op": "snapshot", "path": png}).to_string());
    assert_eq!(shot["ok"], true, "{shot}");
    let picture = Picture::read(&png);
    window.close();
    let scale = picture.width as f64 / layout["width"].as_f64().unwrap();
    let rows = |id: &str, colour: [u8; 3]| {
        let top = (node(&layout, id)["y"].as_f64().unwrap() * scale).round() as usize;
        (0..(50.0 * scale) as usize)
            .filter(|y| {
                (0..(35.0 * scale) as usize).all(|x| {
                    picture
                        .pixel(x, top + y)
                        .iter()
                        .zip(colour)
                        .all(|(a, b)| a.abs_diff(b) < 64)
                })
            })
            .collect::<Vec<_>>()
    };
    let green = [0, 255, 0];
    let single = rows("single", green);
    let nested = rows("nested", green);
    let both = rows("both", green);
    let under = rows("both", [255, 0, 0]);
    let wrapped = rows("wrap", green);
    let reader = rows("reader", green);
    let edge = rows("edge", green);
    let day = rows("day", [38; 3]);
    let night = rows("night", [217; 3]);
    eprintln!("reader {reader:?}, edge {edge:?}, day {day:?}, night {night:?}");
    eprintln!(
        "single {single:?}, nested {nested:?}, both {both:?}, under {under:?}, wrapped {wrapped:?}"
    );
    assert!(!reader.is_empty(), "strike through selectable text");
    assert!(
        edge.iter().any(|y| (*y as f64) < 30.0 * scale),
        "strike above a small label"
    );
    assert!(!day.is_empty());
    assert_eq!(day, night);
    assert!(!single.is_empty());
    assert!(!nested.is_empty());
    assert_eq!(nested, both);
    assert!(under.first().unwrap() > nested.last().unwrap());
    assert!(rows("apart", green).is_empty());
    assert!(wrapped.starts_with(&nested) && wrapped.last().unwrap() > nested.last().unwrap());
}
