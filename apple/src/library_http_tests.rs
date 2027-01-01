//! Live `URLSession` verification of `apple/native-views/LibraryHttp.swift` on macOS:
//! connection pooling, 200 concurrent requests, redirects, write-at-most-once, timeouts,
//! streaming replies with slow-reader backpressure, full-duplex streaming uploads, direct file
//! uploads & downloads, and background `URLSession` transfers surviving relaunch.
use super::*;
use exact_grants::{policy::AppGrantPolicy, GrantSet, HttpMethod, Origin};
use exact_service_authority::CapSecSession;
use exact_service_http::{
    HeadOutcome, HopBody, HopDest, HopEvent, HopRequest, HopTimeout, HttpExchange,
};
use std::{
    ffi::CString,
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// Stops a test that hangs; it is not part of what a test checks.
pub(super) const HANG: Duration = Duration::from_secs(60);

#[derive(Clone, Copy)]
pub(super) struct SwiftHooks {
    pub(super) default: Hooks,
    pub(super) short_idle: Hooks,
    pub(super) transfers: ExactLibraryTransferHooks,
    pub(super) test_bg_session_reopen:
        unsafe extern "C" fn(*const u8, usize, *const u8, usize, *const u8, usize) -> bool,
    pub(super) test_bg_session_wake:
        unsafe extern "C" fn(*const u8, usize, *const u8, usize) -> bool,
}

pub(super) fn load_swift_hooks() -> SwiftHooks {
    let sources = [
        "LibraryHttp.swift",
        "../transport/RequestProof.swift",
        "LibraryHttpTransfers.swift",
    ];
    let sym = crate::swift_test_library::load("library-http", &sources, compile_swift_hooks);
    let http = ExactLibraryHttpHooks {
        open: unsafe { std::mem::transmute(sym("test_library_http_open")) },
        start: unsafe { std::mem::transmute(sym("test_library_http_start")) },
        read_next: unsafe { std::mem::transmute(sym("test_library_http_read_next")) },
        push_body: unsafe { std::mem::transmute(sym("test_library_http_push_body")) },
        cancel: unsafe { std::mem::transmute(sym("test_library_http_cancel")) },
        close: unsafe { std::mem::transmute(sym("test_library_http_close")) },
    };
    let short_http = ExactLibraryHttpHooks {
        open: unsafe { std::mem::transmute(sym("test_library_http_open_short_idle")) },
        ..http
    };
    let transfers = ExactLibraryTransferHooks {
        open: unsafe { std::mem::transmute(sym("test_library_transfer_open")) },
        start: unsafe { std::mem::transmute(sym("test_library_transfer_start")) },
        list: unsafe { std::mem::transmute(sym("test_library_transfer_list")) },
        status: unsafe { std::mem::transmute(sym("test_library_transfer_status")) },
        cancel: unsafe { std::mem::transmute(sym("test_library_transfer_cancel")) },
        forget: unsafe { std::mem::transmute(sym("test_library_transfer_forget")) },
        close: unsafe { std::mem::transmute(sym("test_library_transfer_close")) },
    };
    let test_bg_session_wake: unsafe extern "C" fn(*const u8, usize, *const u8, usize) -> bool =
        unsafe { std::mem::transmute(sym("test_bg_session_wake")) };
    SwiftHooks {
        default: Hooks {
            http,
            transfers: Some(transfers),
        },
        short_idle: Hooks {
            http: short_http,
            transfers: Some(transfers),
        },
        transfers,
        test_bg_session_reopen: unsafe { std::mem::transmute(sym("test_bg_session_reopen")) },
        test_bg_session_wake,
    }
}

fn compile_swift_hooks(dir: &Path, sources: &[PathBuf], dylib: &Path) {
    let header = dir.join("Bridge.h");
    std::fs::write(
        &header,
        r#"#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
typedef struct ExactLibraryHttpHooks {
  void *(*open)(void *, void (*)(void *, uint64_t, uint8_t, uint16_t, const uint8_t *, size_t, uint64_t), void (*)(void *));
  void (*start)(void *, uint64_t, const uint8_t *, size_t, uint8_t, const uint8_t *, size_t, uint64_t, int64_t, uint8_t, const uint8_t *, size_t, uint8_t, uint64_t);
  void (*read_next)(void *, uint64_t);
  void (*push_body)(void *, uint64_t, const uint8_t *, size_t, bool);
  void (*cancel)(void *, uint64_t);
  void (*close)(void *);
} ExactLibraryHttpHooks;
typedef struct ExactLibraryTransferHooks {
  void *(*open)(const uint8_t *, size_t, const uint8_t *, size_t, void *, void (*)(void *, const uint8_t *, size_t), void (*)(void *));
  void (*start)(void *, const uint8_t *, size_t, void *, void (*)(void *, bool, const uint8_t *, size_t));
  void (*list)(void *, void *, void (*)(void *, bool, const uint8_t *, size_t));
  void (*status)(void *, const uint8_t *, size_t, void *, void (*)(void *, bool, const uint8_t *, size_t));
  bool (*cancel)(void *, const uint8_t *, size_t);
  bool (*forget)(void *, const uint8_t *, size_t);
  void (*close)(void *);
} ExactLibraryTransferHooks;
bool exact_library_http_install(void *, const ExactLibraryHttpHooks *, const ExactLibraryTransferHooks *, const uint8_t *, size_t, const uint8_t *, size_t);
"#,
    )
    .unwrap();
    let bridge = dir.join("Bridge.swift");
    std::fs::write(
        &bridge,
        r#"import Foundation

@_cdecl("exact_library_http_install")
public func exactLibraryHttpInstallStub(
  _ worker: UnsafeMutableRawPointer?,
  _ http: UnsafePointer<ExactLibraryHttpHooks>?,
  _ transfers: UnsafePointer<ExactLibraryTransferHooks>?,
  _ dataDir: UnsafePointer<UInt8>?, _ dataLen: Int,
  _ cachesDir: UnsafePointer<UInt8>?, _ cachesLen: Int
) -> Bool { true }

@_cdecl("test_library_http_open")
public func testLibraryHttpOpen(
  _ ctx: UnsafeMutableRawPointer?,
  _ onEvent: (@convention(c) (UnsafeMutableRawPointer?, UInt64, UInt8, UInt16, UnsafePointer<UInt8>?, Int, UInt64) -> Void)?,
  _ release: (@convention(c) (UnsafeMutableRawPointer?) -> Void)?
) -> UnsafeMutableRawPointer? {
  openLibraryHTTP(ctx, onEvent, release)
}

@_cdecl("test_library_http_open_short_idle")
public func testLibraryHttpOpenShortIdle(
  _ ctx: UnsafeMutableRawPointer?,
  _ onEvent: (@convention(c) (UnsafeMutableRawPointer?, UInt64, UInt8, UInt16, UnsafePointer<UInt8>?, Int, UInt64) -> Void)?,
  _ release: (@convention(c) (UnsafeMutableRawPointer?) -> Void)?
) -> UnsafeMutableRawPointer? {
  guard let onEvent, let release else { return nil }
  let pool = LibraryHttpPool(context: ctx, onEvent: onEvent, release: release, idleTimeout: 0.4)
  return Unmanaged.passRetained(pool).toOpaque()
}

@_cdecl("test_library_http_start")
public func testLibraryHttpStart(
  _ pool: UnsafeMutableRawPointer?, _ id: UInt64,
  _ head: UnsafePointer<UInt8>?, _ headLen: Int,
  _ bodyKind: UInt8, _ body: UnsafePointer<UInt8>?, _ bodyLen: Int,
  _ bodyStart: UInt64, _ bodyLenOpt: Int64,
  _ destKind: UInt8, _ destPath: UnsafePointer<UInt8>?, _ destPathLen: Int,
  _ timeoutKind: UInt8, _ timeoutMs: UInt64
) {
  startLibraryHTTP(pool, id, head, headLen, bodyKind, body, bodyLen, bodyStart, bodyLenOpt, destKind, destPath, destPathLen, timeoutKind, timeoutMs)
}

@_cdecl("test_library_http_read_next")
public func testLibraryHttpReadNext(_ pool: UnsafeMutableRawPointer?, _ id: UInt64) {
  readNextLibraryHTTP(pool, id)
}

@_cdecl("test_library_http_push_body")
public func testLibraryHttpPushBody(
  _ pool: UnsafeMutableRawPointer?, _ id: UInt64,
  _ data: UnsafePointer<UInt8>?, _ dataLen: Int, _ eof: Bool
) {
  pushBodyLibraryHTTP(pool, id, data, dataLen, eof)
}

@_cdecl("test_library_http_cancel")
public func testLibraryHttpCancel(_ pool: UnsafeMutableRawPointer?, _ id: UInt64) {
  cancelLibraryHTTP(pool, id)
}

@_cdecl("test_library_http_close")
public func testLibraryHttpClose(_ pool: UnsafeMutableRawPointer?) {
  closeLibraryHTTP(pool)
}

@_cdecl("test_library_transfer_open")
public func testLibraryTransferOpen(
  _ id: UnsafePointer<UInt8>?, _ idLen: Int,
  _ dir: UnsafePointer<UInt8>?, _ dirLen: Int,
  _ ctx: UnsafeMutableRawPointer?,
  _ onUpdate: (@convention(c) (UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, Int) -> Void)?,
  _ release: (@convention(c) (UnsafeMutableRawPointer?) -> Void)?
) -> UnsafeMutableRawPointer? {
  openLibraryTransfers(id, idLen, dir, dirLen, ctx, onUpdate, release)
}

@_cdecl("test_library_transfer_start")
public func testLibraryTransferStart(
  _ mgr: UnsafeMutableRawPointer?,
  _ spec: UnsafePointer<UInt8>?, _ specLen: Int,
  _ outCtx: UnsafeMutableRawPointer?,
  _ outCb: (@convention(c) (UnsafeMutableRawPointer?, Bool, UnsafePointer<UInt8>?, Int) -> Void)?
) {
  startLibraryTransfer(mgr, spec, specLen, outCtx, outCb)
}

@_cdecl("test_library_transfer_list")
public func testLibraryTransferList(
  _ mgr: UnsafeMutableRawPointer?,
  _ outCtx: UnsafeMutableRawPointer?,
  _ outCb: (@convention(c) (UnsafeMutableRawPointer?, Bool, UnsafePointer<UInt8>?, Int) -> Void)?
) {
  listLibraryTransfers(mgr, outCtx, outCb)
}

@_cdecl("test_library_transfer_status")
public func testLibraryTransferStatus(
  _ mgr: UnsafeMutableRawPointer?,
  _ id: UnsafePointer<UInt8>?, _ idLen: Int,
  _ outCtx: UnsafeMutableRawPointer?,
  _ outCb: (@convention(c) (UnsafeMutableRawPointer?, Bool, UnsafePointer<UInt8>?, Int) -> Void)?
) {
  statusLibraryTransfer(mgr, id, idLen, outCtx, outCb)
}

@_cdecl("test_library_transfer_cancel")
public func testLibraryTransferCancel(
  _ mgr: UnsafeMutableRawPointer?, _ id: UnsafePointer<UInt8>?, _ idLen: Int
) -> Bool {
  cancelLibraryTransfer(mgr, id, idLen)
}

@_cdecl("test_library_transfer_forget")
public func testLibraryTransferForget(
  _ mgr: UnsafeMutableRawPointer?, _ id: UnsafePointer<UInt8>?, _ idLen: Int
) -> Bool {
  forgetLibraryTransfer(mgr, id, idLen)
}

@_cdecl("test_library_transfer_close")
public func testLibraryTransferClose(_ mgr: UnsafeMutableRawPointer?) {
  closeLibraryTransfers(mgr)
}

@_cdecl("test_bg_session_wake")
public func testBgSessionWake(
  _ idPtr: UnsafePointer<UInt8>?, _ idLen: Int,
  _ dirPtr: UnsafePointer<UInt8>?, _ dirLen: Int
) -> Bool {
  let id = String(decoding: UnsafeBufferPointer(start: idPtr, count: idLen), as: UTF8.self)
  let dir = String(decoding: UnsafeBufferPointer(start: dirPtr, count: dirLen), as: UTF8.self)
  let owner = NSObject()
  let host = ExactLibraryTransfersHost.attached(to: owner)
  let doneSem = DispatchSemaphore(value: 0)
  var wakeRan = false
  var completed = false
  host.handleBackgroundURLSession(
    identifier: id,
    storeDir: dir,
    completionHandler: {
      completed = true
      doneSem.signal()
    },
    wakeLibrary: { _, mgr, done in
      wakeRan = true
      // Trigger urlSessionDidFinishEvents hook directly as iOS does after delivering session events.
      mgr.urlSessionDidFinishEvents(forBackgroundURLSession: URLSession.shared)
      done()
    })
  _ = doneSem.wait(timeout: .now() + .seconds(5))
  let warmId = id + ".warm"
  let listen: LibraryBackgroundTransferManager.OnUpdate = { _, _, _ in }
  let (warmMgr, window) = host.open(identifier: warmId, storeDir: dir, onUpdate: listen)
  var warmAttached = false
  host.handleBackgroundURLSession(
    identifier: warmId,
    storeDir: dir,
    completionHandler: { warmAttached = true },
    wakeLibrary: { _, _, _ in wakeRan = false })
  let (again, other) = host.open(identifier: warmId, storeDir: dir)
  let foundWarm = again === warmMgr
  warmMgr.releaseOwner(listenerId: other)
  warmMgr.releaseOwner(listenerId: window)
  _ = (completed, warmAttached)
  return wakeRan && foundWarm
}

/// Whether a second window can still start transfers after those of a closed window have ended.
@_cdecl("test_bg_session_reopen")
public func testBgSessionReopen(
  _ idPtr: UnsafePointer<UInt8>?, _ idLen: Int,
  _ dirPtr: UnsafePointer<UInt8>?, _ dirLen: Int,
  _ urlPtr: UnsafePointer<UInt8>?, _ urlLen: Int
) -> Bool {
  let id = String(decoding: UnsafeBufferPointer(start: idPtr, count: idLen), as: UTF8.self)
  let dir = String(decoding: UnsafeBufferPointer(start: dirPtr, count: dirLen), as: UTF8.self)
  let url = String(decoding: UnsafeBufferPointer(start: urlPtr, count: urlLen), as: UTF8.self)
  let host = ExactLibraryTransfersHost.attached(to: NSObject())
  func started(_ name: String) -> (LibraryBackgroundTransferManager, UInt64)? {
    let (manager, token) = host.open(identifier: id, storeDir: dir)
    let outcome = manager.start(
      id: name, direction: "download", method: "GET", url: url + name, headers: [],
      filePath: dir + "/" + name)
    guard case .ok = outcome else { return nil }
    return (manager, token)
  }
  func finishes(_ manager: LibraryBackgroundTransferManager, _ name: String) -> Bool {
    for _ in 0..<1000 {
      let status = manager.statusJSON(id: name).map { String(decoding: $0, as: UTF8.self) }
      if status?.contains("completed") == true { return true }
      Thread.sleep(forTimeInterval: 0.01)
    }
    return false
  }
  guard let (first, token) = started("held") else { return false }
  first.releaseOwner(listenerId: token)
  guard let (second, token) = started("answered"), second.cancel(id: "held") else { return false }
  defer { second.releaseOwner(listenerId: token) }
  guard finishes(second, "answered") else { return false }
  // A session that was closed becomes invalid on its own queue after its last transfer.
  Thread.sleep(forTimeInterval: 0.3)
  guard let (third, token) = started("later") else { return false }
  defer { third.releaseOwner(listenerId: token) }
  return finishes(third, "later")
}
"#,
    )
    .unwrap();
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let cache = manifest.join("../target/swift-cache");
    let out = Command::new("xcrun")
        .args([
            "swiftc",
            "-D",
            "EXACT_BENCH_CA",
            "-emit-library",
            "-parse-as-library",
            "-module-name",
            "LibraryHttpCheck",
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

pub(super) struct WholeReply {
    pub(super) status: u16,
    pub(super) headers: Vec<(String, String)>,
    pub(super) body: Vec<u8>,
}

/// Helper that drains one streaming `HopRequest` through `AsyncHttpClient::start` + `read_next`.
pub(super) fn collect_hop(
    client: &Arc<dyn AsyncHttpClient>,
    id: u64,
    req: HopRequest,
    timeout: Duration,
) -> Result<WholeReply, HopError> {
    let (tx, rx) = mpsc::channel();
    client.start(
        id,
        req,
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );
    let mut status = 0u16;
    let mut headers = Vec::new();
    let mut body = Vec::new();
    let deadline = Instant::now() + timeout;
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        let ev = rx
            .recv_timeout(rem)
            .map_err(|_| HopError::new(NetErrorKind::Timeout, "timed out waiting for hop event"))?;
        match ev {
            HopEvent::Head {
                status: st,
                headers: h,
            } => {
                status = st;
                headers = h;
            }
            HopEvent::Chunk { bytes, done } => {
                body.extend_from_slice(&bytes);
                if done {
                    return Ok(WholeReply {
                        status,
                        headers,
                        body,
                    });
                }
                client.read_next(id);
            }
            HopEvent::Failed(err) => return Err(err),
            HopEvent::FileDone { .. } | HopEvent::BodyWant { .. } | HopEvent::Progress { .. } => {}
        }
    }
}

#[test]
fn a_redirected_compiled_write_cannot_be_unsent() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let closed = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let target = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let location = target.clone();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(HANG)).unwrap();
        let mut reader = BufReader::new(stream);
        let (method, _, _, body) = read_http_request(&mut reader).unwrap();
        assert_eq!(method, "POST");
        assert_eq!(body, b"payload");
        write!(reader.get_mut(), "HTTP/1.1 307 Temporary Redirect\r\nLocation: {location}/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
    });
    let policy = AppGrantPolicy {
        app: GrantSet::parse(&format!("net.fetch {origin}\nnet.fetch {target}")).unwrap(),
        ..AppGrantPolicy::empty()
    }
    .resolve(&Default::default())
    .unwrap();
    let mut exchange = HttpExchange::new(
        CapSecSession::new(Arc::new(policy)),
        exact_grants::policy::APP_PRINCIPAL,
        format!("{origin}/"),
        "POST",
        vec![],
        HopBody::from_bytes(b"payload".to_vec()),
        HopDest::Stream,
        None,
        HopTimeout::Idle,
    )
    .unwrap();
    let client = load_swift_hooks().default.open_client().unwrap();
    let mut first = exchange.next_hop().unwrap();
    let reply = collect_hop(&client, 1, first.request.clone(), HANG).unwrap();
    assert_eq!(
        exchange
            .accept_head(&mut first, reply.status, reply.headers)
            .unwrap(),
        HeadOutcome::Redirect
    );
    let next = exchange.next_hop().unwrap();
    let error = match collect_hop(&client, 2, next.request.clone(), HANG) {
        Err(error) => error,
        Ok(_) => panic!("the redirect target is closed"),
    };
    assert_eq!(error.kind, NetErrorKind::Unsent);
    assert_eq!(
        exchange.fail_hop(&next, error).0,
        NetErrorKind::NoConnection
    );
    server.join().unwrap();
}

#[test]
fn live_url_session_pool_verifies_reuse_redirects_writes_and_timeouts() {
    let _alone = crate::MANY_CONNECTIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let hooks = load_swift_hooks();
    verify_pooled_200_concurrent_and_large_reply(&hooks);
    verify_redirects_and_write_at_most_once(&hooks);
    verify_timeouts_idle_vs_trickle_vs_limit_vs_none(&hooks);
}

#[test]
fn live_url_session_streaming_backpressure_full_duplex_files_and_background_transfers() {
    let hooks = load_swift_hooks();
    verify_streaming_reply_and_slow_reader_backpressure(&hooks);
    verify_full_duplex_streaming_upload(&hooks);
    verify_direct_file_upload_and_download(&hooks);
    verify_background_transfers_survive_relaunch(&hooks);
}

pub(super) fn read_http_request(
    reader: &mut BufReader<TcpStream>,
) -> Option<(String, String, Vec<(String, String)>, Vec<u8>)> {
    let mut line = String::new();
    if reader.read_line(&mut line).ok()? == 0 {
        return None;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_owned();
    let path = parts.next()?.to_owned();
    let mut headers = Vec::new();
    let mut len = 0usize;
    let mut chunked = false;
    loop {
        let mut h = String::new();
        reader.read_line(&mut h).ok()?;
        let h = h.trim_end_matches(['\r', '\n']);
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            let v = v.trim().to_owned();
            if k.eq_ignore_ascii_case("content-length") {
                len = v.parse().unwrap_or(0);
            } else if k.eq_ignore_ascii_case("transfer-encoding")
                && v.to_ascii_lowercase().contains("chunked")
            {
                chunked = true;
            }
            headers.push((k.trim().to_owned(), v));
        }
    }
    let mut body = Vec::new();
    if chunked {
        loop {
            let mut sz_line = String::new();
            reader.read_line(&mut sz_line).ok()?;
            let sz =
                usize::from_str_radix(sz_line.trim().split(';').next().unwrap_or("0"), 16).ok()?;
            if sz == 0 {
                let mut tail = String::new();
                let _ = reader.read_line(&mut tail);
                break;
            }
            let start = body.len();
            body.resize(start + sz, 0);
            reader.read_exact(&mut body[start..]).ok()?;
            let mut crlf = [0u8; 2];
            reader.read_exact(&mut crlf).ok()?;
        }
    } else if len > 0 {
        body.resize(len, 0);
        reader.read_exact(&mut body).ok()?;
    }
    Some((method, path, headers, body))
}

fn verify_pooled_200_concurrent_and_large_reply(hooks: &SwiftHooks) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let accepted = Arc::new(AtomicUsize::new(0));
    let s_stop = stop.clone();
    let s_acc = accepted.clone();
    let held = Arc::new(std::sync::Barrier::new(100));
    let server = std::thread::spawn(move || {
        while !s_stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    s_acc.fetch_add(1, Ordering::SeqCst);
                    let s_held = held.clone();
                    std::thread::spawn(move || {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(HANG));
                        let mut writer = stream.try_clone().unwrap();
                        let mut reader = BufReader::new(stream);
                        while let Some((_, path, _, _)) = read_http_request(&mut reader) {
                            if path == "/held" {
                                s_held.wait();
                                if writer
                                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                                    .is_err()
                                {
                                    break;
                                }
                            } else if path == "/big" {
                                let big = vec![b'A'; (16 << 20) + 8192];
                                let head = format!(
                                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                                    big.len()
                                );
                                if writer.write_all(head.as_bytes()).is_err()
                                    || writer.write_all(&big).is_err()
                                {
                                    break;
                                }
                            } else if path == "/cookies" {
                                let reply = "HTTP/1.1 200 OK\r\nSet-Cookie: a=1; Expires=Wed, 21 Oct 2026 07:28:00 GMT\r\nSet-Cookie: b=2; Path=/\r\nContent-Length: 2\r\n\r\nok";
                                if writer.write_all(reply.as_bytes()).is_err() {
                                    break;
                                }
                            } else {
                                let reply = format!(
                                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{path}",
                                    path.len()
                                );
                                if writer.write_all(reply.as_bytes()).is_err() {
                                    break;
                                }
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

    let client = hooks.default.open_client().unwrap();
    let mut threads = Vec::new();
    for i in 0..200u64 {
        let c = client.clone();
        threads.push(std::thread::spawn(move || {
            let reply = collect_hop(
                &c,
                i + 1,
                HopRequest {
                    url: format!("http://127.0.0.1:{port}/r/{i}"),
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
                HANG,
            )
            .unwrap();
            assert_eq!(reply.status, 200);
            assert_eq!(reply.body, format!("/r/{i}").as_bytes());
        }));
    }
    for t in threads {
        t.join().unwrap();
    }
    let conns_after_burst = accepted.load(Ordering::SeqCst);
    assert!(
        conns_after_burst > 0,
        "expected at least 1 accepted TCP socket"
    );
    // Subsequent sequential requests must reuse existing keep-alive sockets without opening new ones.
    for i in 0..20u64 {
        let reply = collect_hop(
            &client,
            1000 + i,
            HopRequest {
                url: format!("http://127.0.0.1:{port}/seq/{i}"),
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
            HANG,
        )
        .unwrap();
        assert_eq!(reply.status, 200);
        assert_eq!(reply.body, format!("/seq/{i}").as_bytes());
    }
    let conns_after_seq = accepted.load(Ordering::SeqCst);
    assert_eq!(
        conns_after_seq, conns_after_burst,
        "expected keep-alive reuse across 20 sequential requests (burst={conns_after_burst}, after_seq={conns_after_seq})"
    );

    // 100 concurrent held requests complete together on HTTP/1.1 pool.
    let mut held_threads = Vec::new();
    for id in 400..500u64 {
        let c = client.clone();
        held_threads.push(std::thread::spawn(move || {
            let r = collect_hop(
                &c,
                id,
                HopRequest {
                    url: format!("http://127.0.0.1:{port}/held"),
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
                HANG,
            )
            .unwrap();
            assert_eq!(r.status, 200);
        }));
    }
    for t in held_threads {
        t.join().unwrap();
    }

    // >16 MiB reply succeeds without truncation.
    let big = collect_hop(
        &client,
        300,
        HopRequest {
            url: format!("http://127.0.0.1:{port}/big"),
            origin: Origin::new("http", "127.0.0.1", port),
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: HopBody::Empty,
            dest: HopDest::Stream,
            timeout: HopTimeout::None,
            writes: false,
            report_progress: false,
            tag: 0,
        },
        HANG,
    )
    .unwrap();
    assert_eq!(big.status, 200);
    assert_eq!(big.body.len(), (16 << 20) + 8192);

    // Multiple Set-Cookie headers with Expires commas arrive split cleanly.
    let cookies_reply = collect_hop(
        &client,
        301,
        HopRequest {
            url: format!("http://127.0.0.1:{port}/cookies"),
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
        HANG,
    )
    .unwrap();
    let cookies: Vec<_> = cookies_reply
        .headers
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie"))
        .map(|(_, v)| v.as_str())
        .collect();
    assert_eq!(
        cookies,
        vec!["a=1; Expires=Wed, 21 Oct 2026 07:28:00 GMT", "b=2; Path=/"]
    );

    drop(client);
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}

fn verify_redirects_and_write_at_most_once(hooks: &SwiftHooks) {
    let listener_a = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port_a = listener_a.local_addr().unwrap().port();
    let listener_b = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port_b = listener_b.local_addr().unwrap().port();
    let b_hits = Arc::new(AtomicUsize::new(0));
    let b_auth = Arc::new(Mutex::new(None::<String>));

    let b_hits_s = b_hits.clone();
    let b_auth_s = b_auth.clone();
    listener_b.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_b = stop.clone();
    let server_b = std::thread::spawn(move || {
        while !stop_b.load(Ordering::Relaxed) {
            match listener_b.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let mut writer = stream.try_clone().unwrap();
                    let mut reader = BufReader::new(stream);
                    if let Some((_, _, headers, _)) = read_http_request(&mut reader) {
                        b_hits_s.fetch_add(1, Ordering::SeqCst);
                        *b_auth_s.lock().unwrap() = headers
                            .iter()
                            .find(|(k, _)| k.eq_ignore_ascii_case("authorization"))
                            .map(|(_, v)| v.clone());
                        let _ = writer.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nfinal",
                        );
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(_) => break,
            }
        }
    });

    let write_hits = Arc::new(Mutex::new(BTreeMap::<String, usize>::new()));
    let write_hits_s = write_hits.clone();
    listener_a.set_nonblocking(true).unwrap();
    let stop_a = stop.clone();
    let server_a = std::thread::spawn(move || {
        while !stop_a.load(Ordering::Relaxed) {
            match listener_a.accept() {
                Ok((stream, _)) => {
                    let wh = write_hits_s.clone();
                    std::thread::spawn(move || {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(HANG));
                        let mut writer = stream.try_clone().unwrap();
                        let mut reader = BufReader::new(stream);
                        while let Some((method, path, _, _)) = read_http_request(&mut reader) {
                            if path == "/redirect" {
                                let reply = format!(
                                    "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port_b}/final\r\nContent-Length: 0\r\n\r\n"
                                );
                                if writer.write_all(reply.as_bytes()).is_err() {
                                    break;
                                }
                            } else if path == "/warm" {
                                if writer
                                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nwarm")
                                    .is_err()
                                {
                                    break;
                                }
                            } else if path.starts_with("/drop/") {
                                *wh.lock().unwrap().entry(path).or_default() += 1;
                                break;
                            } else {
                                let _ = writer.write_all(
                                    format!(
                                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{method}",
                                        method.len()
                                    )
                                    .as_bytes(),
                                );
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

    let client = hooks.default.open_client().unwrap();

    // 1. Direct client returns 302 without following redirect to server B.
    let r = collect_hop(
        &client,
        1,
        HopRequest {
            url: format!("http://127.0.0.1:{port_a}/redirect"),
            origin: Origin::new("http", "127.0.0.1", port_a),
            method: HttpMethod::Get,
            headers: vec![("authorization".into(), "Bearer secret".into())],
            body: HopBody::Empty,
            dest: HopDest::Stream,
            timeout: HopTimeout::Idle,
            writes: false,
            report_progress: false,
            tag: 0,
        },
        HANG,
    )
    .unwrap();
    assert_eq!(r.status, 302);
    assert_eq!(b_hits.load(Ordering::SeqCst), 0);

    // 2. Through HttpExchange, redirect strips cross-origin Authorization.
    let grants =
        format!("net.fetch http://127.0.0.1:{port_a}\nnet.fetch http://127.0.0.1:{port_b}");
    let policy = AppGrantPolicy {
        app: GrantSet::parse(&grants).unwrap(),
        ..AppGrantPolicy::empty()
    }
    .resolve(&Default::default())
    .unwrap();
    let session = CapSecSession::new(Arc::new(policy));
    let mut exchange = HttpExchange::new(
        session,
        exact_grants::policy::APP_PRINCIPAL,
        format!("http://127.0.0.1:{port_a}/redirect"),
        "GET",
        vec![("authorization".into(), "Bearer secret".into())],
        HopBody::Empty,
        HopDest::Stream,
        None,
        HopTimeout::Idle,
    )
    .unwrap();
    let mut next_id = 10u64;
    let final_reply = loop {
        let mut admitted = exchange.next_hop().unwrap();
        next_id += 1;
        let reply = collect_hop(&client, next_id, admitted.request.clone(), HANG).unwrap();
        match exchange
            .accept_head(&mut admitted, reply.status, reply.headers.clone())
            .unwrap()
        {
            HeadOutcome::Final { .. } => break reply,
            HeadOutcome::Redirect => continue,
        }
    };
    assert_eq!(final_reply.status, 200);
    assert_eq!(final_reply.body, b"final");
    assert_eq!(b_hits.load(Ordering::SeqCst), 1);
    assert_eq!(*b_auth.lock().unwrap(), None);

    // 3. Writes over a reused connection closed by the server are never retried.
    for (idx, (method, body)) in [
        (HttpMethod::Post, b"payload".as_slice()),
        (HttpMethod::Post, b"".as_slice()),
        (HttpMethod::Put, b"payload".as_slice()),
        (HttpMethod::Put, b"".as_slice()),
        (HttpMethod::Patch, b"p".as_slice()),
        (HttpMethod::Delete, b"".as_slice()),
    ]
    .into_iter()
    .enumerate()
    {
        let warm = collect_hop(
            &client,
            100 + idx as u64 * 2,
            HopRequest {
                url: format!("http://127.0.0.1:{port_a}/warm"),
                origin: Origin::new("http", "127.0.0.1", port_a),
                method: HttpMethod::Get,
                headers: Vec::new(),
                body: HopBody::Empty,
                dest: HopDest::Stream,
                timeout: HopTimeout::Idle,
                writes: false,
                report_progress: false,
                tag: 0,
            },
            HANG,
        )
        .unwrap();
        assert_eq!(warm.status, 200);

        let path = format!("/drop/{idx}-{}", method.as_str());
        let outcome = collect_hop(
            &client,
            101 + idx as u64 * 2,
            HopRequest {
                url: format!("http://127.0.0.1:{port_a}{path}"),
                origin: Origin::new("http", "127.0.0.1", port_a),
                method,
                headers: Vec::new(),
                body: HopBody::from_bytes(body.to_vec()),
                dest: HopDest::Stream,
                timeout: HopTimeout::Idle,
                writes: true,
                report_progress: false,
                tag: 0,
            },
            HANG,
        );
        assert!(outcome.is_err(), "expected error for dropped {path}");
        assert_eq!(
            write_hits.lock().unwrap().get(&path).copied(),
            Some(1),
            "write {path} was retried!"
        );
    }

    drop(client);
    stop.store(true, Ordering::Relaxed);
    server_a.join().unwrap();
    server_b.join().unwrap();
}

fn verify_timeouts_idle_vs_trickle_vs_limit_vs_none(hooks: &SwiftHooks) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_s = stop.clone();
    let server = std::thread::spawn(move || {
        while !stop_s.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    std::thread::spawn(move || {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(HANG));
                        let mut writer = stream.try_clone().unwrap();
                        let mut reader = BufReader::new(stream);
                        if let Some((_, path, _, _)) = read_http_request(&mut reader) {
                            if path == "/silent" {
                                std::thread::sleep(Duration::from_millis(700));
                                let _ = writer.write_all(
                                    b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nlate",
                                );
                            } else if path == "/trickle" {
                                if writer
                                    .write_all(
                                        b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\nConnection: close\r\n\r\n",
                                    )
                                    .is_ok()
                                {
                                    for _ in 0..5 {
                                        std::thread::sleep(Duration::from_millis(150));
                                        if writer.write_all(b"abcd").is_err() {
                                            break;
                                        }
                                        let _ = writer.flush();
                                    }
                                }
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

    let client = hooks.short_idle.open_client().unwrap();
    let send = |id: u64, path: &str, timeout: HopTimeout| {
        let t0 = Instant::now();
        let res = collect_hop(
            &client,
            id,
            HopRequest {
                url: format!("http://127.0.0.1:{port}{path}"),
                origin: Origin::new("http", "127.0.0.1", port),
                method: HttpMethod::Get,
                headers: Vec::new(),
                body: HopBody::Empty,
                dest: HopDest::Stream,
                timeout,
                writes: false,
                report_progress: false,
                tag: 0,
            },
            HANG,
        );
        (res, t0.elapsed())
    };

    let (res, elapsed) = send(1, "/silent", HopTimeout::Idle);
    assert!(res.is_err(), "idle timeout did not end silent request");
    assert!(elapsed < Duration::from_millis(1500), "elapsed={elapsed:?}");

    let (res, _) = send(2, "/trickle", HopTimeout::Idle);
    let reply = res.expect("idle timeout should not kill an active trickling transfer");
    assert_eq!(reply.body.len(), 20);

    let (res, elapsed) = send(3, "/trickle", HopTimeout::LimitMs(350));
    assert!(res.is_err(), "total limit did not end trickling transfer");
    assert!(elapsed < Duration::from_millis(700), "elapsed={elapsed:?}");

    let (res, _) = send(4, "/silent", HopTimeout::None);
    let reply = res.expect("no-timeout request should survive past idle default");
    assert_eq!(reply.body, b"late");

    drop(client);
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}

fn verify_streaming_reply_and_slow_reader_backpressure(hooks: &SwiftHooks) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server_written = Arc::new(AtomicUsize::new(0));
    let sw = server_written.clone();
    let total_bytes = 8 * 1024 * 1024usize;
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let _ = read_http_request(&mut reader);
        let head = format!(
            "HTTP/1.1 200 OK\r\nX-Mode: stream\r\nContent-Length: {total_bytes}\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(head.as_bytes()).unwrap();
        let block = vec![0x5Au8; 64 * 1024];
        let mut sent = 0usize;
        while sent < total_bytes {
            let n = (total_bytes - sent).min(block.len());
            if stream.write_all(&block[..n]).is_err() {
                break;
            }
            sent += n;
            sw.store(sent, Ordering::SeqCst);
        }
    });

    let client = hooks.default.open_client().unwrap();
    let (tx, rx) = mpsc::channel();
    client.start(
        1,
        HopRequest {
            url: format!("http://127.0.0.1:{port}/stream"),
            origin: Origin::new("http", "127.0.0.1", port),
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: HopBody::Empty,
            dest: HopDest::Stream,
            timeout: HopTimeout::None,
            writes: false,
            report_progress: false,
            tag: 0,
        },
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );

    // 1. Head arrives promptly before the full 8 MiB body is read.
    let head = rx.recv_timeout(HANG).unwrap();
    match head {
        HopEvent::Head { status, headers } => {
            assert_eq!(status, 200);
            assert!(headers
                .iter()
                .any(|(k, v)| k.eq_ignore_ascii_case("x-mode") && v == "stream"));
        }
        other => panic!("expected Head, got {other:?}"),
    }

    // 2. Receive first chunk, then pause 250 ms without calling read_next:
    //    no second chunk may arrive while paused, and the server must not finish blasting all 8 MiB!
    let mut got = 0usize;
    match rx.recv_timeout(HANG).unwrap() {
        HopEvent::Chunk { bytes, done } => {
            assert!(!done);
            got += bytes.len();
        }
        other => panic!("expected first Chunk, got {other:?}"),
    }
    std::thread::sleep(Duration::from_millis(250));
    assert!(
        rx.try_recv().is_err(),
        "slow reader received unrequested chunks while paused!"
    );
    let written_while_paused = server_written.load(Ordering::SeqCst);
    assert!(
        written_while_paused < total_bytes,
        "slow reader did not hold sender back: server already wrote {written_while_paused}/{total_bytes}"
    );

    // 3. Now pull every remaining chunk to completion.
    loop {
        client.read_next(1);
        match rx.recv_timeout(HANG).unwrap() {
            HopEvent::Chunk { bytes, done } => {
                got += bytes.len();
                if done {
                    break;
                }
            }
            other => panic!("unexpected event while draining stream: {other:?}"),
        }
    }
    assert_eq!(got, total_bytes);
    drop(client);
    server.join().unwrap();
}

fn verify_full_duplex_streaming_upload(hooks: &SwiftHooks) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut writer = stream.try_clone().unwrap();
        let mut reader = BufReader::new(stream);
        let (_, _, _, body) = read_http_request(&mut reader).unwrap();
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        writer.write_all(reply.as_bytes()).unwrap();
        writer.write_all(&body).unwrap();
    });

    let client = hooks.default.open_client().unwrap();
    let (tx, rx) = mpsc::channel();
    let payload = b"streaming-chunk-one+streaming-chunk-two".to_vec();
    client.start(
        1,
        HopRequest {
            url: format!("http://127.0.0.1:{port}/upload"),
            origin: Origin::new("http", "127.0.0.1", port),
            method: HttpMethod::Post,
            headers: vec![("Content-Type".into(), "application/octet-stream".into())],
            body: HopBody::Stream {
                length: Some(payload.len() as u64),
            },
            dest: HopDest::Stream,
            timeout: HopTimeout::Idle,
            writes: true,
            report_progress: false,
            tag: 0,
        },
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );

    let mut sent = false;
    let mut echoed = Vec::new();
    let deadline = Instant::now() + HANG;
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(rem).unwrap() {
            HopEvent::BodyWant { max_bytes } => {
                assert!(max_bytes > 0);
                if !sent {
                    sent = true;
                    client.push_body(1, payload[..20].to_vec(), false);
                    client.push_body(1, payload[20..].to_vec(), true);
                }
            }
            HopEvent::Head { status, .. } => assert_eq!(status, 200),
            HopEvent::Chunk { bytes, done } => {
                echoed.extend_from_slice(&bytes);
                if done {
                    break;
                }
                client.read_next(1);
            }
            HopEvent::Failed(e) => panic!("streaming upload failed: {}", e.message),
            HopEvent::FileDone { .. } | HopEvent::Progress { .. } => {}
        }
    }
    assert_eq!(echoed, payload);
    drop(client);
    server.join().unwrap();
}

fn verify_direct_file_upload_and_download(hooks: &SwiftHooks) {
    let dir = std::env::temp_dir().join(format!("exact-apple-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let up_path = dir.join("upload.bin");
    let down_path = dir.join("download.bin");
    let content: Vec<u8> = (0..200_000).map(|i| (i % 251) as u8).collect();
    std::fs::write(&up_path, &content).unwrap();

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let expected = content.clone();
    let server = std::thread::spawn(move || {
        for _ in 0..3 {
            let (stream, _) = listener.accept().unwrap();
            let mut writer = stream.try_clone().unwrap();
            let mut reader = BufReader::new(stream);
            let (_, path, _, body) = read_http_request(&mut reader).unwrap();
            if path == "/up" {
                assert_eq!(body, expected);
                let _ = writer.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                );
            } else if path == "/up-range" {
                assert_eq!(body, &expected[1000..5000]);
                let _ = writer.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nrange",
                );
            } else if path == "/down" {
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    expected.len()
                );
                writer.write_all(head.as_bytes()).unwrap();
                writer.write_all(&expected).unwrap();
            }
        }
    });

    let client = hooks.default.open_client().unwrap();

    // 1. Whole file upload (fromFile).
    let up = collect_hop(
        &client,
        1,
        HopRequest {
            url: format!("http://127.0.0.1:{port}/up"),
            origin: Origin::new("http", "127.0.0.1", port),
            method: HttpMethod::Put,
            headers: Vec::new(),
            body: HopBody::File {
                path: up_path.to_string_lossy().into_owned(),
                start: 0,
                length: None,
            },
            dest: HopDest::Stream,
            timeout: HopTimeout::Idle,
            writes: true,
            report_progress: false,
            tag: 0,
        },
        HANG,
    )
    .unwrap();
    assert_eq!(up.status, 200);
    assert_eq!(up.body, b"ok");

    // 2. Byte-range file upload (pread bound stream).
    let up_range = collect_hop(
        &client,
        2,
        HopRequest {
            url: format!("http://127.0.0.1:{port}/up-range"),
            origin: Origin::new("http", "127.0.0.1", port),
            method: HttpMethod::Put,
            headers: Vec::new(),
            body: HopBody::File {
                path: up_path.to_string_lossy().into_owned(),
                start: 1000,
                length: Some(4000),
            },
            dest: HopDest::Stream,
            timeout: HopTimeout::Idle,
            writes: true,
            report_progress: false,
            tag: 0,
        },
        HANG,
    )
    .unwrap();
    assert_eq!(up_range.body, b"range");

    // 3. Direct staged file download (zero body bytes passed through HopEvent::Chunk!).
    let (tx, rx) = mpsc::channel();
    client.start(
        3,
        HopRequest {
            url: format!("http://127.0.0.1:{port}/down"),
            origin: Origin::new("http", "127.0.0.1", port),
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: HopBody::Empty,
            dest: HopDest::File {
                path: down_path.to_string_lossy().into_owned(),
            },
            timeout: HopTimeout::Idle,
            writes: false,
            report_progress: false,
            tag: 0,
        },
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );
    let mut got_head = false;
    let bytes_written;
    loop {
        match rx.recv_timeout(HANG).unwrap() {
            HopEvent::Head { status, .. } => {
                assert_eq!(status, 200);
                got_head = true;
            }
            HopEvent::FileDone { bytes_written: n } => {
                bytes_written = n;
                break;
            }
            HopEvent::Chunk { .. } => panic!("direct file download must not emit Chunk events"),
            HopEvent::Failed(e) => panic!("file download failed: {}", e.message),
            HopEvent::BodyWant { .. } | HopEvent::Progress { .. } => {}
        }
    }
    assert!(got_head);
    assert_eq!(bytes_written, content.len() as u64);
    assert_eq!(std::fs::read(&down_path).unwrap(), content);

    drop(client);
    server.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

fn verify_background_transfers_survive_relaunch(hooks: &SwiftHooks) {
    let dir = std::env::temp_dir().join(format!("exact-apple-bg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dest_path = dir.join("bg-down.bin");
    let payload = b"background-download-survived-relaunch".to_vec();

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let p_clone = payload.clone();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut writer = stream.try_clone().unwrap();
        let mut reader = BufReader::new(stream);
        let _ = read_http_request(&mut reader);
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            p_clone.len()
        );
        writer.write_all(head.as_bytes()).unwrap();
        writer.write_all(&p_clone).unwrap();
    });

    let session_id = format!("exact.test.bg.{}", std::process::id());
    let mgr1 =
        AppleTransferBackend::open(hooks.transfers, &session_id, dir.to_str().unwrap()).unwrap();
    let (tx, rx) = mpsc::channel();
    mgr1.set_listener(Arc::new(move |u| {
        let _ = tx.send(u);
    }));
    let started = mgr1
        .start(TransferSpec {
            id: "dl-1".into(),
            direction: TransferDirection::Download,
            method: HttpMethod::Get,
            url: format!("http://127.0.0.1:{port}/bg"),
            headers: Vec::new(),
            file_path: dest_path.to_string_lossy().into_owned(),
            user_initiated: None,
        })
        .unwrap();
    assert_eq!(started.id, "dl-1");

    // Wait for completion event.
    let deadline = Instant::now() + HANG;
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        let ev = rx.recv_timeout(rem).unwrap();
        if ev.id == "dl-1" && ev.kind == TransferEventKind::Completed {
            assert_eq!(ev.status, Some(200));
            break;
        }
        assert_ne!(
            ev.kind,
            TransferEventKind::Failed,
            "bg transfer failed: {ev:?}"
        );
    }
    assert_eq!(std::fs::read(&dest_path).unwrap(), payload);
    drop(mgr1);

    // Simulate a fresh launch: open a brand new manager against the same store dir and verify it
    // finds the persisted transfer again.
    let mgr2 = AppleTransferBackend::open(
        hooks.transfers,
        &format!("{session_id}.relaunch"),
        dir.to_str().unwrap(),
    )
    .unwrap();
    let found = mgr2.list().unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, "dl-1");
    assert_eq!(found[0].state, TransferState::Completed);
    assert_eq!(
        mgr2.status("dl-1").unwrap().unwrap().bytes_done,
        payload.len() as u64
    );
    drop(mgr2);
    server.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A Node server with the test certificate. It stops when its standard input closes, because
/// `node` can be a wrapper whose child outlives a kill.
pub(super) struct NodeServer {
    pub(super) port: u16,
    child: std::process::Child,
}

impl NodeServer {
    /// Runs `script`, which prints `PORT:<n>` once it listens.
    pub(super) fn start(script: &str) -> Self {
        let tls = Path::new(env!("CARGO_MANIFEST_DIR")).join("../host/linux/tests/fixtures/tls");
        let script = format!("{script}\nprocess.stdin.resume().on('end', () => process.exit());");
        let mut child = Command::new("node")
            .args(["-e", &script])
            .env("LEAF_PEM", tls.join("local-leaf.pem"))
            .env("LEAF_KEY_DER", tls.join("local-leaf-key.der"))
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::inherit())
            .spawn()
            .expect("start node");
        let stdout = child.stdout.take().unwrap();
        let mut server = Self { port: 0, child };
        let mut line = String::new();
        BufReader::new(stdout).read_line(&mut line).unwrap();
        server.port = line
            .trim()
            .strip_prefix("PORT:")
            .expect("the port of the Node server")
            .parse()
            .unwrap();
        server
    }
}

impl Drop for NodeServer {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}
