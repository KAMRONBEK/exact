//! Integration test for the single unified windowless Apple compiled-code path
//! (`exact_library_background_run`) used by iOS `background_tasks`, `live_activities` `press`,
//! and macOS background tasks without an Ibex JavaScript engine (LLP 1266.003, LLP 1279).
#![cfg(all(exact_app_library, exact_app_background))]

use core::ffi::c_void;
use exact_app::__private::{Answer, Answering, App, RawTable as Table, Value};
use exact_app::Error;
#[cfg(exact_app_sockets)]
use exact_apple_session::library_services::bridge::ExactLibrarySocketsHooks;
#[cfg(exact_app_http)]
use exact_apple_session::library_services::bridge::{
    ExactLibraryHttpHooks, ExactLibraryTransferHooks,
};
use exact_apple_session::library_services::{
    bridge::ExactAppleFolders, exact_library_background_cancel_free,
    exact_library_background_cancel_new, exact_library_background_cancel_trigger,
    exact_library_background_run,
};
use exact_library_session::{abi, AppLibraries};
use std::cell::RefCell;
use std::io::Read;
use std::net::{TcpListener, TcpStream};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// A handler that never answers connects to the address in its first argument. The app holds the
/// connection, which ends when the app is dropped.
#[derive(Default)]
struct BgApp {
    watched: RefCell<Option<TcpStream>>,
}

impl BgApp {
    async fn hang(&self, address: &str) -> ! {
        *self.watched.borrow_mut() = Some(TcpStream::connect(address).unwrap());
        std::future::pending::<()>().await;
        unreachable!()
    }
}

impl App for BgApp {
    fn call(self: Rc<Self>, source: &str, args: Vec<Value>, _: Vec<Table>) -> Answering {
        let source = source.to_owned();
        Box::pin(async move {
            match (source.as_str(), &args[..]) {
                ("syncFeed", []) => Ok(Answer::Value(Value::Text("done".into()))),
                ("syncSleep", []) => {
                    exact_app::sleep(Duration::from_millis(20)).await;
                    Ok(Answer::Value(Value::Text("done".into())))
                }
                ("syncFile", []) => {
                    let dirs = exact_app::files::dirs().await?;
                    let body = std::fs::read_to_string(dirs.data.join("note.txt"))
                        .map_err(|e| Error::code("E_IO", e.to_string()))?;
                    Ok(Answer::Value(Value::Text(body)))
                }
                ("syncHang", [Value::Text(address)]) => self.hang(address).await,
                ("bumpActivity", [Value::Text(a), Value::Text(n), Value::Text(v)]) => {
                    Ok(Answer::Value(Value::Text(format!("{a}:{n}:{v}"))))
                }
                ("pressSleep", [Value::Text(a), Value::Text(n), Value::Text(v)]) => {
                    exact_app::sleep(Duration::from_millis(20)).await;
                    Ok(Answer::Value(Value::Text(format!("slept:{a}:{n}:{v}"))))
                }
                ("pressHang", [Value::Text(address), Value::Text(_), Value::Text(_)]) => {
                    self.hang(address).await
                }
                _ => Err(Error::code("E_UNKNOWN", source)),
            }
        })
    }
}

unsafe extern "C" fn bg_entry(_: *const abi::Platform) -> *const abi::Library {
    // The host keeps the library for as long as the process runs.
    Box::leak(Box::new(exact_app::__private::library::<BgApp>(
        exact_app::__private::exports(&[
            "syncFeed",
            "syncSleep",
            "syncFile",
            "syncHang",
            "bumpActivity",
            "pressSleep",
            "pressHang",
        ]),
        &[],
    )))
}

unsafe extern "C" fn capture_reply(ctx: *mut c_void, ptr: *const u8, len: usize) {
    let out = &mut *(ctx as *mut Vec<u8>);
    out.clear();
    if !ptr.is_null() && len > 0 {
        out.extend_from_slice(std::slice::from_raw_parts(ptr, len));
    }
}

#[test]
fn compiled_library_answers_background_task_and_live_activity_press_without_ibex() {
    let plan = contract::compile(
        r#"component App:
  mutation synced as shape string
  mutation bumped as shape string
  action sync:
    send synced = syncFeed()
  action bump:
    send bumped = bumpActivity("act-1", "done", "ok")
  view:
    column:
      button "Sync" press=sync
      button "Bump" press=bump
"#,
    )
    .unwrap()
    .encode();

    let entries: &'static [abi::Entry] = &[bg_entry as abi::Entry];
    let libraries = AppLibraries::linked(entries, "");

    // 1. Background refresh handler through unified `exact_library_background_run`.
    let empty_args = exact_plan::Value::list(Vec::new()).to_bytes();
    let mut reply = Vec::new();
    let rc = unsafe {
        exact_library_background_run(
            plan.as_ptr(),
            plan.len(),
            &libraries,
            b"syncFeed".as_ptr(),
            b"syncFeed".len(),
            empty_args.as_ptr(),
            empty_args.len(),
            5_000,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            (&mut reply as *mut Vec<u8>).cast(),
            Some(capture_reply),
        )
    };
    assert_eq!(rc, 0, "background refresh handler should succeed");
    assert_eq!(
        exact_plan::Value::from_bytes(&reply).unwrap(),
        exact_plan::Value::from("done")
    );

    // 2. Live Activity press handler with 3 string arguments.
    let press_args = exact_plan::Value::list(vec![
        exact_plan::Value::from("act-1"),
        exact_plan::Value::from("done"),
        exact_plan::Value::from("ok"),
    ])
    .to_bytes();
    reply.clear();
    let rc = unsafe {
        exact_library_background_run(
            plan.as_ptr(),
            plan.len(),
            &libraries,
            b"bumpActivity".as_ptr(),
            b"bumpActivity".len(),
            press_args.as_ptr(),
            press_args.len(),
            5_000,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            (&mut reply as *mut Vec<u8>).cast(),
            Some(capture_reply),
        )
    };
    assert_eq!(rc, 0, "live activity press handler should succeed");
    assert_eq!(
        exact_plan::Value::from_bytes(&reply).unwrap(),
        exact_plan::Value::from("act-1:done:ok")
    );

    // 3. Handler not exported by compiled app code returns 2 so mixed hosts can fall back.
    reply.clear();
    let rc = unsafe {
        exact_library_background_run(
            plan.as_ptr(),
            plan.len(),
            &libraries,
            b"tsOnlyHandler".as_ptr(),
            b"tsOnlyHandler".len(),
            std::ptr::null(),
            0,
            5_000,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            (&mut reply as *mut Vec<u8>).cast(),
            Some(capture_reply),
        )
    };
    assert_eq!(rc, 2, "non-compiled handler must return 2 for fallback");
    assert!(reply.is_empty());

    // 4. Timers (20 ms sleep) on both background_tasks and press handlers when enabled.
    #[cfg(exact_app_timers)]
    {
        for (handler, args, want) in [
            ("syncSleep", empty_args.as_slice(), "done"),
            ("pressSleep", press_args.as_slice(), "slept:act-1:done:ok"),
        ] {
            let t0 = Instant::now();
            reply.clear();
            let rc = unsafe {
                exact_library_background_run(
                    plan.as_ptr(),
                    plan.len(),
                    &libraries,
                    handler.as_ptr(),
                    handler.len(),
                    args.as_ptr(),
                    args.len(),
                    5_000,
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    (&mut reply as *mut Vec<u8>).cast(),
                    Some(capture_reply),
                )
            };
            assert_eq!(rc, 0, "{handler} sleep must succeed");
            assert!(
                t0.elapsed() >= Duration::from_millis(15),
                "{handler} must actually sleep"
            );
            assert_eq!(
                exact_plan::Value::from_bytes(&reply).unwrap(),
                exact_plan::Value::from(want)
            );
        }
    }

    // 5. Files through `ExactAppleFolders` when enabled.
    #[cfg(exact_app_files)]
    {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let caches = dir.path().join("caches");
        let temp = dir.path().join("temp");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(&caches).unwrap();
        std::fs::create_dir_all(&temp).unwrap();
        std::fs::write(data.join("note.txt"), "from-apple-folder").unwrap();
        let d = data.to_string_lossy().into_owned();
        let c = caches.to_string_lossy().into_owned();
        let t = temp.to_string_lossy().into_owned();
        let folders = ExactAppleFolders {
            data: d.as_ptr(),
            data_len: d.len(),
            caches: c.as_ptr(),
            caches_len: c.len(),
            temp: t.as_ptr(),
            temp_len: t.len(),
            shared: std::ptr::null(),
            shared_len: 0,
            assets: std::ptr::null(),
            assets_len: 0,
        };
        reply.clear();
        let rc = unsafe {
            exact_library_background_run(
                plan.as_ptr(),
                plan.len(),
                &libraries,
                b"syncFile".as_ptr(),
                b"syncFile".len(),
                empty_args.as_ptr(),
                empty_args.len(),
                5_000,
                std::ptr::null_mut(),
                &folders,
                std::ptr::null(),
                0,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                (&mut reply as *mut Vec<u8>).cast(),
                Some(capture_reply),
            )
        };
        assert_eq!(
            rc, 0,
            "file read in headless background handler must succeed"
        );
        assert_eq!(
            exact_plan::Value::from_bytes(&reply).unwrap(),
            exact_plan::Value::from("from-apple-folder")
        );
    }

    // 6. A handler that never answers stops at its budget and at an expiration. Each stop drops
    // the app, which ends its connection.
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap().to_string();
    let listed = |words: &[&str]| {
        let words = words.iter().map(|word| exact_plan::Value::from(*word));
        exact_plan::Value::list(words.collect()).to_bytes()
    };
    for (handler, args) in [
        ("syncHang", listed(&[&address])),
        ("pressHang", listed(&[&address, "done", "ok"])),
    ] {
        for expires in [false, true] {
            let cancel = exact_library_background_cancel_new();
            let shared = cancel as usize;
            let connections = server.try_clone().unwrap();
            let watcher = std::thread::spawn(move || {
                let (stream, _) = connections.accept().unwrap();
                if expires {
                    unsafe { exact_library_background_cancel_trigger(shared as *mut c_void) };
                }
                stream
            });
            let begun = Instant::now();
            reply.clear();
            let rc = unsafe {
                exact_library_background_run(
                    plan.as_ptr(),
                    plan.len(),
                    &libraries,
                    handler.as_ptr(),
                    handler.len(),
                    args.as_ptr(),
                    args.len(),
                    if expires { 10_000 } else { 1_000 },
                    if expires {
                        cancel
                    } else {
                        std::ptr::null_mut()
                    },
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    (&mut reply as *mut Vec<u8>).cast(),
                    Some(capture_reply),
                )
            };
            assert_eq!(rc, 1, "{handler} must fail, expires={expires}");
            assert!(
                begun.elapsed() < Duration::from_secs(5),
                "{handler} must stop promptly, expires={expires}"
            );
            let mut stream = watcher.join().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let ended = stream.read(&mut [0]);
            assert_eq!(ended.unwrap(), 0, "{handler} must release its app");
            unsafe { exact_library_background_cancel_free(cancel) };
        }
    }
}

#[cfg(exact_app_http)]
#[test]
fn compiled_live_activity_press_sends_granted_http_and_refuses_ungranted() {
    type OnEvent = unsafe extern "C" fn(*mut c_void, u64, u8, u16, *const u8, usize, u64);
    const HEAD: u8 = 1;
    const CHUNK: u8 = 2;
    type Release = unsafe extern "C" fn(*mut c_void);

    #[derive(Default)]
    struct HttpPressApp;

    impl App for HttpPressApp {
        fn call(self: Rc<Self>, source: &str, args: Vec<Value>, _: Vec<Table>) -> Answering {
            let source = source.to_owned();
            Box::pin(async move {
                match (source.as_str(), &args[..]) {
                    ("pressAct", [Value::Text(id), Value::Text(name), Value::Text(url)]) => {
                        let reply = exact_app::http::get(url).send().await?;
                        let body = String::from_utf8_lossy(&reply.body);
                        Ok(Answer::Value(Value::Text(format!("{id}:{name}:{body}"))))
                    }
                    _ => Err(Error::code("E_UNKNOWN", source)),
                }
            })
        }
    }

    unsafe extern "C" fn http_press_entry(_: *const abi::Platform) -> *const abi::Library {
        Box::leak(Box::new(exact_app::__private::library::<HttpPressApp>(
            exact_app::__private::exports(&["pressAct"]),
            &[],
        )))
    }

    struct StubPool {
        ctx: *mut c_void,
        deliver: OnEvent,
        done: Release,
    }
    unsafe extern "C" fn open_pool(
        ctx: *mut c_void,
        deliver: OnEvent,
        done: Release,
    ) -> *mut c_void {
        Box::into_raw(Box::new(StubPool { ctx, deliver, done })).cast()
    }
    unsafe extern "C" fn start_hop(
        pool: *mut c_void,
        id: u64,
        _head: *const u8,
        _head_len: usize,
        _body_kind: u8,
        _body: *const u8,
        _body_len: usize,
        _body_start: u64,
        _body_size: i64,
        _dest_kind: u8,
        _dest: *const u8,
        _dest_len: usize,
        _timeout_kind: u8,
        _timeout_ms: u64,
    ) {
        let p = &*(pool as *const StubPool);
        let body = b"ok-from-press";
        (p.deliver)(p.ctx, id, HEAD, 200, std::ptr::null(), 0, 0);
        (p.deliver)(p.ctx, id, CHUNK, 0, body.as_ptr(), body.len(), 1);
    }
    unsafe extern "C" fn read_next(_pool: *mut c_void, _id: u64) {}
    unsafe extern "C" fn push_body(
        _pool: *mut c_void,
        _id: u64,
        _bytes: *const u8,
        _len: usize,
        _eof: bool,
    ) {
    }
    unsafe extern "C" fn cancel_hop(_pool: *mut c_void, _id: u64) {}
    unsafe extern "C" fn close_pool(pool: *mut c_void) {
        let p = Box::from_raw(pool as *mut StubPool);
        (p.done)(p.ctx);
    }

    let plan = contract::compile(
        r#"component App:
  resource r = pressAct("act-1", "done", "https://api.example.test/ping") as shape string else empty()
  view:
    text r
"#,
    )
    .unwrap()
    .encode();
    let entries: &'static [abi::Entry] = &[http_press_entry as abi::Entry];
    let libraries = AppLibraries::linked(entries, "net.fetch https://api.example.test");
    let http_hooks = ExactLibraryHttpHooks {
        open: open_pool,
        start: start_hop,
        read_next,
        push_body,
        cancel: cancel_hop,
        close: close_pool,
    };

    // 1. Granted origin succeeds in a Live Activity press handler.
    let allowed_args = exact_plan::Value::list(vec![
        exact_plan::Value::from("act-1"),
        exact_plan::Value::from("done"),
        exact_plan::Value::from("https://api.example.test/ping"),
    ])
    .to_bytes();
    let mut reply = Vec::new();
    let rc = unsafe {
        exact_library_background_run(
            plan.as_ptr(),
            plan.len(),
            &libraries,
            b"pressAct".as_ptr(),
            b"pressAct".len(),
            allowed_args.as_ptr(),
            allowed_args.len(),
            5_000,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            (&http_hooks as *const ExactLibraryHttpHooks).cast(),
            std::ptr::null(),
            std::ptr::null(),
            (&mut reply as *mut Vec<u8>).cast(),
            Some(capture_reply),
        )
    };
    assert_eq!(
        rc, 0,
        "granted HTTP request in compiled Live Activity press must succeed"
    );
    assert_eq!(
        exact_plan::Value::from_bytes(&reply).unwrap(),
        exact_plan::Value::from("act-1:done:ok-from-press")
    );

    // 2. Ungranted origin is refused by net.fetch grants.
    let denied_args = exact_plan::Value::list(vec![
        exact_plan::Value::from("act-1"),
        exact_plan::Value::from("done"),
        exact_plan::Value::from("https://denied.example.test/ping"),
    ])
    .to_bytes();
    reply.clear();
    let rc = unsafe {
        exact_library_background_run(
            plan.as_ptr(),
            plan.len(),
            &libraries,
            b"pressAct".as_ptr(),
            b"pressAct".len(),
            denied_args.as_ptr(),
            denied_args.len(),
            5_000,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            (&http_hooks as *const ExactLibraryHttpHooks).cast(),
            std::ptr::null(),
            std::ptr::null(),
            (&mut reply as *mut Vec<u8>).cast(),
            Some(capture_reply),
        )
    };
    assert_eq!(
        rc, 1,
        "ungranted HTTP origin in compiled Live Activity press must be refused"
    );
}

#[cfg(all(exact_app_http, exact_app_sockets))]
#[test]
fn windowless_background_run_supports_file_root_transfers_and_websockets_with_seeded_faults() {
    type OnHttpEvent = unsafe extern "C" fn(*mut c_void, u64, u8, u16, *const u8, usize, u64);
    type OnTransferUpdate = unsafe extern "C" fn(*mut c_void, *const u8, usize);
    type TransferOut = unsafe extern "C" fn(*mut c_void, bool, *const u8, usize);
    type OnWsEvent =
        unsafe extern "C" fn(*mut c_void, u64, u8, u64, u16, *const u8, usize, *const u8, usize);
    type Release = unsafe extern "C" fn(*mut c_void);

    const HTTP_HEAD: u8 = 1;
    const HTTP_FILE_DONE: u8 = 4;
    const HTTP_FAILED: u8 = 5;
    const DEST_FILE: u8 = 1;

    const WS_OPENED: u8 = 1;
    const WS_MESSAGE: u8 = 2;
    const WS_SENT: u8 = 3;
    const WS_CLOSED: u8 = 4;
    const WS_TEXT: u64 = 1;

    #[derive(Default)]
    struct NetBgApp;

    impl App for NetBgApp {
        fn call(self: Rc<Self>, source: &str, _args: Vec<Value>, _: Vec<Table>) -> Answering {
            let source = source.to_owned();
            Box::pin(async move {
                match source.as_str() {
                    "saveFile" => {
                        let saved = exact_app::http::get("https://api.example.test/file")
                            .save_to_file("saved/bg.txt")
                            .await?;
                        Ok(Answer::Value(Value::Text(format!(
                            "saved:{}",
                            saved.bytes_written
                        ))))
                    }
                    "bgTransfer" => {
                        let info = exact_app::http::background_download(
                            "https://api.example.test/archive.bin",
                            "archive.bin",
                        )
                        .id("bg-winless")
                        .start()
                        .await?;
                        let list = exact_app::http::background_transfers().await?;
                        let found = exact_app::http::background_transfer("bg-winless")
                            .await?
                            .ok_or_else(|| Error::code("E_MISSING", "missing bg-winless"))?;
                        Ok(Answer::Value(Value::Text(format!(
                            "{}:{}:{}",
                            info.id,
                            list.len(),
                            found.file_path
                        ))))
                    }
                    "bgSocket" => {
                        let sock = exact_app::socket::connect("wss://chat.example.test/live")
                            .protocol("chat.v1")
                            .await?;
                        let proto = sock.protocol().to_owned();
                        sock.send_text("hi-bg").await?;
                        let msg = match sock.recv().await? {
                            Some(exact_app::socket::Message::Text(t)) => t,
                            other => {
                                return Err(Error::code("E_MSG", format!("unexpected: {other:?}")))
                            }
                        };
                        let closed = sock.close(4001, "done").await?;
                        Ok(Answer::Value(Value::Text(format!(
                            "{proto}:{msg}:{}:{}",
                            closed.code, closed.reason
                        ))))
                    }
                    "bgSocketDenied" => {
                        let _ = exact_app::socket::connect("wss://evil.example.test/nope").await?;
                        Ok(Answer::Value(Value::Text("unexpected".into())))
                    }
                    _ => Err(Error::code("E_UNKNOWN", source)),
                }
            })
        }
    }

    unsafe extern "C" fn net_bg_entry(_: *const abi::Platform) -> *const abi::Library {
        Box::leak(Box::new(exact_app::__private::library::<NetBgApp>(
            exact_app::__private::exports(&[
                "saveFile",
                "bgTransfer",
                "bgSocket",
                "bgSocketDenied",
            ]),
            &[],
        )))
    }

    // HTTP stub pool writing DEST_FILE only when resolved to an absolute path.
    struct HttpPool {
        ctx: *mut c_void,
        deliver: OnHttpEvent,
        done: Release,
    }
    unsafe extern "C" fn open_http(
        ctx: *mut c_void,
        deliver: OnHttpEvent,
        done: Release,
    ) -> *mut c_void {
        Box::into_raw(Box::new(HttpPool { ctx, deliver, done })).cast()
    }
    unsafe extern "C" fn start_http(
        pool: *mut c_void,
        id: u64,
        _head: *const u8,
        _head_len: usize,
        _body_kind: u8,
        _body: *const u8,
        _body_len: usize,
        _body_start: u64,
        _body_size: i64,
        dest_kind: u8,
        dest: *const u8,
        dest_len: usize,
        _timeout_kind: u8,
        _timeout_ms: u64,
    ) {
        let p = &*(pool as *const HttpPool);
        if dest_kind != DEST_FILE || dest.is_null() || dest_len == 0 {
            let msg = b"expected DEST_FILE";
            (p.deliver)(p.ctx, id, HTTP_FAILED, 0, msg.as_ptr(), msg.len(), 0);
            return;
        }
        let path_str = String::from_utf8_lossy(std::slice::from_raw_parts(dest, dest_len));
        let path = std::path::Path::new(path_str.as_ref());
        if !path.is_absolute() {
            let msg = b"relative path without file_root";
            (p.deliver)(p.ctx, id, HTTP_FAILED, 0, msg.as_ptr(), msg.len(), 0);
            return;
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let payload = b"saved-body";
        if std::fs::write(path, payload).is_err() {
            let msg = b"write failed";
            (p.deliver)(p.ctx, id, HTTP_FAILED, 0, msg.as_ptr(), msg.len(), 0);
            return;
        }
        (p.deliver)(p.ctx, id, HTTP_HEAD, 200, std::ptr::null(), 0, 0);
        (p.deliver)(
            p.ctx,
            id,
            HTTP_FILE_DONE,
            0,
            std::ptr::null(),
            0,
            payload.len() as u64,
        );
    }
    unsafe extern "C" fn read_next_http(_: *mut c_void, _: u64) {}
    unsafe extern "C" fn push_body_http(_: *mut c_void, _: u64, _: *const u8, _: usize, _: bool) {}
    unsafe extern "C" fn cancel_http(_: *mut c_void, _: u64) {}
    unsafe extern "C" fn close_http(pool: *mut c_void) {
        let p = Box::from_raw(pool as *mut HttpPool);
        (p.done)(p.ctx);
    }

    // Background transfer stub storing started records in memory and verifying `store_dir`.
    struct TransferMgr {
        ctx: *mut c_void,
        release: Release,
        store_dir: String,
        records: std::sync::Mutex<Vec<serde_json::Value>>,
    }
    unsafe extern "C" fn open_transfers(
        _id: *const u8,
        _id_len: usize,
        dir: *const u8,
        dir_len: usize,
        ctx: *mut c_void,
        _on_update: OnTransferUpdate,
        release: Release,
    ) -> *mut c_void {
        let store_dir = if dir.is_null() || dir_len == 0 {
            String::new()
        } else {
            String::from_utf8_lossy(std::slice::from_raw_parts(dir, dir_len)).into_owned()
        };
        Box::into_raw(Box::new(TransferMgr {
            ctx,
            release,
            store_dir,
            records: std::sync::Mutex::default(),
        }))
        .cast()
    }
    fn read_wire_str(buf: &[u8], at: &mut usize) -> String {
        let n = u32::from_le_bytes(buf[*at..*at + 4].try_into().unwrap()) as usize;
        *at += 4;
        let s = String::from_utf8_lossy(&buf[*at..*at + n]).into_owned();
        *at += n;
        s
    }
    unsafe extern "C" fn start_transfer(
        mgr: *mut c_void,
        spec: *const u8,
        spec_len: usize,
        out_ctx: *mut c_void,
        out_cb: TransferOut,
    ) {
        let m = &*(mgr as *const TransferMgr);
        if !m.store_dir.ends_with("exact-transfers") {
            let msg = b"missing exact-transfers store dir";
            out_cb(out_ctx, false, msg.as_ptr(), msg.len());
            return;
        }
        let buf = std::slice::from_raw_parts(spec, spec_len);
        let mut at = 0;
        let id = read_wire_str(buf, &mut at);
        let direction = read_wire_str(buf, &mut at);
        let _method = read_wire_str(buf, &mut at);
        let url = read_wire_str(buf, &mut at);
        let file_path = read_wire_str(buf, &mut at);
        let rec = serde_json::json!({
            "id": id,
            "direction": direction,
            "url": url,
            "filePath": file_path,
            "state": "completed",
            "bytesDone": 42,
            "bytesTotal": 42,
            "status": 200,
            "responseHeaders": [],
        });
        m.records.lock().unwrap().push(rec.clone());
        let bytes = serde_json::to_vec(&rec).unwrap();
        out_cb(out_ctx, true, bytes.as_ptr(), bytes.len());
    }
    unsafe extern "C" fn list_transfers(
        mgr: *mut c_void,
        out_ctx: *mut c_void,
        out_cb: TransferOut,
    ) {
        let m = &*(mgr as *const TransferMgr);
        let bytes = serde_json::to_vec(&*m.records.lock().unwrap()).unwrap();
        out_cb(out_ctx, true, bytes.as_ptr(), bytes.len());
    }
    unsafe extern "C" fn status_transfer(
        mgr: *mut c_void,
        id: *const u8,
        id_len: usize,
        out_ctx: *mut c_void,
        out_cb: TransferOut,
    ) {
        let m = &*(mgr as *const TransferMgr);
        let want = String::from_utf8_lossy(std::slice::from_raw_parts(id, id_len));
        let found = m
            .records
            .lock()
            .unwrap()
            .iter()
            .find(|r| r["id"].as_str() == Some(want.as_ref()))
            .cloned();
        match found {
            Some(rec) => {
                let bytes = serde_json::to_vec(&rec).unwrap();
                out_cb(out_ctx, true, bytes.as_ptr(), bytes.len());
            }
            None => out_cb(out_ctx, true, std::ptr::null(), 0),
        }
    }
    unsafe extern "C" fn cancel_transfer(_: *mut c_void, _: *const u8, _: usize) -> bool {
        true
    }
    unsafe extern "C" fn forget_transfer(_: *mut c_void, _: *const u8, _: usize) -> bool {
        true
    }
    unsafe extern "C" fn close_transfers(mgr: *mut c_void) {
        let m = Box::from_raw(mgr as *mut TransferMgr);
        (m.release)(m.ctx);
    }

    // WebSocket stub pool echoing text messages back once read credits arrive.
    struct WsPool {
        ctx: *mut c_void,
        on_event: OnWsEvent,
        release: Release,
        queued: std::sync::Mutex<std::collections::BTreeMap<u64, Vec<u8>>>,
    }
    unsafe extern "C" fn open_ws(
        ctx: *mut c_void,
        on_event: OnWsEvent,
        release: Release,
    ) -> *mut c_void {
        Box::into_raw(Box::new(WsPool {
            ctx,
            on_event,
            release,
            queued: std::sync::Mutex::default(),
        }))
        .cast()
    }
    unsafe extern "C" fn connect_ws(pool: *mut c_void, id: u64, _spec: *const u8, _len: usize) {
        let p = &*(pool as *const WsPool);
        let proto = b"chat.v1";
        (p.on_event)(
            p.ctx,
            id,
            WS_OPENED,
            0,
            0,
            proto.as_ptr(),
            proto.len(),
            std::ptr::null(),
            0,
        );
    }
    unsafe extern "C" fn send_ws(
        pool: *mut c_void,
        id: u64,
        seq: u64,
        _kind: u8,
        payload: *const u8,
        len: usize,
    ) {
        let p = &*(pool as *const WsPool);
        let msg = if payload.is_null() || len == 0 {
            Vec::new()
        } else {
            let mut v = b"echo:".to_vec();
            v.extend_from_slice(std::slice::from_raw_parts(payload, len));
            v
        };
        p.queued.lock().unwrap().insert(id, msg);
        (p.on_event)(
            p.ctx,
            id,
            WS_SENT,
            seq,
            1,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
        );
    }
    unsafe extern "C" fn read_ws(pool: *mut c_void, id: u64, _credits: u32) {
        let p = &*(pool as *const WsPool);
        if let Some(msg) = p.queued.lock().unwrap().remove(&id) {
            (p.on_event)(
                p.ctx,
                id,
                WS_MESSAGE,
                WS_TEXT,
                0,
                msg.as_ptr(),
                msg.len(),
                std::ptr::null(),
                0,
            );
        }
    }
    unsafe extern "C" fn close_ws_socket(
        pool: *mut c_void,
        id: u64,
        code: u16,
        reason: *const u8,
        reason_len: usize,
    ) {
        let p = &*(pool as *const WsPool);
        (p.on_event)(
            p.ctx,
            id,
            WS_CLOSED,
            1,
            code,
            reason,
            reason_len,
            std::ptr::null(),
            0,
        );
    }
    unsafe extern "C" fn drop_ws_socket(_: *mut c_void, _: u64) {}
    unsafe extern "C" fn close_ws_pool(pool: *mut c_void) {
        let p = Box::from_raw(pool as *mut WsPool);
        (p.release)(p.ctx);
    }

    let plan = contract::compile(
        r#"component App:
  resource a = saveFile() as shape string else empty()
  resource b = bgTransfer() as shape string else empty()
  resource c = bgSocket() as shape string else empty()
  view:
    column:
      text a
      text b
      text c
"#,
    )
    .unwrap()
    .encode();

    let entries: &'static [abi::Entry] = &[net_bg_entry as abi::Entry];
    let libraries = AppLibraries::linked(
        entries,
        "net.fetch https://api.example.test\nnet.websocket wss://chat.example.test",
    );
    let http_hooks = ExactLibraryHttpHooks {
        open: open_http,
        start: start_http,
        read_next: read_next_http,
        push_body: push_body_http,
        cancel: cancel_http,
        close: close_http,
    };
    let transfer_hooks = ExactLibraryTransferHooks {
        open: open_transfers,
        start: start_transfer,
        list: list_transfers,
        status: status_transfer,
        cancel: cancel_transfer,
        forget: forget_transfer,
        close: close_transfers,
    };
    let sockets_hooks = ExactLibrarySocketsHooks {
        open: open_ws,
        connect: connect_ws,
        send: send_ws,
        read: read_ws,
        close_socket: close_ws_socket,
        drop_socket: drop_ws_socket,
        close_pool: close_ws_pool,
    };

    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let caches = dir.path().join("caches");
    let temp = dir.path().join("temp");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&caches).unwrap();
    std::fs::create_dir_all(&temp).unwrap();
    let d = data.to_string_lossy().into_owned();
    let c = caches.to_string_lossy().into_owned();
    let t = temp.to_string_lossy().into_owned();
    let folders = ExactAppleFolders {
        data: d.as_ptr(),
        data_len: d.len(),
        caches: c.as_ptr(),
        caches_len: c.len(),
        temp: t.as_ptr(),
        temp_len: t.len(),
        shared: std::ptr::null(),
        shared_len: 0,
        assets: std::ptr::null(),
        assets_len: 0,
    };
    let empty_args = exact_plan::Value::list(Vec::new()).to_bytes();

    let run_one = |libs: &AppLibraries,
                   source: &str,
                   use_folders: bool,
                   use_transfers: bool,
                   use_sockets: bool|
     -> (i32, Vec<u8>) {
        let mut reply = Vec::new();
        let rc = unsafe {
            exact_library_background_run(
                plan.as_ptr(),
                plan.len(),
                libs,
                source.as_ptr(),
                source.len(),
                empty_args.as_ptr(),
                empty_args.len(),
                5_000,
                std::ptr::null_mut(),
                if use_folders {
                    &folders
                } else {
                    std::ptr::null()
                },
                std::ptr::null(),
                0,
                (&http_hooks as *const ExactLibraryHttpHooks).cast(),
                if use_transfers {
                    (&transfer_hooks as *const ExactLibraryTransferHooks).cast()
                } else {
                    std::ptr::null()
                },
                if use_sockets {
                    (&sockets_hooks as *const ExactLibrarySocketsHooks).cast()
                } else {
                    std::ptr::null()
                },
                (&mut reply as *mut Vec<u8>).cast(),
                Some(capture_reply),
            )
        };
        (rc, reply)
    };

    // 1. Relative save_to_file resolves into folders.data/private and writes on disk.
    let (rc, reply) = run_one(&libraries, "saveFile", true, true, true);
    assert_eq!(rc, 0, "windowless save_to_file must succeed");
    assert_eq!(
        exact_plan::Value::from_bytes(&reply).unwrap(),
        exact_plan::Value::from("saved:10")
    );
    assert_eq!(
        std::fs::read_to_string(data.join("private/saved/bg.txt")).unwrap(),
        "saved-body"
    );

    // 2. Background transfer starts, lists, and resolves under folders.data/private.
    let (rc, reply) = run_one(&libraries, "bgTransfer", true, true, true);
    assert_eq!(rc, 0, "windowless background transfer must succeed");
    let expected_path = data
        .join("private/archive.bin")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        exact_plan::Value::from_bytes(&reply).unwrap(),
        exact_plan::Value::from(format!("bg-winless:1:{expected_path}"))
    );

    // 3. Granted WebSocket connects, sends, receives, and closes cleanly.
    let (rc, reply) = run_one(&libraries, "bgSocket", true, true, true);
    assert_eq!(rc, 0, "windowless WebSocket must succeed");
    assert_eq!(
        exact_plan::Value::from_bytes(&reply).unwrap(),
        exact_plan::Value::from("chat.v1:echo:hi-bg:4001:done")
    );

    // 4. Ungranted WebSocket origin is refused.
    let (rc, _) = run_one(&libraries, "bgSocketDenied", true, true, true);
    assert_eq!(rc, 1, "ungranted WebSocket origin must be refused");

    // 5. W1 seeded failures: omitting folders (file_root), transfer_hooks, or sockets_hooks fails.
    let (rc, _) = run_one(&libraries, "saveFile", false, true, true);
    assert_eq!(
        rc, 1,
        "seeded missing file_root must fail relative save_to_file"
    );
    let (rc, _) = run_one(&libraries, "bgTransfer", true, false, true);
    assert_eq!(
        rc, 1,
        "seeded missing transfer_hooks must fail background_download"
    );
    let (rc, _) = run_one(&libraries, "bgSocket", true, true, false);
    assert_eq!(
        rc, 1,
        "seeded missing sockets_hooks must fail WebSocket connect"
    );
    let no_ws_grants = AppLibraries::linked(entries, "net.fetch https://api.example.test");
    let (rc, _) = run_one(&no_ws_grants, "bgSocket", true, true, true);
    assert_eq!(
        rc, 1,
        "seeded missing net.websocket grant must fail WebSocket connect"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn swift_answers_background_refresh_and_activity_press() {
    use exact_plan::Value;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    let fixture = root.join("app-library/fixtures/activity");
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for file in ["app.swift", "app.contract", "app.json"] {
        std::fs::copy(fixture.join(file), app.join(file)).unwrap();
    }
    let plan = contract::compile_path(&app.join("app.contract")).unwrap();
    let plans = contract::app_code_plans(app, Some(&plan), None).unwrap();
    let built = exact_library_build::build_host_libraries(app, root, Some(&plans))
        .unwrap()
        .remove(0);
    // The linked entry may be opened again. Keep its image mapped for the process.
    let entry = unsafe {
        let image = libloading::Library::new(built.library).unwrap();
        let entry = *image
            .get::<abi::Entry>(built.language.entry_symbol().as_bytes())
            .unwrap();
        std::mem::forget(image);
        entry
    };
    let libraries = AppLibraries::linked(Box::leak(Box::new([entry])), "");
    let plan = plan.encode();
    for (source, args, expected) in [
        ("refreshScore", vec![], true),
        ("answer", vec!["game", "add", "3"], true),
        ("answer", vec!["game", "add", "4"], false),
    ] {
        let args = Value::list(args.into_iter().map(Value::from).collect()).to_bytes();
        let mut reply = Vec::new();
        let rc = unsafe {
            exact_library_background_run(
                plan.as_ptr(),
                plan.len(),
                &libraries,
                source.as_ptr(),
                source.len(),
                args.as_ptr(),
                args.len(),
                5_000,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                (&mut reply as *mut Vec<u8>).cast(),
                Some(capture_reply),
            )
        };
        assert_eq!(rc, 0, "{source}");
        assert_eq!(
            Value::from_bytes(&reply).unwrap(),
            Value::Bool(expected),
            "{source}"
        );
    }
}
