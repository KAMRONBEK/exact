//! Event-driven pooled streaming HTTP and background transfers for compiled app libraries
//! (LLP 1279, LLP 1279.000 D4, step 5b).
//!
//! No concurrency cap and no thread per request: both whole-reply `EXACT_SEND` and streaming
//! `EXACT_HTTP_OPEN` run through the same [`exact_service_http::HttpExchange`] state machine over
//! one platform [`AsyncHttpClient`] per opened library, closed when that opening or the session
//! ends (P12). Replies on native hosts have no 16 MB cap.

use exact_library_carrier::{
    abi, HttpBodySpec, HttpOpenRequest, HttpResponseSpec, HttpStreamEvent, Replies, Reply,
    ReplyFailure, Request, ServiceError, ServiceOp, ServiceReply, Services, Table, Timeout, Token,
    TransferEventWire, TransferReply, TransferRequest,
};
use exact_plan::Value;
use exact_service_authority::CapSecSession;
use exact_service_http::{
    admit_transfer, b64_encode, classify_carrier_error, generate_transfer_id, AdmittedHop,
    AsyncHttpClient, BackgroundTransferBackend, CarrierError, HeadOutcome, HopBody, HopDest,
    HopEvent, HopRequest, HopTimeout, HttpExchange, NetErrorKind, TransferDirection,
    TransferEventKind, TransferInfo, TransferNotification, TransferSpec, TransferUpdate,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{mpsc, Arc, Mutex},
};

/// Upper bound on single upfront `Content-Length` pre-reservation for buffered replies so a
/// bogus multi-gigabyte header cannot cause an upfront OOM allocation before bytes arrive.
const MAX_PREALLOC_BYTES: usize = 256 * 1024 * 1024;

/// Creates one pooled asynchronous streaming HTTP client for one opened library.
pub type MakeClient = dyn Fn() -> Result<Arc<dyn AsyncHttpClient>, String> + Send + Sync;

pub struct Network(Arc<Shared>);

struct Shared {
    session: CapSecSession,
    make_client: Arc<MakeClient>,
    replies: Replies,
    file_root: Option<PathBuf>,
    transfers: Option<Arc<dyn BackgroundTransferBackend>>,
    transfer_worker: Mutex<Option<mpsc::Sender<Box<dyn FnOnce() + Send>>>>,
    state: Arc<Mutex<State>>,
}

struct ActiveRequest {
    token: Token,
    hop_id: u64,
    client: Arc<dyn AsyncHttpClient>,
    hop_url: String,
    exchange: HttpExchange,
    admitted: AdmittedHop,
    mode: DeliveryMode,
    head_accepted: bool,
}

enum ActiveSlot {
    Live(ActiveRequest),
    /// Placeholder kept while cancelling hop `hop_id` and starting its redirect target so a
    /// concurrent `stop`, `HttpCancel`, or `close_opening` removes the key and stops the redirect.
    Redirecting {
        hop_id: u64,
    },
}

impl ActiveSlot {
    fn hop_id(&self) -> u64 {
        match self {
            Self::Live(req) => req.hop_id,
            Self::Redirecting { hop_id } => *hop_id,
        }
    }
}

#[derive(Default)]
struct BufferedBody {
    bytes: Vec<u8>,
    has_body: bool,
}

enum DeliveryMode {
    /// Legacy `EXACT_SEND` (whole reply assembled from the same streaming chunks).
    /// Copying and pre-reservation happen under `body`'s per-request lock, never under `State`.
    Buffered {
        status: u16,
        headers: Vec<(String, String)>,
        expected_len: Option<usize>,
        body: Arc<Mutex<BufferedBody>>,
    },
    /// Pull-based `EXACT_HTTP_OPEN` streaming response.
    Stream {
        download_done: u64,
        download_total: Option<u64>,
    },
    /// Direct file download `EXACT_HTTP_OPEN` with `HopDest::File`.
    File,
}

#[derive(Default)]
struct State {
    closed: bool,
    next_hop: u64,
    /// Openings already closed; prevents late redirects or connects from recreating a pool.
    closed_openings: BTreeSet<u64>,
    /// One platform connection pool per library opening, dropped when the opening closes (P12).
    clients: BTreeMap<u64, Arc<dyn AsyncHttpClient>>,
    /// Live requests keyed by `(opening, request_id)` for streaming reads, body pushes, and cancel.
    active: BTreeMap<(u64, u64), ActiveSlot>,
}

/// Cancels all in-flight requests and drops every per-opening connection pool when the session
/// closes, even if a library's own thread is still inside a turn.
pub struct Closes(Arc<Mutex<State>>);

impl Drop for Closes {
    fn drop(&mut self) {
        let (active, clients) = {
            let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
            state.closed = true;
            (
                std::mem::take(&mut state.active),
                std::mem::take(&mut state.clients),
            )
        };
        for (_, slot) in active {
            if let ActiveSlot::Live(req) = slot {
                req.client.cancel(req.hop_id);
            }
        }
        drop(clients);
    }
}

fn map_timeout(timeout: Timeout) -> HopTimeout {
    match timeout {
        Timeout::Idle => HopTimeout::Idle,
        Timeout::None => HopTimeout::None,
        Timeout::LimitMs(ms) => HopTimeout::LimitMs(ms),
    }
}

fn format_error(url: &str, why: CarrierError) -> (NetErrorKind, String) {
    let kind = classify_carrier_error(&why);
    let msg = match why {
        CarrierError::Denied(denial) => {
            format!(
                "{url} is outside grants in app.json: {}",
                denial.operation_summary
            )
        }
        CarrierError::InvalidInput(why)
        | CarrierError::HeapBudgetExceeded(why)
        | CarrierError::Transport(why) => why,
    };
    (kind, msg)
}

fn known_uncompressed_length(headers: &[(String, String)]) -> Option<usize> {
    if headers.iter().any(|(k, v)| {
        k.eq_ignore_ascii_case("content-encoding") && !v.trim().eq_ignore_ascii_case("identity")
    }) {
        return None;
    }
    let mut found = None;
    for (k, v) in headers {
        if k.eq_ignore_ascii_case("content-length") {
            let len = v.trim().parse::<usize>().ok()?;
            if let Some(prev) = found {
                if prev != len {
                    return None;
                }
            } else {
                found = Some(len);
            }
        }
    }
    found
}

/// Resolves a file path for `body_file`, `save_to_file`, or background transfers.
/// Relative paths resolve under `file_root` (matching `files::private`) while rejecting `..`.
pub fn resolve_transfer_path(file_root: Option<&Path>, raw: &str) -> Result<String, String> {
    if raw.is_empty() || raw.contains('\0') {
        return Err("file path must not be empty".into());
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        return Ok(raw.to_owned());
    }
    let Some(root) = file_root else {
        return Ok(raw.to_owned());
    };
    let mut resolved = root.to_path_buf();
    for part in raw.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains('\\') {
            return Err(format!("path escapes app private directory: {raw}"));
        }
        resolved.push(part);
    }
    Ok(resolved.to_string_lossy().into_owned())
}

impl Network {
    pub fn new(
        grants: &str,
        make_client: Arc<MakeClient>,
    ) -> Result<(impl FnOnce(Replies) -> Self, Closes), String> {
        Self::new_with_options(grants, make_client, None, None)
    }

    pub fn new_with_options(
        grants: &str,
        make_client: Arc<MakeClient>,
        file_root: Option<PathBuf>,
        transfers: Option<Arc<dyn BackgroundTransferBackend>>,
    ) -> Result<(impl FnOnce(Replies) -> Self, Closes), String> {
        let fetch: Vec<_> = grants
            .lines()
            .filter(|line| line.split_whitespace().next() == Some("net.fetch"))
            .collect();
        let policy = exact_grants::policy::AppGrantPolicy {
            app: exact_grants::GrantSet::parse(&fetch.join("\n"))?,
            ..exact_grants::policy::AppGrantPolicy::empty()
        };
        let policy = policy.resolve(&Default::default());
        let session = CapSecSession::new(Arc::new(policy.map_err(|why| why.join("; "))?));
        let state = Arc::<Mutex<State>>::default();
        let closes = Closes(state.clone());
        let network = move |replies: Replies| {
            if let Some(backend) = &transfers {
                let r = replies.clone();
                backend.set_listener(Arc::new(move |update: TransferUpdate| {
                    r.push_transfer_event(None, wire_transfer_update(update));
                }));
            }
            Self(Arc::new(Shared {
                session,
                make_client,
                replies,
                file_root,
                transfers,
                transfer_worker: Mutex::new(None),
                state,
            }))
        };
        Ok((network, closes))
    }
}

impl Services for Network {
    fn send(&mut self, token: Token, request: Request) {
        let url = request.url.clone();
        let body = match request.body {
            Some(table) if !table.is_empty() => HopBody::from_bytes(table.bytes().to_vec()),
            _ => HopBody::Empty,
        };
        let exchange = match HttpExchange::new(
            self.0.session.clone(),
            exact_grants::policy::APP_PRINCIPAL,
            request.url,
            &request.method,
            request.headers,
            body,
            HopDest::Stream,
            None,
            map_timeout(request.timeout),
        ) {
            Ok(exchange) => exchange.with_tag(token.call_id()),
            Err(why) => {
                let (kind, reason) = format_error(&url, why);
                let kind = kind as u8;
                self.0
                    .replies
                    .give(token, Err(ReplyFailure { kind, reason }));
                return;
            }
        };
        self.0.start_hop(
            token,
            None,
            exchange,
            DeliveryMode::Buffered {
                status: 0,
                headers: Vec::new(),
                expected_len: None,
                body: Arc::default(),
            },
            &url,
        );
    }

    fn stop(&mut self, token: Token) {
        let cancelled = self
            .0
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .active
            .remove(&(token.opening(), token.request_id()));
        if let Some(ActiveSlot::Live(req)) = cancelled {
            req.client.cancel(req.hop_id);
        }
    }

    fn close_opening(&mut self, opening: u64) {
        let (cancelled, client) = {
            let mut state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
            state.closed_openings.insert(opening);
            let cancelled: Vec<_> = state
                .active
                .extract_if(.., |(op, _), _| *op == opening)
                .filter_map(|(_, slot)| match slot {
                    ActiveSlot::Live(req) => Some((req.hop_id, req.client)),
                    ActiveSlot::Redirecting { .. } => None,
                })
                .collect();
            let client = state.clients.remove(&opening);
            (cancelled, client)
        };
        for (hop_id, client) in cancelled {
            client.cancel(hop_id);
        }
        drop(client);
    }

    fn clock(&mut self) -> Option<exact_library_carrier::ClockSample> {
        None
    }

    fn service(&mut self, op: ServiceOp) {
        match op {
            ServiceOp::HttpOpen { token, req } => self.0.open_http(token, req),
            ServiceOp::HttpRead { opening, request } => {
                let target = {
                    let state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
                    match state.active.get(&(opening, request)) {
                        Some(ActiveSlot::Live(r)) => Some((r.hop_id, r.client.clone())),
                        _ => None,
                    }
                };
                if let Some((hop_id, client)) = target {
                    client.read_next(hop_id);
                }
            }
            ServiceOp::HttpBodyChunk {
                opening,
                request,
                bytes,
                eof,
            } => {
                let target = {
                    let state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
                    match state.active.get(&(opening, request)) {
                        Some(ActiveSlot::Live(r)) => Some((r.hop_id, r.client.clone())),
                        _ => None,
                    }
                };
                if let Some((hop_id, client)) = target {
                    let data = bytes.map_or_else(Vec::new, |t| t.bytes().to_vec());
                    client.push_body(hop_id, data, eof);
                }
            }
            ServiceOp::HttpCancel { opening, request } => {
                let cancelled = self
                    .0
                    .state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .active
                    .remove(&(opening, request));
                if let Some(ActiveSlot::Live(req)) = cancelled {
                    req.client.cancel(req.hop_id);
                }
            }
            ServiceOp::Transfer { token, req } => self.0.handle_transfer(token, req),
            other => {
                exact_library_carrier::refuse_unsupported_service(
                    &self.0.replies,
                    other,
                    "this host does not provide this service",
                );
            }
        }
    }
}

impl Shared {
    fn open_http(self: &Arc<Self>, token: Token, req: HttpOpenRequest) {
        let url = req.url.clone();
        let body = match req.body {
            HttpBodySpec::None => HopBody::Empty,
            HttpBodySpec::Bytes(table) => HopBody::from_bytes(table.bytes().to_vec()),
            HttpBodySpec::Stream { length } => HopBody::Stream { length },
            HttpBodySpec::File {
                path,
                start,
                length,
            } => match resolve_transfer_path(self.file_root.as_deref(), &path) {
                Ok(resolved) => HopBody::File {
                    path: resolved,
                    start,
                    length,
                },
                Err(why) => {
                    self.replies.push_http(
                        token,
                        HttpStreamEvent::Failed {
                            kind: abi::net_error_kind::INVALID_INPUT,
                            reason: why,
                        },
                    );
                    return;
                }
            },
        };
        let (dest, mode) = match req.response {
            HttpResponseSpec::Stream => (
                HopDest::Stream,
                DeliveryMode::Stream {
                    download_done: 0,
                    download_total: None,
                },
            ),
            HttpResponseSpec::File { path } => {
                match resolve_transfer_path(self.file_root.as_deref(), &path) {
                    Ok(resolved) => (HopDest::File { path: resolved }, DeliveryMode::File),
                    Err(why) => {
                        self.replies.push_http(
                            token,
                            HttpStreamEvent::Failed {
                                kind: abi::net_error_kind::INVALID_INPUT,
                                reason: why,
                            },
                        );
                        return;
                    }
                }
            }
        };
        let exchange = match HttpExchange::new(
            self.session.clone(),
            exact_grants::policy::APP_PRINCIPAL,
            req.url,
            &req.method,
            req.headers,
            body,
            dest,
            None,
            map_timeout(req.timeout),
        ) {
            Ok(exchange) => exchange
                .with_progress(req.report_progress)
                .with_tag(token.call_id()),
            Err(why) => {
                let (kind, reason) = format_error(&url, why);
                self.replies.push_http(
                    token,
                    HttpStreamEvent::Failed {
                        kind: kind as u8,
                        reason,
                    },
                );
                return;
            }
        };
        self.start_hop(token, None, exchange, mode, &url);
    }

    fn start_hop(
        self: &Arc<Self>,
        token: Token,
        prev_hop: Option<u64>,
        mut exchange: HttpExchange,
        mode: DeliveryMode,
        fallback_url: &str,
    ) {
        let key = (token.opening(), token.request_id());
        let admitted = match exchange.next_hop() {
            Ok(admitted) => admitted,
            Err(why) => {
                if self.finish_key(key, prev_hop) {
                    let (kind, reason) = format_error(fallback_url, why);
                    self.deliver_error(token, &mode, kind, reason);
                }
                return;
            }
        };

        let opening = token.opening();
        let existing_client = {
            let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.closed || state.closed_openings.contains(&opening) {
                return;
            }
            if let Some(prev) = prev_hop {
                if !state.active.get(&key).is_some_and(|s| s.hop_id() == prev) {
                    return;
                }
            }
            state.clients.get(&opening).cloned()
        };

        let client = match existing_client {
            Some(c) => c,
            None => match (self.make_client)() {
                Ok(c) => c,
                Err(why) => {
                    if self.finish_key(key, prev_hop) {
                        self.deliver_error(token, &mode, NetErrorKind::Other, why);
                    }
                    return;
                }
            },
        };

        let hop_url = admitted.request.url.clone();
        let hop_req = HopRequest {
            url: hop_url.clone(),
            origin: admitted.request.origin.clone(),
            method: admitted.request.method,
            headers: admitted.request.headers.clone(),
            body: admitted.request.body.clone(),
            dest: admitted.request.dest.clone(),
            timeout: admitted.request.timeout,
            writes: admitted.request.writes,
            report_progress: admitted.request.report_progress,
            tag: admitted.request.tag,
        };

        let (hop_id, chosen_client) = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.closed || state.closed_openings.contains(&opening) {
                return;
            }
            if let Some(prev) = prev_hop {
                if !state.active.get(&key).is_some_and(|s| s.hop_id() == prev) {
                    return;
                }
            }
            let chosen = state.clients.entry(opening).or_insert(client).clone();
            state.next_hop = state.next_hop.wrapping_add(1).max(1);
            let hop_id = state.next_hop;
            state.active.insert(
                key,
                ActiveSlot::Live(ActiveRequest {
                    token,
                    hop_id,
                    client: chosen.clone(),
                    hop_url,
                    exchange,
                    admitted,
                    mode,
                    head_accepted: false,
                }),
            );
            (hop_id, chosen)
        };

        let shared = self.clone();
        chosen_client.start(
            hop_id,
            hop_req,
            Arc::new(move |event| {
                shared.on_hop_event(key, hop_id, event);
            }),
        );
    }

    fn on_hop_event(self: &Arc<Self>, key: (u64, u64), hop_id: u64, event: HopEvent) {
        enum Action {
            None,
            AppendBuffered {
                body: Arc<Mutex<BufferedBody>>,
                expected_len: Option<usize>,
                bytes: Vec<u8>,
                done: Option<(Token, u16, Vec<(String, String)>)>,
                read_next: Option<(Arc<dyn AsyncHttpClient>, u64)>,
            },
            Redirect {
                token: Token,
                cancel: Arc<dyn AsyncHttpClient>,
                exchange: HttpExchange,
                mode: DeliveryMode,
                hop_url: String,
            },
            GiveReply(Token, Result<Reply, ReplyFailure>),
            PushHttp(Token, HttpStreamEvent),
            PushHttpTwo(Token, HttpStreamEvent, HttpStreamEvent),
            FailAndCancel {
                token: Token,
                buffered: bool,
                kind: NetErrorKind,
                reason: String,
                cancel: Arc<dyn AsyncHttpClient>,
            },
        }

        let action = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.closed {
                return;
            }
            let Some(ActiveSlot::Live(req)) = state.active.get_mut(&key) else {
                return;
            };
            if req.hop_id != hop_id {
                return;
            }
            match event {
                HopEvent::Head { status, headers } => {
                    match req.exchange.accept_head(&mut req.admitted, status, headers) {
                        Ok(HeadOutcome::Redirect) => {
                            let Some(ActiveSlot::Live(removed)) =
                                state.active.insert(key, ActiveSlot::Redirecting { hop_id })
                            else {
                                unreachable!();
                            };
                            Action::Redirect {
                                token: removed.token,
                                cancel: removed.client,
                                exchange: removed.exchange,
                                mode: removed.mode,
                                hop_url: removed.hop_url,
                            }
                        }
                        Ok(HeadOutcome::Final { status, headers }) => {
                            req.head_accepted = true;
                            let token = req.token;
                            match &mut req.mode {
                                DeliveryMode::Buffered {
                                    status: st,
                                    headers: hdrs,
                                    expected_len,
                                    ..
                                } => {
                                    *expected_len = known_uncompressed_length(&headers);
                                    *st = status;
                                    *hdrs = headers;
                                    Action::None
                                }
                                DeliveryMode::Stream { download_total, .. } => {
                                    *download_total =
                                        known_uncompressed_length(&headers).map(|n| n as u64);
                                    Action::PushHttp(
                                        token,
                                        HttpStreamEvent::Head { status, headers },
                                    )
                                }
                                DeliveryMode::File => Action::PushHttp(
                                    token,
                                    HttpStreamEvent::Head { status, headers },
                                ),
                            }
                        }
                        Err(why) => {
                            let Some(ActiveSlot::Live(removed)) = state.active.remove(&key) else {
                                unreachable!();
                            };
                            let (kind, reason) = format_error(&removed.hop_url, why);
                            Action::FailAndCancel {
                                token: removed.token,
                                buffered: matches!(removed.mode, DeliveryMode::Buffered { .. }),
                                kind,
                                reason,
                                cancel: removed.client,
                            }
                        }
                    }
                }
                HopEvent::Chunk { bytes, done } => {
                    if !req.head_accepted {
                        return;
                    }
                    if let Err(why) = req
                        .exchange
                        .debit_response(&mut req.admitted, bytes.len() as u64)
                    {
                        let Some(ActiveSlot::Live(removed)) = state.active.remove(&key) else {
                            unreachable!();
                        };
                        let (kind, reason) = format_error(&removed.hop_url, why);
                        Action::FailAndCancel {
                            token: removed.token,
                            buffered: matches!(removed.mode, DeliveryMode::Buffered { .. }),
                            kind,
                            reason,
                            cancel: removed.client,
                        }
                    } else {
                        match &mut req.mode {
                            DeliveryMode::Buffered {
                                status,
                                headers,
                                expected_len,
                                body,
                            } => {
                                let body_arc = body.clone();
                                let expected = *expected_len;
                                if done {
                                    let st = *status;
                                    let hdrs = std::mem::take(headers);
                                    let token = req.token;
                                    state.active.remove(&key);
                                    Action::AppendBuffered {
                                        body: body_arc,
                                        expected_len: expected,
                                        bytes,
                                        done: Some((token, st, hdrs)),
                                        read_next: None,
                                    }
                                } else {
                                    let client = req.client.clone();
                                    Action::AppendBuffered {
                                        body: body_arc,
                                        expected_len: expected,
                                        bytes,
                                        done: None,
                                        read_next: Some((client, hop_id)),
                                    }
                                }
                            }
                            DeliveryMode::Stream {
                                download_done,
                                download_total,
                            } => {
                                let token = req.token;
                                let report_progress = req.admitted.request.report_progress;
                                let chunk_len = bytes.len() as u64;
                                *download_done = download_done.saturating_add(chunk_len);
                                let prog_done = *download_done;
                                let prog_total = *download_total;
                                if done {
                                    state.active.remove(&key);
                                }
                                let table = (!bytes.is_empty()).then(|| Table::from_vec(bytes));
                                let chunk_ev = HttpStreamEvent::Chunk { bytes: table, done };
                                if report_progress && (chunk_len > 0 || done) {
                                    Action::PushHttpTwo(
                                        token,
                                        HttpStreamEvent::Progress {
                                            upload: false,
                                            bytes_done: prog_done,
                                            bytes_total: prog_total,
                                        },
                                        chunk_ev,
                                    )
                                } else {
                                    Action::PushHttp(token, chunk_ev)
                                }
                            }
                            DeliveryMode::File => Action::None,
                        }
                    }
                }
                HopEvent::BodyWant { max_bytes } => {
                    let token = req.token;
                    if matches!(req.mode, DeliveryMode::Buffered { .. }) {
                        Action::None
                    } else {
                        Action::PushHttp(token, HttpStreamEvent::BodyWant { max_bytes })
                    }
                }
                HopEvent::Progress {
                    upload,
                    bytes_done,
                    bytes_total,
                } => {
                    let token = req.token;
                    if matches!(req.mode, DeliveryMode::Buffered { .. }) {
                        Action::None
                    } else {
                        Action::PushHttp(
                            token,
                            HttpStreamEvent::Progress {
                                upload,
                                bytes_done,
                                bytes_total,
                            },
                        )
                    }
                }
                HopEvent::FileDone { bytes_written } => {
                    let Some(ActiveSlot::Live(mut removed)) = state.active.remove(&key) else {
                        unreachable!();
                    };
                    if let Err(why) = removed
                        .exchange
                        .debit_response(&mut removed.admitted, bytes_written)
                    {
                        let (kind, reason) = format_error(&removed.hop_url, why);
                        Action::PushHttp(
                            removed.token,
                            HttpStreamEvent::Failed {
                                kind: kind as u8,
                                reason,
                            },
                        )
                    } else {
                        Action::PushHttp(removed.token, HttpStreamEvent::FileDone { bytes_written })
                    }
                }
                HopEvent::Failed(error) => {
                    let Some(ActiveSlot::Live(removed)) = state.active.remove(&key) else {
                        unreachable!();
                    };
                    let (kind, reason) = removed.exchange.fail_hop(&removed.admitted, error);
                    if matches!(removed.mode, DeliveryMode::Buffered { .. }) {
                        let kind = kind as u8;
                        Action::GiveReply(removed.token, Err(ReplyFailure { kind, reason }))
                    } else {
                        Action::PushHttp(
                            removed.token,
                            HttpStreamEvent::Failed {
                                kind: kind as u8,
                                reason,
                            },
                        )
                    }
                }
            }
        };

        match action {
            Action::None => {}
            Action::AppendBuffered {
                body,
                expected_len,
                bytes,
                done,
                read_next,
            } => {
                // Append and pre-reserve outside the shared session lock so large copies never
                // stall other requests.
                let finished = {
                    let mut guard = body.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some((token, status, headers)) = done {
                        let final_bytes = if !guard.has_body {
                            bytes
                        } else {
                            if !bytes.is_empty() {
                                guard.bytes.extend_from_slice(&bytes);
                            }
                            std::mem::take(&mut guard.bytes)
                        };
                        Some((token, status, headers, final_bytes))
                    } else {
                        if !bytes.is_empty() {
                            if !guard.has_body {
                                if let Some(cl) = expected_len
                                    .filter(|&n| n > bytes.len() && n <= MAX_PREALLOC_BYTES)
                                {
                                    let mut reserved = Vec::new();
                                    if reserved.try_reserve_exact(cl).is_ok() {
                                        reserved.extend_from_slice(&bytes);
                                        guard.bytes = reserved;
                                    } else {
                                        guard.bytes = bytes;
                                    }
                                } else {
                                    guard.bytes = bytes;
                                }
                                guard.has_body = true;
                            } else {
                                guard.bytes.extend_from_slice(&bytes);
                            }
                        }
                        None
                    }
                };
                if let Some((token, status, headers, final_bytes)) = finished {
                    self.replies.give(
                        token,
                        Ok(Reply {
                            status,
                            headers,
                            body: Table::from_vec(final_bytes),
                        }),
                    );
                } else if let Some((client, id)) = read_next {
                    client.read_next(id);
                }
            }
            Action::Redirect {
                token,
                cancel,
                exchange,
                mode,
                hop_url,
            } => {
                cancel.cancel(hop_id);
                self.start_hop(token, Some(hop_id), exchange, mode, &hop_url);
            }
            Action::GiveReply(token, reply) => self.replies.give(token, reply),
            Action::PushHttp(token, ev) => self.replies.push_http(token, ev),
            Action::PushHttpTwo(token, first, second) => {
                self.replies.push_http(token, first);
                self.replies.push_http(token, second);
            }
            Action::FailAndCancel {
                token,
                buffered,
                kind,
                reason,
                cancel,
            } => {
                cancel.cancel(hop_id);
                if buffered {
                    let kind = kind as u8;
                    self.replies.give(token, Err(ReplyFailure { kind, reason }));
                } else {
                    self.replies.push_http(
                        token,
                        HttpStreamEvent::Failed {
                            kind: kind as u8,
                            reason,
                        },
                    );
                }
            }
        }
    }

    fn deliver_error(&self, token: Token, mode: &DeliveryMode, kind: NetErrorKind, reason: String) {
        if matches!(mode, DeliveryMode::Buffered { .. }) {
            let kind = kind as u8;
            self.replies.give(token, Err(ReplyFailure { kind, reason }));
        } else {
            self.replies.push_http(
                token,
                HttpStreamEvent::Failed {
                    kind: kind as u8,
                    reason,
                },
            );
        }
    }

    fn finish_key(&self, key: (u64, u64), expected_hop: Option<u64>) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.closed {
            return false;
        }
        match expected_hop {
            None => true,
            Some(hop_id) => {
                if state.active.get(&key).is_some_and(|s| s.hop_id() == hop_id) {
                    state.active.remove(&key);
                    true
                } else {
                    false
                }
            }
        }
    }

    /// Dispatches a background transfer backend operation off the library's own turn thread.
    fn run_off_turn(self: &Arc<Self>, job: impl FnOnce() + Send + 'static) -> Result<(), String> {
        let mut slot = self
            .transfer_worker
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut boxed: Box<dyn FnOnce() + Send> = Box::new(job);
        if let Some(tx) = slot.as_ref() {
            match tx.send(boxed) {
                Ok(()) => return Ok(()),
                Err(mpsc::SendError(returned)) => boxed = returned,
            }
        }
        let (tx, rx) = mpsc::channel::<Box<dyn FnOnce() + Send>>();
        std::thread::Builder::new()
            .name("exact-transfer-ops".into())
            .spawn(move || {
                while let Ok(task) = rx.recv() {
                    task();
                }
            })
            .map_err(|e| format!("cannot start transfer worker thread: {e}"))?;
        let send_res = tx
            .send(boxed)
            .map_err(|_| "transfer worker exited".to_owned());
        *slot = Some(tx);
        send_res
    }

    fn handle_transfer(self: &Arc<Self>, token: Token, req: TransferRequest) {
        let Some(backend) = self.transfers.clone() else {
            self.replies.give_service(
                token,
                ServiceReply::Transfer(Err(ServiceError::unsupported(
                    "this host has no background transfer service configured",
                ))),
            );
            return;
        };
        let shared = self.clone();
        let replies_on_err = self.replies.clone();
        if let Err(msg) = self.run_off_turn(move || {
            let reply = match req.action {
                abi::transfer_action::START_DOWNLOAD | abi::transfer_action::START_UPLOAD => {
                    let direction = if req.action == abi::transfer_action::START_DOWNLOAD {
                        TransferDirection::Download
                    } else {
                        TransferDirection::Upload
                    };
                    match decode_start_transfer(&req.extra) {
                        Err(msg) => Err(ServiceError::new("E_INVALID", msg)),
                        Ok((method_str, url, headers, raw_path, user_initiated)) => {
                            match resolve_transfer_path(shared.file_root.as_deref(), &raw_path) {
                                Err(msg) => Err(ServiceError::new("E_INVALID", msg)),
                                Ok(file_path) => match admit_transfer(
                                    &shared.session,
                                    exact_grants::policy::APP_PRINCIPAL,
                                    &method_str,
                                    &url,
                                    headers,
                                ) {
                                    Err(why) => {
                                        let code = match why {
                                            CarrierError::Denied(_) => "E_DENIED",
                                            CarrierError::InvalidInput(_) => "E_INVALID",
                                            _ => "E_TRANSFER",
                                        };
                                        let (_, msg) = format_error(&url, why);
                                        Err(ServiceError::new(code, msg))
                                    }
                                    Ok((method, normalized_url, headers)) => {
                                        let id = if req.transfer_id.is_empty() {
                                            generate_transfer_id()
                                        } else {
                                            req.transfer_id
                                        };
                                        let spec = TransferSpec {
                                            id,
                                            direction,
                                            method,
                                            url: normalized_url,
                                            headers,
                                            file_path,
                                            user_initiated,
                                        };
                                        backend
                                            .start(spec)
                                            .map(|info| TransferReply {
                                                value: encode_transfer_info(&info).to_bytes(),
                                            })
                                            .map_err(|err| ServiceError::new(err.code, err.message))
                                    }
                                },
                            }
                        }
                    }
                }
                abi::transfer_action::LIST => backend
                    .list()
                    .map(|rows| TransferReply {
                        value: Value::list(rows.iter().map(encode_transfer_info).collect())
                            .to_bytes(),
                    })
                    .map_err(|err| ServiceError::new(err.code, err.message)),
                abi::transfer_action::STATUS => backend
                    .status(&req.transfer_id)
                    .map(|opt| TransferReply {
                        value: match opt {
                            Some(info) => Value::Option(Some(Rc::new(encode_transfer_info(&info)))),
                            None => Value::Option(None),
                        }
                        .to_bytes(),
                    })
                    .map_err(|err| ServiceError::new(err.code, err.message)),
                abi::transfer_action::CANCEL => backend
                    .cancel(&req.transfer_id)
                    .map(|ok| TransferReply {
                        value: Value::Bool(ok).to_bytes(),
                    })
                    .map_err(|err| ServiceError::new(err.code, err.message)),
                abi::transfer_action::FORGET => backend
                    .forget(&req.transfer_id)
                    .map(|ok| TransferReply {
                        value: Value::Bool(ok).to_bytes(),
                    })
                    .map_err(|err| ServiceError::new(err.code, err.message)),
                other => Err(ServiceError::new(
                    "E_INVALID",
                    format!("unknown background transfer action {other}"),
                )),
            };
            shared
                .replies
                .give_service(token, ServiceReply::Transfer(reply));
        }) {
            replies_on_err.give_service(
                token,
                ServiceReply::Transfer(Err(ServiceError::new("E_TRANSFER", msg))),
            );
        }
    }
}

fn decode_start_transfer(
    extra: &[u8],
) -> Result<
    (
        String,
        String,
        Vec<(String, String)>,
        String,
        Option<TransferNotification>,
    ),
    String,
> {
    let val = Value::from_bytes(extra).map_err(|e| format!("bad transfer payload: {e:?}"))?;
    let Value::List(items) = val else {
        return Err("transfer payload is not a list".into());
    };
    if items.len() != 4 && items.len() != 5 {
        return Err("transfer payload expects 4 or 5 fields".into());
    }
    let method = items[0]
        .as_str()
        .ok_or_else(|| "missing method".to_owned())?
        .to_owned();
    let url = items[1]
        .as_str()
        .ok_or_else(|| "missing url".to_owned())?
        .to_owned();
    let Value::List(raw_hdrs) = &items[2] else {
        return Err("invalid headers".into());
    };
    let mut headers = Vec::with_capacity(raw_hdrs.len());
    for pair in raw_hdrs {
        let Value::List(fields) = pair else {
            return Err("invalid header pair".into());
        };
        if fields.len() != 2 {
            return Err("invalid header pair length".into());
        }
        let k = fields[0]
            .as_str()
            .ok_or_else(|| "header name not text".to_owned())?
            .to_owned();
        let v = fields[1]
            .as_str()
            .ok_or_else(|| "header value not text".to_owned())?
            .to_owned();
        headers.push((k, v));
    }
    let file_path = items[3]
        .as_str()
        .ok_or_else(|| "missing file path".to_owned())?
        .to_owned();
    let user_initiated = match items.get(4) {
        None | Some(Value::Option(None)) => None,
        Some(Value::Option(Some(inner))) => {
            let Value::List(parts) = inner.as_ref() else {
                return Err("invalid transfer notification".into());
            };
            if parts.len() != 2 {
                return Err("transfer notification expects [title, body]".into());
            }
            let title = parts[0]
                .as_str()
                .ok_or_else(|| "notification title not text".to_owned())?
                .to_owned();
            let body = match &parts[1] {
                Value::Option(None) => None,
                Value::Option(Some(b)) => Some(
                    b.as_str()
                        .ok_or_else(|| "notification body not text".to_owned())?
                        .to_owned(),
                ),
                _ => return Err("invalid notification body".into()),
            };
            Some(TransferNotification { title, body })
        }
        _ => return Err("invalid user_initiated field".into()),
    };
    Ok((method, url, headers, file_path, user_initiated))
}

fn encode_transfer_info(info: &TransferInfo) -> Value {
    let opt_num = |v: Option<u64>| match v {
        Some(n) => Value::Option(Some(Rc::new(Value::Number(n as f64)))),
        None => Value::Option(None),
    };
    let opt_str = |v: Option<&str>| match v {
        Some(s) => Value::Option(Some(Rc::new(Value::str(s)))),
        None => Value::Option(None),
    };
    let hdrs = info
        .response_headers
        .iter()
        .map(|(k, v)| Value::list(vec![Value::str(k), Value::str(v)]))
        .collect();
    let body_b64 = info.response_body.as_deref().map(b64_encode);
    Value::list(vec![
        Value::str(&info.id),
        Value::str(info.direction.as_str()),
        Value::str(&info.url),
        Value::str(&info.file_path),
        Value::str(info.state.as_str()),
        Value::Number(info.bytes_done as f64),
        opt_num(info.bytes_total),
        opt_num(info.status.map(u64::from)),
        opt_str(info.error.as_deref()),
        Value::list(hdrs),
        opt_str(body_b64.as_deref()),
    ])
}

fn wire_transfer_update(update: TransferUpdate) -> TransferEventWire {
    let kind = match update.kind {
        TransferEventKind::Progress => abi::transfer_event::PROGRESS,
        TransferEventKind::Completed => abi::transfer_event::COMPLETED,
        TransferEventKind::Failed => abi::transfer_event::FAILED,
        TransferEventKind::Cancelled => abi::transfer_event::CANCELLED,
    };
    TransferEventWire {
        transfer_id: update.id,
        kind,
        bytes_done: update.bytes_done,
        bytes_total: update.bytes_total,
        status: update.status,
        error: update.error,
        response_headers: update.response_headers,
        response_body_b64: update.response_body.as_deref().map(b64_encode),
    }
}

#[cfg(test)]
#[path = "network_tests.rs"]
mod tests;
