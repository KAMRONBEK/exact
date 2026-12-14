use super::*;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use zbus::zvariant::OwnedValue;

type Said = Arc<Mutex<Vec<String>>>;

#[derive(Default)]
struct Fake {
    said: Said,
    refuse: bool,
    refuse_release: bool,
    next: u32,
}

impl Inhibit for Fake {
    fn inhibit(&mut self) -> Result<Held, String> {
        self.said.lock().unwrap().push("inhibit".into());
        if self.refuse {
            return Err("refused".into());
        }
        self.next += 1;
        Ok(Held::ScreenSaver(self.next))
    }
    fn release(&mut self, held: Held) -> Result<(), String> {
        self.said.lock().unwrap().push(format!("release {held:?}"));
        match self.refuse_release {
            true => Err("refused".into()),
            false => Ok(()),
        }
    }
}

fn said(said: &Said) -> Vec<String> {
    said.lock().unwrap().clone()
}

#[test]
fn one_inhibition_is_taken_and_released_as_holders_come_and_go() {
    let mut lock = Lock::new(Fake::default());
    lock.hold(false).unwrap();
    lock.hold(true).unwrap();
    lock.hold(true).unwrap();
    lock.hold(false).unwrap();
    lock.hold(false).unwrap();
    lock.hold(true).unwrap();
    assert_eq!(
        said(&lock.inhibit.said),
        ["inhibit", "release ScreenSaver(1)", "inhibit"]
    );
    assert_eq!(lock.held, Some(Held::ScreenSaver(2)));
}

#[test]
fn a_refused_hold_holds_nothing_and_is_asked_again() {
    let mut lock = Lock::new(Fake {
        refuse: true,
        ..Fake::default()
    });
    assert_eq!(lock.hold(true), Err("refused".into()));
    assert_eq!(lock.held, None);
    lock.hold(false).unwrap();
    lock.inhibit.refuse = false;
    lock.hold(true).unwrap();
    lock.inhibit.refuse_release = true;
    assert_eq!(lock.hold(false), Err("refused".into()));
    assert_eq!(lock.held, None, "a refused release is forgotten");
    assert_eq!(
        said(&lock.inhibit.said),
        ["inhibit", "inhibit", "release ScreenSaver(1)"]
    );
}

/// Waits for the worker to have said `n` things.
fn settle(said: &Said, n: usize) -> Vec<String> {
    let start = Instant::now();
    while said.lock().unwrap().len() < n && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(20));
    self::said(said)
}

#[test]
fn the_worker_starts_at_the_first_hold_and_releases_when_the_window_goes() {
    let log = Said::default();
    let made = Arc::new(Mutex::new(0));
    let (log2, made2) = (log.clone(), made.clone());
    let mut lock = Wakelock::with(
        move || {
            *made2.lock().unwrap() += 1;
            Fake {
                said: log2,
                ..Fake::default()
            }
        },
        || {},
    );
    lock.send(false);
    assert!(
        lock.worker.is_none(),
        "a release before any hold starts nothing"
    );
    lock.send(true);
    assert_eq!(settle(&log, 1), ["inhibit"]);
    lock.send(false);
    assert_eq!(settle(&log, 2), ["inhibit", "release ScreenSaver(1)"]);
    lock.send(true);
    assert_eq!(
        settle(&log, 3),
        ["inhibit", "release ScreenSaver(1)", "inhibit"]
    );
    drop(lock);
    assert_eq!(settle(&log, 4)[3], "release ScreenSaver(2)");
    assert_eq!(*made.lock().unwrap(), 1, "one worker, one bus");
}

#[test]
fn the_worker_says_why_it_could_not_hold_and_wakes_the_window() {
    let woken = Arc::new(Mutex::new(0));
    let woken2 = woken.clone();
    let mut lock = Wakelock::with(
        || Fake {
            refuse: true,
            ..Fake::default()
        },
        move || *woken2.lock().unwrap() += 1,
    );
    lock.send(true);
    let start = Instant::now();
    let mut heard = Vec::new();
    while heard.is_empty() && start.elapsed() < Duration::from_secs(5) {
        heard = lock.refusals();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(heard, ["refused"]);
    assert_eq!(*woken.lock().unwrap(), 1);
    assert!(lock.refusals().is_empty(), "each said once");
}

// The session bus itself: a private `dbus-daemon` with stand-ins for the
// portal and the screen saver, which record what they are asked.

/// A private session bus, stopped when dropped.
struct Daemon {
    child: Child,
    address: String,
    _dir: tempfile::TempDir,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A bus with no service directories, so nothing installed on this machine
/// (a real portal) is activated in place of the stand-ins.
fn daemon() -> Option<Daemon> {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("bus.conf");
    std::fs::write(
        &config,
        format!(
            r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:path={}/bus</listen>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#,
            dir.path().display()
        ),
    )
    .unwrap();
    let mut child = match Command::new("dbus-daemon")
        .arg(format!("--config-file={}", config.display()))
        .args(["--nofork", "--print-address"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(e) => {
            eprintln!("skipped: no dbus-daemon ({e})");
            return None;
        }
    };
    let mut address = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut address)
        .unwrap();
    Some(Daemon {
        child,
        address: address.trim().to_string(),
        _dir: dir,
    })
}

const REQUEST: &str = "/org/freedesktop/portal/desktop/request/1_1/exact";

struct Portal(Said);

#[zbus::interface(name = "org.freedesktop.portal.Inhibit")]
impl Portal {
    fn inhibit(
        &self,
        window: &str,
        flags: u32,
        options: HashMap<String, OwnedValue>,
    ) -> OwnedObjectPath {
        let reason = options
            .get("reason")
            .and_then(|v| String::try_from(v.try_clone().unwrap()).ok());
        self.0
            .lock()
            .unwrap()
            .push(format!("portal Inhibit {window:?} {flags} {reason:?}"));
        OwnedObjectPath::try_from(REQUEST).unwrap()
    }
}

struct Request(Said);

#[zbus::interface(name = "org.freedesktop.portal.Request")]
impl Request {
    fn close(&self) {
        self.0.lock().unwrap().push("portal Close".into());
    }
}

struct ScreenSaver(Said);

#[zbus::interface(name = "org.freedesktop.ScreenSaver")]
impl ScreenSaver {
    fn inhibit(&self, application: &str, reason: &str) -> u32 {
        self.0
            .lock()
            .unwrap()
            .push(format!("saver Inhibit {application:?} {reason:?}"));
        7
    }
    fn un_inhibit(&self, cookie: u32) {
        self.0
            .lock()
            .unwrap()
            .push(format!("saver UnInhibit {cookie}"));
    }
}

/// A service on `bus` that owns `name`; with `portal` false it owns the
/// portal's name but serves no Inhibit interface, as a portal with no
/// Inhibit backend does.
fn serve(bus: &Daemon, said: &Said, portal: Option<bool>, saver: bool) -> Vec<Connection> {
    let builder = || zbus::blocking::connection::Builder::address(bus.address.as_str()).unwrap();
    let mut served = Vec::new();
    match portal {
        Some(true) => served.push(
            builder()
                .serve_at(PORTAL_PATH, Portal(said.clone()))
                .unwrap()
                .serve_at(REQUEST, Request(said.clone()))
                .unwrap()
                .name(PORTAL)
                .unwrap()
                .build()
                .unwrap(),
        ),
        // Something served, so its object server answers the unknown path.
        Some(false) => served.push(
            builder()
                .serve_at(REQUEST, Request(said.clone()))
                .unwrap()
                .name(PORTAL)
                .unwrap()
                .build()
                .unwrap(),
        ),
        None => {}
    }
    if saver {
        served.push(
            builder()
                .serve_at(SCREEN_SAVER_PATH, ScreenSaver(said.clone()))
                .unwrap()
                .name(SCREEN_SAVER)
                .unwrap()
                .build()
                .unwrap(),
        );
    }
    served
}

fn session(bus: &Daemon) -> SessionBus {
    let address = bus.address.clone();
    SessionBus::with("Shelf".into(), move || {
        zbus::blocking::connection::Builder::address(address.as_str())?
            .method_timeout(Duration::from_secs(5))
            .build()
    })
}

#[test]
fn the_portal_is_asked_for_the_idle_flag_and_its_request_closed() {
    let Some(bus) = daemon() else { return };
    let log = Said::default();
    let _served = serve(&bus, &log, Some(true), true);
    let mut lock = Lock::new(session(&bus));
    lock.hold(true).unwrap();
    assert_eq!(
        lock.held,
        Some(Held::Portal(OwnedObjectPath::try_from(REQUEST).unwrap()))
    );
    lock.hold(false).unwrap();
    assert_eq!(
        said(&log),
        [
            r#"portal Inhibit "" 8 Some("An element says wakelock=\"screen\"")"#,
            "portal Close",
        ],
        "the screen saver is not asked while the portal answers"
    );
}

#[test]
fn with_no_portal_the_screen_saver_holds_it() {
    let Some(bus) = daemon() else { return };
    for portal in [None, Some(false)] {
        let log = Said::default();
        let _served = serve(&bus, &log, portal, true);
        let mut lock = Lock::new(session(&bus));
        lock.hold(true).unwrap();
        assert_eq!(lock.held, Some(Held::ScreenSaver(7)), "{portal:?}");
        lock.hold(false).unwrap();
        assert_eq!(
            said(&log),
            [
                r#"saver Inhibit "Shelf" "An element says wakelock=\"screen\"""#,
                "saver UnInhibit 7",
            ],
            "{portal:?}"
        );
    }
}

#[test]
fn with_neither_the_refusal_names_both() {
    let Some(bus) = daemon() else { return };
    let mut lock = Lock::new(session(&bus));
    assert_eq!(
        lock.hold(true),
        Err(
            "the session bus has no Inhibit portal (org.freedesktop.DBus.Error.ServiceUnknown) \
             and no screen saver (org.freedesktop.DBus.Error.ServiceUnknown)"
                .into()
        )
    );
    let log = Said::default();
    let _served = serve(&bus, &log, None, true);
    lock.hold(true).unwrap();
    assert_eq!(said(&log).len(), 1, "asked again once one appeared");
}

#[test]
fn with_no_session_bus_it_says_so() {
    let mut lock = Lock::new(SessionBus::with("Shelf".into(), || {
        zbus::blocking::connection::Builder::address("unix:path=/nonexistent/exact-bus")?.build()
    }));
    let refused = lock.hold(true).unwrap_err();
    assert!(refused.starts_with("no session bus ("), "{refused}");
}

#[test]
fn a_window_that_goes_releases_its_hold_on_the_bus() {
    let Some(bus) = daemon() else { return };
    let log = Said::default();
    let _served = serve(&bus, &log, Some(true), false);
    let address = bus.address.clone();
    let mut lock = Wakelock::with(
        move || {
            SessionBus::with("Shelf".into(), move || {
                zbus::blocking::connection::Builder::address(address.as_str())?
                    .method_timeout(Duration::from_secs(5))
                    .build()
            })
        },
        || {},
    );
    lock.send(true);
    assert_eq!(settle(&log, 1).len(), 1);
    drop(lock);
    assert_eq!(settle(&log, 2)[1], "portal Close");
}
