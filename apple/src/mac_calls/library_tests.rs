//! A session whose sources a library answers, through the calls that the host makes.
use crate::{mac_calls::*, Session};
use exact_app::__private::{Answer, Answering, App, RawTable as Table, Value};
use exact_app::{abi, http, Error};
use std::{
    cell::{Cell, RefCell},
    future::poll_fn,
    rc::Rc,
    sync::{mpsc::channel, Condvar, Mutex},
    task::{Poll, Waker},
    time::Duration,
};

#[derive(Default)]
struct Probe {
    asked: Cell<u32>,
    open: Cell<bool>,
    waiting: RefCell<Vec<Waker>>,
}

impl App for Probe {
    fn call(self: Rc<Self>, source: &str, args: Vec<Value>, tables: Vec<Table>) -> Answering {
        let source = source.to_owned();
        Box::pin(async move {
            match (source.as_str(), &args[..]) {
                ("sumOrders", [Value::Number(min_price)]) => {
                    let Some(table) = tables.first() else {
                        return Err(Error::code("E_NO_TABLE", "expected table view"));
                    };
                    let total = table
                        .rows::<OrderRow, _>(|rows| {
                            rows.iter()
                                .filter(|row| row.active() && row.price() >= *min_price)
                                .map(|row| row.price())
                                .sum::<f64>()
                        })
                        .map_err(|_| Error::code("E_TABLE", "invalid order table"))?;
                    Ok(Answer::Value(Value::Number(total)))
                }
                ("count", [_]) => {
                    self.asked.set(self.asked.get() + 1);
                    Ok(Answer::Value(Value::Number(self.asked.get().into())))
                }
                ("held", [gate]) => {
                    let turn = |context: &mut std::task::Context<'_>| {
                        if self.open.get() || *gate != Value::Number(1.) {
                            return Poll::Ready(());
                        }
                        self.waiting.borrow_mut().push(context.waker().clone());
                        Poll::Pending
                    };
                    poll_fn(turn).await;
                    Ok(Answer::Value(gate.clone()))
                }
                ("release", []) => {
                    self.open.set(true);
                    self.waiting.take().into_iter().for_each(Waker::wake);
                    Ok(Answer::Value(Value::Bool(true)))
                }
                ("add", [Value::Text(url)]) => {
                    match http::post(url.as_str()).body("x").send().await?.status {
                        201 => Ok(Answer::Value(Value::Text("added".into()))),
                        other => Err(Error::code("E_STATUS", other.to_string())),
                    }
                }
                ("latestStream", []) => {
                    let out = exact_app::Stream::<f64>::open_for_current_call();
                    std::thread::spawn(move || {
                        let _ = out.try_send(42.0);
                        std::thread::sleep(Duration::from_millis(250));
                        let _ = out.try_send(99.0);
                        out.close();
                    });
                    Ok(Answer::StreamDone)
                }
                ("boom", []) => panic!("boom"),
                ("spin", []) => {
                    let _ = exact_app::thread(spin_wait).await;
                    Ok(Answer::Value(Value::Text("done".into())))
                }
                ("put", [Value::Text(url), Value::Text(name), Value::Text(value)]) => {
                    let reply = http::request("PUT", url.as_str())
                        .header(name.as_str(), value.as_str())
                        .header("X-Extra", "ok")
                        .body("payload")
                        .send()
                        .await?;
                    let etag = reply.header("etag").unwrap_or("").to_owned();
                    let body = String::from_utf8_lossy(&reply.body).into_owned();
                    Ok(Answer::Value(Value::Text(format!(
                        "{}|{}|{}",
                        reply.status, etag, body
                    ))))
                }
                #[cfg(exact_app_http)]
                ("blocks", [Value::Text(url)]) => {
                    let _ended = network::Ended;
                    network::BLOCKED.see(0);
                    network::MAY_GO_ON.until(0, 1);
                    let sent = http::post(url.as_str()).body("late").send().await;
                    sent.map(|_| Answer::Value(Value::Number(0.)))
                        .map_err(Into::into)
                }
                _ => Err(Error::code("E_ARGUMENTS", source)),
            }
        })
    }
}

struct OrderRow;
unsafe impl exact_app::slab::Row for OrderRow {
    const NAME: &'static str = "Order";
    // Schema ID for `{ price: number, active: bool, name: string }` (matches exact_slab::GOLDEN_ORDER_SCHEMA_ID).
    const SCHEMA_ID: u64 = 0xc36e_b1ec_cdd9_b409;
    const ROW_STRIDE: usize = 24;
    const HAS_NULL_MASK: bool = false;
    type Ref<'a> = OrderRowRef<'a>;
    #[inline]
    unsafe fn row<'a>(row: &'a [u8], pool: &'a [u8]) -> Self::Ref<'a> {
        OrderRowRef { row, pool }
    }
    fn to_owned(_: Self::Ref<'_>) -> Self {
        OrderRow
    }
    fn str_bytes(&self) -> usize {
        0
    }
    fn write_row<S: exact_app::slab::RowSink>(&self, _: &mut S) -> Result<(), &'static str> {
        Ok(())
    }
}
struct OrderRowRef<'a> {
    row: &'a [u8],
    pool: &'a [u8],
}
impl<'a> OrderRowRef<'a> {
    fn price(&self) -> f64 {
        exact_app::slab::read_f64(self.row, 0)
    }
    fn active(&self) -> bool {
        exact_app::slab::read_bool(self.row, 8)
    }
    #[allow(dead_code)]
    fn name(&self) -> &'a str {
        unsafe { exact_app::slab::read_str(self.row, self.pool, 12) }
    }
}

extern "C" fn exact_library_app(_: *const abi::Platform) -> *const abi::Library {
    Box::leak(Box::new(exact_app::__private::library::<Probe>(
        exact_app::__private::exports(&[
            "count",
            "held",
            "release",
            "add",
            "put",
            "blocks",
            "boom",
            "spin",
            "sumOrders",
            "latestStream",
        ]),
        &[],
    )))
}

pub struct Seen(Mutex<[usize; 2]>, Condvar);

impl Seen {
    const NONE: Self = Self(Mutex::new([0; 2]), Condvar::new());

    pub fn see(&self, event: usize) {
        self.0.lock().unwrap()[event] += 1;
        self.1.notify_all();
    }

    pub fn until(&self, event: usize, count: usize) {
        let seen = self.0.lock().unwrap();
        let limit = Duration::from_secs(10);
        let less = |seen: &mut [usize; 2]| seen[event] < count;
        let waited = self.1.wait_timeout_while(seen, limit, less);
        assert_eq!(waited.unwrap().0[event], count);
    }
}

/// How many threads of the library started, and how many ended.
static SPUN: Seen = Seen::NONE;
static MAY_END: Seen = Seen::NONE;

fn spin_wait() {
    SPUN.see(0);
    MAY_END.until(0, 1);
    SPUN.see(1);
}

unsafe extern "C" fn notify(context: *mut c_void, _refused: bool) {
    let _ = (*context.cast::<mpsc::Sender<()>>()).send(());
}

unsafe extern "C" fn release(context: *mut c_void) {
    drop(Box::from_raw(context.cast::<mpsc::Sender<()>>()));
}

struct Window {
    session: Session,
    worker: *mut c_void,
    wakes: mpsc::Receiver<()>,
}

impl Window {
    fn open(source: &str) -> Self {
        Self::granted(source, "")
    }

    fn granted(source: &str, grants: &str) -> Self {
        Self::start(source, grants, true)
    }

    fn start(source: &str, grants: &str, pass_plan: bool) -> Self {
        Self::start_with_entry(source, grants, pass_plan, exact_library_app)
    }

    fn start_with_entry(source: &str, grants: &str, pass_plan: bool, entry: abi::Entry) -> Self {
        let plan = contract::compile(source).unwrap().encode();
        let measure = Box::new(crate::tests::Measured);
        let session = Session::boot::<true>(&plan, 1, 180., 200., 17., measure).unwrap();
        let (send, wakes) = channel::<()>();
        let context = Box::into_raw(Box::new(send)).cast();
        let none = std::ptr::null;
        let (plan_ptr, plan_len) = if pass_plan {
            (plan.as_ptr(), plan.len())
        } else {
            (none(), 0)
        };
        // SAFETY: the callbacks and the libraries live as long as the test.
        let worker = unsafe {
            let worker = exact_mac_calls_start(
                plan_ptr,
                plan_len,
                none(),
                0,
                std::ptr::null(),
                context,
                notify,
                release,
            );
            assert!(!worker.is_null());
            let entries = [entry];
            let app = library::AppLibraries::linked(Box::leak(Box::new(entries)), grants);
            assert!(exact_app_libraries_install(worker, &app));
            worker
        };
        Self {
            session,
            worker,
            wakes,
        }
    }

    fn pump(&mut self) {
        // SAFETY: the test owns both.
        assert!(unsafe { exact_mac_calls_pump(self.worker, (&raw mut self.session).cast()) });
    }

    fn value(&mut self, name: &str) -> Option<exact_plan::Value> {
        let engine = &self.session.engine().unwrap().engine;
        engine.answered_value(name).map(|(_, value)| value.clone())
    }

    fn until(&mut self, name: &str, value: &exact_plan::Value) {
        loop {
            self.pump();
            if self.value(name).as_ref() == Some(value) {
                return;
            }
            let woken = self.wakes.recv_timeout(Duration::from_secs(10));
            woken.unwrap_or_else(|_| panic!("`{name}` never was {value:?}"));
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: the test owns the worker, and this is its one close.
        unsafe { exact_mac_calls_close(self.worker) };
        // The session's callback goes although the library's thread can still run.
        while self.wakes.recv_timeout(Duration::from_secs(10)).is_ok() {}
        assert_eq!(self.wakes.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    }
}

const NUMBER: fn(f64) -> exact_plan::Value = exact_plan::Value::Number;

#[test]
fn contract_flat_record_list_crosses_into_app_source_as_ibsl_table_view() {
    let app = r#"type Order = { price: number, active: bool, name: string }

component App:
  state items: Order[] = [
    Order(price=5, active=true, name="a"),
    Order(price=15, active=true, name="b"),
    Order(price=25, active=false, name="c"),
    Order(price=30, active=true, name="d"),
  ]
  resource total = sumOrders(items, 10) as shape number
  view:
    text `${total}`
"#;
    let mut window = Window::open(app);
    window.until("total", &NUMBER(45.));
    // Queries.swift starts the worker without plan bytes; pump populates layouts from the session.
    let mut no_plan = Window::start(app, "", false);
    no_plan.until("total", &NUMBER(45.));
}

#[cfg(target_os = "macos")]
#[test]
fn app_c_flat_record_list_crosses_into_c_source_as_ibsl_table_view() {
    use std::ffi::CString;
    use std::path::Path;

    let dir = std::env::temp_dir().join(format!("exact-app-c-table-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let app = r#"type Order = { price: number, quantity: number, active: bool, name: string }

component App:
  state items: Order[] = [
    Order(price=12.5, quantity=2, active=true, name="coffee"),
    Order(price=4.0, quantity=5, active=true, name="tea"),
    Order(price=30.0, quantity=1, active=false, name="kettle"),
    Order(price=18.0, quantity=3, active=true, name="beans"),
  ]
  resource total = sumOrders(items, 10) as shape number
  view:
    text `${total}`
"#;
    std::fs::write(dir.join("app.contract"), app).unwrap();
    let c_src = r#"#include "exact_types.h"

typedef struct { int unused; } OrdersApp;

static void sumOrders(OrdersApp *app, exact_call *call, OrderTable orders, double min_price) {
    (void)app;
    OrderRows rows;
    if (!OrderTable_open(orders, &rows)) {
        exact_fail(call, "E_TABLE", "bad orders table");
        return;
    }
    double total = 0.0;
    for (size_t i = 0; i < OrderRows_len(rows); i++) {
        OrderRow row = OrderRows_get(rows, i);
        if (OrderRow_active(row) && OrderRow_price(row) >= min_price) {
            total += OrderRow_price(row) * OrderRow_quantity(row);
        }
    }
    exact_answer_sumOrders(call, total);
}

EXACT_EXPORT(OrdersApp, sumOrders);
"#;
    std::fs::write(dir.join("app.c"), c_src).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let compiled = contract::compile(app).unwrap();
    let plans = contract::app_code_plans(&dir, Some(&compiled), None).unwrap();
    let work = dir.join("work");
    let target = exact_library_build::host_target();
    let built = exact_library_build::Package {
        app: &dir,
        root,
        work: &work,
        target: &target,
        crate_type: exact_library_build::CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    }
    .build_lang(exact_library_build::Language::C, false)
    .unwrap();

    let dylib_c = CString::new(built.library.to_string_lossy().as_ref()).unwrap();
    let sym_c = CString::new("exact_library_c").unwrap();
    let entry: abi::Entry = unsafe {
        let handle = libc::dlopen(dylib_c.as_ptr(), libc::RTLD_NOW);
        assert!(!handle.is_null(), "dlopen app.c dylib failed");
        let sym = libc::dlsym(handle, sym_c.as_ptr());
        assert!(!sym.is_null(), "dlsym exact_library_c failed");
        std::mem::transmute(sym)
    };

    let mut window = Window::start_with_entry(app, "", true, entry);
    window.until("total", &NUMBER(79.));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_source_that_waits_holds_no_other_source() {
    let mut window = Window::open(
        r#"component App:
  state open = false
  resource first = held(1) as shape number
  resource second = count(1) as shape number
  resource opened = release() when open as shape bool
  action go:
    open = true
  view:
    column:
      button "Go" press=go testId="go"
      text `${first} ${second} ${opened}`
"#,
    );
    window.until("second", &NUMBER(1.));
    assert_ne!(window.value("first"), Some(NUMBER(1.)));
    // SAFETY: the test owns the worker.
    assert!(!unsafe { exact_mac_calls_idle(window.worker) });
    let binding = b"save\0dirty\0saved\0writeNote";
    let begin =
        |worker| unsafe { exact_mac_calls_begin_save(worker, binding.as_ptr(), binding.len()) };
    assert!(!begin(window.worker));
    crate::tests::pressed(&mut window.session, "go");
    window.until("first", &NUMBER(1.));
    // SAFETY: as above.
    assert!(unsafe { exact_mac_calls_idle(window.worker) });
    assert!(begin(window.worker));
    assert!(!unsafe { exact_mac_calls_end_save(window.worker) });
}

#[test]
fn two_sessions_of_one_library_share_no_state() {
    let app =
        "component App:\n  resource n = count(1) as shape number\n  view:\n    text n.toString()\n";
    let (mut one, mut other) = (Window::open(app), Window::open(app));
    one.until("n", &NUMBER(1.));
    other.until("n", &NUMBER(1.));
}

#[test]
fn a_superseded_call_never_reaches_the_library() {
    let starts = [false, true].map(|origin| {
        let mut window = Window::open(
            r#"component App:
  state n = 1
  resource seen = count(n) as shape number
  action next:
    n = 2
  view:
    column:
      button "Next" press=next testId="next"
      text seen.toString()
"#,
        );
        crate::tests::pressed(&mut window.session, "next");
        if origin {
            // SAFETY: the window owns the worker and session.
            unsafe {
                exchange_origin_calls(
                    window.worker,
                    &mut window.session,
                    false,
                    |s| &mut s.engine().unwrap().engine,
                    |s, _| s.settler()(s.engine().unwrap()),
                    |s| s.ordinary_calls(),
                )
                .unwrap();
            }
        } else {
            window.pump();
        }
        while !window
            .session
            .engine()
            .unwrap()
            .engine
            .resource_is_current("seen")
        {
            window.wakes.recv_timeout(Duration::from_secs(10)).unwrap();
            window.pump();
        }
        window.value("seen").unwrap()
    });
    assert_eq!(starts, [NUMBER(1.), NUMBER(1.)]);
}

#[test]
fn a_call_that_the_session_dropped_is_no_longer_waited_for() {
    let mut window = Window::open(
        r#"component App:
  state n = 1
  resource held = held(n) as shape number
  action next:
    n = 7
  view:
    column:
      button "Next" press=next testId="next"
      text held.toString()
"#,
    );
    window.pump();
    crate::tests::pressed(&mut window.session, "next");
    window.until("held", &NUMBER(7.));
    // SAFETY: the test owns the worker.
    assert!(unsafe { exact_mac_calls_idle(window.worker) });
}

#[cfg(not(feature = "ibex-carrier"))]
#[test]
fn i_os_query_worker_starts_app_code_without_plan_or_javascript() {
    let app =
        "component App:\n  resource n = count(1) as shape number\n  view:\n    text n.toString()\n";
    let mut window = Window::start(app, "", false);
    window.until("n", &NUMBER(1.));
}

#[test]
fn closing_a_session_while_a_library_works_neither_hangs_nor_crashes() {
    let app = "component App:\n  resource work = spin() as shape string\n  view:\n    text work\n";
    let mut window = Window::open(app);
    window.pump();
    SPUN.until(0, 1);
    // SAFETY: the test owns the worker.
    assert!(!unsafe { exact_mac_calls_idle(window.worker) });
    drop(window);
    assert_eq!(*SPUN.0.lock().unwrap(), [1, 0]);
    MAY_END.see(0);
    SPUN.until(1, 1);
}

#[cfg(exact_app_http)]
mod network {
    //! Mock pooled hooks for testing `mac_calls::library` integration end to end without sockets.
    use super::*;
    use crate::library_http::{ExactLibraryHttpHooks, OnHttpEvent, Release};
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    const EV_HEAD: u8 = 1;
    const EV_CHUNK: u8 = 2;
    const EV_FAILED: u8 = 5;

    const ADD: &str = r#"component App:
  state shown = true
  resource added = add("http://127.0.0.1:9/notes") when shown as shape string
  action hide:
    shown = false
  view:
    column:
      button "Hide" press=hide testId="hide"
      text added
"#;

    struct MockPool {
        ctx: *mut c_void,
        on_event: OnHttpEvent,
        release: Release,
        live: Mutex<BTreeMap<u64, bool>>,
    }

    unsafe impl Send for MockPool {}
    unsafe impl Sync for MockPool {}

    unsafe extern "C" fn open_pool(
        ctx: *mut c_void,
        on_event: OnHttpEvent,
        release: Release,
    ) -> *mut c_void {
        Box::into_raw(Box::new(MockPool {
            ctx,
            on_event,
            release,
            live: Mutex::default(),
        }))
        .cast()
    }

    unsafe extern "C" fn close_pool(pool: *mut c_void) {
        if !pool.is_null() {
            let pool = Box::from_raw(pool.cast::<MockPool>());
            (pool.release)(pool.ctx);
        }
    }

    unsafe extern "C" fn close_pool_cancelling(pool: *mut c_void) {
        if !pool.is_null() {
            let pool = Box::from_raw(pool.cast::<MockPool>());
            let count = pool.live.lock().unwrap().len();
            for _ in 0..count {
                SEEN.see(1);
            }
            (pool.release)(pool.ctx);
        }
    }

    unsafe extern "C" fn noop_read_next(_: *mut c_void, _: u64) {}
    unsafe extern "C" fn noop_push_body(_: *mut c_void, _: u64, _: *const u8, _: usize, _: bool) {}
    unsafe extern "C" fn noop_cancel(_: *mut c_void, _: u64) {}

    type StartFn = unsafe extern "C" fn(
        *mut c_void,
        u64,
        *const u8,
        usize,
        u8,
        *const u8,
        usize,
        u64,
        i64,
        u8,
        *const u8,
        usize,
        u8,
        u64,
    );

    unsafe fn install_mock(
        worker: *mut c_void,
        start: StartFn,
        cancel: unsafe extern "C" fn(*mut c_void, u64),
        close: unsafe extern "C" fn(*mut c_void),
    ) -> bool {
        let hooks = ExactLibraryHttpHooks {
            open: open_pool,
            start,
            read_next: noop_read_next,
            push_body: noop_push_body,
            cancel,
            close,
        };
        exact_library_http_install(
            worker,
            &hooks,
            std::ptr::null(),
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
        )
    }

    unsafe extern "C" fn answer(
        pool: *mut c_void,
        id: u64,
        _: *const u8,
        _: usize,
        _: u8,
        body: *const u8,
        length: usize,
        _: u64,
        _: i64,
        _: u8,
        _: *const u8,
        _: usize,
        _: u8,
        _: u64,
    ) {
        assert_eq!(std::slice::from_raw_parts(body, length), b"x");
        let pool = &*pool.cast::<MockPool>();
        let ctx = pool.ctx as usize;
        let on_event = pool.on_event;
        std::thread::spawn(move || {
            on_event(ctx as *mut c_void, id, EV_HEAD, 201, std::ptr::null(), 0, 0);
            on_event(ctx as *mut c_void, id, EV_CHUNK, 0, std::ptr::null(), 0, 1);
        });
    }

    #[test]
    fn a_source_sends_a_write_and_waits_for_the_reply() {
        let grants = "net.listen.loopback\nnet.fetch\thttp://127.0.0.1:9";
        let mut window = Window::granted(ADD, grants);
        // SAFETY: the callbacks live as long as the process.
        assert!(unsafe { install_mock(window.worker, answer, noop_cancel, close_pool) });
        window.until("added", &exact_plan::Value::str("added"));
    }

    /// How many requests started, and how many were cancelled.
    static SEEN: Seen = Seen::NONE;
    pub static BLOCKED: Seen = Seen::NONE;
    pub static MAY_GO_ON: Seen = Seen::NONE;
    static ENDED: Seen = Seen::NONE;

    /// Tells that a library dropped its call.
    pub struct Ended;

    impl Drop for Ended {
        fn drop(&mut self) {
            ENDED.see(0);
        }
    }

    unsafe extern "C" fn never(
        pool: *mut c_void,
        id: u64,
        _: *const u8,
        _: usize,
        _: u8,
        _: *const u8,
        _: usize,
        _: u64,
        _: i64,
        _: u8,
        _: *const u8,
        _: usize,
        _: u8,
        _: u64,
    ) {
        let pool = &*pool.cast::<MockPool>();
        pool.live.lock().unwrap().insert(id, true);
        SEEN.see(0);
    }

    unsafe extern "C" fn cancel(pool: *mut c_void, id: u64) {
        let pool = &*pool.cast::<MockPool>();
        if pool.live.lock().unwrap().remove(&id).is_some() {
            SEEN.see(1);
        }
    }

    #[test]
    fn a_dropped_call_and_a_closed_window_cancel_their_requests() {
        let grants = "net.fetch http://127.0.0.1:9";
        let mut windows = [Window::granted(ADD, grants), Window::granted(ADD, grants)];
        for window in &mut windows {
            // SAFETY: the callbacks live as long as the process.
            assert!(unsafe { install_mock(window.worker, never, cancel, close_pool_cancelling) });
            window.pump();
        }
        SEEN.until(0, 2);
        let [mut hides, closes] = windows;
        crate::tests::pressed(&mut hides.session, "hide");
        hides.pump();
        SEEN.until(1, 1);
        drop(closes);
        SEEN.until(1, 2);
        a_closed_window_waits_for_no_library();
    }

    /// The library's thread is in a turn as the window closes, and asks for one more request.
    fn a_closed_window_waits_for_no_library() {
        let app = ADD.replace("shown = false", "asks = true").replace(
            "  action",
            "  state asks = false\n  resource late = blocks(\"http://127.0.0.1:9/late\") when asks as shape number\n  action",
        );
        let mut window = Window::granted(&app, "net.fetch http://127.0.0.1:9");
        // SAFETY: the callbacks live as long as the process.
        assert!(unsafe { install_mock(window.worker, never, cancel, close_pool_cancelling) });
        window.pump();
        SEEN.until(0, 3);
        crate::tests::pressed(&mut window.session, "hide");
        window.pump();
        BLOCKED.until(0, 1);
        drop(window);
        SEEN.until(1, 3);
        MAY_GO_ON.see(0);
        ENDED.until(0, 1);
    }

    #[test]
    fn a_request_outside_the_grants_is_not_sent() {
        let app = r#"component App:
  resource added = add("http://127.0.0.1:9/notes") as shape string
  derive code = match failure(added) { case some(f) => f.code, case none => "" }
  view:
    text code
"#;
        let mut window = Window::granted(app, "net.fetch https://example.com");
        // SAFETY: the callbacks live as long as the process.
        assert!(unsafe { install_mock(window.worker, answer, noop_cancel, close_pool) });
        window.until("code", &exact_plan::Value::str("E_NETWORK"));
    }

    /// As `SEEN`, for the account-change test.
    static ACCOUNT_SEEN: Seen = Seen::NONE;

    unsafe extern "C" fn account_never(
        pool: *mut c_void,
        id: u64,
        _: *const u8,
        _: usize,
        _: u8,
        _: *const u8,
        _: usize,
        _: u64,
        _: i64,
        _: u8,
        _: *const u8,
        _: usize,
        _: u8,
        _: u64,
    ) {
        let pool = &*pool.cast::<MockPool>();
        pool.live.lock().unwrap().insert(id, true);
        ACCOUNT_SEEN.see(0);
    }

    unsafe extern "C" fn account_cancel(pool: *mut c_void, id: u64) {
        let pool = &*pool.cast::<MockPool>();
        if pool.live.lock().unwrap().remove(&id).is_some() {
            ACCOUNT_SEEN.see(1);
        }
    }

    unsafe extern "C" fn account_close_pool(pool: *mut c_void) {
        if !pool.is_null() {
            let pool = Box::from_raw(pool.cast::<MockPool>());
            let count = pool.live.lock().unwrap().len();
            for _ in 0..count {
                ACCOUNT_SEEN.see(1);
            }
            (pool.release)(pool.ctx);
        }
    }

    #[test]
    fn an_account_change_while_a_compiled_call_waits_closes_the_library_and_cancels_its_request() {
        let app = r#"routes nav:
  tab home "/"
  tab account "/account"
    when run != 99 else redirect login
  login "/login"
component App:
  state run = 1
  state ask = false
  resource seen = count(run) as shape number
  resource added = add("http://127.0.0.1:9/notes") when ask as shape string
  action start:
    ask = true
  action again:
    run = run + 1
  view:
    column:
      button "Start" press=start testId="start"
      button "Again" press=again testId="again"
      text `${seen} ${added}`
"#;
        let plan = contract::compile(app).unwrap();
        let encoded = plan.encode();
        let shared = exact_core_engine::ExactApp::new(&plan);
        let mut engine = crate::core_engine(
            &encoded,
            1,
            Box::new(crate::tests::Measured),
            crate::DEFAULT_VIEWPORT,
        )
        .unwrap();
        engine.attach_app(shared.clone(), false, || {});
        let session = Session::prepared::<true>(engine).unwrap();
        let mut sibling_engine = crate::core_engine(
            &encoded,
            2,
            Box::new(crate::tests::Measured),
            crate::DEFAULT_VIEWPORT,
        )
        .unwrap();
        sibling_engine.attach_app(shared.clone(), true, || {});
        let mut sibling = Session::prepared::<true>(sibling_engine).unwrap();

        let (send, wakes) = channel::<()>();
        let context = Box::into_raw(Box::new(send)).cast();
        let worker = unsafe {
            let worker = exact_mac_calls_start(
                encoded.as_ptr(),
                encoded.len(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                context,
                notify,
                release,
            );
            assert!(!worker.is_null());
            let entries = [exact_library_app as abi::Entry];
            let libs = library::AppLibraries::linked(
                Box::leak(Box::new(entries)),
                "net.fetch http://127.0.0.1:9",
            );
            assert!(exact_app_libraries_install(worker, &libs));
            assert!(install_mock(
                worker,
                account_never,
                account_cancel,
                account_close_pool,
            ));
            worker
        };
        let mut window = Window {
            session,
            worker,
            wakes,
        };
        window.until("seen", &NUMBER(1.));
        crate::tests::pressed(&mut window.session, "again");
        window.until("seen", &NUMBER(2.));

        // Start an HTTP call that waits in flight, then fence the account from the sibling.
        crate::tests::pressed(&mut window.session, "start");
        window.pump();
        ACCOUNT_SEEN.until(0, 1);

        assert_eq!(
            sibling.engine().unwrap().engine.reset("/"),
            exact_engine_api::Verdict::Accepted
        );
        assert_eq!(shared.auth_epoch(), 1);
        window.pump();
        ACCOUNT_SEEN.until(1, 1);

        // The library closed and reopened fresh: `count` starts from 1 again, not 3.
        window.until("seen", &NUMBER(1.));
    }

    /// As `SEEN`, for the test that runs beside.
    static PANIC_SEEN: Seen = Seen::NONE;

    unsafe extern "C" fn never_panic(
        pool: *mut c_void,
        id: u64,
        _: *const u8,
        _: usize,
        _: u8,
        _: *const u8,
        _: usize,
        _: u64,
        _: i64,
        _: u8,
        _: *const u8,
        _: usize,
        _: u8,
        _: u64,
    ) {
        let pool = &*pool.cast::<MockPool>();
        pool.live.lock().unwrap().insert(id, true);
        PANIC_SEEN.see(0);
    }

    unsafe extern "C" fn cancel_after_panic(pool: *mut c_void, id: u64) {
        let pool = &*pool.cast::<MockPool>();
        if pool.live.lock().unwrap().remove(&id).is_some() {
            PANIC_SEEN.see(1);
        }
    }

    unsafe extern "C" fn close_pool_panic(pool: *mut c_void) {
        if !pool.is_null() {
            let pool = Box::from_raw(pool.cast::<MockPool>());
            let count = pool.live.lock().unwrap().len();
            for _ in 0..count {
                PANIC_SEEN.see(1);
            }
            (pool.release)(pool.ctx);
        }
    }

    #[test]
    fn a_panic_between_write_and_reply_gives_e_unknown_one_write_and_a_working_next_call() {
        let app = r#"component App:
  state crash = false
  state after = false
  resource added = add("http://127.0.0.1:9/notes") as shape string
  resource crashed = boom() when crash as shape string
  resource next = count(1) when after as shape number
  derive code = match failure(added) { case some(f) => f.code, case none => "" }
  action triggerCrash:
    crash = true
  action triggerNext:
    after = true
  view:
    column:
      button "Crash" press=triggerCrash testId="crash"
      button "Next" press=triggerNext testId="next"
      text `${code} ${next}`
"#;
        let mut window = Window::granted(app, "net.fetch http://127.0.0.1:9");
        // SAFETY: the callbacks live as long as the process.
        assert!(unsafe {
            install_mock(
                window.worker,
                never_panic,
                cancel_after_panic,
                close_pool_panic,
            )
        });
        window.pump();
        PANIC_SEEN.until(0, 1);
        crate::tests::pressed(&mut window.session, "crash");
        window.until("code", &exact_plan::Value::str("E_UNKNOWN"));
        PANIC_SEEN.until(1, 1);
        assert_eq!(PANIC_SEEN.0.lock().unwrap()[0], 1);
        crate::tests::pressed(&mut window.session, "next");
        window.until("next", &NUMBER(1.));
        assert_eq!(PANIC_SEEN.0.lock().unwrap()[0], 1);
    }

    fn decode_head(bytes: &[u8]) -> (String, String, Vec<(String, String)>) {
        let mut at = 0usize;
        let read_str = |at: &mut usize| {
            let n = u32::from_le_bytes(bytes[*at..*at + 4].try_into().unwrap()) as usize;
            *at += 4;
            let s = std::str::from_utf8(&bytes[*at..*at + n])
                .unwrap()
                .to_owned();
            *at += n;
            s
        };
        let url = read_str(&mut at);
        let method = read_str(&mut at);
        let count = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        at += 4;
        let mut headers = Vec::with_capacity(count);
        for _ in 0..count {
            headers.push((read_str(&mut at), read_str(&mut at)));
        }
        (url, method, headers)
    }

    fn encode_headers(pairs: &[(String, String)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&(pairs.len() as u32).to_le_bytes());
        for (k, v) in pairs {
            out.extend_from_slice(&(k.len() as u32).to_le_bytes());
            out.extend_from_slice(k.as_bytes());
            out.extend_from_slice(&(v.len() as u32).to_le_bytes());
            out.extend_from_slice(v.as_bytes());
        }
        out
    }

    unsafe extern "C" fn loopback_http(
        pool: *mut c_void,
        id: u64,
        head: *const u8,
        head_len: usize,
        _: u8,
        body: *const u8,
        body_len: usize,
        _: u64,
        _: i64,
        _: u8,
        _: *const u8,
        _: usize,
        _: u8,
        _: u64,
    ) {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::TcpStream;
        let (url, method, headers) = decode_head(std::slice::from_raw_parts(head, head_len));
        let body = if body.is_null() || body_len == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(body, body_len).to_vec()
        };
        let pool = &*pool.cast::<MockPool>();
        let ctx = pool.ctx as usize;
        let on_event = pool.on_event;
        std::thread::spawn(move || {
            let rest = url.strip_prefix("http://").unwrap();
            let (addr, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
            let path = if path.is_empty() { "/" } else { path };
            let mut stream = TcpStream::connect(addr).unwrap();
            let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\n");
            for (name, value) in &headers {
                req.push_str(&format!("{name}: {value}\r\n"));
            }
            req.push_str(&format!(
                "Content-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            ));
            stream.write_all(req.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();

            let mut reader = BufReader::new(stream);
            let mut status_line = String::new();
            reader.read_line(&mut status_line).unwrap();
            let status: u16 = status_line
                .split_whitespace()
                .nth(1)
                .unwrap()
                .parse()
                .unwrap();
            let mut pairs = Vec::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let line = line.trim_end_matches(['\r', '\n']);
                if line.is_empty() {
                    break;
                }
                if let Some((name, value)) = line.split_once(':') {
                    pairs.push((name.trim().to_owned(), value.trim().to_owned()));
                }
            }
            let encoded = encode_headers(&pairs);
            let mut reply_body = Vec::new();
            reader.read_to_end(&mut reply_body).unwrap();
            on_event(
                ctx as *mut c_void,
                id,
                EV_HEAD,
                status,
                encoded.as_ptr(),
                encoded.len(),
                0,
            );
            on_event(
                ctx as *mut c_void,
                id,
                EV_CHUNK,
                0,
                reply_body.as_ptr(),
                reply_body.len(),
                1,
            );
        });
    }

    #[test]
    fn a_source_sends_headers_over_loopback_and_reads_reply_headers() {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::{Ipv4Addr, TcpListener};

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(socket.try_clone().unwrap());
            let mut request_line = String::new();
            reader.read_line(&mut request_line).unwrap();
            assert!(
                request_line.starts_with("PUT /item HTTP/1.1"),
                "{request_line}"
            );
            let mut auth = None;
            let mut extra = None;
            let mut length = 0usize;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let line = line.trim_end_matches(['\r', '\n']);
                if line.is_empty() {
                    break;
                }
                let (name, value) = line.split_once(':').unwrap();
                let value = value.trim().to_owned();
                if name.eq_ignore_ascii_case("authorization") {
                    auth = Some(value);
                } else if name.eq_ignore_ascii_case("x-extra") {
                    extra = Some(value);
                } else if name.eq_ignore_ascii_case("content-length") {
                    length = value.parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            assert_eq!(auth.as_deref(), Some("Bearer secret"));
            assert_eq!(extra.as_deref(), Some("ok"));
            assert_eq!(body, b"payload");
            let reply = "HTTP/1.1 200 OK\r\nETag: \"rev-7\"\r\nX-Echo: ok\r\nContent-Length: 5\r\n\r\nsaved";
            socket.write_all(reply.as_bytes()).unwrap();
        });

        let app = format!(
            r#"component App:
  resource saved = put("http://127.0.0.1:{port}/item", "Authorization", "Bearer secret") as shape string
  view:
    text saved
"#
        );
        let grants = format!("net.fetch http://127.0.0.1:{port}");
        let mut window = Window::granted(&app, &grants);
        // SAFETY: the callbacks live as long as the process.
        assert!(unsafe { install_mock(window.worker, loopback_http, noop_cancel, close_pool) });
        window.until("saved", &exact_plan::Value::str("200|\"rev-7\"|saved"));
        server.join().unwrap();
    }

    static REFUSED_HITS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    unsafe extern "C" fn count_hits(
        pool: *mut c_void,
        id: u64,
        _: *const u8,
        _: usize,
        _: u8,
        _: *const u8,
        _: usize,
        _: u64,
        _: i64,
        _: u8,
        _: *const u8,
        _: usize,
        _: u8,
        _: u64,
    ) {
        REFUSED_HITS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let pool = &*pool.cast::<MockPool>();
        (pool.on_event)(pool.ctx, id, EV_FAILED, 0, b"unexpected".as_ptr(), 10, 0);
    }

    #[test]
    fn a_refused_header_fails_naming_it_and_sends_nothing() {
        REFUSED_HITS.store(0, std::sync::atomic::Ordering::SeqCst);
        let cases = [
            ("Host", "other.example", "host"),
            ("Content-Length", "7", "content-length"),
            ("Transfer-Encoding", "chunked", "transfer-encoding"),
            ("Bad Name", "v", "Bad Name"),
            ("X-Line", r"a\u000d\nb", "X-Line"),
        ];
        for (name, value, needle) in cases {
            let app = format!(
                r#"component App:
  resource saved = put("http://127.0.0.1:9/item", "{name}", "{value}") as shape string
  derive failed = match failure(saved) {{ case some(f) => `${{f.code}}:${{f.message}}`, case none => "" }}
  view:
    text failed
"#
            );
            let mut window = Window::granted(&app, "net.fetch http://127.0.0.1:9");
            // SAFETY: the callbacks live as long as the process.
            assert!(unsafe { install_mock(window.worker, count_hits, noop_cancel, close_pool) });
            loop {
                window.pump();
                if let Some(text) = window
                    .value("failed")
                    .and_then(|value| value.as_str().map(str::to_owned))
                {
                    if !text.is_empty() {
                        assert!(
                            text.starts_with("E_NETWORK:")
                                && text
                                    .to_ascii_lowercase()
                                    .contains(&needle.to_ascii_lowercase()),
                            "header {name:?} got {text:?}"
                        );
                        break;
                    }
                }
                window
                    .wakes
                    .recv_timeout(Duration::from_secs(10))
                    .expect("a failure");
            }
        }
        assert_eq!(REFUSED_HITS.load(std::sync::atomic::Ordering::SeqCst), 0);
    }
}

#[cfg(exact_app_streams)]
#[test]
fn apple_ordinary_pump_holds_latest_stream_until_frame_flush() {
    let app = r#"component App:
  resource live = latestStream() as shape number else empty()
  view:
    text `${live}`
"#;
    let mut window = Window::open(app);
    window.pump();
    let _ = window.wakes.recv_timeout(Duration::from_secs(2));
    std::thread::sleep(Duration::from_millis(30));
    // Ordinary wake pump MUST deliver StreamOpened, NOT flush latest-value samples.
    window.pump();
    assert_ne!(
        window.value("live"),
        Some(exact_plan::Value::Number(42.0)),
        "ordinary exact_mac_calls_pump must hold latest-value stream samples until the display frame"
    );
    assert!(unsafe { exact_mac_calls_has_pending_latest(window.worker) });
    // Display-frame flush delivers the coalesced newest sample once.
    assert!(unsafe { exact_mac_calls_pump_frame(window.worker, (&raw mut window.session).cast()) });
    assert_eq!(window.value("live"), Some(exact_plan::Value::Number(42.0)));
    assert!(!unsafe { exact_mac_calls_has_pending_latest(window.worker) });
}

#[test]
fn sibling_login_frees_the_compiled_queue() {
    use crate::tests::pressed;
    use exact_engine_api::Verdict::Accepted;

    let source = r#"routes nav:
  home "/"
  detail "/detail":
    when signedIn else redirect home
component App:
  state signedIn = true
  state step = 0
  state failures = 0
  state result = 0
  mutation saved as shape number queue then done
    on failed(e):
      failures = failures + 1
  action save:
    let next = step + 1
    step = next
    send saved = held(next)
  action done(value: number):
    result = value
  action signOut:
    nav = reset(nav, "/")
  view:
    column:
      button "Save" press=save testId="save"
      button "Reset" press=signOut testId="reset"
"#;
    let mut window = Window::open(source);
    let plan = contract::compile(source).unwrap();
    let mut other = Session::boot::<true>(
        &plan.encode(),
        2,
        180.,
        200.,
        17.,
        Box::new(crate::tests::Measured),
    )
    .unwrap();
    let app = exact_core_engine::ExactApp::new(plan);
    window
        .session
        .engine()
        .unwrap()
        .engine
        .attach_app(app.clone(), true, || {});
    other.engine().unwrap().engine.attach_app(app, false, || {});

    // held(1) never answers. Only the fence can release held(2).
    assert_eq!(pressed(&mut window.session, "save"), Accepted);
    window.pump();
    assert_eq!(pressed(&mut window.session, "save"), Accepted);
    assert_eq!(pressed(&mut other, "reset"), Accepted);
    window.pump();
    assert_eq!(window.value("failures"), Some(NUMBER(2.)));
    assert_eq!(pressed(&mut window.session, "save"), Accepted);
    window.until("result", &NUMBER(3.));
    assert_eq!(window.value("failures"), Some(NUMBER(2.)));
}
