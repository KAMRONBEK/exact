use super::*;
use std::time::Instant;

const APP: &str = r#"routes nav:
  home "/"
type Page = { restores: number, visibilityState: string }
component App:
  resource page = exactPage() as shape Page
  state waiting = 1
  state muted = false
  state tried = 0
  state off = false
  action other:
    openWindow(path("home"), reuse=false)
  action disable:
    off = !off
  action show:
    focus()
  action away:
    tried = tried + 1
    hideWindow()
  action leave:
    close()
  action more:
    waiting = waiting + 1
  action mute:
    muted = !muted
  action attach:
    showPicker("docs")
  view:
    column:
      button -exact-menu="status" aria-label="Sessions" title=`${waiting} waiting` popovertarget="tools" press=show disabled=off testId="item":
        image (muted ? "assets/dot.png" : waiting == 2 ? "assets/ink.svg" : "symbol:star-fill") width=16 height=16
      column id="tools" popover="auto" role="menu":
        button "Show _window" press=show popovertarget="tools" popovertargetaction="hide"
        hr
        button "Mute" press=mute popovertarget="tools" popovertargetaction="hide" aria-checked=muted
        button "More" press=more popovertarget="tools" popovertargetaction="hide" disabled=muted
        button "Other" press=other popovertarget="tools" popovertargetaction="hide"
        button "Attach" press=attach popovertarget="tools" popovertargetaction="hide"
      input id="docs" type="file" display="none" aria-label="Document"
      image "assets/dot.png" width=16 height=16
      text `Tried ${tried}`
      text `Back ${page.restores} ${page.visibilityState}`
      button "Hide" press=away
      button "Off" press=disable
      button "Leave" press=leave testId="leave"
"#;

#[test]
fn seeded_a_status_item_takes_no_room_in_the_page() {
    let source = r#"component App:
  view:
    column gap=8:
      text "First"
      button "Item" -exact-menu="status" width=30 height=30
      text "Next" testId="next"
"#;
    let item = source.lines().find(|line| line.contains("Item")).unwrap();
    let next = |source: &str| {
        let plan = contract::compile(source).unwrap();
        let links = api::window_links(&plan);
        let host = crate::Host::boot_product(plan, "/", (), (), (400, 300), links);
        let host: crate::Host = host.unwrap();
        let next = host.find("next").unwrap();
        host.snapshot().window_frame(next).unwrap()
    };
    assert_eq!(next(source), next(&source.replace(item, "")));
}

/// A panel on the session bus.
struct Panel {
    bus: DBusConnection,
    context: glib::MainContext,
    item: Rc<RefCell<Option<String>>>,
    owner: Rc<RefCell<Option<gio::OwnerId>>>,
    /// Stop before the answer to the app's next question.
    leaves: Rc<Cell<bool>>,
}

impl Panel {
    fn new(context: &glib::MainContext) -> Self {
        let address =
            gio::dbus_address_get_for_bus_sync(gio::BusType::Session, gio::Cancellable::NONE);
        let flags = Flags::AUTHENTICATION_CLIENT | Flags::MESSAGE_BUS_CONNECTION;
        let bus = DBusConnection::for_address_sync(
            &address.unwrap(),
            flags,
            None,
            gio::Cancellable::NONE,
        )
        .unwrap();
        let node = gio::DBusNodeInfo::for_xml(
            r#"<node><interface name="org.kde.StatusNotifierWatcher">
            <method name="RegisterStatusNotifierItem"><arg type="s"/></method>
            <property name="IsStatusNotifierHostRegistered" type="b" access="read"/>
            </interface></node>"#,
        )
        .unwrap();
        let item = Rc::new(RefCell::default());
        let registered = item.clone();
        let (owner, leaves) = (
            Rc::<RefCell<Option<_>>>::default(),
            Rc::<Cell<bool>>::default(),
        );
        let (named, leaving) = (owner.clone(), leaves.clone());
        bus.register_object(WATCHER_PATH, &node.lookup_interface(WATCHER).unwrap())
            .method_call(move |_, _, _, _, _, args, reply| {
                registered.replace(args.child_value(0).get::<String>());
                reply.return_value(None);
            })
            .property(move |_, _, _, _, _| {
                if leaving.take() {
                    gio::bus_unown_name(named.take().unwrap());
                }
                true.to_variant()
            })
            .build()
            .unwrap();
        Self {
            bus,
            context: context.clone(),
            item,
            owner,
            leaves,
        }
    }

    fn open(&mut self) {
        let flags = gio::BusNameOwnerFlags::NONE;
        let owner =
            gio::bus_own_name_on_connection(&self.bus, WATCHER, flags, |_, _| {}, |_, _| {});
        self.owner.replace(Some(owner));
        self.until("a registration", |p| p.item.borrow().is_some());
    }

    fn quit(&mut self) {
        gio::bus_unown_name(self.owner.take().unwrap());
        self.item.take();
    }

    fn until(&self, what: &str, done: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        while !done(self) {
            assert!(start.elapsed() < Duration::from_secs(20), "no {what}");
            self.context.iteration(false);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Time for a wrong effect to show.
    fn rest(&self) {
        let start = Instant::now();
        self.until("rest", |_| start.elapsed() > Duration::from_millis(500));
    }

    fn call(&self, path: &str, interface: &str, method: &str, args: Variant) -> Variant {
        let item = self.item.borrow().clone();
        let (none, wait) = (gio::DBusCallFlags::NONE, 5000);
        self.bus
            .call_sync(
                item.as_deref(),
                path,
                interface,
                method,
                Some(&args),
                None,
                none,
                wait,
                gio::Cancellable::NONE,
            )
            .unwrap()
    }

    /// Each row's number, label, whether it can be chosen and whether it is on.
    fn menu(&self) -> Vec<(i32, String, bool, bool)> {
        let args = (0i32, -1i32, Vec::<String>::new()).to_variant();
        let reply = self.call(MENU_PATH, MENU, "GetLayout", args);
        let rows = reply.child_value(1).child_value(2);
        let row = |row: Variant| {
            let (id, p, _): (i32, Properties, Vec<Variant>) = row.as_variant()?.get()?;
            let label = p.get("label").and_then(|v| v.get()).unwrap_or_default();
            let enabled = p.get("enabled").is_none_or(|v| v.get() == Some(true));
            Some((id, label, enabled, p.contains_key("toggle-state")))
        };
        rows.iter().filter_map(row).collect()
    }

    fn click(&self, label: &str) {
        let id = self
            .menu()
            .into_iter()
            .find(|row| row.1 == label)
            .unwrap()
            .0;
        let args = (id, "clicked", 0i32.to_variant(), 0u32).to_variant();
        self.call(MENU_PATH, MENU, "Event", args);
    }

    fn read(&self, property: &str) -> Variant {
        let args = (ITEM, property).to_variant();
        let reply = self.call(ITEM_PATH, "org.freedesktop.DBus.Properties", "Get", args);
        reply.child_value(0).as_variant().unwrap()
    }

    fn tip(&self) -> String {
        self.read("ToolTip").child_value(2).get().unwrap()
    }

    /// The middle of the smaller picture, or nothing for a name in the theme.
    fn dot(&self) -> Option<[u8; 4]> {
        let drawn: Vec<Pixels> = self.read("IconPixmap").get().unwrap();
        let at = (11 * 22 + 11) * 4;
        drawn.first()?.2[at..at + 4].try_into().ok()
    }

    /// The app asks for a panel after it registers, so a first try can be too early.
    fn put_away(&self) {
        self.until("hidden window", |_| !hide());
    }

    fn window(&self, visible: bool) {
        let shown = |_: &Self| on_gtk(|w| w.is_visible()) == visible;
        self.until(&format!("window with visible={visible}"), shown);
    }
}

fn on_gtk<T: Send + 'static>(run: impl Fn(&Window) -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    glib::MainContext::default().invoke(move || {
        // A dialog that has closed can still be in the list.
        let all = Window::list_toplevels().into_iter();
        let mut all = all.filter_map(|w| w.downcast::<Window>().ok());
        if let Some(window) = all.find(|w| !w.is_modal()) {
            let _ = tx.send(run(&window));
        }
    });
    rx.recv_timeout(Duration::from_secs(20))
        .expect("the app has ended")
}

fn find(from: &impl IsA<Widget>, wanted: impl Fn(&Widget) -> bool) -> Option<Widget> {
    let mut widgets = vec![from.clone().upcast()];
    while let Some(widget) = widgets.pop() {
        if widget.is_mapped() && wanted(&widget) {
            return Some(widget);
        }
        let children = std::iter::successors(widget.first_child(), |w| w.next_sibling());
        widgets.extend(children);
    }
    None
}

fn says(from: &impl IsA<Widget>, text: &str) -> bool {
    let says = |w: &Widget| w.downcast_ref::<Label>().is_some_and(|l| l.text() == text);
    find(from, says).is_some()
}

/// Press a button of the page. Returns whether the window shows it.
fn press(label: &'static str) -> bool {
    on_gtk(move |window| {
        let named = |w: &Widget| w.is::<Button>() && says(w, label);
        let button = find(window, named).and_downcast::<Button>();
        button.inspect(|b| b.emit_clicked()).is_some()
    })
}

fn hide() -> bool {
    press("Hide")
}

fn windows() -> usize {
    on_gtk(|_| {
        Window::list_toplevels()
            .iter()
            .filter(|w| w.is_visible())
            .count()
    })
}

/// Set in a process that launches the app again, to its `--url` or to nothing.
const AGAIN: &str = "EXACT_TRAY_AGAIN";

/// The argument of an app that the login starts.
const LOGIN: &str = "--exact-login";

/// How this process was launched: with a URL, by the login or with nothing.
fn entry() -> LaunchUrl {
    let args = std::env::var_os(AGAIN).filter(|args| !args.is_empty());
    let args = args.map_or(vec![], |arg| match arg == LOGIN {
        true => vec![arg],
        false => vec!["--url".into(), arg],
    });
    LaunchUrl::split(&args).unwrap().0
}

/// Run this test again in a process of its own, unless this is that process. GTK keeps to the
/// thread that started it.
fn in_own_process() -> bool {
    const ALONE: &str = "EXACT_TEST_ALONE";
    if std::env::var_os(ALONE).is_some() {
        return true;
    }
    let name = std::thread::current().name().unwrap().to_owned();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "--include-ignored", "--nocapture", &name])
        .env(ALONE, "")
        .status();
    assert!(status.unwrap().success());
    false
}

/// Launch the app again, as a launcher does. That process has to end by itself.
fn again(panel: &Panel, test: &str, url: &str) -> std::process::Output {
    again_from(&std::env::current_exe().unwrap(), panel, test, url)
}

fn again_from(
    program: &std::path::Path,
    panel: &Panel,
    test: &str,
    url: &str,
) -> std::process::Output {
    let mut again = std::process::Command::new(program)
        .args(["--exact", "--ignored", "--nocapture", test])
        .env(AGAIN, url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut ended = None;
    let start = Instant::now();
    while ended.is_none() && start.elapsed() < Duration::from_secs(20) {
        panel.rest();
        ended = again.try_wait().unwrap();
    }
    let _ = again.kill();
    assert!(ended.is_some(), "the second launch goes on");
    again.wait_with_output().unwrap()
}

/// A launch shows the hidden window, but one with a URL is refused and leaves it hidden.
fn relaunch(panel: &Panel, test: &str) {
    let refused = again(panel, test, "/");
    let reason = String::from_utf8_lossy(&refused.stderr);
    assert!(
        !refused.status.success() && reason.contains("--url"),
        "{reason}"
    );
    assert_eq!(windows(), 0);
    let shown = again(panel, test, "");
    let reason = String::from_utf8_lossy(&shown.stderr);
    assert!(shown.status.success(), "{reason}");
    panel.window(true);
    assert_eq!(windows(), 1);
}

fn operate(context: &glib::MainContext) {
    let mut panel = Panel::new(context);
    panel.until("page", |_| hide());
    // The page shows the attempt only after the window has answered it.
    panel.until("attempt", |_| on_gtk(|w| says(w, "Tried 1")));
    panel.window(true);
    let test = "desktop::tray::tests::seeded_a_status_item_keeps_the_app_without_its_window";
    assert!(again(&panel, test, "").status.success());
    panel.window(true);
    panel.open();
    panel.put_away();
    panel.window(false);
    relaunch(&panel, test);
    panel.until("page of the relaunch", |_| {
        on_gtk(|w| says(w, "Back 1 visible"))
    });
    panel.put_away();
    panel.click("Show __window");
    panel.window(true);
    panel.until("returned page", |_| on_gtk(|w| says(w, "Back 2 visible")));
    rows(&panel);
    icon(&panel);
    disabled(&panel);
    attach(&panel);
    returns(&mut panel);
    late_answer(&mut panel);
    second_window(&panel);
    panel.put_away();
    panel.click("Quit");
}

fn rows(panel: &Panel) {
    let labels = panel.menu().into_iter().map(|row| row.1);
    let written = [
        "Show __window",
        "",
        "Mute",
        "More",
        "Other",
        "Attach",
        "",
        "Quit",
    ];
    assert!(labels.eq(written));
    panel.put_away();
    let before = panel.menu();
    panel.click("Mute");
    panel.until("check mark", |p| p.menu()[2].3);
    let after = panel.menu();
    assert!(!after[3].2, "More is disabled");
    assert_eq!(before[2].0, after[2].0, "a row keeps its number");
    panel.click("Mute");
    panel.until("no check mark", |p| !p.menu()[2].3);
    panel.click("Show __window");
    panel.window(true);
}

/// The page has painted the photograph before the panel asks for it.
fn icon(panel: &Panel) {
    let dark = |on| on_gtk(move |w| w.settings().set_gtk_application_prefer_dark_theme(on));
    assert!(panel.dot().is_none(), "the theme has a star");
    panel.click("More");
    panel.until("new tip", |p| p.tip() == "2 waiting");
    panel.until("black drawing", |p| p.dot() == Some([255, 0, 0, 0]));
    dark(true);
    panel.until("white drawing", |p| p.dot() == Some([255; 4]));
    panel.click("Mute");
    panel.until("photograph", |p| p.dot() == Some([255, 255, 0, 0]));
    dark(false);
    panel.rest();
    assert_eq!(panel.dot(), Some([255, 255, 0, 0]));
    panel.click("Mute");
    panel.until("drawing", |p| p.dot() == Some([255, 0, 0, 0]));
}

fn disabled(panel: &Panel) {
    let rows = panel.menu();
    press("Off");
    panel.until("Quit alone", |p| p.menu().len() == 1);
    press("Off");
    panel.until("the rows", |p| p.menu() == rows);
}

/// A choice in the panel opens the file dialog on the window, which comes back for it.
fn attach(panel: &Panel) {
    let dialog = |close: bool| {
        let (tx, rx) = mpsc::channel();
        glib::MainContext::default().invoke(move || {
            let all = Window::list_toplevels().into_iter();
            let all = all.filter_map(|w| w.downcast::<Window>().ok());
            // GTK reads the folder until the dialog has no busy cursor.
            let open = |w: &Window| w.title().is_some_and(|t| t == "Document") && w.is_visible();
            let dialog = all.filter(open).find(|w| w.cursor().is_none());
            let shown = dialog.as_ref().and_then(|w| w.transient_for());
            let _ = tx.send(shown.map(|parent| parent.is_visible() && !minimized(&parent)));
            dialog.filter(|_| close).inspect(|w| w.close());
        });
        rx.recv_timeout(Duration::from_secs(20)).unwrap()
    };
    for minimizes in [false, true] {
        if minimizes {
            minimize(panel);
        } else {
            panel.put_away();
            panel.window(false);
        }
        panel.click("Attach");
        panel.until("the file dialog on the window", |_| {
            dialog(false) == Some(true)
        });
        dialog(true);
        panel.until("the end of the dialog", |_| dialog(false).is_none());
        panel.rest();
        panel.window(true);
    }
}

fn minimized(window: &Window) -> bool {
    let surface = window.surface().and_downcast::<gdk::Toplevel>();
    surface.is_some_and(|s| s.state().contains(gdk::ToplevelState::MINIMIZED))
}

/// The choices of this menu for a control that can open, with the title of its dialog, and for others.
const PICKERS: &str = r##"component App:
  state here = true
  action pick(id: string):
    showPicker(id)
  action once:
    here = false
    showPicker("day")
  action ask:
    showModal("ask")
  action over:
    close("ask")
  action inside:
    showModal("ask")
    showPicker("within")
  action after:
    close("ask")
    showPicker("day")
  action away:
    hideWindow()
  action leave:
    close()
  view:
    column:
      button -exact-menu="status" aria-label="Pickers" popovertarget="tools":
        image "symbol:star-fill" width=16 height=16
      column id="tools" popover="auto" role="menu" position="absolute":
        if here:
          button "once" press=once popovertarget="tools" popovertargetaction="hide"
        button "day" press=pick("day") popovertarget="tools" popovertargetaction="hide"
        button "tint" press=pick("tint") popovertarget="tools" popovertargetaction="hide"
        button "fixed" press=pick("fixed") popovertarget="tools" popovertargetaction="hide"
        button "unseen" press=pick("unseen") popovertarget="tools" popovertargetaction="hide"
        button "file" press=pick("file") popovertarget="tools" popovertargetaction="hide"
        button "ask" press=ask popovertarget="tools" popovertargetaction="hide"
        button "inside" press=inside popovertarget="tools" popovertargetaction="hide"
        button "after" press=after popovertarget="tools" popovertargetaction="hide"
        button "over" press=over popovertarget="tools" popovertargetaction="hide"
        button "Leave" press=leave popovertarget="tools" popovertargetaction="hide"
      button "Hide" press=away
      input id="day" type="date" aria-label="Day"
      input id="tint" type="color" value="#336699" aria-label="Tint"
      input id="fixed" type="date" readonly=true aria-label="Fixed"
      column visibility="hidden":
        input id="unseen" type="color" value="#336699" aria-label="Unseen"
        input id="file" type="file" aria-label="File"
      dialog id="ask" aria-label="Ask":
        input id="within" type="date" aria-label="Within"
"##;

/// The rows that open a dialog, and its title. `inside` leaves a page dialog open for `after`.
const CHOICES: [(&str, &str); 5] = [
    ("day", "Choose date"),
    ("tint", "Pick a Color"),
    ("file", "File"),
    ("inside", "Choose date"),
    ("after", "Choose date"),
];

fn choose(context: &glib::MainContext) {
    let mut panel = Panel::new(context);
    panel.open();
    // A transient window that is ready to close.
    let dialog = |close: bool| {
        on_gtk(move |_| {
            let all = Window::list_toplevels().into_iter();
            let mut all = all.filter_map(|w| w.downcast::<Window>().ok());
            let open = |w: &Window| w.is_visible() && w.transient_for().is_some();
            let dialog = all.find(|w| open(w) && w.cursor().is_none())?;
            if close {
                dialog.close();
            }
            dialog.title().map(String::from)
        })
    };
    let shown = || {
        on_gtk(|_| {
            let all = Window::list_toplevels().into_iter();
            all.filter(|w| w.is_visible()).count()
        })
    };
    for (row, title) in [
        ("day", "Choose date"),
        ("tint", "Pick a Color"),
        ("file", "File"),
    ] {
        for minimizes in [false, true] {
            if minimizes {
                minimize(&panel);
            } else {
                panel.until("hidden window", |_| !hide());
                panel.until("no window", |_| shown() == 0);
            }
            panel.click(row);
            panel.until(row, |_| dialog(false).as_deref() == Some(title));
            dialog(true);
            panel.until("the end of the dialog", |_| shown() == 1);
            panel.rest();
        }
    }
    panel.until("hidden window", |_| !hide());
    panel.until("no window", |_| shown() == 0);
    // This choice removes its own row.
    panel.click("once");
    panel.until("once", |_| dialog(false).as_deref() == Some("Choose date"));
    dialog(true);
    panel.until("the end of the dialog", |_| shown() == 1);
    panel.rest();
    panel.until("hidden window", |_| !hide());
    panel.until("no window", |_| shown() == 0);
    let mut raised = vec![];
    // The last one is behind a dialog.
    for row in ["fixed", "unseen", "day"] {
        if row == "day" {
            panel.click("ask");
        }
        panel.click(row);
        panel.rest();
        if shown() > 0 {
            raised.push(row);
            panel.click("over");
            panel.rest();
            panel.until("hidden window", |_| !hide());
            panel.until("no window", |_| shown() == 0);
        }
    }
    panel.click("Leave");
    assert!(raised.is_empty(), "raised for {raised:?}");
}

#[test]
#[ignore = "requires an X11 display with xdotool and a session bus"]
fn a_choice_raises_the_window_exactly_for_a_picker_that_opens() {
    let plan = contract::compile(PICKERS).unwrap();
    let root = tempfile::tempdir().unwrap();
    let app = api::describe(root.path(), &plan, false).unwrap();
    with_panel(choose, || {
        windows::run::<false, _>(app, plan, LaunchUrl::default(), false, |_| Ok(())).unwrap();
    });
}

#[cfg(feature = "origin")]
#[test]
#[ignore = "requires an X11 display with xdotool and a session bus"]
fn a_choice_raises_a_collection_exactly_for_a_picker_that_opens() {
    let notes =
        "type Note = {\n  id: string,\n}\ncollection notes: Note key id origin:\n  order (id)\n";
    let list = "      list virtualized=true height=96 estimated-item-height=48:\n        for note in notes:\n          text note.id height=48\n";
    let source = format!("{notes}{PICKERS}{list}");
    let root = tempfile::tempdir().unwrap();
    let (app, envelope) = origin::tests::compiled(root.path(), &source);
    with_panel(choose, || {
        show_collection(root.path(), app, envelope, LaunchUrl::default(), |_| ()).unwrap();
    });
}

/// Unmap the window as a window manager does, which these displays lack.
fn minimize(panel: &Panel) {
    let title = on_gtk(|w| w.title().unwrap());
    let status = std::process::Command::new("xdotool")
        .args(["search", "--onlyvisible", "--name", &title, "windowunmap"])
        .status();
    assert!(status.unwrap().success());
    panel.until("the minimized window", |_| on_gtk(minimized));
}

fn returns(panel: &mut Panel) {
    on_gtk(|w| w.close());
    panel.window(false);
    let token = ("exact_TIME1",).to_variant();
    panel.call(ITEM_PATH, ITEM, "ProvideXdgActivationToken", token);
    panel.call(ITEM_PATH, ITEM, "Activate", (0i32, 0i32).to_variant());
    panel.window(true);

    on_gtk(|w| w.close());
    panel.window(false);
    panel.quit();
    panel.window(true);
    panel.open();
}

/// The panel says yes, but is gone when its answer arrives.
fn late_answer(panel: &mut Panel) {
    panel.put_away();
    panel.quit();
    panel.window(true);
    panel.leaves.set(true);
    panel.open();
    panel.until("the end of the panel", |p| !p.leaves.get());
    panel.rest();
    hide();
    panel.rest();
    panel.window(true);
    panel.item.take();
    panel.open();
}

fn second_window(panel: &Panel) {
    panel.click("Other");
    panel.until("two windows", |_| windows() == 2);
    panel.until("the second alone", |_| {
        on_gtk(|_| {
            for window in Window::list_toplevels() {
                let named = |w: &Widget| w.is::<Button>() && says(w, "Hide");
                let button = find(&window, named).and_downcast::<Button>();
                button.inspect(|b| b.emit_clicked());
            }
        });
        windows() == 1
    });
    panel.rest();
    assert_eq!(windows(), 1, "the second window has no icon");
    on_gtk(|_| {
        for window in Window::list_toplevels() {
            if window.is_visible() {
                window.downcast::<Window>().unwrap().close();
            }
        }
    });
    panel.until("no window", |_| windows() == 0);
    panel.click("Show __window");
    panel.until("the first window", |_| windows() == 1);
}

/// Run an app in this thread and its panel in another, in a process of their own.
fn with_panel(operate: impl FnOnce(&glib::MainContext) + Send + 'static, run: impl FnOnce()) {
    if std::env::var_os(AGAIN).is_some() {
        return run();
    }
    if !in_own_process() {
        return;
    }
    gtk4::init().unwrap();
    let panel = std::thread::spawn(move || {
        let context = glib::MainContext::new();
        let run = || context.with_thread_default(|| operate(&context)).unwrap();
        // The app would run on without its panel.
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).is_err() {
            std::process::exit(101);
        }
    });
    run();
    panel.join().unwrap();
    // The next launch opens a window of its own.
    assert!(Launches::first(&LaunchUrl::default())
        .unwrap()
        .unwrap()
        .is_some());
}

#[test]
#[ignore = "requires a GTK display and a session bus"]
fn seeded_a_status_item_keeps_the_app_without_its_window() {
    let plan = contract::compile(APP).unwrap();
    let root = tempfile::tempdir().unwrap();
    let id = r#"{"app": {"id": "dev.exact.tray", "name": "Tray"}}"#;
    std::fs::write(root.path().join("app.json"), id).unwrap();
    let assets = root.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    let mut dot = png::Encoder::new(
        std::fs::File::create(assets.join("dot.png")).unwrap(),
        64,
        64,
    );
    dot.set_color(png::ColorType::Rgb);
    let red = [255, 0, 0].repeat(64 * 64);
    dot.write_header().unwrap().write_image_data(&red).unwrap();
    let ink = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M0 0h16v16H0z"/></svg>"#;
    std::fs::write(assets.join("ink.svg"), ink).unwrap();
    let app = api::describe(root.path(), &plan, false).unwrap();
    let run = || {
        if let Some(entry) = entry().first(&plan, false).unwrap() {
            windows::run::<false, _>(app, plan, entry, false, |_| Ok(())).unwrap();
        }
    };
    with_panel(operate, run);
}

fn quit_guarded(context: &glib::MainContext) {
    let mut panel = Panel::new(context);
    panel.open();
    panel.put_away();
    panel.window(false);
    panel.click("Quit");
    // The app needs an answer, so its window comes back.
    panel.window(true);
    panel.until("the handler", |_| on_gtk(|w| says(w, "Asked 1")));
    // The next close request hides the window again.
    on_gtk(|w| w.close());
    panel.window(false);
    panel.click("Show");
    panel.window(true);
    panel.rest();
    assert!(on_gtk(|w| says(w, "Asked 1")), "hiding asked the app");
    press("Leave");
}

#[test]
#[ignore = "requires a GTK display and a session bus"]
fn seeded_quit_in_a_status_item_asks_before_unload() {
    let source = r#"component App:
  state asked = 0
  action before:
    asked = asked + 1
    preventDefault()
  action show:
    focus()
  action away:
    hideWindow()
  action leave:
    close()
  view:
    column beforeunload=before:
      button -exact-menu="status" aria-label="Sessions" popovertarget="tools":
        image "symbol:star-fill" width=16 height=16
      column id="tools" popover="auto" role="menu":
        button "Show" press=show popovertarget="tools" popovertargetaction="hide"
      text `Asked ${asked}`
      button "Hide" press=away
      button "Leave" press=leave
"#;
    let plan = contract::compile(source).unwrap();
    let root = tempfile::tempdir().unwrap();
    let app = api::describe(root.path(), &plan, false).unwrap();
    with_panel(quit_guarded, || {
        windows::run::<false, _>(app, plan, LaunchUrl::default(), false, |_| Ok(())).unwrap();
    });
}

/// Run an app that writes to the clipboard, so that it builds its own presenter with one window.
#[cfg(feature = "clipboard")]
fn with_one_window(ready: impl FnOnce(), operate: impl FnOnce(&mut Panel) + Send + 'static) {
    let source = r#"component App:
  state asked = 0
  action before:
    asked = asked + 1
    preventDefault()
  action copy:
    copyText("draft")
  action leave:
    close()
  view:
    column beforeunload=before:
      button "Copy" press=copy -exact-menu="status"
      text `Asked ${asked}`
      button "Leave" press=leave
"#;
    let mut plan = contract::compile(source).unwrap();
    plan.app_id = "dev.exact.tray".into();
    let root = tempfile::tempdir().unwrap();
    let id = r#"{"app": {"id": "dev.exact.tray", "name": "Tray"}}"#;
    std::fs::write(root.path().join("app.json"), id).unwrap();
    let app = api::providers::describe(root.path(), &plan, false, [0; 32]).unwrap();
    let (release, _) =
        exact_module_schema::local::linux_providers(root.path(), &plan, b"", |_| None).unwrap();
    let release = serde_json::to_vec(&release).unwrap();
    let (ended, end) = mpsc::channel();
    let operate = move |context: &glib::MainContext| {
        let mut panel = Panel::new(context);
        operate(&mut panel);
        panel.until("the end of the app", |_| end.try_recv().is_ok());
    };
    with_panel(operate, || {
        ready();
        let linked = start::Linked {
            release: &release,
            packages: vec![],
            factories: &[],
        };
        start::show_providers(app, plan, linked, start::Launch::default()).unwrap();
        ended.send(()).unwrap();
    });
}

#[cfg(feature = "clipboard")]
#[test]
#[ignore = "requires a GTK display and a session bus"]
fn seeded_quit_asks_an_app_that_has_its_own_presenter() {
    let operate = |panel: &mut Panel| {
        panel.open();
        panel.rest();
        panel.click("Quit");
        panel.until("the handler", |_| on_gtk(|w| says(w, "Asked 1")));
        press("Leave");
    };
    with_one_window(|| (), operate);
}

#[cfg(feature = "clipboard")]
#[test]
#[ignore = "requires a GTK display and a session bus"]
fn seeded_quit_closes_the_one_window_before_its_first_frame() {
    // The first layout tells the worker the size. Its frame then finds the window hidden.
    let hide = |window: Window| {
        let clock = window.frame_clock().unwrap();
        let hidden = window.downgrade();
        clock.connect_after_paint(move |_| hidden.upgrade().unwrap().set_visible(false));
    };
    let operate = |panel: &mut Panel| {
        panel.open();
        panel.click("Quit");
    };
    with_one_window(|| close_tests::window_tests::next_window(hide), operate);
}

#[cfg(feature = "origin")]
#[test]
#[ignore = "requires a GTK display and a session bus"]
fn seeded_quit_closes_a_guarded_window_that_has_no_size_yet() {
    let source = r#"routes nav:
  home "/"
component App:
  state asked = 0
  action before:
    asked = asked + 1
    preventDefault()
  action open:
    openWindow(path("home"), reuse=false)
  action leave:
    close()
  view:
    column beforeunload=before:
      button -exact-menu="status" aria-label="Sessions" popovertarget="tools":
        image "symbol:star-fill" width=16 height=16
      column id="tools" popover="auto" role="menu":
        button "Open" press=open popovertarget="tools" popovertargetaction="hide"
      text `Asked ${asked}`
      button "Leave" press=leave
"#;
    let plan = contract::compile(source).unwrap();
    let root = tempfile::tempdir().unwrap();
    let app = api::describe(root.path(), &plan, false).unwrap();
    let operate = |context: &glib::MainContext| {
        let mut panel = Panel::new(context);
        panel.open();
        // A hidden window gets no size.
        on_gtk(|_| close_tests::window_tests::next_window(|window| window.set_visible(false)));
        let windows = |n| move |_: &Panel| on_gtk(|_| Window::list_toplevels().len()) == n;
        panel.click("Open");
        panel.until("a second window", windows(2));
        panel.rest();
        panel.click("Quit");
        panel.until("one window", windows(1));
        panel.until("the handler", |_| on_gtk(|w| says(w, "Asked 1")));
        press("Leave");
    };
    with_panel(operate, || {
        windows::run::<false, _>(app, plan, LaunchUrl::default(), false, |_| Ok(())).unwrap();
    });
}

#[test]
fn seeded_the_page_leaves_a_status_item_to_the_panel() {
    let plan = contract::compile(APP).unwrap();
    assert!(Spec::read("dev.exact.tray", &plan).unwrap().quit);
    let links = api::window_links(&plan);
    let mut host: crate::Host =
        crate::Host::boot_product(plan, "/", (), (), (360, 280), links).unwrap();
    host.frame().unwrap();
    let item = host.find("item").unwrap();
    assert!(!host.stage().controls.iter().any(|c| c.node == item));
    let [status] = host.statuses() else {
        panic!("one item");
    };
    let (button, tip) = (status.button.clone(), status.tip.clone());
    assert_eq!((button.node, tip.as_str()), (item, "1 waiting"));
    host.press_placed(item, button.generation + 1).unwrap();
    assert_eq!(host.take_window(), None);
    host.press_placed(item, button.generation).unwrap();
    assert_eq!(backend::Backend::take_ask(&mut host), Some(Ask::Show));
    host.press(host.find("leave").unwrap()).unwrap();
    assert!(backend::Backend::take_close(&mut host));
    assert_eq!(backend::Backend::take_ask(&mut host), None);

    let own = APP.replace(
        "    column:\n",
        "    column -exact-menu-remove=\"status-quit\":\n",
    );
    assert_ne!(own, APP);
    let plan = contract::compile(&own).unwrap();
    assert!(!Spec::read("dev.exact.tray", &plan).unwrap().quit);
}

#[test]
fn seeded_icon_pixels_are_straight_and_start_with_alpha() {
    let drawn = render(|cr, side| {
        cr.set_source_rgba(1., 0.5, 0., 0.5);
        cr.rectangle(0., 0., side / 2., side);
        cr.fill().ok()
    });
    let sizes = drawn.iter().map(|(w, h, bytes)| (*w, *h, bytes.len()));
    assert!(sizes.eq([(22, 22, 22 * 22 * 4), (44, 44, 44 * 44 * 4)]));
    let first = &drawn[0].2[..4];
    let close = |(a, b): (&u8, i16)| (i16::from(*a) - b).abs() <= 2;
    assert!(first.iter().zip([128, 255, 128, 0]).all(close), "{first:?}");
    assert_eq!(drawn[0].2[21 * 4..22 * 4], [0; 4]);
}

#[cfg(feature = "origin")]
const NOTES: &str = r#"type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notebook:
  state added = 0
  action add:
    write notes.add(Note(title=`Note ${added}`))
    added = added + 1
  action show:
    focus()
  action away:
    hideWindow()
  action blink:
    hideWindow()
    focus()
  action attach:
    showPicker("docs")
  action leave:
    close()
  view:
    column:
      button -exact-menu="status" aria-label="Notes" title=`${added} added` popovertarget="tools" press=show:
        image "symbol:star-fill" width=16 height=16
      column id="tools" popover="auto" role="menu" position="absolute":
        button "Add" press=add popovertarget="tools" popovertargetaction="hide"
        button "Leave" press=leave popovertarget="tools" popovertargetaction="hide"
        button "Attach" press=attach popovertarget="tools" popovertargetaction="hide"
      input id="docs" type="file" display="none" aria-label="Document"
      text (pending(notes) ? "Reading" : `Added ${added}`)
      button "Hide" press=away
      button "Blink" press=blink
      list virtualized=true height=96 estimated-item-height=48:
        for note in notes:
          text note.title height=48
"#;

// Its app copies nothing, so its presenter links no clipboard.
#[cfg(all(feature = "login-item", not(feature = "clipboard")))]
#[path = "tray_tests/login.rs"]
pub(in crate::desktop) mod login;

#[cfg(feature = "origin")]
#[test]
fn seeded_a_collection_has_a_status_item() {
    use crate::desktop::origin::tests::{device, target, wait_for};
    let root = tempfile::tempdir().unwrap();
    device(root.path(), NOTES, LaunchUrl::default(), |input, pages| {
        let send = |action| input.send(action).unwrap();
        let first = wait_for(input, pages, |f| target(f, "Added 0").is_some());
        assert!(target(&first, "Notes").is_none() && target(&first, "Add").is_none());
        let Item {
            era, status: item, ..
        } = &first.status[0];
        let era = *era;
        assert_eq!(item.tip, "0 added");
        let row = |at: usize| item.menu[at].clone().unwrap();
        send(Action::Presented(first.receipt.id));

        send(Action::Status(era, row(0).node, row(0).generation + 1));
        send(Action::Status(era, row(0).node, row(0).generation));
        let added = wait_for(input, pages, |f| {
            f.controls.iter().any(|c| c.name.starts_with("Note "))
        });
        assert!(target(&added, "Added 1").is_some());
        assert_eq!(added.status[0].status.tip, "1 added");
        send(Action::Presented(added.receipt.id));

        let mut asked = |ask| wait_for(input, pages, move |f| f.asked == Some(ask));
        send(Action::Press(target(&added, "Hide").unwrap()));
        asked(Ask::Hide);
        send(Action::Status(
            era,
            item.button.node,
            item.button.generation,
        ));
        asked(Ask::Show);
        send(Action::Press(target(&added, "Blink").unwrap()));
        asked(Ask::Hide);
        asked(Ask::Show);
        send(Action::Status(era, row(2).node, row(2).generation));
        asked(Ask::Show);
        let opens = |f: &Frame| f.unshown.iter().any(|input| input.opens);
        let opened = wait_for(input, pages, opens);
        send(Action::Presented(opened.receipt.id));
        send(Action::Status(era, row(1).node, row(1).generation));
        wait_for(input, pages, |f| f.closes);
    });
}

#[cfg(feature = "origin")]
fn operate_collection(context: &glib::MainContext) {
    let mut panel = Panel::new(context);
    panel.open();
    panel.put_away();
    panel.window(false);
    relaunch(
        &panel,
        "desktop::tray::tests::seeded_a_status_item_keeps_a_collection_without_its_window",
    );
    panel.put_away();
    panel.click("Add");
    panel.until("the new note's tip", |p| p.tip() == "1 added");
    panel.window(false);
    panel.quit();
    panel.window(true);
    panel.until("the note", |_| on_gtk(|w| says(w, "Added 1")));
    panel.open();
    attach(&panel);
    panel.put_away();
    panel.click("Leave");
}

#[cfg(feature = "origin")]
fn run_collection(root: &std::path::Path, change: impl FnOnce(&mut Options)) {
    let (app, envelope) = origin::tests::compiled(root, NOTES);
    if let Some(entry) = entry().first(envelope.plan(), false).unwrap() {
        show_collection(root, app, envelope, entry, change).unwrap();
    }
}

#[cfg(feature = "origin")]
fn show_collection(
    root: &std::path::Path,
    app: api::App,
    envelope: exact_plan::collection::CollectionPlan,
    entry: LaunchUrl,
    change: impl FnOnce(&mut Options),
) -> Result<(), String> {
    let mut options = Options::collection(&app.id, true, envelope.plan(), false);
    options.entry = entry;
    change(&mut options);
    let store = root.join("data");
    window(app.name.clone(), options, move |font, channels| {
        origin::run::<false>(
            store,
            app,
            envelope,
            Default::default(),
            font,
            channels,
            false,
            #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
            None,
        )
    })
}

#[cfg(feature = "origin")]
#[test]
#[ignore = "requires a GTK display and a session bus"]
fn seeded_a_status_item_keeps_a_collection_without_its_window() {
    let root = tempfile::tempdir().unwrap();
    with_panel(operate_collection, || run_collection(root.path(), |_| ()));
}

/// A launch while the first copy has no window yet. That window answers it, and stays the only one.
#[cfg(feature = "origin")]
#[test]
#[ignore = "requires a GTK display and a session bus"]
fn seeded_a_status_item_answers_a_launch_before_the_window_opens() {
    let root = tempfile::tempdir().unwrap();
    let (app, envelope) = origin::tests::compiled(root.path(), NOTES);
    let (named, wait) = mpsc::channel();
    let operate = move |context: &glib::MainContext| {
        wait.recv().unwrap();
        let panel = Panel::new(context);
        let test =
            "desktop::tray::tests::seeded_a_status_item_answers_a_launch_before_the_window_opens";
        let second = again(&panel, test, "");
        let reason = String::from_utf8_lossy(&second.stderr);
        assert!(second.status.success(), "{reason}");
        panel.window(true);
        assert_eq!(windows(), 1);
        on_gtk(|w| w.close());
    };
    with_panel(operate, || {
        let Some(entry) = entry().first(envelope.plan(), false).unwrap() else {
            return;
        };
        named.send(()).unwrap();
        std::thread::sleep(Duration::from_secs(2));
        show_collection(root.path(), app, envelope, entry, |_| ()).unwrap();
    });
}

/// `launch` starts an app with an account, given the window to run.
#[cfg(feature = "account")]
pub(in crate::desktop) fn keep_an_account_app(
    test: &'static str,
    launch: impl FnOnce(Box<dyn FnOnce() -> Result<(), String>>),
) {
    let root = tempfile::tempdir().unwrap();
    let store = root.path().to_owned();
    let operate = move |context: &glib::MainContext| {
        let mut panel = Panel::new(context);
        panel.open();
        panel.put_away();
        panel.window(false);
        // Another build of the app has a file of its own.
        let program = std::env::current_exe().unwrap();
        let folder = tempfile::tempdir_in(program.parent().unwrap()).unwrap();
        let build = folder.path().join("build");
        std::fs::hard_link(program, &build).unwrap();
        for url in ["", "/"] {
            let refused = again_from(&build, &panel, test, url);
            let reason = String::from_utf8_lossy(&refused.stderr);
            assert!(!refused.status.success(), "{reason}");
            assert!(reason.contains("another build"), "{reason}");
        }
        panel.window(false);
        relaunch(&panel, test);
        panel.put_away();
        panel.click("Leave");
    };
    with_panel(operate, || {
        let (app, envelope) = origin::tests::compiled(&store, NOTES);
        if let Some(entry) = entry().first(envelope.plan(), false).unwrap() {
            launch(Box::new(move || {
                show_collection(&store, app, envelope, entry, |_| ())
            }));
        }
    });
}

/// What a panel reads for the number: the state, the title, and the corner of the icon.
#[cfg(all(feature = "origin", feature = "notifications"))]
impl Panel {
    fn count(&self) -> (String, String, Vec<[u8; 4]>) {
        let drawn: Vec<Pixels> = self.read("OverlayIconPixmap").get().unwrap();
        let attention = (
            self.read("AttentionIconName"),
            self.read("AttentionIconPixmap"),
        );
        assert_eq!(attention, (self.read("IconName"), self.read("IconPixmap")));
        let middle = |(width, height, bytes): &Pixels| {
            let at = ((height / 2 * width + width / 2) * 4) as usize;
            bytes[at..at + 4].try_into().unwrap()
        };
        let text = |name| self.read(name).get().unwrap();
        (
            text("Status"),
            text("Title"),
            drawn.iter().map(middle).collect(),
        )
    }
}

#[cfg(all(feature = "origin", feature = "notifications"))]
#[test]
#[ignore = "requires a GTK display and a session bus"]
fn seeded_a_panel_shows_and_clears_the_number_on_the_icon() {
    let root = tempfile::tempdir().unwrap();
    let (badge, counts) = unbounded();
    let operate = move |context: &glib::MainContext| {
        let mut panel = Panel::new(context);
        let told = Rc::new(RefCell::new(Vec::new()));
        let heard = told.clone();
        let _signals = panel.bus.subscribe_to_signal(
            None,
            Some(ITEM),
            None,
            None,
            None,
            gio::DBusSignalFlags::NONE,
            move |signal| heard.borrow_mut().push(signal.signal_name.to_owned()),
        );
        // Without a panel the number shows nowhere and the window stays.
        badge.unbounded_send(12).unwrap();
        panel.until("page", |_| on_gtk(|w| says(w, "Hide")));
        panel.window(true);
        panel.open();
        panel.until("the number", |p| {
            p.read("Status").str() == Some("NeedsAttention")
        });
        let (_, title, dot) = panel.count();
        assert!(title.ends_with(" (12)"), "{title}");
        let red = [255, 191, 28, 40];
        assert_eq!(dot, [red; 2]);
        panel.put_away();
        panel.window(false);
        told.borrow_mut().clear();
        badge.unbounded_send(0).unwrap();
        let all = ["NewTitle", "NewOverlayIcon", "NewStatus"];
        panel.until("signals", |_| told.borrow().len() == 3);
        assert_eq!(*told.borrow(), all);
        let name = title.strip_suffix(" (12)").unwrap();
        assert_eq!(panel.count(), ("Active".into(), name.into(), vec![]));
        // One digit is in the picture, and the same number again changes nothing.
        badge.unbounded_send(1).unwrap();
        badge.unbounded_send(1).unwrap();
        panel.until("signals", |_| told.borrow().len() == 6);
        assert_ne!(panel.count().2, [red; 2]);
        panel.rest();
        assert_eq!(told.borrow().len(), 6);
        // The next panel reads the number too.
        panel.quit();
        panel.window(true);
        panel.open();
        assert_eq!(panel.count().0, "NeedsAttention");
        panel.put_away();
        panel.click("Leave");
    };
    let run = || run_collection(root.path(), |options| options.badges = Some(counts));
    with_panel(operate, run);
}
