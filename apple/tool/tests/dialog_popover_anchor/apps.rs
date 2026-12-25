use exact_apple_tool::{build, simulator::Simulator, Result};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
};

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

#[test]
#[ignore = "drives two linked release apps on the iOS simulator"]
fn a_dialog_that_fills_the_page_starts_where_the_page_does() -> Result<()> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let device = Simulator::named_for_automation(&format!("dialog-fills-{}", std::process::id()))?;
    let mut apps = Vec::new();
    for (name, fit) in [
        ("dialog-auto", ""),
        ("dialog-cover", r#" viewport-fit="cover""#),
    ] {
        let source = format!(
            r##"component App:
  view:
    main{fit} width="100%" height="100%":
      text "Page"
      button "Open" commandfor="settings" command="show-modal" margin-top=200
      dialog id="settings" aria-label="Settings" position="absolute" inset=0 width="100%" height="100%" max-width="100%" max-height="100%" background-color="#ffeecc":
        button "Done" commandfor="settings" command="close"
"##
        );
        let path = dir.path().join(format!("{name}.contract"));
        fs::write(&path, source).map_err(|e| e.to_string())?;
        let options = build::Options {
            simulator: true,
            development: false,
            reference: false,
        };
        let app = build::build_app_core_from(options, name, &path)?;
        device.install(&app)?;
        apps.push(format!("{:?}", app.identifier));
    }
    let test = format!(
        r#"import XCTest
final class Observe: XCTestCase {{
  @MainActor func testDialogTop() {{
    for id in [{}] {{
      let app = XCUIApplication(bundleIdentifier: id)
      app.launch()
      XCTAssertTrue(app.buttons["Open"].waitForExistence(timeout: 10))
      let top = app.staticTexts["Page"].frame.minY
      app.buttons["Open"].tap()
      let done = app.buttons["Done"]
      XCTAssertTrue(done.waitForExistence(timeout: 10))
      let level = NSPredicate {{ _, _ in abs(done.frame.minY - top) < 1 }}
      wait(for: [expectation(for: level, evaluatedWith: nil)], timeout: 5)
    }}
  }}
}}"#,
        apps.join(", ")
    );
    super::ui::run_xctest(&device, "testDialogTop", &test)
}

/// Hold the app's request for rows until the UI test names a change.
fn serve_rows(listener: TcpListener) -> std::io::Result<()> {
    let (mut held, mut answer) = (None, None);
    for socket in listener.incoming() {
        let mut socket = socket?;
        let mut lines = BufReader::new(&socket).lines();
        let request = lines.next().transpose()?.unwrap_or_default();
        while lines.next().transpose()?.is_some_and(|l| !l.is_empty()) {}
        let reply = |socket: &mut TcpStream, body: &str| {
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/json\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
        match request.split(' ').nth(1) {
            Some("/rows") => held = Some(socket),
            Some("/move") => {
                answer = Some(r#"{"ids":["B","A"]}"#);
                reply(&mut socket, "{}")?;
            }
            Some("/remove") => {
                answer = Some(r#"{"ids":["A"]}"#);
                reply(&mut socket, "{}")?;
            }
            _ => return Err(std::io::Error::other(format!("unexpected {request:?}"))),
        }
        if let (Some(app), Some(body)) = (&mut held, answer) {
            reply(app, body)?;
            (held, answer) = (None, None);
        }
    }
    Ok(())
}

#[test]
#[ignore = "drives a linked release app on the iOS simulator"]
fn a_release_app_keeps_an_open_row_menu_with_its_row() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    std::thread::spawn(move || serve_rows(listener).unwrap());
    let source = r#"type Rows = {
  ids: string[],
}
source fetchRows() -> Rows:
  url "http://ADDRESS/rows"
component App:
  resource change = fetchRows() as shape Rows else empty()
  state saved = "none"
  derive rows = pending(change) ? ["A", "B"] : change.ids
  action save(id: string):
    saved = `${id} from ${rows.join("")}`
  view:
    column width="100%" height="100%" align-items="center" justify-content="center" gap=12:
      for id in rows key=id:
        row gap=12:
          text id testId=`row-${id}`
          button "More" popovertarget=`menu-${id}` testId=`more-${id}`
          column id=`menu-${id}` popover="auto" role="menu":
            button "Save" press=save(id) popovertarget=`menu-${id}` popovertargetaction="hide"
      text `rows ${rows.join("")}` testId="rows"
      text `saved ${saved}` testId="saved"
"#
    .replace("ADDRESS", &address.to_string());
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = dir.path().join("row-menu.contract");
    fs::write(&path, source).map_err(|e| e.to_string())?;
    let options = build::Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let app = build::build_app_core_from(options, "row-menu", &path)?;
    let device = Simulator::named_for_automation(&format!("row-menu-{}", std::process::id()))?;
    device.install(&app)?;
    let test = format!(
        r#"import XCTest
final class Observe: XCTestCase {{
  @MainActor func testRowMenu() throws {{
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "{}")
    let save = app.buttons["Save"]
    func reads(_ id: String, _ text: String) {{
      let label = app.staticTexts[id]
      let match = NSPredicate {{ _, _ in label.exists && label.label == text }}
      wait(for: [expectation(for: match, evaluatedWith: nil)], timeout: 20)
    }}
    // The rows change only after the menu is open over the old rows.
    func open(thenChange change: String, to rows: String) throws {{
      app.launch()
      XCTAssertTrue(app.buttons["more-B"].waitForExistence(timeout: 20))
      app.buttons["more-B"].tap()
      XCTAssertTrue(save.waitForExistence(timeout: 20))
      reads("rows", "rows AB")
      _ = try Data(contentsOf: URL(string: "http://{address}/\(change)")!)
      reads("rows", rows)
    }}
    try open(thenChange: "move", to: "rows BA")
    save.tap()
    reads("saved", "saved B from BA")
    app.terminate()
    try open(thenChange: "remove", to: "rows A")
    XCTAssertTrue(save.waitForNonExistence(timeout: 20))
    reads("saved", "saved none")
  }}
}}"#,
        app.identifier
    );
    super::ui::run_xctest(&device, "testRowMenu", &test)
}
