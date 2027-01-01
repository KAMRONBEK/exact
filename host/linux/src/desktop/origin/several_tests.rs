use super::*;
use crate::desktop::close_tests::window_tests::{press, showing, until};
use crate::desktop::layers::tests::{alone, labelled};
use crate::desktop::origin::tests::{channels, compiled, page};

/// Each window names its rows after its own address and counts them.
const NOTES: &str = r#"routes nav:
  home "/"
  note "/note/:id"
type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notebook:
  state made = 0
  action add:
    let next = made + 1
    made = next
    write notes.add(Note(title=`${top(nav).url} ${next}`))
  action open:
    openWindow(path("note", "1"), reuse=false)
  action show:
    openWindow(path("note", "2"), reuse=true)
  action leave:
    close()
  view:
    column:
      text `Page ${top(nav).url}`
      button "Add" press=add
      button "Open" press=open
      button "Show" press=show
      button "Leave" press=leave
      list virtualized=true height=300 estimated-item-height=24:
        for n in notes:
          row height=24:
            text n.title
"#;

async fn shows(page: &str, titles: &[&str]) {
    for title in titles {
        let shown = || {
            let windows = showing(page);
            windows.len() == 1 && labelled(windows[0].upcast_ref(), title).is_some()
        };
        until(&format!("{title} on {page}"), shown).await;
    }
}

async fn use_windows(launches: Rc<Cell<u32>>) {
    press("Page /", "Open").await;
    press("Page /note/1", "Add").await;
    press("Page /", "Add").await;
    for page in ["Page /", "Page /note/1"] {
        shows(page, &["/ 1", "/note/1 1"]).await;
    }
    // The window closes before the store has its edits.
    for _ in 0..3 {
        press("Page /note/1", "Add").await;
    }
    press("Page /note/1", "Leave").await;
    shows("Page /", &["/note/1 2", "/note/1 3", "/note/1 4"]).await;
    until("one window", || showing("Leave").len() == 1).await;

    // A window that opens later reads what the others saved. Its edit is theirs too.
    press("Page /", "Show").await;
    shows("Page /note/2", &["/ 1", "/note/1 4"]).await;
    press("Page /", "Show").await;
    press("Page /note/2", "Add").await;
    shows("Page /", &["/note/2 1"]).await;
    assert_eq!(showing("Leave").len(), 2, "the note opened again");

    // The last windows close with edits that the store does not have yet.
    press("Page /", "Add").await;
    press("Page /note/2", "Add").await;
    press("Page /", "Leave").await;
    press("Page /note/2", "Leave").await;
    until("the next launch", || launches.get() == 2).await;
    shows(
        "Page /",
        &[
            "/ 1",
            "/ 2",
            "/note/1 1",
            "/note/1 2",
            "/note/1 3",
            "/note/1 4",
            "/note/2 1",
            "/note/2 2",
        ],
    )
    .await;
    press("Page /", "Leave").await;
}

#[test]
#[ignore = "requires a GTK display"]
fn seeded_the_windows_over_a_collection_save_every_edit() {
    let launches = Rc::<Cell<u32>>::default();
    let count = launches.clone();
    alone(
        "origin::several::tests::seeded_the_windows_over_a_collection_save_every_edit",
        use_windows(launches),
        move |name| {
            let root = tempfile::tempdir().unwrap();
            for launch in 1..3 {
                count.set(launch);
                let (mut app, envelope) = compiled(root.path(), NOTES);
                app.name.clone_from(&name);
                run::<false>(
                    root.path().join("data"),
                    app,
                    envelope.plan(),
                    Default::default(),
                    LaunchUrl::default(),
                    false,
                    #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
                    |_, _| None,
                )?;
            }
            Ok(())
        },
    );
}

/// Another copy of the app holds the store. The window says so, and its Retry opens the store once
/// that copy has closed.
#[test]
fn seeded_the_first_window_can_retry_a_store_that_was_busy() {
    let root = tempfile::tempdir().unwrap();
    let copy = || {
        let (app, envelope) = compiled(root.path(), NOTES);
        let shared = Shared {
            windows: ExactApp::new(envelope.plan().clone()),
            app: Arc::new(app),
            path: root.path().join("Origin"),
            store: Mutex::default(),
        };
        (shared, envelope)
    };
    let opens = |shared: &Shared, envelope, channels: &worker::Channels| {
        let mut startup = Startup::new(channels, (540, 480));
        shared
            .open(&mut startup, envelope, false)
            .map(|store| store.is_some())
    };
    let (first, envelope) = copy();
    let (window, _pages) = channels(LaunchUrl::default(), false);
    assert_eq!(opens(&first, envelope, &window), Ok(true));
    let (second, envelope) = copy();
    let (window, mut pages) = channels(LaunchUrl::default(), false);
    let input = window.input.clone();
    std::thread::scope(|scope| {
        let second = &second;
        let waiting = scope.spawn(move || {
            let opened = opens(second, envelope, &window);
            second.end().and(opened)
        });
        let refusal = page(&mut pages).refusal.unwrap();
        first.end().unwrap();
        input.send(Action::Retry(refusal.id)).unwrap();
        assert_eq!(waiting.join().unwrap(), Ok(true));
    });
}

/// A guarded route sends every window away at a sign-out, and a window over a collection cannot
/// hear of one from another.
#[test]
fn a_collection_with_a_guarded_route_has_one_window() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("app.json"),
        r#"{"app":{"id":"org.example.notes","name":"Notes"}}"#,
    )
    .unwrap();
    let guarded = NOTES
        .replace(
            "  note \"/note/:id\"",
            "  note \"/note/:id\":\n    when known else redirect home",
        )
        .replace(
            "  state made = 0",
            "  state known = false\n  state made = 0",
        );
    let path = root.path().join("app.contract");
    std::fs::write(&path, guarded).unwrap();
    let compiled = contract::compile_path_collection_mapped(&path).unwrap();
    let refused = api::origin::describe(root.path(), compiled.envelope, false);
    let refused = refused.err().unwrap().to_string();
    assert!(
        refused.contains("a collection and a route guard"),
        "{refused}"
    );
}
