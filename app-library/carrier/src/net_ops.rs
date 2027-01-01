//! Carrier wire types and encoding/decoding for streaming HTTP, background HTTP transfers,
//! and library-owned WebSockets (LLP 1279 step 5b, P15).

use crate::{Table, Timeout};
use exact_library_abi::{event, http_body_kind, http_response_kind, work};
use exact_plan::Value;
use std::rc::Rc;

/// Request body source carried by `EXACT_HTTP_OPEN`.
#[derive(Clone)]
pub enum HttpBodySpec {
    None,
    Bytes(Table),
    Stream {
        length: Option<u64>,
    },
    File {
        path: String,
        start: u64,
        length: Option<u64>,
    },
}

/// Response destination carried by `EXACT_HTTP_OPEN`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HttpResponseSpec {
    Stream,
    File { path: String },
}

/// Decoded `EXACT_HTTP_OPEN` work record.
#[derive(Clone)]
pub struct HttpOpenRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: HttpBodySpec,
    pub response: HttpResponseSpec,
    pub timeout: Timeout,
    pub report_progress: bool,
}

impl HttpOpenRequest {
    pub fn writes(&self) -> bool {
        is_write_http(&self.method, &self.headers)
    }
}

/// True when an HTTP request must be treated as a write: either `method` is not `GET`/`HEAD`,
/// or a method-override header asks for a method other than `GET`/`HEAD`.
pub fn is_write_http(method: &str, headers: &[(String, String)]) -> bool {
    if !method.eq_ignore_ascii_case("GET") && !method.eq_ignore_ascii_case("HEAD") {
        return true;
    }
    headers.iter().any(|(name, value)| {
        (name.eq_ignore_ascii_case("x-http-method")
            || name.eq_ignore_ascii_case("x-http-method-override")
            || name.eq_ignore_ascii_case("x-method-override"))
            && value.split(',').any(|part| {
                let tok = part.trim();
                !tok.is_empty()
                    && !tok.eq_ignore_ascii_case("GET")
                    && !tok.eq_ignore_ascii_case("HEAD")
            })
    })
}

/// Host event delivered for an in-flight `EXACT_HTTP_OPEN` request.
#[derive(Clone)]
pub enum HttpStreamEvent {
    Head {
        status: u16,
        headers: Vec<(String, String)>,
    },
    Chunk {
        bytes: Option<Table>,
        done: bool,
    },
    BodyWant {
        max_bytes: usize,
    },
    Progress {
        upload: bool,
        bytes_done: u64,
        bytes_total: Option<u64>,
    },
    FileDone {
        bytes_written: u64,
    },
    Failed {
        kind: u8,
        reason: String,
    },
}

impl HttpStreamEvent {
    pub(crate) fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Chunk { done: true, .. } | Self::FileDone { .. } | Self::Failed { .. }
        )
    }
}

/// Decoded `EXACT_TRANSFER` work record.
#[derive(Clone)]
pub struct TransferRequest {
    pub action: u8,
    pub transfer_id: String,
    /// Encoded `exact_plan::Value` bytes (sendable across threads).
    pub extra: Vec<u8>,
}

/// Reply payload for `EXACT_TRANSFER_RESULT`.
#[derive(Clone)]
pub struct TransferReply {
    /// Encoded `exact_plan::Value` bytes (sendable across threads).
    pub value: Vec<u8>,
}

/// Host progress/completion event for a background transfer (`EXACT_TRANSFER_EVENT`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferEventWire {
    pub transfer_id: String,
    pub kind: u8,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    pub status: Option<u16>,
    pub error: Option<String>,
    pub response_headers: Vec<(String, String)>,
    pub response_body_b64: Option<String>,
}

/// Decoded `EXACT_WS_CONNECT` work record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WsConnectRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub protocols: Vec<String>,
}

/// Host event delivered for a library-owned WebSocket.
#[derive(Clone)]
pub enum WsEventWire {
    Opened {
        protocol: String,
        headers: Vec<(String, String)>,
    },
    Messages(Vec<(u8, Option<Table>)>),
    Message {
        kind: u8,
        payload: Option<Table>,
    },
    Sent {
        seq: u64,
        ok: bool,
        reason: String,
    },
    Closed {
        code: u16,
        reason: String,
        clean: bool,
    },
    Failed {
        kind: u8,
        reason: String,
        status: Option<u16>,
        headers: Vec<(String, String)>,
    },
}

impl WsEventWire {
    pub(crate) fn is_terminal(&self) -> bool {
        matches!(self, Self::Closed { .. } | Self::Failed { .. })
    }
}

pub(crate) enum NetWork {
    HttpOpen {
        call: u64,
        request: u64,
        req: HttpOpenRequest,
    },
    HttpRead {
        request: u64,
    },
    HttpBodyChunk {
        request: u64,
        bytes: Option<Table>,
        eof: bool,
    },
    HttpCancel {
        request: u64,
    },
    Transfer {
        call: u64,
        request: u64,
        req: TransferRequest,
    },
    WsConnect {
        call: u64,
        socket: u64,
        req: WsConnectRequest,
    },
    WsSend {
        socket: u64,
        seq: u64,
        kind: u8,
        payload: Option<Table>,
    },
    WsRead {
        socket: u64,
        credits: Option<u32>,
    },
    WsClose {
        socket: u64,
        code: u16,
        reason: String,
    },
}

fn whole(value: &Value) -> Option<u64> {
    match value {
        Value::Number(n) if *n >= 0.0 && *n < 9e15 && n.fract() == 0.0 => Some(*n as u64),
        _ => None,
    }
}

fn opt_whole(value: &Value) -> Option<Option<u64>> {
    match value {
        Value::Option(None) => Some(None),
        Value::Option(Some(inner)) => Some(Some(whole(inner)?)),
        _ => None,
    }
}

fn opt_view(value: &Value, views: &[Table]) -> Option<Option<Table>> {
    match value {
        Value::Option(None) => Some(None),
        Value::Option(Some(at)) => {
            let idx = usize::try_from(whole(at)?).ok()?;
            Some(Some(views.get(idx)?.clone()))
        }
        _ => None,
    }
}

fn headers_of(value: &Value) -> Option<Vec<(String, String)>> {
    let Value::List(pairs) = value else {
        return None;
    };
    pairs
        .iter()
        .map(|entry| match entry {
            Value::List(fields) => match &fields[..] {
                [name, val] => Some((name.as_str()?.to_owned(), val.as_str()?.to_owned())),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn strings_of(value: &Value) -> Option<Vec<String>> {
    let Value::List(items) = value else {
        return None;
    };
    items
        .iter()
        .map(|v| v.as_str().map(str::to_owned))
        .collect()
}

fn decode_body_spec(value: &Value, views: &[Table]) -> Option<HttpBodySpec> {
    let Value::List(items) = value else {
        return None;
    };
    let [kind, rest @ ..] = &items[..] else {
        return None;
    };
    match (u8::try_from(whole(kind)?).ok()?, rest) {
        (http_body_kind::NONE, []) => Some(HttpBodySpec::None),
        (http_body_kind::BYTES, [place]) => {
            let idx = usize::try_from(whole(place)?).ok()?;
            Some(HttpBodySpec::Bytes(views.get(idx)?.clone()))
        }
        (http_body_kind::STREAM, [length]) => Some(HttpBodySpec::Stream {
            length: opt_whole(length)?,
        }),
        (http_body_kind::FILE, [path, start, length]) => Some(HttpBodySpec::File {
            path: path.as_str()?.to_owned(),
            start: whole(start)?,
            length: opt_whole(length)?,
        }),
        _ => None,
    }
}

fn decode_response_spec(value: &Value) -> Option<HttpResponseSpec> {
    let Value::List(items) = value else {
        return None;
    };
    let [kind, rest @ ..] = &items[..] else {
        return None;
    };
    match (u8::try_from(whole(kind)?).ok()?, rest) {
        (http_response_kind::STREAM, []) => Some(HttpResponseSpec::Stream),
        (http_response_kind::FILE, [path]) => Some(HttpResponseSpec::File {
            path: path.as_str()?.to_owned(),
        }),
        _ => None,
    }
}

fn decode_timeout(value: &Value) -> Option<Timeout> {
    match value {
        Value::Option(None) => Some(Timeout::Idle),
        Value::Option(Some(ms)) => match whole(ms)? {
            0 => Some(Timeout::None),
            ms => Some(Timeout::LimitMs(ms)),
        },
        _ => None,
    }
}

pub(crate) fn decode_net_work(kind: u8, fields: &[Value], views: &[Table]) -> Option<NetWork> {
    let text = |v: &Value| v.as_str().map(str::to_owned);
    Some(match (kind, fields) {
        (
            work::HTTP_OPEN,
            [call, request, method, url, headers, body_spec, response_spec, timeout, Value::Bool(report_progress)],
        ) => NetWork::HttpOpen {
            call: whole(call)?,
            request: whole(request)?,
            req: HttpOpenRequest {
                method: text(method)?,
                url: text(url)?,
                headers: headers_of(headers)?,
                body: decode_body_spec(body_spec, views)?,
                response: decode_response_spec(response_spec)?,
                timeout: decode_timeout(timeout)?,
                report_progress: *report_progress,
            },
        },
        (work::HTTP_READ, [request]) => NetWork::HttpRead {
            request: whole(request)?,
        },
        (work::HTTP_BODY_CHUNK, [request, chunk, Value::Bool(eof)]) => NetWork::HttpBodyChunk {
            request: whole(request)?,
            bytes: opt_view(chunk, views)?,
            eof: *eof,
        },
        (work::HTTP_CANCEL, [request]) => NetWork::HttpCancel {
            request: whole(request)?,
        },
        (work::TRANSFER, [call, request, action, transfer_id, extra]) => NetWork::Transfer {
            call: whole(call)?,
            request: whole(request)?,
            req: TransferRequest {
                action: u8::try_from(whole(action)?).ok()?,
                transfer_id: text(transfer_id)?,
                extra: extra.to_bytes(),
            },
        },
        (work::WS_CONNECT, [call, socket, url, headers, protocols]) => NetWork::WsConnect {
            call: whole(call)?,
            socket: whole(socket)?,
            req: WsConnectRequest {
                url: text(url)?,
                headers: headers_of(headers)?,
                protocols: strings_of(protocols)?,
            },
        },
        (work::WS_SEND, [socket, seq, msg_kind, payload]) => NetWork::WsSend {
            socket: whole(socket)?,
            seq: whole(seq)?,
            kind: u8::try_from(whole(msg_kind)?).ok()?,
            payload: opt_view(payload, views)?,
        },
        (work::WS_READ, [socket]) => NetWork::WsRead {
            socket: whole(socket)?,
            credits: None,
        },
        (work::WS_READ, [socket, credits]) => NetWork::WsRead {
            socket: whole(socket)?,
            credits: Some(u32::try_from(whole(credits)?).ok()?),
        },
        (work::WS_CLOSE, [socket, code, reason]) => NetWork::WsClose {
            socket: whole(socket)?,
            code: u16::try_from(whole(code)?).ok()?,
            reason: text(reason)?,
        },
        _ => return None,
    })
}

pub(crate) fn encode_http_stream_event(request: u64, ev: HttpStreamEvent) -> Vec<u8> {
    match ev {
        HttpStreamEvent::Head { status, headers } => {
            let hdrs = headers
                .into_iter()
                .map(|(k, v)| Value::list(vec![Value::str(&k), Value::str(&v)]))
                .collect();
            Value::list(vec![
                Value::Number(f64::from(event::HTTP_HEAD)),
                Value::Number(request as f64),
                Value::Number(f64::from(status)),
                Value::list(hdrs),
            ])
            .to_bytes()
        }
        HttpStreamEvent::Chunk { .. } => unreachable!("encoded directly in the batch"),
        HttpStreamEvent::BodyWant { max_bytes } => Value::list(vec![
            Value::Number(f64::from(event::HTTP_BODY_WANT)),
            Value::Number(request as f64),
            Value::Number(max_bytes as f64),
        ])
        .to_bytes(),
        HttpStreamEvent::Progress {
            upload,
            bytes_done,
            bytes_total,
        } => {
            let total = match bytes_total {
                Some(n) => Value::Option(Some(Rc::new(Value::Number(n as f64)))),
                None => Value::Option(None),
            };
            Value::list(vec![
                Value::Number(f64::from(event::HTTP_PROGRESS)),
                Value::Number(request as f64),
                Value::Number(if upload { 0.0 } else { 1.0 }),
                Value::Number(bytes_done as f64),
                total,
            ])
            .to_bytes()
        }
        HttpStreamEvent::FileDone { bytes_written } => Value::list(vec![
            Value::Number(f64::from(event::HTTP_FILE_DONE)),
            Value::Number(request as f64),
            Value::Number(bytes_written as f64),
        ])
        .to_bytes(),
        HttpStreamEvent::Failed { kind, reason } => Value::list(vec![
            Value::Number(f64::from(event::HTTP_FAILED)),
            Value::Number(request as f64),
            Value::Number(f64::from(kind)),
            Value::str(&reason),
        ])
        .to_bytes(),
    }
}

pub(crate) fn encode_transfer_event(ev: TransferEventWire) -> Vec<u8> {
    let opt_num = |v: Option<u64>| match v {
        Some(n) => Value::Option(Some(Rc::new(Value::Number(n as f64)))),
        None => Value::Option(None),
    };
    let opt_str = |v: Option<String>| match v {
        Some(s) => Value::Option(Some(Rc::new(Value::str(&s)))),
        None => Value::Option(None),
    };
    let hdrs = ev
        .response_headers
        .into_iter()
        .map(|(k, v)| Value::list(vec![Value::str(&k), Value::str(&v)]))
        .collect();
    Value::list(vec![
        Value::Number(f64::from(event::TRANSFER_EVENT)),
        Value::str(&ev.transfer_id),
        Value::Number(f64::from(ev.kind)),
        Value::Number(ev.bytes_done as f64),
        opt_num(ev.bytes_total),
        opt_num(ev.status.map(u64::from)),
        opt_str(ev.error),
        Value::list(hdrs),
        opt_str(ev.response_body_b64),
    ])
    .to_bytes()
}

pub(crate) fn encode_ws_event(socket: u64, ev: WsEventWire) -> Vec<u8> {
    match ev {
        WsEventWire::Opened { protocol, headers } => {
            let hdrs = headers
                .into_iter()
                .map(|(k, v)| Value::list(vec![Value::str(&k), Value::str(&v)]))
                .collect();
            Value::list(vec![
                Value::Number(f64::from(event::WS_OPENED)),
                Value::Number(socket as f64),
                Value::str(&protocol),
                Value::list(hdrs),
            ])
            .to_bytes()
        }
        WsEventWire::Message { .. } | WsEventWire::Messages(_) => {
            unreachable!("encoded directly in the batch")
        }
        WsEventWire::Sent { seq, ok, reason } => Value::list(vec![
            Value::Number(f64::from(event::WS_SENT)),
            Value::Number(socket as f64),
            Value::Number(seq as f64),
            Value::Bool(ok),
            Value::str(&reason),
        ])
        .to_bytes(),
        WsEventWire::Closed {
            code,
            reason,
            clean,
        } => Value::list(vec![
            Value::Number(f64::from(event::WS_CLOSED)),
            Value::Number(socket as f64),
            Value::Number(f64::from(code)),
            Value::str(&reason),
            Value::Bool(clean),
        ])
        .to_bytes(),
        WsEventWire::Failed {
            kind,
            reason,
            status,
            headers,
        } => {
            let st = match status {
                Some(s) => Value::Option(Some(Rc::new(Value::Number(f64::from(s))))),
                None => Value::Option(None),
            };
            let hdrs = headers
                .into_iter()
                .map(|(k, v)| Value::list(vec![Value::str(&k), Value::str(&v)]))
                .collect();
            Value::list(vec![
                Value::Number(f64::from(event::WS_FAILED)),
                Value::Number(socket as f64),
                Value::Number(f64::from(kind)),
                Value::str(&reason),
                st,
                Value::list(hdrs),
            ])
            .to_bytes()
        }
    }
}
