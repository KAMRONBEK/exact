//! Page menus in a release app.

use super::*;

#[test]
#[ignore = "drives two linked release apps on the iOS simulator"]
fn a_page_menu_shows_its_title_sections_and_order() -> exact_apple_tool::Result<()> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let compile = |name: &str, source: &str| {
        let path = dir.path().join(format!("{name}.contract"));
        fs::write(&path, source).map_err(|e| e.to_string())?;
        let options = Options {
            simulator: true,
            development: false,
            reference: false,
        };
        build::build_app_core_from(options, name, &path)
    };
    // The first choice turns a fixed order into an automatic one.
    let page = compile(
        "menu-page",
        r#"component App:
  state picked = "title"
  action pick(v: string):
    picked = v
  view:
    column width="100%" height="100%" justify-content="flex-end" padding=32:
      text picked
      button "Sort" popovertarget="m" menuOrder=(picked == "title" ? "fixed" : "automatic")
      column id="m" role="menu" popover="auto" aria-label=(picked == "title" ? "Sorting by title" : "Sorting by date"):
        column role="group" aria-label="Library":
          button "Title" press=pick("title") popovertarget="m" popovertargetaction="hide"
          button "Date" press=pick("date") popovertarget="m" popovertargetaction="hide"
"#,
    )?;
    // The title changes behind the open menu.
    let bar = compile(
        "menu-bar",
        r#"routes nav:
  home "/":
    book "/book"
component App:
  state picked = "none"
  state started = false
  state late = false
  task turn when started:
    after(6000, finish)
  action pick(v: string):
    picked = v
  action start:
    started = true
  action finish:
    late = true
  view:
    main width="100%" height="100%" navigationBack="back":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` width="100%" height="100%":
          header:
            h2 "Books"
            button "Sort" popovertarget="m"
          column id="m" role="menu" popover="auto" aria-label=(late ? "Late" : "Early"):
            column role="group" aria-label="Library":
              button "Title" press=pick("title") popovertarget="m" popovertargetaction="hide"
              button "Date" press=pick("date") popovertarget="m" popovertargetaction="hide"
          link href="/book" contextmenu=pick("aimed") contextPopover="card":
            text "Lake"
          column id="card" popover="auto" role="menu" aria-label="Place":
            column role="group" aria-label="Trips":
              button "Keep" press=pick("kept") popovertarget="card" popovertargetaction="hide"
              hr
              button "Drop" press=pick("dropped") popovertarget="card" popovertargetaction="hide"
            button popovertarget="inner":
              text "Collections"
            column id="inner" popover="auto" role="menu":
              button "Summer" press=pick("summer") popovertarget="inner" popovertargetaction="hide"
          button "Start" press=start
          text (late ? "late" : "early")
          text picked
"#,
    )?;
    let device = Simulator::named_for_automation(&format!("page-menu-{}", std::process::id()))?;
    for app in [&page, &bar] {
        device.install(app)?;
    }
    let test = format!(
        r#"import XCTest
final class Observe: XCTestCase {{
  @MainActor func testPageMenu() {{
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "{}")
    app.launch()
    for (written, name) in [(true, "title"), (false, "date")] {{
      let sort = app.buttons["Sort"]
      XCTAssertTrue(sort.waitForExistence(timeout: 10), "the button lost its own name")
      sort.tap()
      let (title, date) = (app.buttons["Title"], app.buttons["Date"])
      XCTAssertTrue(date.waitForExistence(timeout: 10))
      XCTAssertTrue(app.staticTexts["Sorting by \(name)"].exists, "\(name): \(app.debugDescription)")
      let library = app.staticTexts["Library"]
      XCTAssertTrue(library.exists, app.debugDescription)
      XCTAssertLessThan(library.frame.minY, min(title.frame.minY, date.frame.minY))
      XCTAssertEqual(title.frame.minY < date.frame.minY, written, name)
      date.tap()
      XCTAssertTrue(app.staticTexts["date"].waitForExistence(timeout: 10))
      XCTAssertTrue(date.waitForNonExistence(timeout: 10))
    }}
    let bar = XCUIApplication(bundleIdentifier: "{}")
    bar.launch()
    let sort = bar.navigationBars.buttons["Sort"]
    XCTAssertTrue(sort.waitForExistence(timeout: 10))
    bar.buttons["Start"].tap()
    sort.tap()
    XCTAssertTrue(bar.staticTexts["Early"].waitForExistence(timeout: 3), bar.debugDescription)
    XCTAssertTrue(bar.staticTexts["Library"].exists)
    XCTAssertTrue(bar.staticTexts["late"].waitForExistence(timeout: 10))
    XCTAssertTrue(bar.buttons["Date"].isHittable, "a new title closed the open menu")
    bar.buttons["Date"].tap()
    XCTAssertTrue(bar.staticTexts["date"].waitForExistence(timeout: 10))
    sort.tap()
    XCTAssertTrue(bar.staticTexts["Late"].waitForExistence(timeout: 10), bar.debugDescription)
    bar.buttons["Title"].tap()
    XCTAssertTrue(bar.staticTexts["title"].waitForExistence(timeout: 10))
    bar.links["Lake"].press(forDuration: 1.5)
    XCTAssertTrue(bar.buttons["Keep"].waitForExistence(timeout: 10), bar.debugDescription)
    XCTAssertTrue(bar.staticTexts["Place"].exists, bar.debugDescription)
    XCTAssertTrue(bar.staticTexts["Trips"].exists, bar.debugDescription)
    bar.buttons["Drop"].tap()
    XCTAssertTrue(bar.staticTexts["dropped"].waitForExistence(timeout: 10))
  }}
}}"#,
        page.identifier, bar.identifier
    );
    ui::run_xctest(&device, "testPageMenu", &test)
}

#[test]
#[ignore = "drives a linked release app on the iOS simulator"]
fn rows_and_a_button_open_one_menu_around_the_pages() -> exact_apple_tool::Result<()> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = dir.path().join("shared-menu.contract");
    let assets = dir.path().join("assets");
    fs::create_dir(&assets).unwrap();
    fs::copy(
        repo_root().join("apps/apple-images/assets/sample.png"),
        assets.join("mark.png"),
    )
    .unwrap();
    fs::write(
        &path,
        r#"routes nav:
  home "/"
  detail "/detail"
component App:
  state aimed = "All"
  state last = "none"
  action aim(id: string):
    aimed = id
  action move(list: string):
    last = `${aimed} to ${list}`
  view:
    main width="100%" height="100%" navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` width="100%" height="100%" padding=32 gap=16:
          for id in ["First", "Second"] key=id:
            link href="/detail" contextmenu=aim(id) contextPopover="rows":
              text id
          button "Move" popovertarget="rows"
          text last
      column id="rows" popover="auto" role="menu":
        button "Open" press=move("open") popovertarget="rows" popovertargetaction="hide"
        column role="group" aria-label="Lists":
          button aria-label="Inbox" press=move("inbox") popovertarget="rows" popovertargetaction="hide":
            image "assets/mark.png" alt="Mark" width=40 height=20
            text "Inbox"
          button "Later" press=move("later") popovertarget="rows" popovertargetaction="hide"
"#,
    )
    .map_err(|e| e.to_string())?;
    let options = Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let app = build::build_app_core_from(options, "shared-menu", &path)?;
    let device = Simulator::named_for_automation(&format!("shared-menu-{}", std::process::id()))?;
    device.install(&app)?;
    let test = format!(
        r#"import XCTest
final class Observe: XCTestCase {{
  @MainActor func testSharedMenu() throws {{
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "{}")
    app.launch()
    let move = app.buttons["Move"]
    XCTAssertTrue(move.waitForExistence(timeout: 10), app.debugDescription)
    for (row, choice, result) in [
      (nil, "Later", "All to later"), ("Second", "Inbox", "Second to inbox"),
      ("First", "Open", "First to open"), (nil, "Inbox", "First to inbox"),
    ] {{
      if let row {{ app.links[row].press(forDuration: 1.5) }} else {{ move.tap() }}
      let item = app.buttons[choice]
      XCTAssertTrue(item.waitForExistence(timeout: 10), "\(result): \(app.debugDescription)")
      XCTAssertTrue(app.staticTexts["Lists"].exists, "\(result): \(app.debugDescription)")
      if choice == "Inbox" {{
        // The middle half of the mark is red. Read it in both the pull-down and the link menu.
        let shot = item.screenshot().image
        let w = Int(shot.size.width), h = Int(shot.size.height)
        let context = try XCTUnwrap(CGContext(
          data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 4 * w,
          space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        context.draw(try XCTUnwrap(shot.cgImage), in: CGRect(origin: .zero, size: shot.size))
        let pixels = context.data!.assumingMemoryBound(to: UInt8.self)
        let red = stride(from: 0, to: 4 * w * h, by: 4).filter {{
          pixels[$0] > 200 && pixels[$0 + 1] < 60 && pixels[$0 + 2] < 60
        }}
        XCTAssertGreaterThan(red.count, 20, "missing picture in \(result)")
      }}
      item.tap()
      XCTAssertTrue(app.staticTexts[result].waitForExistence(timeout: 10), app.debugDescription)
      XCTAssertTrue(item.waitForNonExistence(timeout: 10))
    }}
  }}
}}"#,
        app.identifier
    );
    ui::run_xctest(&device, "testSharedMenu", &test)
}

#[test]
#[ignore = "drives a linked release app on the iOS simulator"]
fn a_menu_row_opens_the_dialog_of_its_page() -> exact_apple_tool::Result<()> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = dir.path().join("menu-dialog.contract");
    fs::write(
        &path,
        r#"routes nav:
  item "/" Item
    detail "/item/:id" Detail
component App:
  view:
    main width="100%" height="100%" navigationBack="back":
      outlet
component Item:
  view:
    Page(id="1")
component Detail(id: string):
  view:
    Page(id=id)
component Page(id: string):
  state last = "kept"
  action remove:
    last = "deleted"
  action rename:
    last = "renaming"
  action work:
    last = "work"
  action home:
    last = "home"
  view:
    column width="100%" height="100%" padding=32 gap=16:
      header:
        h1 `Item ${id}`
        button "Bar" popovertarget="bar"
      column id="bar" popover="auto" role="menu":
        button "Delete from bar" commandfor="confirm" command="show-modal" destructive=true
      button "Options" popovertarget="options"
      column id="options" popover="auto" role="menu":
        button "Rename" press=rename commandfor="rename" command="show-modal"
        button "Move" commandfor="move" command="show-modal"
        column role="group" aria-label="Danger":
          button "Delete" commandfor="confirm" command="show-modal" destructive=true
      link "Next" href="/item/2"
      text `${id} ${last}`
      dialog id="confirm" role="alertdialog" aria-label=`Delete item ${id}?`:
        text "It cannot be undone."
        button "Keep" commandfor="confirm" command="close"
        button "Remove" commandfor="confirm" command="close" press=remove destructive=true
      dialog id="rename" aria-label="Rename" padding=32:
        text `New name for ${id}, ${last}`
        button "Done" commandfor="rename" command="close"
      dialog id="move" role="alertdialog" aria-label="Move":
        button "To work" commandfor="move" command="close" press=work
        button "To home" commandfor="move" command="close" press=home
"#,
    )
    .map_err(|e| e.to_string())?;
    let options = Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let app = build::build_app_core_from(options, "menu-dialog", &path)?;
    let device = Simulator::named_for_automation(&format!("menu-dialog-{}", std::process::id()))?;
    device.install(&app)?;
    let test = format!(
        r#"import XCTest
final class Observe: XCTestCase {{
  @MainActor func testMenuDialog() {{
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "{}")
    app.launch()
    func tap(_ name: String) {{
      let button = app.buttons.matching(identifier: name).allElementsBoundByIndex.last {{ $0.isHittable }}
        ?? app.buttons[name].firstMatch
      XCTAssertTrue(button.waitForExistence(timeout: 10), "\(name): \(app.debugDescription)")
      button.tap()
    }}
    func shows(_ text: String) {{
      XCTAssertTrue(
        app.staticTexts[text].waitForExistence(timeout: 10), "\(text): \(app.debugDescription)")
    }}
    for id in ["1", "2"] {{
      shows("\(id) kept")
      for (opener, row) in [("Bar", "Delete from bar"), ("Options", "Delete")] {{
        tap(opener)
        tap(row)
        let alert = app.alerts["Delete item \(id)?"]
        XCTAssertTrue(alert.waitForExistence(timeout: 10), "\(row): \(app.debugDescription)")
        XCTAssertFalse(app.buttons[row].exists && opener == "Bar", "the menu stayed open")
        alert.buttons[opener == "Bar" ? "Keep" : "Remove"].tap()
        XCTAssertTrue(alert.waitForNonExistence(timeout: 10))
        shows(opener == "Bar" ? "\(id) kept" : "\(id) deleted")
      }}
      tap("Options")
      tap("Rename")
      shows("New name for \(id), renaming")
      tap("Done")
      tap("Options")
      tap("Move")
      let sheet = app.sheets["Move"]
      XCTAssertTrue(sheet.waitForExistence(timeout: 10), app.debugDescription)
      XCTAssertLessThan(
        sheet.frame.midY, app.frame.midY - 40, "the sheet is not at the menu's button")
      sheet.buttons["To work"].tap()
      shows("\(id) work")
      if id == "1" {{ app.links["Next"].tap() }}
    }}
  }}
}}"#,
        app.identifier
    );
    ui::run_xctest(&device, "testMenuDialog", &test)
}

#[test]
#[ignore = "drives a linked release app on the iOS simulator"]
fn a_page_menu_opens_a_submenu_and_keeps_it_current() -> exact_apple_tool::Result<()> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = dir.path().join("submenu.contract");
    fs::write(
        &path,
        r#"component App:
  state picked = "none"
  state started = false
  state late = false
  task turn when started:
    after(8000, finish)
  action move(deck: string):
    picked = deck
  action start:
    started = true
  action finish:
    late = true
  view:
    column width="100%" height="100%" padding=32 gap=16:
      button "Start" press=start
      button "Actions" popovertarget="card-menu"
      column id="card-menu" popover="auto" role="menu" aria-label="Card options":
        button "Copy" press=move("copy") popovertarget="card-menu" popovertargetaction="hide"
        button popovertarget="deck-menu":
          image (late ? "symbol:star" : "symbol:bookmark")
          text "Move to deck"
        button "Archive" popovertarget="archive-menu" disabled=true
      column id="deck-menu" popover="auto" role="menu" aria-label="Move to deck":
        button "Core" press=move("core") popovertarget="deck-menu" popovertargetaction="hide"
        button (late ? "Level 3" : "Level 4") press=move(late ? "three" : "four") popovertarget="card-menu" popovertargetaction="hide"
      column id="archive-menu" popover="auto" role="menu":
        button "Old" press=move("old") popovertarget="archive-menu" popovertargetaction="hide"
      text (late ? "late" : "early")
      text picked
"#,
    )
    .map_err(|e| e.to_string())?;
    let options = Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let app = build::build_app_core_from(options, "submenu", &path)?;
    let device = Simulator::named_for_automation(&format!("submenu-{}", std::process::id()))?;
    device.install(&app)?;
    let test = format!(
        r#"import XCTest
final class Observe: XCTestCase {{
  @MainActor func testSubmenu() {{
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "{}")
    app.launch()
    func tap(_ name: String) {{
      let button = app.buttons[name].firstMatch
      XCTAssertTrue(button.waitForExistence(timeout: 10), "\(name): \(app.debugDescription)")
      button.tap()
    }}
    func shows(_ text: String) {{
      XCTAssertTrue(
        app.staticTexts[text].waitForExistence(timeout: 10), "\(text): \(app.debugDescription)")
    }}
    tap("Actions")
    XCTAssertTrue(app.buttons["Archive"].waitForExistence(timeout: 10), app.debugDescription)
    XCTAssertFalse(app.buttons["Archive"].isEnabled, "a disabled submenu opens")
    tap("Move to deck")
    tap("Core")
    shows("core")
    tap("Start")
    tap("Actions")
    tap("Move to deck")
    XCTAssertTrue(app.buttons["Level 4"].waitForExistence(timeout: 5), app.debugDescription)
    shows("late")
    tap("Level 3")
    shows("three")
    XCTAssertTrue(app.buttons["Copy"].waitForNonExistence(timeout: 10))
  }}
}}"#,
        app.identifier
    );
    ui::run_xctest(&device, "testSubmenu", &test)
}

#[test]
#[ignore = "drives the native menu on the iOS simulator"]
fn filters_stay_open_across_accepted_changes() -> exact_apple_tool::Result<()> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = dir.path().join("app.contract");
    fs::write(
        &path,
        r#"component App:
  state unseen = false
  state learning = false
  state zoom = 0
  action increase:
    zoom = zoom + 1
  action toggleUnseen:
    unseen = !unseen
  action toggleLearning:
    learning = !learning
  action reset:
    zoom = 0
    unseen = false
    learning = false
  view:
    column width="100%" height="100%" padding=32:
      for id in ["one"] key=id:
        column:
          button "Filters" popovertarget=`filters-${id}`
          column id=`filters-${id}` popover="auto" role="menu":
            if !learning:
              button "Unseen" role="menuitemcheckbox" aria-checked=unseen press=toggleUnseen
            button "Learning" role="menuitemcheckbox" aria-checked=learning press=toggleLearning
            button "Increase" role="menuitem" press=increase disabled=(zoom == 2)
            button "Reset" press=reset popovertarget=`filters-${id}` popovertargetaction="hide"
      text (zoom == 0 ? "Normal" : zoom == 1 ? "Larger" : "Largest")
      text (unseen ? "On" : "Off")
      text (learning ? "Studying" : "All")
"#,
    )
    .map_err(|e| e.to_string())?;
    let app = build::build_app_core_from(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        "menu-filters",
        &path,
    )?;
    let device =
        Simulator::named_for_automation(&format!("k-menu-choices-{}", std::process::id()))?;
    device.install(&app)?;
    let test = format!(
        r#"import XCTest
final class Observe: XCTestCase {{
  @MainActor func testFilters() {{
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "{}")
    app.launch()
    let filters = app.buttons["Filters"]
    XCTAssertTrue(filters.waitForExistence(timeout: 10))
    filters.tap()
    let unseen = app.buttons["Unseen"]
    XCTAssertTrue(unseen.waitForExistence(timeout: 10))
    for state in ["On", "Off", "On"] {{
      unseen.tap()
      XCTAssertTrue(app.staticTexts[state].waitForExistence(timeout: 10), app.debugDescription)
    }}
    let learning = app.buttons["Learning"]
    learning.tap()
    XCTAssertTrue(unseen.waitForNonExistence(timeout: 10))
    XCTAssertTrue(learning.isHittable)
    app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.9)).tap()
    XCTAssertTrue(learning.waitForNonExistence(timeout: 10))
    XCTAssertTrue(app.staticTexts["Studying"].exists && app.staticTexts["On"].exists)
    filters.tap()
    let reset = app.buttons["Reset"]
    XCTAssertTrue(reset.waitForExistence(timeout: 10))
    let increase = app.buttons["Increase"]
    for size in ["Larger", "Largest"] {{
      XCTAssertTrue(increase.isEnabled)
      XCTAssertFalse(increase.isSelected)
      increase.tap()
      XCTAssertTrue(app.staticTexts[size].waitForExistence(timeout: 10), app.debugDescription)
    }}
    XCTAssertTrue(increase.wait(for: \.isEnabled, toEqual: false, timeout: 10))
    XCTAssertTrue(increase.exists)
    reset.tap()
    XCTAssertTrue(reset.waitForNonExistence(timeout: 10))
    XCTAssertTrue(app.staticTexts["Normal"].exists)
    XCTAssertTrue(app.staticTexts["Off"].exists && app.staticTexts["All"].exists)
  }}
}}"#,
        app.identifier
    );
    ui::run_xctest(&device, "testFilters", &test)
}
