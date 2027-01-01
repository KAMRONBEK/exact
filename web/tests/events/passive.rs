//! A passive binding costs nothing when the selected action does nothing.
use super::{build_source, published_html};

#[test]
fn the_platform_scroller_of_the_reference_has_no_scroll_listener_on_the_web() {
    let (_, text) = include_str!("../../REFERENCE.md")
        .split_once("### Scroll events for one platform\n")
        .unwrap();
    let (_, text) = text.split_once("```contract\n").unwrap();
    let (example, _) = text.split_once("```").unwrap();
    let html = published_html(example);
    assert!(html.contains(">Note 1<") && html.contains("IntersectionObserver"));
    assert_eq!(html, published_html(&example.replace(" scroll=moved", "")));
    let live = example.replace("\"android\"", "\"web\"");
    assert!(published_html(&live).contains(r#"["scroll","Frame"]"#));
}

#[test]
fn a_scroll_action_emptied_by_platform_selection_costs_no_web_bytes() {
    let source = r#"type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
  state hidden = false
  action moved(x: number, y: number, e: ScrollEvent):
    if page.platform == "android":
      hidden = y + e.clientHeight < e.scrollHeight
  action seen(e: IntersectionObserverEntry):
    hidden = !e.isIntersecting
  view:
    column height=100 overflow-y="auto" scroll=moved:
      text (hidden ? "More" : "End") height=300
      view height=1 intersect=seen
"#;
    let plain = published_html(&source.replace(" scroll=moved", ""));
    assert!(plain.contains("IntersectionObserver"));
    assert_eq!(published_html(source), plain);

    let guard = r#"page.platform == "android""#;
    let bound = source
        .replace("moved(x:", "moved(limit: number, x:")
        .replace("scroll=moved", "scroll=moved(1 / (hidden ? 0 : 1))");
    for live in [
        source.replace(guard, r#"page.platform == "web""#),
        source.replace(guard, "hidden"),
        bound,
    ] {
        assert!(
            published_html(&live).contains(r#"["scroll","Frame"]"#),
            "{live}"
        );
    }
}

fn binding(event: &str, params: &str, element: &str) {
    let source = format!(
        r#"type Page = {{ platform: string }}
component App:
  resource page = exactPage() as shape Page
  state count = 0
  action heard{params}:
    if page.platform == "android":
      count = count + 1
  view:
    column:
      text count.toString()
      {element}
"#
    );
    let plain = published_html(&source.replace(" BIND", ""));
    let bound = source.replace("BIND", &format!("{event}=heard"));
    let live = published_html(&bound.replace("android", "web"));
    let dom = match event {
        "hover" => "pointerenter",
        "pointerdowncapture" => "pointerdown",
        _ => event,
    };
    assert!(live.contains(&format!(r#"event:["{dom}""#)), "{event}");
    let empty = published_html(&bound);
    assert!(
        empty == plain,
        "{event} added {} bytes",
        empty.len() as isize - plain.len() as isize
    );
}

#[test]
fn passive_observers_and_listeners_cost_nothing_when_empty() {
    let scroller = r#"scroll height=100 scroll-snap-type="y mandatory" BIND:
        text "First" height=200 scroll-snap-align="start"
        text "Last" height=200 scroll-snap-align="start""#;
    for (event, params) in [
        ("scrollend", ""),
        ("scrollsnapchange", "(e: SnapEvent)"),
        ("resize", "(width: number, height: number)"),
        ("intersect", "(e: IntersectionObserverEntry)"),
        ("hover", "(over: bool)"),
        ("focus", ""),
        ("blur", ""),
        ("fullscreenchange", "(full: bool)"),
        ("beforeunload", ""),
        ("pointerdowncapture", ""),
        ("pointerdown", ""),
        ("pointerup", ""),
        ("pointercancel", ""),
    ] {
        binding(event, params, scroller);
    }
    binding(
        "truncationchange",
        "(cut: bool)",
        r#"text "Note" line-clamp=2 BIND"#,
    );
    for event in ["cancel", "close"] {
        binding(
            event,
            "",
            r#"dialog aria-label="Info" BIND:
        text "Note""#,
        );
    }
    binding(
        "toggle",
        "(e: ToggleEvent)",
        r#"column popover="auto" BIND:
        text "More""#,
    );
}

#[test]
fn a_passive_list_end_costs_nothing_when_empty() {
    binding(
        "reachend",
        "",
        r#"list virtualized=true listStyle="none" height=100 estimated-item-height=48 BIND:
        for i in range(20) key=i:
          text i.toString() height=48"#,
    );
}

#[test]
fn passive_media_events_cost_nothing_when_empty() {
    binding(
        "load",
        "",
        r#"image "https://example.org/chart.png" alt="A chart" BIND"#,
    );
    for (event, params) in [
        ("play", ""),
        ("timeupdate", "(t: number)"),
        ("error", "(message: string)"),
    ] {
        binding(
            event,
            params,
            r#"video src="https://example.org/clip.mp4" controls=true BIND"#,
        );
    }
}

#[test]
fn a_scroll_action_needs_a_listener_if_any_caller_has_work() {
    let source = r#"type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
  state moves = 0
  action native(x: number, y: number, e: ScrollEvent):
    if page.platform == "android":
      moves = moves + 1
  action moved(x: number, y: number, e: ScrollEvent):
    moves = moves + 1
  view:
    column:
      text moves.toString()
      Scroller(moved=native)
      Scroller(moved=native)

component Scroller(moved: action(number, number, ScrollEvent)):
  state shown = false
  action toggle:
    shown = !shown
  view:
    column height=100 overflow-y="auto" scroll=moved:
      button (shown ? "Less" : "More") press=toggle
      text "Tall" height=300
"#;
    let heard = |s: &str| published_html(s).contains(r#"["scroll","Frame"]"#);
    assert!(heard(&source.replace("=native", "=moved")));
    assert!(heard(&source.replacen("=native", "=moved", 1)));
    assert!(heard(
        &source
            .replace("native(x:", "native(i: number, x:")
            .replace("=native", "=native(1 / moves)")
    ));
    let forwarded = source.replace("Scroller(moved=native)", "Panel(onMove=native)")
        + r#"
component Panel(onMove: action(number, number, ScrollEvent)):
  view:
    column:
      Scroller(moved=onMove)
"#;
    assert!(heard(&forwarded.replacen("=native", "=moved", 1)));
    let default = source
        .replace("moved=native", "")
        .replace("ScrollEvent)):", "ScrollEvent) = noop):");
    for empty in [source, &forwarded, &default] {
        let plain = published_html(&empty.replace(" scroll=moved", ""));
        assert!(published_html(empty) == plain, "{empty}");
    }
}

#[test]
fn an_empty_handler_cannot_hide_a_refusal() {
    for (event, params, element, refusal) in [
        (
            "scroll",
            "(x: number, y: number)",
            r#"iframe src="https://preview.invalid/" sandbox="" title="Preview" BIND"#,
            "Remove `scroll=` from the iframe",
        ),
        (
            "reachstart",
            "",
            r#"list virtualized=true height=100 BIND:
        for i in range(20) key=i:
          scroll height=40:
            text i.toString()"#,
            "reachstart needs an admitted windowed list with keyed rows",
        ),
        (
            "error",
            "(message: string)",
            r#"image "https://example.org/chart.png" alt="A chart" drop=dropped BIND"#,
            "the web copies no files for a file input or drop",
        ),
    ] {
        let source = format!(
            r#"type Page = {{ platform: string }}
component App:
  resource page = exactPage() as shape Page
  state count = 0
  action dropped:
    count = count + 1
  action heard{params}:
    if page.platform == "android":
      count = count + 1
  view:
    column:
      text count.toString()
      {element}
"#
        )
        .replace("BIND", &format!("{event}=heard"));
        let (_, result) = build_source(&source);
        assert!(
            result.findings.iter().any(|d| d.message.contains(refusal)),
            "{event}: {:?}",
            result.findings
        );
    }
}

#[test]
fn an_empty_handler_can_still_change_browser_behavior() {
    let page = published_html(
        r#"type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
  state draft = ""
  action clear:
    if page.platform == "android":
      draft = ""
  action wheel(e: WheelEvent):
    if page.platform == "android":
      draft = "Moved"
  view:
    column wheel=wheel pointerdown=clear pointerup=clear:
      input aria-label="Draft" bind=draft submit=clear
"#,
    );
    for event in ["submit", "wheel", "pointerdown", "pointerup"] {
        assert!(page.contains(&format!(r#"["{event}""#)), "{event}");
    }
}

/// A file input sends a `cancel` that bubbles when the reader closes the picker.
#[test]
fn an_empty_dialog_cancel_keeps_a_file_cancel_from_the_dialog_around_it() {
    let source = r#"type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
  state count = 0
  action closed:
    count = count + 1
  action ignored:
    if page.platform == "android":
      count = count + 1
  action picked(files: Picked[]):
    count = files.length
  view:
    dialog aria-label="Album" cancel=closed:
      text count.toString()
      dialog aria-label="Upload" cancel=ignored:
        input type="file" aria-label="File" change=picked
"#;
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    std::fs::create_dir_all(app.join("modules/web")).unwrap();
    let manifest = r#"{"app":{"id":"dev.example.files","name":"Files"},"modules":["app-sources"]}"#;
    std::fs::write(app.join("app.json"), manifest).unwrap();
    std::fs::write(app.join("app.contract"), source).unwrap();
    let module = "export const implementation = () => ({pickFiles: files => []});";
    std::fs::write(app.join("modules/web/index.mjs"), module).unwrap();
    let result = exact_static_web::build_unmeasured(&exact_static_web::Build {
        app,
        out: temp.path().join("site"),
        development: false,
        fragment: None,
    });
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(temp.path().join("site/index.html")).unwrap();
    assert_eq!(html.matches(r#"event:["cancel"]"#).count(), 2, "{html}");
}
