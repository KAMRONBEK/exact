use super::origin::tests::{channels, device, target, wait_for};
use super::*;

const PAGE: &str = r#"component App:
  action leave:
    close()
  action dismiss:
    close("question")
  view:
    column:
      button "Dismiss" press=dismiss
      button "Leave" press=leave
      dialog id="question":
        text "Really?"
"#;

const COLLECTION: &str = r#"type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
component Notebook:
  action leave:
    close()
  view:
    column:
      button "Leave" press=leave
      list virtualized=true height=100 estimated-item-height=48:
        for note in notes:
          row height=48:
            text note.title
"#;

/// Run `check` on the worker of a window that shows `source`.
pub(super) fn page_worker(
    source: &str,
    check: impl FnOnce(&Sender<Action>, &mut origin::tests::Pages),
) {
    plan_worker(contract::compile(source).unwrap(), check);
}

pub(super) fn plan_worker(
    plan: exact_plan::Plan,
    check: impl FnOnce(&Sender<Action>, &mut origin::tests::Pages),
) {
    let channels = channels(
        LaunchUrl::default(),
        #[cfg(feature = "commands")]
        false,
    );
    window_worker(plan, channels, check);
}

pub(super) fn window_worker(
    plan: exact_plan::Plan,
    (channels, mut pages): (worker::Channels, origin::tests::Pages),
    check: impl FnOnce(&Sender<Action>, &mut origin::tests::Pages),
) {
    let input = channels.input.clone();
    let work = worker::work::<false, _, ()>(plan, false, Default::default(), |_| {
        Ok((Default::default(), (), ()))
    });
    let font = text::Font {
        row: 20.,
        edges: 0.,
        slider: 0.,
        round: true,
        theme: None,
    };
    let worker = std::thread::spawn(move || work(font, channels));
    input.send(Action::Size(540, 480)).unwrap();
    check(&input, &mut pages);
    input.send(Action::End).unwrap();
    worker.join().unwrap().unwrap();
}

#[test]
fn seeded_an_action_closes_its_window() {
    page_worker(PAGE, |input, pages| {
        let frame = wait_for(input, pages, |f| target(f, "Leave").is_some());
        input.send(Action::Presented(frame.receipt.id)).unwrap();
        let press = |name| {
            let press = Action::Press(target(&frame, name).unwrap());
            input.send(press).unwrap();
        };
        press("Dismiss");
        input.send(Action::Size(500, 480)).unwrap();
        let shown = wait_for(input, pages, |f| f.closes || f.size == (500, 480));
        assert!(!shown.closes, "a dialog closed the window");
        input.send(Action::Presented(shown.receipt.id)).unwrap();
        press("Leave");
        wait_for(input, pages, |f| f.closes);
    });
}

#[cfg(feature = "commands")]
const NOTE: &str = r#"routes nav:
  home "/"
  note "/note"
component App:
  state asked = 0
  action before:
    asked = asked + 1
  action open:
    openWindow(path("note"), reuse=true)
  action leave:
    close()
  view:
    column beforeunload=before:
      text `Page ${top(nav).url}`
      button "Open" press=open
      button "Leave" press=leave
"#;

/// The page takes each address that another window asks of it, until its window closes.
#[cfg(feature = "commands")]
#[test]
fn seeded_a_page_that_closes_its_window_takes_no_address() {
    let plan = contract::compile(NOTE).unwrap();
    for close in ["Leave", "the window"] {
        let (mut channels, pages) = channels(LaunchUrl::default(), false);
        let port = windows::Port::alone("/");
        let asked = port.asked();
        channels.port = Some(port);
        let ask = |input: &Sender<Action>, url: &str| {
            *asked.lock().unwrap() = Some((0, url.into()));
            input.send(Action::Open(0, url.into())).unwrap();
        };
        window_worker(plan.clone(), (channels, pages), |input, pages| {
            ask(input, "/note");
            let frame = wait_for(input, pages, |f| {
                f.controls.iter().any(|c| c.title == "Page /note")
            });
            assert_eq!(*asked.lock().unwrap(), None);
            input.send(Action::Presented(frame.receipt.id)).unwrap();
            input
                .send(match close {
                    "Leave" => Action::Press(target(&frame, "Leave").unwrap()),
                    _ => Action::RequestClose,
                })
                .unwrap();
            ask(input, "/note");
        });
        assert_eq!(*asked.lock().unwrap(), Some((0, "/note".into())), "{close}");
    }
}

pub(super) const GUARD: &str = r#"component App:
  state saving = false
  action before:
    saving = true
    preventDefault()
  action finish:
    close()
  view:
    column beforeunload=before:
      button (saving ? "Finish saving" : "Idle") press=finish
"#;

#[test]
fn seeded_before_unload_can_keep_the_window_until_an_action_closes_it() {
    page_worker(GUARD, |input, pages| {
        let frame = wait_for(input, pages, |f| target(f, "Idle").is_some());
        input.send(Action::Presented(frame.receipt.id)).unwrap();
        input.send(Action::RequestClose).unwrap();
        let held = wait_for(input, pages, |f| {
            f.closes || target(f, "Finish saving").is_some()
        });
        assert!(!held.closes);
        input.send(Action::Presented(held.receipt.id)).unwrap();
        input
            .send(Action::Press(target(&held, "Finish saving").unwrap()))
            .unwrap();
        wait_for(input, pages, |f| f.closes);
    });
}

#[test]
fn seeded_before_unload_reads_the_reports_of_mounted_editors() {
    let source = r#"component App:
  collect:
    saving: bool = any
  state asked = false
  action before:
    if saving:
      asked = true
      preventDefault()
  view:
    column beforeunload=before:
      text (asked ? "Still saving" : "Ready")
      Editor()
component Editor:
  state busy = true
  report:
    saving = busy
  action finish:
    busy = false
  view:
    button (busy ? "Finish" : "Saved") press=finish
"#;
    page_worker(source, |input, pages| {
        let frame = wait_for(input, pages, |f| target(f, "Finish").is_some());
        input.send(Action::Presented(frame.receipt.id)).unwrap();
        input.send(Action::RequestClose).unwrap();
        let held = wait_for(input, pages, |f| {
            f.closes || f.receipt.id != frame.receipt.id
        });
        assert!(!held.closes, "the close did not wait for the editor");
        input.send(Action::Presented(held.receipt.id)).unwrap();
        let finish = target(&held, "Finish").unwrap();
        input.send(Action::Press(finish)).unwrap();
        let saved = wait_for(input, pages, |f| target(f, "Saved").is_some());
        input.send(Action::Presented(saved.receipt.id)).unwrap();
        input.send(Action::RequestClose).unwrap();
        wait_for(input, pages, |f| f.closes);
    });
}

#[test]
fn seeded_before_unload_hears_the_input_that_waits_for_a_paint() {
    let source = r#"component App:
  state edits = 0
  action edit:
    edits = edits + 1
  action before:
    if edits != 2:
      preventDefault()
  view:
    column beforeunload=before:
      button `Edits ${edits}` press=edit
"#;
    page_worker(source, |input, pages| {
        let edit = |frame: &Frame, name| {
            let press = Action::Press(target(frame, name).unwrap());
            input.send(press).unwrap();
        };
        let first = wait_for(input, pages, |f| target(f, "Edits 0").is_some());
        input.send(Action::Presented(first.receipt.id)).unwrap();
        edit(&first, "Edits 0");
        // Nothing paints this frame, so the next press waits behind it.
        let unpainted = wait_for(input, pages, |f| target(f, "Edits 1").is_some());
        edit(&unpainted, "Edits 1");
        input.send(Action::RequestClose).unwrap();
        wait_for(input, pages, |f| f.closes);
    });
}

#[test]
fn seeded_before_unload_needs_one_listener_on_a_permanent_root() {
    let root = tempfile::tempdir().unwrap();
    let id = r#"{"app": {"id": "dev.exact.close", "name": "Close"}}"#;
    std::fs::write(root.path().join("app.json"), id).unwrap();
    let admit = |source: &str| {
        let plan = contract::compile(source).unwrap();
        api::describe(root.path(), &plan, false).map(drop)
    };
    admit(GUARD).unwrap();
    let child = GUARD.replace(" press=finish", " press=finish beforeunload=before");
    let nested = child.replace("column beforeunload=before:", "column:");
    for source in [child, nested] {
        assert_ne!(source, GUARD);
        let refusal = admit(&source).unwrap_err();
        assert!(refusal.contains("one beforeunload listener"), "{refusal}");
    }
    let path = root.path().join("app.contract");
    let guarded = COLLECTION.replace("    column:", "    column beforeunload=leave:");
    std::fs::write(&path, guarded).unwrap();
    let envelope = contract::compile_path_collection_mapped(&path)
        .unwrap()
        .envelope;
    let refusal = api::origin::describe(root.path(), envelope, false)
        .err()
        .unwrap();
    assert!(
        refusal.contains("collection event Beforeunload"),
        "{refusal}"
    );
    #[cfg(feature = "script")]
    {
        let code = "export function count(text) { return text.length; }";
        let code = exact_js_ibex_compile::compile_module("app.ts", code).unwrap();
        let source = GUARD.replace(
            "component App:",
            "component App:\n  resource size = count(\"aaa\") as shape number",
        );
        let mut plan = contract::compile(&source).unwrap();
        plan.app_id = "dev.exact.close".into();
        api::script::describe(root.path(), &plan, false, code.bytes).unwrap();
    }
}

#[test]
fn seeded_an_action_closes_the_window_of_a_collection() {
    let root = tempfile::tempdir().unwrap();
    device(
        root.path(),
        COLLECTION,
        LaunchUrl::default(),
        |input, pages| {
            let frame = wait_for(input, pages, |f| target(f, "Leave").is_some());
            input.send(Action::Presented(frame.receipt.id)).unwrap();
            let press = Action::Press(target(&frame, "Leave").unwrap());
            input.send(press).unwrap();
            wait_for(input, pages, |f| f.closes);
        },
    );
}

#[cfg(feature = "commands")]
pub(super) mod window_tests {
    use super::*;
    use crate::desktop::layers::tests::{in_app, in_window, labelled};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    pub(in crate::desktop) fn showing(text: &str) -> Vec<Window> {
        let windows = Window::list_toplevels().into_iter();
        let windows = windows.filter_map(|w| w.downcast::<Window>().ok());
        windows
            .filter(|w| labelled(w.upcast_ref(), text).is_some())
            .collect()
    }

    pub(in crate::desktop) async fn until(what: &str, ready: impl Fn() -> bool) {
        for _ in 0..500 {
            if ready() {
                return;
            }
            glib::timeout_future(Duration::from_millis(20)).await;
        }
        panic!("{what}");
    }

    pub(in crate::desktop) async fn press(page: &str, button: &str) {
        until(page, || showing(page).len() == 1).await;
        let label = labelled(showing(page)[0].upcast_ref(), button).unwrap();
        let button = label.ancestor(Button::static_type()).unwrap();
        button.downcast::<Button>().unwrap().emit_clicked();
    }

    /// Wait for a frame on the screen, from which on the window asks its app.
    async fn painted(window: &Window) {
        let clock = window.frame_clock().unwrap();
        let (painted, mut after) = unbounded();
        let watch = clock.connect_after_paint(move |_| drop(painted.unbounded_send(())));
        window.queue_draw();
        after.next().await;
        clock.disconnect(watch);
    }

    pub(in crate::desktop) async fn use_guard() {
        until("initial window", || showing("Idle").len() == 1).await;
        let window = showing("Idle").remove(0);
        painted(&window).await;
        window.close();
        until("the handler", || showing("Finish saving").len() == 1).await;
        press("Finish saving", "Finish saving").await;
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn seeded_before_unload_keeps_an_app_of_one_window() {
        in_app(
            "close_tests::window_tests::seeded_before_unload_keeps_an_app_of_one_window",
            contract::compile(GUARD).unwrap(),
            use_guard(),
            |app, plan| {
                start::show::<false, ()>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
            },
        );
    }

    #[cfg(feature = "facts")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn seeded_before_unload_keeps_the_window_of_an_app_with_queries() {
        in_app(
            "close_tests::window_tests::seeded_before_unload_keeps_the_window_of_an_app_with_queries",
            contract::compile(GUARD).unwrap(),
            use_guard(),
            |app, plan| {
                let catalogue = vector::decode(&app)?;
                facts::resource_window(app, plan, LaunchUrl::default(), false, catalogue, ())
            },
        );
    }

    async fn use_guarded_windows() {
        press("Page /", "Open").await;
        until("two windows", || showing("Leave").len() == 2).await;
        until("the note", || showing("Asked 0").len() == 2).await;
        let note = showing("Page /note/1").remove(0);
        painted(&note).await;
        note.close();
        until("the handler", || showing("Asked 1").len() == 1).await;
        // A window that stays open still takes a request for its note.
        press("Page /", "Open").await;
        glib::timeout_future(Duration::from_millis(500)).await;
        assert_eq!(
            showing("Leave").len(),
            2,
            "the request opened another window"
        );
        press("Page /note/1", "Leave").await;
        until("one window", || showing("Leave").len() == 1).await;
        press("Page /", "Leave").await;
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn seeded_before_unload_keeps_one_of_several_windows() {
        let source = r#"routes nav:
  home "/"
  note "/note/:id"
component App:
  state asked = 0
  action before:
    asked = asked + 1
    preventDefault()
  action open:
    openWindow(path("note", "1"), reuse=true)
  action leave:
    close()
  view:
    column beforeunload=before:
      text `Page ${top(nav).url}`
      text `Asked ${asked}`
      button "Open" press=open
      button "Leave" press=leave
"#;
        in_app(
            "close_tests::window_tests::seeded_before_unload_keeps_one_of_several_windows",
            contract::compile(source).unwrap(),
            use_guarded_windows(),
            |app, plan| {
                windows::run::<false, _>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
            },
        );
    }

    /// Hand the next window to `run` after it is presented and before it has a size.
    pub(in crate::desktop) fn next_window(run: impl FnOnce(Window) + 'static) {
        let run = Cell::new(Some(run));
        Window::toplevels().connect_items_changed(move |windows, at, _, added| {
            if let Some(run) = (added > 0).then(|| run.take()).flatten() {
                let window = windows.item(at).and_downcast::<Window>().unwrap();
                glib::spawn_future_local(async move { run(window) });
            }
        });
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn seeded_a_window_that_closes_before_its_first_frame_is_not_reused() {
        let source = r#"routes nav:
  home "/"
  note "/note"
component App:
  action before:
    preventDefault()
  action open:
    openWindow(path("note"), reuse=true)
  action leave:
    close()
  view:
    column beforeunload=before:
      text `Page ${top(nav).url}`
      button "Open" press=open
      button "Leave" press=leave
"#;
        let flags = Rc::new(RefCell::new(Vec::<Arc<AtomicBool>>::new()));
        let (marks, closed) = (flags.clone(), Rc::new(Cell::new(false)));
        let done = closed.clone();
        let hand = async move {
            until("initial window", || showing("Page /").len() == 1).await;
            next_window(move |window| {
                window.close();
                assert!(marks.borrow()[1].load(Ordering::Acquire));
                done.set(true);
            });
            press("Page /", "Open").await;
            until("the close", || closed.get()).await;
            press("Page /", "Leave").await;
        };
        in_app(
            "close_tests::window_tests::seeded_a_window_that_closes_before_its_first_frame_is_not_reused",
            contract::compile(source).unwrap(),
            hand,
            |app, plan| {
                let launch = LaunchUrl::default();
                windows::sessions::<false, _, _, _>(&app, vector::decode(&app)?, plan, launch, false, |_, _, _, closing| {
                    flags.borrow_mut().push(closing);
                    |_: &exact_plan::Plan, _: &mut api::Images| Ok(((), ()))
                })
            },
        );
    }

    /// The close and the request reach the app at once, in either order.
    async fn use_closing() {
        press("Page /", "Open").await;
        for _ in 0..10 {
            until("the note", || showing("Page /note").len() == 1).await;
            let note = showing("Page /note").remove(0);
            painted(&note).await;
            note.close();
            press("Page /", "Open").await;
            until("a new window", || {
                let notes = showing("Page /note");
                notes.len() == 1 && notes[0] != note
            })
            .await;
        }
        press("Page /note", "Leave").await;
        until("one window", || showing("Leave").len() == 1).await;
        press("Page /", "Leave").await;
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn seeded_a_page_asked_of_a_closing_window_opens_in_a_new_one() {
        in_app(
            "close_tests::window_tests::seeded_a_page_asked_of_a_closing_window_opens_in_a_new_one",
            contract::compile(NOTE).unwrap(),
            use_closing(),
            |app, plan| {
                windows::run::<false, _>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
            },
        );
    }

    /// The command ends when its input does. The app says when its first frame is on the screen.
    #[test]
    #[ignore = "requires a GTK display"]
    fn seeded_the_end_of_the_development_command_does_not_ask() {
        use std::io::{BufRead, BufReader};
        use std::process::{Command, Stdio};
        let name =
            "close_tests::window_tests::seeded_the_end_of_the_development_command_does_not_ask";
        if std::env::var_os("EXACT_TEST_LAUNCH").is_none() {
            let mut app = Command::new(std::env::current_exe().unwrap())
                .arg(format!("desktop::{name}"))
                .args(["--exact", "--ignored", "--nocapture"])
                .env("EXACT_TEST_LAUNCH", "window")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let command = app.stdin.take();
            let mut lines = BufReader::new(app.stdout.take().unwrap()).lines();
            let mut waits = vec!["ready", "shown"];
            assert!(lines.any(|line| {
                let line = line.unwrap();
                waits.retain(|end| !line.ends_with(end));
                waits.is_empty()
            }));
            drop(command);
            lines.for_each(drop);
            assert!(app.wait().unwrap().success());
            return;
        }
        let hand = async {
            until("the window", || showing("Idle").len() == 1).await;
            println!("shown");
        };
        let plan = contract::compile(GUARD).unwrap();
        in_app(name, plan, hand, |app, plan| {
            windows::run::<false, _>(app, plan, LaunchUrl::default(), true, |_| Ok(()))
        });
    }

    async fn use_windows() {
        press("Page /", "Open").await;
        until("two windows", || showing("Leave").len() == 2).await;
        press("Page /note/1", "Next").await;
        until("the next window", || !showing("Page /note/2").is_empty()).await;
        until("the first is closed", || showing("Leave").len() == 2).await;
        assert!(showing("Page /note/1").is_empty());
        press("Page /", "Leave").await;
        until("the last window", || showing("Leave").len() == 1).await;
        assert_eq!(showing("Page /note/2").len(), 1);
        press("Page /note/2", "Leave").await;
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn seeded_close_ends_the_window_that_called_and_the_app_with_its_last() {
        let source = r#"routes nav:
  home "/"
  note "/note/:id"
component App:
  action open:
    openWindow(path("note", "1"), reuse=false)
  action next:
    openWindow(path("note", "2"), reuse=false)
    close()
  action leave:
    close()
  view:
    column:
      text `Page ${top(nav).url}`
      button "Open" press=open
      button "Next" press=next
      button "Leave" press=leave
"#;
        in_app(
            "close_tests::window_tests::seeded_close_ends_the_window_that_called_and_the_app_with_its_last",
            contract::compile(source).unwrap(),
            use_windows(),
            |app, plan| {
                windows::run::<false, _>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
            },
        );
    }

    async fn use_one_window() {
        press("Page", "Ask").await;
        press("Really?", "Leave").await;
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn seeded_close_under_a_dialog_ends_an_app_of_one_window() {
        let source = r#"component App:
  action ask:
    showModal("question")
  action leave:
    close()
  view:
    column:
      text "Page"
      button "Ask" press=ask
      dialog id="question" width=200 height=100:
        text "Really?"
        button "Leave" press=leave
"#;
        in_window(
            "close_tests::window_tests::seeded_close_under_a_dialog_ends_an_app_of_one_window",
            contract::compile(source).unwrap(),
            use_one_window(),
        );
    }
}
