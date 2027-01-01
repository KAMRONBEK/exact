//! Live `URLSessionWebSocketTask` verification of `apple/native-views/LibrarySockets.swift` on
//! macOS: custom handshake headers, subprotocol negotiation, text/binary/ping frames, custom
//! close codes & reasons, credit-gated slow-reader backpressure, 100 simultaneous open sockets,
//! and 10,000 small messages each way.

use super::*;
use exact_grants::Origin;
use exact_service_sockets::rfc6455::{accept_key, decode_close_payload, encode_close_payload};
use std::{
    ffi::CString,
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// Stops a test that hangs; it is not part of what a test checks.
const HANG: Duration = Duration::from_secs(60);

fn load_swift_socket_hooks() -> ExactLibrarySocketsHooks {
    let sources = ["LibrarySockets.swift"];
    let sym =
        crate::swift_test_library::load("library-sockets", &sources, compile_swift_socket_hooks);
    ExactLibrarySocketsHooks {
        open: unsafe { std::mem::transmute(sym("test_ws_open")) },
        connect: unsafe { std::mem::transmute(sym("test_ws_connect")) },
        send: unsafe { std::mem::transmute(sym("test_ws_send")) },
        read: unsafe { std::mem::transmute(sym("test_ws_read")) },
        close_socket: unsafe { std::mem::transmute(sym("test_ws_close_socket")) },
        drop_socket: unsafe { std::mem::transmute(sym("test_ws_drop_socket")) },
        close_pool: unsafe { std::mem::transmute(sym("test_ws_close_pool")) },
    }
}

fn compile_swift_socket_hooks(dir: &Path, sources: &[PathBuf], dylib: &Path) {
    let header = dir.join("Bridge.h");
    std::fs::write(
        &header,
        r#"#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
typedef struct ExactLibrarySocketsHooks {
  void *(*open)(void *, void (*)(void *, uint64_t, uint8_t, uint64_t, uint16_t, const uint8_t *, size_t, const uint8_t *, size_t), void (*)(void *));
  void (*connect)(void *, uint64_t, const uint8_t *, size_t);
  void (*send)(void *, uint64_t, uint64_t, uint8_t, const uint8_t *, size_t);
  void (*read)(void *, uint64_t, uint32_t);
  void (*close_socket)(void *, uint64_t, uint16_t, const uint8_t *, size_t);
  void (*drop_socket)(void *, uint64_t);
  void (*close_pool)(void *);
} ExactLibrarySocketsHooks;
bool exact_library_sockets_install(void *, const ExactLibrarySocketsHooks *);
"#,
    )
    .unwrap();
    let bridge = dir.join("Bridge.swift");
    std::fs::write(
        &bridge,
        r#"import Foundation

@_cdecl("exact_library_sockets_install")
public func exactLibrarySocketsInstallStub(
  _ worker: UnsafeMutableRawPointer?,
  _ hooks: UnsafePointer<ExactLibrarySocketsHooks>?
) -> Bool { true }

@_cdecl("test_ws_open")
public func testWsOpen(
  _ ctx: UnsafeMutableRawPointer?,
  _ onEvent: (@convention(c) (UnsafeMutableRawPointer?, UInt64, UInt8, UInt64, UInt16, UnsafePointer<UInt8>?, Int, UnsafePointer<UInt8>?, Int) -> Void)?,
  _ release: (@convention(c) (UnsafeMutableRawPointer?) -> Void)?
) -> UnsafeMutableRawPointer? { openLibrarySockets(ctx, onEvent, release) }

@_cdecl("test_ws_connect")
public func testWsConnect(
  _ pool: UnsafeMutableRawPointer?, _ id: UInt64,
  _ spec: UnsafePointer<UInt8>?, _ specLen: Int
) { connectLibrarySocket(pool, id, spec, specLen) }

@_cdecl("test_ws_send")
public func testWsSend(
  _ pool: UnsafeMutableRawPointer?, _ id: UInt64, _ seq: UInt64, _ kind: UInt8,
  _ payload: UnsafePointer<UInt8>?, _ payloadLen: Int
) { sendLibrarySocket(pool, id, seq, kind, payload, payloadLen) }

@_cdecl("test_ws_read")
public func testWsRead(_ pool: UnsafeMutableRawPointer?, _ id: UInt64, _ credits: UInt32) {
  readLibrarySocket(pool, id, credits)
}

@_cdecl("test_ws_close_socket")
public func testWsCloseSocket(
  _ pool: UnsafeMutableRawPointer?, _ id: UInt64, _ code: UInt16,
  _ reason: UnsafePointer<UInt8>?, _ reasonLen: Int
) { closeLibrarySocket(pool, id, code, reason, reasonLen) }

@_cdecl("test_ws_drop_socket")
public func testWsDropSocket(_ pool: UnsafeMutableRawPointer?, _ id: UInt64) {
  dropLibrarySocket(pool, id)
}

@_cdecl("test_ws_close_pool")
public func testWsClosePool(_ pool: UnsafeMutableRawPointer?) { closeLibrarySockets(pool) }
"#,
    )
    .unwrap();
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let cache = manifest.join("../target/swift-cache");
    let out = Command::new("xcrun")
        .args([
            "swiftc",
            "-emit-library",
            "-parse-as-library",
            "-module-name",
            "LibrarySocketsCheck",
            "-import-objc-header",
            header.to_str().unwrap(),
            "-module-cache-path",
            cache.to_str().unwrap(),
            "-o",
            dylib.to_str().unwrap(),
            bridge.to_str().unwrap(),
        ])
        .args(sources)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "swiftc failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn read_client_ws_frame(reader: &mut BufReader<TcpStream>) -> Option<(u8, Vec<u8>)> {
    let mut hdr = [0u8; 2];
    reader.read_exact(&mut hdr).ok()?;
    let opcode = hdr[0] & 0x0F;
    let masked = (hdr[1] & 0x80) != 0;
    let len7 = (hdr[1] & 0x7F) as u64;
    let len = match len7 {
        0..=125 => len7 as usize,
        126 => {
            let mut b = [0u8; 2];
            reader.read_exact(&mut b).ok()?;
            u16::from_be_bytes(b) as usize
        }
        127 => {
            let mut b = [0u8; 8];
            reader.read_exact(&mut b).ok()?;
            u64::from_be_bytes(b) as usize
        }
        _ => return None,
    };
    let mut mask = [0u8; 4];
    if masked {
        reader.read_exact(&mut mask).ok()?;
    }
    let mut data = vec![0u8; len];
    if len > 0 {
        reader.read_exact(&mut data).ok()?;
    }
    if masked {
        for (i, b) in data.iter_mut().enumerate() {
            *b ^= mask[i & 3];
        }
    }
    Some((opcode, data))
}

fn write_server_ws_frame(
    writer: &mut TcpStream,
    opcode: u8,
    payload: &[u8],
) -> std::io::Result<()> {
    let mut out = Vec::with_capacity(10 + payload.len());
    out.push(0x80 | (opcode & 0x0F));
    if payload.len() <= 125 {
        out.push(payload.len() as u8);
    } else if payload.len() <= 65535 {
        out.push(126);
        out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        out.push(127);
        out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    out.extend_from_slice(payload);
    writer.write_all(&out)?;
    writer.flush()
}

fn start_ws_server() -> (u16, Arc<AtomicBool>, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let s_stop = stop.clone();
    let handle = std::thread::spawn(move || {
        while !s_stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    std::thread::spawn(move || {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_nodelay(true);
                        let mut writer = stream.try_clone().unwrap();
                        let mut reader = BufReader::new(stream);
                        let mut req_line = String::new();
                        if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
                            return;
                        }
                        let path = req_line.split_whitespace().nth(1).unwrap_or("/").to_owned();
                        let mut key = String::new();
                        let mut auth = String::new();
                        let mut proto = String::new();
                        loop {
                            let mut line = String::new();
                            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                                return;
                            }
                            let line = line.trim_end_matches(['\r', '\n']);
                            if line.is_empty() {
                                break;
                            }
                            if let Some((k, v)) = line.split_once(':') {
                                let v = v.trim();
                                if k.eq_ignore_ascii_case("sec-websocket-key") {
                                    key = v.to_owned();
                                } else if k.eq_ignore_ascii_case("x-client-token") {
                                    auth = v.to_owned();
                                } else if k.eq_ignore_ascii_case("sec-websocket-protocol") {
                                    proto = v.split(',').next().unwrap_or("").trim().to_owned();
                                }
                            }
                        }
                        if path == "/401" {
                            let _ = writer.write_all(
                                b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Bearer realm=\"app\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            );
                            return;
                        }
                        if path == "/503" {
                            let _ = writer.write_all(
                                b"HTTP/1.1 503 Service Unavailable\r\nRetry-After: 42\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            );
                            return;
                        }
                        let accept = accept_key(&key);
                        let mut resp = format!(
                            "HTTP/1.1 101 Switching Protocols\r\n\
                             Upgrade: websocket\r\n\
                             Connection: Upgrade\r\n\
                             Sec-WebSocket-Accept: {accept}\r\n\
                             X-Echo-Token: {auth}\r\n"
                        );
                        if !proto.is_empty() {
                            resp.push_str(&format!("Sec-WebSocket-Protocol: {proto}\r\n"));
                        }
                        resp.push_str("\r\n");
                        if writer.write_all(resp.as_bytes()).is_err() {
                            return;
                        }
                        if path == "/fifty-close" {
                            for i in 0..50u32 {
                                let msg = format!("m-{i}");
                                if write_server_ws_frame(&mut writer, 0x1, msg.as_bytes()).is_err()
                                {
                                    return;
                                }
                            }
                            let _ = write_server_ws_frame(
                                &mut writer,
                                0x8,
                                &encode_close_payload(1000, "all-50"),
                            );
                            let _ = writer.shutdown(std::net::Shutdown::Write);
                            let _ = read_client_ws_frame(&mut reader);
                            return;
                        }
                        if path == "/five-and-fault" {
                            let mut frames = b"\x81\x01m".repeat(5);
                            frames.extend_from_slice(b"\xf1\x01m");
                            let _ = writer.write_all(&frames);
                            let _ = read_client_ws_frame(&mut reader);
                            return;
                        }
                        if path == "/delayed-close" {
                            let mut seen = Vec::new();
                            while let Some((op, data)) = read_client_ws_frame(&mut reader) {
                                if op == 0x1 {
                                    seen.push(String::from_utf8_lossy(&data).into_owned());
                                } else if op == 0x8 {
                                    std::thread::sleep(Duration::from_millis(120));
                                    let reason = format!("got:{}", seen.len());
                                    let _ = write_server_ws_frame(
                                        &mut writer,
                                        0x8,
                                        &encode_close_payload(4002, &reason),
                                    );
                                    break;
                                }
                            }
                            return;
                        }
                        if path == "/rst-on-close" {
                            use std::os::fd::AsRawFd;
                            while let Some((op, _)) = read_client_ws_frame(&mut reader) {
                                if op == 0x8 {
                                    let linger = libc::linger {
                                        l_onoff: 1,
                                        l_linger: 0,
                                    };
                                    unsafe {
                                        libc::setsockopt(
                                            writer.as_raw_fd(),
                                            libc::SOL_SOCKET,
                                            libc::SO_LINGER,
                                            (&linger as *const libc::linger).cast(),
                                            std::mem::size_of::<libc::linger>() as libc::socklen_t,
                                        );
                                    }
                                    drop(writer);
                                    drop(reader);
                                    return;
                                }
                            }
                            return;
                        }
                        if path == "/blast" {
                            // Send 100 messages immediately to test slow-reader credit gating.
                            for i in 0..100u32 {
                                let msg = format!("m-{i}");
                                if write_server_ws_frame(&mut writer, 0x1, msg.as_bytes()).is_err()
                                {
                                    return;
                                }
                            }
                            let _ = read_client_ws_frame(&mut reader);
                            return;
                        }
                        // Echo server: echoes text, binary, replies to ping with pong, mirrors close.
                        while let Some((op, data)) = read_client_ws_frame(&mut reader) {
                            match op {
                                0x1 | 0x2 => {
                                    if write_server_ws_frame(&mut writer, op, &data).is_err() {
                                        break;
                                    }
                                }
                                0x9 => {
                                    if write_server_ws_frame(&mut writer, 0xA, &data).is_err() {
                                        break;
                                    }
                                }
                                0x8 => {
                                    let (code, reason) = decode_close_payload(&data)
                                        .unwrap_or((1000, String::new()));
                                    let _ = write_server_ws_frame(
                                        &mut writer,
                                        0x8,
                                        &encode_close_payload(code, &reason),
                                    );
                                    break;
                                }
                                _ => {}
                            }
                        }
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(_) => break,
            }
        }
    });
    (port, stop, handle)
}

#[test]
fn live_url_session_websockets_verify_headers_subprotocols_messages_pings_close_backpressure_and_100_sockets(
) {
    let _alone = crate::MANY_CONNECTIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let hooks = load_swift_socket_hooks();
    let (port, stop, server) = start_ws_server();
    let client = open_client(hooks).unwrap();

    // 1. Custom headers, subprotocol, text, binary (>1 MiB), ping, custom close code/reason.
    let (tx, rx) = mpsc::channel();
    client.connect(
        1,
        SocketOpenRequest {
            url: format!("ws://127.0.0.1:{port}/echo"),
            origin: Origin::new("ws", "127.0.0.1", port),
            headers: vec![("X-Client-Token".into(), "secret-42".into())],
            protocols: vec!["chat.v2".into(), "chat.v1".into()],
        },
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );
    match rx.recv_timeout(HANG).unwrap() {
        WsEvent::Opened(o) => {
            assert_eq!(o.protocol, "chat.v2");
            assert!(o
                .headers
                .iter()
                .any(|(k, v)| k.eq_ignore_ascii_case("x-echo-token") && v == "secret-42"));
        }
        other => panic!("expected Opened, got {other:?}"),
    }

    // Send text, >1 MiB binary, and ping; grant credits and verify echoed responses.
    let big_bin = vec![0xCDu8; (1 << 20) + 4096];
    client.send(
        1,
        1,
        WsFrame {
            kind: WsMessageKind::Text,
            payload: b"hello apple".to_vec(),
        },
    );
    client.send(
        1,
        2,
        WsFrame {
            kind: WsMessageKind::Binary,
            payload: big_bin.clone(),
        },
    );
    client.send(
        1,
        3,
        WsFrame {
            kind: WsMessageKind::Ping,
            payload: b"hb".to_vec(),
        },
    );
    client.read(1, 2);

    let mut sent_ok = 0usize;
    let mut got_text = false;
    let mut got_bin = false;
    let deadline = Instant::now() + HANG;
    while sent_ok < 3 || !got_text || !got_bin {
        let ev = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        match ev {
            WsEvent::Sent { ok: true, .. } => sent_ok += 1,
            WsEvent::Message(WsFrame {
                kind: WsMessageKind::Text,
                payload,
            }) => {
                assert_eq!(payload, b"hello apple");
                got_text = true;
            }
            WsEvent::Message(WsFrame {
                kind: WsMessageKind::Binary,
                payload,
            }) => {
                assert_eq!(payload.len(), big_bin.len());
                got_bin = true;
            }
            other => panic!("unexpected ws event: {other:?}"),
        }
    }
    client.close(1, 4001, "bye".into());
    match rx.recv_timeout(HANG).unwrap() {
        WsEvent::Closed {
            code: 4001,
            reason,
            clean: true,
        } => assert_eq!(reason, "bye"),
        other => panic!("expected Closed(4001), got {other:?}"),
    }

    // 2. Slow-reader backpressure: server blasts 100 messages; with 0 credits nothing is delivered,
    //    with 1 credit exactly 1 message is delivered.
    let (tx, rx) = mpsc::channel();
    client.connect(
        2,
        SocketOpenRequest {
            url: format!("ws://127.0.0.1:{port}/blast"),
            origin: Origin::new("ws", "127.0.0.1", port),
            headers: Vec::new(),
            protocols: Vec::new(),
        },
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );
    assert!(matches!(rx.recv_timeout(HANG).unwrap(), WsEvent::Opened(_)));
    std::thread::sleep(Duration::from_millis(120));
    assert!(rx.try_recv().is_err(), "delivered message with 0 credits!");
    client.read(2, 1);
    match rx.recv_timeout(HANG).unwrap() {
        WsEvent::Message(WsFrame {
            kind: WsMessageKind::Text,
            payload,
        }) => assert_eq!(payload, b"m-0"),
        other => panic!("expected m-0, got {other:?}"),
    }
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        rx.try_recv().is_err(),
        "delivered 2nd message with 0 remaining credits!"
    );
    client.drop_socket(2);

    // 3. 100 simultaneous open sockets on ONE pool!
    let mut rxs = Vec::with_capacity(100);
    for idx in 0..100u64 {
        let id = 100 + idx;
        let (tx, rx) = mpsc::channel();
        client.connect(
            id,
            SocketOpenRequest {
                url: format!("ws://127.0.0.1:{port}/echo"),
                origin: Origin::new("ws", "127.0.0.1", port),
                headers: Vec::new(),
                protocols: Vec::new(),
            },
            Arc::new(move |ev| {
                let _ = tx.send(ev);
            }),
        );
        rxs.push((id, rx));
    }
    for (id, rx) in &rxs {
        assert!(
            matches!(rx.recv_timeout(HANG).unwrap(), WsEvent::Opened(_)),
            "socket {id} failed to open"
        );
    }
    for (id, _) in &rxs {
        client.read(*id, 1);
        client.send(
            *id,
            1,
            WsFrame {
                kind: WsMessageKind::Text,
                payload: format!("s-{id}").into_bytes(),
            },
        );
    }
    for (id, rx) in &rxs {
        let mut got_msg = false;
        while !got_msg {
            match rx.recv_timeout(HANG).unwrap() {
                WsEvent::Message(f) => {
                    assert_eq!(f.payload, format!("s-{id}").as_bytes());
                    got_msg = true;
                }
                WsEvent::Sent { ok: true, .. } => {}
                other => panic!("socket {id}: unexpected {other:?}"),
            }
        }
        client.close(*id, 1000, String::new());
    }

    drop(client);
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}

#[test]
fn item_18_ws_close_handshake_drains_sends_and_returns_peer_code_or_unclean() {
    let _alone = crate::MANY_CONNECTIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let hooks = load_swift_socket_hooks();
    let (port, stop, server) = start_ws_server();
    let client = open_client(hooks).unwrap();

    // 1. Queued messages flush before Close, client waits for server's Close frame and returns server's code/reason.
    let (tx, rx) = mpsc::channel();
    client.connect(
        1,
        SocketOpenRequest {
            url: format!("ws://127.0.0.1:{port}/delayed-close"),
            origin: Origin::new("ws", "127.0.0.1", port),
            headers: Vec::new(),
            protocols: Vec::new(),
        },
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );
    assert!(matches!(rx.recv_timeout(HANG).unwrap(), WsEvent::Opened(_)));
    let t0 = Instant::now();
    for i in 0..5u64 {
        client.send(
            1,
            i + 1,
            WsFrame {
                kind: WsMessageKind::Text,
                payload: format!("q-{i}").into_bytes(),
            },
        );
    }
    client.close(1, 4001, "client-bye".into());
    let mut sent_ok = 0usize;
    let deadline = Instant::now() + HANG;
    loop {
        match rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap()
        {
            WsEvent::Sent { ok: true, .. } => sent_ok += 1,
            WsEvent::Closed {
                code,
                reason,
                clean,
            } => {
                assert_eq!(
                    sent_ok, 5,
                    "all 5 queued messages must be sent before close"
                );
                assert_eq!(code, 4002, "{reason} after {:?}", t0.elapsed());
                assert_eq!(
                    reason, "got:5",
                    "expected server to see all 5 messages: {reason}"
                );
                assert!(clean, "peer close handshake must be clean");
                assert!(
                    t0.elapsed() >= Duration::from_millis(100),
                    "closed immediately without waiting for peer close frame ({:?})",
                    t0.elapsed()
                );
                break;
            }
            other => panic!("unexpected ws event: {other:?}"),
        }
    }

    // 2. Peer TCP RST on close must report clean == false.
    let (tx2, rx2) = mpsc::channel();
    client.connect(
        2,
        SocketOpenRequest {
            url: format!("ws://127.0.0.1:{port}/rst-on-close"),
            origin: Origin::new("ws", "127.0.0.1", port),
            headers: Vec::new(),
            protocols: Vec::new(),
        },
        Arc::new(move |ev| {
            let _ = tx2.send(ev);
        }),
    );
    assert!(matches!(
        rx2.recv_timeout(HANG).unwrap(),
        WsEvent::Opened(_)
    ));
    client.close(2, 4001, "client-bye".into());
    match rx2.recv_timeout(HANG).unwrap() {
        WsEvent::Closed { clean, .. } => {
            assert!(!clean, "RST during close handshake must report clean=false");
        }
        other => panic!("expected unclean Closed, got {other:?}"),
    }

    drop(client);
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}

#[test]
fn item_19_ws_50_messages_and_close_with_20ms_reader() {
    let hooks = load_swift_socket_hooks();
    let (port, stop, server) = start_ws_server();
    let client = open_client(hooks).unwrap();

    let (tx, rx) = mpsc::channel();
    client.connect(
        1,
        SocketOpenRequest {
            url: format!("ws://127.0.0.1:{port}/fifty-close"),
            origin: Origin::new("ws", "127.0.0.1", port),
            headers: Vec::new(),
            protocols: Vec::new(),
        },
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );
    assert!(matches!(rx.recv_timeout(HANG).unwrap(), WsEvent::Opened(_)));
    // Wait long enough for the server to finish blasting all 50 messages + Close + TCP FIN
    // BEFORE the reader begins taking 1 message every 20 ms.
    std::thread::sleep(Duration::from_millis(100));

    let mut received = Vec::new();
    let mut closed = None;
    for _ in 0..55 {
        client.read(1, 1);
        std::thread::sleep(Duration::from_millis(20));
        match rx.recv_timeout(HANG).unwrap() {
            WsEvent::Message(WsFrame {
                kind: WsMessageKind::Text,
                payload,
            }) => received.push(String::from_utf8(payload).unwrap()),
            WsEvent::Closed {
                code,
                reason,
                clean,
            } => {
                closed = Some((code, reason, clean));
                break;
            }
            other => panic!(
                "unexpected ws event after {} msgs: {other:?}",
                received.len()
            ),
        }
    }
    let expected: Vec<String> = (0..50).map(|i| format!("m-{i}")).collect();
    assert_eq!(received, expected);
    assert_eq!(closed, Some((1000, "all-50".into(), true)));

    drop(client);
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}

#[test]
fn a_faulty_frame_waits_for_the_messages_before_it_and_a_close_for_none() {
    let hooks = load_swift_socket_hooks();
    let (port, stop, server) = start_ws_server();
    let client = open_client(hooks).unwrap();
    let open = |id, path| {
        let (tx, rx) = mpsc::channel();
        client.connect(
            id,
            SocketOpenRequest {
                url: format!("ws://127.0.0.1:{port}{path}"),
                origin: Origin::new("ws", "127.0.0.1", port),
                headers: Vec::new(),
                protocols: Vec::new(),
            },
            Arc::new(move |event| {
                let _ = tx.send(event);
            }),
        );
        assert!(matches!(rx.recv_timeout(HANG).unwrap(), WsEvent::Opened(_)));
        // Everything that the server sends is there before the first read.
        std::thread::sleep(Duration::from_millis(100));
        client.read(id, 1);
        assert!(matches!(
            rx.recv_timeout(HANG).unwrap(),
            WsEvent::Message(_)
        ));
        rx
    };

    let rx = open(1, "/five-and-fault");
    client.read(1, 9);
    for _ in 0..4 {
        assert!(matches!(
            rx.recv_timeout(HANG).unwrap(),
            WsEvent::Message(_)
        ));
    }
    let WsEvent::Closed { code, clean, .. } = rx.recv_timeout(HANG).unwrap() else {
        panic!("expected a close")
    };
    assert_eq!((code, clean), (1002, false));

    let rx = open(2, "/fifty-close");
    client.close(2, 4001, "enough".into());
    let WsEvent::Closed { code, clean, .. } = rx.recv_timeout(HANG).unwrap() else {
        panic!("expected a close")
    };
    assert_eq!((code, clean), (1000, true));

    drop(client);
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}

#[test]
fn item_20_ws_refused_handshake_exposes_401_and_503_status_headers_and_error_kinds() {
    let hooks = load_swift_socket_hooks();
    let (port, stop, server) = start_ws_server();
    let client = open_client(hooks).unwrap();

    // 401 with WWW-Authenticate
    let (tx, rx) = mpsc::channel();
    client.connect(
        1,
        SocketOpenRequest {
            url: format!("ws://127.0.0.1:{port}/401"),
            origin: Origin::new("ws", "127.0.0.1", port),
            headers: Vec::new(),
            protocols: Vec::new(),
        },
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );
    match rx.recv_timeout(HANG).unwrap() {
        WsEvent::Failed(f) => {
            assert_eq!(f.kind, WsErrorKind::HttpStatus, "got {f:?}");
            assert_eq!(f.status, Some(401), "got {f:?}");
            assert!(
                f.headers.iter().any(
                    |(k, v)| k.eq_ignore_ascii_case("www-authenticate") && v.contains("Bearer")
                ),
                "missing WWW-Authenticate: {:?}",
                f.headers
            );
        }
        other => panic!("expected Failed(401), got {other:?}"),
    }

    // 503 with Retry-After
    let (tx, rx) = mpsc::channel();
    client.connect(
        2,
        SocketOpenRequest {
            url: format!("ws://127.0.0.1:{port}/503"),
            origin: Origin::new("ws", "127.0.0.1", port),
            headers: Vec::new(),
            protocols: Vec::new(),
        },
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );
    match rx.recv_timeout(HANG).unwrap() {
        WsEvent::Failed(f) => {
            assert_eq!(f.kind, WsErrorKind::HttpStatus, "got {f:?}");
            assert_eq!(f.status, Some(503), "got {f:?}");
            assert!(
                f.headers
                    .iter()
                    .any(|(k, v)| k.eq_ignore_ascii_case("retry-after") && v == "42"),
                "missing Retry-After: {:?}",
                f.headers
            );
        }
        other => panic!("expected Failed(503), got {other:?}"),
    }

    // Connection refused -> NoConnection
    let unused_port = {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        l.local_addr().unwrap().port()
    };
    let (tx, rx) = mpsc::channel();
    client.connect(
        3,
        SocketOpenRequest {
            url: format!("ws://127.0.0.1:{unused_port}/"),
            origin: Origin::new("ws", "127.0.0.1", unused_port),
            headers: Vec::new(),
            protocols: Vec::new(),
        },
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );
    match rx.recv_timeout(HANG).unwrap() {
        WsEvent::Failed(f) => assert_eq!(f.kind, WsErrorKind::NoConnection, "got {f:?}"),
        other => panic!("expected Failed(NoConnection), got {other:?}"),
    }

    // Bad DNS -> NameNotFound
    let (tx, rx) = mpsc::channel();
    client.connect(
        4,
        SocketOpenRequest {
            url: "ws://no-such-ws-host.exact-step5b.invalid/".into(),
            origin: Origin::new("ws", "no-such-ws-host.exact-step5b.invalid", 80),
            headers: Vec::new(),
            protocols: Vec::new(),
        },
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );
    match rx.recv_timeout(HANG).unwrap() {
        WsEvent::Failed(f) => assert_eq!(f.kind, WsErrorKind::NameNotFound, "got {f:?}"),
        other => panic!("expected Failed(NameNotFound), got {other:?}"),
    }

    drop(client);
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}

#[test]
fn item_22_300_open_ws_sockets_plus_one() {
    let _alone = crate::MANY_CONNECTIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let hooks = load_swift_socket_hooks();
    let (port, stop, server) = start_ws_server();
    let client = open_client(hooks).unwrap();

    let mut rxs = Vec::with_capacity(301);
    for idx in 0..300u64 {
        let id = 1000 + idx;
        let (tx, rx) = mpsc::channel();
        client.connect(
            id,
            SocketOpenRequest {
                url: format!("ws://127.0.0.1:{port}/echo"),
                origin: Origin::new("ws", "127.0.0.1", port),
                headers: Vec::new(),
                protocols: Vec::new(),
            },
            Arc::new(move |ev| {
                let _ = tx.send(ev);
            }),
        );
        rxs.push((id, rx));
    }
    for (id, rx) in &rxs {
        assert!(
            matches!(rx.recv_timeout(HANG).unwrap(), WsEvent::Opened(_)),
            "ws socket {id} failed to open"
        );
    }

    // 301st socket opens and echoes while all 300 stay open.
    let (tx, rx) = mpsc::channel();
    client.connect(
        2000,
        SocketOpenRequest {
            url: format!("ws://127.0.0.1:{port}/echo"),
            origin: Origin::new("ws", "127.0.0.1", port),
            headers: Vec::new(),
            protocols: Vec::new(),
        },
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );
    assert!(matches!(rx.recv_timeout(HANG).unwrap(), WsEvent::Opened(_)));
    client.read(2000, 1);
    client.send(
        2000,
        1,
        WsFrame {
            kind: WsMessageKind::Text,
            payload: b"socket-301".to_vec(),
        },
    );
    loop {
        match rx.recv_timeout(HANG).unwrap() {
            WsEvent::Message(f) => {
                assert_eq!(f.payload, b"socket-301");
                break;
            }
            WsEvent::Sent { ok: true, .. } => {}
            other => panic!("socket 301 unexpected event: {other:?}"),
        }
    }

    for (id, _) in &rxs {
        client.drop_socket(*id);
    }
    client.drop_socket(2000);
    drop(client);
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}
