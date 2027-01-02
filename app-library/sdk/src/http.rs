use crate::{
    abi, json,
    runtime::{self, HttpStreamState, OpenBody, OpenResponse, UploadChannelState},
    timeout::Timeout,
    value::Value,
};
use std::cell::RefCell;
use std::fmt;
use std::future::poll_fn;
use std::path::Path;
use std::rc::Rc;
use std::task::Poll;

/// Classification of a network, HTTP, transfer, or WebSocket failure shared across all hosts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Timeout,
    NoConnection,
    NameNotFound,
    Tls,
    RefusedByGrant,
    Cancelled,
    HttpStatus,
    InvalidInput,
    Protocol,
    Other,
    Unsent,
}

impl ErrorKind {
    pub(crate) fn from_wire(code: u8) -> Self {
        match code {
            abi::net_error_kind::TIMEOUT => Self::Timeout,
            abi::net_error_kind::NO_CONNECTION => Self::NoConnection,
            abi::net_error_kind::NAME_NOT_FOUND => Self::NameNotFound,
            abi::net_error_kind::TLS => Self::Tls,
            abi::net_error_kind::REFUSED_BY_GRANT => Self::RefusedByGrant,
            abi::net_error_kind::CANCELLED => Self::Cancelled,
            abi::net_error_kind::HTTP_STATUS => Self::HttpStatus,
            abi::net_error_kind::INVALID_INPUT => Self::InvalidInput,
            abi::net_error_kind::PROTOCOL => Self::Protocol,
            abi::net_error_kind::UNSENT => Self::Unsent,
            _ => Self::Other,
        }
    }
}

/// Foreground HTTP upload or download progress sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// True for request body upload progress, false for response download progress.
    pub upload: bool,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
}

/// Why an HTTP request or transfer failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub(crate) kind: ErrorKind,
    pub(crate) code: &'static str,
    pub(crate) status: Option<u16>,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) message: String,
}

impl Error {
    pub(crate) fn new(kind: ErrorKind, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            code,
            status: None,
            headers: Vec::new(),
            message: message.into(),
        }
    }

    pub(crate) fn from_wire(kind_code: u8, message: String) -> Self {
        let kind = ErrorKind::from_wire(kind_code);
        Self::new(kind, "E_NETWORK", message)
    }

    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    pub fn code(&self) -> &'static str {
        self.code
    }

    pub fn status(&self) -> Option<u16> {
        self.status
    }

    pub fn headers(&self) -> &[(String, String)] {
        &self.headers
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

enum RequestBody {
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

pub struct Request {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: RequestBody,
    pub(crate) timeout: Timeout,
    progress: Option<Box<dyn FnMut(Progress)>>,
    is_json: bool,
    json_error: Option<json::Error>,
}

pub fn request(method: impl Into<String>, url: impl Into<String>) -> Request {
    Request {
        method: method.into(),
        url: url.into(),
        headers: Vec::new(),
        body: RequestBody::None,
        timeout: Timeout::Idle,
        progress: None,
        is_json: false,
        json_error: None,
    }
}

pub fn get(url: impl Into<String>) -> Request {
    request("GET", url)
}

pub fn post(url: impl Into<String>) -> Request {
    request("POST", url)
}

pub fn put(url: impl Into<String>) -> Request {
    request("PUT", url)
}

pub fn patch(url: impl Into<String>) -> Request {
    request("PATCH", url)
}

pub fn delete(url: impl Into<String>) -> Request {
    request("DELETE", url)
}

/// Complete HTTP reply returned by [`Request::send`].
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Reply {
    /// Finds the first header whose name matches without regard to ASCII case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// Decodes the reply body as JSON into `T`.
    pub fn json<T: json::Decode>(&self) -> Result<T, crate::Error> {
        json::decode(&self.body).map_err(crate::Error::from)
    }
}

/// Streaming HTTP reply returned by [`Request::open`] as soon as status and headers arrive.
///
/// Dropping a `StreamReply` before EOF cancels the underlying request.
pub struct StreamReply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    request_id: u64,
    state: Rc<RefCell<HttpStreamState>>,
    finished: bool,
}

impl StreamReply {
    /// Finds the first header whose name matches without regard to ASCII case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// Reads the next chunk of the response body, returning `Ok(None)` at EOF.
    ///
    /// A slow reader holds the host transport back without filling memory.
    pub async fn chunk(&mut self) -> Result<Option<Vec<u8>>, Error> {
        if self.finished {
            return Ok(None);
        }
        let res = poll_fn(|cx| {
            runtime::current(|rt| rt.poll_http_chunk(self.request_id, &self.state, cx))
        })
        .await;
        match &res {
            Ok(None) | Err(_) => self.finished = true,
            Ok(Some(_)) => {}
        }
        res
    }

    /// Collects all remaining body chunks into a single byte vector.
    pub async fn bytes(mut self) -> Result<Vec<u8>, Error> {
        let Some(first) = self.chunk().await? else {
            return Ok(Vec::new());
        };
        // Fast path: single-chunk replies (already complete without error in the first turn) avoid copying.
        {
            let st = self.state.borrow();
            if st.done && st.chunks.is_empty() && st.error.is_none() {
                drop(st);
                self.finished = true;
                return Ok(first);
            }
        }
        let mut out = first;
        while let Some(part) = self.chunk().await? {
            out.extend_from_slice(&part);
        }
        Ok(out)
    }

    /// Collects all remaining body chunks as UTF-8 text.
    pub async fn text(self) -> Result<String, Error> {
        let bytes = self.bytes().await?;
        String::from_utf8(bytes)
            .map_err(|e| Error::new(ErrorKind::Protocol, "E_UTF8", e.to_string()))
    }
}

impl Drop for StreamReply {
    fn drop(&mut self) {
        if !self.finished && !self.state.borrow().done {
            runtime::try_current(|rt| rt.http_cancel(self.request_id));
        }
    }
}

/// Reply returned by [`Request::save_to_file`] once a response finishes writing directly to disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileReply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub bytes_written: u64,
}

impl FileReply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// Push handle for an incremental streaming HTTP request body.
pub struct BodySender {
    state: Rc<RefCell<UploadChannelState>>,
}

/// Stream handle handed to [`Request::body_stream`].
pub struct BodyStream {
    length: Option<u64>,
    state: Rc<RefCell<UploadChannelState>>,
}

/// Creates a streaming request body of unknown length (chunked on HTTP/1.1, streamed on HTTP/2).
pub fn body_channel() -> (BodySender, BodyStream) {
    let state = Rc::new(RefCell::new(UploadChannelState::default()));
    (
        BodySender {
            state: state.clone(),
        },
        BodyStream {
            length: None,
            state,
        },
    )
}

/// Creates a streaming request body with a known `Content-Length` of `length` bytes.
pub fn body_channel_len(length: u64) -> (BodySender, BodyStream) {
    let state = Rc::new(RefCell::new(UploadChannelState::default()));
    (
        BodySender {
            state: state.clone(),
        },
        BodyStream {
            length: Some(length),
            state,
        },
    )
}

impl BodySender {
    /// Sends the next chunk of the request body, waiting for transport demand when needed.
    pub async fn send(&self, chunk: impl Into<Vec<u8>>) -> Result<(), Error> {
        runtime::Runtime::upload_send(&self.state, chunk.into()).await
    }

    /// Finishes the request body stream cleanly (EOF).
    pub fn close(self) {
        runtime::Runtime::upload_close(&self.state);
    }
}

impl Drop for BodySender {
    fn drop(&mut self) {
        runtime::Runtime::upload_close(&self.state);
    }
}

impl Request {
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn bearer(self, token: impl AsRef<str>) -> Self {
        self.header("Authorization", format!("Bearer {}", token.as_ref()))
    }

    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = RequestBody::Bytes(body.into());
        self.is_json = false;
        self.json_error = None;
        self
    }

    /// Streams the request body incrementally from `stream` (supports full-duplex streaming where
    /// the host transport allows it).
    pub fn body_stream(mut self, stream: BodyStream) -> Self {
        self.body = RequestBody::Stream {
            length: stream.length,
            state: stream.state,
        };
        self.is_json = false;
        self.json_error = None;
        self
    }

    /// Uploads the entire file at `path` directly from storage without copying bytes through the
    /// library. On the web, pass a relative OPFS path or a picked file's `blob:` URL.
    pub fn body_file(mut self, path: impl AsRef<Path>) -> Self {
        self.body = RequestBody::File {
            path: path.as_ref().to_string_lossy().into_owned(),
            start: 0,
            length: None,
        };
        self.is_json = false;
        self.json_error = None;
        self
    }

    /// Uploads `[start, start + length)` from `path` directly from storage without copying bytes
    /// through the library.
    pub fn body_file_range(mut self, path: impl AsRef<Path>, start: u64, length: u64) -> Self {
        self.body = RequestBody::File {
            path: path.as_ref().to_string_lossy().into_owned(),
            start,
            length: Some(length),
        };
        self.is_json = false;
        self.json_error = None;
        self
    }

    pub fn json<T: json::Encode + ?Sized>(mut self, value: &T) -> Self {
        match json::encode(value) {
            Ok(bytes) => {
                self.body = RequestBody::Bytes(bytes);
                self.is_json = true;
                self.json_error = None;
            }
            Err(err) => {
                self.body = RequestBody::None;
                self.is_json = false;
                self.json_error = Some(err);
            }
        }
        self
    }

    /// Registers a foreground upload/download progress callback for `send`, `open`, or `save_to_file`.
    pub fn on_progress(mut self, callback: impl FnMut(Progress) + 'static) -> Self {
        self.progress = Some(Box::new(callback));
        self
    }

    fn prepare(
        mut self,
    ) -> Result<
        (
            String,
            String,
            Vec<(String, String)>,
            OpenBody,
            Timeout,
            Option<Box<dyn FnMut(Progress)>>,
        ),
        Error,
    > {
        if let Some(err) = self.json_error {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "E_JSON",
                err.to_string(),
            ));
        }
        if self.is_json
            && !self
                .headers
                .iter()
                .any(|(key, _)| key.eq_ignore_ascii_case("content-type"))
        {
            self.headers
                .push(("Content-Type".into(), "application/json".into()));
        }
        let body = match self.body {
            RequestBody::None => OpenBody::None,
            RequestBody::Bytes(b) => OpenBody::Bytes(b),
            RequestBody::Stream { length, state } => OpenBody::Stream { length, state },
            RequestBody::File {
                path,
                start,
                length,
            } => OpenBody::File {
                path,
                start,
                length,
            },
        };
        Ok((
            self.method,
            self.url,
            self.headers,
            body,
            self.timeout,
            self.progress,
        ))
    }

    /// Sends the request and returns a [`StreamReply`] as soon as status and headers arrive.
    pub async fn open(self) -> Result<StreamReply, Error> {
        let (method, url, headers, body, timeout, progress) = self.prepare()?;
        let (request_id, state) = runtime::current(|rt| {
            rt.http_open(
                method,
                url,
                headers,
                body,
                OpenResponse::Stream,
                timeout,
                progress,
            )
        });
        struct CancelGuard(Option<u64>);
        impl Drop for CancelGuard {
            fn drop(&mut self) {
                if let Some(id) = self.0.take() {
                    runtime::try_current(|rt| rt.http_cancel(id));
                }
            }
        }
        let mut guard = CancelGuard(Some(request_id));
        let (status, reply_headers) = poll_fn(|cx| {
            let mut st = state.borrow_mut();
            if let Some(head) = st.head.take() {
                Poll::Ready(head)
            } else {
                st.head_waker = Some(cx.waker().clone());
                Poll::Pending
            }
        })
        .await?;
        guard.0 = None;
        Ok(StreamReply {
            status,
            headers: reply_headers,
            request_id,
            state,
            finished: false,
        })
    }

    /// Sends the request and collects the entire reply using the same streaming path as [`Self::open`].
    pub async fn send(self) -> Result<Reply, Error> {
        let reply = self.open().await?;
        let status = reply.status;
        let headers = reply.headers.clone();
        let body = reply.bytes().await?;
        Ok(Reply {
            status,
            headers,
            body,
        })
    }

    /// Sends the request and writes a 2xx response body straight into a staged file published at
    /// `path` on completion, without passing body bytes through the library.
    pub async fn save_to_file(self, path: impl AsRef<Path>) -> Result<FileReply, Error> {
        let (method, url, headers, body, timeout, progress) = self.prepare()?;
        let dest = OpenResponse::File {
            path: path.as_ref().to_string_lossy().into_owned(),
        };
        let (request_id, state) = runtime::current(|rt| {
            rt.http_open(method, url, headers, body, dest, timeout, progress)
        });
        struct CancelGuard(Option<u64>);
        impl Drop for CancelGuard {
            fn drop(&mut self) {
                if let Some(id) = self.0.take() {
                    runtime::try_current(|rt| rt.http_cancel(id));
                }
            }
        }
        let mut guard = CancelGuard(Some(request_id));
        let (status, reply_headers) = poll_fn(|cx| {
            let mut st = state.borrow_mut();
            if let Some(head) = st.head.take() {
                Poll::Ready(head)
            } else {
                st.head_waker = Some(cx.waker().clone());
                Poll::Pending
            }
        })
        .await?;
        let bytes_written = poll_fn(|cx| {
            let mut st = state.borrow_mut();
            if let Some(written) = st.file_done {
                Poll::Ready(Ok(written))
            } else if let Some(err) = st.error.take() {
                Poll::Ready(Err(err))
            } else if st.done {
                Poll::Ready(Err(Error::new(
                    ErrorKind::Protocol,
                    "E_PROTOCOL",
                    "file download ended without completion status",
                )))
            } else {
                st.file_waker = Some(cx.waker().clone());
                Poll::Pending
            }
        })
        .await?;
        guard.0 = None;
        Ok(FileReply {
            status,
            headers: reply_headers,
            bytes_written,
        })
    }
}

/// Direction of a background HTTP transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferDirection {
    Download,
    Upload,
}

/// Current state of a persisted background HTTP transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferState {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}

/// Snapshot of one background HTTP transfer surviving suspension and relaunch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferInfo {
    pub id: String,
    pub direction: TransferDirection,
    pub url: String,
    pub file_path: String,
    pub state: TransferState,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    pub status: Option<u16>,
    pub error: Option<String>,
    pub response_headers: Vec<(String, String)>,
    pub response_body: Option<Vec<u8>>,
}

impl TransferInfo {
    pub fn response_header(&self, name: &str) -> Option<&str> {
        self.response_headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Live progress or completion event delivered for a background HTTP transfer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransferEvent {
    Progress {
        id: String,
        bytes_done: u64,
        bytes_total: Option<u64>,
    },
    Completed {
        id: String,
        status: u16,
        bytes_done: u64,
        response_headers: Vec<(String, String)>,
        response_body: Option<Vec<u8>>,
    },
    Failed {
        id: String,
        error: String,
    },
    Cancelled {
        id: String,
    },
}

impl TransferEvent {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_wire(
        id: String,
        kind: u8,
        bytes_done: u64,
        bytes_total: Option<u64>,
        status: Option<u16>,
        error: Option<String>,
        response_headers: Vec<(String, String)>,
        response_body: Option<Vec<u8>>,
    ) -> Option<Self> {
        match kind {
            abi::transfer_event::PROGRESS => Some(Self::Progress {
                id,
                bytes_done,
                bytes_total,
            }),
            abi::transfer_event::COMPLETED => Some(Self::Completed {
                id,
                status: status.unwrap_or(200),
                bytes_done,
                response_headers,
                response_body,
            }),
            abi::transfer_event::FAILED => Some(Self::Failed {
                id,
                error: error.unwrap_or_default(),
            }),
            abi::transfer_event::CANCELLED => Some(Self::Cancelled { id }),
            _ => None,
        }
    }
}

/// Builder for starting a background HTTP download or upload that survives suspension.
pub struct TransferBuilder {
    action: u8,
    id: String,
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    file_path: String,
    user_initiated: Option<(String, Option<String>)>,
}

/// Starts building a background file download (`GET` by default) to `file_path`.
pub fn background_download(url: impl Into<String>, file_path: impl AsRef<Path>) -> TransferBuilder {
    TransferBuilder {
        action: abi::transfer_action::START_DOWNLOAD,
        id: String::new(),
        method: "GET".into(),
        url: url.into(),
        headers: Vec::new(),
        file_path: file_path.as_ref().to_string_lossy().into_owned(),
        user_initiated: None,
    }
}

/// Starts building a background file upload (`PUT` by default) from `file_path`.
pub fn background_upload(url: impl Into<String>, file_path: impl AsRef<Path>) -> TransferBuilder {
    TransferBuilder {
        action: abi::transfer_action::START_UPLOAD,
        id: String::new(),
        method: "PUT".into(),
        url: url.into(),
        headers: Vec::new(),
        file_path: file_path.as_ref().to_string_lossy().into_owned(),
        user_initiated: None,
    }
}

impl TransferBuilder {
    /// Sets a stable caller-chosen transfer identifier to find it again on a later launch.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = id.into();
        self
    }

    pub fn method(mut self, method: impl Into<String>) -> Self {
        self.method = method.into();
        self
    }

    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn bearer(self, token: impl AsRef<str>) -> Self {
        self.header("Authorization", format!("Bearer {}", token.as_ref()))
    }

    /// Requests a user-initiated data transfer job with a progress notification on Android API 34+
    /// (ignored where the host OS schedules background transfers without a notification).
    pub fn user_initiated(mut self, title: impl Into<String>) -> Self {
        self.user_initiated = Some((title.into(), None));
        self
    }

    /// Like [`Self::user_initiated`], with an optional notification body text.
    pub fn user_initiated_with(
        mut self,
        title: impl Into<String>,
        body: impl Into<String>,
    ) -> Self {
        self.user_initiated = Some((title.into(), Some(body.into())));
        self
    }

    /// Starts the transfer with the host daemon. On the web, an upload waits for the
    /// reply and keeps its record in the page session. Background downloads need a native host.
    pub async fn start(self) -> Result<TransferInfo, Error> {
        let headers = self
            .headers
            .into_iter()
            .map(|(k, v)| Value::List(vec![Value::Text(k), Value::Text(v)]))
            .collect();
        let notif = match self.user_initiated {
            Some((title, body)) => Value::Option(Some(Box::new(Value::List(vec![
                Value::Text(title),
                Value::Option(body.map(|b| Box::new(Value::Text(b)))),
            ])))),
            None => Value::Option(None),
        };
        let extra = Value::List(vec![
            Value::Text(self.method),
            Value::Text(self.url),
            Value::List(headers),
            Value::Text(self.file_path),
            notif,
        ]);
        let val = runtime::current(|rt| rt.transfer_op(self.action, self.id, extra))
            .await
            .map_err(map_transfer_err)?;
        decode_transfer_info(val)
    }
}

fn map_transfer_err(e: crate::Error) -> Error {
    let (kind, code) = match e.code.as_str() {
        "E_ALREADY_RUNNING" => (ErrorKind::InvalidInput, "E_ALREADY_RUNNING"),
        "E_UNSUPPORTED" => (ErrorKind::Other, "E_UNSUPPORTED"),
        "E_NETWORK" => (ErrorKind::NoConnection, "E_NETWORK"),
        "E_DENIED" => (ErrorKind::RefusedByGrant, "E_DENIED"),
        "E_INVALID" => (ErrorKind::InvalidInput, "E_INVALID"),
        "E_CANCELLED" => (ErrorKind::Cancelled, "E_CANCELLED"),
        "E_TIMEOUT" => (ErrorKind::Timeout, "E_TIMEOUT"),
        _ => (ErrorKind::Other, "E_TRANSFER"),
    };
    Error::new(kind, code, e.message)
}

/// Lists active and recently finished background transfers persisted by this app across launches.
pub async fn background_transfers() -> Result<Vec<TransferInfo>, Error> {
    let val = runtime::current(|rt| {
        rt.transfer_op(abi::transfer_action::LIST, String::new(), Value::Unit)
    })
    .await
    .map_err(map_transfer_err)?;
    let Value::List(rows) = val else {
        return Err(Error::new(
            ErrorKind::Protocol,
            "E_PROTOCOL",
            "invalid background transfer list reply",
        ));
    };
    rows.into_iter().map(decode_transfer_info).collect()
}

/// Queries the current status of one background transfer by `id`.
pub async fn background_transfer(id: &str) -> Result<Option<TransferInfo>, Error> {
    let val = runtime::current(|rt| {
        rt.transfer_op(abi::transfer_action::STATUS, id.to_owned(), Value::Unit)
    })
    .await
    .map_err(map_transfer_err)?;
    match val {
        Value::Option(None) => Ok(None),
        Value::Option(Some(inner)) => Ok(Some(decode_transfer_info(*inner)?)),
        _ => Err(Error::new(
            ErrorKind::Protocol,
            "E_PROTOCOL",
            "invalid background transfer status reply",
        )),
    }
}

/// Cancels an active background transfer by `id`.
pub async fn cancel_background_transfer(id: &str) -> Result<bool, Error> {
    let val = runtime::current(|rt| {
        rt.transfer_op(abi::transfer_action::CANCEL, id.to_owned(), Value::Unit)
    })
    .await
    .map_err(map_transfer_err)?;
    match val {
        Value::Bool(b) => Ok(b),
        _ => Err(Error::new(
            ErrorKind::Protocol,
            "E_PROTOCOL",
            "invalid background transfer cancel reply",
        )),
    }
}

/// Removes a finished background transfer record and its persisted upload reply by `id`.
/// Returns `false` if no finished record with `id` exists.
pub async fn forget_background_transfer(id: &str) -> Result<bool, Error> {
    let val = runtime::current(|rt| {
        rt.transfer_op(abi::transfer_action::FORGET, id.to_owned(), Value::Unit)
    })
    .await
    .map_err(map_transfer_err)?;
    match val {
        Value::Bool(b) => Ok(b),
        _ => Err(Error::new(
            ErrorKind::Protocol,
            "E_PROTOCOL",
            "invalid background transfer forget reply",
        )),
    }
}

/// Stream of live background transfer progress and completion events.
pub struct TransferEvents {
    sub_id: u64,
}

/// Subscribes to progress and completion events for background HTTP transfers.
pub fn transfer_events() -> TransferEvents {
    let sub_id = runtime::current(|rt| rt.subscribe_transfer());
    TransferEvents { sub_id }
}

impl TransferEvents {
    pub async fn next(&mut self) -> Option<TransferEvent> {
        let sub_id = self.sub_id;
        poll_fn(|cx| runtime::current(|rt| rt.poll_transfer_event(sub_id, cx))).await
    }
}

impl Drop for TransferEvents {
    fn drop(&mut self) {
        let sub_id = self.sub_id;
        runtime::try_current(|rt| rt.unsubscribe_transfer(sub_id));
    }
}

pub(crate) fn decode_b64(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for b in input.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1u32 << bits) - 1;
        }
    }
    Some(out)
}

fn decode_transfer_info(val: Value) -> Result<TransferInfo, Error> {
    let bad = || {
        Error::new(
            ErrorKind::Protocol,
            "E_PROTOCOL",
            "invalid background transfer info",
        )
    };
    let Value::List(mut items) = val else {
        return Err(bad());
    };
    if items.len() != 11 {
        return Err(bad());
    }
    let response_body = match items.pop() {
        Some(Value::Option(Some(v))) => {
            let b64 = v.text().ok_or_else(bad)?;
            Some(decode_b64(b64).ok_or_else(bad)?)
        }
        Some(Value::Option(None)) => None,
        _ => return Err(bad()),
    };
    let response_headers = match items.pop() {
        Some(Value::List(raw)) => {
            let mut hdrs = Vec::with_capacity(raw.len());
            for pair in raw {
                let Value::List(mut pair) = pair else {
                    return Err(bad());
                };
                if pair.len() != 2 {
                    return Err(bad());
                }
                let Value::Text(v) = pair.pop().ok_or_else(bad)? else {
                    return Err(bad());
                };
                let Value::Text(k) = pair.pop().ok_or_else(bad)? else {
                    return Err(bad());
                };
                hdrs.push((k, v));
            }
            hdrs
        }
        _ => return Err(bad()),
    };
    let error = match items.pop() {
        Some(Value::Option(Some(v))) => Some(v.text().ok_or_else(bad)?.to_owned()),
        Some(Value::Option(None)) => None,
        _ => return Err(bad()),
    };
    let status = match items.pop() {
        Some(Value::Option(Some(v))) => {
            Some(u16::try_from(v.whole().ok_or_else(bad)?).map_err(|_| bad())?)
        }
        Some(Value::Option(None)) => None,
        _ => return Err(bad()),
    };
    let bytes_total = match items.pop() {
        Some(Value::Option(Some(v))) => Some(v.whole().ok_or_else(bad)?),
        Some(Value::Option(None)) => None,
        _ => return Err(bad()),
    };
    let bytes_done = items.pop().and_then(|v| v.whole()).ok_or_else(bad)?;
    let state = match items
        .pop()
        .and_then(|v| v.text().map(str::to_owned))
        .as_deref()
    {
        Some("queued") => TransferState::Queued,
        Some("running") => TransferState::Running,
        Some("completed") => TransferState::Completed,
        Some("failed") => TransferState::Failed,
        Some("cancelled") => TransferState::Cancelled,
        _ => return Err(bad()),
    };
    let file_path = items
        .pop()
        .and_then(|v| v.text().map(str::to_owned))
        .ok_or_else(bad)?;
    let url = items
        .pop()
        .and_then(|v| v.text().map(str::to_owned))
        .ok_or_else(bad)?;
    let direction = match items
        .pop()
        .and_then(|v| v.text().map(str::to_owned))
        .as_deref()
    {
        Some("download") => TransferDirection::Download,
        Some("upload") => TransferDirection::Upload,
        _ => return Err(bad()),
    };
    let id = items
        .pop()
        .and_then(|v| v.text().map(str::to_owned))
        .ok_or_else(bad)?;
    Ok(TransferInfo {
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
    })
}

#[cfg(test)]
mod tests {
    use super::{post, Reply, RequestBody};

    #[test]
    fn unsent_uses_the_additive_network_error_tag() {
        assert_eq!(super::abi::net_error_kind::UNSENT, 10);
        assert_eq!(super::ErrorKind::from_wire(10), super::ErrorKind::Unsent);
    }

    #[test]
    fn header_lookup_ignores_case_and_keeps_first() {
        let reply = Reply {
            status: 200,
            headers: vec![
                ("Content-Type".into(), "text/plain".into()),
                ("ETag".into(), "\"first\"".into()),
                ("etag".into(), "\"second\"".into()),
            ],
            body: b"\"ok\"".to_vec(),
        };
        assert_eq!(reply.header("content-type"), Some("text/plain"));
        assert_eq!(reply.header("ETAG"), Some("\"first\""));
        assert_eq!(reply.header("Location"), None);
        assert_eq!(reply.json::<String>().unwrap(), "ok");
    }

    #[test]
    fn bearer_and_json_builders_set_headers_and_body() {
        let req = post("https://notes.example/notes")
            .bearer("tok")
            .json(&"hello");
        assert_eq!(
            req.headers,
            vec![("Authorization".into(), "Bearer tok".into())]
        );
        match &req.body {
            RequestBody::Bytes(b) => assert_eq!(b.as_slice(), b"\"hello\""),
            _ => panic!("expected bytes body"),
        }
        assert!(req.is_json && req.json_error.is_none());

        let bad = post("https://notes.example/notes").json(&f64::NAN);
        assert!(bad.json_error.is_some());
    }
}
