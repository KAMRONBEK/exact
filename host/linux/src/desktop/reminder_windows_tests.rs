//! Reminders of an app with two windows.
use super::*;

const PAGES: &str = r#"use scheduleLocal, cancelLocal, notificationclick, NotificationEvent from "PACKAGE"
routes nav:
  home "/"
  note "/notes/:id"
component App:
  state heard = ""
  action receive(e: NotificationEvent):
    heard = `${heard}<${e.id}>`
    copyText(e.id)
  action post:
    scheduleLocal(id="gate", title="Visitor", body="Door")
  action tea:
    scheduleLocal(id="tea", title="Tea", body="Hot")
  action drop:
    cancelLocal(id="tea")
  action another:
    openWindow(path("note", "1"), reuse=false)
  view:
    column notificationclick=receive:
      head title=`Clicks ${top(nav).name}`
      text `${top(nav).name} heard [${heard}]`
      button "Post" press=post
      button "Tea" press=tea
      button "Drop" press=drop
      button "Open" press=another
"#;

/// Runs `act` on the window that shows `page`.
fn on_page<T: Send + 'static>(
    page: &'static str,
    act: impl Fn(&gtk4::Window) -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = channel();
    glib::MainContext::default().invoke(move || {
        let title = format!("Clicks {page}");
        let windows = gtk4::Window::list_toplevels().into_iter();
        let mut windows = windows.filter_map(|w| w.downcast::<gtk4::Window>().ok());
        let window = windows.find(|w| w.title().is_some_and(|t| t == title));
        let _ = tx.send(window.map(|w| act(&w)));
    });
    rx.recv_timeout(LIMIT).expect("the app has stopped")
}

#[track_caller]
fn press_on(page: &'static str, label: &'static str) {
    until(label, || {
        on_page(page, move |window| {
            let named = |w: &gtk4::Widget| w.is::<gtk4::Button>() && says(w, label);
            let button = find(window.upcast_ref(), &named).and_downcast::<gtk4::Button>();
            button.inspect(|b| b.emit_clicked()).is_some()
        })
        .unwrap_or(false)
    });
}

#[track_caller]
fn heard_on(page: &'static str, events: &str) {
    let text = format!("{page} heard [{events}]");
    until(&text.clone(), || {
        let text = text.clone();
        on_page(page, move |w| says(w.upcast_ref(), &text)).unwrap_or(false)
    });
}

/// The person goes to the window.
#[track_caller]
fn use_page(page: &'static str) {
    let (tx, rx) = channel();
    let asked = on_page(page, move |window| {
        let (window, tx) = (window.clone(), tx.clone());
        glib::spawn_future_local(async move {
            let _ = tx.send(focus::give(&window).await);
        });
    });
    asked.unwrap();
    rx.recv_timeout(focus::LIMIT + LIMIT).unwrap().unwrap();
}

#[test]
#[ignore = "requires a GTK display with xdotool"]
fn seeded_a_click_goes_to_the_window_used_last() {
    if private_log().is_some() {
        return;
    }
    let root = app(PAGES);
    install();
    gtk4::init().unwrap();
    let desk = desk();
    let person = std::thread::spawn(move || {
        let act = || {
            let sent = |expected: &str| {
                let (method, args) = desk.calls.recv_timeout(LIMIT).unwrap();
                assert_eq!(method, expected);
                args
            };
            let token = || {
                let (_, fields): Post = sent("AddNotification").get().unwrap();
                fields["default-action-target"].str().unwrap().to_owned()
            };
            heard_on("home", "");
            press_on("home", "Open");
            heard_on("note", "");
            // The window that posted a reminder is not the one that hears it.
            use_page("note");
            press_on("home", "Post");
            desk.click(&token());
            heard_on("note", "<gate>");
            use_page("home");
            press_on("note", "Post");
            desk.click(&token());
            heard_on("home", "<gate>");
            // One window takes back what the other posted.
            press_on("note", "Tea");
            let (id, _): Post = sent("AddNotification").get().unwrap();
            press_on("home", "Drop");
            assert_eq!(sent("RemoveNotification").get(), Some((id,)));
            // The reminders stay when the window that posted them closes.
            press_on("note", "Post");
            let last = token();
            on_page("note", |w| w.close());
            until("one window", || on_page("note", |_| ()).is_none());
            desk.rest();
            desk.click(&last);
            heard_on("home", "<gate><gate>");
            on_page("home", |w| w.close());
            until("exit", || !desk.runs());
        };
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(act)).is_err() {
            std::process::exit(101);
        }
    });
    run(&root, None).unwrap();
    person.join().unwrap();
}

/// The first window closes, and the app stays on the bus for the other.
#[test]
#[ignore = "requires a GTK display"]
fn a_click_reaches_the_window_that_is_left() {
    if private_log().is_some() {
        return;
    }
    let root = app(PAGES);
    install();
    gtk4::init().unwrap();
    let desk = desk();
    let person = std::thread::spawn(move || {
        let act = || {
            heard_on("home", "");
            press_on("home", "Open");
            heard_on("note", "");
            on_page("home", |w| w.close());
            until("one window", || on_page("home", |_| ()).is_none());
            press_on("note", "Post");
            let (_, args) = desk.calls.recv_timeout(LIMIT).unwrap();
            let (_, fields): Post = args.get().unwrap();
            desk.click(fields["default-action-target"].str().unwrap());
            heard_on("note", "<gate>");
            on_page("note", |w| w.close());
            until("exit", || !desk.runs());
        };
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(act)).is_err() {
            std::process::exit(101);
        }
    });
    run(&root, None).unwrap();
    person.join().unwrap();
}
