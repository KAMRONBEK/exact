#![cfg(target_os = "macos")]

use super::inline_observer as observer;
use exact_apple_tool::{build, simulator::Simulator, Result};
use std::fs;

#[test]
#[ignore = "taps a transformed button in a scrolling UIKit app"]
fn local_press_point() -> Result<()> {
    let fixture = tempfile::tempdir().map_err(|e| e.to_string())?;
    let dir = fixture.path();
    let source = dir.join("app.contract");
    fs::write(
        dir.join("app.json"),
        r#"{"app":{"id":"org.example.chart","name":"Chart"}}"#,
    )
    .map_err(|e| e.to_string())?;
    fs::write(&source, r#"component App:
  state point = "Waiting"
  action pick(e: MouseEvent):
    point = `${round(e.offsetX)},${round(e.offsetY)},${e.detail},${e.clientX > 0 && e.clientY > 0}`
  view:
    column:
      row width=320 height=240 overflow-x="scroll":
        box width=60 flex-shrink=0
        button press=pick width=200 height=100 box-sizing="border-box" border="6px solid red" scale=1.25 rotate="30deg" margin-top=60 flex-shrink=0 aria-label="Chart" testId="chart":
          text "Chart"
        box width=200 flex-shrink=0
      text point testId="point"
      button "Edge" press=pick testId="edge" -exact-hit-slop=20 width=100 height=48 margin-left=60 margin-top=32
"#).map_err(|e| e.to_string())?;
    let product = build::build_app_core_from(
        build::Options {
            simulator: true,
            development: true,
            reference: false,
        },
        "press-point",
        &source,
    )?;
    let device = Simulator::named(&format!("press-point-{}", std::process::id()))?;
    observer::install(&device.id, &product.bundle)?;
    let test = r#"
import XCTest

final class PressTests: XCTestCase {
  func testPoint() {
    let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")
    app.launch()
    defer { app.terminate() }
    let chart = app.buttons["chart"]
    XCTAssertTrue(chart.waitForExistence(timeout: 10), app.debugDescription)
    let original = chart.frame.midX
    let drag = chart.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
    drag.press(forDuration: 0.1, thenDragTo: drag.withOffset(CGVector(dx: -80, dy: 0)))
    XCTAssertLessThan(chart.frame.midX, original - 10)
    XCTAssertEqual(app.staticTexts["point"].label, "Waiting")
    // 40 points to the right of centre, scaled by 1.25 and rotated by 30 degrees.
    let centre = chart.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
    centre.withOffset(CGVector(dx: 43.3, dy: 25)).tap()
    let point = app.staticTexts["point"]
    XCTAssertTrue(point.waitForExistence(timeout: 5))
    print("PressTests observed", original, chart.frame.midX, point.label)
    let parts = point.label.split(separator: ",").map(String.init)
    XCTAssertEqual(parts.count, 4, app.debugDescription)
    guard parts.count == 4 else { return }
    XCTAssertEqual(Double(parts[0]) ?? -1, 134, accuracy: 1)
    XCTAssertEqual(Double(parts[1]) ?? -1, 44, accuracy: 1)
    XCTAssertEqual(parts.suffix(2), ["1", "true"])
    let edge = app.buttons["edge"]
    let left = edge.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.5))
    left.withOffset(CGVector(dx: -8, dy: 0)).tap()
    XCTAssertEqual(point.label, "-8,24,1,true")
    edge.press(forDuration: 1.2)
    XCTAssertEqual(point.label, "50,24,1,true")
  }
}
"#
    .replace("BUNDLE_ID", &product.identifier);
    observer::observe(&device.id, dir, &test, "PressTests")?;
    Ok(())
}
