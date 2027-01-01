//! Single-thread multiplexed RFC 6455 WebSocket pool (`poll` / `WSAPoll` + `rustls` platform
//! verifier) shared by Linux and Windows desktop hosts (LLP 1279 step 5b, P12).
//!
//! Each opened library owns one dedicated event-loop thread capable of holding hundreds or
//! thousands of simultaneous WebSockets with zero idle CPU wakeups (`poll(-1)` when no deadlines
//! are active), system TLS trust, off-loop cancellable Happy Eyeballs dialing with SSRF checks,
//! system/env HTTP `CONNECT` proxy support, full RFC 6455 close handshake & structured error
//! kinds, and credit-gated TCP backpressure.

use super::ws_dial::{dial_tcp, ConnectedSock};
use exact_service_sockets::{
    rfc6455::{self, DecodedFrame, FrameDecoder, OP_BINARY, OP_CLOSE, OP_PING, OP_PONG, OP_TEXT},
    AsyncWebSocketClient, OnWsEvent, SocketOpenRequest, WsErrorKind, WsEvent, WsFailure, WsFrame,
    WsMessageKind,
};
use ring::rand::{SecureRandom, SystemRandom};
use rustls::{
    pki_types::{CertificateDer, ServerName},
    ClientConfig, ClientConnection, RootCertStore,
};
use rustls_platform_verifier::BuilderVerifierExt;
use std::{
    collections::{BTreeMap, VecDeque},
    io::{self, ErrorKind, Read, Write},
    net::TcpStream,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[cfg(unix)]
use std::os::fd::AsRawFd;
#[cfg(windows)]
use std::os::windows::io::AsRawSocket;

const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_PLAINTEXT_READ_PER_TURN: usize = 64 * 1024;

enum Cmd {
    Connect {
        id: u64,
        req: SocketOpenRequest,
        on_event: OnWsEvent,
    },
    Connected {
        id: u64,
        result: Result<ConnectedSock, WsFailure>,
    },
    Send {
        id: u64,
        seq: u64,
        frame: WsFrame,
    },
    Read {
        id: u64,
        credits: u32,
    },
    Close {
        id: u64,
        code: u16,
        reason: String,
    },
    DropSocket {
        id: u64,
    },
    Shutdown,
}

struct OutChunk {
    bytes: Vec<u8>,
    offset: usize,
    seq: u64,
}

struct Conn {
    on_event: OnWsEvent,
    dial_cancel: Arc<AtomicBool>,
    stream: Option<TcpStream>,
    tls: Option<ClientConnection>,
    ws_opened: bool,
    expected_key: String,
    protocols: Vec<String>,
    handshake_in: Vec<u8>,
    decoder: FrameDecoder,
    out_queue: VecDeque<OutChunk>,
    raw_out: Vec<u8>,
    raw_out_off: usize,
    raw_enqueued_total: u64,
    raw_written_total: u64,
    /// `(raw_enqueued_end, seq)` pairs emitted as `Sent { ok: true }` only after bytes reach TCP.
    tls_pending_acks: VecDeque<(u64, u64)>,
    pre_open_sends: VecDeque<(u64, WsFrame)>,
    credits: u32,
    read_pending: bool,
    connect_deadline: Option<Instant>,
    close_sent: bool,
    closing: bool,
    close_deadline: Option<Instant>,
    peer_closed: Option<(u16, String)>,
    peer_eof: bool,
    terminated: bool,
}

/// Platform waker to interrupt `poll`/`WSAPoll` immediately without busy polling.
#[cfg(unix)]
struct Waker {
    tx_fd: i32,
    rx_fd: i32,
}

#[cfg(unix)]
impl Waker {
    fn new() -> io::Result<Self> {
        unsafe extern "C" {
            fn pipe(fds: *mut i32) -> i32;
            fn fcntl(fd: i32, cmd: i32, ...) -> i32;
        }
        #[cfg(target_os = "linux")]
        const F_GETFL: i32 = 3;
        #[cfg(target_os = "linux")]
        const F_SETFL: i32 = 4;
        #[cfg(target_os = "linux")]
        const O_NONBLOCK: i32 = 0x800;
        #[cfg(not(target_os = "linux"))]
        const F_GETFL: i32 = 3;
        #[cfg(not(target_os = "linux"))]
        const F_SETFL: i32 = 4;
        #[cfg(not(target_os = "linux"))]
        const O_NONBLOCK: i32 = 0x4;

        let mut fds = [0i32; 2];
        if unsafe { pipe(fds.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        for &fd in &fds {
            let flags = unsafe { fcntl(fd, F_GETFL) };
            if flags >= 0 {
                let _ = unsafe { fcntl(fd, F_SETFL, flags | O_NONBLOCK) };
            }
        }
        Ok(Self {
            rx_fd: fds[0],
            tx_fd: fds[1],
        })
    }

    fn wake(&self) {
        unsafe extern "C" {
            fn write(fd: i32, buf: *const std::ffi::c_void, count: usize) -> isize;
        }
        let b = [1u8];
        let _ = unsafe { write(self.tx_fd, b.as_ptr().cast(), 1) };
    }

    fn drain(&self) {
        unsafe extern "C" {
            fn read(fd: i32, buf: *mut std::ffi::c_void, count: usize) -> isize;
        }
        let mut buf = [0u8; 64];
        loop {
            let n = unsafe { read(self.rx_fd, buf.as_mut_ptr().cast(), buf.len()) };
            if n <= 0 {
                break;
            }
        }
    }

    fn poll_fd(&self) -> PollFd {
        PollFd {
            fd: self.rx_fd,
            events: POLLIN,
            revents: 0,
        }
    }
}

#[cfg(unix)]
impl Drop for Waker {
    fn drop(&mut self) {
        unsafe extern "C" {
            fn close(fd: i32) -> i32;
        }
        unsafe {
            close(self.rx_fd);
            close(self.tx_fd);
        }
    }
}

#[cfg(windows)]
struct Waker {
    tx: Mutex<TcpStream>,
    rx: TcpStream,
}

#[cfg(windows)]
impl Waker {
    fn new() -> io::Result<Self> {
        use std::net::{Ipv4Addr, TcpListener};
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let addr = listener.local_addr()?;
        let tx = TcpStream::connect(addr)?;
        let expected_peer = tx.local_addr()?;
        let rx = loop {
            let (sock, peer) = listener.accept()?;
            if peer == expected_peer {
                break sock;
            }
        };
        tx.set_nonblocking(true)?;
        rx.set_nonblocking(true)?;
        let _ = tx.set_nodelay(true);
        Ok(Self {
            tx: Mutex::new(tx),
            rx,
        })
    }

    fn wake(&self) {
        if let Ok(mut tx) = self.tx.lock() {
            let _ = tx.write(&[1u8]);
        }
    }

    fn drain(&self) {
        let mut buf = [0u8; 64];
        loop {
            match (&self.rx).read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
    }

    fn poll_fd(&self) -> PollFd {
        PollFd::new(&self.rx, POLLIN)
    }
}

struct Shared {
    cmd_tx: Mutex<Option<mpsc::Sender<Cmd>>>,
    waker: Waker,
    closed: AtomicBool,
    poll_wakeups: AtomicU64,
    tls_config: Arc<ClientConfig>,
    rng: SystemRandom,
    proxy_override: Option<String>,
    connect_timeout: Duration,
    close_timeout: Duration,
}

/// One opened library's multiplexed desktop WebSocket pool.
pub struct DesktopWsClient {
    shared: Arc<Shared>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

/// Opens a desktop WebSocket pool using the host OS's system TLS trust store and proxy settings.
pub fn open_ws_client() -> Result<Arc<dyn AsyncWebSocketClient>, String> {
    open_ws_with_options(None, None).map(|c| c as Arc<dyn AsyncWebSocketClient>)
}

/// Opens a desktop WebSocket pool with optional exclusive test root CA DER and proxy override.
pub fn open_ws_with_options(
    ca_der: Option<&[u8]>,
    proxy_override: Option<String>,
) -> Result<Arc<DesktopWsClient>, String> {
    open_ws_with_timeouts(
        ca_der,
        proxy_override,
        DEFAULT_CONNECT_TIMEOUT,
        DEFAULT_CLOSE_TIMEOUT,
    )
}

/// Opens a desktop WebSocket pool with configurable connect and close handshake timeouts.
pub fn open_ws_with_timeouts(
    ca_der: Option<&[u8]>,
    proxy_override: Option<String>,
    connect_timeout: Duration,
    close_timeout: Duration,
) -> Result<Arc<DesktopWsClient>, String> {
    let tls_config = build_tls_config(ca_der)?;
    let waker = Waker::new().map_err(|e| format!("cannot create WebSocket waker: {e}"))?;
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let shared = Arc::new(Shared {
        cmd_tx: Mutex::new(Some(cmd_tx)),
        waker,
        closed: AtomicBool::new(false),
        poll_wakeups: AtomicU64::new(0),
        tls_config,
        rng: SystemRandom::new(),
        proxy_override,
        connect_timeout,
        close_timeout,
    });
    let loop_shared = shared.clone();
    let worker = thread::Builder::new()
        .name("exact-ws-pool".into())
        .spawn(move || run_event_loop(loop_shared, cmd_rx))
        .map_err(|e| format!("cannot spawn WebSocket pool thread: {e}"))?;
    Ok(Arc::new(DesktopWsClient {
        shared,
        worker: Mutex::new(Some(worker)),
    }))
}

fn build_tls_config(ca_der: Option<&[u8]>) -> Result<Arc<ClientConfig>, String> {
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut cfg = if let Some(der) = ca_der {
        let mut roots = RootCertStore::empty();
        roots
            .add(CertificateDer::from(der.to_vec()))
            .map_err(|e| format!("invalid test CA DER: {e}"))?;
        ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| format!("TLS config failed: {e}"))?
            .with_root_certificates(roots)
            .with_no_client_auth()
    } else {
        ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .and_then(BuilderVerifierExt::with_platform_verifier)
            .map_err(|e| format!("system TLS verifier failed: {e}"))?
            .with_no_client_auth()
    };
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(cfg))
}

impl DesktopWsClient {
    /// Number of times `poll`/`WSAPoll` has returned (used to verify zero idle busy wakeups).
    pub fn poll_wakeups(&self) -> u64 {
        self.shared.poll_wakeups.load(Ordering::Relaxed)
    }

    fn send_cmd(&self, cmd: Cmd) {
        if let Some(tx) = self
            .shared
            .cmd_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            if tx.send(cmd).is_ok() {
                self.shared.waker.wake();
            }
        }
    }
}

impl AsyncWebSocketClient for DesktopWsClient {
    fn connect(&self, id: u64, req: SocketOpenRequest, on_event: OnWsEvent) {
        if self.shared.closed.load(Ordering::Acquire) {
            return;
        }
        self.send_cmd(Cmd::Connect { id, req, on_event });
    }

    fn send(&self, id: u64, seq: u64, frame: WsFrame) {
        if self.shared.closed.load(Ordering::Acquire) {
            return;
        }
        self.send_cmd(Cmd::Send { id, seq, frame });
    }

    fn read_batch(&self, id: u64) {
        self.send_cmd(Cmd::Read { id, credits: 0 });
    }

    fn read(&self, id: u64, credits: u32) {
        if credits == 0 {
            return;
        }
        if self.shared.closed.load(Ordering::Acquire) {
            return;
        }
        self.send_cmd(Cmd::Read { id, credits });
    }

    fn close(&self, id: u64, code: u16, reason: String) {
        if self.shared.closed.load(Ordering::Acquire) {
            return;
        }
        self.send_cmd(Cmd::Close { id, code, reason });
    }

    fn drop_socket(&self, id: u64) {
        self.send_cmd(Cmd::DropSocket { id });
    }
}

impl Drop for DesktopWsClient {
    fn drop(&mut self) {
        self.shared.closed.store(true, Ordering::Release);
        self.send_cmd(Cmd::Shutdown);
        let _ = self
            .shared
            .cmd_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        self.shared.waker.wake();
        if let Some(handle) = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take() {
            if handle.thread().id() != thread::current().id() {
                let _ = handle.join();
            }
        }
    }
}

fn random_bytes<const N: usize>(rng: &SystemRandom) -> Result<[u8; N], WsFailure> {
    let mut out = [0u8; N];
    rng.fill(&mut out)
        .map_err(|_| WsFailure::new(WsErrorKind::Other, "system CSPRNG unavailable"))?;
    Ok(out)
}

fn next_poll_timeout_ms(conns: &BTreeMap<u64, Conn>) -> i32 {
    let mut earliest: Option<Instant> = None;
    for c in conns.values() {
        if c.terminated {
            continue;
        }
        for d in [c.connect_deadline, c.close_deadline].into_iter().flatten() {
            earliest = Some(match earliest {
                Some(prev) => prev.min(d),
                None => d,
            });
        }
    }
    match earliest {
        None => -1,
        Some(t) => {
            let now = Instant::now();
            if t <= now {
                1
            } else {
                t.saturating_duration_since(now)
                    .as_millis()
                    .clamp(1, i32::MAX as u128) as i32
            }
        }
    }
}

fn process_deadlines(conns: &mut BTreeMap<u64, Conn>) {
    let now = Instant::now();
    let mut dead = Vec::new();
    for (&id, conn) in conns.iter_mut() {
        if conn.terminated {
            dead.push(id);
            continue;
        }
        if !conn.ws_opened && conn.connect_deadline.is_some_and(|d| now >= d) {
            conn.dial_cancel.store(true, Ordering::Release);
            fail_conn(
                conn,
                WsFailure::new(WsErrorKind::Timeout, "WebSocket connect timed out"),
            );
            dead.push(id);
            continue;
        }
        if conn.closing && conn.close_deadline.is_some_and(|d| now >= d) {
            terminate_closed(conn, 1006, "close handshake timed out".into(), false);
            dead.push(id);
        }
    }
    for id in dead {
        conns.remove(&id);
    }
}

fn run_event_loop(shared: Arc<Shared>, cmd_rx: mpsc::Receiver<Cmd>) {
    let mut conns: BTreeMap<u64, Conn> = BTreeMap::new();
    let mut read_buf = vec![0u8; 64 * 1024];
    let mut poll_ids: Vec<u64> = Vec::new();
    let mut fds: Vec<PollFd> = Vec::new();

    loop {
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                Cmd::Shutdown => {
                    for (_, mut c) in std::mem::take(&mut conns) {
                        c.dial_cancel.store(true, Ordering::Release);
                        fail_pending_sends(&mut c, "WebSocket pool closed");
                    }
                    return;
                }
                Cmd::Connect { id, req, on_event } => {
                    if let Some(mut prev) = conns.remove(&id) {
                        prev.dial_cancel.store(true, Ordering::Release);
                        fail_conn(
                            &mut prev,
                            WsFailure::new(WsErrorKind::Cancelled, "duplicate socket id replaced"),
                        );
                    }
                    start_connect(&shared, &mut conns, id, req, on_event);
                }
                Cmd::Connected { id, result } => {
                    finish_connect(&shared, &mut conns, id, result);
                }
                Cmd::Send { id, seq, frame } => {
                    if let Some(conn) = conns.get_mut(&id) {
                        if !conn.ws_opened && !conn.terminated && !conn.closing {
                            conn.pre_open_sends.push_back((seq, frame));
                        } else {
                            queue_ws_frame(&shared.rng, conn, seq, frame);
                            pump_write(conn);
                            maybe_finish_after_drain(conn);
                            if conn.terminated {
                                conns.remove(&id);
                            }
                        }
                    }
                }
                Cmd::Read { id, credits } => {
                    if let Some(conn) = conns.get_mut(&id) {
                        if credits == 0 {
                            conn.read_pending = true;
                        } else {
                            conn.credits = conn.credits.saturating_add(credits);
                        }
                        if conn.ws_opened {
                            drain_frames(&shared.rng, conn, shared.close_timeout);
                            maybe_finish_after_drain(conn);
                        }
                        if conn.terminated {
                            conns.remove(&id);
                        }
                    }
                }
                Cmd::Close { id, code, reason } => {
                    if let Some(conn) = conns.get_mut(&id) {
                        handle_close_cmd(&shared, conn, code, reason);
                        if conn.terminated {
                            conns.remove(&id);
                        }
                    }
                }
                Cmd::DropSocket { id } => {
                    if let Some(mut conn) = conns.remove(&id) {
                        conn.dial_cancel.store(true, Ordering::Release);
                        conn.terminated = true;
                        fail_pending_sends(&mut conn, "WebSocket dropped");
                    }
                }
            }
        }

        process_deadlines(&mut conns);

        poll_ids.clear();
        fds.clear();
        fds.push(shared.waker.poll_fd());
        for (&id, conn) in &conns {
            let Some(stream) = &conn.stream else {
                continue;
            };
            let want_read = !conn.peer_eof
                && (!conn.ws_opened
                    || conn.tls.as_ref().is_some_and(|t| t.is_handshaking())
                    || conn.read_pending
                    || conn.credits > 0
                    || conn.closing);
            let want_write = conn.raw_out_off < conn.raw_out.len()
                || !conn.out_queue.is_empty()
                || conn.tls.as_ref().is_some_and(|t| t.wants_write());
            let mut events: i16 = 0;
            if want_read {
                events |= POLLIN;
            }
            if want_write {
                events |= POLLOUT;
            }
            if events != 0 {
                poll_ids.push(id);
                fds.push(PollFd::new(stream, events));
            }
        }

        let timeout_ms = next_poll_timeout_ms(&conns);
        let rc = poll_fds(&mut fds, timeout_ms);
        shared.poll_wakeups.fetch_add(1, Ordering::Relaxed);
        if rc <= 0 {
            continue;
        }
        if (fds[0].revents & POLLIN) != 0 {
            shared.waker.drain();
        }

        let mut dead = Vec::new();
        for (idx, &id) in poll_ids.iter().enumerate() {
            let revents = fds[idx + 1].revents;
            if revents == 0 {
                continue;
            }
            let Some(conn) = conns.get_mut(&id) else {
                continue;
            };
            if (revents & POLLNVAL) != 0 {
                fail_conn(
                    conn,
                    WsFailure::new(WsErrorKind::Other, "WebSocket descriptor invalidated"),
                );
                dead.push(id);
                continue;
            }
            if (revents & POLLOUT) != 0 && !conn.terminated {
                pump_write(conn);
                maybe_finish_after_drain(conn);
            }
            if (revents & (POLLIN | POLLHUP | POLLERR)) != 0 && !conn.terminated {
                pump_read(&shared, conn, &mut read_buf);
                maybe_finish_after_drain(conn);
            }
            if conn.terminated {
                dead.push(id);
            }
        }
        for id in dead {
            conns.remove(&id);
        }
    }
}

fn handle_close_cmd(shared: &Shared, conn: &mut Conn, code: u16, reason: String) {
    if conn.terminated {
        return;
    }
    if !conn.ws_opened {
        conn.dial_cancel.store(true, Ordering::Release);
        terminate_closed(conn, 1006, reason, false);
        return;
    }
    if conn.close_sent || conn.closing {
        return;
    }
    if reason.len() > 123 {
        fail_conn(
            conn,
            WsFailure::new(WsErrorKind::InvalidInput, "close reason exceeds 123 bytes"),
        );
        return;
    }
    conn.close_sent = true;
    conn.closing = true;
    conn.close_deadline = Some(Instant::now() + shared.close_timeout);
    let payload = if code == 0 || code == 1005 {
        Vec::new()
    } else {
        rfc6455::encode_close_payload(code, &reason)
    };
    let mask = match random_bytes::<4>(&shared.rng) {
        Ok(m) => m,
        Err(e) => {
            fail_conn(conn, e);
            return;
        }
    };
    let encoded = rfc6455::encode_client_frame(OP_CLOSE, &payload, mask);
    queue_plain_bytes(conn, encoded, 0);
    pump_write(conn);
    maybe_finish_after_drain(conn);
}

fn start_connect(
    shared: &Arc<Shared>,
    conns: &mut BTreeMap<u64, Conn>,
    id: u64,
    req: SocketOpenRequest,
    on_event: OnWsEvent,
) {
    let entropy = match random_bytes::<16>(&shared.rng) {
        Ok(b) => b,
        Err(e) => {
            on_event(WsEvent::Failed(e));
            return;
        }
    };
    let key = rfc6455::generate_key(entropy);
    let handshake_req =
        match rfc6455::build_handshake_request(&req.url, &key, &req.headers, &req.protocols) {
            Ok(b) => b,
            Err(why) => {
                on_event(WsEvent::Failed(WsFailure::new(
                    WsErrorKind::InvalidInput,
                    why,
                )));
                return;
            }
        };
    let dial_cancel = Arc::new(AtomicBool::new(false));
    conns.insert(
        id,
        Conn {
            on_event,
            dial_cancel: dial_cancel.clone(),
            stream: None,
            tls: None,
            ws_opened: false,
            expected_key: key.clone(),
            protocols: req.protocols.clone(),
            handshake_in: Vec::new(),
            decoder: FrameDecoder::new(),
            out_queue: VecDeque::new(),
            raw_out: Vec::new(),
            raw_out_off: 0,
            raw_enqueued_total: 0,
            raw_written_total: 0,
            tls_pending_acks: VecDeque::new(),
            pre_open_sends: VecDeque::new(),
            credits: 0,
            read_pending: false,
            connect_deadline: Some(Instant::now() + shared.connect_timeout),
            close_sent: false,
            closing: false,
            close_deadline: None,
            peer_closed: None,
            peer_eof: false,
            terminated: false,
        },
    );
    let shared_bg = shared.clone();
    let url = req.url;
    let protocols = req.protocols;
    let proxy_override = shared.proxy_override.clone();
    let connect_timeout = shared.connect_timeout;
    let spawned = thread::Builder::new()
        .name("exact-ws-dial".into())
        .spawn(move || {
            let res = dial_tcp(
                &url,
                handshake_req,
                key,
                protocols,
                proxy_override.as_deref(),
                connect_timeout,
                &dial_cancel,
            );
            if let Some(tx) = shared_bg
                .cmd_tx
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
            {
                let _ = tx.send(Cmd::Connected { id, result: res });
                shared_bg.waker.wake();
            }
        });
    if let Err(e) = spawned {
        if let Some(mut conn) = conns.remove(&id) {
            fail_conn(
                &mut conn,
                WsFailure::new(
                    WsErrorKind::Other,
                    format!("cannot start WebSocket connect thread: {e}"),
                ),
            );
        }
    }
}

fn finish_connect(
    shared: &Arc<Shared>,
    conns: &mut BTreeMap<u64, Conn>,
    id: u64,
    result: Result<ConnectedSock, WsFailure>,
) {
    let Some(conn) = conns.get_mut(&id) else {
        return;
    };
    let sock = match result {
        Ok(s) => s,
        Err(why) => {
            fail_conn(conn, why);
            conns.remove(&id);
            return;
        }
    };
    if sock.secure {
        let server_name = match ServerName::try_from(sock.host.clone()) {
            Ok(n) => n,
            Err(_) => {
                fail_conn(
                    conn,
                    WsFailure::new(
                        WsErrorKind::InvalidInput,
                        format!("invalid TLS server name: {}", sock.host),
                    ),
                );
                conns.remove(&id);
                return;
            }
        };
        let tls = match ClientConnection::new(shared.tls_config.clone(), server_name) {
            Ok(c) => c,
            Err(e) => {
                fail_conn(
                    conn,
                    WsFailure::new(WsErrorKind::Tls, format!("TLS setup failed: {e}")),
                );
                conns.remove(&id);
                return;
            }
        };
        conn.tls = Some(tls);
    }
    conn.stream = Some(sock.stream);
    conn.expected_key = sock.expected_key;
    conn.protocols = sock.protocols;
    queue_plain_bytes(conn, sock.handshake_req, 0);
    if !sock.prefetched.is_empty() {
        if let Some(tls) = &mut conn.tls {
            let mut cursor = io::Cursor::new(&sock.prefetched);
            let _ = tls.read_tls(&mut cursor);
            if let Err(e) = tls.process_new_packets() {
                fail_conn(
                    conn,
                    WsFailure::new(WsErrorKind::Tls, format!("TLS error: {e}")),
                );
                conns.remove(&id);
                return;
            }
            let mut tmp = [0u8; 4096];
            while let Ok(n) = tls.reader().read(&mut tmp) {
                if n == 0 {
                    break;
                }
                conn.handshake_in.extend_from_slice(&tmp[..n]);
            }
        } else {
            conn.handshake_in.extend_from_slice(&sock.prefetched);
        }
        try_parse_handshake(shared, conn);
    }
    if !conn.terminated {
        pump_write(conn);
        if conn.ws_opened && !conn.terminated {
            drain_frames(&shared.rng, conn, shared.close_timeout);
            maybe_finish_after_drain(conn);
        }
    }
    if conn.terminated {
        conns.remove(&id);
    }
}

fn queue_ws_frame(rng: &SystemRandom, conn: &mut Conn, seq: u64, frame: WsFrame) {
    if conn.terminated || !conn.ws_opened || conn.close_sent || conn.closing {
        (conn.on_event)(WsEvent::Sent {
            seq,
            ok: false,
            reason: "socket is not open".into(),
        });
        return;
    }
    let opcode = match frame.kind {
        WsMessageKind::Text => OP_TEXT,
        WsMessageKind::Binary => OP_BINARY,
        WsMessageKind::Ping => OP_PING,
        WsMessageKind::Pong => OP_PONG,
    };
    if matches!(opcode, OP_PING | OP_PONG) && frame.payload.len() > 125 {
        (conn.on_event)(WsEvent::Sent {
            seq,
            ok: false,
            reason: "control frame payload exceeds 125 bytes".into(),
        });
        return;
    }
    let mask = match random_bytes::<4>(rng) {
        Ok(m) => m,
        Err(e) => {
            (conn.on_event)(WsEvent::Sent {
                seq,
                ok: false,
                reason: e.message,
            });
            return;
        }
    };
    let encoded = rfc6455::encode_client_frame(opcode, &frame.payload, mask);
    queue_plain_bytes(conn, encoded, seq);
}

fn queue_plain_bytes(conn: &mut Conn, bytes: Vec<u8>, seq: u64) {
    conn.out_queue.push_back(OutChunk {
        bytes,
        offset: 0,
        seq,
    });
}

fn pump_write(conn: &mut Conn) {
    let Some(stream) = &mut conn.stream else {
        return;
    };
    if let Some(tls) = &mut conn.tls {
        while let Some(front) = conn.out_queue.front_mut() {
            let slice = &front.bytes[front.offset..];
            match tls.writer().write(slice) {
                Ok(n) if n > 0 => {
                    front.offset += n;
                    if front.offset >= front.bytes.len() {
                        let done = conn.out_queue.pop_front().unwrap();
                        while tls.wants_write() {
                            let before = conn.raw_out.len();
                            if tls.write_tls(&mut conn.raw_out).is_err() {
                                if done.seq != 0 {
                                    conn.tls_pending_acks.push_back((u64::MAX, done.seq));
                                }
                                fail_conn(
                                    conn,
                                    WsFailure::new(WsErrorKind::Tls, "TLS write failed"),
                                );
                                return;
                            }
                            conn.raw_enqueued_total = conn
                                .raw_enqueued_total
                                .saturating_add((conn.raw_out.len() - before) as u64);
                        }
                        if done.seq != 0 {
                            conn.tls_pending_acks
                                .push_back((conn.raw_enqueued_total, done.seq));
                        }
                    }
                }
                _ => break,
            }
        }
        while tls.wants_write() {
            let before = conn.raw_out.len();
            if tls.write_tls(&mut conn.raw_out).is_err() {
                fail_conn(conn, WsFailure::new(WsErrorKind::Tls, "TLS write failed"));
                return;
            }
            conn.raw_enqueued_total = conn
                .raw_enqueued_total
                .saturating_add((conn.raw_out.len() - before) as u64);
        }
        while conn.raw_out_off < conn.raw_out.len() {
            match stream.write(&conn.raw_out[conn.raw_out_off..]) {
                Ok(0) => {
                    handle_io_error(conn, "socket closed during write".into());
                    return;
                }
                Ok(n) => {
                    conn.raw_out_off += n;
                    conn.raw_written_total = conn.raw_written_total.saturating_add(n as u64);
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => {
                    handle_io_error(conn, format!("WebSocket write failed: {e}"));
                    return;
                }
            }
        }
        if conn.raw_out_off >= conn.raw_out.len() {
            conn.raw_out.clear();
            conn.raw_out_off = 0;
        }
        while let Some(&(end_byte, seq)) = conn.tls_pending_acks.front() {
            if conn.raw_written_total >= end_byte {
                conn.tls_pending_acks.pop_front();
                (conn.on_event)(WsEvent::Sent {
                    seq,
                    ok: true,
                    reason: String::new(),
                });
            } else {
                break;
            }
        }
    } else {
        while let Some(front) = conn.out_queue.front_mut() {
            match stream.write(&front.bytes[front.offset..]) {
                Ok(0) => {
                    handle_io_error(conn, "socket closed during write".into());
                    return;
                }
                Ok(n) => {
                    front.offset += n;
                    if front.offset >= front.bytes.len() {
                        let done = conn.out_queue.pop_front().unwrap();
                        if done.seq != 0 {
                            (conn.on_event)(WsEvent::Sent {
                                seq: done.seq,
                                ok: true,
                                reason: String::new(),
                            });
                        }
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => {
                    handle_io_error(conn, format!("WebSocket write failed: {e}"));
                    return;
                }
            }
        }
    }
}

fn handle_io_error(conn: &mut Conn, msg: String) {
    if conn.ws_opened {
        terminate_closed(conn, 1006, msg, false);
    } else {
        fail_conn(conn, WsFailure::new(WsErrorKind::NoConnection, msg));
    }
}

fn pump_read(shared: &Shared, conn: &mut Conn, read_buf: &mut [u8]) {
    let mut plaintext = Vec::new();
    {
        let Some(stream) = &mut conn.stream else {
            return;
        };
        if let Some(tls) = &mut conn.tls {
            loop {
                match tls.read_tls(stream) {
                    Ok(0) => {
                        conn.peer_eof = true;
                        break;
                    }
                    Ok(_) => {
                        if let Err(e) = tls.process_new_packets() {
                            fail_conn(
                                conn,
                                WsFailure::new(WsErrorKind::Tls, format!("TLS error: {e}")),
                            );
                            return;
                        }
                        loop {
                            match tls.reader().read(read_buf) {
                                Ok(0) => break,
                                Ok(n) => plaintext.extend_from_slice(&read_buf[..n]),
                                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                                Err(e) => {
                                    handle_io_error(conn, format!("TLS read error: {e}"));
                                    return;
                                }
                            }
                            if conn.ws_opened && plaintext.len() >= MAX_PLAINTEXT_READ_PER_TURN {
                                break;
                            }
                        }
                        if conn.ws_opened && plaintext.len() >= MAX_PLAINTEXT_READ_PER_TURN {
                            break;
                        }
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) => {
                        handle_io_error(conn, format!("socket read error: {e}"));
                        return;
                    }
                }
            }
        } else {
            loop {
                match stream.read(read_buf) {
                    Ok(0) => {
                        conn.peer_eof = true;
                        break;
                    }
                    Ok(n) => {
                        plaintext.extend_from_slice(&read_buf[..n]);
                        if conn.ws_opened && plaintext.len() >= MAX_PLAINTEXT_READ_PER_TURN {
                            break;
                        }
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) => {
                        handle_io_error(conn, format!("socket read error: {e}"));
                        return;
                    }
                }
            }
        }
    }
    if conn.tls.as_ref().is_some_and(|t| t.wants_write()) {
        pump_write(conn);
        if conn.terminated {
            return;
        }
    }

    if !plaintext.is_empty() {
        if !conn.ws_opened {
            conn.handshake_in.extend_from_slice(&plaintext);
            try_parse_handshake(shared, conn);
        } else {
            conn.decoder.push(&plaintext);
        }
    }

    if conn.ws_opened && !conn.terminated {
        drain_frames(&shared.rng, conn, shared.close_timeout);
    } else if conn.peer_eof && !conn.terminated {
        fail_conn(
            conn,
            WsFailure::new(
                WsErrorKind::NoConnection,
                "WebSocket closed before handshake completed",
            ),
        );
    }
}

fn try_parse_handshake(shared: &Shared, conn: &mut Conn) {
    match rfc6455::parse_handshake_response(&conn.handshake_in, &conn.expected_key, &conn.protocols)
    {
        Ok(Some((consumed, opened))) => {
            let leftover = conn.handshake_in.split_off(consumed);
            conn.handshake_in.clear();
            conn.ws_opened = true;
            conn.connect_deadline = None;
            (conn.on_event)(WsEvent::Opened(opened));
            if !leftover.is_empty() {
                conn.decoder.push(&leftover);
            }
            while let Some((seq, frame)) = conn.pre_open_sends.pop_front() {
                queue_ws_frame(&shared.rng, conn, seq, frame);
            }
            pump_write(conn);
        }
        Ok(None) => {}
        Err(err) => {
            fail_conn(conn, err.into_ws_failure());
        }
    }
}

fn drain_frames(rng: &SystemRandom, conn: &mut Conn, close_timeout: Duration) {
    let mut messages = Vec::new();
    let deliver = |conn: &mut Conn, messages: &mut Vec<_>| {
        if !messages.is_empty() {
            conn.read_pending = false;
            (conn.on_event)(WsEvent::Messages(std::mem::take(messages)));
        }
    };
    while !conn.terminated && conn.peer_closed.is_none() {
        if conn.credits == 0 && !conn.read_pending && !conn.closing {
            break;
        }
        let (kind, payload) = match conn.decoder.next_event() {
            Ok(Some(DecodedFrame::Text(t))) => (WsMessageKind::Text, t.into_bytes()),
            Ok(Some(DecodedFrame::Binary(b))) => (WsMessageKind::Binary, b),
            Ok(Some(DecodedFrame::Pong(p))) => (WsMessageKind::Pong, p),
            Ok(Some(DecodedFrame::Ping(p))) => {
                if !conn.close_sent {
                    if let Ok(mask) = random_bytes::<4>(rng) {
                        queue_plain_bytes(conn, rfc6455::encode_client_frame(OP_PONG, &p, mask), 0);
                    }
                }
                continue;
            }
            Ok(Some(DecodedFrame::Close { code, reason })) => {
                deliver(conn, &mut messages);
                conn.peer_closed = Some((code, reason));
                if !conn.close_sent {
                    conn.close_sent = true;
                    conn.closing = true;
                    conn.close_deadline = Some(Instant::now() + close_timeout);
                    // RFC 6455 §7.4.1: never send pseudo-code 1005 on the wire.
                    let payload = if code == 1005 {
                        Vec::new()
                    } else {
                        rfc6455::encode_close_payload(code, "")
                    };
                    if let Ok(mask) = random_bytes::<4>(rng) {
                        queue_plain_bytes(
                            conn,
                            rfc6455::encode_client_frame(OP_CLOSE, &payload, mask),
                            0,
                        );
                        pump_write(conn);
                    }
                }
                break;
            }
            Ok(None) => break,
            Err((close_code, why)) => {
                deliver(conn, &mut messages);
                if conn.ws_opened && !conn.close_sent {
                    conn.close_sent = true;
                    if let Ok(mask) = random_bytes::<4>(rng) {
                        let pay = rfc6455::encode_close_payload(close_code, &why);
                        queue_plain_bytes(
                            conn,
                            rfc6455::encode_client_frame(OP_CLOSE, &pay, mask),
                            0,
                        );
                        pump_write(conn);
                    }
                }
                fail_conn(conn, WsFailure::new(WsErrorKind::Protocol, why));
                return;
            }
        };
        if !conn.closing {
            let frame = WsFrame { kind, payload };
            if conn.read_pending {
                messages.push(frame);
            } else {
                conn.credits -= 1;
                (conn.on_event)(WsEvent::Message(frame));
            }
        }
    }
    deliver(conn, &mut messages);
    if !conn.terminated && !conn.out_queue.is_empty() {
        pump_write(conn);
    }
}

fn maybe_finish_after_drain(conn: &mut Conn) {
    if conn.terminated {
        return;
    }
    let writes_drained = conn.out_queue.is_empty() && conn.raw_out_off >= conn.raw_out.len();
    if let Some((code, reason)) = conn.peer_closed.as_ref() {
        if writes_drained {
            let (code, reason) = (*code, reason.clone());
            terminate_closed(conn, code, reason, true);
        }
        return;
    }
    if conn.peer_eof {
        // Wait until all buffered frames in `decoder` are delivered via `credits` before reporting EOF.
        if conn.closing || conn.read_pending || conn.credits > 0 {
            terminate_closed(conn, 1006, "connection closed unexpectedly".into(), false);
        }
    }
}

fn fail_pending_sends(conn: &mut Conn, why: &str) {
    while let Some((_, seq)) = conn.tls_pending_acks.pop_front() {
        (conn.on_event)(WsEvent::Sent {
            seq,
            ok: false,
            reason: why.to_owned(),
        });
    }
    while let Some(pending) = conn.out_queue.pop_front() {
        if pending.seq != 0 {
            (conn.on_event)(WsEvent::Sent {
                seq: pending.seq,
                ok: false,
                reason: why.to_owned(),
            });
        }
    }
    while let Some((seq, _)) = conn.pre_open_sends.pop_front() {
        (conn.on_event)(WsEvent::Sent {
            seq,
            ok: false,
            reason: why.to_owned(),
        });
    }
}

fn terminate_closed(conn: &mut Conn, code: u16, reason: String, clean: bool) {
    if conn.terminated {
        return;
    }
    conn.terminated = true;
    conn.dial_cancel.store(true, Ordering::Release);
    fail_pending_sends(conn, "WebSocket closed");
    (conn.on_event)(WsEvent::Closed {
        code,
        reason,
        clean,
    });
}

fn fail_conn(conn: &mut Conn, failure: WsFailure) {
    if conn.terminated {
        return;
    }
    conn.terminated = true;
    conn.dial_cancel.store(true, Ordering::Release);
    fail_pending_sends(conn, &failure.message);
    (conn.on_event)(WsEvent::Failed(failure));
}

#[cfg(unix)]
const POLLIN: i16 = 0x0001;
#[cfg(unix)]
const POLLOUT: i16 = 0x0004;
#[cfg(unix)]
const POLLERR: i16 = 0x0008;
#[cfg(unix)]
const POLLHUP: i16 = 0x0010;
#[cfg(unix)]
const POLLNVAL: i16 = 0x0020;

#[cfg(windows)]
const POLLIN: i16 = 0x0100; // POLLRDNORM
#[cfg(windows)]
const POLLOUT: i16 = 0x0010; // POLLWRNORM
#[cfg(windows)]
const POLLERR: i16 = 0x0001;
#[cfg(windows)]
const POLLHUP: i16 = 0x0002;
#[cfg(windows)]
const POLLNVAL: i16 = 0x0004;

#[repr(C)]
#[derive(Clone, Copy)]
struct PollFd {
    #[cfg(unix)]
    fd: i32,
    #[cfg(windows)]
    fd: usize,
    events: i16,
    revents: i16,
}

impl PollFd {
    fn new(stream: &TcpStream, events: i16) -> Self {
        Self {
            #[cfg(unix)]
            fd: stream.as_raw_fd(),
            #[cfg(windows)]
            fd: stream.as_raw_socket() as usize,
            events,
            revents: 0,
        }
    }
}

#[cfg(unix)]
fn poll_fds(fds: &mut [PollFd], timeout_ms: i32) -> i32 {
    #[cfg(target_os = "linux")]
    type Nfds = u64;
    #[cfg(not(target_os = "linux"))]
    type Nfds = u32;
    unsafe extern "C" {
        fn poll(fds: *mut PollFd, nfds: Nfds, timeout: i32) -> i32;
    }
    unsafe { poll(fds.as_mut_ptr(), fds.len() as Nfds, timeout_ms) }
}

#[cfg(windows)]
fn poll_fds(fds: &mut [PollFd], timeout_ms: i32) -> i32 {
    #[link(name = "ws2_32")]
    unsafe extern "system" {
        fn WSAPoll(fd_array: *mut PollFd, fds: u32, timeout: i32) -> i32;
    }
    unsafe { WSAPoll(fds.as_mut_ptr(), fds.len() as u32, timeout_ms) }
}

#[cfg(test)]
#[path = "ws_tests.rs"]
mod tests;
