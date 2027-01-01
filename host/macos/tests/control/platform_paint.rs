use crate::{exercise_window, workspace_root};
use std::fs;

#[test]
#[ignore = "resolves class colours in an offscreen AppKit window"]
fn a_name_alone_repaints_inherited_ink_and_the_box() {
    check_paint(true);
    check_paint(false);
}

fn check_paint(shaped: bool) {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.board","name":"Board"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.forma"),
        "forma Board\ntheme\n  dot = -exact-platform-color(macos systemTealColor, #ff00ff)\n  line = -exact-platform-color(macos systemOrangeColor, #ff00ff)\n",
    )
    .unwrap();
    let source = r##"component Board:
  state swap = false
  action flip:
    swap = !swap
  view:
    column color=(swap ? "line" : "dot"):
      text testId="words" color="#000000" font-size=30:
        text "Grid" background-color=(swap ? "line" : "dot")
        text " and "
        text "dots" background-color="line"
      text testId="wrapped" font-size=30 color="#000000":
        text background-color="dot":
          text "Grid"
          text " dots" background-color="line"
      text testId="short" font-size=30 color="#000000":
        text "I" font-size=60 background-color="dot"
      text testId="literal" font-size=30 color="#000000":
        text background-color="#ff00ff":
          text "Grid"
          text " dots" background-color="#00ffff"
      button "Literal" color="#123456" testId="literalTitle" press=flip
      button "Accent" color="-exact-platform-color(macos controlAccentColor, #ff00ff)" testId="accentTitle" font-size=20 press=flip
      button buttonStyle="plain" flex-direction="column" testId="stack" press=flip:
        text "Title" font-size=20 color="dot"
        text "Subtitle" font-size=18 color="line"
      text "Inherited" testId="ink"
      text testId="runs" font-size=30:
        text "Nested "
        text "Orange" color="line"
      text "Direct" testId="direct" font-size=30 background-color="line" color="-exact-platform-color(macos systemTealColor, #ff00ff)"
      text "Board" testId="under" font-size=30 color="#000000" text-decoration-line="underline" text-decoration-color=(swap ? "dot" : "line")
      box width=120 height=40 testId="single" background-image="linear-gradient(to right, dot 25%, white 75%)"
      box width=120 height=40 testId="double" background-image=(swap ? "linear-gradient(to right, line 25%, dot 75%)" : "linear-gradient(to right, dot 25%, line 75%)")
      box width=120 height=40 testId="circle" background-image="radial-gradient(circle 40px, dot 25%, white 75%)"
      box width=120 height=40 testId="pair" background-image="radial-gradient(circle 40px, dot 25%, line 75%)"
      box width=120 height=40 testId="flat" background-image="radial-gradient(0px 10px, dot, line)"
      box width=120 height=40 testId="accent" background-image="linear-gradient(to right, -exact-platform-color(macos controlAccentColor, #00ff00), transparent)"
      box height=42 testId="fill" background-color=(swap ? "dot" : "line")
      box height=42 testId="fixed" background-color="#ff00ff"
      button "Switch" testId="flip" press=flip
"##;
    let mut source = if shaped {
        source.replace(
            "font-size=30",
            r#"font-size=30 text-wrap-style="balance" width=240"#,
        )
    } else {
        source.replace(r#"testId="words""#, r#"testId="words" user-select="text""#)
    };
    let styles = [
        "plain",
        "gray",
        "tinted",
        "filled",
        "borderless",
        "bordered",
        "bordered-tinted",
        "bordered-prominent",
        "glass",
        "prominent-glass",
        "clear-glass",
        "prominent-clear-glass",
    ];
    for (index, style) in styles.iter().enumerate() {
        if index % 3 == 0 {
            source.push_str("      row:\n");
        }
        source.push_str(&format!(
            r#"        button testId="style{index}" buttonStyle="{style}" press=flip color=(swap ? "line" : "dot"):
          image "symbol:star-fill"
          text "Grid" font-size=20
"#
        ));
    }
    fs::write(app.join("app.contract"), source).unwrap();
    let output = if shaped {
        "target/macos-platform-paint"
    } else {
        "target/macos-label-paint"
    };
    exercise_window(
        app,
        &workspace_root().join(output),
        "Board",
        include_str!("PlatformPaintWindow.swift"),
        false,
    );
}

#[test]
#[ignore = "reads shaped word backgrounds in an offscreen AppKit window"]
fn shaped_words_without_platform_colours() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.grid","name":"Grid"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r##"component Grid:
  view:
    column:
      text testId="literal" text-wrap-style="balance" width=240 font-size=30:
        text background-color="#ff00ff":
          text "Grid"
          text " dots" background-color="#00ffff"
"##,
    )
    .unwrap();
    exercise_window(
        app,
        &workspace_root().join("target/macos-word-paint"),
        "Grid",
        r#"
extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    func fail(_ message: String) -> Never {
      FileHandle.standardError.write(Data(message.utf8))
      exit(1)
    }
    guard let window, let host = sessionView else { fail("missing session") }
    window.layoutIfNeeded()
    window.displayIfNeeded()
    guard let id = host.testIds.first(where: { $0.value == "literal" })?.key else { fail("missing id") }
    guard let view = host.views[id] as? MacGlyphTextView else { fail("missing shaped text") }
    view.updateLayer()
    guard let contents = view.layer?.contents else { fail("no bitmap") }
    let text = NSMutableAttributedString(
      string: "Grid dots", attributes: [.font: NSFont.systemFont(ofSize: 30)])
    text.addAttribute(.backgroundColor, value: NSColor.magenta, range: NSRange(location: 0, length: 4))
    text.addAttribute(.backgroundColor, value: NSColor.cyan, range: NSRange(location: 4, length: 5))
    let label = NSTextField(labelWithAttributedString: text)
    label.sizeToFit()
    let reference = label.bitmapImageRepForCachingDisplay(in: label.bounds)!
    label.cacheDisplay(in: label.bounds, to: reference)
    for image in [reference.cgImage!, contents as! CGImage] {
      let (w, h) = (image.width, image.height)
      let ctx = CGContext(
        data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
        space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
      ctx.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
      let pixels = ctx.data!.assumingMemoryBound(to: UInt8.self)
      var pink = [Int]()
      var cyan = [Int]()
      // AppKit can lighten the label's magenta to #ff40ff.
      for i in 0..<(w * h) {
        let p = pixels.advanced(by: i * 4)
        guard p[2] > 240 && p[3] == 255 else { continue }
        if p[0] > 240 && p[1] < 75 { pink.append(i % w) }
        if p[1] > 240 && p[0] < 75 { cyan.append(i % w) }
      }
      if pink.count < 100 || cyan.count < 100 || pink.max()! >= cyan.min()! {
        fail("Grid \(pink.count), dots \(cyan.count), width \(w)")
      }
    }
  }
}
"#,
        false,
    );
}

#[test]
#[ignore = "compares Metal with AppKit in offscreen windows"]
fn the_uniform_renderer_matches_named_lines_and_gradient_stops() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.forma"),
        "forma Board\ntheme\n  dot = -exact-platform-color(macos systemTealColor, #ff00ff)\n  edge = -exact-platform-color(macos systemOrangeColor, #ff00ff)\n",
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r##"component Board:
  state swap = false
  action flip:
    swap = !swap
  view:
    column:
      text "Board" testId="under" width=180 font-size=48 text-wrap-style="balance" color="#000000" text-decoration-line="underline" text-decoration-color=(swap ? "edge" : "dot")
      text "Grid" testId="strike" width=180 font-size=48 text-wrap-style="balance" color="#000000" text-decoration-line="line-through" text-decoration-color="edge"
      box width=121 height=40 testId="wide" background-image="linear-gradient(to right, dot 25%, color(display-p3 1 0 0) 75%)"
      box width=121 height=40 testId="red" background-image="linear-gradient(to right, black, red 25%)"
      box width=121 height=40 testId="layers" background-image="radial-gradient(circle 40px, edge 25%, transparent 75%), linear-gradient(to right, dot, dot)"
      box width=121 height=40 testId="flat" background-image="radial-gradient(0px 10px, dot, edge)"
      button "Switch" testId="flip" press=flip
"##,
    )
    .unwrap();
    let draw = |renderer: &str| {
        let mut manifest = serde_json::json!({
            "app": {"id":"org.example.board", "name":"Board"},
            "host": {"macos":{"workerEngine":false}}
        });
        if renderer == "uniform" {
            manifest["renderer"] = renderer.into();
        }
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        let home = exercise_window(
            app,
            &workspace_root().join(format!("target/macos-{renderer}-lines")),
            "Board",
            include_str!("NamedLines.swift"),
            false,
        );
        fs::read(home.path().join("samples")).unwrap()
    };
    let native = draw("native");
    let uniform = draw("uniform");
    assert_eq!(native.len(), 8 * 4 * 4);
    assert_eq!(native.len(), uniform.len());
    for (index, (a, b)) in native
        .chunks_exact(4)
        .zip(uniform.chunks_exact(4))
        .enumerate()
    {
        assert!(
            a.iter().zip(b).all(|(x, y)| x.abs_diff(*y) <= 3),
            "Display P3 ramp sample {index}: AppKit {a:?}, Metal {b:?}"
        );
    }
}
