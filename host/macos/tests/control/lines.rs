//! The underline of a box around a text, in the pictures of a window.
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
