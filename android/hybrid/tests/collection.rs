//! The records that an app keeps on the device: written, read back and refused.

mod wire;

use contract::{compile_path_ported, PortCompiled};
use exact_android::{window::AndroidApp, FixedMeasure, Session};
use exact_engine_api::Viewport;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;
use wire::Mirror;

/// The app of `docs/site/pages/data.md`, as a reader copies it.
fn reading_list() -> String {
    let page = include_str!("../../../docs/site/pages/data.md");
    let from = page.find("type Book = {").expect("the reading list");
    let app = &page[from..];
    app[..app.find("\n```").unwrap() + 1].into()
}

struct Window {
    session: Session,
    mirror: Mirror,
    wakes: Receiver<()>,
}

fn app(source: &str, files: &Path) -> AndroidApp {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("app.contract");
    std::fs::write(&path, source).unwrap();
    std::fs::write(
        folder.path().join("app.json"),
        r#"{"app":{"id":"com.example.books","name":"Books"}}"#,
    )
    .unwrap();
    let Ok(PortCompiled::Collection(books)) = compile_path_ported(&path) else {
        panic!("the reading list declares a collection");
    };
    let app = AndroidApp::from_bytes(&books.plan.plan().encode()).unwrap();
    app.keep_collection(&books.envelope, files).unwrap();
    app
}

fn open(app: &AndroidApp, id: u64) -> Result<Window, String> {
    open_kept(app, id, None)
}

fn open_kept(app: &AndroidApp, id: u64, kept: Option<&[u8]>) -> Result<Window, String> {
    let (wake, wakes) = channel();
    let viewport = Viewport {
        width: 390.0,
        height: 844.0,
        font: 16.0,
    };
    let session = Session::new_in_app_with_kept(
        app,
        id,
        true,
        false,
        "/",
        None,
        kept,
        viewport,
        Default::default(),
        FixedMeasure,
        move || {
            let _ = wake.send(());
        },
    )?;
    let mut window = Window {
        session,
        mirror: Mirror::default(),
        wakes,
    };
    // The owner has not delivered the first read yet, even on a fast store.
    assert!(window.session.take_delta().is_none());
    while window.mirror.revision == 0 {
        window.answer();
    }
    Ok(window)
}

impl Window {
    fn draw(&mut self) {
        while let Some(delta) = self.session.take_and_acknowledge_delta() {
            self.mirror.apply(&delta);
        }
    }

    /// Wait for the store and take what it answers.
    fn answer(&mut self) {
        (self.wakes.recv_timeout(Duration::from_secs(20))).expect("the store answers");
        self.session.wake_window(0);
        self.draw();
    }
}

impl Window {
    /// The texts of the list's rows, top to bottom.
    fn titles(&self) -> Vec<String> {
        let mut rows: Vec<_> = (self.mirror.reachable().into_iter())
            .map(|id| &self.mirror.nodes[&id])
            .filter(|node| node.label.starts_with("Remove "))
            .map(|node| (node.frame[1], node.label["Remove ".len()..].to_owned()))
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().map(|(_, title)| title).collect()
    }

    fn list(&self) -> u32 {
        let nodes = &self.mirror.nodes;
        let mut reachable = self.mirror.reachable().into_iter();
        reachable
            .find(|id| nodes[id].flags & wire::SCROLLS != 0)
            .expect("the list")
    }

    fn shows(&self, text: &str) -> bool {
        self.mirror.nodes.values().any(|node| node.text == text)
    }

    /// The control with this `aria-label` or this text.
    fn control(&self, name: &str) -> (u32, u32) {
        let nodes = &self.mirror.nodes;
        let id = (self.mirror.reachable().into_iter())
            .find_map(|id| match &nodes[&id] {
                node if node.label == name => Some(id),
                node if node.text == name => Some(node.parent),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no {name}"));
        (id, nodes[&id].generation)
    }

    fn press(&mut self, label: &str) {
        let (id, generation) = self.control(label);
        assert!(
            self.session.press(self.mirror.revision, id, generation, 0),
            "{label}"
        );
        self.draw();
    }

    fn title(&mut self, title: &str) {
        let (id, generation) = self.control("Title");
        let revision = self.mirror.revision;
        assert!((self.session).text_with_capture(revision, id, generation, title.into(), false, 0));
        self.draw();
    }

    /// Add a book. The app takes the next one once the store has the last.
    fn add(&mut self, title: &str) {
        self.title(title);
        self.press("Add book");
        while self.mirror.nodes[&self.control("Title").0].text == title {
            self.answer();
            self.press("Add book");
        }
    }
}

const LIBRARY: [&str; 3] = ["Persuasion", "Middlemarch", "Emma"];

/// A window after the person added, renamed and removed books.
fn library(files: &Path) -> Window {
    let mut window = open(&app(&reading_list(), files), 1).unwrap();
    for title in ["Dracula", "Emma", "Middlemarch", "Ulysses"] {
        window.add(title);
    }
    window.press("Remove Dracula");
    window.title("Persuasion");
    window.press("Rename Ulysses");
    window.press("Mark Emma read");
    window
}

#[test]
fn the_reading_list_reads_the_same_after_a_restart() {
    let files = tempfile::tempdir().unwrap();
    let window = library(files.path());
    // The screen shows a change before the store has it.
    assert_eq!(window.titles(), LIBRARY);
    drop(window);

    assert!(files.path().join("exact/com.example.books").is_dir());
    let window = open(&app(&reading_list(), files.path()), 2).unwrap();
    assert_eq!(window.titles(), LIBRARY);
    let unread = |w: &Window, title: &str| {
        let label = format!("Mark {title} read");
        w.mirror.nodes.values().any(|node| node.label == label)
    };
    assert!(!unread(&window, "Emma") && unread(&window, "Middlemarch"));
}

#[test]
fn the_first_frame_has_both_local_rows_and_the_last_http_answer() {
    let files = tempfile::tempdir().unwrap();
    let source = reading_list()
        .replace(
            "component Books:",
            r#"type Page = { title: string }
source page() -> Page:
  url "https://example.com/book"
component Books:
  resource remote = page() as shape Page else empty(title="Loading") keep"#,
        )
        .replace(
            "      if failed(books):",
            "      text remote.title\n      if failed(books):",
        );
    let books = app(&source, files.path());
    let mut window = open(&books, 1).unwrap();
    assert!(window.shows("Loading"));
    let requests = window.session.take_http_requests();
    assert_eq!(requests.len(), 1);
    // Without a device wall clock, both sessions count from zero. Order the writes across the restart.
    window.session.set_test_clock_ms(60_000.0);
    window.add("Emma");
    assert!(window.session.complete_http(
        requests[0].id,
        200,
        vec![],
        br#"{"title":"Catalogue"}"#.to_vec(),
        1,
    ));
    window.draw();
    assert!(window.shows("Catalogue"));
    let kept = window.session.take_kept().unwrap();
    drop(window);

    let mut next = open_kept(&books, 2, Some(&kept)).unwrap();
    assert_eq!(next.titles(), ["Emma"]);
    assert!(next.shows("Catalogue"));
    assert_eq!(next.session.take_http_requests().len(), 1);
    next.session.set_test_clock_ms(120_000.0);
    next.add("Persuasion");
    assert_eq!(next.titles(), ["Persuasion", "Emma"]);
}

#[test]
fn windows_share_commits_and_only_the_last_close_releases_the_store() {
    let files = tempfile::tempdir().unwrap();
    let books = app(&reading_list(), files.path());
    let mut first = open(&books, 1).unwrap();
    let mut second = open(&books, 2).unwrap();
    second.title("Draft");
    first.add("Emma");
    while second.titles() != ["Emma"] {
        second.answer();
    }
    assert_eq!(
        second.mirror.nodes[&second.control("Title").0].text,
        "Draft"
    );
    // Both edits start from the same snapshot, before either owner pumps a reply.
    first.title("Persuasion");
    first.press("Rename Emma");
    second.title("Middlemarch");
    second.press("Rename Emma");
    while first.titles() != ["Middlemarch"] {
        first.answer();
    }

    drop(first);
    second.session.set_test_clock_ms(120_000.0);
    second.add("Dracula");
    drop(second);
    let restarted = open(&app(&reading_list(), files.path()), 3).unwrap();
    assert_eq!(restarted.titles(), ["Dracula", "Middlemarch"]);
}

#[test]
fn another_declaration_of_the_shape_is_refused_and_keeps_the_records() {
    let files = tempfile::tempdir().unwrap();
    drop(library(files.path()));
    let changed = reading_list()
        .replace(
            "  addedAt: number,\n}",
            "  addedAt: number,\n  pages: number,\n}",
        )
        .replace("addedAt=(wall", "pages=1, addedAt=(wall")
        .replace("read=b.read,", "read=b.read, pages=1,");
    let refused = open(&app(&changed, files.path()), 2).err().unwrap();
    assert!(
        refused.contains(
            "the collection `books` was written by another declaration of its shape, \
             and this build has no migration yet"
        ),
        "{refused}"
    );
    let window = open(&app(&reading_list(), files.path()), 3).unwrap();
    assert_eq!(window.titles(), LIBRARY);
}

/// An app whose one action adds eight records as one change.
const SHELVES: &str = r#"type Book = { id: string, title: string }
collection books: Book key id origin:
  order (title)
component Shelves:
  state shelf = 0
  action fill:
    if !pending(added):
      write added = books.add(Book(title=`${100000 + shelf} a`))
      write books.add(Book(title=`${100000 + shelf} b`))
      write books.add(Book(title=`${100000 + shelf} c`))
      write books.add(Book(title=`${100000 + shelf} d`))
      write books.add(Book(title=`${100000 + shelf} e`))
      write books.add(Book(title=`${100000 + shelf} f`))
      write books.add(Book(title=`${100000 + shelf} g`))
      write books.add(Book(title=`${100000 + shelf} h`))
      shelf = shelf + 1
  view:
    column:
      text `${shelf} shelves`
      if !pending(added):
        text "Kept"
      button "Fill" press=fill
      list virtualized=true height=384 estimated-item-height=48:
        for b in books:
          row height=48:
            text b.title aria-label=`Remove ${b.title}`
"#;

#[test]
fn the_first_frame_reads_one_window_of_a_thousand_records() {
    let files = tempfile::tempdir().unwrap();
    let mut window = open(&app(SHELVES, files.path()), 1).unwrap();
    for shelf in 1..=125 {
        window.press("Fill");
        while !window.shows(&format!("{shelf} shelves")) {
            window.answer();
            window.press("Fill");
        }
    }
    drop(window);

    let window = open(&app(SHELVES, files.path()), 2).unwrap();
    let first = window.titles();
    assert_eq!(first[..2], ["100000 a", "100000 b"]);
    assert!((8..100).contains(&first.len()), "{} rows", first.len());
    // The rows that the list has a place for are the records that it read.
    let read = window.mirror.nodes[&window.list()].content_height / 48.0;
    assert!((8.0..=256.0).contains(&read), "{read} records");
}

/// The process that the next test ends in the middle of a write.
#[test]
fn writer() {
    let Some(files) = std::env::var_os("EXACT_KILLED_FILES") else {
        return;
    };
    let mut window = open(&app(SHELVES, files.as_ref()), 1).unwrap();
    println!("writing");
    window.press("Fill");
    while !window.shows("Kept") {
        window.answer();
    }
    println!("kept");
    loop {
        std::thread::park();
    }
}

#[test]
fn a_change_is_there_whole_or_not_at_all_after_a_kill() {
    use std::io::{BufRead, BufReader};
    let killed = |after: &str, delay: u64| {
        let files = tempfile::tempdir().unwrap();
        let mut writer = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "writer", "--nocapture"])
            .env("EXACT_KILLED_FILES", files.path())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(writer.stdout.take().unwrap()).lines();
        assert!(lines.any(|line| line.unwrap().contains(after)));
        std::thread::sleep(Duration::from_micros(delay));
        writer.kill().unwrap();
        writer.wait().unwrap();
        let window = open(&app(SHELVES, files.path()), 2).unwrap();
        window.titles().len()
    };
    for delay in [0, 300, 600, 1_000, 3_000] {
        let kept = killed("writing", delay);
        assert!(kept == 0 || kept == 8, "{kept} records after {delay} µs");
    }
    assert_eq!(killed("kept", 0), 8, "the store acknowledged the change");
}

/// The host answers a placement by moving its offset, so the rows in view stay where they are.
#[cfg(all(exact_native, exact_android_placement))]
#[test]
fn a_record_added_above_moves_the_offset_by_its_row() {
    let files = tempfile::tempdir().unwrap();
    let mut window = open(&app(&reading_list(), files.path()), 1).unwrap();
    for book in 0..40 {
        window.add(&format!("Book {book}"));
    }
    let list = window.list();
    assert!(window.session.scroll(list, 480.0, 0));
    window.draw();
    assert!(!window.mirror.placements.contains_key(&list));
    let height = window.mirror.nodes[&list].content_height;
    window.add("Emma");
    let grown = window.mirror.nodes[&list].content_height - height;
    let total = window.mirror.placements[&list][4];
    assert!(grown > 0.0);
    assert_eq!(f32::from_bits(total), grown);
}

#[cfg(all(exact_native, exact_android_toggles, exact_select_control))]
#[test]
fn each_control_handler_sees_the_previous_write() {
    for (control, ty) in [
        (r#"input type="checkbox" checked=false"#, "bool"),
        (r#"input type="checkbox" switch checked=false"#, "bool"),
        (r#"select value="a""#, "string"),
    ] {
        let options = if ty == "string" {
            ":\n        option \"A\" value=\"a\"\n        option \"B\" value=\"b\""
        } else {
            ""
        };
        let source = format!(
            r#"type Book = {{ id: string, title: string }}
collection books: Book key id origin:
  order (title)
component Books:
  action first(v: {ty}):
    write added = books.add(Book(title="Input"))
  action second(v: {ty}):
    if pending(added):
      write books.add(Book(title="Change"))
  view:
    column:
      {control} input=first change=second aria-label="Both"{options}
      list virtualized=true height=384 estimated-item-height=48:
        for b in books:
          row height=48:
            text b.title aria-label=`Remove ${{b.title}}`
"#
        );
        let files = tempfile::tempdir().unwrap();
        let app = app(&source, files.path());
        let mut window = open(&app, 1).unwrap();
        if ty == "string" {
            let (node, generation) = window.control("Both");
            let revision = window.mirror.revision;
            assert!(window
                .session
                .text(revision, node, generation, "1\0B\0b".into(), 0));
            window.draw();
        } else {
            window.press("Both");
        }
        assert_eq!(window.titles(), ["Change", "Input"], "{control}");
        drop(window);
        assert_eq!(
            open(&app, 2).unwrap().titles(),
            ["Change", "Input"],
            "{control}"
        );
    }
}
