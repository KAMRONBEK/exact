//! Shared desktop Step 5c session tests (`app.rs` and `app.c`, LLP 1279 step 5c) verifying
//! device packages (concurrent calls, event streams, unsubscribe, refusals), main-thread
//! platform handles (`GtkWindow` on Linux, `HWND` on Windows), streams to a screen
//! (`latest-value`, `every-value`, zero-copy `Table` & `Bytes`), and `refresh` / `refresh_all`.
//! Included by both `host/linux/tests/app_code.rs` and `host/windows/tests/app_code.rs`.

use crate::exact_linux::{
    app_code::{
        abi, AppCode, DesktopPackageHost, DesktopPlatformMainHook, PackageCallRequest,
        PackageEvent, PackageReply, PackageSubscribeRequest, PendingMainClosure, Replies,
        ServiceError, ServiceReply, Token,
    },
    Calls, Host, Http,
};
use exact_library_build::{build_shared, Host as BuildHost};
use exact_plan::Value;
use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

const STEP5C_CONTRACT: &str = r#"type Price = { amount: number, currency: string }
type Row = { id: number, label: string }

component App:
  state active = false
  resource pkgSummary = checkPackages() as shape string else empty()
  resource platSummary = checkPlatform() as shape string else empty()
  resource counter = readCount() as shape string else empty()
  resource latest = prices() when active as shape Price
  resource every = ticks() when active as shape number
  resource rows = tableStream() when active as shape Row[] else empty()
  resource raw = bytesStream() when active as shape string else empty()
  derive lastLabel = match rows.at(-1) { case some(r) => r.label, case none => "" }
  mutation bumpOneOut as shape string
  mutation bumpAllOut as shape string
  action startStreams:
    active = true
  action doBumpOne:
    send bumpOneOut = bumpOne()
  action doBumpAll:
    send bumpAllOut = bumpAll()
  view:
    column:
      text pkgSummary testId="pkg"
      text platSummary testId="plat"
      text counter testId="counter"
      text `${latest.amount}:${latest.currency}` testId="latest"
      text `${every}` testId="every"
      text `${rows.length}:${lastLabel}` testId="rows"
      text raw testId="raw"
      button "Start" press=startStreams testId="start"
      button "BumpOne" press=doBumpOne testId="bump-one"
      button "BumpAll" press=doBumpAll testId="bump-all"
"#;

const STEP5C_APP_RS: &str = r#"use exact_app::{
    join, packages, platform, refresh, refresh_all, Bytes, Error, EveryStream, State,
    Stream, Table, TableBuilder,
};
use exact_types::{Price, Row};
use std::time::Duration;

#[derive(Default)]
struct Step5cDesktop {
    count: State<u64>,
}

exact_app::export!(
    Step5cDesktop:
    checkPackages,
    checkPlatform,
    readCount,
    bumpOne,
    bumpAll,
    prices,
    ticks,
    tableStream,
    bytesStream
);

impl Step5cDesktop {
    async fn check_packages(&self) -> Result<String, Error> {
        let a = exact_packages::clipboard::write_html(
            exact_packages::clipboard::WriteHtmlOptions {
                html: "<b>hi</b>".into(),
                text: Some("hi".into()),
            },
        );
        let b = exact_packages::clipboard::write_url(
            exact_packages::clipboard::WriteUrlOptions {
                title: Some("Exact".into()),
                url: "https://exact.example".into(),
            },
        );
        let (ra, rb) = join!(a, b);
        let html_res = ra?;
        rb?;
        let denied = packages::call(
            "{scope}/clipboard",
            "deniedOp",
            exact_app::__private::Value::List(vec![]),
            vec![],
        )
        .await
        .unwrap_err();
        let mut sub = exact_packages::clipboard::clipboard_kinds();
        let ev1 = sub
            .next()
            .await
            .transpose()?
            .ok_or_else(|| Error::code("E_EOF", "ev1"))?;
        drop(sub);
        Ok(format!(
            "{html_res}:text={}:url={}:{}",
            ev1.text, ev1.url, denied.code
        ))
    }

    async fn check_platform(&self) -> Result<String, Error> {
        let caller = std::thread::current().id();
        let (on_ui, kind, ptr) = platform::main_thread(move |p| {
            let addr = if cfg!(windows) {
                p.windows_hwnd().map(|h| h.as_ptr() as usize).unwrap_or(0)
            } else {
                p.linux_gtk_window().map(|h| h.as_ptr() as usize).unwrap_or(0)
            };
            (std::thread::current().id() != caller, format!("{:?}", p.kind()), addr)
        })
        .await?;
        Ok(format!("ui={on_ui}:kind={kind}:ptr={ptr:#x}"))
    }

    async fn read_count(&self) -> Result<String, Error> {
        let n = self.count.get() + 1;
        self.count.set(n);
        Ok(format!("count:{n}"))
    }

    async fn bump_one(&self) -> Result<String, Error> {
        refresh("readCount");
        refresh("notOwnedByUs");
        Ok("one".into())
    }

    async fn bump_all(&self) -> Result<String, Error> {
        refresh_all();
        Ok("all".into())
    }

    async fn prices(&self, out: Stream<Price>) -> Result<(), Error> {
        out.send(Price { amount: 10.0, currency: "USD".into() }).await?;
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(5));
            let _ = out.push(Price { amount: 30.0, currency: "USD".into() });
            out.close();
        });
        Ok(())
    }

    async fn ticks(&self, out: EveryStream<f64>) -> Result<(), Error> {
        for n in 1..=5 {
            out.send(n as f64).await?;
        }
        out.close();
        Ok(())
    }

    async fn table_stream(&self, out: Stream<Table<Row>>) -> Result<(), Error> {
        let mut b1 = TableBuilder::<Row>::new();
        b1.push(&Row { id: 1.0, label: "alpha".into() });
        out.send(b1.finish()).await?;
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(5));
            let mut b2 = TableBuilder::<Row>::new();
            b2.push(&Row { id: 1.0, label: "alpha".into() });
            b2.push(&Row { id: 2.0, label: "beta".into() });
            let _ = out.push(b2.finish());
            out.close();
        });
        Ok(())
    }

    async fn bytes_stream(&self, out: Stream<Bytes>) -> Result<(), Error> {
        out.send(Bytes::from(&b"first"[..])).await?;
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(5));
            let _ = out.push(Bytes::from(&b"desktop-bytes-ok"[..]));
            out.close();
        });
        Ok(())
    }
}
"#;

const STEP5C_APP_C: &str = r#"#include "exact_types.h"
#include "exact_packages.h"

typedef struct {
    uint64_t count;
} Step5cC;

typedef struct {
    int done;
    int refs;
    bool finished;
    char html_res[32];
    bool text_ok;
    bool ev_text;
    bool ev_url;
    bool ev_seen;
    char err_code[32];
    uint64_t sub_id;
} PkgCtx;

static void pkg_release(PkgCtx *c) {
    if (!c) return;
    if (--c->refs == 0) free(c);
}

static void pkg_maybe_finish(exact_call *call, PkgCtx *c) {
    if (c->finished || c->done < 4) return;
    c->finished = true;
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_cstr(&out, c->html_res);
    exact_buf_cstr(&out, ":text=");
    exact_buf_cstr(&out, (c->text_ok && c->ev_text) ? "true" : "false");
    exact_buf_cstr(&out, ":url=");
    exact_buf_cstr(&out, c->ev_url ? "true" : "false");
    exact_buf_push(&out, ':');
    exact_buf_cstr(&out, c->err_code);
    exact_answer_checkPackages(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}

static void copy_cstr(char *dst, size_t cap, exact_str s) {
    size_t n = s.len < (cap - 1u) ? s.len : (cap - 1u);
    memcpy(dst, s.data, n);
    dst[n] = '\0';
}

static void on_html(exact_call *call, const exact_pkg_reply *rep, void *ud) {
    PkgCtx *c = (PkgCtx *)ud;
    if (rep->ok) {
        exact_val_r r = { rep->value.data, rep->value.length, 0 };
        exact_str s = { NULL, 0 };
        if (exact_val_r_str(&r, &s)) {
            copy_cstr(c->html_res, sizeof(c->html_res), s);
        }
    }
    c->done++;
    pkg_maybe_finish(call, c);
    pkg_release(c);
}

static void on_text(exact_call *call, const exact_pkg_reply *rep, void *ud) {
    PkgCtx *c = (PkgCtx *)ud;
    c->text_ok = rep->ok;
    c->done++;
    pkg_maybe_finish(call, c);
    pkg_release(c);
}

static void on_denied(exact_call *call, const exact_pkg_reply *rep, void *ud) {
    PkgCtx *c = (PkgCtx *)ud;
    copy_cstr(c->err_code, sizeof(c->err_code), rep->code);
    c->done++;
    pkg_maybe_finish(call, c);
    pkg_release(c);
}

static void on_ev(exact_call *call, int event_kind, const exact_pkg_reply *ev, void *ud) {
    PkgCtx *c = (PkgCtx *)ud;
    if (event_kind == EXACT_PKG_EVENT_ITEM && ev->ok && !c->ev_seen) {
        exact_val_r r = { ev->value.data, ev->value.length, 0 };
        uint32_t cnt = 0;
        bool html = false, image = false, text = false, url = false;
        if (exact_val_r_record(&r, &cnt) && cnt == 4u
            && exact_val_r_bool(&r, &html) && exact_val_r_bool(&r, &image)
            && exact_val_r_bool(&r, &text) && exact_val_r_bool(&r, &url)) {
            c->ev_text = text;
            c->ev_url = url;
        }
        c->ev_seen = true;
        c->done++;
        c->refs++;
        exact_package_unsubscribe(call->rt, c->sub_id);
        pkg_maybe_finish(call, c);
        pkg_release(c);
    }
}

static void on_drop_pkg(void *ud) { pkg_release((PkgCtx *)ud); }

static void checkPackages(Step5cC *app, exact_call *call) {
    (void)app;
    PkgCtx *c = (PkgCtx *)calloc(1, sizeof(PkgCtx));
    c->refs = 4;
    uint8_t empty[5] = { EXACT_LIST, 0, 0, 0, 0 };
    exact_pkg_clipboard_write_html(call, empty, sizeof(empty), NULL, 0, on_html, on_drop_pkg, c);
    exact_pkg_clipboard_write_url(call, empty, sizeof(empty), NULL, 0, on_text, on_drop_pkg, c);
    exact_package_call(call, "{scope}/clipboard", "deniedOp", empty, sizeof(empty), NULL, 0, on_denied, on_drop_pkg, c);
    c->sub_id = exact_pkg_clipboard_clipboard_kinds(call, NULL, 0, NULL, 0, on_ev, on_drop_pkg, c);
}

typedef struct {
    volatile int64_t refs;
    uint32_t kind;
    uintptr_t ptr;
} PlatCtx;

static void plat_release(PlatCtx *p) {
    if (!p) return;
    if (exact_ref_dec_(&p->refs) == 0) free(p);
}

static void on_main_run(void *ud, const exact_platform_handles *h) {
    PlatCtx *p = (PlatCtx *)ud;
    if (h) {
        p->kind = h->platform_kind;
#ifdef _WIN32
        p->ptr = (uintptr_t)h->windows_hwnd;
#else
        p->ptr = (uintptr_t)h->linux_gtk_window;
#endif
    }
    plat_release(p);
}

static void on_main_drop(void *ud) { plat_release((PlatCtx *)ud); }

static void on_main_done(exact_call *call, const exact_svc_reply *rep, void *ud) {
    PlatCtx *p = (PlatCtx *)ud;
    if (!rep->ok) {
        exact_fail(call, "E_PLATFORM", "platform main_thread failed");
    } else {
        const char *k = (p->kind == EXACT_PLATFORM_WINDOWS) ? "Windows" : "Linux";
        exact_buf out;
        exact_buf_init(&out);
        exact_buf_cstr(&out, "ui=true:kind=");
        exact_buf_cstr(&out, k);
        exact_buf_cstr(&out, ":ptr=0x");
        char hex[32];
        static const char digits[] = "0123456789abcdef";
        uintptr_t v = p->ptr;
        int n = 0;
        if (v == 0) {
            hex[n++] = '0';
        } else {
            char tmp[32];
            int t = 0;
            while (v > 0 && t < 31) {
                tmp[t++] = digits[v & 0xfu];
                v >>= 4;
            }
            while (t > 0) hex[n++] = tmp[--t];
        }
        exact_buf_append(&out, hex, (size_t)n);
        exact_answer_checkPlatform(call, exact_buf_as_str(&out));
        exact_buf_free(&out);
    }
    plat_release(p);
}

static void checkPlatform(Step5cC *app, exact_call *call) {
    (void)app;
    PlatCtx *p = (PlatCtx *)calloc(1, sizeof(PlatCtx));
    p->refs = 2;
    exact_platform_main_thread(
        call, on_main_run, on_main_drop, p, on_main_done, on_main_drop, p);
}

static void readCount(Step5cC *app, exact_call *call) {
    app->count++;
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_cstr(&out, "count:");
    exact_buf_fmt_u64(&out, app->count);
    exact_answer_readCount(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}

static void bumpOne(Step5cC *app, exact_call *call) {
    (void)app;
    const char *names[2] = { "readCount", "notOwnedByUs" };
    exact_refresh_many(call->rt, names, 2u);
    exact_answer_bumpOne(call, exact_str_lit("one"));
}

static void bumpAll(Step5cC *app, exact_call *call) {
    (void)app;
    exact_refresh_all(call->rt);
    exact_answer_bumpAll(call, exact_str_lit("all"));
}

static void emit_price(exact_call *call, double amt, const char *ccy) {
    exact_buf b;
    exact_buf_init(&b);
    exact_val_w_record(&b, 2u);
    exact_val_w_f64(&b, amt);
    exact_val_w_cstr(&b, ccy);
    exact_stream_emit(call, b.data, b.len);
    exact_buf_free(&b);
}

static void prices(Step5cC *app, exact_call *call) {
    (void)app;
    exact_stream_open(call, EXACT_STREAM_LATEST, 1u);
    emit_price(call, 10.0, "USD");
    emit_price(call, 30.0, "USD");
    exact_stream_end(call);
}

static void ticks(Step5cC *app, exact_call *call) {
    (void)app;
    exact_stream_open(call, EXACT_STREAM_EVERY, 16u);
    for (int i = 1; i <= 5; i++) {
        exact_buf b;
        exact_buf_init(&b);
        exact_val_w_f64(&b, (double)i);
        exact_stream_emit(call, b.data, b.len);
        exact_buf_free(&b);
    }
    exact_stream_end(call);
}

static void tableStream(Step5cC *app, exact_call *call) {
    (void)app;
    exact_stream_open(call, EXACT_STREAM_LATEST, 1u);
    RowBuilder b1;
    RowBuilder_init(&b1, 1u);
    Row r1 = { 1.0, exact_str_lit("alpha") };
    RowBuilder_push(&b1, &r1);
    RowTable t1 = RowBuilder_finish(&b1);
    exact_stream_emit_table(call, t1.ref);
    RowTable_release(&t1);

    RowBuilder b2;
    RowBuilder_init(&b2, 2u);
    Row r2 = { 2.0, exact_str_lit("beta") };
    RowBuilder_push(&b2, &r1);
    RowBuilder_push(&b2, &r2);
    RowTable t2 = RowBuilder_finish(&b2);
    exact_stream_emit_table(call, t2.ref);
    RowTable_release(&t2);
    exact_stream_end(call);
}

static void bytesStream(Step5cC *app, exact_call *call) {
    (void)app;
    exact_stream_open(call, EXACT_STREAM_LATEST, 1u);
    exact_stream_emit_bytes(call, (const uint8_t *)"first", 5u);
    const char *msg = "desktop-bytes-ok";
    exact_stream_emit_bytes(call, (const uint8_t *)msg, strlen(msg));
    exact_stream_end(call);
}

EXACT_EXPORT(Step5cC, checkPackages, checkPlatform, readCount, bumpOne, bumpAll, prices, ticks, tableStream, bytesStream);
"#;

/// Mock desktop package host proving concurrent dispatch, live event streaming, unsubscribe,
/// and refusal propagation through `AppCode::set_package_host`.
struct MockDesktopPackages {
    held: Mutex<Vec<(Token, String, Replies)>>,
    unsubscribed: Arc<AtomicBool>,
    os_name: &'static str,
    batch: usize,
}

impl MockDesktopPackages {
    fn new(os_name: &'static str, unsubscribed: Arc<AtomicBool>, batch: usize) -> Self {
        Self {
            held: Mutex::new(Vec::new()),
            unsubscribed,
            os_name,
            batch,
        }
    }

    fn html_reply_bytes(&self) -> Vec<u8> {
        let s = format!("{}-html", self.os_name);
        Value::str(&s).to_bytes()
    }

    fn clipboard_kinds_bytes() -> Vec<u8> {
        // ClipboardKinds fields alphabetically: html, image, text, url.
        Value::record(vec![
            Value::Bool(false),
            Value::Bool(false),
            Value::Bool(true),
            Value::Bool(false),
        ])
        .to_bytes()
    }
}

impl DesktopPackageHost for MockDesktopPackages {
    fn call(&self, token: Token, req: PackageCallRequest, replies: &Replies) {
        if req.operation == "deniedOp" {
            replies.give_service(
                token,
                ServiceReply::Package(Err(ServiceError::new("E_DENIED", "denied"))),
            );
            return;
        }
        let mut held = self.held.lock().unwrap();
        held.push((token, req.operation, replies.clone()));
        if held.len() == self.batch {
            let pair: Vec<_> = held.drain(..).collect();
            drop(held);
            for (tok, op, rep) in pair {
                let bytes = if op == "writeHtml" {
                    self.html_reply_bytes()
                } else {
                    Value::Unit.to_bytes()
                };
                rep.give_service(
                    tok,
                    ServiceReply::Package(Ok(PackageReply {
                        value: bytes,
                        views: Vec::new(),
                    })),
                );
            }
        }
    }

    fn stop(&self, _: Token) {}

    fn subscribe(
        &self,
        opening: u64,
        sub_id: u64,
        _req: PackageSubscribeRequest,
        replies: &Replies,
    ) {
        replies.push_package_event(
            opening,
            PackageEvent {
                sub_id,
                kind: abi::pkg_event::ITEM,
                payload: Self::clipboard_kinds_bytes(),
                views: Vec::new(),
                error: None,
            },
        );
    }

    fn unsubscribe(&self, _opening: u64, _sub_id: u64) {
        self.unsubscribed.store(true, Ordering::Release);
    }

    fn close_opening(&self, _: u64) {}
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .canonicalize()
        .unwrap()
}

fn wait_until<C: Calls, H: Http>(
    host: &mut Host<C, H>,
    wakes: &mpsc::Receiver<()>,
    what: &str,
    mut done: impl FnMut(&Host<C, H>) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        host.settle().unwrap();
        let _ = host.flush_latest_streams();
        host.frame().unwrap();
        if done(host) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}: pkg={:?} plat={:?} counter={:?} latest={:?} every={:?} rows={:?} raw={:?}",
            host.text("pkg"),
            host.text("plat"),
            host.text("counter"),
            host.text("latest"),
            host.text("every"),
            host.text("rows"),
            host.text("raw"),
        );
        let _ = wakes.recv_timeout(Duration::from_millis(40));
    }
}

fn press<C: Calls, H: Http>(host: &mut Host<C, H>, id: &str) {
    let node = host
        .find(id)
        .unwrap_or_else(|| panic!("missing testId {id}"));
    host.press(node).unwrap();
    host.settle().unwrap();
    host.frame().unwrap();
}

pub fn run_step5c_desktop_session(build_host: BuildHost, contract_target: &'static str) {
    let work_root = tempfile::tempdir().unwrap();
    let expected_kind = if matches!(build_host, BuildHost::Windows) {
        "Windows"
    } else {
        "Linux"
    };
    let expected_ptr = 0x5c5cusize;

    const PKG_SCOPE: &str = "@exact";
    let clipboard_pkg = format!("{PKG_SCOPE}/clipboard");
    for (lang, file, src) in [
        ("rust", "app.rs", STEP5C_APP_RS),
        ("c", "app.c", STEP5C_APP_C),
    ] {
        let app_dir = tempfile::tempdir().unwrap();
        let app = app_dir.path();
        let manifest = serde_json::json!({
            "app": { "id": format!("dev.exact.step5c.{lang}"), "name": format!("Step5c-{lang}") },
            "packages": [&clipboard_pkg],
            "grants": ["clipboard.write"]
        });
        std::fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        std::fs::write(app.join("app.contract"), STEP5C_CONTRACT).unwrap();
        std::fs::write(app.join(file), src.replace("{scope}", PKG_SCOPE)).unwrap();

        let compiled = contract::CompileSession::new()
            .compile_path_ported_for_target(&app.join("app.contract"), contract_target)
            .unwrap();
        let contract::PortCompiled::Ordinary(plan, _) = compiled else {
            panic!("expected ordinary plan for {lang}");
        };
        let plans = contract::app_code_plans(app, Some(&plan), Some(contract_target)).unwrap();
        let lib_path = work_root.path().join(format!(
            "step5c_{lang}{}",
            if cfg!(windows) { ".dll" } else { ".so" }
        ));
        build_shared(
            app,
            &workspace_root(),
            &work_root.path().join(format!("build-{lang}")),
            build_host,
            exact_toolchain_api::TARGET,
            &manifest,
            Some(&plans),
            false,
            &lib_path,
        )
        .unwrap_or_else(|e| panic!("{lang} step5c build_shared failed: {e}"));

        let app_code = AppCode::open_file(
            &lib_path,
            None,
            &plan,
            false,
            crate::exact_linux::app_code::AppIdentity::new(&plan.app_id, false),
        )
        .unwrap_or_else(|e| panic!("{lang} open_file failed: {e}"));

        // Attach a dedicated simulated UI thread providing the OS window handle.
        let (ui_tx, ui_rx) = mpsc::channel::<PendingMainClosure>();
        let ui_thread = thread::spawn(move || {
            while let Ok(job) = ui_rx.recv() {
                if cfg!(windows) {
                    job.run_windows(expected_ptr as *mut c_void);
                } else {
                    let mut h = abi::PlatformHandles::empty(abi::platform_kind::LINUX);
                    h.linux_gtk_window = expected_ptr as *mut c_void;
                    job.run(&h);
                }
            }
        });
        let ui_tx_arc = Arc::new(Mutex::new(ui_tx));
        let hook: DesktopPlatformMainHook = Arc::new(move |closure, done| {
            let _ = ui_tx_arc
                .lock()
                .unwrap()
                .send(PendingMainClosure::new(closure, done));
        });
        app_code.attach_platform_main(hook);

        let unsubscribed = Arc::new(AtomicBool::new(false));
        app_code.set_package_host(Arc::new(MockDesktopPackages::new(
            contract_target,
            unsubscribed.clone(),
            2,
        )));

        let (tx, rx) = mpsc::channel();
        let mut host = Host::boot(plan, "/", app_code, (), (800, 600)).unwrap();
        host.wake_with(Box::new(move || {
            let _ = tx.send(());
        }));

        let want_pkg = format!("{contract_target}-html:text=true:url=false:E_DENIED");
        let want_plat = format!("ui=true:kind={expected_kind}:ptr={expected_ptr:#x}");
        wait_until(
            &mut host,
            &rx,
            &format!("{lang} boot packages+platform+counter"),
            |h| {
                h.text("pkg").as_deref() == Some(want_pkg.as_str())
                    && h.text("plat").as_deref() == Some(want_plat.as_str())
                    && h.text("counter").as_deref() == Some("count:1")
            },
        );
        assert!(
            unsubscribed.load(Ordering::Acquire),
            "{lang}: package unsubscribe was not delivered on drop"
        );

        // Refresh one owned source (ignoring foreign source), then refresh_all().
        press(&mut host, "bump-one");
        wait_until(&mut host, &rx, &format!("{lang} refresh one"), |h| {
            h.text("counter").as_deref() == Some("count:2")
        });
        press(&mut host, "bump-all");
        wait_until(&mut host, &rx, &format!("{lang} refresh all"), |h| {
            h.text("counter").as_deref() == Some("count:3")
        });

        // Streams: latest-value, every-value, Table, and base64-encoded Bytes.
        press(&mut host, "start");
        wait_until(&mut host, &rx, &format!("{lang} streams"), |h| {
            h.text("latest").as_deref() == Some("30:USD")
                && h.text("every").as_deref() == Some("5")
                && h.text("rows").as_deref() == Some("2:beta")
                && h.text("raw").as_deref() == Some("ZGVza3RvcC1ieXRlcy1vaw==")
        });

        drop(host);
        let _ = ui_thread.join();
        eprintln!("desktop step5c OK: {contract_target}/{lang}");
    }
}

/// Verifies `app.ts` beside `app.rs` using services (`timers` + `files`) AND the clipboard
/// package through the single desktop opener (`AppCode::open_file`, A.1/A.2/C).
#[cfg(feature = "app-code-services")]
pub fn run_app_ts_and_package_with_services(build_host: BuildHost, contract_target: &'static str) {
    use crate::exact_linux::app_code::{AppIdentity, ScriptWithAppCode};
    use exact_js_ts_build::{calls, PublicEnv};

    let release = cfg!(not(debug_assertions));
    let (work_root, app_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let app = app_dir.path();
    let app_id = "dev.exact.combo.ts.pkg.svc";
    const PKG_SCOPE: &str = "@exact";
    let clipboard_pkg = format!("{PKG_SCOPE}/clipboard");
    let manifest = serde_json::json!({
        "app": { "id": app_id, "name": "TsPkgSvc" },
        "packages": [&clipboard_pkg],
        "grants": ["clipboard.write"]
    });
    std::fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    std::fs::write(
        app.join("app.contract"),
        "component App:\n  resource tsVal = tsGreeting() as shape string else empty()\n  resource rsVal = rsPkgAndSvc() as shape string else empty()\n  view:\n    column:\n      text tsVal testId=\"ts\"\n      text rsVal testId=\"rs\"\n",
    )
    .unwrap();
    std::fs::write(
        app.join("app.ts"),
        "export function tsGreeting(): string { return \"ts-beside-rs\"; }\n",
    )
    .unwrap();
    let rs_src = r#"use exact_app::{files, sleep, Error};
use std::time::Duration;

#[derive(Default)]
struct ComboApp;

exact_app::export!(ComboApp: rsPkgAndSvc);

impl ComboApp {
    async fn rs_pkg_and_svc(&self) -> Result<String, Error> {
        sleep(Duration::from_millis(5)).await;
        files::private::write("combo.txt", b"svc-files-ok").await?;
        let file = files::private::read_string("combo.txt")
            .await?
            .unwrap_or_default();
        let pkg = exact_packages::clipboard::write_html(
            exact_packages::clipboard::WriteHtmlOptions {
                html: "<b>hi</b>".into(),
                text: Some("hi".into()),
            },
        )
        .await?;
        Ok(format!("pkg={pkg}:file={file}"))
    }
}
"#;
    std::fs::write(app.join("app.rs"), rs_src).unwrap();

    let contract::PortCompiled::Ordinary(plan, map) = contract::CompileSession::new()
        .compile_path_ported_for_target(&app.join("app.contract"), contract_target)
        .unwrap()
    else {
        panic!("expected ordinary plan");
    };
    let plans = contract::app_code_plans(app, Some(&plan), Some(contract_target)).unwrap();
    let lib_path = work_root.path().join(format!(
        "combo_ts_pkg_svc{}",
        if cfg!(windows) { ".dll" } else { ".so" }
    ));
    build_shared(
        app,
        &workspace_root(),
        &work_root.path().join("build-combo"),
        build_host,
        exact_toolchain_api::TARGET,
        &manifest,
        Some(&plans),
        release,
        &lib_path,
    )
    .expect("build_shared combo app");

    let owned = vec!["rsPkgAndSvc".to_owned()];
    let decls = contract::typescript_exporting(&plan, None, &owned).unwrap();
    let env = PublicEnv::for_app(map.app_settings().unwrap(), map.api_bases().keys().cloned());
    let ibc = calls::compile(app, &decls, &["tsGreeting".to_owned()], release, &env)
        .expect("compile app.ts");

    let identity = AppIdentity::new(app_id, false);
    let expected_file =
        crate::exact_linux::app_code_services::app_data_dir(&identity).join("private/combo.txt");
    let _ = std::fs::remove_file(&expected_file);

    let app_code = AppCode::open_file(&lib_path, None, &plan, false, identity).unwrap();
    app_code.set_package_host(Arc::new(MockDesktopPackages::new(
        contract_target,
        Arc::new(AtomicBool::new(false)),
        1,
    )));
    let carrier = ScriptWithAppCode::open(app_code, plan.clone(), ibc, ()).unwrap();
    let (tx, rx) = mpsc::channel();
    let mut host = Host::boot(plan, "/", carrier, (), (800, 600)).unwrap();
    host.wake_with(Box::new(move || {
        let _ = tx.send(());
    }));
    let want_rs = format!("pkg={contract_target}-html:file=svc-files-ok");
    wait_until(&mut host, &rx, "app.ts + package + services combo", |h| {
        h.text("ts").as_deref() == Some("ts-beside-rs")
            && h.text("rs").as_deref() == Some(want_rs.as_str())
    });
    assert_eq!(std::fs::read(&expected_file).unwrap(), b"svc-files-ok");
    let _ = std::fs::remove_file(&expected_file);
    eprintln!("desktop app.ts + package + services OK: {contract_target} (release={release})");
}
