use exact_apple_tool::{build, simulator::Simulator, Result};
use std::fs;

/// Mutations of the placement file with the check that refuses each.
pub fn side_seeds(subject: &str) -> Vec<(&'static str, String, &'static str)> {
    vec![
        (
            "any",
            subject.replace(
                "let arrows = Self.direction(side, rect, safe, size)",
                "let arrows = UIPopoverArrowDirection.any",
            ),
            "center 4",
        ),
        (
            "forced",
            subject.replace(
                "let needed = (vertical ? size.height : size.width) + 23",
                "let needed: CGFloat = -10000",
            ),
            "adaptive 3",
        ),
        (
            "frozen",
            subject
                .replace(
                    "place = { [weak self,",
                    "place = { [openingBounds = container.bounds, weak self,",
                )
                .replace("container.bounds.inset(by:", "openingBounds.inset(by:"),
            "narrow window",
        ),
        (
            "clipped",
            subject.replace("        popover.sourceView = nil\n", ""),
            "moved clipped word",
        ),
    ]
}

#[test]
#[ignore = "drives two linked release apps on the iOS simulator"]
fn release_apps_open_a_menu_and_a_panel_with_position_area() -> Result<()> {
    let menu = r#"component App:
  state result = "ready"
  action save:
    result = "saved"
  view:
    column width="100%" height="100%" align-items="center" justify-content="center":
      button "Actions" popovertarget="actions"
      text result
      column id="actions" popover="auto" role="menu" position-area="right span-bottom":
        button "Save" press=save popovertarget="actions" popovertargetaction="hide"
"#;
    // UIKit opens this panel above the word on its own. The press picks the other side.
    let panel = r#"component App:
  state below = false
  action turn:
    below = true
  view:
    column width="100%" height="100%" align-items="center" justify-content="center":
      button "Word" press=turn popovertarget="definition"
      column id="definition" popover="auto" position-area=(below ? "bottom" : "top") width=220 height=140:
        text "Tokyo"
"#;
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let build = |name: &str, source: &str| {
        let path = dir.path().join(format!("{name}.contract"));
        fs::write(&path, source).map_err(|e| e.to_string())?;
        let options = build::Options {
            simulator: true,
            development: false,
            reference: false,
        };
        build::build_app_core_from(options, name, &path)
    };
    let menu = build("position-menu", menu)?;
    let panel = build("position-panel", panel)?;
    let device = Simulator::named_for_automation(&format!("position-area-{}", std::process::id()))?;
    device.install(&menu)?;
    device.install(&panel)?;
    let test = format!(
        r#"import XCTest
final class Observe: XCTestCase {{
  @MainActor func testPositionArea() {{
    continueAfterFailure = false
    let menu = XCUIApplication(bundleIdentifier: "{}")
    menu.launch()
    XCTAssertTrue(menu.buttons["Actions"].waitForExistence(timeout: 10))
    menu.buttons["Actions"].tap()
    XCTAssertTrue(menu.buttons["Save"].waitForExistence(timeout: 10))
    menu.buttons["Save"].tap()
    XCTAssertTrue(menu.staticTexts["saved"].waitForExistence(timeout: 10))
    let app = XCUIApplication(bundleIdentifier: "{}")
    app.launch()
    let word = app.buttons["Word"]
    XCTAssertTrue(word.waitForExistence(timeout: 10))
    let bottom = word.frame.maxY
    word.tap()
    let panel = app.staticTexts["Tokyo"]
    XCTAssertTrue(panel.waitForExistence(timeout: 10))
    let below = NSPredicate {{ _, _ in panel.frame.minY >= bottom }}
    wait(for: [expectation(for: below, evaluatedWith: nil)], timeout: 10)
  }}
}}"#,
        menu.identifier, panel.identifier
    );
    super::ui::run_xctest(&device, "testPositionArea", &test)
}
