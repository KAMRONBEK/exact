//! The Swift sender, compiled from its source and driven through `send_hop` and the carrier.
#![cfg(target_os = "macos")]
use super::*;
use exact_grants::{HttpMethod, Origin};
use exact_service_authority::CapSecSession;
use exact_service_http::{CarrierError, ExactHttpCarrier};
use std::ffi::{c_char, CStr, CString};
use std::net::{Ipv6Addr, SocketAddr};
use std::path::Path;
use std::{sync::Arc, time::Duration};

extern "C" {
    fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

const HEADER: &str = "#include <stdbool.h>\n#include <stddef.h>\n#include <stdint.h>\n\
bool exact_http_sender_install(void *, void *(*)(const uint8_t *, size_t, const uint8_t *, size_t, const void *, bool (*)(const void *, uint8_t, uint16_t, const uint8_t *, size_t)), void (*)(void *, bool));\n\
void exact_http_upload_install(void *, int32_t (*)(const uint8_t *, size_t), void *(*)(const uint8_t *, size_t, int32_t, uint64_t, uint64_t, const void *, bool (*)(const void *, uint8_t, uint16_t, const uint8_t *, size_t)));\n\
void exact_http_download_install(void *, const uint8_t *, size_t, void *(*)(const uint8_t *, size_t, const uint8_t *, size_t, const void *, bool (*)(const void *, uint8_t, uint16_t, const uint8_t *, size_t)));\n";

// Stores what the sender installs in the six words `worker` points to.
const HARNESS: &str = r#"import Foundation
func ibexReadsBody(_ head: [String]) -> Bool { head.first == "stream" }
final class TimeoutProbe: HttpHop, @unchecked Sendable {
  var forwarded: [String] = []
  var config: URLSessionConfiguration?

  override func start(head: [String], body: Data, _ config: URLSessionConfiguration) -> URLSessionDataTask? {
    forwarded = head
    self.config = config
    return nil
  }
}
@_cdecl("exact_test_timeouts")
public func checkTimeouts() -> Bool {
  let head = ["https://api.example.test/", "GET", "0"]
  let probe = TimeoutProbe(out: nil, event: { _, _, _, _, _ in false })
  _ = probe.start(head: head, body: Data())
  guard probe.forwarded == head, let ordinary = probe.config,
    ordinary.timeoutIntervalForRequest == 30, ordinary.timeoutIntervalForResource == 35
  else { return false }
  _ = probe.start(head: ["stream"] + head, body: Data())
  guard probe.forwarded == head, let stream = probe.config else { return false }
  return stream.timeoutIntervalForRequest == 60
    && stream.timeoutIntervalForResource == URLSessionConfiguration.ephemeral.timeoutIntervalForResource
}
@_cdecl("exact_http_sender_install")
public func capture(
  _ worker: UnsafeMutableRawPointer?,
  _ start: (@convention(c) (UnsafePointer<UInt8>?, Int, UnsafePointer<UInt8>?, Int, UnsafeRawPointer?, (@convention(c) (UnsafeRawPointer?, UInt8, UInt16, UnsafePointer<UInt8>?, Int) -> Bool)?) -> UnsafeMutableRawPointer?)?,
  _ control: (@convention(c) (UnsafeMutableRawPointer?, Bool) -> Void)?
) -> Bool {
  let words = worker!.assumingMemoryBound(to: UnsafeRawPointer?.self)
  guard words[0] == nil else { return false }
  words[0] = unsafeBitCast(start, to: UnsafeRawPointer?.self)
  words[1] = unsafeBitCast(control, to: UnsafeRawPointer?.self)
  return true
}
@_cdecl("exact_http_upload_install")
public func captureUpload(
  _ worker: UnsafeMutableRawPointer?,
  _ open: (@convention(c) (UnsafePointer<UInt8>?, Int) -> Int32)?,
  _ start: (@convention(c) (UnsafePointer<UInt8>?, Int, Int32, UInt64, UInt64, UnsafeRawPointer?, (@convention(c) (UnsafeRawPointer?, UInt8, UInt16, UnsafePointer<UInt8>?, Int) -> Bool)?) -> UnsafeMutableRawPointer?)?
) {
  let words = worker!.assumingMemoryBound(to: UnsafeRawPointer?.self)
  words[2] = unsafeBitCast(open, to: UnsafeRawPointer?.self)
  words[3] = unsafeBitCast(start, to: UnsafeRawPointer?.self)
}
@_cdecl("exact_http_download_install")
public func captureDownload(
  _ worker: UnsafeMutableRawPointer?, _ folder: UnsafePointer<UInt8>?, _ count: Int,
  _ start: (@convention(c) (UnsafePointer<UInt8>?, Int, UnsafePointer<UInt8>?, Int, UnsafeRawPointer?, (@convention(c) (UnsafeRawPointer?, UInt8, UInt16, UnsafePointer<UInt8>?, Int) -> Bool)?) -> UnsafeMutableRawPointer?)?
) {
  let words = worker!.assumingMemoryBound(to: UnsafeRawPointer?.self)
  let path = String(decoding: UnsafeBufferPointer(start: folder, count: count), as: UTF8.self)
  words[4] = UnsafeRawPointer(strdup(path))
  words[5] = unsafeBitCast(start, to: UnsafeRawPointer?.self)
}
func exact_mac_calls_close(_ worker: UnsafeMutableRawPointer) {
  let words = worker.assumingMemoryBound(to: UnsafeRawPointer?.self)
  precondition(words[0] != nil)
  words[0] = nil
}
@_cdecl("exact_test_install_http")
public func installForTest(_ worker: UnsafeMutableRawPointer) -> Bool { installIbexHTTP(worker) == worker }
"#;

/// The library and the folder its app files lie in.
fn load_sender(module: &str, owner: &Arc<HttpCalls<()>>) -> (Sender<()>, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "exact-http-sender-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let (header, harness) = (dir.join("Links.h"), dir.join("Harness.swift"));
    std::fs::write(&header, HEADER).unwrap();
    let files = format!(
        "func requestFiles() -> ExactAppFiles {{ ExactAppFiles(home: {dir:?}, mac: nil) }}\n"
    );
    std::fs::write(&harness, HARNESS.to_owned() + &files).unwrap();
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let library = dir.join("http_sender.dylib");
    let out = std::process::Command::new("xcrun")
        .args([
            "swiftc",
            "-emit-library",
            "-parse-as-library",
            "-module-name",
            module,
        ])
        .arg("-import-objc-header")
        .arg(&header)
        .arg("-module-cache-path")
        .arg(manifest.join("../target/swift-cache"))
        .arg("-o")
        .args([
            &library,
            &manifest.join("native-views/HttpSender.swift"),
            &manifest.join("native-views/HttpUpload.swift"),
            &manifest.join("native-views/HttpDownload.swift"),
            &manifest.join("image-pipeline/ExactAppFiles.swift"),
            &harness,
        ])
        .output()
        .expect("xcrun swiftc runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut words = [std::ptr::null_mut::<c_void>(); 6];
    unsafe {
        let path = CString::new(library.to_str().unwrap()).unwrap();
        let handle = dlopen(path.as_ptr(), 2);
        assert!(!handle.is_null(), "the sender library loads");
        let timeouts = dlsym(handle, c"exact_test_timeouts".as_ptr());
        assert!(!timeouts.is_null());
        let timeouts: unsafe extern "C" fn() -> bool = std::mem::transmute(timeouts);
        assert!(
            timeouts(),
            "the sender must strip the stream marker and use the long timeout"
        );
        let install = dlsym(handle, c"exact_test_install_http".as_ptr());
        assert!(
            !install.is_null(),
            "the sender library exports its installer"
        );
        let install: unsafe extern "C" fn(*mut c_void) -> bool = std::mem::transmute(install);
        assert!(install(words.as_mut_ptr().cast()));
        assert!(
            words.iter().all(|w| !w.is_null()),
            "the sender installed its callbacks"
        );
        let sender = Sender {
            owner: Arc::downgrade(owner),
            start: std::mem::transmute::<*mut c_void, Start>(words[0]),
            control: std::mem::transmute::<*mut c_void, Control>(words[1]),
            upload: Some(upload::Upload {
                open: std::mem::transmute::<*mut c_void, upload::Open>(words[2]),
                start: std::mem::transmute::<*mut c_void, upload::Start>(words[3]),
            }),
            download: Some(download::Download {
                folder: Path::new(CStr::from_ptr(words[4].cast()).to_str().unwrap()).into(),
                start: std::mem::transmute::<*mut c_void, Start>(words[5]),
            }),
        };
        // The double refuses a second installation and records one close.
        assert!(!install(words.as_mut_ptr().cast()));
        assert!(
            words[0].is_null(),
            "a refused installation leaked its worker"
        );
        (sender, dir)
    }
}

pub(super) fn request(url: &str, host: &str, port: u16) -> HttpRequest {
    HttpRequest {
        url: url.into(),
        origin: Origin::new("http", host, port),
        alternatives: vec![],
        method: HttpMethod::Get,
        headers: vec![],
        body: vec![],
        file: None,
        streaming: false,
    }
}

pub(super) fn accept(listener: &TcpListener) -> TcpStream {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    listener.set_nonblocking(true).unwrap();
    loop {
        match listener.accept() {
            Ok((socket, _)) => {
                socket.set_nonblocking(false).unwrap();
                return socket;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(std::time::Instant::now() < deadline, "no request");
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => panic!("{e}"),
        }
    }
}

pub(super) fn read_head(socket: &mut TcpStream) -> String {
    use std::io::{BufRead, BufReader};
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut head = String::new();
    let mut reader = BufReader::new(socket);
    while !head.ends_with("\r\n\r\n") {
        assert!(reader.read_line(&mut head).unwrap() > 0);
    }
    head
}

const COOKIES: [&str; 2] = [
    "a=1; Expires=Wed, 21 Oct 2026 07:28:00 GMT; HttpOnly",
    "b=2; SameSite=Lax",
];

fn answer_with_address(listener: TcpListener) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        for _ in 0..2 {
            let mut socket = accept(&listener);
            let text = read_head(&mut socket).to_ascii_lowercase();
            let host = text
                .lines()
                .find_map(|l| l.strip_prefix("host: "))
                .unwrap_or("");
            let trace = text
                .lines()
                .find_map(|l| l.strip_prefix("x-trace: "))
                .unwrap();
            let body = format!("{} {host}", socket.local_addr().unwrap().ip());
            let reply = format!(
                "HTTP/1.1 200 OK\r\nX-Echo: {trace}\r\nSet-Cookie: {}\r\nSet-Cookie: {}\r\nContent-Length: {}\r\n\r\n{body}",
                COOKIES[0],
                COOKIES[1],
                body.len()
            );
            socket.write_all(reply.as_bytes()).unwrap();
        }
    })
}

// Distinct Swift module names keep the Objective-C class registrations separate.
#[cfg(feature = "data-actor")]
#[test]
fn actor_deadline_closes_the_first_hop_or_its_redirect() {
    let (sender, home) = load_sender("ActorDeadlineCheck", &Arc::default());
    crate::mac_calls::actor_tests::deadlines(&sender, accept, read_head);
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn swift_sender_honors_the_selected_address_and_heap_limit() {
    let owner = Arc::new(HttpCalls::default());
    owner.issue(0, ());
    let (sender, home) = load_sender("HttpSenderCheck", &owner);
    #[cfg(all(not(feature = "data-actor"), not(exact_core_product)))]
    cancellation_stops_a_hop_before_the_reply(&sender);
    each_hop_reaches_the_address_the_carrier_selected(&sender);
    one_post_uses_the_next_address(&sender);
    a_device_is_reached_through_loopback_and_its_refusal_is_told(&sender);
    response_headers_share_the_body_limit(&sender);
    upload::tests::an_app_file_goes_out_in_parts(&sender, &owner, &home);
    download::tests::a_reply_replaces_the_file_once_it_is_whole(&sender, &owner, &home);
    let _ = std::fs::remove_dir_all(home);
    the_carrier_stops_a_response_past_its_headroom_while_the_server_sends(sender);
}

fn each_hop_reaches_the_address_the_carrier_selected(sender: &Sender<()>) {
    let v6 = TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).unwrap();
    let port = v6.local_addr().unwrap().port();
    let v4 = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).unwrap();
    let servers = [answer_with_address(v6), answer_with_address(v4)];
    for host in ["localhost", "a.localhost"] {
        for ip in [
            IpAddr::V6(Ipv6Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::LOCALHOST),
        ] {
            let url = format!("http://{host}:{port}/");
            let mut req = request(&url, host, port);
            req.headers.push(("X-Trace".into(), "a:b, c".into()));
            let mut response = sender.send_hop(&req, ip, &mut |_| Ok(())).unwrap();
            assert!(response
                .headers
                .iter()
                .any(|(name, value)| { name.eq_ignore_ascii_case("x-echo") && value == "a:b, c" }));
            let cookies = response.headers.iter().filter_map(|(name, value)| {
                name.eq_ignore_ascii_case("set-cookie")
                    .then_some(value.as_str())
            });
            assert!(cookies.eq(COOKIES), "{:?}", response.headers);
            let mut body = String::new();
            response.body.read_to_string(&mut body).unwrap();
            assert_eq!(body, format!("{ip} {host}:{port}"), "{url}");
        }
    }
    for server in servers {
        server.join().unwrap();
    }
}

fn one_post_uses_the_next_address(sender: &Sender<()>) {
    struct Network(Sender<()>);
    impl HttpTransport for Network {
        fn resolve_ips(&self, host: &str) -> Result<Vec<IpAddr>, String> {
            assert_eq!(host, "localhost");
            Ok(vec![Ipv6Addr::LOCALHOST.into(), Ipv4Addr::LOCALHOST.into()])
        }

        fn send_hop(
            &self,
            req: &HttpRequest,
            ip: IpAddr,
            reserve: &mut dyn FnMut(usize) -> Result<(), CarrierError>,
        ) -> Result<HttpResponse<Box<dyn Read>>, CarrierError> {
            self.0.send_hop(req, ip, reserve)
        }
    }

    let session =
        exact_service_http::fetch_session_from_grants("net.fetch local-network development")
            .unwrap()
            .unwrap();
    let carrier = ExactHttpCarrier::new(session, Arc::new(Network(sender.clone())));
    let second = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = second.local_addr().unwrap().port();
    let url = format!("http://localhost:{port}/order");
    let post = || carrier.fetch_simple("app", &url, "POST", vec![], 4096);
    // First a refusal, then a full accept queue. On Darwin a backlog of one
    // leaves the second TCP handshake pending until the server takes the first.
    for stalled in [false, true] {
        let _queued = stalled.then(|| {
            let first =
                socket2::Socket::new(socket2::Domain::IPV6, socket2::Type::STREAM, None).unwrap();
            let addr = SocketAddr::from((Ipv6Addr::LOCALHOST, port));
            first.bind(&addr.into()).unwrap();
            first.listen(1).unwrap();
            (TcpStream::connect(addr).unwrap(), first)
        });
        let listener = second.try_clone().unwrap();
        let server = std::thread::spawn(move || {
            let mut socket = accept(&listener);
            let head = read_head(&mut socket);
            assert!(head.starts_with("POST /order HTTP/1.1"));
            assert!(head
                .to_lowercase()
                .contains(&format!("host: localhost:{port}\r\n")));
            socket
                .write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n")
                .unwrap();
        });
        let start = std::time::Instant::now();
        assert_eq!(post().unwrap().status, 201);
        let elapsed = start.elapsed();
        eprintln!("POST after stalled={stalled}: {elapsed:?}");
        assert!(elapsed < Duration::from_millis(750));
        if stalled {
            assert!(elapsed >= Duration::from_millis(100));
        }
        server.join().unwrap();
        second.set_nonblocking(true).unwrap();
        assert_eq!(
            second.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
    // The server takes the request and closes without an answer.
    let listener = second.try_clone().unwrap();
    let server = std::thread::spawn(move || drop(read_head(&mut accept(&listener))));
    assert!(matches!(post(), Err(CarrierError::Transport(_))));
    server.join().unwrap();
    second.set_nonblocking(true).unwrap();
    assert_eq!(
        second.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    drop(second);
    assert!(
        matches!(post(), Err(CarrierError::Transport(why)) if why.starts_with("Connection refused"))
    );
}

/// A relay on the device's address could not be bound, and one on this machine's address would be
/// open to the network and closed to App Transport Security.
fn a_device_is_reached_through_loopback_and_its_refusal_is_told(sender: &Sender<()>) {
    let refusal = |ip: Ipv4Addr, port| {
        let request = request(
            &format!("http://speaker.example:{port}/"),
            "speaker.example",
            port,
        );
        match sender.send_hop(&request, ip.into(), &mut |_| Ok(())) {
            Err(CarrierError::Transport(why)) => why,
            other => panic!("{:?}", other.map(|reply| reply.status)),
        }
    };
    // No machine has a route to this address (RFC 1122 §3.2.1.3).
    let why = refusal(Ipv4Addr::new(0, 0, 0, 9), 1400);
    assert!(why.starts_with("No route to host"), "{why}");
    let port = {
        let closed = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        closed.local_addr().unwrap().port()
    };
    let why = refusal(Ipv4Addr::LOCALHOST, port);
    assert!(why.starts_with("Connection refused"), "{why}");
}

fn the_carrier_stops_a_response_past_its_headroom_while_the_server_sends(sender: Sender<()>) {
    const MIB: usize = 1 << 20;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let mut socket = accept(&listener);
        socket
            .set_write_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        read_head(&mut socket);
        let length = 72 * MIB;
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n");
        let chunk = vec![b'x'; MIB];
        socket.write_all(head.as_bytes()).unwrap();
        for count in 0..length / MIB {
            if count == 65 {
                socket
                    .set_read_timeout(Some(Duration::from_millis(500)))
                    .unwrap();
                if matches!(socket.read(&mut [0]), Ok(0)) {
                    return true;
                }
            }
            if let Err(error) = socket.write_all(&chunk) {
                use std::io::ErrorKind::{BrokenPipe, ConnectionReset};
                assert!(
                    matches!(error.kind(), BrokenPipe | ConnectionReset),
                    "{error}"
                );
                return true;
            }
        }
        false
    });
    let grants = format!("net.fetch http://127.0.0.1:{port}\nnet.fetch local-network development");
    let policy = exact_grants::policy::AppGrantPolicy {
        app: exact_grants::GrantSet::parse(&grants).unwrap(),
        ..exact_grants::policy::AppGrantPolicy::empty()
    };
    let session = CapSecSession::new(Arc::new(policy.resolve(&Default::default()).unwrap()));
    let carrier = ExactHttpCarrier::new(session, Arc::new(sender));
    let url = format!("http://127.0.0.1:{port}/large");
    let refused = carrier.fetch_simple("app", &url, "GET", vec![], 16 * MIB);
    assert!(
        matches!(refused, Err(CarrierError::HeapBudgetExceeded(_))),
        "{refused:?}"
    );
    assert!(
        server.join().unwrap(),
        "the server finished writing the response"
    );
}

// Return the request head in place of a response so the test needs no TLS identity.
fn captured_head(hop: &HttpRequest) -> String {
    unsafe extern "C" fn capture(
        head: *const u8,
        len: usize,
        _: *const u8,
        _: usize,
        out: *const c_void,
        event: Event,
    ) -> *mut c_void {
        event(out, 3, 0, head, len);
        std::ptr::null_mut()
    }
    unsafe extern "C" fn control(_: *mut c_void, _: bool) {}
    let owner = Arc::new(HttpCalls::default());
    owner.issue(0, ());
    let sender = Sender {
        owner: Arc::downgrade(&owner),
        start: capture,
        control,
        upload: None,
        download: None,
    };
    match sender.send_hop(hop, Ipv4Addr::LOCALHOST.into(), &mut |_| Ok(())) {
        Err(CarrierError::Transport(head)) => head,
        _ => panic!("expected captured request or refusal"),
    }
}

#[cfg(feature = "data-actor")]
#[test]
fn only_a_streaming_reply_without_a_download_gets_the_stream_marker() {
    let mut hop = request("http://127.0.0.1/", "127.0.0.1", 80);
    assert!(captured_head(&hop).starts_with("http://"));
    hop.streaming = true;
    assert!(captured_head(&hop).starts_with("stream\nhttp://"));
}

/// The sender of a background wake has no callbacks for app files.
#[test]
fn a_wake_refuses_app_files_and_names_the_foreground() {
    unsafe extern "C" fn start(
        _: *const u8,
        _: usize,
        _: *const u8,
        _: usize,
        _: *const c_void,
        _: Event,
    ) -> *mut c_void {
        std::ptr::null_mut()
    }
    unsafe extern "C" fn control(_: *mut c_void, _: bool) {}
    let sender = Sender::<()> {
        owner: Default::default(),
        start,
        control,
        upload: None,
        download: None,
    };
    for refusal in [
        sender.open_file("app:/data/clip").err().unwrap(),
        sender.stage_file("app:/data/clip").err().unwrap(),
    ] {
        assert!(refusal.contains("in the foreground"), "{refusal}");
    }
}

#[test]
fn https_names_use_the_relay_unless_the_system_bypasses_it() {
    let mut hop = request("https://localhost/", "localhost", 443);
    hop.origin.scheme = "https".into();
    let head = captured_head(&hop);
    assert!(head.contains("loopback IP"), "{head}");
    hop.origin.host = "api.example.test".into();
    hop.url = "https://api.example.test/".into();
    let head = captured_head(&hop);
    let port = head
        .strip_prefix("https://api.example.test/\nGET\n")
        .unwrap();
    assert_ne!(port.parse::<u16>().unwrap(), 0);
}

#[test]
fn streamed_replies_use_the_long_transfer_when_installed() {
    unsafe extern "C" fn ordinary(
        _: *const u8,
        _: usize,
        _: *const u8,
        _: usize,
        out: *const c_void,
        event: Event,
    ) -> *mut c_void {
        event(out, 3, 0, b"ordinary".as_ptr(), 8);
        std::ptr::null_mut()
    }
    unsafe extern "C" fn long(
        head: *const u8,
        len: usize,
        _: *const u8,
        _: usize,
        out: *const c_void,
        event: Event,
    ) -> *mut c_void {
        let bytes = std::slice::from_raw_parts(head, len);
        let name = if bytes.starts_with(b"http://") {
            "long"
        } else {
            "unexpected prefix"
        };
        event(out, 3, 0, name.as_ptr(), name.len());
        std::ptr::null_mut()
    }
    unsafe extern "C" fn control(_: *mut c_void, _: bool) {}
    let owner = Arc::new(HttpCalls::default());
    owner.issue(0, ());
    let sender = Sender {
        owner: Arc::downgrade(&owner),
        start: ordinary,
        control,
        upload: None,
        download: Some(download::Download {
            folder: Path::new("/").into(),
            start: long,
        }),
    };
    let mut hop = request("http://127.0.0.1/", "127.0.0.1", 80);
    for (streaming, expected) in [(false, "ordinary"), (true, "long")] {
        hop.streaming = streaming;
        let sent = sender.send_hop(&hop, Ipv4Addr::LOCALHOST.into(), &mut |_| Ok(()));
        let Err(CarrierError::Transport(started)) = sent else {
            panic!("each start answers with its name")
        };
        assert_eq!(started, expected);
    }
}

#[test]
fn a_large_delegate_callback_is_split_before_copying_into_the_channel() {
    let (events, received) = sync_channel::<Message>(4);
    const SIZE: usize = 128 * 1024 + 1;
    let producer = std::thread::spawn(move || unsafe {
        let out = Box::into_raw(Box::new(events)).cast::<c_void>();
        let bytes = vec![1; SIZE];
        assert!(event(out, 1, 0, bytes.as_ptr(), bytes.len()));
        assert!(event(out, 2, 0, std::ptr::null(), 0));
    });
    let mut total = 0;
    for message in received {
        if let Message::Chunk(chunk) = message {
            assert!(chunk.len() <= 64 * 1024, "queued {} bytes", chunk.len());
            total += chunk.len();
        }
    }
    producer.join().unwrap();
    assert_eq!(total, SIZE);
}

#[cfg(all(not(feature = "data-actor"), not(exact_core_product)))]
fn cancellation_stops_a_hop_before_the_reply(sender: &Sender<()>) {
    use crate::mac_calls::*;
    use exact_engine_api::{Answered, Engine, Event, Question, Verdict};
    use exact_js_ibex_compile::{compile_bundle, BundleInput};
    use std::ptr::null_mut;

    unsafe extern "C" fn notify(_: *mut c_void, _: bool) {}
    unsafe extern "C" fn release(_: *mut c_void) {}

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let plan = contract::compile(
        r#"component App:
  mutation saved as shape string
  action persist:
    send saved = save()
  view:
    button press=persist testId="save":
      text "Save"
"#,
    )
    .unwrap()
    .encode();
    let module = format!(
        r#"import {{ fetch }} from "exact:http";
function save() {{ return "" + fetch("{origin}/save", {{method: "POST"}}).status; }}
export {{ save }};"#
    );
    let range = module.rfind("export").unwrap()..module.len();
    let bindings = [("save".into(), "save".into())];
    let bundle = BundleInput::admit(&module, range.clone(), &bindings)
        .unwrap()
        .with_http();
    let ibc = compile_bundle("app.bundle.mjs", &bundle, Some(range))
        .unwrap()
        .with_fetch_grants(&[format!("net.fetch {origin}")])
        .bytes;

    // A fresh wake may use the same grant. Expiry must close its pending hop.
    for expire in [false, true] {
        use crate::ibex_carrier::{wake_http::*, AppleIbexCarrier};
        use exact_engine_api::Reply;
        let mut wake = AppleIbexCarrier::open(&plan, ibc.clone(), Default::default()).unwrap();
        let ticket = unsafe {
            exact_wake_http_install(
                std::ptr::from_mut(&mut wake).cast(),
                b"save".as_ptr(),
                4,
                sender.start,
                sender.control,
            )
        };
        assert!(!ticket.is_null());
        let none = std::ptr::null_mut();
        let absent = unsafe {
            exact_wake_http_install(none, b"save".as_ptr(), 4, sender.start, sender.control)
        };
        assert!(absent.is_null());
        let raw = std::ptr::from_mut(&mut wake).cast();
        let absent = unsafe {
            exact_wake_http_install(raw, std::ptr::null(), 4, sender.start, sender.control)
        };
        assert!(absent.is_null());
        let reply = std::thread::scope(|scope| {
            let calls = unsafe { &*ticket };
            let server = scope.spawn(|| {
                let mut socket = accept(&listener);
                assert!(read_head(&mut socket).starts_with("POST /save "));
                if expire {
                    unsafe { exact_wake_http_cancel(calls) };
                    assert_eq!(socket.read(&mut [0]).unwrap(), 0);
                } else {
                    socket
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                        .unwrap();
                }
            });
            let reply = wake.call("save", &[6, 0, 0, 0, 0]);
            server.join().unwrap();
            reply
        });
        unsafe { exact_wake_http_free(ticket) };
        if expire {
            assert!(matches!(reply, Reply::Called(Err(_))));
        } else {
            assert_eq!(
                reply,
                Reply::Called(Ok(exact_plan::Value::str("200").to_bytes()))
            );
        }
    }

    for replace in [false, true] {
        let mut session = crate::Session::boot::<true>(
            &plan,
            1,
            320.,
            480.,
            17.,
            Box::new(crate::tests::Measured),
        )
        .unwrap();
        let worker = unsafe {
            let ptr = exact_mac_calls_start(
                plan.as_ptr(),
                plan.len(),
                ibc.as_ptr(),
                ibc.len(),
                std::ptr::null(),
                null_mut(),
                notify,
                release,
            );
            assert!(exact_http_sender_install(ptr, sender.start, sender.control));
            ptr
        };
        let send = |session: &mut crate::Session| {
            let engine = session.engine().unwrap();
            let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find {
                test_id: "save".into(),
            }) else {
                panic!("save button")
            };
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            assert!(unsafe { exact_mac_calls_pump(worker, session as *mut _ as *mut c_void) });
        };
        send(&mut session);
        let mut socket = accept(&listener);
        assert!(read_head(&mut socket).starts_with("POST /save "));
        if replace {
            send(&mut session);
        } else {
            unsafe { exact_mac_calls_close(worker) };
        }
        assert!(
            matches!(socket.read(&mut [0]), Ok(0)),
            "hop still open after cancellation, replaced={replace}"
        );
        if replace {
            unsafe { exact_mac_calls_close(worker) };
        }
    }
}

fn response_headers_share_the_body_limit(sender: &Sender<()>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let serve = std::thread::spawn(move || {
        for name in ["Location", "X-Result"] {
            let mut socket = accept(&listener);
            read_head(&mut socket);
            write!(
                socket,
                "HTTP/1.1 201 Created\r\n{name}: {}\r\nContent-Length: 0\r\n\r\n",
                "x".repeat(4097)
            )
            .unwrap();
        }
    });
    let mut policy = exact_grants::policy::AppGrantPolicy::empty();
    policy.app = exact_grants::GrantSet::parse(&format!("net.fetch {origin}")).unwrap();
    let session = CapSecSession::new(Arc::new(policy.resolve(&Default::default()).unwrap()));
    let carrier = ExactHttpCarrier::new(session, Arc::new(sender.clone()));
    let refused = ["Location", "X-Result"].map(|_| {
        matches!(
            carrier.fetch_simple("app", &origin, "POST", vec![], 4096),
            Err(CarrierError::HeapBudgetExceeded(_))
        )
    });
    serve.join().unwrap();
    assert_eq!(refused, [true, true], "Location and X-Result");
}

#[test]
fn retirement_interrupts_the_upstream_writability_wait() {
    // A full socket cannot complete POLLOUT. Only closing the task can wake the relay.
    let (mut blocked, _peer) = UnixStream::pair().unwrap();
    blocked.set_nonblocking(true).unwrap();
    while let Ok(n) = blocked.write(&[0; 8192]) {
        assert_ne!(n, 0);
    }
    let (cancel, stop) = UnixStream::pair().unwrap();
    let (tx, rx) = sync_channel(0);
    let relay = std::thread::spawn(move || {
        tx.send(wait(&blocked, libc::POLLOUT, &stop)).unwrap();
    });
    drop(cancel);
    assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap().is_err());
    relay.join().unwrap();
}
