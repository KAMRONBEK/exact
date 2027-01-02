use super::*;
use crate::tests::{pressed, Measured};
use exact_engine_api::Verdict;

fn collected(origin: bool) {
    unsafe extern "C" fn notify(_: *mut c_void, _: bool) {}
    unsafe extern "C" fn release(_: *mut c_void) {}
    let plan = contract::compile(
        r#"routes nav:
  home "/"
  detail "/detail":
    when signedIn else redirect home
component App:
  state signedIn = true
  mutation saved as shape number queue
  mutation uploading as shape number
  mutation downloading as shape number
  action save:
    send saved = saveOne()
    send uploading = upload()
    send downloading = download()
  action signOut:
    nav = reset(nav, "/")
  view:
    column:
      button "Save" press=save testId="save"
      button "Reset" press=signOut testId="reset"
"#,
    )
    .unwrap();
    let bytes = plan.encode();
    let app = exact_core_engine::ExactApp::new(plan);
    let start = |id| {
        let mut s = Session::boot::<true>(&bytes, id, 320., 480., 17., Box::new(Measured)).unwrap();
        s.engine()
            .unwrap()
            .engine
            .attach_app(app.clone(), id == 1, || {});
        s
    };
    let (mut s, mut other) = (start(1), start(2));
    let module =
        exact_js_ibex_compile::compile_module("app.ts", "export function saveOne() { return 1; }")
            .unwrap();
    let wake = Wake {
        context: std::ptr::null_mut(),
        notify,
        release,
    };
    let mut worker = Worker::start(
        BootBytes::from(bytes.as_slice()),
        module.bytes,
        String::new(),
        wake,
    )
    .unwrap();
    assert_eq!(pressed(&mut s, "save"), Verdict::Accepted);
    let pending = s.modules.get_or_insert_default();
    assert!(pending
        .collect(&mut s.engine.as_mut().unwrap().engine, false)
        .is_empty());
    // Two calls have already opened HTTP hops. A third still waits for dispatch.
    let owner = std::sync::Arc::downgrade(&worker.http);
    let (tx, rx) = mpsc::channel::<()>();
    let mut hops = Vec::new();
    for call in pending.ordinary.drain(1..) {
        let ticket = Interim::info(&call.capability).ticket;
        worker.http.issue(ticket, call.capability);
        Calls::enter(&owner, ticket);
        hops.push(Calls::start(&owner, || tx.clone(), |_| {}).unwrap());
    }
    drop(tx);
    assert_eq!(hops.len(), 2);
    assert_eq!(rx.try_recv(), Err(mpsc::TryRecvError::Empty));
    assert_eq!(pressed(&mut other, "reset"), Verdict::Accepted);
    if origin {
        unsafe {
            exchange_origin_calls(
                std::ptr::from_mut(&mut worker).cast(),
                &mut s,
                false,
                |s| &mut s.engine().unwrap().engine,
                |s, _| s.settler()(s.engine().unwrap()),
                |s| s.ordinary_calls(),
            )
            .unwrap();
        }
    } else {
        worker.pump(&mut s, false).unwrap();
    }
    assert_eq!(worker.waiting, 0);
    assert_eq!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    assert_eq!(
        s.engine().unwrap().engine.seen_auth_epoch(),
        app.auth_epoch()
    );
}

#[test]
fn standalone_drops_collected_call() {
    collected(false);
}

#[test]
fn origin_drops_collected_call() {
    collected(true);
}

#[test]
fn damaged_collection_bytecode_wakes_the_view_with_a_refusal() {
    type Signal = mpsc::Sender<bool>;
    unsafe extern "C" fn notify(ctx: *mut c_void, refused: bool) {
        let _ = (&*ctx.cast::<Signal>()).send(refused);
    }
    unsafe extern "C" fn release(ctx: *mut c_void) {
        drop(Box::from_raw(ctx.cast::<Signal>()));
    }
    let (tx, rx) = mpsc::channel::<bool>();
    let wake = Wake {
        context: Box::into_raw(Box::new(tx)).cast(),
        notify,
        release,
    };
    let plan = contract::compile("component App:\n  view:\n    text \"Hi\"\n").unwrap();
    let app = exact_core_engine::ExactApp::new(plan);
    let _worker = Worker::start(
        WorkerPlan::Shared(app.plan().clone()),
        b"damaged app.ibc".to_vec(),
        String::new(),
        wake,
    )
    .unwrap();
    assert!(rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap());
}
