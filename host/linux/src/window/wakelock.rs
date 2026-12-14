//! `wakelock="screen"` in a Linux window (LLP 1125 D11): an idle inhibition
//! on the session bus, held while any element holds the lock and released
//! when none does.
//!
//! It asks the Inhibit portal first
//! ([`org.freedesktop.portal.Inhibit`](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Inhibit.html),
//! flag 8, "idle"), which GNOME, KDE and the other portal backends serve
//! and which a Flatpak sandbox can reach, and releases it with `Close` on
//! the request it returns. A desktop with no portal, or a portal with no
//! Inhibit backend, is asked through `org.freedesktop.ScreenSaver`
//! (`Inhibit` / `UnInhibit`), as Chromium's screen wake lock does on Linux.
//! While held, the session does not go idle: the screen neither blanks nor
//! locks for idleness. As the macOS assertion and the Windows power request
//! are, it is the process's, held whether or not the window is in front;
//! the bus drops it when the process's connection ends.
//!
//! The calls block on the bus, so they run on one worker thread, made at
//! the first hold: the window's turn only sends the newest state
//! (`Presenter::wakelock_held`). When neither service holds it the reason
//! comes back and is journaled as `wakelock: unavailable: …`; the next
//! change asks again.

use exact_painted::Presenter;
use exact_runner::DataSource;
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedObjectPath, Value};

/// What the portal and the screen saver are told, and may show.
const REASON: &str = "An element says wakelock=\"screen\"";

/// The Inhibit portal's flag for "the session going idle"
/// (1 logout, 2 user switch, 4 suspend, 8 idle).
const IDLE: u32 = 8;

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const SCREEN_SAVER: &str = "org.freedesktop.ScreenSaver";
const SCREEN_SAVER_PATH: &str = "/org/freedesktop/ScreenSaver";

/// A bus call that never answers would hold the worker, not the window;
/// past this it fails and the next change asks again.
const CALL_TIMEOUT: Duration = Duration::from_secs(25);

/// An inhibition the session holds for this process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Held {
    /// The portal's request object, closed to release it.
    Portal(OwnedObjectPath),
    /// The screen saver's cookie.
    ScreenSaver(u32),
}

/// The session bus's inhibitors, or a test's.
pub(super) trait Inhibit {
    /// Inhibit idleness: the portal, else the screen saver.
    fn inhibit(&mut self) -> Result<Held, String>;
    /// Release what [`Inhibit::inhibit`] returned.
    fn release(&mut self, held: Held) -> Result<(), String>;
}

/// The process's one inhibition, taken on the first hold.
pub(super) struct Lock<I: Inhibit> {
    inhibit: I,
    held: Option<Held>,
}

impl<I: Inhibit> Lock<I> {
    pub(super) fn new(inhibit: I) -> Self {
        Lock {
            inhibit,
            held: None,
        }
    }

    /// Hold idleness off (`on`) or let it go. `Err` says why: a refused
    /// hold holds nothing, and a release the bus refused is forgotten all
    /// the same (the service drops it with the connection at the latest).
    pub(super) fn hold(&mut self, on: bool) -> Result<(), String> {
        match (on, self.held.take()) {
            (true, Some(held)) => {
                self.held = Some(held);
                Ok(())
            }
            (true, None) => {
                self.held = Some(self.inhibit.inhibit()?);
                Ok(())
            }
            (false, Some(held)) => self.inhibit.release(held),
            (false, None) => Ok(()),
        }
    }
}

/// The session bus, connected at the first call that needs it, and again
/// after a call that found it gone.
pub(super) struct SessionBus {
    connect: Box<dyn FnMut() -> zbus::Result<Connection> + Send>,
    bus: Option<Connection>,
    /// What the screen saver is told the application is.
    app_name: String,
}

impl SessionBus {
    pub(super) fn new(app_name: String) -> Self {
        Self::with(app_name, || {
            zbus::blocking::connection::Builder::session()?
                .method_timeout(CALL_TIMEOUT)
                .build()
        })
    }

    /// A bus `connect` reaches (a test's private one).
    pub(super) fn with(
        app_name: String,
        connect: impl FnMut() -> zbus::Result<Connection> + Send + 'static,
    ) -> Self {
        SessionBus {
            connect: Box::new(connect),
            bus: None,
            app_name,
        }
    }

    fn bus(&mut self) -> Result<&Connection, String> {
        if self.bus.is_none() {
            self.bus = Some((self.connect)().map_err(|e| format!("no session bus ({e})"))?);
        }
        Ok(self.bus.as_ref().expect("connected above"))
    }

    fn portal(&mut self) -> zbus::Result<OwnedObjectPath> {
        let bus = self.bus().map_err(zbus::Error::Failure)?;
        let options: HashMap<&str, Value<'_>> = HashMap::from([("reason", Value::from(REASON))]);
        // No window identifier: Inhibit shows nothing that needs a parent.
        bus.call_method(
            Some(PORTAL),
            PORTAL_PATH,
            Some("org.freedesktop.portal.Inhibit"),
            "Inhibit",
            &("", IDLE, options),
        )?
        .body()
        .deserialize()
    }

    fn screen_saver(&mut self) -> zbus::Result<u32> {
        let name = self.app_name.clone();
        let bus = self.bus().map_err(zbus::Error::Failure)?;
        bus.call_method(
            Some(SCREEN_SAVER),
            SCREEN_SAVER_PATH,
            Some(SCREEN_SAVER),
            "Inhibit",
            &(name.as_str(), REASON),
        )?
        .body()
        .deserialize()
    }

    /// A call whose connection is gone forgets it, so the next connects again.
    fn forget_if_gone(&mut self, error: &zbus::Error) {
        if matches!(error, zbus::Error::InputOutput(_)) {
            self.bus = None;
        }
    }
}

impl Inhibit for SessionBus {
    fn inhibit(&mut self) -> Result<Held, String> {
        self.bus()?;
        let portal = match self.portal() {
            Ok(request) => return Ok(Held::Portal(request)),
            Err(e) => e,
        };
        self.forget_if_gone(&portal);
        let saver = match self.screen_saver() {
            Ok(cookie) => return Ok(Held::ScreenSaver(cookie)),
            Err(e) => e,
        };
        self.forget_if_gone(&saver);
        Err(format!(
            "the session bus has no Inhibit portal ({}) and no screen saver ({})",
            short(&portal),
            short(&saver)
        ))
    }

    fn release(&mut self, held: Held) -> Result<(), String> {
        let bus = self.bus()?;
        let result = match &held {
            Held::Portal(request) => bus.call_method(
                Some(PORTAL),
                request.as_str(),
                Some("org.freedesktop.portal.Request"),
                "Close",
                &(),
            ),
            Held::ScreenSaver(cookie) => bus.call_method(
                Some(SCREEN_SAVER),
                SCREEN_SAVER_PATH,
                Some(SCREEN_SAVER),
                "UnInhibit",
                &(*cookie,),
            ),
        };
        result.map(drop).map_err(|e| {
            self.forget_if_gone(&e);
            format!("the session bus refused the release ({})", short(&e))
        })
    }
}

/// A D-Bus error's name, or the error itself.
fn short(error: &zbus::Error) -> String {
    match error {
        zbus::Error::MethodError(name, _, _) => name.to_string(),
        other => other.to_string(),
    }
}

/// The window's handle on the worker: sends each change, hears refusals.
pub(super) struct Wakelock {
    start: Option<Box<dyn FnOnce() -> (Sender<bool>, Receiver<String>)>>,
    worker: Option<(Sender<bool>, Receiver<String>)>,
}

impl Wakelock {
    /// A lock whose worker, made at the first hold, talks to the session
    /// bus as `app_name` and calls `wake` when it has a refusal to journal.
    pub(super) fn new(app_name: String, wake: impl Fn() + Send + 'static) -> Self {
        Self::with(move || SessionBus::new(app_name), wake)
    }

    /// A lock over the inhibitor `make` returns on the worker thread.
    pub(super) fn with<I: Inhibit + 'static>(
        make: impl FnOnce() -> I + Send + 'static,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        Wakelock {
            start: Some(Box::new(move || spawn(make, wake))),
            worker: None,
        }
    }

    /// Follow the presenter's holders, when they changed since the last
    /// call, and journal what the worker could not hold.
    pub(super) fn apply<D: DataSource>(&mut self, p: &mut Presenter<D>) {
        if let Some(held) = p.wakelock_held() {
            self.send(held);
        }
        for why in self.refusals() {
            p.host_mut()
                .runner_mut()
                .log(format!("wakelock: unavailable: {why}"));
        }
    }

    fn send(&mut self, held: bool) {
        if self.worker.is_none() {
            if !held {
                return; // Never held: nothing to release, no thread.
            }
            self.worker = self.start.take().map(|start| start());
        }
        if let Some((tx, _)) = &self.worker {
            let _ = tx.send(held);
        }
    }

    fn refusals(&self) -> Vec<String> {
        self.worker
            .as_ref()
            .map(|(_, rx)| rx.try_iter().collect())
            .unwrap_or_default()
    }
}

/// The worker: holds as the newest state sent says, and sends back why it
/// could not. It ends when the window's sender is dropped.
fn spawn<I: Inhibit + 'static>(
    make: impl FnOnce() -> I + Send + 'static,
    wake: impl Fn() + Send + 'static,
) -> (Sender<bool>, Receiver<String>) {
    let (tx, states) = mpsc::channel::<bool>();
    let (said, rx) = mpsc::channel::<String>();
    let spawned = std::thread::Builder::new()
        .name("exact-wakelock".into())
        .spawn(move || {
            let mut lock = Lock::new(make());
            while let Ok(mut held) = states.recv() {
                // Only the newest state matters: a flip and back is no call.
                held = states.try_iter().last().unwrap_or(held);
                if let Err(why) = lock.hold(held) {
                    if said.send(why).is_err() {
                        break;
                    }
                    wake();
                }
            }
            let _ = lock.hold(false);
        });
    if let Err(e) = spawned {
        let (dead, _) = mpsc::channel::<bool>();
        let (tell, rx) = mpsc::channel();
        let _ = tell.send(format!("no thread for the session bus ({e})"));
        return (dead, rx);
    }
    (tx, rx)
}

#[cfg(test)]
#[path = "wakelock_tests.rs"]
mod tests;
