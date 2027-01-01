use super::*;
use crate::providers::{tests::private_log, Package};
use exact_module_schema::local;
use gtk4::{gio, glib, glib::Variant};
use std::collections::BTreeMap;
use std::sync::mpsc::{channel, Receiver as Calls};
use std::time::{Duration, Instant};
use std::{fs, path::Path};

const ID: &str = "org.example.clicks";
const LIMIT: Duration = Duration::from_secs(8);
const ORDINARY: &str = r#"use scheduleLocal, notificationclick, NotificationEvent from "PACKAGE"
routes nav:
  home "/":
    note "/notes/:id"
TYPES
component App:
  state heard = ""
  action receive(e: NotificationEvent):
    heard = `${heard}<${e.id},${e.title},${e.body},${e.action},${e.reply},${e.data}>`
    copyText(e.title)
  action post:
    scheduleLocal(id="gate", title="Visitor", body="Door")
  action route:
    scheduleLocal(id="note", title="Review", tapUrl=path("note", "42"))
  view:
    column notificationclick=receive:
      text `Heard ${heard}`
      text `Page ${top(nav).name}`
      button "Post" press=post
      button "Route" press=route
LIST
"#;
#[cfg(feature = "origin")]
const TYPES: &str = "type Note = { id: string, title: string }\ncollection notes: Note key id origin:\n  order (id)";
#[cfg(feature = "origin")]
const LIST: &str = "      list virtualized=true height=200 estimated-item-height=48:\n        for n in notes:\n          text n.title";
/// The window of another app, which has the focus when the person clicks.
const OTHER: &str = "another app";
const EVENT: &str = "<gate,Visitor,Door,,,{}>";

type Post = (String, BTreeMap<String, Variant>);

/// The desktop's side: the portal's calls, and the clicks of a person.
struct Desk {
    bus: gio::DBusConnection,
    calls: Calls<(String, Variant)>,
}

fn on_window<T: Send + 'static>(run: impl Fn(&gtk4::Window) -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = channel();
    glib::MainContext::default().invoke(move || {
        let mut windows = gtk4::Window::list_toplevels().into_iter();
        let window = windows.find(|w| w.widget_name() != OTHER);
        let _ = tx.send(window.and_downcast::<gtk4::Window>().map(|w| run(&w)));
    });
    rx.recv_timeout(LIMIT).expect("the app has stopped")
}

fn find(from: &gtk4::Widget, wanted: &dyn Fn(&gtk4::Widget) -> bool) -> Option<gtk4::Widget> {
    if from.is_mapped() && wanted(from) {
        return Some(from.clone());
    }
    let mut children = std::iter::successors(from.first_child(), |w| w.next_sibling());
    children.find_map(|child| find(&child, wanted))
}

fn says(from: &gtk4::Widget, text: &str) -> bool {
    let label = |w: &gtk4::Widget| {
        w.downcast_ref::<gtk4::Label>()
            .is_some_and(|l| l.text() == text)
    };
    find(from, &label).is_some()
}

fn shows(text: String) -> bool {
    on_window(move |w| says(w.upcast_ref(), &text)).unwrap_or(false)
}

#[track_caller]
fn until(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < LIMIT, "no {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Whether the app's window has the time of this click, or of a later focus.
fn started_at(time: u32) -> bool {
    // Some window managers have the time on a window of its own.
    let read = r#"for window in $(xdotool search --name '^Clicks$'); do
        own=$(xprop -notype -id $window _NET_WM_USER_TIME_WINDOW | grep -o '0x.*')
        for id in $window $own; do xprop -notype -id $id _NET_WM_USER_TIME; done
    done"#;
    let output = std::process::Command::new("sh").args(["-c", read]).output();
    let output = String::from_utf8(output.unwrap().stdout).unwrap();
    let mut times = output
        .lines()
        .filter_map(|line| line.strip_prefix("_NET_WM_USER_TIME = "));
    times.any(|shown| shown.parse::<u32>().unwrap() >= time)
}

/// The action copies the title of its reminder.
#[track_caller]
fn copies() {
    let copied = |w: &gtk4::Window| {
        let content = w.clipboard().content()?;
        content.value(glib::Type::STRING).ok()?.get().ok()
    };
    until("copy", || {
        on_window(copied) == Some(Some("Visitor".to_owned()))
    });
    on_window(|w| w.clipboard().set_text(""));
}

#[track_caller]
fn heard(times: usize) {
    let text = format!("Heard {}", EVENT.repeat(times));
    until(&text, || shows(text.clone()));
}

/// Press a button of the page.
#[track_caller]
fn press(label: &'static str) {
    until(label, || {
        on_window(move |window| {
            let named = |w: &gtk4::Widget| w.is::<gtk4::Button>() && says(w, label);
            let button = find(window.upcast_ref(), &named).and_downcast::<gtk4::Button>();
            button.inspect(|b| b.emit_clicked()).is_some()
        })
        .unwrap_or(false)
    });
}

impl Desk {
    /// Press a button of the page, and return the reminder that it posts.
    fn press(&self, label: &'static str) -> BTreeMap<String, Variant> {
        press(label);
        let (method, args) = self.calls.recv_timeout(LIMIT).unwrap();
        assert_eq!(method, "AddNotification");
        let (_, fields): Post = args.get().unwrap();
        fields
    }

    /// Press a button, and return the token of its reminder.
    fn post(&self, label: &'static str) -> String {
        let fields = self.press(label);
        assert_eq!(fields["default-action"].str(), Some("app.open-reminder"));
        fields["default-action-target"].str().unwrap().to_owned()
    }

    fn call(&self, to: &str, path: &str, interface: &str, method: &str, args: Variant) -> Variant {
        self.bus
            .call_sync(
                Some(to),
                path,
                interface,
                method,
                Some(&args),
                None,
                gio::DBusCallFlags::NO_AUTO_START,
                5000,
                gio::Cancellable::NONE,
            )
            .unwrap()
    }

    fn runs(&self) -> bool {
        let bus = "org.freedesktop.DBus";
        let args = (ID,).to_variant();
        let owned = self.call(bus, "/org/freedesktop/DBus", bus, "NameHasOwner", args);
        owned.get() == Some((true,))
    }

    /// Click a reminder while another window has the focus.
    #[track_caller]
    fn click_from_another_app(&self, token: &str, hidden: bool) {
        let (tx, rx) = channel();
        glib::MainContext::default().invoke(move || {
            let other = gtk4::Window::new();
            other.set_widget_name(OTHER);
            other.set_title(Some(OTHER));
            other.present();
            let _ = tx.send(glib::SendWeakRef::from(other.downgrade()));
        });
        let other = rx.recv_timeout(LIMIT).unwrap();
        until("focus", || {
            let focus = ["search", "--onlyvisible", "--name", OTHER, "windowfocus"];
            let asked = std::process::Command::new("xdotool").args(focus).status();
            asked.unwrap().success() && on_window(|w| w.is_active()) == Some(false)
        });
        on_window(move |w| w.set_visible(!hidden));
        self.click(token);
        copies();
        on_window(move |_| other.upgrade().unwrap().destroy());
    }

    /// Activate the app as the portal does, once the app owns its name. The token has the
    /// time of the click, by which an X11 desktop decides whether to give the focus.
    /// Return that time, as X11 counts it.
    fn click(&self, token: &str) -> u32 {
        until("app on the bus", || self.runs());
        let time = (glib::monotonic_time() / 1000) as u32;
        // X11 refuses a time ahead of the server's clock, which can lag by a tick.
        std::thread::sleep(Duration::from_millis(10));
        let activation = format!("click_TIME{time}");
        let platform = BTreeMap::from([("activation-token", activation.to_variant())]);
        let args = ("open-reminder", vec![token.to_variant()], platform).to_variant();
        let path = format!("/{}", ID.replace('.', "/"));
        let interface = "org.freedesktop.Application";
        self.call(ID, &path, interface, "ActivateAction", args);
        time
    }

    /// Time for a second delivery to show.
    fn rest(&self) {
        std::thread::sleep(Duration::from_millis(400));
        assert!(
            self.calls.try_recv().is_err(),
            "the app withdrew a reminder"
        );
    }

    fn close(&self) {
        on_window(|w| w.close());
    }
}

/// Serve the portal on a connection and a thread of its own.
fn desk() -> Desk {
    let (send, calls) = channel();
    let (ready, opened) = channel();
    std::thread::spawn(move || {
        let context = glib::MainContext::new();
        let serve = || {
            let address =
                gio::dbus_address_get_for_bus_sync(gio::BusType::Session, gio::Cancellable::NONE);
            let flags = gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
                | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION;
            let bus = gio::DBusConnection::for_address_sync(
                &address.unwrap(),
                flags,
                None,
                gio::Cancellable::NONE,
            )
            .unwrap();
            let node = gio::DBusNodeInfo::for_xml(
                r#"<node><interface name="org.freedesktop.portal.Notification">
                <method name="AddNotification"><arg type="s"/><arg type="a{sv}"/></method>
                <method name="RemoveNotification"><arg type="s"/></method></interface>
                <interface name="org.freedesktop.host.portal.Registry">
                <method name="Register"><arg type="s"/><arg type="a{sv}"/></method></interface></node>"#,
            )
            .unwrap();
            let objects: Vec<_> = node
                .interfaces()
                .iter()
                .map(|interface| {
                    let send = send.clone();
                    bus.register_object(crate::providers::notifications::PATH, interface)
                        .method_call(move |_, _, _, _, method, args, reply| {
                            if method != "Register" {
                                let _ = send.send((method.to_owned(), args));
                            }
                            reply.return_value(None);
                        })
                        .build()
                        .unwrap()
                })
                .collect();
            let named = ready.clone();
            let owner = gio::bus_own_name_on_connection(
                &bus,
                crate::providers::notifications::DESKTOP,
                gio::BusNameOwnerFlags::NONE,
                move |bus, _| named.send(bus).unwrap(),
                |_, _| {},
            );
            glib::MainLoop::new(Some(&context), false).run();
            drop((owner, objects));
        };
        context.with_thread_default(serve).unwrap();
    });
    let bus = opened.recv_timeout(LIMIT).unwrap();
    Desk { bus, calls }
}

/// Open the app as its executable does with `flag`, and return when its window closes.
fn run(root: &Path, flag: Option<&str>) -> Result<(), String> {
    run_with(root, flag, |package| package)
}

fn run_with(
    root: &Path,
    flag: Option<&str>,
    wrap: impl FnOnce(Package) -> Package,
) -> Result<(), String> {
    let entry = root.join("app.contract");
    let compiled = contract::compile_path_ported_for_target(&entry, "linux").unwrap();
    let mut linked = api::providers::Linked::default();
    let plan = match compiled {
        contract::PortCompiled::Ordinary(plan, _) => plan,
        contract::PortCompiled::Collection(compiled) => {
            linked.collection = Some(compiled.envelope);
            linked.envelope_for(false).unwrap().unwrap().into_plan()
        }
    };
    let app = linked.describe(root, &plan, false).unwrap();
    let data = api::encode(&app, &plan).unwrap();
    use sha2::{Digest, Sha256};
    let (app, plan) = api::providers::decode(&data, Sha256::digest(&data).into()).unwrap();
    let provider = include_bytes!("../providers/notifications.rs");
    let (release, schemas) = local::linux_providers(root, &plan, provider, |_| {
        Some(exact_pkg_notifications::schema())
    })
    .unwrap();
    let schema = serde_json::to_vec(&schemas[0]).unwrap();
    let release = serde_json::to_vec(&release).unwrap();
    let launch = Launch {
        flag: flag.map(Into::into),
        ..Default::default()
    };
    Package::with_reminders(&schema, |package| {
        let package = wrap(package).with_permission(crate::providers::allowed);
        #[cfg(feature = "commands")]
        if api::opens_windows(&plan) {
            let shared = package.shared();
            let linked = || {
                Ok(Linked {
                    release: &release,
                    packages: vec![shared.package()],
                    factories: &[],
                })
            };
            return provider_windows(app, plan, linked, launch);
        }
        let linked = Linked {
            release: &release,
            packages: vec![package],
            factories: &[],
        };
        show_providers(app, plan, linked, launch)
    })
}

/// The folder of an app that posts reminders, in the private data folder of this test.
fn app(source: &str) -> std::path::PathBuf {
    let root = glib::user_data_dir().join("app");
    fs::create_dir(&root).unwrap();
    let package = exact_pkg_notifications::PACKAGE_ID;
    let source = source.replace("PACKAGE", package);
    let manifest = serde_json::json!({
        "app": {"id": ID, "name": "Clicks"},
        "packages": [package], "grants": ["notifications.deliver"]
    });
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    fs::write(root.join("app.contract"), source).unwrap();
    root
}

/// Install the desktop file of this program.
fn install() {
    let applications = glib::user_data_dir().join("applications");
    fs::create_dir_all(&applications).unwrap();
    let program = std::env::current_exe().unwrap();
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Clicks\nExec={}\nDBusActivatable=true\n",
        program.display()
    );
    fs::write(applications.join(format!("{ID}.desktop")), entry).unwrap();
}

fn click_in_each_state(source: &str) {
    if let Some(log) = private_log() {
        // One line for each click on a used reminder.
        let line = "The reminder was used, replaced or has expired. Nothing ran.\n";
        assert_eq!(log.matches(line).count(), 3, "{log}");
        return;
    }
    let root = app(source);
    install();
    gtk4::init().unwrap();

    let desk = desk();
    let (left, exited) = channel();
    let person = std::thread::spawn(move || {
        let act = || {
            // Behind another window, then hidden. A second click with the same token does nothing.
            let first = desk.post("Post");
            desk.click_from_another_app(&first, false);
            heard(1);
            let second = desk.post("Post");
            desk.click_from_another_app(&second, true);
            until("window", || on_window(|w| w.is_visible()) == Some(true));
            heard(2);
            desk.click(&first);
            desk.click(&second);
            desk.rest();
            heard(2);
            // A path opens its page once and runs no action.
            let routed = desk.post("Route");
            desk.click(&routed);
            until("note", || shows("Page note".into()));
            desk.rest();
            heard(2);
            // The reminder outlives the app.
            let last = desk.post("Post");
            desk.close();
            until("exit", || !desk.runs());
            left.send(()).unwrap();
            let time = desk.click(&last);
            copies();
            assert!(started_at(time));
            heard(1);
            assert!(shows("Page home".into()));
            desk.click(&last);
            desk.rest();
            heard(1);
            desk.close();
        };
        // The app would run on without its person.
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(act)).is_err() {
            std::process::exit(101);
        }
    });
    run(&root, None).unwrap();
    exited.recv_timeout(LIMIT).unwrap();
    run(&root, Some("--dbus")).unwrap();
    person.join().unwrap();
}

#[cfg(feature = "clipboard")]
#[test]
#[ignore = "requires a GTK display"]
fn seeded_a_reminder_click_runs_the_root_action_once() {
    click_in_each_state(&ORDINARY.replace("TYPES\n", "").replace("LIST\n", ""));
}

#[cfg(all(feature = "clipboard", feature = "origin"))]
#[test]
#[ignore = "requires a GTK display"]
fn seeded_a_reminder_click_runs_the_root_action_of_a_collection_once() {
    click_in_each_state(&ORDINARY.replace("TYPES", TYPES).replace("LIST", LIST));
}

#[cfg(feature = "clipboard")]
#[path = "reminder_time_tests.rs"]
mod times;

#[cfg(all(feature = "clipboard", feature = "commands"))]
#[path = "reminder_windows_tests.rs"]
mod windows;

/// The window of an app without a clipboard follows its focus for this call alone. The portal of
/// this test has no notification server beside it, so nothing shows a reminder.
#[cfg(not(feature = "clipboard"))]
#[test]
#[ignore = "requires a GTK display"]
fn seeded_a_press_in_the_window_in_front_requests_permission() {
    if private_log().is_some() {
        return;
    }
    let root = app(
        r#"use requestNotificationPermission, NotificationStatus from "PACKAGE"
component App:
  state said = ""
  mutation answer as shape NotificationStatus
    then told
    on failed(e):
      said = e.message
  action told(a: NotificationStatus):
    said = a.state
  action ask:
    send answer = requestNotificationPermission()
  view:
    column:
      button "Allow" press=ask
      text `Reminders ${said}`
"#,
    );
    gtk4::init().unwrap();
    let desk = desk();
    let person = std::thread::spawn(move || {
        let act = || {
            until("focus", || on_window(|w| w.is_active()) == Some(true));
            press("Allow");
            until("answer", || shows("Reminders denied".into()));
            desk.close();
        };
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(act)).is_err() {
            std::process::exit(101);
        }
    });
    run(&root, None).unwrap();
    person.join().unwrap();
}

/// A program chooses the features of the window that it opens.
#[cfg(all(feature = "clipboard", feature = "origin", not(feature = "commands")))]
#[test]
#[ignore = "runs with the window tests of reminders"]
fn a_program_without_commands_refuses_a_collection_with_reminders_that_needs_them() {
    if private_log().is_some() {
        return;
    }
    let plain = ORDINARY.replace("TYPES", TYPES).replace("LIST", LIST);
    let field = r#"textarea value=heard input=edit decorations=TextDecorations(value=heard, spans=[TextDecorationSpan(name="comment", start=0, end=0)]) aria-label="Heard"
      button "Post""#;
    let edit = "  action edit(next: string):\n    heard = next\n  view:";
    let painted = plain
        .replace("  view:", edit)
        .replace(
            "routes nav:",
            "decoration comment color=\"#15803d\"\nroutes nav:",
        )
        .replace("button \"Post\"", field);
    let root = app(&plain);
    assert_eq!(run(&root, Some("--verify")), Ok(()));
    let painted = painted.replace("PACKAGE", exact_pkg_notifications::PACKAGE_ID);
    fs::write(root.join("app.contract"), painted).unwrap();
    let refused = "Linux module presenter lacks the required window commands";
    assert_eq!(run(&root, Some("--verify")), Err(refused.into()));
}

#[cfg(feature = "commands")]
const PAINTED: &str = r##"use scheduleLocal from "PACKAGE"
decoration comment color="#15803d"
TYPES
component App:
  state source = "// note"
  state said = ""
  state pointer = 0
  action edit(next: string):
    source = next
  action down(e: PointerEvent):
    pointer = e.pointerId
  action chosen(s: Selection):
    said = s.text
  action post:
    scheduleLocal(id="gate", title="Visitor", body="Door")
    copyText("Visitor")
  view:
    column gap=20:
      textarea value=source input=edit decorations=TextDecorations(value=source, spans=[TextDecorationSpan(name="comment", start=0, end=2)]) width=240 height=80 aria-label="Source"
      text "Words" user-select="text" selectionchange=chosen
      text "Hold" pointerdown=down
      text `Said ${said}`
      text `Pointer ${pointer}`
      button "Post" press=post
LIST
"##;

/// The characters of the page's text area that have the colour of the comment.
#[cfg(feature = "commands")]
fn painted() -> Option<String> {
    on_window(|window| {
        let area = find(window.upcast_ref(), &|w| w.is::<gtk4::TextView>())?;
        let buffer = area.downcast::<gtk4::TextView>().unwrap().buffer();
        let green = gtk4::gdk::RGBA::parse("#15803d").unwrap();
        let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
        let inked = text.chars().enumerate().filter(|(at, _)| {
            let tags = buffer.iter_at_offset(*at as i32).tags();
            tags.iter().any(|t| t.foreground_rgba() == Some(green))
        });
        Some(inked.map(|(_, c)| c).collect())
    })
    .flatten()
}

/// Send `args` with the pointer in the middle of a text.
#[cfg(feature = "commands")]
fn point(label: &'static str, args: &[&str]) {
    let spot = on_window(move |window| {
        let label = find(window.upcast_ref(), &|w| {
            w.is::<gtk4::Label>() && says(w, label)
        })?;
        let bounds = label.compute_bounds(window)?;
        let (left, top) = window.surface_transform();
        let x = left + f64::from(bounds.x() + bounds.width() / 2.);
        let y = top + f64::from(bounds.y() + bounds.height() / 2.);
        Some((x.to_string(), y.to_string()))
    });
    let (x, y) = spot.flatten().expect(label);
    let name = std::process::Command::new("xdotool")
        .args(["search", "--onlyvisible", "--name", "^Clicks$"])
        .args(["mousemove", "--window", "%1", &x, &y])
        .args(args)
        .status();
    assert!(name.unwrap().success());
}

/// The range has its colour, and a paragraph's selection and a pointer reach the app. A reminder
/// still leaves for the desktop.
#[cfg(feature = "commands")]
fn paints_and_hears(source: &str) {
    if private_log().is_some() {
        return;
    }
    let root = app(source);
    gtk4::init().unwrap();
    let desk = desk();
    let person = std::thread::spawn(move || {
        let act = || {
            until("painted range", || painted().as_deref() == Some("//"));
            point("Words", &["click", "--repeat", "2", "1"]);
            until("selection", || shows("Said Words".into()));
            point("Hold", &["click", "1"]);
            until("pointer", || shows("Pointer 1".into()));
            assert_eq!(desk.press("Post")["title"].str(), Some("Visitor"));
            copies();
            desk.close();
        };
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(act)).is_err() {
            std::process::exit(101);
        }
    });
    run(&root, None).unwrap();
    person.join().unwrap();
}

#[cfg(all(feature = "clipboard", feature = "commands"))]
#[test]
#[ignore = "requires a GTK display"]
fn a_window_with_reminders_paints_ranges_and_hears_selections_and_pointers() {
    paints_and_hears(&PAINTED.replace("TYPES\n", "").replace("LIST\n", ""));
}

#[cfg(all(feature = "clipboard", feature = "commands", feature = "origin"))]
#[test]
#[ignore = "requires a GTK display"]
fn a_collection_with_reminders_paints_ranges_and_hears_selections_and_pointers() {
    paints_and_hears(&PAINTED.replace("TYPES", TYPES).replace("LIST", LIST));
}
