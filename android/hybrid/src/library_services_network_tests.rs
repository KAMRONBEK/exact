//! Network access of a windowless Android run of compiled app code.

use super::*;
use exact_app::Error;

#[test]
fn android_windowless_factory_supports_file_root_transfers_and_websockets_with_seeded_faults() {
    use exact_service_http::{
        AsyncHttpClient, BackgroundTransferBackend, HopDest, HopError, HopEvent, HopRequest,
        NetErrorKind, OnHopEvent, OnTransferUpdate, TransferDirection, TransferInfo,
        TransferOpError, TransferSpec, TransferState,
    };
    use exact_service_sockets::{
        AsyncWebSocketClient, OnWsEvent, SocketOpenRequest, WsEvent, WsFrame, WsMessageKind,
        WsOpened,
    };

    #[derive(Default)]
    struct AndroidNetBgApp;

    impl exact_app::__private::App for AndroidNetBgApp {
        fn call(
            self: std::rc::Rc<Self>,
            source: &str,
            _args: Vec<exact_app::__private::Value>,
            _: Vec<exact_app::__private::RawTable>,
        ) -> exact_app::__private::Answering {
            let source = source.to_owned();
            Box::pin(async move {
                match source.as_str() {
                    "saveFile" => {
                        let saved = exact_app::http::get("https://api.example.test/file")
                            .save_to_file("saved/bg.txt")
                            .await?;
                        Ok(exact_app::__private::Value::Text(format!(
                            "saved:{}",
                            saved.bytes_written
                        ))
                        .into())
                    }
                    "bgTransfer" => {
                        let info = exact_app::http::background_download(
                            "https://api.example.test/archive.bin",
                            "archive.bin",
                        )
                        .id("android-bg-1")
                        .start()
                        .await?;
                        let list = exact_app::http::background_transfers().await?;
                        let found = exact_app::http::background_transfer("android-bg-1")
                            .await?
                            .ok_or_else(|| Error::code("E_MISSING", "missing android-bg-1"))?;
                        Ok(exact_app::__private::Value::Text(format!(
                            "{}:{}:{}",
                            info.id,
                            list.len(),
                            found.file_path
                        ))
                        .into())
                    }
                    "bgSocket" => {
                        let sock = exact_app::socket::connect("wss://chat.example.test/live")
                            .protocol("chat.v1")
                            .await?;
                        let proto = sock.protocol().to_owned();
                        sock.send_text("hi-android-bg").await?;
                        let msg = match sock.recv().await? {
                            Some(exact_app::socket::Message::Text(t)) => t,
                            other => {
                                return Err(Error::code("E_MSG", format!("unexpected: {other:?}")))
                            }
                        };
                        let closed = sock.close(4001, "done").await?;
                        Ok(exact_app::__private::Value::Text(format!(
                            "{proto}:{msg}:{}:{}",
                            closed.code, closed.reason
                        ))
                        .into())
                    }
                    "bgSocketDenied" => {
                        let _ = exact_app::socket::connect("wss://evil.example.test/nope").await?;
                        Ok(exact_app::__private::Value::Text("unexpected".into()).into())
                    }
                    other => Err(Error::code("E_UNKNOWN", other)),
                }
            })
        }
    }

    struct FileSavingHttp;
    impl AsyncHttpClient for FileSavingHttp {
        fn start(&self, _id: u64, req: HopRequest, on_event: OnHopEvent) {
            let HopDest::File { path } = req.dest else {
                on_event(HopEvent::Failed(HopError::new(
                    NetErrorKind::Other,
                    "expected HopDest::File",
                )));
                return;
            };
            let dest = std::path::Path::new(&path);
            if !dest.is_absolute() {
                on_event(HopEvent::Failed(HopError::new(
                    NetErrorKind::Other,
                    "relative path without file_root",
                )));
                return;
            }
            if let Some(parent) = dest.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let payload = b"android-saved";
            std::fs::write(dest, payload).unwrap();
            on_event(HopEvent::Head {
                status: 200,
                headers: Vec::new(),
            });
            on_event(HopEvent::FileDone {
                bytes_written: payload.len() as u64,
            });
        }
        fn read_next(&self, _id: u64) {}
        fn push_body(&self, _id: u64, _chunk: Vec<u8>, _eof: bool) {}
        fn cancel(&self, _id: u64) {}
    }

    #[derive(Default)]
    struct MemTransfers(Mutex<Vec<TransferInfo>>);
    impl BackgroundTransferBackend for MemTransfers {
        fn set_listener(&self, _on_update: OnTransferUpdate) {}
        fn start(&self, spec: TransferSpec) -> Result<TransferInfo, TransferOpError> {
            let info = TransferInfo {
                id: spec.id,
                direction: TransferDirection::Download,
                url: spec.url,
                file_path: spec.file_path,
                state: TransferState::Completed,
                bytes_done: 19,
                bytes_total: Some(19),
                status: Some(200),
                error: None,
                response_headers: Vec::new(),
                response_body: None,
            };
            self.0.lock().unwrap().push(info.clone());
            Ok(info)
        }
        fn list(&self) -> Result<Vec<TransferInfo>, TransferOpError> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn status(&self, id: &str) -> Result<Option<TransferInfo>, TransferOpError> {
            Ok(self.0.lock().unwrap().iter().find(|t| t.id == id).cloned())
        }
        fn cancel(&self, _id: &str) -> Result<bool, TransferOpError> {
            Ok(true)
        }
        fn forget(&self, _id: &str) -> Result<bool, TransferOpError> {
            Ok(true)
        }
    }

    #[derive(Default)]
    struct EchoSockets {
        sinks: Mutex<BTreeMap<u64, OnWsEvent>>,
        queued: Mutex<BTreeMap<u64, Vec<u8>>>,
    }
    impl AsyncWebSocketClient for EchoSockets {
        fn connect(&self, id: u64, req: SocketOpenRequest, on_event: OnWsEvent) {
            let proto = req.protocols.first().cloned().unwrap_or_default();
            self.sinks.lock().unwrap().insert(id, on_event.clone());
            on_event(WsEvent::Opened(WsOpened {
                protocol: proto,
                headers: Vec::new(),
            }));
        }
        fn send(&self, id: u64, seq: u64, frame: WsFrame) {
            let mut reply = b"echo:".to_vec();
            reply.extend_from_slice(&frame.payload);
            self.queued.lock().unwrap().insert(id, reply);
            if let Some(sink) = self.sinks.lock().unwrap().get(&id).cloned() {
                sink(WsEvent::Sent {
                    seq,
                    ok: true,
                    reason: String::new(),
                });
            }
        }
        fn read_batch(&self, id: u64) {
            self.read(id, 1);
        }

        fn read(&self, id: u64, _credits: u32) {
            if let (Some(payload), Some(sink)) = (
                self.queued.lock().unwrap().remove(&id),
                self.sinks.lock().unwrap().get(&id).cloned(),
            ) {
                sink(WsEvent::Message(WsFrame {
                    kind: WsMessageKind::Text,
                    payload,
                }));
            }
        }
        fn close(&self, id: u64, code: u16, reason: String) {
            if let Some(sink) = self.sinks.lock().unwrap().remove(&id) {
                sink(WsEvent::Closed {
                    code,
                    reason,
                    clean: true,
                });
            }
        }
        fn drop_socket(&self, id: u64) {
            self.sinks.lock().unwrap().remove(&id);
        }
    }

    let make_lib = || {
        let raw = Box::leak(Box::new(exact_app::__private::library::<AndroidNetBgApp>(
            exact_app::__private::exports(&[
                "saveFile",
                "bgTransfer",
                "bgSocket",
                "bgSocketDenied",
            ]),
            &[],
        )));
        unsafe { exact_library_session::Library::new(raw).unwrap() }
    };

    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let grants = "net.fetch https://api.example.test\nnet.websocket wss://chat.example.test";
    let config = AndroidServiceConfig::default();

    let run_one = |grants: &str,
                   source: &str,
                   use_data_dir: bool,
                   use_transfers: bool,
                   use_sockets: bool| {
        let transfers: Option<Arc<crate::library_factory::MakeTransfers>> =
            use_transfers.then(|| {
                Arc::new(|_: &str| {
                    Some(Arc::new(MemTransfers::default()) as Arc<dyn BackgroundTransferBackend>)
                }) as Arc<crate::library_factory::MakeTransfers>
            });
        let net = crate::library_factory::AndroidBackgroundNet {
            http: Some(crate::library_factory::AndroidHttpInstall {
                make_client: Arc::new(|| Ok(Arc::new(FileSavingHttp) as Arc<dyn AsyncHttpClient>)),
                data_dir: use_data_dir.then(|| data.clone()),
                make_transfers: transfers,
            }),
            sockets: use_sockets.then(|| {
                Arc::new(|| Ok(Arc::new(EchoSockets::default()) as Arc<dyn AsyncWebSocketClient>))
                    as Arc<exact_library_session::sockets::MakeSocketClient>
            }),
        };
        crate::library_factory::run_android_background_with_factory(
            make_lib(),
            grants,
            &config,
            net,
            None,
            source,
            &[],
            Duration::from_secs(5),
            None,
        )
        .unwrap()
    };

    // 1. Relative save_to_file writes under data_dir/private.
    let ans = run_one(grants, "saveFile", true, true, true).unwrap();
    assert_eq!(
        exact_plan::Value::from_bytes(ans.bytes()).unwrap().as_str(),
        Some("saved:13")
    );
    assert_eq!(
        std::fs::read_to_string(data.join("private/saved/bg.txt")).unwrap(),
        "android-saved"
    );

    // 2. Background transfer starts, lists, and resolves relative path under data_dir/private.
    let ans = run_one(grants, "bgTransfer", true, true, true).unwrap();
    let expected_path = data
        .join("private/archive.bin")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        exact_plan::Value::from_bytes(ans.bytes()).unwrap().as_str(),
        Some(format!("android-bg-1:1:{expected_path}").as_str())
    );

    // 3. Granted WebSocket connects, exchanges, and closes cleanly.
    let ans = run_one(grants, "bgSocket", true, true, true).unwrap();
    assert_eq!(
        exact_plan::Value::from_bytes(ans.bytes()).unwrap().as_str(),
        Some("chat.v1:echo:hi-android-bg:4001:done")
    );

    // 4. Ungranted WebSocket origin is refused.
    assert!(
        run_one(grants, "bgSocketDenied", true, true, true).is_err(),
        "ungranted WebSocket origin must be refused"
    );

    // 5. W1 seeded failures: omitting file_root, transfers, sockets, or grant fails.
    assert!(
        run_one(grants, "saveFile", false, true, true).is_err(),
        "seeded missing file_root must fail relative save_to_file"
    );
    assert!(
        run_one(grants, "bgTransfer", true, false, true).is_err(),
        "seeded missing transfers must fail background_download"
    );
    assert!(
        run_one(grants, "bgSocket", true, true, false).is_err(),
        "seeded missing sockets must fail WebSocket connect"
    );
    assert!(
        run_one(
            "net.fetch https://api.example.test",
            "bgSocket",
            true,
            true,
            true
        )
        .is_err(),
        "seeded missing net.websocket grant must fail WebSocket connect"
    );
}
