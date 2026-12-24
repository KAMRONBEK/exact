use exact_grants::policy::AppGrantPolicy;
use exact_plan::{Plan, Value};
use exact_windows::{
    run_with_calls,
    screen_capture::{Consent, Snapshot},
    Answer, Calls, Sources,
};
use std::{
    panic::{AssertUnwindSafe, UnwindSafe},
    sync::{Arc, Mutex, OnceLock, Weak},
};

#[cfg(test)]
#[path = "../tests/koma/app.rs"]
mod tests;

fn plan() -> Result<Plan, String> {
    Plan::decode(include_bytes!(concat!(env!("OUT_DIR"), "/koma.plan")))
        .map_err(|e| format!("Cannot load Koma: {e:?}"))
}

pub fn run() -> Result<(), String> {
    run_with_calls(plan()?, App::default())
}

type Handle = Box<dyn Send>;

#[derive(Default)]
struct App {
    start: Option<Box<dyn FnOnce(Reply) -> Result<Handle, String> + Send + UnwindSafe>>,
    request: Option<(u64, Option<AssertUnwindSafe<Handle>>, Arc<Request>)>,
}

impl Sources for App {
    fn shortcut_registered(&mut self) -> Result<(), String> {
        let grants =
            AppGrantPolicy::parse_json(include_str!("../../../apps/koma/grants.json"))?.app;
        // The window is not shown yet, so the question stands alone.
        let consent = Consent::request(&grants, None).map_err(|e| e.to_string())?;
        self.start = Some(Box::new(move |reply| {
            let capture = consent
                .capture_with(&grants, reply.deliver())
                .map_err(|e| e.to_string())?;
            Ok(Box::new(capture))
        }));
        Ok(())
    }

    const NAMES: &'static [&'static str] = &["captureScreens"];
    const COMMAND_BUTTONS: bool = true;
    const GLOBAL_SHORTCUT: Option<&'static str> = Some("Control+Shift+PrintScreen");
    const MANIFEST: Option<&'static str> = Some(include_str!("../../../apps/koma/app.json"));
}

impl Calls for App {
    fn cancellable() -> bool {
        true
    }

    fn cancel(&mut self, key: u64) {
        if self.request.as_ref().is_some_and(|r| r.0 == key) {
            self.request = None;
        }
    }

    fn call(&mut self, name: &str, args: &[Value], answer: Answer) {
        if name != "captureScreens" || !args.is_empty() {
            return answer.give(Err("Expected captureScreens()".into()));
        }
        let Some(start) = self.start.take() else {
            return answer.give(Err("Restart Koma for new capture consent".into()));
        };
        let key = answer.key();
        let request = Arc::new(Request {
            answer: Mutex::new(Some(answer)),
            snapshot: OnceLock::new(),
        });
        let reply = Reply(Arc::downgrade(&request));
        let handle = start(reply.clone()).map_err(|e| reply.finish(Err(e))).ok();
        // The session only drops the handle. It never reads a worker result after unwinding.
        self.request = Some((key, handle.map(AssertUnwindSafe), request));
    }
}

struct Request {
    answer: Mutex<Option<Answer>>,
    snapshot: OnceLock<Snapshot>,
}

#[derive(Clone)]
struct Reply(Weak<Request>);

impl Reply {
    /// The worker's end of the request.
    fn deliver(self) -> impl FnOnce(windows_core::Result<Snapshot>) + Send {
        move |result| {
            self.finish(result.map_err(|e| e.to_string()));
        }
    }

    fn finish(self, result: Result<Snapshot, String>) -> bool {
        let Some(request) = self.0.upgrade() else {
            return false;
        };
        let Some(answer) = request.answer.lock().unwrap().take() else {
            return false;
        };
        answer.give(result.and_then(|snapshot| {
            let (x, y) = snapshot.pointer;
            let (i, dpi, (x, y)) = snapshot
                .displays
                .iter()
                .enumerate()
                .find_map(|(i, d)| Some((i, d.dpi, d.bounds.pixel(x, y)?)))
                .ok_or("Pointer outside captured displays")?;
            let summary = format!(
                "Displays: {}. Pointer on display {} at pixel ({x}, {y}), {dpi} DPI.",
                snapshot.displays.len(),
                i + 1
            );
            let _ = request.snapshot.set(snapshot);
            Ok(Value::str(&summary))
        }));
        true
    }
}
