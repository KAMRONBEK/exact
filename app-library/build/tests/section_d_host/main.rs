//! End-to-end host behavioral verification for every Section D capability across C++20,
//! Zig 0.15.2, Laser S, and Blood 0.0.28 using the real Exact codegen (`Package`) and
//! `exact_library_carrier::Carrier` (LLP 1279 step 6d, second pass).
#![cfg(unix)]

use exact_library_abi as abi;
use exact_library_build::{host_target, ContractPlans, CrateType, Language, Package};
use exact_library_carrier::{
    BgReply, Carrier, ClockSample, FileChangeEvent, FileReply, HttpBodySpec, HttpStreamEvent,
    Library, LifeEvent, PackageReply, Replies, ReplyFailure, Request, SecretReply, ServiceOp,
    ServiceReply, Services, StreamEvent, StreamSample, Table, Token, TransferEventWire,
    TransferReply, WsEventWire,
};
use exact_plan::Value;
use std::{
    ffi::c_void,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{mpsc::channel, Arc, Mutex},
    time::Duration,
};

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/section_d_host")
}

fn build_plans() -> ContractPlans {
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let string = b.primitive(exact_plan::TypeKind::String);
    for name in [
        "probeLife",
        "probeFiles",
        "probeProgress",
        "probeTransfer",
        "probeWs",
        "probeSecretsBg",
        "probeStream",
        "probeRefresh",
        "probePlatform",
        "probeMainStop",
        "probeDropStop",
        "probeSendKind",
        "probePackage",
    ] {
        b.source(name, &[], string);
    }
    ContractPlans::from_plan(b.finish().unwrap())
}

fn build_lang_library(lang: Language) -> Library {
    let root = repo_root();
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    let work = dir.path().join("work");
    fs::create_dir_all(&app).unwrap();
    fs::create_dir_all(&work).unwrap();

    let (src_name, manifest) = match lang {
        Language::Cpp => (
            "app_cpp.cpp",
            r#"{"app":{"id":"dev.exact.secd.cpp","name":"SecDCpp"}}"#,
        ),
        Language::Zig => (
            "app_zig.zig",
            r#"{"app":{"id":"dev.exact.secd.zig","name":"SecDZig"}}"#,
        ),
        Language::Laser => (
            "app_laser.lsr",
            r#"{"app":{"id":"dev.exact.secd.lsr","name":"SecDLaser"},"code":{"laser":{"sources":["refresher_helper.c"]}}}"#,
        ),
        Language::Blood => (
            "app_blood.blood",
            r#"{"app":{"id":"dev.exact.secd.bld","name":"SecDBlood"},"code":{"blood":{"sources":["refresher_helper.c"]}}}"#,
        ),
        _ => unreachable!(),
    };
    fs::write(app.join("app.json"), manifest).unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  view:\n    text \"ok\"\n",
    )
    .unwrap();
    fs::copy(fixtures_dir().join(src_name), app.join(lang.file_name())).unwrap();
    if matches!(lang, Language::Laser | Language::Blood) {
        fs::copy(
            fixtures_dir().join("refresher_helper.c"),
            app.join("refresher_helper.c"),
        )
        .unwrap();
    }

    let plans = build_plans();
    let target = host_target();
    let built = Package {
        app: &app,
        root,
        work: &work,
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    }
    .build_lang(lang, false)
    .unwrap_or_else(|e| panic!("build {lang:?}: {e}"));

    let sym = format!("exact_library_{}\0", lang.id());
    let lib = unsafe { libloading::Library::new(&built.library) }
        .unwrap_or_else(|e| panic!("dlopen {}: {e}", built.library.display()));
    let entry: libloading::Symbol<
        unsafe extern "C" fn(*const abi::Platform) -> *const abi::Library,
    > = unsafe { lib.get(sym.as_bytes()) }.unwrap();
    let table = unsafe { entry(&abi::Platform::NONE) };
    std::mem::forget(lib);
    std::mem::forget(dir);
    unsafe { Library::new(table) }.unwrap()
}

#[derive(Default)]
struct Observed {
    watch_stopped: bool,
    picked_closed: bool,
    upload_len: Option<u64>,
    report_progress: bool,
    body_bytes: Vec<u8>,
    transfer_upload_method: String,
    transfer_upload_hdr: String,
    transfer_forgot: bool,
    ws_hdr: String,
    ws_protos: Vec<String>,
    ws_binary: Vec<u8>,
    ws_ping: Vec<u8>,
    ws_pong: Vec<u8>,
    secret_opts_checked: u32,
    bg_requested: bool,
    pkg_view_in: Vec<u8>,
    main_ran_on_other_thread: bool,
}

struct MockHost {
    replies: Replies,
    obs: Arc<Mutex<Observed>>,
    carrier_tid: std::thread::ThreadId,
    http_token: Option<Token>,
}

impl Services for MockHost {
    fn send(&mut self, token: Token, _: Request) {
        let (kind, reason) = (abi::net_error_kind::TIMEOUT, "too slow".to_owned());
        self.replies.give(token, Err(ReplyFailure { kind, reason }));
    }
    fn stop(&mut self, _: Token) {}
    fn close_opening(&mut self, _: u64) {}
    fn clock(&mut self) -> Option<ClockSample> {
        None
    }
    fn service(&mut self, op: ServiceOp) {
        match op {
            ServiceOp::TimerSet { delay, .. } if delay >= Duration::from_secs(3600) => {}
            ServiceOp::TimerSet {
                opening, timer_id, ..
            } => {
                let r = self.replies.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(2));
                    r.fire_timer(opening, timer_id);
                });
            }
            ServiceOp::TimerClear { .. } => {}
            ServiceOp::File { token, req } => match req.action {
                abi::file_action::WATCH_START => {
                    assert_eq!(req.arg, "docs");
                    let opening = token.opening();
                    self.replies.give_service(
                        token,
                        ServiceReply::File(Ok(FileReply {
                            data: None,
                            meta: Value::Number(77.0).to_bytes(),
                        })),
                    );
                    self.replies.push_file_changed(
                        opening,
                        FileChangeEvent {
                            watch_id: 77,
                            kind: abi::file_change::MODIFIED,
                            path: "notes/a.txt".into(),
                        },
                    );
                }
                abi::file_action::WATCH_STOP => {
                    self.obs.lock().unwrap().watch_stopped = true;
                }
                abi::file_action::PICK => {
                    let meta = Value::list(vec![Value::list(vec![
                        Value::str("tok-1"),
                        Value::str("pic.png"),
                        Value::Bool(false),
                        Value::Option(Some(Rc::new(Value::str("/p/pic.png")))),
                    ])])
                    .to_bytes();
                    self.replies.give_service(
                        token,
                        ServiceReply::File(Ok(FileReply { data: None, meta })),
                    );
                }
                abi::file_action::OPEN_PICKED => {
                    assert_eq!(req.arg, "tok-1");
                    let meta = Value::list(vec![
                        Value::Number(99.0),
                        Value::Option(Some(Rc::new(Value::str("/real/pic.png")))),
                        Value::Option(Some(Rc::new(Value::Number(7.0)))),
                    ])
                    .to_bytes();
                    self.replies.give_service(
                        token,
                        ServiceReply::File(Ok(FileReply { data: None, meta })),
                    );
                }
                abi::file_action::CLOSE_PICKED => {
                    self.obs.lock().unwrap().picked_closed = true;
                }
                abi::file_action::DIRS => {
                    let meta = Value::list(vec![
                        Value::str("/app/data"),
                        Value::str("/app/cache"),
                        Value::str("/app/tmp"),
                        Value::Option(None),
                        Value::Option(None),
                    ])
                    .to_bytes();
                    self.replies.give_service(
                        token,
                        ServiceReply::File(Ok(FileReply { data: None, meta })),
                    );
                }
                abi::file_action::ASSET => {
                    assert_eq!(req.arg, "hi.txt");
                    self.replies.give_service(
                        token,
                        ServiceReply::File(Ok(FileReply {
                            data: Some(Table::from_vec(b"asset-ok".to_vec())),
                            meta: Value::Unit.to_bytes(),
                        })),
                    );
                }
                other => panic!("unexpected file action {other}"),
            },
            ServiceOp::HttpOpen { token, req } => {
                {
                    let mut o = self.obs.lock().unwrap();
                    o.report_progress = req.report_progress;
                    if let HttpBodySpec::Stream { length } = req.body {
                        o.upload_len = length;
                    }
                }
                self.http_token = Some(token);
                self.replies
                    .push_http(token, HttpStreamEvent::BodyWant { max_bytes: 1024 });
            }
            ServiceOp::HttpBodyChunk { bytes, eof, .. } => {
                if let Some(t) = bytes {
                    self.obs
                        .lock()
                        .unwrap()
                        .body_bytes
                        .extend_from_slice(t.bytes());
                }
                if eof {
                    let tok = self.http_token.expect("http_token set by HttpOpen");
                    self.replies.push_http(
                        tok,
                        HttpStreamEvent::Progress {
                            upload: true,
                            bytes_done: 5,
                            bytes_total: Some(11),
                        },
                    );
                    self.replies.push_http(
                        tok,
                        HttpStreamEvent::Head {
                            status: 200,
                            headers: vec![],
                        },
                    );
                    self.replies.push_http(
                        tok,
                        HttpStreamEvent::Chunk {
                            bytes: Some(Table::from_vec(b"up-ok".to_vec())),
                            done: true,
                        },
                    );
                }
            }
            ServiceOp::HttpRead { .. } | ServiceOp::HttpCancel { .. } => {}
            ServiceOp::Transfer { token, req } => match req.action {
                abi::transfer_action::START_UPLOAD => {
                    let extra = Value::from_bytes(&req.extra).unwrap();
                    if let Value::List(items) = extra {
                        let mut o = self.obs.lock().unwrap();
                        o.transfer_upload_method = items[0].as_str().unwrap().to_owned();
                        if let Value::List(hdrs) = &items[2] {
                            for h in hdrs {
                                if let Value::List(kv) = h {
                                    if kv[0].as_str() == Some("X-Up") {
                                        o.transfer_upload_hdr = kv[1].as_str().unwrap().to_owned();
                                    }
                                }
                            }
                        }
                    }
                    let opening = token.opening();
                    let info = Value::list(vec![
                        Value::str("up-1"),
                        Value::str("upload"),
                        Value::str("https://api.test/bgup"),
                        Value::str("/tmp/in.bin"),
                        Value::str("running"),
                        Value::Number(4.0),
                        Value::Option(Some(Rc::new(Value::Number(10.0)))),
                        Value::Option(None),
                        Value::Option(None),
                        Value::list(vec![Value::list(vec![
                            Value::str("X-Info"),
                            Value::str("iv"),
                        ])]),
                        Value::Option(None),
                    ])
                    .to_bytes();
                    self.replies.give_service(
                        token,
                        ServiceReply::Transfer(Ok(TransferReply { value: info })),
                    );
                    // Event 1: missing status (MUST decode as None / has_status=false / 0, NEVER 200!)
                    self.replies.push_transfer_event(
                        Some(opening),
                        TransferEventWire {
                            transfer_id: "up-1".into(),
                            kind: abi::transfer_event::PROGRESS,
                            bytes_done: 6,
                            bytes_total: Some(10),
                            status: None,
                            error: None,
                            response_headers: vec![],
                            response_body_b64: None,
                        },
                    );
                    // Event 2: completed with status 201 + header + body_b64
                    self.replies.push_transfer_event(
                        Some(opening),
                        TransferEventWire {
                            transfer_id: "up-1".into(),
                            kind: abi::transfer_event::COMPLETED,
                            bytes_done: 10,
                            bytes_total: Some(10),
                            status: Some(201),
                            error: None,
                            response_headers: vec![("X-Srv".into(), "sv".into())],
                            response_body_b64: Some("b2s=".into()),
                        },
                    );
                }
                abi::transfer_action::FORGET => {
                    self.obs.lock().unwrap().transfer_forgot = true;
                    self.replies.give_service(
                        token,
                        ServiceReply::Transfer(Ok(TransferReply {
                            value: Value::Bool(true).to_bytes(),
                        })),
                    );
                }
                other => panic!("unexpected transfer action {other}"),
            },
            ServiceOp::WsConnect {
                opening,
                socket,
                req,
                ..
            } => {
                {
                    let mut o = self.obs.lock().unwrap();
                    o.ws_protos = req.protocols.clone();
                    for (k, v) in &req.headers {
                        if k.eq_ignore_ascii_case("x-ws") {
                            o.ws_hdr = v.clone();
                        }
                    }
                }
                self.replies.push_ws(
                    opening,
                    socket,
                    WsEventWire::Opened {
                        protocol: "chat.v2".into(),
                        headers: vec![("X-Server-Tag".into(), "srv-ok".into())],
                    },
                );
            }
            ServiceOp::WsSend {
                opening,
                socket,
                seq,
                kind,
                payload,
            } => {
                let bytes = payload.map(|t| t.bytes().to_vec()).unwrap_or_default();
                {
                    let mut o = self.obs.lock().unwrap();
                    match kind {
                        abi::ws_kind::BINARY => o.ws_binary = bytes,
                        abi::ws_kind::PING => o.ws_ping = bytes,
                        abi::ws_kind::PONG => o.ws_pong = bytes,
                        _ => {}
                    }
                }
                self.replies.push_ws(
                    opening,
                    socket,
                    WsEventWire::Sent {
                        seq,
                        ok: true,
                        reason: String::new(),
                    },
                );
                if kind == abi::ws_kind::PONG {
                    self.replies.push_ws(
                        opening,
                        socket,
                        WsEventWire::Closed {
                            code: 1000,
                            reason: "bye".into(),
                            clean: true,
                        },
                    );
                }
            }
            ServiceOp::WsRead { .. } | ServiceOp::WsClose { .. } => {}
            ServiceOp::Secret { token, req } => {
                assert_eq!(req.options.accessible, 2);
                assert_eq!(req.options.unlock, 1);
                assert_eq!(req.options.prompt.as_deref(), Some("auth-now"));
                assert_eq!(req.options.access_group.as_deref(), Some("grp.shared"));
                self.obs.lock().unwrap().secret_opts_checked += 1;
                let reply = if req.action == abi::secret_action::KEY_DECRYPT {
                    SecretReply {
                        data: Some(Table::from_vec(b"dec-ok".to_vec())),
                        meta: Value::Bool(true).to_bytes(),
                    }
                } else {
                    SecretReply {
                        data: None,
                        meta: Value::Bool(true).to_bytes(),
                    }
                };
                self.replies
                    .give_service(token, ServiceReply::Secret(Ok(reply)));
            }
            ServiceOp::Bg { token, req } => match req.action {
                abi::bg_action::REQUEST => {
                    assert_eq!(req.task_id, "sync-1");
                    self.obs.lock().unwrap().bg_requested = true;
                    self.replies.give_service(
                        token,
                        ServiceReply::Bg(Ok(BgReply {
                            value: Value::Unit.to_bytes(),
                        })),
                    );
                }
                abi::bg_action::AVAILABILITY => {
                    let v = Value::list(vec![Value::str("short"), Value::str("battery-saver")])
                        .to_bytes();
                    self.replies
                        .give_service(token, ServiceReply::Bg(Ok(BgReply { value: v })));
                }
                other => panic!("unexpected bg action {other}"),
            },
            ServiceOp::PlatformMain { token, closure } => {
                let r = self.replies.clone();
                let obs = self.obs.clone();
                let ctid = self.carrier_tid;
                std::thread::spawn(move || {
                    assert_ne!(std::thread::current().id(), ctid);
                    obs.lock().unwrap().main_ran_on_other_thread = true;
                    let h = abi::PlatformHandles {
                        size: std::mem::size_of::<abi::PlatformHandles>() as u32,
                        platform_kind: abi::platform_kind::MACOS as u32,
                        android_application: 0x101usize as *mut c_void,
                        android_activity: 0x102usize as *mut c_void,
                        java_vm: 0x103usize as *mut c_void,
                        class_loader: 0x104usize as *mut c_void,
                        ios_window_scene: 0x105usize as *mut c_void,
                        ios_window: 0x106usize as *mut c_void,
                        ios_view_controller: 0x107usize as *mut c_void,
                        macos_window: 0x108usize as *mut c_void,
                        windows_hwnd: 0x109usize as *mut c_void,
                        linux_gtk_window: 0x10ausize as *mut c_void,
                        watchos_application: 0x10busize as *mut c_void,
                        watchos_device: 0x10cusize as *mut c_void,
                    };
                    closure.run_with(&h);
                    r.give_service(token, ServiceReply::PlatformMain(Ok(())));
                });
            }
            ServiceOp::PackageCall { token, req } => {
                assert_eq!(req.package, "@test/raw");
                assert_eq!(req.operation, "echo");
                self.obs.lock().unwrap().pkg_view_in = req.views[0].bytes().to_vec();
                self.replies.give_service(
                    token,
                    ServiceReply::Package(Ok(PackageReply {
                        value: Value::str("@0").to_bytes(),
                        views: vec![Table::from_vec(b"bin-out".to_vec())],
                    })),
                );
            }
            other => panic!("unexpected service op {:?}", std::mem::discriminant(&other)),
        }
    }
}

fn ask_str(carrier: &Carrier, source: &str) -> String {
    let (tx, rx) = channel();
    carrier.ask(source, Value::list(vec![]).to_bytes(), vec![], move |res| {
        let _ = tx.send(res.map(|a| {
            Value::from_bytes(a.bytes())
                .unwrap()
                .as_str()
                .unwrap()
                .to_owned()
        }));
    });
    rx.recv_timeout(Duration::from_secs(10))
        .unwrap_or_else(|e| panic!("{source} timed out: {e}"))
        .unwrap_or_else(|e| panic!("{source} failed: {e:?}"))
}

fn run_all_section_d_probes(lang: Language) {
    let lib = build_lang_library(lang);
    let obs = Arc::new(Mutex::new(Observed::default()));
    let refreshes = Arc::new(Mutex::new(Vec::<Vec<String>>::new()));
    let obs_c = obs.clone();
    let ref_c = refreshes.clone();
    let (rep_tx, rep_rx) = channel();
    let carrier = Carrier::start_with_hooks(
        lib,
        move |replies| {
            let _ = rep_tx.send(replies.clone());
            MockHost {
                replies,
                obs: obs_c,
                carrier_tid: std::thread::current().id(),
                http_token: None,
            }
        },
        None,
        Some(Arc::new(move |names| {
            ref_c.lock().unwrap().push(names);
        })),
    );
    let _replies = rep_rx.recv().unwrap();

    // 1. Life events
    let (life_tx, life_rx) = channel();
    carrier.ask(
        "probeLife",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |res| {
            let _ = life_tx.send(
                Value::from_bytes(res.unwrap().bytes())
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_owned(),
            );
        },
    );
    std::thread::sleep(Duration::from_millis(20));
    carrier.push_life(LifeEvent {
        kind: abi::life_kind::BACKGROUND,
        task_id: 0,
    });
    carrier.push_life(LifeEvent {
        kind: abi::life_kind::MEMORY_WARNING,
        task_id: 0,
    });
    assert_eq!(
        life_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
        "life:bg:mem",
        "{lang:?} probeLife"
    );

    // 2. Files: watch + change + watchStop + pick + openPicked + closePicked + dirs + asset
    assert_eq!(
        ask_str(&carrier, "probeFiles"),
        "files:mod:notes/a.txt:tok-1:pic.png:99:/real/pic.png:7:/app/data:asset-ok",
        "{lang:?} probeFiles"
    );

    // 3. HTTP streaming body with explicit length + raw binary chunk + progress
    assert_eq!(
        ask_str(&carrier, "probeProgress"),
        "prog:up:5/11:200:up-ok",
        "{lang:?} probeProgress"
    );

    // 4. Background upload + custom method/headers + TransferInfo + TransferEvent (missing status != 200) + forget
    assert_eq!(
        ask_str(&carrier, "probeTransfer"),
        "xfer:up-1:upload:running:iv:nostatus=0:201:sv:b2s=:forgot",
        "{lang:?} probeTransfer"
    );

    // 5. WebSocket handshake headers + 2 protocols + opened headers + binary + ping/pong + clean close
    assert_eq!(
        ask_str(&carrier, "probeWs"),
        "ws:chat.v2:srv-ok:clean",
        "{lang:?} probeWs"
    );

    // 6. Secrets opts (write, delete, key_make, key_decrypt with prompt+access_group) + bg_request + bg_avail_reason
    assert_eq!(
        ask_str(&carrier, "probeSecretsBg"),
        "secbg:dec-ok:short:battery-saver",
        "{lang:?} probeSecretsBg"
    );

    // 7. Stream on_demand + raw binary emitBytes
    let (st_tx, st_rx) = channel::<Vec<u8>>();
    let (done_tx, done_rx) = channel::<()>();
    let call_id = carrier.ask_streaming(
        "probeStream",
        Value::list(vec![]).to_bytes(),
        vec![],
        |_| {},
        move |ev| match ev {
            StreamEvent::Sample(StreamSample::RawBytes(t)) => {
                let _ = st_tx.send(t.bytes().to_vec());
            }
            StreamEvent::Ended => {
                let _ = done_tx.send(());
            }
            _ => {}
        },
    );
    std::thread::sleep(Duration::from_millis(20));
    carrier.grant_stream_demand(call_id, 3);
    assert_eq!(
        st_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
        vec![0x01, 0x00, 0xff],
        "{lang:?} probeStream raw bytes"
    );
    done_rx.recv_timeout(Duration::from_secs(5)).unwrap();

    // 8. refresh_many on turn thread + Refresher refresh_many & wake from another OS thread
    assert_eq!(
        ask_str(&carrier, "probeRefresh"),
        "woken",
        "{lang:?} probeRefresh"
    );

    // A main-thread function that stops ends only its own request (Zig cannot catch a panic, so
    // it checks that `on_done` is not followed by `on_drop`)
    for _ in 0..2 {
        assert_eq!(
            ask_str(&carrier, "probeMainStop"),
            "main:stopped",
            "{lang:?} probeMainStop"
        );
    }

    // 9. platform main_thread on another OS thread with all 11 PlatformHandles fields
    assert_eq!(
        ask_str(&carrier, "probePlatform"),
        "plat:3152",
        "{lang:?} probePlatform"
    );

    assert_eq!(
        ask_str(&carrier, "probeSendKind"),
        "send:1:too slow",
        "{lang:?} probeSendKind"
    );

    // 10. Raw package call + resolve_bytes
    assert_eq!(
        ask_str(&carrier, "probePackage"),
        "pkg:bin-out",
        "{lang:?} probePackage"
    );

    // `on_drop` of this call stops while the library closes
    carrier.ask(
        "probeDropStop",
        Value::list(vec![]).to_bytes(),
        vec![],
        |_| {},
    );
    carrier.close();

    // Verify all host-side wire assertions!
    let o = obs.lock().unwrap();
    assert!(o.watch_stopped, "{lang:?}: watch_stop not sent");
    assert!(o.picked_closed, "{lang:?}: close_picked not sent");
    assert_eq!(o.upload_len, Some(11), "{lang:?}: stream_len != Some(11)");
    assert!(o.report_progress, "{lang:?}: report_progress not true");
    assert_eq!(
        o.body_bytes,
        vec![0x00, 0xff, 0xfe, 0x7f],
        "{lang:?}: raw binary http_body_chunk mismatch"
    );
    assert_eq!(o.transfer_upload_method, "POST", "{lang:?}: upload method");
    assert_eq!(o.transfer_upload_hdr, "tok", "{lang:?}: upload header");
    assert!(o.transfer_forgot, "{lang:?}: transfer_forget not sent");
    assert_eq!(o.ws_hdr, "h1", "{lang:?}: ws handshake header");
    assert_eq!(
        o.ws_protos,
        vec!["chat.v2".to_owned(), "chat.v1".to_owned()],
        "{lang:?}: ws multi-protocol"
    );
    assert_eq!(
        o.ws_binary,
        vec![0x00, 0xff, 0xfe, 0x7f],
        "{lang:?}: ws_send_binary raw bytes"
    );
    assert_eq!(o.ws_ping, b"p1", "{lang:?}: ws ping");
    assert_eq!(o.ws_pong, b"p2", "{lang:?}: ws pong");
    assert_eq!(
        o.secret_opts_checked, 4,
        "{lang:?}: all 4 secret opts ops checked"
    );
    assert!(o.bg_requested, "{lang:?}: bg_request not sent");
    assert_eq!(o.pkg_view_in, b"bin-in", "{lang:?}: pkg view in");
    assert!(
        o.main_ran_on_other_thread,
        "{lang:?}: platform main ran on separate thread"
    );

    let refs = refreshes.lock().unwrap();
    let flat: Vec<String> = refs.iter().flatten().cloned().collect();
    for want in ["probeLife", "probeFiles", "probeWs", "probePackage"] {
        assert!(
            flat.iter().any(|s| s == want),
            "{lang:?}: missing refreshed source `{want}` in {refs:?}"
        );
    }
}

#[test]
fn cpp_section_d_host_behaviors() {
    run_all_section_d_probes(Language::Cpp);
}

#[test]
fn zig_section_d_host_behaviors() {
    if exact_library_build::test_compiler(Language::Zig) {
        run_all_section_d_probes(Language::Zig);
    }
}

#[test]
fn laser_section_d_host_behaviors() {
    if exact_library_build::test_compiler(Language::Laser) {
        run_all_section_d_probes(Language::Laser);
    }
}

#[test]
fn blood_section_d_host_behaviors() {
    if exact_library_build::test_compiler(Language::Blood) {
        run_all_section_d_probes(Language::Blood);
    }
}
