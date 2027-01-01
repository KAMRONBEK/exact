//! One cold web build at a time, so the peak includes all its workers.
use exact_static_web::{Build, DevSession};
use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt::Write;
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Heap;
#[global_allocator]
static HEAP: Heap = Heap;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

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
    // Bound the extra live bytes per additional output byte at both
    // doublings. Fixed costs of starting a shell cancel in each difference.
    let samples = [20, 40, 80].map(measure);
    for pair in samples.windows(2) {
        let (small, a) = pair[0];
        let (large, b) = pair[1];
        assert!(b > a && large <= small + (b - a) * 30, "{pair:?}");
    }
}
