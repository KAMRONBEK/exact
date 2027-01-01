//! Persisted background HTTP transfer manager for Linux and Windows desktop hosts (LLP 1279
//! step 5b, P12).
//!
//! Stores transfer metadata atomically in `<store_dir>/exact-bg-transfers.tsv` (unique temp +
//! `sync_all` + `atomic_replace`), enforces duplicate active-ID rejection (`ERR_ALREADY_RUNNING`),
//! reconciles orphaned `Queued`/`Running` transfers on startup, prunes finished records by 7-day
//! TTL and 256-record cap, strips request headers once terminal, persists upload reply status/
//! headers/body up to 4 MiB, fails non-2xx downloads without modifying the target file, and shares
//! one pooled [`AsyncHttpClient`] across transfers with manual grant-checked redirects.

use super::staging::atomic_replace;
use exact_service_http::{
    b64_decode, b64_encode, fetch_session_from_grants, now_epoch_ms, AsyncHttpClient,
    BackgroundTransferBackend, CapSecSession, HeadOutcome, HopBody, HopDest, HopEvent, HopRequest,
    HopTimeout, HttpExchange, HttpMethod, OnTransferUpdate, Origin, TransferDirection,
    TransferEventKind, TransferInfo, TransferOpError, TransferSpec, TransferState, TransferUpdate,
    APP_PRINCIPAL, ERR_ALREADY_RUNNING, TRANSFER_MAX_FINISHED, TRANSFER_MAX_REPLY_BODY,
    TRANSFER_TTL_MS,
};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, Weak,
    },
    time::{Duration, Instant},
};
use url::Url;

static JOURNAL_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
struct Record {
    info: TransferInfo,
    method: String,
    headers: Vec<(String, String)>,
    updated_at_ms: u64,
}

struct ActiveTransfer {
    hop_id: u64,
    client: Arc<dyn AsyncHttpClient>,
}

type Listeners = Arc<BTreeMap<u64, OnTransferUpdate>>;

struct State {
    store_file: PathBuf,
    records: BTreeMap<String, Record>,
    active: BTreeMap<String, ActiveTransfer>,
    shared_client: Option<Arc<dyn AsyncHttpClient>>,
    listeners: Listeners,
    closed: bool,
}

/// Persisted desktop background transfer backend shared by Linux and Windows.
pub struct DesktopTransferBackend {
    owner: Arc<Owner>,
    session: Option<CapSecSession>,
    window: u64,
}

type MakeClient = dyn Fn() -> Result<Arc<dyn AsyncHttpClient>, String> + Send + Sync;

struct Owner {
    state: Arc<Mutex<State>>,
    make_client: Arc<MakeClient>,
    next_id: Arc<AtomicU64>,
}

/// Concurrent windows share recovery and running transfers. A launcher can
/// outlive all windows, so only windows keep the transfer owner alive.
#[derive(Default)]
pub(crate) struct Journal(Mutex<Weak<Owner>>);

impl std::fmt::Debug for Journal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Journal")
    }
}

impl Journal {
    pub(crate) fn window(
        &self,
        dir: PathBuf,
        grants: &str,
        make_client: Arc<MakeClient>,
    ) -> Result<Arc<DesktopTransferBackend>, String> {
        let session = fetch_session_from_grants(grants)?;
        let mut slot = self.0.lock().unwrap();
        let owner = if let Some(owner) = slot.upgrade() {
            if owner.state.lock().unwrap().store_file.parent() != Some(dir.as_path()) {
                return Err("Transfer folder changed during this app session.".into());
            }
            owner
        } else {
            let owner = Owner::open(dir, make_client)?;
            *slot = Arc::downgrade(&owner);
            owner
        };
        Ok(Arc::new(DesktopTransferBackend {
            window: owner.next_id.fetch_add(1, Ordering::Relaxed),
            owner,
            session,
        }))
    }
}

// Take a snapshot under the journal lock and call the listeners outside it.
// Only a second recipient needs a copy of an upload reply.
fn publish(listeners: Listeners, update: TransferUpdate) {
    let mut send = listeners.values();
    if let Some(last) = send.next_back() {
        for listener in send {
            listener(update.clone());
        }
        last(update);
    }
}

impl DesktopTransferBackend {
    /// Opens a transfer store at `store_dir` with optional `net.fetch` grants enforced across
    /// redirects. Reconciles orphaned active records to `Failed` and prunes expired terminal rows.
    pub fn open(store_dir: PathBuf, make_client: Arc<MakeClient>) -> Result<Arc<Self>, String> {
        Self::open_with_grants(store_dir, "", make_client)
    }

    /// Opens a transfer store at `store_dir` enforcing `grants` on every redirect hop.
    pub fn open_with_grants(
        store_dir: PathBuf,
        grants: &str,
        make_client: Arc<MakeClient>,
    ) -> Result<Arc<Self>, String> {
        Journal::default().window(store_dir, grants, make_client)
    }
}

impl Owner {
    fn open(store_dir: PathBuf, make_client: Arc<MakeClient>) -> Result<Arc<Self>, String> {
        fs::create_dir_all(&store_dir)
            .map_err(|e| format!("create transfer store {}: {e}", store_dir.display()))?;
        let store_file = store_dir.join("exact-bg-transfers.tsv");
        let mut records = load_journal(&store_file);
        let now = now_epoch_ms();
        let mut dirty = false;
        // Reconcile orphaned active records left behind by a previous process crash/exit.
        for rec in records.values_mut() {
            if is_active_state(rec.info.state) {
                rec.info.state = TransferState::Failed;
                rec.info.error = Some("transfer interrupted before completion".into());
                rec.headers.clear();
                rec.updated_at_ms = now;
                dirty = true;
            }
        }
        if prune_terminal(&mut records, now) {
            dirty = true;
        }
        if dirty {
            let _ = persist_journal(&store_file, &records);
        }
        Ok(Arc::new(Self {
            state: Arc::new(Mutex::new(State {
                store_file,
                records,
                active: BTreeMap::new(),
                shared_client: None,
                listeners: Default::default(),
                closed: false,
            })),
            make_client,
            next_id: Arc::new(AtomicU64::new(1)),
        }))
    }

    fn get_or_open_client(&self) -> Result<Arc<dyn AsyncHttpClient>, String> {
        {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.closed {
                return Err("transfer backend is closed".into());
            }
            if let Some(c) = &st.shared_client {
                return Ok(c.clone());
            }
        }
        let created = (self.make_client)()?;
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if st.closed {
            return Err("transfer backend is closed".into());
        }
        Ok(st.shared_client.get_or_insert_with(|| created).clone())
    }
}

impl DesktopTransferBackend {
    fn launch_record(&self, rec: Record) -> Result<(), String> {
        let client = self.owner.get_or_open_client()?;
        let method = HttpMethod::parse(&rec.method)
            .ok_or_else(|| format!("invalid transfer method {}", rec.method))?;
        let (body, dest, writes) = match rec.info.direction {
            TransferDirection::Upload => (
                HopBody::File {
                    path: rec.info.file_path.clone(),
                    start: 0,
                    length: None,
                },
                HopDest::Stream,
                true,
            ),
            TransferDirection::Download => (
                HopBody::Empty,
                HopDest::File {
                    path: rec.info.file_path.clone(),
                },
                !matches!(method, HttpMethod::Get | HttpMethod::Head),
            ),
        };

        let exchange = if let Some(sess) = &self.session {
            Some(
                HttpExchange::new(
                    sess.clone(),
                    APP_PRINCIPAL,
                    rec.info.url.clone(),
                    method.as_str(),
                    rec.headers.clone(),
                    body.clone(),
                    dest.clone(),
                    None,
                    HopTimeout::Idle,
                )
                .map_err(|e| format!("{e:?}"))?,
            )
        } else {
            None
        };

        let runner = Arc::new(TransferRunner {
            state: self.owner.state.clone(),
            client: client.clone(),
            id: rec.info.id.clone(),
            direction: rec.info.direction,
            upload_total: rec.info.bytes_total,
            next_hop_id: self.owner.next_id.clone(),
            inner: Mutex::new(RunnerInner {
                exchange,
                admitted: None,
                direct_req: Some(build_direct_hop_request(
                    &rec.info.url,
                    method,
                    rec.headers,
                    body,
                    dest,
                    writes,
                )?),
                redirect_hops: 0,
                status: None,
                resp_headers: Vec::new(),
                reply_body: Vec::new(),
                last_progress: Instant::now() - Duration::from_secs(1),
            }),
        });
        runner.start_next_hop()
    }
}

struct RunnerInner {
    exchange: Option<HttpExchange>,
    admitted: Option<exact_service_http::AdmittedHop>,
    direct_req: Option<HopRequest>,
    redirect_hops: usize,
    status: Option<u16>,
    resp_headers: Vec<(String, String)>,
    reply_body: Vec<u8>,
    last_progress: Instant,
}

struct TransferRunner {
    state: Arc<Mutex<State>>,
    client: Arc<dyn AsyncHttpClient>,
    id: String,
    direction: TransferDirection,
    upload_total: Option<u64>,
    next_hop_id: Arc<AtomicU64>,
    inner: Mutex<RunnerInner>,
}

impl TransferRunner {
    fn start_next_hop(self: &Arc<Self>) -> Result<(), String> {
        let mut req = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(ex) = guard.exchange.as_mut() {
                let admitted = ex.next_hop().map_err(|e| format!("{e:?}"))?;
                let mut hop = admitted.request.clone();
                hop.report_progress = true;
                guard.admitted = Some(admitted);
                hop
            } else {
                let mut hop = guard
                    .direct_req
                    .clone()
                    .ok_or_else(|| "missing transfer hop request".to_owned())?;
                hop.report_progress = true;
                hop
            }
        };
        req.report_progress = true;
        let hop_id = self.next_hop_id.fetch_add(1, Ordering::Relaxed);
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.closed {
                return Err("transfer backend closed".into());
            }
            if st
                .records
                .get(&self.id)
                .is_none_or(|r| !is_active_state(r.info.state))
            {
                return Ok(());
            }
            st.active.insert(
                self.id.clone(),
                ActiveTransfer {
                    hop_id,
                    client: self.client.clone(),
                },
            );
        }
        let runner = self.clone();
        self.client.start(
            hop_id,
            req,
            Arc::new(move |ev| runner.on_hop_event(hop_id, ev)),
        );
        Ok(())
    }

    fn on_hop_event(self: &Arc<Self>, hop_id: u64, ev: HopEvent) {
        // Ignore stale events after cancel or redirect hop switch.
        {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.closed || st.active.get(&self.id).is_none_or(|a| a.hop_id != hop_id) {
                return;
            }
        }
        match ev {
            HopEvent::Head { status, headers } => {
                enum HeadAction {
                    Redirect,
                    Continue(Option<u64>),
                    Fail(Option<u16>, String),
                }
                let action = {
                    let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    let adm_opt = guard.admitted.take();
                    if let (Some(ex), Some(mut adm)) = (guard.exchange.as_mut(), adm_opt) {
                        match ex.accept_head(&mut adm, status, headers.clone()) {
                            Ok(HeadOutcome::Redirect) => HeadAction::Redirect,
                            Ok(HeadOutcome::Final { status, headers }) => {
                                guard.status = Some(status);
                                guard.resp_headers = headers.clone();
                                guard.reply_body.clear();
                                let total = match self.direction {
                                    TransferDirection::Upload => self.upload_total,
                                    TransferDirection::Download => headers
                                        .iter()
                                        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                                        .and_then(|(_, v)| v.trim().parse::<u64>().ok()),
                                };
                                HeadAction::Continue(total)
                            }
                            Err(e) => HeadAction::Fail(Some(status), format!("{e:?}")),
                        }
                    } else if matches!(status, 301 | 302 | 303 | 307 | 308) {
                        if let Some(loc) = headers
                            .iter()
                            .find(|(k, _)| k.eq_ignore_ascii_case("location"))
                            .map(|(_, v)| v.clone())
                        {
                            if guard.redirect_hops >= 10 {
                                HeadAction::Fail(Some(status), "too many redirects".into())
                            } else if let Some(cur) = guard.direct_req.clone() {
                                match apply_direct_redirect(&cur, status, &loc, self.direction) {
                                    Ok(next_req) => {
                                        guard.redirect_hops += 1;
                                        guard.direct_req = Some(next_req);
                                        HeadAction::Redirect
                                    }
                                    Err(why) => HeadAction::Fail(Some(status), why),
                                }
                            } else {
                                HeadAction::Fail(Some(status), "redirect failed".into())
                            }
                        } else {
                            HeadAction::Fail(Some(status), "redirect missing Location".into())
                        }
                    } else {
                        guard.status = Some(status);
                        guard.resp_headers = headers.clone();
                        guard.reply_body.clear();
                        let total = match self.direction {
                            TransferDirection::Upload => self.upload_total,
                            TransferDirection::Download => headers
                                .iter()
                                .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                                .and_then(|(_, v)| v.trim().parse::<u64>().ok()),
                        };
                        HeadAction::Continue(total)
                    }
                };
                match action {
                    HeadAction::Redirect => {
                        self.client.cancel(hop_id);
                        if let Err(why) = self.start_next_hop() {
                            finish_transfer(
                                &self.state,
                                &self.id,
                                TransferState::Failed,
                                0,
                                self.upload_total,
                                None,
                                Some(why),
                                Vec::new(),
                                None,
                            );
                        }
                    }
                    HeadAction::Fail(st_code, why) => {
                        self.client.cancel(hop_id);
                        finish_transfer(
                            &self.state,
                            &self.id,
                            TransferState::Failed,
                            0,
                            self.upload_total,
                            st_code,
                            Some(why),
                            Vec::new(),
                            None,
                        );
                    }
                    HeadAction::Continue(total) => {
                        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                        if st.closed {
                            return;
                        }
                        if let Some(r) = st.records.get_mut(&self.id) {
                            r.info.status = Some(status);
                            if total.is_some() {
                                r.info.bytes_total = total;
                            }
                            r.updated_at_ms = now_epoch_ms();
                            let _ = persist_journal(&st.store_file, &st.records);
                        }
                    }
                }
            }
            HopEvent::Progress {
                upload,
                bytes_done,
                bytes_total,
            } => {
                let matches_dir = (self.direction == TransferDirection::Upload) == upload;
                if !matches_dir {
                    return;
                }
                let should_emit = {
                    let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    if guard.last_progress.elapsed() >= Duration::from_millis(50) {
                        guard.last_progress = Instant::now();
                        true
                    } else {
                        false
                    }
                };
                let (listeners, total_val, status_val) = {
                    let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    let Some(r) = st.records.get_mut(&self.id) else {
                        return;
                    };
                    if !is_active_state(r.info.state) {
                        return;
                    }
                    r.info.bytes_done = bytes_done;
                    if let Some(t) = bytes_total {
                        r.info.bytes_total = Some(t);
                    }
                    if !should_emit {
                        return;
                    }
                    let total_val = r.info.bytes_total;
                    let status_val = r.info.status;
                    (st.listeners.clone(), total_val, status_val)
                };
                publish(
                    listeners,
                    TransferUpdate {
                        id: self.id.clone(),
                        kind: TransferEventKind::Progress,
                        bytes_done,
                        bytes_total: total_val,
                        status: status_val,
                        error: None,
                        response_headers: Vec::new(),
                        response_body: None,
                    },
                );
            }
            HopEvent::Chunk { bytes, done } => {
                if self.direction == TransferDirection::Upload {
                    if !bytes.is_empty() {
                        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                        let room = TRANSFER_MAX_REPLY_BODY.saturating_sub(guard.reply_body.len());
                        if room > 0 {
                            let take = bytes.len().min(room);
                            guard.reply_body.extend_from_slice(&bytes[..take]);
                        }
                    }
                    if !done {
                        self.client.read_next(hop_id);
                        return;
                    }
                    let (status, resp_headers, reply_body) = {
                        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                        (
                            guard.status,
                            std::mem::take(&mut guard.resp_headers),
                            std::mem::take(&mut guard.reply_body),
                        )
                    };
                    finish_transfer(
                        &self.state,
                        &self.id,
                        TransferState::Completed,
                        self.upload_total.unwrap_or(0),
                        self.upload_total,
                        status,
                        None,
                        resp_headers,
                        Some(reply_body),
                    );
                } else if !done {
                    self.client.read_next(hop_id);
                }
            }
            HopEvent::FileDone { bytes_written } => {
                let (status, resp_headers) = {
                    let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    (guard.status, std::mem::take(&mut guard.resp_headers))
                };
                if status.is_some_and(|s| !(200..300).contains(&s)) {
                    let code = status.unwrap();
                    finish_transfer(
                        &self.state,
                        &self.id,
                        TransferState::Failed,
                        0,
                        None,
                        status,
                        Some(format!("HTTP {code}")),
                        resp_headers,
                        None,
                    );
                } else {
                    finish_transfer(
                        &self.state,
                        &self.id,
                        TransferState::Completed,
                        bytes_written,
                        Some(bytes_written),
                        status,
                        None,
                        resp_headers,
                        None,
                    );
                }
            }
            HopEvent::Failed(err) => {
                let status = self.inner.lock().unwrap_or_else(|e| e.into_inner()).status;
                finish_transfer(
                    &self.state,
                    &self.id,
                    TransferState::Failed,
                    0,
                    self.upload_total,
                    status,
                    Some(err.message),
                    Vec::new(),
                    None,
                );
            }
            HopEvent::BodyWant { .. } => {}
        }
    }
}

fn build_direct_hop_request(
    url: &str,
    method: HttpMethod,
    headers: Vec<(String, String)>,
    body: HopBody,
    dest: HopDest,
    writes: bool,
) -> Result<HopRequest, String> {
    let parsed = Url::parse(url).map_err(|e| format!("invalid transfer URL: {e}"))?;
    let host = parsed
        .host_str()
        .ok_or_else(|| "transfer URL has no host".to_owned())?;
    let default_port = if parsed.scheme().eq_ignore_ascii_case("https") {
        443
    } else {
        80
    };
    let port = parsed.port().unwrap_or(default_port);
    Ok(HopRequest {
        url: url.to_owned(),
        origin: Origin::new(parsed.scheme(), host, port),
        method,
        headers,
        body,
        dest,
        timeout: HopTimeout::Idle,
        writes,
        report_progress: true,
        tag: 0,
    })
}

fn apply_direct_redirect(
    cur: &HopRequest,
    status: u16,
    location: &str,
    direction: TransferDirection,
) -> Result<HopRequest, String> {
    let base = Url::parse(&cur.url).map_err(|e| format!("bad base URL: {e}"))?;
    let next = base
        .join(location)
        .map_err(|e| format!("bad redirect Location `{location}`: {e}"))?;
    if !matches!(next.scheme(), "http" | "https") {
        return Err(format!("disallowed redirect scheme `{}`", next.scheme()));
    }
    let host = next
        .host_str()
        .ok_or_else(|| "redirect URL has no host".to_owned())?;
    let default_port = if next.scheme() == "https" { 443 } else { 80 };
    let next_origin = Origin::new(next.scheme(), host, next.port().unwrap_or(default_port));
    let mut headers = cur.headers.clone();
    if next_origin != cur.origin {
        headers.retain(|(k, _)| {
            !k.eq_ignore_ascii_case("authorization")
                && !k.eq_ignore_ascii_case("cookie")
                && !k.eq_ignore_ascii_case("proxy-authorization")
        });
    }
    let mut method = cur.method;
    if status == 303 || (matches!(status, 301 | 302) && method == HttpMethod::Post) {
        if direction == TransferDirection::Upload {
            return Err("upload redirect changed method to GET".into());
        }
        method = HttpMethod::Get;
    }
    Ok(HopRequest {
        url: next.into(),
        origin: next_origin,
        method,
        headers,
        body: cur.body.clone(),
        dest: cur.dest.clone(),
        timeout: cur.timeout,
        writes: cur.writes,
        report_progress: true,
        tag: cur.tag,
    })
}

#[allow(clippy::too_many_arguments)]
fn finish_transfer(
    state: &Mutex<State>,
    id: &str,
    final_state: TransferState,
    bytes_done: u64,
    bytes_total: Option<u64>,
    status: Option<u16>,
    error: Option<String>,
    response_headers: Vec<(String, String)>,
    response_body: Option<Vec<u8>>,
) {
    let (listeners, update) = {
        let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
        if st.closed {
            return;
        }
        st.active.remove(id);
        let Some(rec) = st.records.get_mut(id) else {
            return;
        };
        if !is_active_state(rec.info.state) {
            return;
        }
        let now = now_epoch_ms();
        rec.info.state = final_state;
        rec.info.bytes_done = bytes_done;
        if bytes_total.is_some() {
            rec.info.bytes_total = bytes_total;
        }
        if status.is_some() {
            rec.info.status = status;
        }
        rec.info.error = error.clone();
        rec.info.response_headers = response_headers.clone();
        rec.info.response_body = response_body.clone();
        // Strip request credentials/headers as soon as transfer finishes.
        rec.headers.clear();
        rec.updated_at_ms = now;
        let done_val = rec.info.bytes_done;
        let total_val = rec.info.bytes_total;
        let status_val = rec.info.status;
        prune_terminal(&mut st.records, now);
        let _ = persist_journal(&st.store_file, &st.records);
        let kind = match final_state {
            TransferState::Completed => TransferEventKind::Completed,
            TransferState::Failed => TransferEventKind::Failed,
            TransferState::Cancelled => TransferEventKind::Cancelled,
            _ => TransferEventKind::Progress,
        };
        (
            st.listeners.clone(),
            TransferUpdate {
                id: id.to_owned(),
                kind,
                bytes_done: done_val,
                bytes_total: total_val,
                status: status_val,
                error,
                response_headers,
                response_body,
            },
        )
    };
    publish(listeners, update);
}

fn is_active_state(state: TransferState) -> bool {
    matches!(state, TransferState::Queued | TransferState::Running)
}

fn prune_terminal(records: &mut BTreeMap<String, Record>, now_ms: u64) -> bool {
    let mut changed = false;
    let mut terminal: Vec<(String, u64)> = Vec::new();
    let expired: Vec<String> = records
        .iter()
        .filter(|(_, r)| {
            !is_active_state(r.info.state)
                && now_ms.saturating_sub(r.updated_at_ms) > TRANSFER_TTL_MS
        })
        .map(|(k, _)| k.clone())
        .collect();
    for k in expired {
        records.remove(&k);
        changed = true;
    }
    for (k, r) in records.iter() {
        if !is_active_state(r.info.state) {
            terminal.push((k.clone(), r.updated_at_ms));
        }
    }
    if terminal.len() > TRANSFER_MAX_FINISHED {
        terminal.sort_by_key(|(_, ts)| *ts);
        let excess = terminal.len() - TRANSFER_MAX_FINISHED;
        for (k, _) in terminal.into_iter().take(excess) {
            if records.remove(&k).is_some() {
                changed = true;
            }
        }
    }
    changed
}

impl Drop for DesktopTransferBackend {
    fn drop(&mut self) {
        let mut state = self.owner.state.lock().unwrap_or_else(|e| e.into_inner());
        Arc::make_mut(&mut state.listeners).remove(&self.window);
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        let active = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.closed = true;
            st.shared_client = None;
            std::mem::take(&mut st.active)
        };
        for (_, item) in active {
            item.client.cancel(item.hop_id);
        }
    }
}

impl BackgroundTransferBackend for DesktopTransferBackend {
    fn set_listener(&self, on_update: OnTransferUpdate) {
        let mut state = self.owner.state.lock().unwrap_or_else(|e| e.into_inner());
        Arc::make_mut(&mut state.listeners).insert(self.window, on_update);
    }

    fn start(&self, spec: TransferSpec) -> Result<TransferInfo, TransferOpError> {
        let total = if spec.direction == TransferDirection::Upload {
            let meta = fs::metadata(&spec.file_path).map_err(|e| {
                TransferOpError::invalid(format!("upload file {}: {e}", spec.file_path))
            })?;
            if !meta.is_file() {
                return Err(TransferOpError::invalid(format!(
                    "upload path is not a file: {}",
                    spec.file_path
                )));
            }
            Some(meta.len())
        } else {
            None
        };
        let now = now_epoch_ms();
        let id = spec.id.clone();
        let rec = Record {
            info: TransferInfo {
                id: spec.id.clone(),
                direction: spec.direction,
                url: spec.url,
                file_path: spec.file_path,
                state: TransferState::Running,
                bytes_done: 0,
                bytes_total: total,
                status: None,
                error: None,
                response_headers: Vec::new(),
                response_body: None,
            },
            method: spec.method.as_str().to_owned(),
            headers: spec.headers,
            updated_at_ms: now,
        };
        {
            let mut st = self.owner.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.closed {
                return Err(TransferOpError::transfer("transfer backend is closed"));
            }
            if let Some(existing) = st.records.get(&id) {
                if is_active_state(existing.info.state) {
                    return Err(TransferOpError::new(
                        ERR_ALREADY_RUNNING,
                        format!("transfer `{id}` is already active"),
                    ));
                }
            }
            st.records.insert(id.clone(), rec.clone());
            prune_terminal(&mut st.records, now);
            let _ = persist_journal(&st.store_file, &st.records);
        }
        if let Err(why) = self.launch_record(rec.clone()) {
            let mut st = self.owner.state.lock().unwrap_or_else(|e| e.into_inner());
            st.active.remove(&id);
            st.records.remove(&id);
            let _ = persist_journal(&st.store_file, &st.records);
            return Err(TransferOpError::transfer(why));
        }
        Ok(rec.info)
    }

    fn list(&self) -> Result<Vec<TransferInfo>, TransferOpError> {
        let mut st = self.owner.state.lock().unwrap_or_else(|e| e.into_inner());
        let now = now_epoch_ms();
        if prune_terminal(&mut st.records, now) {
            let _ = persist_journal(&st.store_file, &st.records);
        }
        Ok(st.records.values().map(|r| r.info.clone()).collect())
    }

    fn status(&self, id: &str) -> Result<Option<TransferInfo>, TransferOpError> {
        let st = self.owner.state.lock().unwrap_or_else(|e| e.into_inner());
        Ok(st.records.get(id).map(|r| r.info.clone()))
    }

    fn cancel(&self, id: &str) -> Result<bool, TransferOpError> {
        let (cancelled_hop, listeners, update) = {
            let mut st = self.owner.state.lock().unwrap_or_else(|e| e.into_inner());
            let Some(rec) = st.records.get_mut(id) else {
                return Ok(false);
            };
            if !is_active_state(rec.info.state) {
                return Ok(false);
            }
            let now = now_epoch_ms();
            rec.info.state = TransferState::Cancelled;
            rec.headers.clear();
            rec.updated_at_ms = now;
            let info = rec.info.clone();
            prune_terminal(&mut st.records, now);
            let _ = persist_journal(&st.store_file, &st.records);
            let hop = st.active.remove(id);
            (
                hop,
                st.listeners.clone(),
                TransferUpdate {
                    id: id.to_owned(),
                    kind: TransferEventKind::Cancelled,
                    bytes_done: info.bytes_done,
                    bytes_total: info.bytes_total,
                    status: info.status,
                    error: None,
                    response_headers: Vec::new(),
                    response_body: None,
                },
            )
        };
        if let Some(item) = cancelled_hop {
            item.client.cancel(item.hop_id);
        }
        publish(listeners, update);
        Ok(true)
    }

    fn forget(&self, id: &str) -> Result<bool, TransferOpError> {
        let mut st = self.owner.state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(rec) = st.records.get(id) else {
            return Ok(false);
        };
        if is_active_state(rec.info.state) {
            return Ok(false);
        }
        st.records.remove(id);
        let _ = persist_journal(&st.store_file, &st.records);
        Ok(true)
    }
}

fn hex_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for &b in s.as_bytes() {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

fn hex_decode(s: &str) -> Option<String> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let nib = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    };
    for pair in bytes.chunks_exact(2) {
        out.push((nib(pair[0])? << 4) | nib(pair[1])?);
    }
    String::from_utf8(out).ok()
}

fn encode_hex_pairs(pairs: &[(String, String)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", hex_encode(k), hex_encode(v)))
        .collect::<Vec<_>>()
        .join(",")
}

fn decode_hex_pairs(raw: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if raw.is_empty() {
        return out;
    }
    for pair in raw.split(',') {
        if let Some((k, v)) = pair.split_once('=') {
            if let (Some(k), Some(v)) = (hex_decode(k), hex_decode(v)) {
                out.push((k, v));
            }
        }
    }
    out
}

fn persist_journal(path: &Path, records: &BTreeMap<String, Record>) -> Result<(), String> {
    let mut out = String::new();
    for rec in records.values() {
        let req_hdrs = if is_active_state(rec.info.state) {
            encode_hex_pairs(&rec.headers)
        } else {
            String::new()
        };
        let resp_hdrs = encode_hex_pairs(&rec.info.response_headers);
        let resp_body = rec
            .info
            .response_body
            .as_deref()
            .map(b64_encode)
            .unwrap_or_default();
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            hex_encode(&rec.info.id),
            rec.info.direction.as_str(),
            hex_encode(&rec.method),
            hex_encode(&rec.info.url),
            hex_encode(&rec.info.file_path),
            rec.info.state.as_str(),
            rec.info.bytes_done,
            rec.info
                .bytes_total
                .map(|n| n.to_string())
                .unwrap_or_default(),
            rec.info.status.map(|n| n.to_string()).unwrap_or_default(),
            rec.info
                .error
                .as_deref()
                .map(hex_encode)
                .unwrap_or_default(),
            req_hdrs,
            rec.updated_at_ms,
            resp_hdrs,
            resp_body,
        ));
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let seq = JOURNAL_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(
        ".exact-bg-transfers-{}-{seq}.tmp",
        std::process::id()
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| format!("create journal tmp: {e}"))?;
    if let Err(e) = file
        .write_all(out.as_bytes())
        .and_then(|()| file.sync_all())
    {
        drop(file);
        let _ = fs::remove_file(&tmp);
        return Err(format!("write journal tmp: {e}"));
    }
    drop(file);
    if let Err(e) = atomic_replace(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("publish transfer journal: {e}"));
    }
    Ok(())
}

fn load_journal(path: &Path) -> BTreeMap<String, Record> {
    let mut map = BTreeMap::new();
    let Ok(text) = fs::read_to_string(path) else {
        return map;
    };
    let now = now_epoch_ms();
    for raw in text.lines() {
        let line = raw.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 10 {
            continue;
        }
        let (Some(id), Some(direction), Some(method), Some(url), Some(file_path), Some(state)) = (
            hex_decode(parts[0]),
            TransferDirection::parse(parts[1]),
            hex_decode(parts[2]),
            hex_decode(parts[3]),
            hex_decode(parts[4]),
            TransferState::parse(parts[5]),
        ) else {
            continue;
        };
        let bytes_done = parts[6].parse().unwrap_or(0);
        let bytes_total = parts[7].parse().ok();
        let status = parts[8].parse().ok();
        let error = if parts[9].is_empty() {
            None
        } else {
            hex_decode(parts[9])
        };
        let headers = parts
            .get(10)
            .map(|s| decode_hex_pairs(s))
            .unwrap_or_default();
        let updated_at_ms = parts.get(11).and_then(|s| s.parse().ok()).unwrap_or(now);
        let response_headers = parts
            .get(12)
            .map(|s| decode_hex_pairs(s))
            .unwrap_or_default();
        let response_body = parts
            .get(13)
            .filter(|s| !s.is_empty())
            .and_then(|s| b64_decode(s));
        map.insert(
            id.clone(),
            Record {
                info: TransferInfo {
                    id,
                    direction,
                    url,
                    file_path,
                    state,
                    bytes_done,
                    bytes_total,
                    status,
                    error,
                    response_headers,
                    response_body,
                },
                method,
                headers,
                updated_at_ms,
            },
        );
    }
    map
}
