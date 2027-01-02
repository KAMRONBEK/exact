use super::*;

pub(super) mod faces;

#[test]
#[ignore = "checks incremental placement in a native AppKit window"]
fn repainting_a_mounted_container_leaves_its_children_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("app.contract"),
        r##"component Panel:
  state shifted = false
  state tinted = false
  state count = 100
  action shift:
    shifted = true
  action tint:
    tinted = !tinted
  action expand:
    count = 800
  view:
    column width=320 height=900:
      button testId="expand" press=expand:
        text "More"
      button testId="tint" press=tint:
        text (tinted ? "Reset" : "Color")
      button testId="shift" press=shift:
        text (shifted ? "Moved" : "Move")
      column width=300 height=800 margin-left=(shifted ? 1 : 0) background-color=(tinted ? "#234567" : "#e1e1e1"):
        for i in range(count) key=i:
          box width=120 height=1 background-color="#555555"
"##,
    )
    .unwrap();
    let output = workspace_root().join("target/macos-container-paint");
    let app = build_app(root, &release_in(output)).unwrap();
    let mut work = Vec::new();
    for (script, rows, caption) in [
        ("press:tint", 100, "Reset"),
        ("press:expand;press:tint", 800, "Reset"),
        ("press:shift", 100, "Moved"),
        ("press:expand;press:shift", 800, "Moved"),
    ] {
        let report =
            run_with_probe_and_script(&app.executable, &root.join("paint.json"), Some(script));
        assert!(probe_texts(&report).contains(&caption));
        assert!(report["view_count"].as_u64().unwrap() >= rows);
        work.push(report["last_apply_placements"].as_u64().unwrap());
    }
    assert_eq!(
        work,
        [2, 2, 2, 2],
        "only the button and the panel need placement"
    );
}

#[test]
#[ignore = "checks a moving document in an AppKit window"]
fn a_scroll_column_moves_its_rows_together() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("app.contract"),
        r##"component Document:
  state shifted = false
  state count = 100
  state extra = false
  state hit = false
  action point(over: bool):
    hit = over
  action shift:
    shifted = !shifted
  action expand:
    count = 800
  action toggle:
    extra = !extra
  view:
    column width=390 height=620:
      button testId="expand" press=expand:
        text "More"
      button testId="shift" press=shift:
        text (shifted ? "Moved" : "Move")
      button testId="toggle" press=toggle:
        text (hit ? "Hit" : "Toggle")
      scroll width=390 height=420 box-sizing="border-box" padding-top=(shifted ? 98 : 106):
        column width=390:
          button testId="first" width=120 height=44 hover=point press=toggle:
            text "First"
          for i in range(count) key=i:
            box width=120 height=44 background-color="#555555"
        if extra:
          box height=20
"##,
    )
    .unwrap();
    let output = workspace_root().join("target/macos-scroll-column");
    let app = build_app(root, &release_in(output)).unwrap();
    for (steps, rows) in [
        ("press:shift", 100),
        ("press:expand;press:shift", 800),
        ("press:toggle;press:toggle;press:shift", 100),
    ] {
        let report =
            run_with_probe_and_script(&app.executable, &root.join("column.json"), Some(steps));
        assert!(probe_texts(&report).contains(&"Moved"));
        assert!(report["view_count"].as_u64().unwrap() >= rows);
        assert_eq!(report["last_apply_placements"], 3, "{steps}");
    }
    let mut views = vec![];
    for steps in [
        "press:shift;hover:first",
        "press:toggle;press:shift;hover:first",
        "press:toggle;press:toggle;press:shift;hover:first",
    ] {
        let report =
            run_with_probe_and_script(&app.executable, &root.join("hit.json"), Some(steps));
        assert!(probe_texts(&report).contains(&"Hit"), "{steps}");
        views.push(report["view_count"].as_u64().unwrap());
    }
    assert_eq!(views[0], views[1] + 1);
    assert_eq!(views[0], views[2]);
}

#[test]
#[ignore = "checks direct rows against the native clip in AppKit"]
fn flat_rows_share_the_document_translation() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("app.contract"),
        r##"component Rows:
  state shifted = false
  state left = false
  state count = 100
  state hit = false
  action point(over: bool):
    hit = over
  action shift:
    shifted = !shifted
  action swap:
    left = !left
  action expand:
    count = 800
  view:
    column width=390 height=620:
      button testId="expand" press=expand:
        text (hit ? "Hit" : "More")
      button testId="shift" press=shift:
        text (shifted ? "Moved" : "Move")
      button testId="swap" press=swap:
        text (left ? "Left" : "Right")
      scroll testId="rows" width=390 height=420 box-sizing="border-box" padding-top=(shifted ? 98 : 106) padding-left=(left ? 84 : 0) padding-right=(left ? 0 : 84):
        button testId="first" width=120 height=44 hover=point press=shift:
          text "First"
        text "Measured row"
        for i in range(count) key=i:
          box width=120 height=44 background-color="#555555"
"##,
    )
    .unwrap();
    let output = workspace_root().join("target/macos-flat-rows");
    let app = build_app(root, &release_in(output)).unwrap();
    let run = |steps: &str| {
        run_with_probe_and_script(&app.executable, &root.join("rows.json"), Some(steps))
    };
    for (steps, rows, label) in [
        ("press:shift", 100, "Moved"),
        ("press:expand;press:shift", 800, "Moved"),
        ("press:swap", 100, "Left"),
        ("press:expand;press:swap", 800, "Left"),
    ] {
        let report = run(steps);
        assert!(probe_texts(&report).contains(&label));
        assert!(report["view_count"].as_u64().unwrap() >= rows);
        assert_eq!(report["last_apply_placements"], 2, "{steps}");
    }
    let missed = [
        "scroll:absent:90",
        "scroll-settle:absent",
        "scroll:shift:90",
        "scroll-settle:shift",
        "scroll:rows",
        "scroll:rows:bad",
        "scroll:rows:NaN",
        "scroll:rows:inf",
    ];
    let report = run(&format!(
        "{};scroll:rows:0;scroll:rows:100000;scroll-settle:rows;press:shift",
        missed.join(";")
    ));
    assert_eq!(report["script"]["missed"], serde_json::json!(missed));
    assert_eq!(report["script"]["steps"], 4);
    assert!(probe_texts(&report).contains(&"Moved"));
    // The first button's centre moves from 128 to 120, across the clip edge.
    for (steps, hit) in [
        ("scroll:rows:124;scroll-settle:rows;hover:first", true),
        (
            "scroll:rows:124;scroll-settle:rows;press:shift;hover:first",
            false,
        ),
        (
            "press:shift;press:expand;scroll:rows:116;scroll-settle:rows;hover:first",
            true,
        ),
        (
            "press:shift;press:expand;press:shift;scroll:rows:124;scroll-settle:rows;hover:first",
            true,
        ),
    ] {
        assert_eq!(probe_texts(&run(steps)).contains(&"Hit"), hit, "{steps}");
    }
}

#[test]
#[ignore = "builds a wrapping row and hit-tests its buttons in AppKit"]
fn nested_buttons_survive_row_background_changes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("app.contract"),
        r##"component Buttons:
  state gray = true
  state hit = ""
  action flip:
    gray = !gray
  action clear(over: bool):
    gray = false
  action point(name: string, over: bool):
    hit = over ? name : hit
  view:
    column width=300 height=300 background-color="#ffffff":
      row width=270 height=120 flex-wrap="wrap" background-color=(gray ? "#888888" : "transparent"):
        column width=100 height=100:
          button testId="a" hover=point("A") press=flip width=100 height=100 background-color="#ff0000":
            text "A"
        button testId="b" hover=point("B") press=flip width=100 height=100 background-color="#0000ff":
          text "B"
      button testId="toggle" press=flip:
        text "Toggle"
      button testId="clear" hover=clear:
        text "Clear"
      text `${gray ? "gray" : "clear"}:${hit}`
"##,
    )
    .unwrap();
    let output = workspace_root().join("target/macos-nested-buttons");
    let app = build_app(root, &release_in(output)).unwrap();
    // Scene text survives a detached view. Hover goes through AppKit hit testing.
    let mut elapsed = Vec::new();
    for (steps, expected) in [
        ("hover:a", "gray:A"),
        ("press:toggle;hover:b;hover:a", "clear:A"),
        ("press:toggle;press:toggle;hover:a", "gray:A"),
        ("hover:clear;hover:a;hover:b", "clear:B"),
        ("hover:clear;hover:a", "clear:A"),
    ] {
        let start = Instant::now();
        let probe = run_with_probe_and_script(&app.executable, &root.join("hit.json"), Some(steps));
        elapsed.push(start.elapsed());
        let texts = probe_texts(&probe);
        assert!(texts.contains(&expected), "{steps}: {texts:?}");
    }
    // A background launch without a console login could spend ten seconds
    // waiting for text services before processing a single hover.
    elapsed.sort_unstable();
    assert!(
        elapsed[elapsed.len() / 2] < Duration::from_secs(5),
        "background reports stalled: {elapsed:?}"
    );
    let resized = run_with_probe_and_script(
        &app.executable,
        &root.join("resize.json"),
        Some("resize:811:913;wait:40;hover:a"),
    );
    assert_eq!(resized["window_width"], 811);
    assert_eq!(resized["window_height"], 913);
    assert!(probe_texts(&resized).contains(&"gray:A"));
}

#[test]
#[ignore = "builds a signed AppKit window and renders its native symbol captions"]
fn appkit_symbol_captions_follow_state_and_appearance() {
    caption_window(
        "macos-button-window",
        r#"routes nav:
  map "/"
"#,
        r#"main navigationKey=`${top(nav).id}` navigationBack="back":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` width="100%" padding=24 gap=12:"#,
    );
}

#[test]
#[ignore = "drives a button-owned conditional in a signed AppKit window"]
fn appkit_symbol_captions_without_navigation() {
    caption_window(
        "macos-button-plain",
        "",
        r#"main:
      column width="100%":
        column width="100%" padding=24 gap=12:"#,
    );
}

fn caption_window(output: &str, routes: &str, root: &str) {
    let prompt = include_str!("../../../../apps/apple-appearance/prominent.contract");
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Captions","id":"org.example.captions"}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        format!(r#"{routes}component App:
  state open = false
  derive completed = open ? ["hike"] : []
  action toggle:
    open = !open
  view:
    {root}
          button press=toggle testId="badge" aria-label=(open ? "Close" : "Badges") width=64 height=46:
            image (open ? "symbol:close" : "symbol:sf/hexagon.fill") font-size=19 font-weight=500 -exact-tint-color="light-dark(#102030, #d0e0f0)" -exact-symbol-effect="replace"
          button press=toggle testId="trail" width=180 height=48:
            image (open ? "symbol:sf/exact.unavailable" : "symbol:sf/map.fill") font-size=22 font-weight=700 -exact-tint-color="light-dark(#ff0055, #00ff55)"
            text "Trail" font-size=14 font-weight=400
          button press=toggle testId="park" width=180 height=48:
            text "Park" font-size=15
            if !open:
              image "symbol:sf/star.fill" font-size=18
          row gap=12:
            button appearance="auto" press=toggle testId="activity" aria-label="Hike" width=68 height=46:
              image "symbol:select-fill" font-size=24 -exact-symbol-rendering="palette" -exact-symbol-palette=(completed.includes("hike") ? "white -exact-system-indigo" : "white -exact-system-red")
            button press=toggle testId="auto":
              image "symbol:sf/map.fill" font-size=18
              text (open ? "Clear trail" : "Trail") font-size=14
            button press=toggle testId="computed":
              image `symbol:sf/${{open ? "" : "map.fill"}}` font-size=18
              text "Trail" font-size=14
            button press=toggle testId="title":
              text "Trail" font-size=14
            button press=toggle testId="narrow" width=55:
              image "symbol:sf/map.fill" font-size=18
              text "Trail" font-size=14
          row:
            image (open ? "symbol:pause-fill" : "symbol:play-fill") testId="player" alt="" width=40 height=40 -exact-symbol-rendering="palette" -exact-symbol-palette="light-dark(red, blue)" -exact-symbol-effect="replace"
            image (open ? "symbol:pause-fill" : "symbol:play-fill") testId="edged" alt="" width=40 height=40 -exact-safe-area-extend="top" -exact-symbol-effect="replace"
            button press=toggle testId="titled" aria-label=(open ? "Pause" : "Play"):
              image (open ? "symbol:pause-fill" : "symbol:play-fill") font-size=18 -exact-symbol-effect="replace"
              text (open ? "Pause" : "") font-size=14
            image "symbol:select-fill" alt="Picture" testId="standalone" width=40 height=40 -exact-symbol-rendering="palette" -exact-symbol-palette="white light-dark(red, blue)"
            button press=toggle testId="unavailable":
              image (open ? "symbol:sf/exact.unavailable" : "symbol:sf/map.fill") font-size=18
              text "Trail" font-size=14
          row:
            button press=toggle testId="large":
              text "Export High-Resolution Archive" font-size=22 font-weight=800
          row:
            button press=toggle testId="split":
              text (open ? "  " : "  Archive  ") font-size=12 font-weight=400 color="red"
              image "symbol:sf/tray" font-size=16
              text "  Mail  " font-size=21 font-weight=700 color="blue"
            button press=toggle testId="spelling" aria-label=(open ? "j\u{{30c}}" : "\u{{1f0}}"):
              text (open ? "j\u{{30c}}" : "\u{{1f0}}")
          row:
            button press=toggle testId="largeMissing":
              image "symbol:sf/exact.unavailable" font-size=14
              text "Export High-Resolution Archive" font-size=22 font-weight=800
          row align-items="center":
            button press=toggle testId="largeBadge" aria-label="Mark complete":
              image "symbol:sf/checkmark.circle.fill" font-size=(open ? 14 : 44)
            button testId="aligned" -exact-control-size="mini" press=toggle:
              text "Aligned title" text-align="center" white-space="nowrap"
            button testId="largest" buttonStyle="bordered-prominent" -exact-control-size="extra-large" press=toggle:
              text "Continue" text-align="center" white-space="nowrap"
            button testId="next" buttonStyle="bordered-prominent" -exact-control-size="extra-large" press=toggle:
              image "symbol:sf/arrow.right"
              text "Continue"
          ReviewPrompt()
{prompt}
"#),
    )
    .unwrap();
    let out = workspace_root().join("target").join(output);
    let home = build_window_fixture(
        app.path(),
        &out,
        "Captions",
        include_str!("ButtonWindow.swift"),
        WindowMode::Offscreen,
    );
    let pixels = |accent: &str| {
        run_window(
            &home,
            "Captions",
            ["--exact-background", "-AppleAccentColor", accent],
        );
        fs::read(home.path().join("review.pixels")).unwrap()
    };
    let red = pixels("0");
    fs::copy(home.path().join("light.png"), out.join("red.png")).unwrap();
    assert!(
        red != pixels("5"),
        "red and purple accents drew the same button"
    );
    for name in ["light.png", "dark.png", "open.png"] {
        fs::copy(home.path().join(name), out.join(name)).unwrap();
    }
}

#[test]
#[ignore = "drives symbol caption sizing through the off-main list window"]
fn appkit_symbol_captions_on_worker() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"ListFace","id":"org.example.listface"},"host":{"macos":{"workerEngine":true}}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        r#"component App:
  state open = false
  state rows = range(100)
  state position = 0
  state count = 0
  state resting = 0
  action moved(x: number, y: number):
    position = y
  action settled(visit: number):
    count = count + visit
    resting = position
  action toggle:
    open = !open
  view:
    column width="100%":
      text `${position}:${resting}:${count}` testId="report"
      list virtualized=true width="100%" height=180 testId="rows" scroll=moved scrollend=settled(7) scrollbar-width=(open ? "none" : "thin"):
        for i in rows key=`r${i}`:
          row width="100%" height=40:
            button press=toggle testId=`button-${i}`:
              image "symbol:sf/map.fill" font-size=18
              text (open ? "  Clear " : "") font-size=16
              text (open ? " trail " : " Trail ") font-size=14
      scroll height=100 testId="other" scrollend=settled(11):
        view height=600 flex-shrink=0
"#,
    )
    .unwrap();
    let out = workspace_root().join("target/macos-list-button-window");
    let _home = exercise_window(
        app.path(),
        &out,
        "ListFace",
        include_str!("ListButtonWindow.swift"),
        false,
    );
}

#[test]
#[ignore = "drives live scroll notifications in an AppKit window"]
fn only_the_tracking_scroll_view_starts_a_drag() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.contract"),
        r#"component App:
  state trace = ""
  action grab(which: string):
    trace = trace + which
  action moved(x: number, y: number):
    trace = trace + "M"
  action more:
    scrollIntoView("last", behavior="instant")
  view:
    column width=300:
      text `Events${trace}` testId="report"
      button "More" testId="more" press=more
      scroll height=160 testId="page" scrolldragstart=grab("P") scroll=moved:
        list virtualized=true height=100 flex-shrink=0 testId="notes" scrolldragstart=grab("N") scroll=moved:
          for n in range(20) key=n:
            text `Row ${n}` height=50
        view height=300 flex-shrink=0
        text "End" id="last"
"#,
    )
    .unwrap();
    for worker in [false, true] {
        fs::write(
            app.path().join("app.json"),
            serde_json::json!({
                "app":{"name":"Drags","id":"org.example.drags"},
                "host":{"macos":{"workerEngine":worker}}
            })
            .to_string(),
        )
        .unwrap();
        exercise_window(
            app.path(),
            &workspace_root().join(format!("target/macos-scroll-drag-{worker}")),
            "Drags",
            &format!(
                "private let expectsWorker = {worker}\n{}",
                include_str!("ScrollDrag.swift")
            ),
            false,
        );
    }
}

#[test]
#[ignore = "checks two native scroll views across a direct scene acknowledgement"]
fn direct_jump_survives_another_scrollers_completion() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Jumps","id":"org.example.jumps"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        r#"component App:
  state first = 0
  state ends = 0
  action moved(x: number, y: number):
    first = y
  action settled:
    ends = ends + 1
  view:
    column width="100%":
      text `${first}:${ends}` testId="report"
      scroll height=100 scroll=moved testId="first":
        view height=600 flex-shrink=0
      scroll height=100 scrollend=settled testId="second":
        view height=600 flex-shrink=0
"#,
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-direct-jumps"),
        "Jumps",
        r#"extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, !macCoreOffMain else { fatalError("missing direct session") }
    window.layoutIfNeeded()
    func id(_ name: String) -> UInt32 { host.testIds.first(where: { $0.value == name })!.key }
    let first = host.views[id("first")] as! SceneScrollView
    let second = host.views[id("second")] as! SceneScrollView
    let label = id("report")
    host.flushMacScrollReports()
    let revision = host.snapshot!.header.revision
    let center = NotificationCenter.default
    center.post(name: NSScrollView.willStartLiveScrollNotification, object: second)
    first.contentView.scrollToPosition(CGPoint(x: 0, y: 64))
    second.contentView.scrollToPosition(CGPoint(x: 0, y: 135))
    center.post(name: NSScrollView.didEndLiveScrollNotification, object: second)
    host.flushMacScrollReports()
    RunLoop.main.run(until: Date().addingTimeInterval(0.1))
    let report = host.snapshot!.text(label)
    guard host.snapshot!.header.revision > revision, report == "64:1" else {
      FileHandle.standardError.write(Data("lost jump: \(report), \(host.sessionError())".utf8))
      exit(1)
    }
    center.post(name: NSScrollView.willStartLiveScrollNotification, object: first)
    center.post(name: NSScrollView.willStartLiveScrollNotification, object: second)
    first.contentView.scrollToPosition(CGPoint(x: 0, y: 95))
    second.contentView.scrollToPosition(CGPoint(x: 0, y: 170))
    center.post(name: NSScrollView.didEndLiveScrollNotification, object: second)
    host.flushMacScrollReports()
    let held = host.snapshot!.text(label)
    guard held == "95:2" else {
      FileHandle.standardError.write(Data("lost live position: \(held)".utf8))
      exit(1)
    }
    center.post(name: NSScrollView.didEndLiveScrollNotification, object: first)
  }
}
"#,
        false,
    );
}

#[test]
#[ignore = "builds ARIA landmarks and widgets and reads their AppKit roles offscreen"]
fn desktop_aria_roles_present_their_appkit_roles_and_subroles() {
    let app = tempfile::tempdir().unwrap();
    let mut view = String::from(
        r##"component App:
  state shifted = false
  state step = 0
  action shift:
    step = step + 1
    shifted = !shifted
  view:
    column width="100%":
      scroll testId="rows" width=320 height=200 box-sizing="border-box" padding-top=(shifted ? 98 : 106):
        button display="flex" press=shift testId="toggle" width=120 height=44:
          text (shifted ? "Less" : "More") width=100 height=24
        box width=120 height=400 background-color="#eee"
      if step < 3:
        box role="meter" aria-label="Daily goal" aria-valuemin=(step == 1 ? 2 : 0) aria-valuemax=(step == 1 ? 22 : 10) aria-valuenow=(step == 1 ? 14 : 6) aria-valuetext=(step == 2 ? "On track" : "") testId="goal" width=64 height=64 background-color="#eee"
      if step == 4:
        box role="group" aria-label="Plain" testId="plain" width=64 height=64 background-color="#eee"
"##,
    );
    let roles = [
        "main",
        "navigation",
        "complementary",
        "search",
        "toolbar",
        "searchbox",
        "meter",
        "article",
        "note",
        "tooltip",
        "application",
        "code",
        "log",
    ];
    // A painted box keeps its own AppKit view, so each role has one to read.
    let node = |indent: usize, kind: &str, role: &str, tail: &str| {
        let pad = " ".repeat(indent);
        format!("{pad}{kind} role=\"{role}\" aria-label=\"{role}\" testId=\"{role}\" background-color=\"#eee\"{tail}\n")
    };
    for role in roles {
        view.push_str(&node(6, "box", role, " height=4"));
    }
    view.push_str(&node(6, "column", "tree", ":"));
    view.push_str(&node(
        8,
        "column",
        "treeitem",
        " aria-expanded=(!shifted) aria-posinset=3:",
    ));
    view.push_str("          box role=\"treeitem\" aria-label=\"Child\" testId=\"child\" aria-expanded=false height=4 background-color=\"red\"\n");
    view.push_str(r##"        box role="treeitem" aria-label="Leaf" testId="leaf" height=4 background-color="#eee"
      box role="grid" testId="unknown" aria-rowcount=-1 height=4 background-color="#eee"
      box role="grid" testId="empty" aria-rowcount=0 height=4 background-color="#eee"
"##);
    view.push_str(&node(
        6,
        "column",
        "table",
        " aria-rowcount=200 aria-colcount=4:",
    ));
    view.push_str(&node(8, "row", "row", " aria-rowindex=3:"));
    view.push_str(&node(10, "box", "columnheader", " height=4"));
    view.push_str(&node(10, "box", "cell", " height=4"));
    view.push_str(r#"      column role="grid" testId="grid" aria-rowcount=(shifted ? 100 : 200) aria-colcount=1:
        row role="row" testId="gridrow" aria-rowindex=(shifted ? 8 : 3):
          text "Cell" role="gridcell"
"#);
    fs::write(app.path().join("app.contract"), view).unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-desktop-roles"),
        "Roles",
        r#"extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("no window") }
    window.layoutIfNeeded()
    guard let id = host.testIds.first(where: { $0.value == "toggle" })?.key,
      let toggle = host.views[id] as? SceneControlView, let list = toggle.enclosingScrollView,
      let document = list.documentView
    else { fatalError("missing custom button in scroll view") }
    precondition(host.snapshot!.node(id)?.kind == SceneKind.pressable.rawValue)
    let local = toggle.frame
    let start = toggle.convert(toggle.bounds, to: list).minY
    precondition(toggle.accessibilityLabel() == "More")
    let goal = element("goal")
    func checkGoal(_ low: Double, _ high: Double, _ value: Double, _ words: String?) {
      precondition(goal === element("goal") && goal.isAccessibilityElement())
      precondition(goal.accessibilityRole() == .levelIndicator)
      precondition(goal.accessibilitySubrole()?.rawValue == "AXMeter")
      precondition(goal.accessibilityLabel() == "Daily goal")
      let numbers = [goal.accessibilityMinValue(), goal.accessibilityMaxValue(), goal.accessibilityValue()]
      guard numbers.map({ ($0 as? NSNumber)?.doubleValue }) == [low, high, value] else {
        fatalError("Daily goal reported \(numbers)")
      }
      precondition(goal.accessibilityValueDescription() == words)
    }
    checkGoal(0, 10, 6, nil)
    for (caption, dy) in [("Less", CGFloat(-8)), ("More", 0)] {
      precondition(toggle.accessibilityPerformPress())
      window.layoutIfNeeded()
      precondition(host.views[id] === toggle && host.snapshot!.name(id) == caption)
      precondition(element("treeitem").isAccessibilityDisclosed() == (caption == "More"))
      precondition(element("grid").isAccessibilityElement())
      precondition(element("gridrow").isAccessibilityElement())
      precondition(element("grid").accessibilityRowCount() == (caption == "Less" ? 100 : 200))
      precondition(element("gridrow").accessibilityIndex() == (caption == "Less" ? 7 : 2))
      precondition(toggle.frame == local && document.bounds.minY == -dy)
      precondition(toggle.convert(toggle.bounds, to: list).minY == start + dy)
      guard toggle.accessibilityLabel() == caption else {
        fatalError("expected " + caption + ", announced " + (toggle.accessibilityLabel() ?? "nil"))
      }
      if caption == "Less" { checkGoal(2, 22, 14, nil) }
      else { checkGoal(0, 10, 6, "On track") }
    }
    precondition(toggle.accessibilityPerformPress())
    window.layoutIfNeeded()
    precondition(goal.superview == nil)
    precondition(toggle.accessibilityPerformPress())
    window.layoutIfNeeded()
    precondition(goal === element("plain") && goal.accessibilityLabel() == "Plain")
    precondition(goal.accessibilityMinValue() == nil && goal.accessibilityMaxValue() == nil)
    precondition(goal.accessibilityValue() == nil && goal.accessibilityValueDescription() == nil)
    func element(_ name: String) -> NSView {
      guard let id = host.testIds.first(where: { $0.value == name })?.key, let view = host.views[id]
      else { fatalError("no view for \(name) \(host.sessionError())") }
      return view
    }
    var reads = 0
    func named() -> Bool {
      reads += 1
      return false
    }
    precondition(mapAppKitRole(.button, pressable: true, named: named).0 == .button)
    precondition(reads == 0, "a button role must not request its caption")
    precondition(mapAppKitRole(.region, pressable: false, named: named).1 == nil && reads == 1)
    precondition(mapAppKitRole(.region, pressable: false).1?.rawValue == "AXLandmarkRegion")
    let expected: [(String, NSAccessibility.Role, String?)] = [
      ("main", .group, "AXLandmarkMain"), ("navigation", .group, "AXLandmarkNavigation"),
      ("complementary", .group, "AXLandmarkComplementary"), ("search", .group, "AXLandmarkSearch"),
      ("toolbar", .toolbar, nil), ("searchbox", .textField, "AXSearchField"),
      ("meter", .levelIndicator, "AXMeter"), ("article", .group, "AXDocumentArticle"),
      ("note", .group, "AXDocumentNote"), ("tooltip", .group, "AXUserInterfaceTooltip"),
      ("application", .group, "AXWebApplication"), ("code", .group, "AXCodeStyleGroup"),
      ("log", .group, "AXApplicationLog"),
      ("tree", .outline, nil), ("treeitem", .row, "AXOutlineRow"), ("table", .table, nil),
      ("row", .row, nil), ("columnheader", .cell, nil), ("cell", .cell, nil),
    ]
    let disclosed = #selector(NSView.isAccessibilityDisclosed)
    let index = #selector(NSView.accessibilityIndex)
    let rows = #selector(NSView.accessibilityRowCount)
    precondition(element("child").isAccessibilitySelectorAllowed(disclosed))
    precondition(!element("child").isAccessibilitySelectorAllowed(index), "missing index")
    precondition(!element("leaf").isAccessibilitySelectorAllowed(disclosed), "leaf")
    precondition(!element("unknown").isAccessibilitySelectorAllowed(rows), "unknown rows")
    precondition(!element("unknown").isAccessibilitySelectorAllowed(#selector(NSView.accessibilityColumnCount)))
    precondition(element("empty").isAccessibilitySelectorAllowed(rows))
    precondition(element("empty").accessibilityRowCount() == 0)
    precondition(element("child").accessibilityDisclosureLevel() == 1, "nested tree item")
    precondition(element("treeitem").accessibilityDisclosureLevel() == 0)
    precondition(element("treeitem").accessibilityIndex() == 2)
    precondition(element("treeitem").isAccessibilityDisclosed())
    precondition(!element("child").isAccessibilityDisclosed())
    precondition(element("table").accessibilityRowCount() == 200)
    precondition(element("table").accessibilityColumnCount() == 4)
    precondition(element("row").accessibilityIndex() == 2)
    for (name, role, subrole) in expected {
      let view = element(name)
      guard view.accessibilityRole() == role, view.accessibilitySubrole()?.rawValue == subrole,
        view.isAccessibilityElement(), view.accessibilityLabel() == name
      else {
        fatalError("\(name): \(String(describing: view.accessibilityRole())) \(String(describing: view.accessibilitySubrole()))")
      }
    }
    let recycled = element("treeitem") as! SceneBoxView
    recycled.resetForRecycle(newId: id)
    precondition(!recycled.isAccessibilitySelectorAllowed(index), "recycled index")
    precondition(!recycled.isAccessibilitySelectorAllowed(disclosed), "recycled disclosure")
    precondition(!recycled.isAccessibilitySelectorAllowed(#selector(NSView.accessibilityDisclosureLevel)))
    let table = element("table")
    applyMacAccessSet(table, host.snapshot!, id)
    precondition(!table.isAccessibilitySelectorAllowed(rows), "changed role")
  }
}
"#,
        false,
    );
}

#[test]
#[ignore = "mounts and retires native views in a release AppKit window"]
fn retired_scene_leaves_reuse_only_clean_views() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Leaves","id":"org.example.leaves"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        include_str!("Leaves.contract"),
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-leaves"),
        "Leaves",
        include_str!("Leaves.swift"),
        false,
    );
}

#[test]
#[ignore = "sends clicks through a full-size AppKit window"]
fn painted_controls_in_the_title_bar_receive_clicks() {
    activation_window(true);
}

#[test]
#[ignore = "sends activation clicks through AppKit without pointer input"]
fn activation_without_pointer_input() {
    activation_window(false);
}

fn activation_window(pointer: bool) {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Title","id":"org.example.title"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    let title = r#"          row height=28 padding-left=120:
            box display="flex" role="button" testId="box" press=record("B") width=100 height=24 background-color="-exact-fill" align-items="center" justify-content="center":
              text "Box" testId="caption"
              column width=12 height=12 cursor="pointer" testId="swatch"
            button "Painted" press=record("P") testId="painted" appearance="none" width=100 height=24 disabled=(log == "-LBBP")
            box testId="ground" width=100 height=24 background-color="-exact-fill"
            box display="flex" role="button" press=record("S") pointer-events="none" aria-label="Frame" width=40 height=24:
              column width=12 height=12 cursor="pointer" pointer-events="auto" testId="inner"
            box display="flex" role="button" press=record("R") aria-label="Row" width=120 height=24:
              input type="checkbox" switch aria-label="Switch" testId="switch" width=100 height=24
            box display="flex" role="button" press=record("V") aria-label="Preview" width=60 height=24:
              scroll testId="preview" width=60 height=24:
                text "Words"
"#;
    fs::write(
        app.path().join("app.contract"),
        r#"routes nav:
  home "/"
component App:
  state log = "-"
  state count = 0
  action grade:
    count = count + 1
  action record(key: string):
    log = log + key
  view:
    main navigationKey=`${top(nav).id}` viewport-fit="cover" width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` navigationBar="none" position="absolute" inset=0:
$title          text `Grades: ${count}` testId="grades"
          button "Good" press=grade testId="good" -exact-accepts-first-click=false $listener
          button "Play" press=record("L") testId="play"
          button "Below" press=record("L") testId="below" margin-top=50
          text(log, testId="log")
"#
        .replace(
            "$title",
            if pointer {
                title
            } else {
                "          box height=28\n"
            },
        )
        .replace(
            "$listener",
            if pointer {
                r#"pointerdown=record("")"#
            } else {
                ""
            },
        ),
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join(if pointer {
            "target/macos-title"
        } else {
            "target/macos-activation"
        }),
        "Title",
        include_str!("TitleWindow.swift"),
        true,
    );
}

#[test]
#[ignore = "toggles button titles in two languages in an AppKit window"]
fn a_button_keeps_the_width_of_the_longest_title_it_names() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"SizingTitles","id":"org.example.sizing-titles"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        include_str!("../../../../apple/tool/tests/accessibility/sizing-titles.contract"),
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-sizing-titles"),
        "SizingTitles",
        include_str!("SizingTitles.swift"),
        false,
    );
}

#[test]
#[ignore = "measures the titles of narrow buttons in an AppKit window"]
fn a_narrow_button_keeps_one_line_unless_it_asks_for_more() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"WrappedTitle","id":"org.example.wrapped-title"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        include_str!("../../../../apple/tool/tests/accessibility/wrapped-title.contract"),
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-wrapped-title"),
        "WrappedTitle",
        include_str!("WrappedTitle.swift"),
        false,
    );
}

#[test]
#[ignore = "reads the pixels of narrow buttons in an AppKit window"]
fn a_title_shrinks_to_its_limit_and_grows_back() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"TitleFit","id":"org.example.title-fit"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        include_str!("../../../../apple/tool/tests/accessibility/title-fit.contract"),
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-title-fit"),
        "TitleFit",
        include_str!("TitleFit.swift"),
        false,
    );
}

#[test]
#[ignore = "checks glass content and hits in an AppKit window"]
fn grouped_glass_keeps_children_above_the_effect() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"GroupedGlass","id":"org.example.grouped-glass"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        r##"component App:
  state plain = false
  action toggle:
    plain = !plain
  view:
    column padding=24:
      column testId="group" glassGroup=8 gap=8 accent-color=(plain ? "#ff0000" : "#0000ff"):
        button testId="save" press=toggle appearance="auto" buttonStyle="prominent-glass" width=160 height=44:
          image "symbol:sf/star.fill"
          text "Save"
        column testId="first" border-style="solid" border-width=2 border-color="red" overflow="hidden" background-color="-exact-fill" backgroundMaterial=(plain ? "none" : "glass") border-radius=16 padding=16:
          text "Inside the first box" testId="label"
        column:
          column testId="second" backgroundMaterial=(plain ? "sidebar" : "glass") border-radius=16 padding=16:
            button testId="action" press=toggle:
              text "Inside the second box"
"##,
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-grouped-glass"),
        "GroupedGlass",
        include_str!("GroupedGlass.swift"),
        false,
    );
}

#[test]
#[ignore = "presses a glass pair in an AppKit window"]
fn glass_pair_keeps_separate_actions() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"GlassPair","id":"org.example.glass-pair"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        include_str!("../../../../apple/tool/tests/scene_admission/glass-pair.contract"),
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-glass-pair"),
        "GlassPair",
        include_str!("GlassPair.swift"),
        false,
    );
}

#[test]
#[ignore = "disables, removes and moves the buttons of one glass union in an AppKit window"]
fn named_buttons_keep_one_glass() {
    let source = include_str!("../../../../apple/tool/tests/scene_admission/glass-union.contract");
    // A press on Next changes only the layout of the pair.
    let source = source.replacen("gap=8", "gap=(at == 0 ? 8 : 20)", 1);
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"GlassUnion","id":"org.example.glass-union"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    fs::write(app.path().join("app.contract"), source).unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-glass-union"),
        "GlassUnion",
        include_str!("GlassUnion.swift"),
        false,
    );
}

#[test]
#[ignore = "shows and removes spinners in an AppKit window"]
fn a_native_button_shows_a_spinner_and_takes_clicks_in_its_slop() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"ButtonStates","id":"org.example.button-states"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        include_str!("../../../../apple/tool/tests/accessibility/button-states.contract"),
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-button-states"),
        "ButtonStates",
        include_str!("ButtonStates.swift"),
        false,
    );
}

#[test]
#[ignore = "turns an AppKit page from left to right while a field has the focus"]
fn a_changed_direction_keeps_the_focus_the_words_and_the_scroll_place() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Turned","id":"org.example.turned"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        include_str!("../../../../apple/tool/tests/accessibility/turned.contract"),
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-turned"),
        "Turned",
        include_str!("Turned.swift"),
        false,
    );
}

#[test]
#[ignore = "moves AppKit sliders and reads the pixels of controls in both directions"]
fn controls_begin_at_the_side_at_which_lines_begin() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Mirrored","id":"org.example.mirrored"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        include_str!("../../../../apple/tool/tests/accessibility/mirrored.contract"),
    )
    .unwrap();
    let home = exercise_window(
        app.path(),
        &workspace_root().join("target/macos-mirrored"),
        "Mirrored",
        include_str!("Mirrored.swift"),
        false,
    );
    // The Mac's own language turns no control that has a direction.
    let arabic = [
        "--exact-background",
        "-AppleTextDirection",
        "YES",
        "-NSForceRightToLeftWritingDirection",
        "YES",
    ];
    run_window(&home, "Mirrored", arabic);
}

#[test]
#[ignore = "reads list rows whose source label is drawn above the title in an AppKit window"]
fn a_row_reads_its_title_before_the_label_drawn_above_it() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"TitleFirst","id":"org.example.title-first"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    // A sheet whose name is empty exposes no group, so its window sorts these texts.
    let rest = r#"      column aria-hidden=true height=0 overflow="hidden":
        for i in range(3000) key=i:
          text "Row"
      button "Details" commandfor="details" command="show-modal"
      dialog id="details" aria-label=("".trim()):
        column width=300 height=200:
          text "Tide tables for June"
          text "Harbour News, page 4" order=-1
"#;
    let screen = include_str!("../../../../apple/tool/tests/accessibility/title-first.contract");
    fs::write(app.path().join("app.contract"), format!("{screen}{rest}")).unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-title-first"),
        "TitleFirst",
        include_str!("TitleFirst.swift"),
        true,
    );
}

#[test]
#[ignore = "checks offscreen cold-mount RGBA, accessibility, and focus parity in AppKit"]
fn cold_mount_matches_reference_pixels_accessibility_and_focus() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"ColdMount","id":"org.example.coldmount"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        include_str!("ColdMount.contract"),
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-cold-mount"),
        "ColdMount",
        include_str!("ColdMount.swift"),
        false,
    );
}

#[test]
#[ignore = "compares focus ring masks with the buttons an AppKit window shows"]
fn focus_rings_follow_the_shape_a_button_shows() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Rings","id":"org.example.rings"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        r##"component App:
  state changed = false
  action toggle:
    changed = !changed
  view:
    column width="100%" height="100%" padding=20 gap=12:
      button testId="quiet" aria-label="Quiet" press=toggle outline="none" width=96 height=32 border-radius=(changed ? 0 : 16) background-color="#336699"
      button testId="pill" aria-label="Pill" press=toggle width=96 height=32 border-radius=(changed ? 0 : 16) background-color="#336699"
      button testId="soft" aria-label="Soft" press=toggle width=120 height=48 border-radius=12 background-color="#336699"
      button testId="corners" aria-label="Corners" press=toggle width=120 height=48 border-top-left-radius=24 border-bottom-right-radius=8 background-color="#336699"
      button testId="thick" aria-label="Thick" press=toggle width=120 height=48 box-sizing="border-box" border-width=8 border-style="solid" border-color="blue" border-top-left-radius=24 border-bottom-right-radius=8
      button testId="panel" aria-label="Panel" press=toggle width=120 height=48 border-top-right-radius=20 overflow="hidden" backgroundMaterial="sidebar":
        text "Panel"
      button testId="backdrop" aria-label="Backdrop" press=toggle width=120 height=48 border-radius=24 border-top-right-radius=(changed ? 24 : 0) border-bottom-right-radius=(changed ? 24 : 8) backgroundMaterial="sidebar"
      button testId="clear" aria-label="Clear" press=toggle width=32 height=32 border-radius=16 background-color="transparent"
      button "Capsule" testId="capsule" press=toggle appearance="auto" buttonStyle="glass" -exact-corner-style=(changed ? "small" : "capsule") width=96 height=32
      button "Glass" testId="glass" press=toggle appearance="auto" buttonStyle="glass" border-radius=(changed ? 4 : 12) width=96 height=32
      button "Open" testId="open" commandfor="sheet" command="show-modal"
      dialog id="sheet" width=320 height=180 aria-label="Sheet":
        button testId="inner" aria-label="Inner" press=toggle width=96 height=32 border-radius=(changed ? 0 : 16) background-color="#336699"
"##,
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-rings"),
        "Rings",
        include_str!("FocusRing.swift"),
        false,
    );
}

#[test]
#[ignore = "presses, clicks and tabs through text in an offscreen AppKit window"]
fn text_with_a_press_works_without_an_address() {
    exercise_window(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/buttons/pressed_text"),
        &workspace_root().join("target/macos-pressed-text"),
        "PressedText",
        include_str!("PressedText.swift"),
        false,
    );
}

#[test]
#[ignore = "hit-tests a rounded button in an offscreen AppKit window"]
fn a_rounded_clip_shapes_where_a_button_is_pressed() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"HitShape","id":"org.example.hit-shape"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        include_str!("../../../../apple/tool/tests/accessibility/hit-shape.contract"),
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-hit-shape"),
        "HitShape",
        include_str!("HitShape.swift"),
        false,
    );
}

#[test]
#[ignore = "measures AppKit button captions in both writing directions"]
fn wide_symbol_captions() {
    mail::exercise_list_fixture(
        false,
        "Captions",
        include_str!("Captions.contract"),
        include_str!("Captions.swift"),
    );
}

#[test]
#[ignore = "reads a row's accessible name in an AppKit window"]
fn row_name_follows_its_text() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.contract"),
        r#"component App:
  state title = "First title"
  action rename:
    title = "Second title"
  view:
    column:
      row role="button" press=rename testId="row" padding=8:
        text title
"#,
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-row-name"),
        "Repro",
        r#"extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("no window") }
    window.layoutIfNeeded()
    let id = host.testIds.first(where: { $0.value == "row" })!.key
    guard let row = host.views[id], row.accessibilityRole() == .button else {
      FileHandle.standardError.write(Data("missing row button".utf8))
      exit(1)
    }
    precondition(row.accessibilityLabel() == "First title")
    precondition(row.accessibilityPerformPress())
    window.layoutIfNeeded()
    precondition(host.views[id] === row && host.snapshot!.name(id) == "Second title")
    guard row.accessibilityLabel() == "Second title" else {
      let actual = row.accessibilityLabel() ?? "nil"
      FileHandle.standardError.write(Data("expected Second title, announced \(actual)".utf8))
      exit(1)
    }
  }
}
"#,
        false,
    );
}

#[test]
#[ignore = "compares a glass panel with AppKit in a resizable window"]
fn glass_panel_follows_the_window_corners() {
    let panel =
        include_str!("../../../../apple/tool/tests/scene_admission/window-corners.contract")
            .replace("24px", "4px")
            .replace("left=8", "left=6");
    let rows = r#"      list virtualized=true height=100:
        for i in range(80) key=i:
          row height=40:
            text i
"#;
    for (worker, list, out) in [
        (false, "", "macos-window-corners"),
        (true, rows, "macos-worker-window-corners"),
    ] {
        let app = tempfile::tempdir().unwrap();
        let manifest = serde_json::json!({
            "app": {"name": "WindowCorners", "id": "org.example.window-corners"},
            "host": {"macos": {"workerEngine": worker}},
        });
        fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
        fs::write(app.path().join("app.contract"), format!("{panel}{list}")).unwrap();
        exercise_window(
            app.path(),
            &workspace_root().join("target").join(out),
            "WindowCorners",
            include_str!("WindowCorners.swift"),
            false,
        );
    }
}
