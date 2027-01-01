//! The client beside the compiled sources of app.rs.
use super::*;
use crate::app_code::{AppCode, AppIdentity, ScriptWithAppCode};
use exact_app::__private::{Answer as Given, Answering, App, RawTable, Value as Native};
use exact_library_session::{abi, AppLibraries};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether the first call of `Compiled` is at work.
static AT_WORK: AtomicBool = AtomicBool::new(false);

/// Its first call never answers.
#[derive(Default)]
struct Compiled(Cell<u32>);

impl App for Compiled {
    fn call(self: Rc<Self>, _: &str, _: Vec<Native>, _: Vec<RawTable>) -> Answering {
        Box::pin(async move {
            self.0.set(self.0.get() + 1);
            if self.0.get() == 1 {
                AT_WORK.store(true, Ordering::Release);
                std::future::pending::<()>().await;
            }
            Ok(Given::Value(Native::Text(format!("rs {}", self.0.get()))))
        })
    }
}

unsafe extern "C" fn entry(_: *const abi::Platform) -> *const abi::Library {
    // The host keeps a library for as long as the process runs.
    Box::leak(Box::new(exact_app::__private::library::<Compiled>(
        exact_app::__private::exports(&["plain"]),
        &[],
    )))
}

#[test]
fn the_client_ends_once_while_compiled_code_is_still_at_work() {
    let (server, address) = listen();
    let grants = [format!("net.websocket ws://{address}")];
    let module = module(&TALK.replace("ADDRESS", &address), &grants, &[]);
    let entries: &'static [abi::Entry] = &[entry];
    let libraries = Box::leak(Box::new(AppLibraries::linked(entries, "")));
    let open = || {
        let plan = contract::compile(APP).unwrap();
        let identity = AppIdentity::new("test.desktop.actor", false);
        let app_code = AppCode::open_linked(libraries, &plan, false, identity).unwrap();
        let keep = app_code.lending(keeping(None));
        let files = Default::default();
        let network = Network::new(true);
        let opened =
            super::super::open(&plan, module.clone(), None, sources(), files, keep, network);
        let (script, actor) = opened.unwrap();
        let rest = ScriptWithAppCode { app_code, script };
        Page::with(plan, Script { rest, actor })
    };
    let talk = |page: &mut Page<_>| {
        page.asks("ask", "asked");
        let mut peer = accept(&server);
        peer.accept(TOOK_V1);
        // Only an open connection sends a close frame.
        peer.send(0x81, b"hi");
        assert_eq!(peer.receive(), (1, b"hi".into()));
        peer
    };
    let mut page = open();
    let mut old = talk(&mut page);
    page.press("plain");
    // A call that a reset ends before it starts is never counted.
    let deadline = Instant::now() + WAIT;
    while !AT_WORK.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline, "app.rs was not called");
        std::thread::sleep(Duration::from_millis(1));
    }
    page.press("reset");
    assert_eq!(old.receive(), (8, b"\x03\xe8".into()));
    old.ends();
    // app.rs keeps what it counted, and app.ts has a new client.
    page.press("plain");
    page.until("other", "rs 2");
    let mut new = talk(&mut page);
    page.press("open");
    page.until("line", "open v1|hi|");
    drop(page);
    assert_eq!(new.receive(), (8, b"\x03\xe8".into()));
    new.ends();

    let mut page = open();
    let mut last = talk(&mut page);
    page.press("plain");
    drop(page);
    assert_eq!(last.receive(), (8, b"\x03\xe8".into()));
    last.ends();
}

/// Notes what the window asks of the compiled sources.
#[derive(Default)]
struct Asked {
    drained: Cell<u32>,
    attached: Cell<bool>,
}

impl Calls for Asked {
    fn poll_frame(&mut self) {
        self.drained.set(self.drained.get() + 1);
    }

    fn has_pending_latest_streams(&self) -> bool {
        self.drained.get() == 0
    }

    fn attach_platform_main(&self, _: crate::app_code::DesktopPlatformMainHook) {
        self.attached.set(true);
    }

    fn call(&mut self, _: &str, _: &[Value], _: Answer) {}
}

#[test]
fn compiled_streams_and_the_window_reach_app_rs_beside_the_client() {
    let Script { actor, .. } = Page::open(module("", &[], &[])).host.calls;
    let mut script = Script {
        rest: Asked::default(),
        actor,
    };
    script.attach_platform_main(Arc::new(|_, _| {}));
    assert!(script.rest.attached.get());
    assert!(script.has_pending_latest_streams());
    script.poll_frame();
    assert!(!script.has_pending_latest_streams());
}
