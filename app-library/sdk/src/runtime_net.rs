use super::*;
use crate::{http, socket};

/// Maximum single outbound chunk emitted by `BodySender` so chunks stay well under the
/// WebAssembly 16 MiB turn-batch cap and keep native streaming latency low.
const MAX_UPLOAD_CHUNK: usize = 256 * 1024;

/// Maximum unacknowledged outbound WebSocket frames and bytes before `send` awaits backpressure.
const WS_MAX_IN_FLIGHT_FRAMES: usize = 64;
const WS_MAX_IN_FLIGHT_BYTES: usize = 256 * 1024;

pub(crate) struct UploadChannelState {
    pub(crate) request_id: Option<u64>,
    pub(crate) want_bytes: usize,
    pub(crate) want_wakers: Vec<Waker>,
    pub(crate) closed: bool,
    pub(crate) eof_sent: bool,
    pub(crate) failed: Option<http::Error>,
}

impl Default for UploadChannelState {
    fn default() -> Self {
        Self {
            request_id: None,
            want_bytes: 0,
            want_wakers: Vec::new(),
            closed: false,
            eof_sent: false,
            failed: None,
        }
    }
}

pub(crate) struct HttpStreamState {
    pub(crate) call: u64,
    pub(crate) head: Option<Result<(u16, Vec<(String, String)>), http::Error>>,
    pub(crate) head_waker: Option<Waker>,
    pub(crate) chunks: VecDeque<Vec<u8>>,
    pub(crate) done: bool,
    pub(crate) file_done: Option<u64>,
    pub(crate) file_waker: Option<Waker>,
    pub(crate) error: Option<http::Error>,
    pub(crate) chunk_waker: Option<Waker>,
    /// True while a response chunk has already been demanded (initial open grants 1 chunk).
    pub(crate) read_in_flight: bool,
    pub(crate) upload: Option<Rc<RefCell<UploadChannelState>>>,
    pub(crate) progress: Option<Box<dyn FnMut(http::Progress)>>,
}

pub(crate) struct WsSocketState {
    pub(crate) open_call: u64,
    /// The host opened the socket, so it no longer ends with the call that asked for it.
    pub(crate) is_open: bool,
    pub(crate) opened: Option<Result<(String, Vec<(String, String)>), socket::Error>>,
    pub(crate) open_waker: Option<Waker>,
    pub(crate) messages: VecDeque<socket::Message>,
    pub(crate) recv_wakers: Vec<Waker>,
    pub(crate) read_pending: bool,
    pub(crate) next_send_seq: u64,
    pub(crate) pending_sends: BTreeMap<u64, usize>,
    pub(crate) pending_send_bytes: usize,
    pub(crate) send_waiters: Vec<Waker>,
    pub(crate) send_error: Option<socket::Error>,
    pub(crate) closed: Option<socket::CloseInfo>,
    pub(crate) failed: Option<socket::Error>,
    pub(crate) close_waiters: Vec<Waker>,
    pub(crate) close_sent: bool,
}

/// Adds the task to those that wait. Several tasks may wait for one socket or upload.
fn wait_too(wakers: &mut Vec<Waker>, cx: &Context<'_>) {
    if !wakers.iter().any(|w| w.will_wake(cx.waker())) {
        wakers.push(cx.waker().clone());
    }
}

/// Ends an upload whose request is over, and returns the wakers of senders that wait for demand.
fn end_upload(st: &HttpStreamState) -> Vec<Waker> {
    let Some(upload) = &st.upload else {
        return Vec::new();
    };
    let mut upload = upload.borrow_mut();
    if !upload.eof_sent {
        upload.failed.get_or_insert_with(|| {
            http::Error::new(
                http::ErrorKind::Other,
                "E_CLOSED",
                "the reply ended before the request body was sent",
            )
        });
    }
    std::mem::take(&mut upload.want_wakers)
}

impl Default for WsSocketState {
    fn default() -> Self {
        Self {
            open_call: abi::SESSION,
            is_open: false,
            opened: None,
            open_waker: None,
            messages: VecDeque::new(),
            recv_wakers: Vec::new(),
            read_pending: false,
            next_send_seq: 0,
            pending_sends: BTreeMap::new(),
            pending_send_bytes: 0,
            send_waiters: Vec::new(),
            send_error: None,
            closed: None,
            failed: None,
            close_waiters: Vec::new(),
            close_sent: false,
        }
    }
}

#[derive(Default)]
pub(crate) struct NetState {
    pub(crate) http_streams: BTreeMap<u64, Rc<RefCell<HttpStreamState>>>,
    pub(crate) next_transfer_sub: u64,
    pub(crate) transfer_subs: BTreeMap<u64, (VecDeque<http::TransferEvent>, Option<Waker>)>,
    pub(crate) next_socket: u64,
    pub(crate) sockets: BTreeMap<u64, Rc<RefCell<WsSocketState>>>,
}

pub(crate) enum OpenBody {
    None,
    Bytes(Vec<u8>),
    Stream {
        length: Option<u64>,
        state: Rc<RefCell<UploadChannelState>>,
    },
    File {
        path: String,
        start: u64,
        length: Option<u64>,
    },
}

pub(crate) enum OpenResponse {
    Stream,
    File { path: String },
}

impl Runtime {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn http_open(
        &self,
        method: String,
        url: String,
        headers: Vec<(String, String)>,
        body: OpenBody,
        response: OpenResponse,
        timeout: Timeout,
        progress: Option<Box<dyn FnMut(http::Progress)>>,
    ) -> (u64, Rc<RefCell<HttpStreamState>>) {
        let (call, number) = self.next_request();
        let headers_val = headers
            .into_iter()
            .map(|(k, v)| Value::List(vec![Value::Text(k), Value::Text(v)]))
            .collect();
        let mut upload_state = None;
        let mut send_eof_after = false;
        let (body_spec, payload) = match body {
            OpenBody::None => (
                Value::List(vec![Value::Number(f64::from(abi::http_body_kind::NONE))]),
                WorkPayload::Record,
            ),
            OpenBody::Bytes(bytes) => (
                Value::List(vec![
                    Value::Number(f64::from(abi::http_body_kind::BYTES)),
                    Value::Number(0.0),
                ]),
                WorkPayload::BodySpecView { index: 6, bytes },
            ),
            OpenBody::Stream { length, state } => {
                {
                    let mut st = state.borrow_mut();
                    st.request_id = Some(number);
                    if st.closed && !st.eof_sent {
                        st.eof_sent = true;
                        send_eof_after = true;
                    }
                }
                upload_state = Some(state);
                let spec = Value::List(vec![
                    Value::Number(f64::from(abi::http_body_kind::STREAM)),
                    Value::Option(length.map(|n| Box::new(Value::Number(n as f64)))),
                ]);
                (spec, WorkPayload::Record)
            }
            OpenBody::File {
                path,
                start,
                length,
            } => (
                Value::List(vec![
                    Value::Number(f64::from(abi::http_body_kind::FILE)),
                    Value::Text(path),
                    Value::Number(start as f64),
                    Value::Option(length.map(|n| Box::new(Value::Number(n as f64)))),
                ]),
                WorkPayload::Record,
            ),
        };
        let is_stream = matches!(response, OpenResponse::Stream);
        let resp_spec = match response {
            OpenResponse::Stream => Value::List(vec![Value::Number(f64::from(
                abi::http_response_kind::STREAM,
            ))]),
            OpenResponse::File { path } => Value::List(vec![
                Value::Number(f64::from(abi::http_response_kind::FILE)),
                Value::Text(path),
            ]),
        };

        let report_progress = progress.is_some();
        let stream_state = Rc::new(RefCell::new(HttpStreamState {
            call,
            head: None,
            head_waker: None,
            chunks: VecDeque::new(),
            done: false,
            file_done: None,
            file_waker: None,
            error: None,
            chunk_waker: None,
            read_in_flight: is_stream,
            upload: upload_state.clone(),
            progress,
        }));
        self.net
            .borrow_mut()
            .http_streams
            .insert(number, stream_state.clone());

        let fields = [
            Value::Number(number as f64),
            Value::Text(method),
            Value::Text(url),
            Value::List(headers_val),
            body_spec,
            resp_spec,
            timeout.encode(),
            Value::Bool(report_progress),
        ];
        self.work.borrow_mut().push_back(Work {
            refuse: WasmRefuse::Http(number),
            ..self.work(call, abi::work::HTTP_OPEN, fields, payload)
        });
        if send_eof_after {
            self.http_body_chunk(number, None, true);
        }
        (number, stream_state)
    }

    pub(crate) fn http_read(&self, request: u64) {
        self.work.borrow_mut().push_back(Work {
            call: abi::SESSION,
            refuse: WasmRefuse::Http(request),
            fields: vec![
                Value::Number(f64::from(abi::work::HTTP_READ)),
                Value::Number(request as f64),
            ],
            payload: WorkPayload::Record,
        });
    }

    pub(crate) fn http_body_chunk(&self, request: u64, chunk: Option<Vec<u8>>, eof: bool) {
        let payload = match chunk {
            Some(bytes) => WorkPayload::ViewAt { index: 2, bytes },
            None => WorkPayload::Record,
        };
        self.work.borrow_mut().push_back(Work {
            call: abi::SESSION,
            refuse: WasmRefuse::Http(request),
            fields: vec![
                Value::Number(f64::from(abi::work::HTTP_BODY_CHUNK)),
                Value::Number(request as f64),
                Value::Option(None),
                Value::Bool(eof),
            ],
            payload,
        });
    }

    pub(crate) fn http_cancel(&self, request: u64) {
        if let Some(st) = self.net.borrow_mut().http_streams.remove(&request) {
            if let Some(up) = &st.borrow().upload {
                let mut u = up.borrow_mut();
                u.failed.get_or_insert_with(|| {
                    http::Error::new(http::ErrorKind::Cancelled, "E_NETWORK", "request cancelled")
                });
                for w in std::mem::take(&mut u.want_wakers) {
                    w.wake();
                }
            }
            self.work.borrow_mut().push_back(Work {
                call: abi::SESSION,
                refuse: WasmRefuse::Ignore,
                fields: vec![
                    Value::Number(f64::from(abi::work::HTTP_CANCEL)),
                    Value::Number(request as f64),
                ],
                payload: WorkPayload::Record,
            });
        }
    }

    pub(crate) fn poll_http_chunk(
        &self,
        request: u64,
        state: &Rc<RefCell<HttpStreamState>>,
        cx: &mut Context<'_>,
    ) -> Poll<Result<Option<Vec<u8>>, http::Error>> {
        let mut st = state.borrow_mut();
        if let Some(chunk) = st.chunks.pop_front() {
            return Poll::Ready(Ok(Some(chunk)));
        }
        if let Some(err) = st.error.take() {
            return Poll::Ready(Err(err));
        }
        if st.done {
            return Poll::Ready(Ok(None));
        }
        if !st.read_in_flight {
            st.read_in_flight = true;
            self.http_read(request);
        }
        st.chunk_waker = Some(cx.waker().clone());
        Poll::Pending
    }

    pub(crate) async fn upload_send(
        upload: &Rc<RefCell<UploadChannelState>>,
        mut bytes: Vec<u8>,
    ) -> Result<(), http::Error> {
        if bytes.is_empty() {
            let u = upload.borrow();
            if let Some(err) = &u.failed {
                return Err(err.clone());
            }
            if u.closed {
                return Err(http::Error::new(
                    http::ErrorKind::InvalidInput,
                    "E_INVALID",
                    "upload body stream is closed",
                ));
            }
            return Ok(());
        }
        let mut offset = 0usize;
        while offset < bytes.len() {
            poll_fn(|cx| {
                let mut u = upload.borrow_mut();
                if let Some(err) = &u.failed {
                    return Poll::Ready(Err(err.clone()));
                }
                if u.closed {
                    return Poll::Ready(Err(http::Error::new(
                        http::ErrorKind::InvalidInput,
                        "E_INVALID",
                        "upload body stream is closed",
                    )));
                }
                let Some(request_id) = u.request_id else {
                    wait_too(&mut u.want_wakers, cx);
                    return Poll::Pending;
                };
                if u.want_bytes == 0 {
                    wait_too(&mut u.want_wakers, cx);
                    return Poll::Pending;
                }
                let take = (bytes.len() - offset)
                    .min(u.want_bytes)
                    .min(MAX_UPLOAD_CHUNK);
                u.want_bytes = u.want_bytes.saturating_sub(take);
                let slice = if offset == 0 && take == bytes.len() {
                    offset = bytes.len();
                    std::mem::take(&mut bytes)
                } else {
                    let s = bytes[offset..offset + take].to_vec();
                    offset += take;
                    s
                };
                drop(u);
                current(|rt| rt.http_body_chunk(request_id, Some(slice), false));
                Poll::Ready(Ok(()))
            })
            .await?;
        }
        Ok(())
    }

    pub(crate) fn upload_close(upload: &Rc<RefCell<UploadChannelState>>) {
        let req_id = {
            let mut u = upload.borrow_mut();
            u.closed = true;
            if u.failed.is_none() && !u.eof_sent {
                if let Some(id) = u.request_id {
                    u.eof_sent = true;
                    Some(id)
                } else {
                    None
                }
            } else {
                None
            }
        };
        if let Some(id) = req_id {
            try_current(|rt| rt.http_body_chunk(id, None, true));
        }
    }

    pub(crate) fn transfer_op(
        &self,
        action: u8,
        transfer_id: String,
        extra: Value,
    ) -> impl Future<Output = Result<Value, Error>> {
        let (call, number) = self.next_request();
        let slot = Slot::new();
        self.service_replies
            .borrow_mut()
            .insert(number, (call, ServiceSlot::Transfer(slot.clone())));
        let fields = [
            Value::Number(number as f64),
            Value::Number(f64::from(action)),
            Value::Text(transfer_id),
            extra,
        ];
        self.work.borrow_mut().push_back(Work {
            refuse: WasmRefuse::Service(number),
            ..self.work(call, abi::work::TRANSFER, fields, WorkPayload::Record)
        });
        slot.wait()
    }

    pub(crate) fn subscribe_transfer(&self) -> u64 {
        let mut net = self.net.borrow_mut();
        net.next_transfer_sub += 1;
        let id = net.next_transfer_sub;
        net.transfer_subs.insert(id, (VecDeque::new(), None));
        id
    }

    pub(crate) fn unsubscribe_transfer(&self, sub_id: u64) {
        self.net.borrow_mut().transfer_subs.remove(&sub_id);
    }

    pub(crate) fn poll_transfer_event(
        &self,
        sub_id: u64,
        cx: &mut Context<'_>,
    ) -> Poll<Option<http::TransferEvent>> {
        let mut net = self.net.borrow_mut();
        let Some((queue, waker)) = net.transfer_subs.get_mut(&sub_id) else {
            return Poll::Ready(None);
        };
        if let Some(ev) = queue.pop_front() {
            Poll::Ready(Some(ev))
        } else {
            *waker = Some(cx.waker().clone());
            Poll::Pending
        }
    }

    pub(crate) fn ws_connect(
        &self,
        url: String,
        headers: Vec<(String, String)>,
        protocols: Vec<String>,
    ) -> (u64, Rc<RefCell<WsSocketState>>) {
        let call = self.call.get();
        let socket_id = {
            let mut net = self.net.borrow_mut();
            net.next_socket += 1;
            net.next_socket
        };
        let state = Rc::new(RefCell::new(WsSocketState {
            open_call: call,
            ..WsSocketState::default()
        }));
        self.net
            .borrow_mut()
            .sockets
            .insert(socket_id, state.clone());
        let hdrs = headers
            .into_iter()
            .map(|(k, v)| Value::List(vec![Value::Text(k), Value::Text(v)]))
            .collect();
        let protos = protocols.into_iter().map(Value::Text).collect();
        let fields = [
            Value::Number(socket_id as f64),
            Value::Text(url),
            Value::List(hdrs),
            Value::List(protos),
        ];
        self.work.borrow_mut().push_back(Work {
            refuse: WasmRefuse::WsConnect(socket_id),
            ..self.work(call, abi::work::WS_CONNECT, fields, WorkPayload::Record)
        });
        (socket_id, state)
    }

    pub(crate) async fn ws_send(
        socket_id: u64,
        state: &Rc<RefCell<WsSocketState>>,
        kind: u8,
        payload: Vec<u8>,
    ) -> Result<(), socket::Error> {
        let len = payload.len();
        let mut payload = Some(payload);
        poll_fn(|cx| {
            let mut st = state.borrow_mut();
            if let Some(err) = &st.failed {
                return Poll::Ready(Err(err.clone()));
            }
            if let Some(err) = &st.send_error {
                return Poll::Ready(Err(err.clone()));
            }
            if st.closed.is_some() || st.close_sent {
                return Poll::Ready(Err(socket::Error::new(
                    socket::ErrorKind::NoConnection,
                    "WebSocket is closed",
                )));
            }
            if !st.pending_sends.is_empty()
                && (st.pending_sends.len() >= WS_MAX_IN_FLIGHT_FRAMES
                    || st.pending_send_bytes.saturating_add(len) > WS_MAX_IN_FLIGHT_BYTES)
            {
                if !st.send_waiters.iter().any(|w| w.will_wake(cx.waker())) {
                    st.send_waiters.push(cx.waker().clone());
                }
                return Poll::Pending;
            }
            st.next_send_seq += 1;
            let seq = st.next_send_seq;
            st.pending_sends.insert(seq, len);
            st.pending_send_bytes = st.pending_send_bytes.saturating_add(len);
            drop(st);
            let bytes = payload.take().unwrap_or_default();
            current(|rt| {
                let work_payload = if bytes.is_empty() {
                    WorkPayload::Record
                } else {
                    WorkPayload::ViewAt { index: 4, bytes }
                };
                rt.work.borrow_mut().push_back(Work {
                    call: abi::SESSION,
                    refuse: WasmRefuse::WsSend {
                        socket: socket_id,
                        seq,
                    },
                    fields: vec![
                        Value::Number(f64::from(abi::work::WS_SEND)),
                        Value::Number(socket_id as f64),
                        Value::Number(seq as f64),
                        Value::Number(f64::from(kind)),
                        Value::Option(None),
                    ],
                    payload: work_payload,
                });
            });
            Poll::Ready(Ok(()))
        })
        .await
    }

    pub(crate) async fn ws_flush(state: &Rc<RefCell<WsSocketState>>) -> Result<(), socket::Error> {
        poll_fn(|cx| {
            let mut st = state.borrow_mut();
            if let Some(err) = &st.send_error {
                return Poll::Ready(Err(err.clone()));
            }
            if let Some(err) = &st.failed {
                return Poll::Ready(Err(err.clone()));
            }
            if st.pending_sends.is_empty() {
                return Poll::Ready(Ok(()));
            }
            if st.closed.is_some() {
                return Poll::Ready(Err(socket::Error::new(
                    socket::ErrorKind::NoConnection,
                    "WebSocket closed before queued sends finished",
                )));
            }
            if !st.send_waiters.iter().any(|w| w.will_wake(cx.waker())) {
                st.send_waiters.push(cx.waker().clone());
            }
            Poll::Pending
        })
        .await
    }

    pub(crate) fn poll_ws_recv(
        &self,
        socket_id: u64,
        state: &Rc<RefCell<WsSocketState>>,
        cx: &mut Context<'_>,
    ) -> Poll<Result<Option<socket::Message>, socket::Error>> {
        let mut st = state.borrow_mut();
        if let Some(msg) = st.messages.pop_front() {
            return Poll::Ready(Ok(Some(msg)));
        }
        if let Some(err) = st.failed.clone() {
            return Poll::Ready(Err(err));
        }
        if st.closed.is_some() {
            return Poll::Ready(Ok(None));
        }
        wait_too(&mut st.recv_wakers, cx);
        if !st.read_pending {
            st.read_pending = true;
            self.work.borrow_mut().push_back(Work {
                call: abi::SESSION,
                refuse: WasmRefuse::Ignore,
                fields: vec![
                    Value::Number(f64::from(abi::work::WS_READ)),
                    Value::Number(socket_id as f64),
                ],
                payload: WorkPayload::Record,
            });
        }
        Poll::Pending
    }

    pub(crate) fn ws_send_close(
        &self,
        socket_id: u64,
        state: &Rc<RefCell<WsSocketState>>,
        code: u16,
        reason: String,
    ) {
        let send = {
            let mut st = state.borrow_mut();
            if st.close_sent || st.closed.is_some() || st.failed.is_some() {
                false
            } else {
                st.close_sent = true;
                true
            }
        };
        if send {
            self.work.borrow_mut().push_back(Work {
                call: abi::SESSION,
                refuse: WasmRefuse::Ignore,
                fields: vec![
                    Value::Number(f64::from(abi::work::WS_CLOSE)),
                    Value::Number(socket_id as f64),
                    Value::Number(f64::from(code)),
                    Value::Text(reason),
                ],
                payload: WorkPayload::Record,
            });
        }
    }

    pub(crate) fn drop_call_net(&self, call_id: u64) {
        let stopped: Vec<_> = self
            .net
            .borrow_mut()
            .http_streams
            .extract_if(.., |_, st| st.borrow().call == call_id)
            .collect();
        for (_, st) in stopped {
            let mut s = st.borrow_mut();
            let err = http::Error::new(
                http::ErrorKind::Cancelled,
                "E_NETWORK",
                "the call that sent it was dropped",
            );
            if s.head.is_none() {
                s.head = Some(Err(err.clone()));
            }
            s.error.get_or_insert_with(|| err.clone());
            s.done = true;
            let mut wakers = Vec::new();
            if let Some(w) = s.head_waker.take() {
                wakers.push(w);
            }
            if let Some(w) = s.chunk_waker.take() {
                wakers.push(w);
            }
            if let Some(w) = s.file_waker.take() {
                wakers.push(w);
            }
            if let Some(up) = &s.upload {
                let mut u = up.borrow_mut();
                u.failed.get_or_insert(err);
                wakers.append(&mut u.want_wakers);
            }
            drop(s);
            for w in wakers {
                w.wake();
            }
        }
        // Clean up any pending `WS_CONNECT` owned by the dropped call that has not opened yet.
        let pending_ws: Vec<_> = self
            .net
            .borrow_mut()
            .sockets
            .extract_if(.., |_, st| {
                let s = st.borrow();
                s.open_call == call_id && !s.is_open
            })
            .collect();
        for (id, st) in pending_ws {
            self.ws_send_close(id, &st, 1000, String::new());
            let mut s = st.borrow_mut();
            let err = socket::Error::new(
                socket::ErrorKind::Cancelled,
                "the call that opened the WebSocket was dropped",
            );
            s.opened = Some(Err(err.clone()));
            s.failed.get_or_insert(err);
            let mut wakers = Vec::new();
            if let Some(w) = s.open_waker.take() {
                wakers.push(w);
            }
            wakers.append(&mut s.recv_wakers);
            wakers.extend(std::mem::take(&mut s.send_waiters));
            wakers.extend(std::mem::take(&mut s.close_waiters));
            drop(s);
            for w in wakers {
                w.wake();
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn refuse_wasm_http(&self, request: u64, why: &str) {
        if let Some(st) = self.net.borrow_mut().http_streams.remove(&request) {
            let err = http::Error::new(http::ErrorKind::InvalidInput, "E_TOO_LARGE", why);
            let mut wakers = Vec::new();
            {
                let mut s = st.borrow_mut();
                if s.head.is_none() {
                    s.head = Some(Err(err.clone()));
                }
                s.error.get_or_insert_with(|| err.clone());
                s.done = true;
                if let Some(w) = s.head_waker.take() {
                    wakers.push(w);
                }
                if let Some(w) = s.chunk_waker.take() {
                    wakers.push(w);
                }
                if let Some(w) = s.file_waker.take() {
                    wakers.push(w);
                }
                if let Some(up) = &s.upload {
                    let mut u = up.borrow_mut();
                    u.failed.get_or_insert(err);
                    wakers.append(&mut u.want_wakers);
                }
            }
            for w in wakers {
                w.wake();
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn refuse_wasm_ws_connect(&self, socket_id: u64, why: &str) {
        if let Some(st) = self.net.borrow_mut().sockets.remove(&socket_id) {
            let err = socket::Error::new(socket::ErrorKind::InvalidInput, why);
            let mut wakers = Vec::new();
            {
                let mut s = st.borrow_mut();
                if s.opened.is_none() {
                    s.opened = Some(Err(err.clone()));
                }
                s.failed.get_or_insert(err);
                if let Some(w) = s.open_waker.take() {
                    wakers.push(w);
                }
                wakers.append(&mut s.recv_wakers);
                wakers.extend(std::mem::take(&mut s.send_waiters));
                wakers.extend(std::mem::take(&mut s.close_waiters));
            }
            for w in wakers {
                w.wake();
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn refuse_wasm_ws_send(&self, socket_id: u64, seq: u64, why: &str) {
        let st = self.net.borrow().sockets.get(&socket_id).cloned();
        if let Some(st) = st {
            let wakers = {
                let mut s = st.borrow_mut();
                if let Some(len) = s.pending_sends.remove(&seq) {
                    s.pending_send_bytes = s.pending_send_bytes.saturating_sub(len);
                }
                s.send_error.get_or_insert_with(|| {
                    socket::Error::new(socket::ErrorKind::InvalidInput, why)
                });
                std::mem::take(&mut s.send_waiters)
            };
            for w in wakers {
                w.wake();
            }
        }
    }

    pub(crate) fn hear_net(
        &self,
        kind: u8,
        mut next: impl FnMut() -> Option<Value>,
        views: &[abi::View],
    ) -> Option<bool> {
        match kind {
            abi::event::HTTP_HEAD => {
                let request = next()?.whole()?;
                let status = u16::try_from(next()?.whole()?).ok()?;
                let headers = decode_headers(next()?)?;
                let st = self.net.borrow().http_streams.get(&request).cloned();
                if let Some(st) = st {
                    let waker = {
                        let mut s = st.borrow_mut();
                        s.head = Some(Ok((status, headers)));
                        s.head_waker.take()
                    };
                    if let Some(w) = waker {
                        w.wake();
                    }
                }
            }
            abi::event::HTTP_CHUNK => {
                let request = next()?.whole()?;
                let bytes = match next()? {
                    Value::Option(Some(inner)) => {
                        let view = views.get(inner.whole()? as usize)?;
                        Some(read_view(view)?)
                    }
                    Value::Option(None) => None,
                    _ => return None,
                };
                let done = next()? == Value::Bool(true);
                let st = if done {
                    self.net.borrow_mut().http_streams.remove(&request)
                } else {
                    self.net.borrow().http_streams.get(&request).cloned()
                };
                if let Some(st) = st {
                    let mut s = st.borrow_mut();
                    s.read_in_flight = false;
                    if let Some(chunk) = bytes.filter(|chunk| !chunk.is_empty()) {
                        s.chunks.push_back(chunk);
                    }
                    let reader = s.chunk_waker.take();
                    let senders = if done {
                        s.done = true;
                        end_upload(&s)
                    } else {
                        Vec::new()
                    };
                    drop(s);
                    for waker in reader.into_iter().chain(senders) {
                        waker.wake();
                    }
                }
            }
            abi::event::HTTP_BODY_WANT => {
                let request = next()?.whole()?;
                let max_bytes = usize::try_from(next()?.whole()?).ok()?;
                let st = self.net.borrow().http_streams.get(&request).cloned();
                if let Some(st) = st {
                    let up = st.borrow().upload.clone();
                    if let Some(up) = up {
                        let wakers = {
                            let mut u = up.borrow_mut();
                            u.want_bytes = u.want_bytes.saturating_add(max_bytes);
                            std::mem::take(&mut u.want_wakers)
                        };
                        for w in wakers {
                            w.wake();
                        }
                    }
                }
            }
            abi::event::HTTP_FILE_DONE => {
                let request = next()?.whole()?;
                let bytes_written = next()?.whole()?;
                if let Some(st) = self.net.borrow_mut().http_streams.remove(&request) {
                    let wakers = {
                        let mut s = st.borrow_mut();
                        s.file_done = Some(bytes_written);
                        s.done = true;
                        let mut wakers = end_upload(&s);
                        wakers.extend(s.file_waker.take());
                        wakers
                    };
                    for w in wakers {
                        w.wake();
                    }
                }
            }
            abi::event::HTTP_PROGRESS => {
                let request = next()?.whole()?;
                let dir = next()?.whole()?;
                let bytes_done = next()?.whole()?;
                let bytes_total = match next()? {
                    Value::Option(Some(v)) => Some(v.whole()?),
                    Value::Option(None) => None,
                    _ => return None,
                };
                let st = self.net.borrow().http_streams.get(&request).cloned();
                if let Some(st) = st {
                    let cb = st.borrow_mut().progress.take();
                    if let Some(mut cb) = cb {
                        cb(http::Progress {
                            upload: dir == 0,
                            bytes_done,
                            bytes_total,
                        });
                        let mut s = st.borrow_mut();
                        if s.progress.is_none() {
                            s.progress = Some(cb);
                        }
                    }
                }
            }
            abi::event::HTTP_FAILED => {
                let request = next()?.whole()?;
                let kind_code = u8::try_from(next()?.whole()?).ok()?;
                let reason = next()?.text()?.to_owned();
                let err = http::Error::from_wire(kind_code, reason);
                if let Some(st) = self.net.borrow_mut().http_streams.remove(&request) {
                    let mut wakers = Vec::new();
                    {
                        let mut s = st.borrow_mut();
                        if s.head.is_none() {
                            s.head = Some(Err(err.clone()));
                        }
                        s.error.get_or_insert_with(|| err.clone());
                        s.done = true;
                        if let Some(w) = s.head_waker.take() {
                            wakers.push(w);
                        }
                        if let Some(w) = s.chunk_waker.take() {
                            wakers.push(w);
                        }
                        if let Some(w) = s.file_waker.take() {
                            wakers.push(w);
                        }
                        if let Some(up) = &s.upload {
                            let mut u = up.borrow_mut();
                            u.failed.get_or_insert(err);
                            wakers.append(&mut u.want_wakers);
                        }
                    }
                    for w in wakers {
                        w.wake();
                    }
                }
            }
            abi::event::TRANSFER_RESULT => {
                let request = next()?.whole()?;
                let ok = next()? == Value::Bool(true);
                let val = next()?;
                let code = next()?.text()?.to_owned();
                let message = next()?.text()?.to_owned();
                if let Some((_, ServiceSlot::Transfer(slot))) =
                    self.service_replies.borrow_mut().remove(&request)
                {
                    if ok {
                        slot.give(Ok(val));
                    } else {
                        slot.give(Err(Error::code(&code, message)));
                    }
                }
            }
            abi::event::TRANSFER_EVENT => {
                let transfer_id = next()?.text()?.to_owned();
                let ev_kind = u8::try_from(next()?.whole()?).ok()?;
                let bytes_done = next()?.whole()?;
                let bytes_total = match next()? {
                    Value::Option(Some(v)) => Some(v.whole()?),
                    Value::Option(None) => None,
                    _ => return None,
                };
                let status = match next()? {
                    Value::Option(Some(v)) => Some(u16::try_from(v.whole()?).ok()?),
                    Value::Option(None) => None,
                    _ => return None,
                };
                let error = match next()? {
                    Value::Option(Some(v)) => Some(v.text()?.to_owned()),
                    Value::Option(None) => None,
                    _ => return None,
                };
                let response_headers = decode_headers(next()?)?;
                let response_body = match next()? {
                    Value::Option(Some(v)) => Some(http::decode_b64(v.text()?)?),
                    Value::Option(None) => None,
                    _ => return None,
                };
                if let Some(ev) = http::TransferEvent::from_wire(
                    transfer_id,
                    ev_kind,
                    bytes_done,
                    bytes_total,
                    status,
                    error,
                    response_headers,
                    response_body,
                ) {
                    let mut wakers = Vec::new();
                    for (queue, waker) in self.net.borrow_mut().transfer_subs.values_mut() {
                        queue.push_back(ev.clone());
                        if let Some(w) = waker.take() {
                            wakers.push(w);
                        }
                    }
                    for w in wakers {
                        w.wake();
                    }
                }
            }
            abi::event::WS_OPENED => {
                let socket_id = next()?.whole()?;
                let protocol = next()?.text()?.to_owned();
                let headers = decode_headers(next()?)?;
                let st = self.net.borrow().sockets.get(&socket_id).cloned();
                if let Some(st) = st {
                    let waker = {
                        let mut s = st.borrow_mut();
                        s.is_open = true;
                        s.opened = Some(Ok((protocol, headers)));
                        s.open_waker.take()
                    };
                    if let Some(w) = waker {
                        w.wake();
                    }
                }
            }
            abi::event::WS_MESSAGE => {
                let socket_id = next()?.whole()?;
                let msg_kind = u8::try_from(next()?.whole()?).ok()?;
                let payload = match next()? {
                    Value::Option(Some(inner)) => {
                        let view = views.get(inner.whole()? as usize)?;
                        read_view(view)?
                    }
                    Value::Option(None) => Vec::new(),
                    _ => return None,
                };
                let st = self.net.borrow().sockets.get(&socket_id).cloned();
                if let Some(st) = st {
                    let wakers = {
                        let mut state = st.borrow_mut();
                        state.read_pending = false;
                        let mut wakers = std::mem::take(&mut state.recv_wakers);
                        if let Err(err) = receive_messages(&mut state, msg_kind, payload)? {
                            drop(state);
                            self.net.borrow_mut().sockets.remove(&socket_id);
                            self.ws_send_close(socket_id, &st, 1007, "invalid UTF-8".into());
                            let mut state = st.borrow_mut();
                            state.failed.get_or_insert(err);
                            wakers.append(&mut state.send_waiters);
                            wakers.append(&mut state.close_waiters);
                        }
                        wakers
                    };
                    for w in wakers {
                        w.wake();
                    }
                }
            }
            abi::event::WS_SENT => {
                let socket_id = next()?.whole()?;
                let seq = next()?.whole()?;
                let ok = next()? == Value::Bool(true);
                let reason = next()?.text()?.to_owned();
                let st = self.net.borrow().sockets.get(&socket_id).cloned();
                if let Some(st) = st {
                    let wakers = {
                        let mut s = st.borrow_mut();
                        if let Some(len) = s.pending_sends.remove(&seq) {
                            s.pending_send_bytes = s.pending_send_bytes.saturating_sub(len);
                        }
                        if !ok {
                            s.send_error.get_or_insert_with(|| {
                                socket::Error::new(socket::ErrorKind::NoConnection, reason)
                            });
                        }
                        std::mem::take(&mut s.send_waiters)
                    };
                    for w in wakers {
                        w.wake();
                    }
                }
            }
            abi::event::WS_CLOSED => {
                let socket_id = next()?.whole()?;
                let code = u16::try_from(next()?.whole()?).ok()?;
                let reason = next()?.text()?.to_owned();
                let clean = next()? == Value::Bool(true);
                if let Some(st) = self.net.borrow_mut().sockets.remove(&socket_id) {
                    let mut wakers = Vec::new();
                    {
                        let mut s = st.borrow_mut();
                        let info = socket::CloseInfo {
                            code,
                            reason: reason.clone(),
                            clean,
                        };
                        if s.opened.is_none() {
                            s.opened = Some(Err(socket::Error::new(
                                socket::ErrorKind::NoConnection,
                                format!("WebSocket closed before opening ({code}: {reason})"),
                            )));
                        }
                        s.closed = Some(info);
                        if let Some(w) = s.open_waker.take() {
                            wakers.push(w);
                        }
                        wakers.append(&mut s.recv_wakers);
                        wakers.extend(std::mem::take(&mut s.send_waiters));
                        wakers.extend(std::mem::take(&mut s.close_waiters));
                    }
                    for w in wakers {
                        w.wake();
                    }
                }
            }
            abi::event::WS_FAILED => {
                let socket_id = next()?.whole()?;
                let kind_code = u8::try_from(next()?.whole()?).ok()?;
                let reason = next()?.text()?.to_owned();
                let status = match next()? {
                    Value::Option(Some(v)) => Some(u16::try_from(v.whole()?).ok()?),
                    Value::Option(None) => None,
                    _ => return None,
                };
                let headers = decode_headers(next()?)?;
                let err = socket::Error::from_wire(kind_code, reason, status, headers);
                if let Some(st) = self.net.borrow_mut().sockets.remove(&socket_id) {
                    let mut wakers = Vec::new();
                    {
                        let mut s = st.borrow_mut();
                        if s.opened.is_none() {
                            s.opened = Some(Err(err.clone()));
                        }
                        s.failed.get_or_insert(err);
                        if let Some(w) = s.open_waker.take() {
                            wakers.push(w);
                        }
                        wakers.append(&mut s.recv_wakers);
                        wakers.extend(std::mem::take(&mut s.send_waiters));
                        wakers.extend(std::mem::take(&mut s.close_waiters));
                    }
                    for w in wakers {
                        w.wake();
                    }
                }
            }
            _ => return Some(false),
        }
        Some(true)
    }
}

fn decode_headers(value: Value) -> Option<Vec<(String, String)>> {
    let Value::List(raw) = value else {
        return None;
    };
    let mut headers = Vec::with_capacity(raw.len());
    for pair in raw {
        let Value::List(mut pair) = pair else {
            return None;
        };
        if pair.len() != 2 {
            return None;
        }
        let Value::Text(val) = pair.pop()? else {
            return None;
        };
        let Value::Text(name) = pair.pop()? else {
            return None;
        };
        headers.push((name, val));
    }
    Some(headers)
}

fn receive_messages(
    state: &mut WsSocketState,
    kind: u8,
    payload: Vec<u8>,
) -> Option<Result<(), socket::Error>> {
    fn message(kind: u8, payload: Vec<u8>) -> Option<Result<socket::Message, socket::Error>> {
        Some(match kind {
            abi::ws_kind::TEXT => match String::from_utf8(payload) {
                Ok(text) => Ok(socket::Message::Text(text)),
                Err(_) => Err(socket::Error::new(
                    socket::ErrorKind::Protocol,
                    "WebSocket text message is not valid UTF-8",
                )),
            },
            abi::ws_kind::BINARY => Ok(socket::Message::Binary(payload)),
            abi::ws_kind::PING => Ok(socket::Message::Ping(payload)),
            abi::ws_kind::PONG => Ok(socket::Message::Pong(payload)),
            _ => return None,
        })
    }
    if kind != 0 {
        return Some(message(kind, payload)?.map(|msg| state.messages.push_back(msg)));
    }
    let mut bytes = &payload[..];
    loop {
        let (&kind, rest) = bytes.split_first()?;
        let (length, rest) = rest.split_first_chunk()?;
        let (data, rest) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
        match message(kind, data.to_vec())? {
            Ok(msg) => state.messages.push_back(msg),
            Err(err) => return Some(Err(err)),
        }
        if rest.is_empty() {
            return Some(Ok(()));
        }
        bytes = rest;
    }
}
