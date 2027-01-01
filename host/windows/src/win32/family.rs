//! The windows of one app on the desktop (LLP 1271.005 D17).
use super::*;
use crate::app_windows::{self, Reach, Seat};
use std::sync::{Arc, Mutex, Weak};

struct Way {
    hwnd: usize,
    targets: Targets,
    sender: Option<Weak<Sender<Message>>>,
}

impl Reach for Way {
    fn turn(&self) {
        engine::tick(&self.targets, &self.sender);
    }
    fn present(&self) {
        resident::ask(self.hwnd, true);
    }
    fn close(&self) {
        shell::Window::new(self.hwnd).close();
    }
}

/// Let the other windows of the app reach this one, before its engine starts.
pub(super) fn join(
    seat: &Seat,
    hwnd: HWND,
    targets: &Targets,
    sender: &Option<Weak<Sender<Message>>>,
) {
    seat.join(Arc::new(Way {
        hwnd: hwnd as usize,
        targets: targets.clone(),
        sender: sender.clone(),
    }));
}

/// Launch a packaged app that can open more windows. `first` is the page of the first one. `next`
/// prepares the page of a later one, and `shell` its frame, both on the thread of that window.
pub fn run_windows<C: crate::Sources>(
    plan: Plan,
    url: &str,
    first: C,
    next: impl Fn() -> Result<C, String> + Sync,
    shell: impl Fn(&Seat) -> shell::Shell + Sync,
) -> Result<(), String> {
    let program = Program::checked(plan, url, &first)?;
    #[cfg(feature = "storage")]
    program.prepare_kept(&first);
    let app = program.app().clone();
    let first = Mutex::new(Some(first));
    let style = window_style();
    // A window of a class cannot outlive it, so the class belongs to all of them.
    let _class = unsafe { Class::register(Some(procedure), CLASS)? };
    let window = |seat: Seat| {
        let calls = match first.lock().unwrap().take() {
            Some(first) => first,
            None => next()?,
        };
        let mut app = start::product(program.window(&seat), calls);
        app.shell = Some(shell(&seat));
        app.seat = Some(seat);
        unsafe { window(style, |hwnd| pump(hwnd, app)) }
    };
    app_windows::run(&app, url, window, |why| {
        eprintln!("{why}");
        shell::alert("A window of this app could not go on", &why);
    })
}
