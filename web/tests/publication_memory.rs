//! One cold web build at a time, so the peak includes all its workers.
use exact_static_web::{Build, DevSession};
use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt::Write;
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

struct Heap;
#[global_allocator]
static HEAP: Heap = Heap;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
/// The counters cover the whole process, so the tests take turns.
static TURN: Mutex<()> = Mutex::new(());

fn add(bytes: usize) {
    let held = LIVE.fetch_add(bytes, Relaxed) + bytes;
    PEAK.fetch_max(held, Relaxed);
}

// SAFETY: System receives the caller's pointer, layout and size unchanged.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            add(layout.size());
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(ptr, layout) };
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let new = unsafe { System.realloc(ptr, layout, size) };
        if !new.is_null() {
            if size >= layout.size() {
                add(size - layout.size());
            } else {
                LIVE.fetch_sub(layout.size() - size, Relaxed);
            }
        }
        new
    }
}

fn gallery(screens: usize) -> String {
    let mut source = String::from("routes nav:\n  home \"/\" Home\n");
    for i in 0..screens {
        writeln!(
            source,
            "  story{i} \"/story/{i}\" Story{i}\n  preview{i} \"/preview/{i}\" Story{i}"
        )
        .unwrap();
    }
    source.push_str(
        r#"
component App:
  view:
    main:
      outlet

component Home:
  view:
    link "Gallery" href="/story/0"

component Control(label: string, pressIt: action):
  provide:
    caption = label
  view:
    button press=pressIt:
      row:
        text label
        text "Select"
"#,
    );
    for i in 0..screens {
        writeln!(
            source,
            r#"
component Story{i}:
  state count = 0
  action choose:
    count = count + 1
  view:
    column:
      text "Story {i}"
      text count.toString()"#
        )
        .unwrap();
        for j in 0..8 {
            writeln!(
                source,
                "      Control(label=\"Choice {j}\", pressIt=choose)"
            )
            .unwrap();
        }
    }
    source
}

fn measure(screens: usize) -> (usize, usize) {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::write(app.join("app.contract"), gallery(screens)).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"test.gallery","name":"Gallery"},"web_routes":{"client_shell":true}}"#,
    )
    .unwrap();
    let request = Build {
        app,
        out: dir.path().join("site"),
        development: true,
        fragment: None,
    };
    let mut session = DevSession::default();
    let base = LIVE.load(Relaxed);
    PEAK.store(base, Relaxed);
    let (result, _) = session.build_observed(&request);
    let peak = PEAK.load(Relaxed) - base;
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let bytes = result
        .artifacts
        .iter()
        .map(|a| a.bytes as usize)
        .sum::<usize>();
    let routes = fs::read(request.out.join("routes.json")).unwrap();
    let routes: Vec<serde_json::Value> = serde_json::from_slice(&routes).unwrap();
    assert_eq!(routes.len(), 1 + 2 * screens);
    assert_eq!(routes[0]["pattern"], "/");
    for (i, pair) in routes[1..].chunks_exact(2).enumerate() {
        for (row, name) in pair.iter().zip(["story", "preview"]) {
            assert_eq!(row["pattern"], format!("/{name}/{i}"));
            assert_eq!(row["document"], "index.html");
        }
    }
    eprintln!(
        "{screens} screens: peak {peak}, site {bytes}, extra {}",
        peak - bytes
    );
    (peak - bytes, bytes)
}

#[test]
fn publication_space_grows_with_the_finished_site() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    // Bound the extra live bytes per additional output byte at both
    // doublings. Fixed costs of starting a shell cancel in each difference.
    let samples = [20, 40, 80].map(measure);
    for pair in samples.windows(2) {
        let (small, a) = pair[0];
        let (large, b) = pair[1];
        assert!(b > a && large <= small + (b - a) * 30, "{pair:?}");
    }
}

const SCREENS: usize = 48;
const CONTROLS: usize = 8;
const OMITTED_TEXTS: usize = 12;

/// What the app has beside its screens.
#[derive(Clone, Copy, Debug)]
enum Kind {
    Plain,
    /// A page with a Markdown field, whose live reader gives every page a policy of its own.
    Editor,
    /// A client shell in which each screen has a title, and so a document.
    Shell,
}

/// Routed screens of buttons. With `omitted`, each button has a second branch that its literal
/// argument decides, so the plan before pruning is about five times the published one.
fn screens(kind: Kind, omitted: bool) -> String {
    let mut source = String::from("routes nav:\n  home \"/\" Home\n");
    for i in 0..SCREENS {
        writeln!(source, "  screen{i} \"/screen/{i}\" Screen{i}").unwrap();
    }
    source.push_str("\ncomponent App:\n  view:\n    main:\n      outlet\n\ncomponent Home:\n");
    let editor = matches!(kind, Kind::Editor);
    if editor {
        source.push_str(
            "  state draft = \"# Title\"\n  action write(next: string):\n    draft = next\n",
        );
    }
    source.push_str("  view:\n    column:\n");
    if editor {
        source.push_str(
            "      textarea aria-label=\"Draft\" markup=\"markdown\" value=draft input=write\n",
        );
    }
    for i in 0..SCREENS {
        writeln!(source, "      link \"Screen {i}\" href=\"/screen/{i}\"").unwrap();
    }
    source.push_str(
        r#"
component Control(label: string, loading: bool, pressIt: action):
  state held = false
  provide:
    caption = label
  action hold:
    held = !held
  view:
    button press=pressIt pointerdown=hold:
"#,
    );
    if omitted {
        source.push_str("      if loading:\n        column:\n");
        for i in 0..OMITTED_TEXTS {
            writeln!(
                source,
                "          text `${{label}} {i}` opacity=(held ? 0.5 : 1)"
            )
            .unwrap();
        }
    }
    source.push_str("      row:\n        text label opacity=(held ? 0.5 : 1)\n");
    for i in 0..SCREENS {
        write!(
            source,
            "\ncomponent Screen{i}:\n  state count = 0\n  action choose:\n    count = count + 1\n  view:\n    column:\n      head title=\"Screen {i}\"\n      text `Screen {i}: ${{count}}`\n"
        )
        .unwrap();
        for j in 0..CONTROLS {
            writeln!(
                source,
                "      Control(label=\"Choice {j}\", loading=false, pressIt=choose)"
            )
            .unwrap();
        }
    }
    source
}

/// The check of the branches that a literal argument omits projects a larger plan than the one
/// that is published, but keeps none of its pages. Only the plan and what the running workers know
/// about it may grow with the omitted nodes.
fn check_keeps_no_pages(kind: Kind) {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let grown = [true, false].map(|development| {
        let peak = |omitted| {
            let dir = tempfile::tempdir().unwrap();
            let app = dir.path().join("app");
            fs::create_dir(&app).unwrap();
            fs::write(app.join("app.contract"), screens(kind, omitted)).unwrap();
            let shell = matches!(kind, Kind::Shell);
            let manifest = format!(
                r#"{{"app":{{"id":"test.omitted","name":"Omitted"}},"web_routes":{{"client_shell":{shell}}}}}"#
            );
            fs::write(app.join("app.json"), manifest).unwrap();
            let request = Build {
                app,
                out: dir.path().join("site"),
                development,
                fragment: None,
            };
            let base = LIVE.load(Relaxed);
            PEAK.store(base, Relaxed);
            let result = exact_static_web::build(&request);
            let peak = PEAK.load(Relaxed) - base;
            assert_eq!(result.exit_code, 0, "{:?}", result.findings);
            let pages = (result.artifacts.iter()).filter(|a| a.path.ends_with(".html"));
            assert!(pages.count() > SCREENS, "each screen has a document");
            peak
        };
        let [published, checked] = [false, true].map(peak);
        eprintln!("{kind:?}, development {development}: {published} published, {checked} with the check");
        checked.saturating_sub(published) / (SCREENS * CONTROLS * OMITTED_TEXTS)
    });
    assert!(
        grown.iter().all(|&bytes| bytes <= 7_000),
        "{kind:?}: {grown:?} bytes for each omitted text, in development and in release"
    );
}

#[test]
fn checking_omitted_branches_keeps_no_pages() {
    check_keeps_no_pages(Kind::Plain);
}

#[test]
fn checking_an_app_with_a_markdown_field_keeps_no_pages() {
    check_keeps_no_pages(Kind::Editor);
}

#[test]
fn checking_a_client_shell_keeps_no_pages() {
    check_keeps_no_pages(Kind::Shell);
}
