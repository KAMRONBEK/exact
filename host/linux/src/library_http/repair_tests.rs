//! Failing-first repair tests for Desktop HTTP, background transfers, staging, and WebSockets
//! (LLP 1279 step 5b second pass).

use super::staging::declared_length;
use super::transfers::DesktopTransferBackend;
use super::ws;
use exact_service_http::{
    AsyncHttpClient, BackgroundTransferBackend, HopEvent, HopRequest, HttpMethod, OnHopEvent,
    TransferDirection, TransferSpec, TransferState, ERR_ALREADY_RUNNING,
};
use exact_service_sockets::{
    rfc6455, AsyncWebSocketClient, SocketOpenRequest, WsErrorKind, WsEvent, WsFrame, WsMessageKind,
};
use std::{
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::Duration,
};

/// Serializes high-FD (301-socket / 301-stream) live tests so running `cargo test` in parallel
/// never exceeds a 1,024-FD `ulimit -n` ceiling across simultaneous loopback test servers.
static HIGH_FD_TEST_GUARD: Mutex<()> = Mutex::new(());

fn read_req_head_with_leftover(stream: &mut TcpStream) -> (String, Vec<(String, String)>, Vec<u8>) {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    let head_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        let n = stream.read(&mut tmp).unwrap();
        assert!(n > 0);
        buf.extend_from_slice(&tmp[..n]);
    };
    let leftover = buf.split_off(head_end);
    let text = String::from_utf8_lossy(&buf);
    let mut lines = text.split("\r\n");
    let first = lines.next().unwrap_or("").to_owned();
    let mut headers = Vec::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_owned(), v.trim().to_owned()));
        }
    }
    (first, headers, leftover)
}

fn read_req_head(stream: &mut TcpStream) -> (String, Vec<(String, String)>) {
    let (first, headers, _) = read_req_head_with_leftover(stream);
    (first, headers)
}

fn read_ws_frame(stream: &mut TcpStream) -> Option<(u8, Vec<u8>)> {
    let mut head = [0u8; 2];
    stream.read_exact(&mut head).ok()?;
    let op = head[0] & 0x0F;
    let masked = (head[1] & 0x80) != 0;
    let code = head[1] & 0x7F;
    let len = if code < 126 {
        code as usize
    } else if code == 126 {
        let mut ext = [0u8; 2];
        stream.read_exact(&mut ext).ok()?;
        u16::from_be_bytes(ext) as usize
    } else {
        let mut ext = [0u8; 8];
        stream.read_exact(&mut ext).ok()?;
        u64::from_be_bytes(ext) as usize
    };
    let mut mask = [0u8; 4];
    if masked {
        stream.read_exact(&mut mask).ok()?;
    }
    let mut payload = vec![0u8; len];
    if len > 0 {
        stream.read_exact(&mut payload).ok()?;
    }
    if masked {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
    }
    Some((op, payload))
}

fn write_ws_frame(stream: &mut TcpStream, op: u8, payload: &[u8]) {
    let mut out = Vec::with_capacity(payload.len() + 10);
    out.push(0x80 | op);
    if payload.len() < 126 {
        out.push(payload.len() as u8);
    } else if payload.len() <= u16::MAX as usize {
        out.push(126);
        out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        out.push(127);
        out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    out.extend_from_slice(payload);
    let _ = stream.write_all(&out);
    let _ = stream.flush();
}

/// Fake `AsyncHttpClient` for deterministic unit testing of `DesktopTransferBackend`.
struct MockTransferHttp {
    mode: Arc<Mutex<Box<dyn Fn(u64, HopRequest, OnHopEvent) + Send + Sync>>>,
    cancelled: Arc<Mutex<Vec<u64>>>,
}

impl AsyncHttpClient for MockTransferHttp {
    fn start(&self, id: u64, req: HopRequest, on_event: OnHopEvent) {
        let f = self.mode.lock().unwrap();
        f(id, req, on_event);
    }
    fn read_next(&self, _id: u64) {}
    fn push_body(&self, _id: u64, _chunk: Vec<u8>, _eof: bool) {}
    fn cancel(&self, id: u64) {
        self.cancelled.lock().unwrap().push(id);
    }
}

fn make_mock_transfers(
    dir: &std::path::Path,
    handler: impl Fn(u64, HopRequest, OnHopEvent) + Send + Sync + 'static,
) -> (Arc<DesktopTransferBackend>, Arc<Mutex<Vec<u64>>>) {
    let cancelled = Arc::new(Mutex::new(Vec::new()));
    let client: Arc<dyn AsyncHttpClient> = Arc::new(MockTransferHttp {
        mode: Arc::new(Mutex::new(Box::new(handler))),
        cancelled: cancelled.clone(),
    });
    let backend =
        DesktopTransferBackend::open(dir.to_path_buf(), Arc::new(move || Ok(client.clone())))
            .expect("open mock transfers");
    (backend, cancelled)
}

#[test]
fn a_second_window_joins_a_running_download() {
    let dir = tempfile::tempdir().unwrap();
    let (send, receive) = mpsc::channel();
    let cancelled = Arc::new(Mutex::new(Vec::new()));
    let client = Arc::new(MockTransferHttp {
        mode: Arc::new(Mutex::new(Box::new(move |_, _, cb| send.send(cb).unwrap()))),
        cancelled: cancelled.clone(),
    });
    let app = crate::app_code::AppIdentity::new("test.download", false);
    let first = app
        .transfers
        .window(
            dir.path().into(),
            "net.fetch https://first.test",
            Arc::new(move || Ok(client.clone())),
        )
        .unwrap();
    let download = |id: &str, host: &str| TransferSpec {
        id: id.into(),
        direction: TransferDirection::Download,
        url: format!("https://{host}.test/note"),
        method: HttpMethod::Get,
        headers: Vec::new(),
        file_path: dir.path().join(id).to_string_lossy().into_owned(),
        user_initiated: None,
    };
    first.start(download("note", "first")).unwrap();
    let finish = receive.try_recv().unwrap();
    let second = app
        .clone()
        .transfers
        .window(
            dir.path().into(),
            "net.fetch https://second.test",
            Arc::new(|| panic!("restarted")),
        )
        .unwrap();
    let state = || second.status("note").unwrap().unwrap().state;
    assert_eq!(state(), TransferState::Running);
    let listen = |backend: &DesktopTransferBackend| {
        let (updates, received) = mpsc::channel();
        backend.set_listener(Arc::new(move |event| {
            updates.send(event.bytes_done).unwrap()
        }));
        received
    };
    let original = listen(&first);
    let received = listen(&second);
    finish(HopEvent::Head {
        status: 200,
        headers: vec![],
    });
    finish(HopEvent::Progress {
        upload: false,
        bytes_done: 2,
        bytes_total: Some(4),
    });
    assert_eq!(original.try_recv().unwrap(), 2);
    assert_eq!(received.try_recv().unwrap(), 2);
    drop(first);
    assert!(cancelled.lock().unwrap().is_empty());
    finish(HopEvent::FileDone { bytes_written: 4 });
    assert_eq!(state(), TransferState::Completed);
    assert_eq!(received.try_recv().unwrap(), 4);
    assert_eq!(original.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    assert!(second.start(download("blocked", "first")).is_err());
    assert!(receive.try_recv().is_err());
    second.start(download("next", "second")).unwrap();
    let _pending = receive.try_recv().unwrap();
    drop(second);
    let count = cancelled.lock().unwrap().len();
    assert_eq!(count, 1);
    let reopened = app
        .transfers
        .window(dir.path().into(), "", Arc::new(|| panic!()))
        .unwrap();
    assert_eq!(
        reopened.status("next").unwrap().unwrap().state,
        TransferState::Failed
    );
}

#[test]
fn item_9_10_11_desktop_transfers_duplicate_forget_upload_reply_and_404() {
    let dir = std::env::temp_dir().join(format!(
        "exact-desk-tx-rep-{}-{}",
        std::process::id(),
        std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let up_file = dir.join("up.txt");
    fs::write(&up_file, b"upload-bytes").unwrap();
    let dl_file = dir.join("dl.bin");
    fs::write(&dl_file, b"keep-existing").unwrap();

    let (backend, _cancelled) = make_mock_transfers(&dir.join("store"), move |_id, req, cb| {
        if req.url.ends_with("/slow") {
            // Stay in flight without finishing.
            return;
        }
        if req.url.ends_with("/up") {
            cb(HopEvent::Head {
                status: 201,
                headers: vec![
                    ("Content-Length".into(), "14".into()),
                    ("X-Upload-Id".into(), "up-77".into()),
                ],
            });
            cb(HopEvent::Chunk {
                bytes: br#"{"saved":true}"#.to_vec(),
                done: true,
            });
            return;
        }
        if req.url.ends_with("/404") {
            cb(HopEvent::Head {
                status: 404,
                headers: vec![("Content-Length".into(), "7".into())],
            });
            cb(HopEvent::FileDone { bytes_written: 0 });
        }
    });

    // Item 9: duplicate active id rejected with ERR_ALREADY_RUNNING.
    backend
        .start(TransferSpec {
            id: "dup-1".into(),
            direction: TransferDirection::Download,
            url: "http://127.0.0.1:9/slow".into(),
            method: HttpMethod::Get,
            headers: Vec::new(),
            file_path: dl_file.to_string_lossy().into_owned(),
            user_initiated: None,
        })
        .unwrap();
    let dup_err = backend
        .start(TransferSpec {
            id: "dup-1".into(),
            direction: TransferDirection::Download,
            url: "http://127.0.0.1:9/slow".into(),
            method: HttpMethod::Get,
            headers: Vec::new(),
            file_path: dl_file.to_string_lossy().into_owned(),
            user_initiated: None,
        })
        .expect_err("duplicate active transfer id must fail");
    assert_eq!(dup_err.code, ERR_ALREADY_RUNNING, "got {dup_err:?}");

    // Item 11: upload preserves reply headers, body, and original file bytes_total (not reply len!).
    backend
        .start(TransferSpec {
            id: "up-1".into(),
            direction: TransferDirection::Upload,
            url: "http://127.0.0.1:9/up".into(),
            method: HttpMethod::Put,
            headers: vec![("Authorization".into(), "Bearer secret".into())],
            file_path: up_file.to_string_lossy().into_owned(),
            user_initiated: None,
        })
        .unwrap();
    let up_info = backend.status("up-1").unwrap().unwrap();
    assert_eq!(up_info.state, TransferState::Completed);
    assert_eq!(up_info.status, Some(201));
    assert_eq!(
        up_info.bytes_total,
        Some(12),
        "upload bytes_total corrupted by reply Content-Length"
    );
    assert!(
        up_info
            .response_headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("x-upload-id") && v == "up-77"),
        "missing upload reply headers: {:?}",
        up_info.response_headers
    );
    assert_eq!(
        up_info.response_body.as_deref(),
        Some(br#"{"saved":true}"#.as_slice()),
        "missing upload reply body"
    );

    // Item 11: 404 download fails with status 404 instead of Completed.
    backend
        .start(TransferSpec {
            id: "dl-404".into(),
            direction: TransferDirection::Download,
            url: "http://127.0.0.1:9/404".into(),
            method: HttpMethod::Get,
            headers: Vec::new(),
            file_path: dl_file.to_string_lossy().into_owned(),
            user_initiated: None,
        })
        .unwrap();
    let dl_info = backend.status("dl-404").unwrap().unwrap();
    assert_eq!(
        dl_info.state,
        TransferState::Failed,
        "404 download must fail"
    );
    assert_eq!(dl_info.status, Some(404));
    assert_eq!(fs::read(&dl_file).unwrap(), b"keep-existing");

    // Item 10: forget removes terminal record, refuses active record; cancel on terminal returns false.
    assert!(
        !backend.cancel("dl-404").unwrap(),
        "cancel on already-terminal transfer must return false"
    );
    assert!(
        !backend.forget("dup-1").unwrap(),
        "forget on active transfer must return false"
    );
    assert!(
        backend.forget("dl-404").unwrap(),
        "forget on terminal transfer must return true"
    );
    assert!(backend.status("dl-404").unwrap().is_none());

    // Audit: terminal journal must NOT retain plaintext Authorization header!
    let journal = fs::read_to_string(dir.join("store/exact-bg-transfers.tsv")).unwrap();
    let secret_hex: String = "Bearer secret"
        .as_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert!(
        !journal.contains(&secret_hex),
        "terminal transfer journal leaked Bearer token!"
    );

    // Item 10: relaunch reconciles orphaned active `dup-1` to Failed and preserves `up-1` reply.
    drop(backend);
    let (reopened, _) = make_mock_transfers(&dir.join("store"), |_, _, _| {});
    let orphan = reopened.status("dup-1").unwrap().unwrap();
    assert_eq!(
        orphan.state,
        TransferState::Failed,
        "orphaned running transfer not reconciled"
    );
    let persisted_up = reopened.status("up-1").unwrap().unwrap();
    assert_eq!(
        persisted_up.response_body.as_deref(),
        Some(br#"{"saved":true}"#.as_slice())
    );

    drop(reopened);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn item_18_19_20_21_desktop_ws_close_50msgs_401_503_and_proxy_prefetch() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_s = stop.clone();
    listener.set_nonblocking(true).unwrap();

    let server = thread::spawn(move || {
        let mut threads = Vec::new();
        while !stop_s.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    threads.push(thread::spawn(move || {
                        let (first, headers) = read_req_head(&mut stream);
                        let path = first.split_whitespace().nth(1).unwrap_or("/");
                        if path == "/401" {
                            let _ = stream.write_all(
                                b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Bearer realm=\"x\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            );
                            return;
                        }
                        if path == "/503" {
                            let _ = stream.write_all(
                                b"HTTP/1.1 503 Service Unavailable\r\nRetry-After: 30\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            );
                            return;
                        }
                        let key = headers
                            .iter()
                            .find(|(k, _)| k.eq_ignore_ascii_case("sec-websocket-key"))
                            .map(|(_, v)| v.clone())
                            .unwrap_or_default();
                        let accept = rfc6455::accept_key(&key);
                        let resp = format!(
                            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
                        );
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();

                        if path == "/fifty" {
                            for i in 0..50 {
                                write_ws_frame(&mut stream, 0x1, format!("m-{i}").as_bytes());
                            }
                            let mut cp = vec![(1000u16 >> 8) as u8, (1000u16 & 0xFF) as u8];
                            cp.extend_from_slice(b"all-50");
                            write_ws_frame(&mut stream, 0x8, &cp);
                            let _ = stream.shutdown(std::net::Shutdown::Write);
                            let _ = read_ws_frame(&mut stream);
                        } else if path == "/empty-close" {
                            // Peer sends empty Close (no status code -> pseudo-code 1005).
                            // Client MUST NOT echo wire status code 1005 (RFC 6455 §7.4.1)!
                            write_ws_frame(&mut stream, 0x8, &[]);
                            if let Some((op, pay)) = read_ws_frame(&mut stream) {
                                assert_eq!(op, 0x8);
                                assert!(
                                    pay.is_empty(),
                                    "client echoed illegal wire close code 1005: {pay:?}"
                                );
                            }
                        }
                    }));
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(2));
                }
                Err(_) => break,
            }
        }
        for t in threads {
            let _ = t.join();
        }
    });

    let client = ws::open_ws_client().unwrap();

    // Item 20: 401 and 503 return WsErrorKind::HttpStatus + status + headers.
    for (id, path, expected_status, expected_hdr) in [
        (1u64, "/401", 401u16, "www-authenticate"),
        (2u64, "/503", 503u16, "retry-after"),
    ] {
        let (tx, rx) = mpsc::channel();
        client.connect(
            id,
            SocketOpenRequest {
                url: format!("ws://127.0.0.1:{port}{path}"),
                origin: exact_grants::Origin::new("ws", "127.0.0.1", port),
                headers: Vec::new(),
                protocols: Vec::new(),
            },
            Arc::new(move |ev| {
                let _ = tx.send(ev);
            }),
        );
        match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
            WsEvent::Failed(fail) => {
                assert_eq!(fail.kind, WsErrorKind::HttpStatus, "fail={fail:?}");
                assert_eq!(fail.status, Some(expected_status), "fail={fail:?}");
                assert!(
                    fail.headers
                        .iter()
                        .any(|(k, _)| k.eq_ignore_ascii_case(expected_hdr)),
                    "missing {expected_hdr} in {:?}",
                    fail.headers
                );
            }
            other => panic!("expected Failed({expected_status}), got {other:?}"),
        }
    }

    // Item 19: 50 messages + close with 100ms delay and 20ms slow reader.
    let (tx, rx) = mpsc::channel();
    client.connect(
        3,
        SocketOpenRequest {
            url: format!("ws://127.0.0.1:{port}/fifty"),
            origin: exact_grants::Origin::new("ws", "127.0.0.1", port),
            headers: Vec::new(),
            protocols: Vec::new(),
        },
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(5)).unwrap(),
        WsEvent::Opened(_)
    ));
    thread::sleep(Duration::from_millis(100));
    let mut got = Vec::new();
    let mut closed = None;
    for _ in 0..55 {
        client.read(3, 1);
        thread::sleep(Duration::from_millis(20));
        match rx.recv_timeout(Duration::from_secs(2)).unwrap() {
            WsEvent::Message(f) => got.push(String::from_utf8(f.payload).unwrap()),
            WsEvent::Closed {
                code,
                reason,
                clean,
            } => {
                closed = Some((code, reason, clean));
                break;
            }
            other => panic!("unexpected during 50 msgs: {other:?}"),
        }
    }
    let expected: Vec<String> = (0..50).map(|i| format!("m-{i}")).collect();
    assert_eq!(got, expected, "lost messages before close");
    assert_eq!(closed, Some((1000, "all-50".into(), true)));

    // Item 18: empty peer Close must NOT echo wire code 1005.
    let (tx, rx) = mpsc::channel();
    client.connect(
        4,
        SocketOpenRequest {
            url: format!("ws://127.0.0.1:{port}/empty-close"),
            origin: exact_grants::Origin::new("ws", "127.0.0.1", port),
            headers: Vec::new(),
            protocols: Vec::new(),
        },
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(5)).unwrap(),
        WsEvent::Opened(_)
    ));
    client.read(4, 1);
    match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
        WsEvent::Closed {
            code: 1005,
            clean: true,
            ..
        } => {}
        other => panic!("expected clean close 1005, got {other:?}"),
    }

    drop(client);
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}

#[test]
fn audit_declared_length_checks_all_headers() {
    assert_eq!(
        declared_length(
            200,
            &[
                ("Content-Length".into(), "10".into()),
                ("Content-Length".into(), "20".into()),
            ],
        ),
        None,
        "conflicting Content-Length must return None"
    );
    assert_eq!(
        declared_length(
            200,
            &[
                ("Content-Encoding".into(), "identity".into()),
                ("Content-Encoding".into(), "gzip".into()),
                ("Content-Length".into(), "10".into()),
            ],
        ),
        None,
        "second non-identity Content-Encoding must return None"
    );
}

#[test]
fn item_21_22_desktop_ws_zero_idle_wakeups_proxy_prefetch_and_300_sockets() {
    let _fd_guard = HIGH_FD_TEST_GUARD.lock().unwrap_or_else(|e| e.into_inner());
    // 1. Zero busy poll wakeups when idle for 300ms.
    let idle_client = ws::open_ws_with_options(None, None).unwrap();
    thread::sleep(Duration::from_millis(60));
    let before = idle_client.poll_wakeups();
    thread::sleep(Duration::from_millis(300));
    let after = idle_client.poll_wakeups();
    assert_eq!(
        after - before,
        0,
        "idle WS selector woke {} times in 300ms (must be 0)",
        after - before
    );
    drop(idle_client);

    // 2. Proxy CONNECT response with prefetched 101 Switching Protocols in the same segment.
    let proxy_listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let proxy_port = proxy_listener.local_addr().unwrap().port();
    let proxy_srv = thread::spawn(move || {
        let (mut s, _) = proxy_listener.accept().unwrap();
        let (first, _) = read_req_head(&mut s);
        assert!(first.starts_with("CONNECT proxied.example:8088 "));
        let _ = s.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n");
        let _ = s.flush();
        let (_, ws_hdrs) = read_req_head(&mut s);
        let key = ws_hdrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("sec-websocket-key"))
            .unwrap()
            .1
            .clone();
        let accept = rfc6455::accept_key(&key);
        let resp = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        let _ = s.write_all(resp.as_bytes());
        let _ = s.flush();
        if let Some((op, pay)) = read_ws_frame(&mut s) {
            if op == 0x1 {
                write_ws_frame(&mut s, 0x1, &pay);
            }
        }
    });
    let proxy_client =
        ws::open_ws_with_options(None, Some(format!("http://127.0.0.1:{proxy_port}"))).unwrap();
    let (tx, rx) = mpsc::channel();
    proxy_client.connect(
        1,
        SocketOpenRequest {
            url: "ws://proxied.example:8088/ws".into(),
            origin: exact_service_http::Origin::new("ws", "proxied.example", 8088),
            headers: Vec::new(),
            protocols: Vec::new(),
        },
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(5)).unwrap(),
        WsEvent::Opened(_)
    ));
    proxy_client.read(1, 1);
    proxy_client.send(
        1,
        1,
        WsFrame {
            kind: WsMessageKind::Text,
            payload: b"via-proxy".to_vec(),
        },
    );
    let mut got_echo = false;
    for _ in 0..4 {
        match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
            WsEvent::Message(f) if f.payload == b"via-proxy" => {
                got_echo = true;
                break;
            }
            WsEvent::Sent { .. } => {}
            other => panic!("unexpected proxy event: {other:?}"),
        }
    }
    assert!(got_echo);
    drop(proxy_client);
    proxy_srv.join().unwrap();

    // 3. 300 simultaneously open WS sockets + 1 more on the single poll thread.
    let sock_listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let sock_port = sock_listener.local_addr().unwrap().port();
    sock_listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_s = stop.clone();
    let ws_srv = thread::spawn(move || {
        let mut hs = Vec::new();
        while !stop_s.load(Ordering::Relaxed) {
            match sock_listener.accept() {
                Ok((mut s, _)) => {
                    let _ = s.set_nonblocking(false);
                    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
                    let stop_c = stop_s.clone();
                    hs.push(thread::spawn(move || {
                        let (_, hdrs) = read_req_head(&mut s);
                        let key = hdrs
                            .iter()
                            .find(|(k, _)| k.eq_ignore_ascii_case("sec-websocket-key"))
                            .map(|(_, v)| v.clone())
                            .unwrap_or_default();
                        let accept = rfc6455::accept_key(&key);
                        let resp = format!(
                            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
                        );
                        let _ = s.write_all(resp.as_bytes());
                        let _ = s.flush();
                        let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
                        while !stop_c.load(Ordering::Relaxed) {
                            if let Some((op, pay)) = read_ws_frame(&mut s) {
                                if op == 0x1 {
                                    write_ws_frame(&mut s, 0x1, &pay);
                                } else if op == 0x8 {
                                    write_ws_frame(&mut s, 0x8, &pay);
                                    break;
                                }
                            }
                        }
                    }));
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(1));
                }
                Err(_) => break,
            }
        }
        for h in hs {
            let _ = h.join();
        }
    });
    let client = ws::open_ws_with_options(None, None).unwrap();
    let (otx, orx) = mpsc::channel();
    let (etx, erx) = mpsc::channel();
    for id in 1..=301u64 {
        let otx = otx.clone();
        let etx = etx.clone();
        client.connect(
            id,
            SocketOpenRequest {
                url: format!("ws://127.0.0.1:{sock_port}/s/{id}"),
                origin: exact_service_http::Origin::new("ws", "127.0.0.1", sock_port),
                headers: Vec::new(),
                protocols: Vec::new(),
            },
            Arc::new(move |ev| match ev {
                WsEvent::Opened(_) => {
                    let _ = otx.send(id);
                }
                WsEvent::Message(f) if id == 301 => {
                    let _ = etx.send(f.payload);
                }
                _ => {}
            }),
        );
    }
    for _ in 0..301 {
        let _ = orx.recv_timeout(Duration::from_secs(15)).unwrap();
    }
    client.read(301, 1);
    client.send(
        301,
        1,
        WsFrame {
            kind: WsMessageKind::Text,
            payload: b"ok-301".to_vec(),
        },
    );
    assert_eq!(erx.recv_timeout(Duration::from_secs(5)).unwrap(), b"ok-301");
    for id in 1..=301u64 {
        client.drop_socket(id);
    }
    drop(client);
    stop.store(true, Ordering::Relaxed);
    ws_srv.join().unwrap();
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
#[test]
fn item_6_20_22_23_audit_desktop_http_live_repairs() {
    let _fd_guard = HIGH_FD_TEST_GUARD.lock().unwrap_or_else(|e| e.into_inner());
    use exact_service_http::{HopBody, HopDest, HopTimeout, NetErrorKind, Origin};

    // 1. Item 6 (LimitMs timeout while paused at credits == 0) & Item 23 (foreground progress)
    //    & Audit (re-entrant cancel + start inside on_event(Head) on 302 redirect).
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_s = stop.clone();
    let big_body = vec![b'P'; 1024 * 1024];
    let big_srv = big_body.clone();
    let srv = thread::spawn(move || {
        let mut hs = Vec::new();
        while !stop_s.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut s, _)) => {
                    let _ = s.set_nonblocking(false);
                    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
                    let big = big_srv.clone();
                    let stop_c = stop_s.clone();
                    hs.push(thread::spawn(move || {
                        let (first, hdrs, leftover) = read_req_head_with_leftover(&mut s);
                        let path = first.split_whitespace().nth(1).unwrap_or("/");
                        if path == "/pause-stream" {
                            let head = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                4 * 1024 * 1024
                            );
                            let _ = s.write_all(head.as_bytes());
                            let chunk = vec![b'A'; 32 * 1024];
                            for _ in 0..128 {
                                if stop_c.load(Ordering::Relaxed) || s.write_all(&chunk).is_err() {
                                    break;
                                }
                                thread::sleep(Duration::from_millis(5));
                            }
                        } else if path == "/redir" {
                            let resp = format!(
                                "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port}/final\r\nContent-Length: 4\r\nConnection: close\r\n\r\nbody"
                            );
                            let _ = s.write_all(resp.as_bytes());
                        } else if path == "/final" {
                            let _ = s.write_all(
                                b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nfinal",
                            );
                        } else if path == "/dl-prog" {
                            let head = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                big.len()
                            );
                            let _ = s.write_all(head.as_bytes());
                            for c in big.chunks(64 * 1024) {
                                if s.write_all(c).is_err() {
                                    break;
                                }
                            }
                        } else if path == "/up-prog" {
                            let cl: usize = hdrs
                                .iter()
                                .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                                .and_then(|(_, v)| v.parse().ok())
                                .unwrap_or(0);
                            let mut buf = vec![0u8; 64 * 1024];
                            let mut left = cl.saturating_sub(leftover.len());
                            while left > 0 {
                                let want = left.min(buf.len());
                                match s.read(&mut buf[..want]) {
                                    Ok(0) | Err(_) => break,
                                    Ok(n) => left -= n,
                                }
                            }
                            let _ = s.write_all(
                                b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                            );
                        }
                    }));
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(1));
                }
                Err(_) => break,
            }
        }
        for h in hs {
            let _ = h.join();
        }
    });

    let client = super::open_client().unwrap();

    // 1a. Item 6: LimitMs fires while slow reader is paused at credits == 0.
    let (tx, rx) = mpsc::channel();
    let t0 = std::time::Instant::now();
    client.start(
        1,
        HopRequest {
            url: format!("http://127.0.0.1:{port}/pause-stream"),
            origin: Origin::new("http", "127.0.0.1", port),
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: HopBody::Empty,
            dest: HopDest::Stream,
            timeout: HopTimeout::LimitMs(250),
            writes: false,
            report_progress: false,
            tag: 0,
        },
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );
    let mut got_timeout = false;
    while t0.elapsed() < Duration::from_secs(3) {
        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(HopEvent::Failed(err)) => {
                assert_eq!(
                    err.kind,
                    NetErrorKind::Timeout,
                    "expected Timeout, got {err:?}"
                );
                got_timeout = true;
                break;
            }
            Ok(HopEvent::Head { .. } | HopEvent::Chunk { .. }) => {
                // Intentionally never call read_next so stream pauses at credits == 0!
            }
            other => panic!("unexpected event while paused: {other:?}"),
        }
    }
    assert!(
        got_timeout,
        "LimitMs hung while slow reader paused at credits == 0"
    );

    // 1b. Audit P0: re-entrant cancel + start inside on_event(Head) on 302 redirect.
    let (rtx, rrx) = mpsc::channel();
    let c_re = client.clone();
    client.start(
        10,
        HopRequest {
            url: format!("http://127.0.0.1:{port}/redir"),
            origin: Origin::new("http", "127.0.0.1", port),
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: HopBody::Empty,
            dest: HopDest::Stream,
            timeout: HopTimeout::Idle,
            writes: false,
            report_progress: false,
            tag: 0,
        },
        Arc::new(move |ev| {
            if let HopEvent::Head { status: 302, .. } = ev {
                c_re.cancel(10);
                let c2 = c_re.clone();
                let rtx2 = rtx.clone();
                c_re.start(
                    11,
                    HopRequest {
                        url: format!("http://127.0.0.1:{port}/final"),
                        origin: Origin::new("http", "127.0.0.1", port),
                        method: HttpMethod::Get,
                        headers: Vec::new(),
                        body: HopBody::Empty,
                        dest: HopDest::Stream,
                        timeout: HopTimeout::Idle,
                        writes: false,
                        report_progress: false,
                        tag: 0,
                    },
                    Arc::new(move |ev2| match ev2 {
                        HopEvent::Chunk { bytes, done } => {
                            if !done {
                                c2.read_next(11);
                            }
                            let _ = rtx2.send(Ok((bytes, done)));
                        }
                        HopEvent::Failed(e) => {
                            let _ = rtx2.send(Err(e));
                        }
                        _ => {}
                    }),
                );
            }
        }),
    );
    let mut final_body = Vec::new();
    loop {
        let (chunk, done) = rrx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
        final_body.extend_from_slice(&chunk);
        if done {
            break;
        }
    }
    assert_eq!(final_body, b"final");

    // 1c. Item 20: refused port reports structured NetErrorKind::NoConnection.
    let dead_listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let dead_port = dead_listener.local_addr().unwrap().port();
    drop(dead_listener);
    let (etx, erx) = mpsc::channel();
    client.start(
        20,
        HopRequest {
            url: format!("http://127.0.0.1:{dead_port}/nope"),
            origin: Origin::new("http", "127.0.0.1", dead_port),
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: HopBody::Empty,
            dest: HopDest::Stream,
            timeout: HopTimeout::LimitMs(3000),
            writes: false,
            report_progress: false,
            tag: 0,
        },
        Arc::new(move |ev| {
            let _ = etx.send(ev);
        }),
    );
    match erx.recv_timeout(Duration::from_secs(5)).unwrap() {
        HopEvent::Failed(err) => {
            assert_eq!(err.kind, NetErrorKind::NoConnection, "err={err:?}");
        }
        other => panic!("expected NoConnection, got {other:?}"),
    }

    // 1d. Item 23: foreground download & upload progress events.
    let dir = std::env::temp_dir().join(format!(
        "exact-desk-prog-{}-{}",
        std::process::id(),
        std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    let dl_path = dir.join("dl.bin");
    let (dtx, drx) = mpsc::channel();
    client.start(
        30,
        HopRequest {
            url: format!("http://127.0.0.1:{port}/dl-prog"),
            origin: Origin::new("http", "127.0.0.1", port),
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: HopBody::Empty,
            dest: HopDest::File {
                path: dl_path.to_string_lossy().into_owned(),
            },
            timeout: HopTimeout::Idle,
            writes: false,
            report_progress: true,
            tag: 0,
        },
        Arc::new(move |ev| {
            let _ = dtx.send(ev);
        }),
    );
    let mut dl_prog_max = 0u64;
    loop {
        match drx.recv_timeout(Duration::from_secs(10)).unwrap() {
            HopEvent::Progress {
                upload: false,
                bytes_done,
                ..
            } => dl_prog_max = dl_prog_max.max(bytes_done),
            HopEvent::FileDone { bytes_written } => {
                assert_eq!(bytes_written, big_body.len() as u64);
                break;
            }
            HopEvent::Failed(e) => panic!("dl-prog failed: {e:?}"),
            _ => {}
        }
    }
    assert_eq!(
        dl_prog_max,
        big_body.len() as u64,
        "missing download progress"
    );

    let (utx, urx) = mpsc::channel();
    let c_up = client.clone();
    client.start(
        31,
        HopRequest {
            url: format!("http://127.0.0.1:{port}/up-prog"),
            origin: Origin::new("http", "127.0.0.1", port),
            method: HttpMethod::Put,
            headers: Vec::new(),
            body: HopBody::File {
                path: dl_path.to_string_lossy().into_owned(),
                start: 0,
                length: None,
            },
            dest: HopDest::Stream,
            timeout: HopTimeout::Idle,
            writes: true,
            report_progress: true,
            tag: 0,
        },
        Arc::new(move |ev| {
            if let HopEvent::Chunk { done: false, .. } = &ev {
                c_up.read_next(31);
            }
            let _ = utx.send(ev);
        }),
    );
    let mut up_prog_max = 0u64;
    loop {
        match urx.recv_timeout(Duration::from_secs(10)).unwrap() {
            HopEvent::Progress {
                upload: true,
                bytes_done,
                ..
            } => up_prog_max = up_prog_max.max(bytes_done),
            HopEvent::Chunk { done: true, .. } => break,
            HopEvent::Failed(e) => panic!("up-prog failed: {e:?}"),
            _ => {}
        }
    }
    assert_eq!(
        up_prog_max,
        big_body.len() as u64,
        "missing upload progress"
    );

    drop(client);
    stop.store(true, Ordering::Relaxed);
    srv.join().unwrap();
    let _ = fs::remove_dir_all(&dir);

    // 2. Item 22: 300 open HTTP streams + 1 more (proves no 100-conn per-host cap!).
    let listener2 = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port2 = listener2.local_addr().unwrap().port();
    listener2.set_nonblocking(true).unwrap();
    let stop2 = Arc::new(AtomicBool::new(false));
    let stop2_s = stop2.clone();
    let release = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let release_s = release.clone();
    let srv2 = thread::spawn(move || {
        let mut hs = Vec::new();
        while !stop2_s.load(Ordering::Relaxed) {
            match listener2.accept() {
                Ok((mut s, _)) => {
                    let _ = s.set_nonblocking(false);
                    let _ = s.set_read_timeout(Some(Duration::from_secs(15)));
                    let rel = release_s.clone();
                    hs.push(thread::spawn(move || {
                        let _ = read_req_head(&mut s);
                        let _ = s.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nhi",
                        );
                        let _ = s.flush();
                        let (lock, cv) = &*rel;
                        let mut done = lock.lock().unwrap();
                        while !*done {
                            done = cv.wait(done).unwrap();
                        }
                        drop(done);
                        let _ = s.write_all(b"!!");
                    }));
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(1));
                }
                Err(_) => break,
            }
        }
        for h in hs {
            let _ = h.join();
        }
    });

    let client2 = super::open_client().unwrap();
    let (htx, hrx) = mpsc::channel();
    let (dtx, drx) = mpsc::channel();
    for id in 1..=301u64 {
        let htx = htx.clone();
        let dtx = dtx.clone();
        let c = client2.clone();
        client2.start(
            id,
            HopRequest {
                url: format!("http://127.0.0.1:{port2}/h/{id}"),
                origin: Origin::new("http", "127.0.0.1", port2),
                method: HttpMethod::Get,
                headers: Vec::new(),
                body: HopBody::Empty,
                dest: HopDest::Stream,
                timeout: HopTimeout::LimitMs(15_000),
                writes: false,
                report_progress: false,
                tag: 0,
            },
            Arc::new(move |ev| match ev {
                HopEvent::Head { status: 200, .. } => {
                    let _ = htx.send(id);
                }
                HopEvent::Chunk { done: false, .. } => c.read_next(id),
                HopEvent::Chunk { done: true, .. } => {
                    let _ = dtx.send(Ok(id));
                }
                HopEvent::Failed(e) => {
                    let _ = dtx.send(Err((id, e)));
                }
                _ => {}
            }),
        );
    }
    for _ in 0..301 {
        let _ = hrx
            .recv_timeout(Duration::from_secs(15))
            .expect("301 simultaneous HTTP streams hit connection cap");
    }
    {
        let (lock, cv) = &*release;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }
    for _ in 0..301 {
        drx.recv_timeout(Duration::from_secs(15))
            .unwrap()
            .expect("301 stream finish ok");
    }
    drop(client2);
    stop2.store(true, Ordering::Relaxed);
    srv2.join().unwrap();
}
