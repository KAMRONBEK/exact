//! A restart's runner (a dev reload, an activated update: `commit_plan`) is
//! bound the extensions the app's module bound, which the module, made once
//! a session, does not bind again.
use super::super::{Bridge, Hooks};
use exact_plan::Value;
use exact_runner::{DataError, DataSource};
use std::cell::Cell;
use std::ffi::c_void;

/// Compiled beside an app in this checkout, where `@exact/geolocation` resolves.
fn plan() -> Vec<u8> {
    let source = "use geolocationStatus, GeolocationStatus from \"@exact/geolocation\"\ncomponent App\n  resource status = geolocationStatus() as shape GeolocationStatus else empty()\n  view\n    text \"Hi\"\n";
    compile(source)
}

fn compile(source: &str) -> Vec<u8> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../apps/module-fixture/app.contract"
    );
    (contract::compile_path_source(std::path::Path::new(path), source))
        .unwrap()
        .encode()
}

fn bound(bridge: &Bridge<ReviewSource>) -> bool {
    let runner = bridge.host.as_ref().unwrap().runner();
    let state = runner.extensions_json().expect("the plan names a module");
    serde_json::from_str::<serde_json::Value>(&state).unwrap()["geolocation"]["bound"] == true
}

#[test]
fn a_restarts_runner_is_bound_what_the_last_was() {
    let plan = plan();
    let mut bridge = Bridge::new();
    bridge.boot(&plan, ReviewSource::Ready, Hooks::none(), 390.0, 844.0);
    let len = bridge.input_write(b"geolocation\n");
    bridge.bind_extensions(len);
    assert!(bound(&bridge));
    bridge.input_write(&plan);
    bridge.prepare_plan(plan.len(), ReviewSource::Ready, Hooks::none(), 390.0, 844.0);
    assert!(bridge.prepared.is_some());
    bridge.commit_plan();
    assert!(bound(&bridge), "the restart's runner answers by the module");
}

#[test]
fn repeated_replacement_resets_registrations_on_the_existing_adapter() {
    thread_local! {
        static RESETS: Cell<usize> = const { Cell::new(0) };
    }
    extern "C" fn later(_: *mut c_void, bytes: *const u8, len: usize, reply: *mut c_void, _: u64) {
        if reply.is_null() {
            assert!(bytes.is_null());
            assert_eq!(len, 0);
            RESETS.with(|count| count.set(count.get() + 1));
            return;
        }
        let answer = b"{}";
        crate::app_module::reply(reply, 200, answer.as_ptr(), answer.len());
    }

    let plan = plan();
    let mut bridge = Bridge::new();
    bridge.set_app_module(Some(later), None, std::ptr::null_mut());
    bridge.boot(&plan, ReviewSource::Ready, Hooks::none(), 390.0, 844.0);
    let len = bridge.input_write(b"geolocation");
    bridge.bind_extensions(len);
    for replacement in 1..=65 {
        bridge.input_write(&plan);
        bridge.prepare_plan(plan.len(), ReviewSource::Ready, Hooks::none(), 390.0, 844.0);
        assert!(bridge.prepared.is_some());
        assert_eq!(RESETS.with(Cell::get), replacement - 1);
        bridge.commit_plan();
        assert_eq!(RESETS.with(Cell::get), replacement);
        assert!(bound(&bridge));
    }
}

#[test]
fn late_worker_calls_after_replacement_preserve_app_work_and_refuse_old_reads() {
    thread_local! {
        static CALLS: Cell<usize> = const { Cell::new(0) };
    }
    extern "C" fn later(_: *mut c_void, bytes: *const u8, len: usize, reply: *mut c_void, _: u64) {
        if reply.is_null() {
            assert!(bytes.is_null());
            assert_eq!(len, 0);
            return;
        }
        CALLS.with(|count| count.set(count.get() + 1));
        let answer = b"{\"ok\":true}";
        crate::app_module::reply(reply, 200, answer.as_ptr(), answer.len());
    }

    CALLS.set(0);
    let plan = plan();
    let mut bridge = Bridge::new();
    bridge.set_app_module(Some(later), None, std::ptr::null_mut());
    bridge.boot(&plan, ReviewSource::Ready, Hooks::none(), 390.0, 844.0);
    let len = bridge.input_write(b"geolocation");
    bridge.bind_extensions(len);
    let old_handler = bridge
        .host
        .as_ref()
        .unwrap()
        .native_slot()
        .extension_handler()
        .unwrap();
    bridge.set_app_module(Some(later), None, std::ptr::null_mut());
    let reinstalled_handler = bridge
        .host
        .as_ref()
        .unwrap()
        .native_slot()
        .extension_handler()
        .unwrap();

    bridge.input_write(&plan);
    bridge.prepare_plan(plan.len(), ReviewSource::Ready, Hooks::none(), 390.0, 844.0);
    bridge.commit_plan();

    let answer = |handler: &exact_runner::NativeHandler, body: &str| -> serde_json::Value {
        let (tx, rx) = std::sync::mpsc::channel();
        handler(
            body.as_bytes().to_vec(),
            exact_runner::Reply::new(move |outcome| tx.send(outcome).unwrap()),
        );
        let exact_runner::Outcome::Response(response) = rx.try_recv().unwrap() else {
            panic!("handler must answer JSON");
        };
        serde_json::from_slice(&response.body).unwrap()
    };
    let save = answer(
        &reinstalled_handler,
        r#"{"operation":"save","registration":42}"#,
    );
    let old = [old_handler, reinstalled_handler].map(|handler| {
        answer(
            &handler,
            r#"{"extension":"geolocation","source":"watch","registration":1}"#,
        )
    });
    assert_eq!(
        (
            save["ok"].as_bool(),
            old.map(|reply| reply["error"].as_str().map(str::to_owned)),
            CALLS.get()
        ),
        (
            Some(true),
            [Some("AbortError".to_owned()), Some("AbortError".to_owned())],
            1
        ),
    );

    let new_handler = bridge
        .host
        .as_ref()
        .unwrap()
        .native_slot()
        .extension_handler()
        .unwrap();
    let body = answer(
        &new_handler,
        r#"{"extension":"geolocation","source":"watch","registration":2}"#,
    );
    assert_eq!(body["ok"], true);
    assert_eq!(CALLS.get(), 2);
}

#[test]
fn the_binding_observer_is_opted_in_and_follows_the_installed_runner() {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static REPORTS: AtomicUsize = AtomicUsize::new(0);
    extern "C" fn call(_: *mut c_void, bytes: *const u8, len: usize, slot: *mut c_void) {
        if slot.is_null() && !bytes.is_null() && len > 0 {
            REPORTS.fetch_add(1, Ordering::Relaxed);
        }
    }
    let plan = plan();
    let mut bridge = Bridge::new();
    bridge.boot(&plan, ReviewSource::Ready, Hooks::none(), 390.0, 844.0);
    bridge.set_app_module(None, Some(call), std::ptr::null_mut());
    let len = bridge.input_write(b"geolocation");
    bridge.bind_extensions(len);
    assert_eq!(REPORTS.load(Ordering::Relaxed), 0);
    let len = bridge.input_write(b"view-bindings camera.track\ngeolocation");
    bridge.bind_extensions(len);
    assert_eq!(REPORTS.load(Ordering::Relaxed), 1);
    bridge.set_app_module(None, Some(call), std::ptr::null_mut());
    assert_eq!(
        REPORTS.load(Ordering::Relaxed),
        1,
        "reinstalling the same receiver must not publish a gap"
    );
    bridge.input_write(&plan);
    bridge.prepare_plan(plan.len(), ReviewSource::Ready, Hooks::none(), 390.0, 844.0);
    bridge.commit_plan();
    assert!(bound(&bridge));
    assert_eq!(REPORTS.load(Ordering::Relaxed), 3);
}

const REVIEW: &str = r#"use requestReview from "@exact/store-review"

component App
  action ask
    requestReview()
  view
    button "Ask" press=ask testId="ask"
"#;

#[derive(Clone, Copy)]
enum ReviewSource {
    Ready,
    Loading,
    Refused,
}

impl DataSource for ReviewSource {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }

    fn preload(&self) -> Result<bool, DataError> {
        Ok(!matches!(self, Self::Loading))
    }

    fn activate(&mut self) -> Result<(), DataError> {
        match self {
            Self::Refused => Err(DataError::Unavailable("refused".into())),
            _ => Ok(()),
        }
    }
}

thread_local! {
    static REVIEWS: Cell<usize> = const { Cell::new(0) };
}

extern "C" fn review(_: *mut c_void, bytes: *const u8, len: usize, reply: *mut c_void, _: u64) {
    let body = crate::app_module::text(bytes, len);
    if body.contains("\"send\":\"requestReview\"") {
        REVIEWS.with(|calls| calls.set(calls.get() + 1));
    }
    crate::app_module::reply(reply, 200, std::ptr::null(), 0);
}

fn press_review(bridge: &mut Bridge<ReviewSource>) {
    let runner = bridge.host.as_mut().unwrap().runner_mut();
    // `@exact/store-review` has no `requestReview` on Linux, so there its
    // substitute journals a refusal: how these tests see the substitute run.
    runner.set_module_target("linux");
    let k = runner.kernel();
    let view = k.node_by_key(k.find_by_test_id("ask")[0]).unwrap().id;
    bridge.dispatch(view, 0, 0, 0.);
}

fn substitute_reviews(bridge: &Bridge<ReviewSource>) -> usize {
    bridge
        .host
        .as_ref()
        .unwrap()
        .runner()
        .journal()
        .filter(|line| line.contains("requestReview: refused: NotSupportedError"))
        .count()
}

#[test]
fn a_statement_reaches_the_module_once_after_binding() {
    REVIEWS.set(0);
    let plain = compile("component App\n  view\n    text \"Hi\"\n");
    let plan = compile(REVIEW);
    let mut bridge = Bridge::new();
    bridge.set_app_module(Some(review), None, std::ptr::null_mut());
    bridge.boot(&plain, ReviewSource::Ready, Hooks::none(), 390., 844.);
    bridge.prepare_data();
    bridge.input_write(&plan);
    bridge.prepare_plan(plan.len(), ReviewSource::Ready, Hooks::none(), 390., 844.);
    assert!(bridge.prepared.is_some());
    bridge.commit_plan();
    press_review(&mut bridge);
    assert_eq!(REVIEWS.get(), 0);
    assert_eq!(substitute_reviews(&bridge), 0);

    let len = bridge.input_write(b"store-review");
    bridge.bind_extensions(len);
    assert_eq!(REVIEWS.get(), 1);
    bridge.data_ready();
    assert_eq!(REVIEWS.get(), 1);
    assert_eq!(substitute_reviews(&bridge), 0);
}

#[test]
fn a_replacement_releases_its_module_hold_after_data_ready() {
    REVIEWS.set(0);
    let plain = compile("component App\n  view\n    text \"Hi\"\n");
    let plan = compile(REVIEW);
    let mut bridge = Bridge::new();
    bridge.set_app_module(Some(review), None, std::ptr::null_mut());
    bridge.boot(&plain, ReviewSource::Ready, Hooks::none(), 390., 844.);
    bridge.prepare_data();
    bridge.input_write(&plan);
    bridge.prepare_plan(plan.len(), ReviewSource::Ready, Hooks::none(), 390., 844.);
    let candidate = bridge.prepared.as_mut().unwrap();
    candidate.host.runner_mut().hold_modules();

    bridge.data_ready();
    bridge.commit_plan();
    assert!(!bridge.host.as_ref().unwrap().runner().modules_held());
    press_review(&mut bridge);
    assert_eq!(substitute_reviews(&bridge), 1);
    assert_eq!(REVIEWS.get(), 0);
}

#[test]
fn a_plan_replacement_journals_the_statement_it_drops() {
    REVIEWS.set(0);
    let plan = compile(REVIEW);
    let mut bridge = Bridge::new();
    bridge.set_app_module(Some(review), None, std::ptr::null_mut());
    bridge.boot(&plan, ReviewSource::Ready, Hooks::none(), 390., 844.);
    press_review(&mut bridge);
    assert!(bridge.host.as_ref().unwrap().runner().holds_replacement());

    bridge.input_write(&plan);
    bridge.prepare_plan(plan.len(), ReviewSource::Ready, Hooks::none(), 390., 844.);
    assert!(bridge.prepared.is_some());
    bridge.commit_plan();
    let runner = bridge.host.as_ref().unwrap().runner();
    assert_eq!(runner.generation(), 2);
    assert!(runner
        .journal()
        .any(|line| line.ends_with(" forgot 1 waiting send (requestReview)")));

    let len = bridge.input_write(b"store-review");
    bridge.bind_extensions(len);
    assert_eq!(REVIEWS.get(), 0);
}

#[test]
fn data_ready_releases_statements_when_the_app_module_binds_nothing() {
    REVIEWS.set(0);
    let plan = compile(REVIEW);
    for (app_module, source) in [
        (false, ReviewSource::Ready),
        (true, ReviewSource::Ready),
        (true, ReviewSource::Loading),
        (true, ReviewSource::Refused),
    ] {
        let mut bridge = Bridge::new();
        if app_module {
            bridge.set_app_module(Some(review), None, std::ptr::null_mut());
        }
        bridge.boot(&plan, source, Hooks::none(), 390., 844.);
        press_review(&mut bridge);
        assert_eq!(substitute_reviews(&bridge), usize::from(!app_module));
        bridge.prepare_data();
        assert_eq!(substitute_reviews(&bridge), usize::from(!app_module));
        let len = bridge.data_ready();
        let output = String::from_utf8_lossy(bridge.output_bytes(len as usize));
        match source {
            ReviewSource::Loading => assert!(output.contains("\"pending\":true"), "{output}"),
            ReviewSource::Refused => assert!(output.contains("activate data"), "{output}"),
            ReviewSource::Ready => {}
        }
        assert_eq!(substitute_reviews(&bridge), 1);
        bridge.data_ready();
        assert_eq!(substitute_reviews(&bridge), 1);
    }
    assert_eq!(REVIEWS.get(), 0);
}

#[test]
fn contract_set_app_badge_reaches_later_without_rounding_numeric_arguments() {
    thread_local! {
        static SENT: std::cell::RefCell<Vec<(String, u64)>> = Default::default();
    }
    extern "C" fn capture(
        _: *mut c_void,
        bytes: *const u8,
        len: usize,
        reply: *mut c_void,
        generation: u64,
    ) {
        if reply.is_null() {
            return;
        }
        let body = crate::app_module::text(bytes, len);
        SENT.with(|log| log.borrow_mut().push((body, generation)));
        crate::app_module::reply(reply, 200, b"null".as_ptr(), 4);
    }

    SENT.with(|log| log.borrow_mut().clear());
    // `0.000000000000000000000010000000000000022` (`1.0000000000000022e-23`)
    // drifts by another ULP if `serde_json` parses it again after the runner's
    // `with_authority` pass, proving the Apple bridge did not re-serialize the body.
    let plan = compile(
        r#"use setAppBadge from "@exact/notifications"

component App
  action badge
    setAppBadge(contents=0.000000000000000000000010000000000000022)
  view
    button "Badge" press=badge testId="badge"
"#,
    );
    let mut bridge = Bridge::new();
    bridge.set_app_module(Some(capture), None, std::ptr::null_mut());
    bridge.boot(&plan, ReviewSource::Ready, Hooks::none(), 390., 844.);
    let len = bridge.input_write(b"notifications");
    bridge.bind_extensions(len);
    let view = {
        let runner = bridge.host.as_mut().unwrap().runner_mut();
        runner.set_module_target("macos");
        let k = runner.kernel();
        k.node_by_key(k.find_by_test_id("badge")[0]).unwrap().id
    };
    bridge.dispatch(view, 0, 0, 0.);
    let sent = SENT.with(std::cell::RefCell::take);
    let (text, generation) = sent
        .into_iter()
        .find(|(text, _)| text.contains("\"send\":\"setAppBadge\""))
        .expect("setAppBadge send must reach LaterFn");
    let once = serde_json::json!(1.0000000000000022e-23_f64).to_string();
    let after_runner_authority = serde_json::from_str::<serde_json::Value>(&once)
        .unwrap()
        .to_string();
    let after_extra_bridge_parse =
        serde_json::from_str::<serde_json::Value>(&after_runner_authority)
            .unwrap()
            .to_string();
    assert_ne!(after_runner_authority, after_extra_bridge_parse);
    assert!(
        text.contains(&format!("\"contents\":{after_runner_authority}")),
        "expected no extra bridge rounding ({after_runner_authority}), got: {text}"
    );
    assert!(
        !text.contains("exact:generation"),
        "generation must not be injected into request JSON: {text}"
    );
    assert_eq!(generation, 0);
}
