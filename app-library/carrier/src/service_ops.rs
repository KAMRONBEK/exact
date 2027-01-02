//! Carrier wire types and encoding/decoding for Step 5a host services (timers, app life,
//! secrets & hardware keys, app folders/picked/watch/private files, and background work)
//! (LLP 1279, LLP 1279.000 D3, P15).

use crate::{
    net_ops::{
        HttpOpenRequest, HttpStreamEvent, TransferReply, TransferRequest, WsConnectRequest,
        WsEventWire,
    },
    Replies, Table, Token,
};
use exact_library_abi::{self as abi, event, pkg_event, work};
use exact_plan::Value;
use std::{
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

/// Wall clock, monotonic clock, and 256 bits of per-turn entropy delivered in `EXACT_CLOCK`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockSample {
    pub wall_secs: u64,
    pub wall_nanos: u32,
    pub mono_secs: u64,
    pub mono_nanos: u32,
    pub entropy: [u32; 8],
}

/// Lifecycle notification pushed from the host to open libraries (`EXACT_LIFE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LifeEvent {
    pub kind: u8,
    pub task_id: u64,
}

/// Successful reply to `EXACT_LIFE_BEGIN_TASK`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LifeTaskReply {
    pub task_id: u64,
    pub remaining_ms: Option<u64>,
}

/// Structured failure returned for any service request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceError {
    pub code: String,
    pub message: String,
}

impl ServiceError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::new("E_UNSUPPORTED", message)
    }
}

/// Decoded store/key options carried in `EXACT_SECRET`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecretOptionsWire {
    pub accessible: u8,
    pub unlock: u8,
    pub prompt: Option<String>,
    pub access_group: Option<String>,
    pub require_hardware: bool,
}

/// Decoded `EXACT_SECRET` work record.
#[derive(Clone)]
pub struct SecretRequest {
    pub action: u8,
    pub key: String,
    pub data: Option<Table>,
    pub options: SecretOptionsWire,
}

/// Reply payload for `EXACT_SECRET_RESULT`.
#[derive(Clone)]
pub struct SecretReply {
    pub data: Option<Table>,
    /// Encoded `exact_plan::Value` bytes (sendable across threads).
    pub meta: Vec<u8>,
}

/// Decoded `EXACT_FILE` work record.
#[derive(Clone)]
pub struct FileRequest {
    pub action: u8,
    pub arg: String,
    pub data: Option<Table>,
    /// Encoded `exact_plan::Value` bytes (sendable across threads).
    pub extra: Vec<u8>,
}

/// Reply payload for `EXACT_FILE_RESULT`.
#[derive(Clone)]
pub struct FileReply {
    pub data: Option<Table>,
    /// Encoded `exact_plan::Value` bytes (sendable across threads).
    pub meta: Vec<u8>,
}

/// File change notification delivered in `EXACT_FILE_CHANGED`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChangeEvent {
    pub watch_id: u64,
    pub kind: u8,
    pub path: String,
}

/// Decoded `EXACT_BG` work record.
#[derive(Clone)]
pub struct BgRequest {
    pub action: u8,
    pub task_id: String,
    /// Encoded `exact_plan::Value` bytes (sendable across threads).
    pub extra: Vec<u8>,
}

/// Reply payload for `EXACT_BG_RESULT`.
#[derive(Clone)]
pub struct BgReply {
    /// Encoded `exact_plan::Value` bytes (sendable across threads).
    pub value: Vec<u8>,
}

/// Decoded `EXACT_PACKAGE_CALL` work record.
#[derive(Clone)]
pub struct PackageCallRequest {
    pub package: String,
    pub operation: String,
    /// Encoded `exact_plan::Value` bytes (typically a list of 0 or 1 options record).
    pub args: Vec<u8>,
    /// Sidecar byte arrays referenced by `"@0"`, `"@1"`, ... placeholders in `args`.
    pub views: Vec<Table>,
}

/// Reply payload for `EXACT_PACKAGE_RESULT`.
#[derive(Clone)]
pub struct PackageReply {
    /// Encoded `exact_plan::Value` bytes.
    pub value: Vec<u8>,
    /// Optional sidecar byte arrays referenced by `"@0"`, `"@1"`, ... in `value`.
    pub views: Vec<Table>,
}

/// Decoded `EXACT_PACKAGE_SUBSCRIBE` work record.
#[derive(Clone)]
pub struct PackageSubscribeRequest {
    pub package: String,
    pub event: String,
    pub args: Vec<u8>,
    pub views: Vec<Table>,
}

/// Package event or stream notification delivered in `EXACT_PACKAGE_EVENT`.
#[derive(Clone)]
pub struct PackageEvent {
    pub sub_id: u64,
    pub kind: u8,
    pub payload: Vec<u8>,
    pub views: Vec<Table>,
    pub error: Option<ServiceError>,
}

/// RAII wrapper around an `EXACT_PLATFORM_MAIN` closure.
///
/// Guarantees that `user_data` is consumed **exactly once**: either via [`Self::run_with`] on the
/// host's main thread, or via `drop_ctx` if dropped without running (cancellation, unsupported
/// host, or session teardown).
pub struct MainClosure {
    raw: abi::MainClosureRaw,
    cancelled: Arc<AtomicBool>,
    done: bool,
}

// SAFETY: The SDK requires `F: FnOnce(&Platform<'_>) -> R + Send + 'static` and C callers
// contract that `user_data` may be invoked on the host's main thread or dropped from any thread.
unsafe impl Send for MainClosure {}

impl MainClosure {
    /// Creates a [`MainClosure`] from a validated [`abi::MainClosureRaw`].
    ///
    /// # Safety
    /// `raw.run` and `raw.drop_ctx` must be valid function pointers for `raw.user_data`, and
    /// ownership of `raw.user_data` transfers exclusively to this wrapper.
    pub unsafe fn from_raw_abi(raw: abi::MainClosureRaw) -> Self {
        Self {
            raw,
            cancelled: Arc::new(AtomicBool::new(false)),
            done: false,
        }
    }

    /// Returns a thread-safe cancel handle that prevents [`Self::run_with`] from invoking the
    /// closure if set before it starts (`Drop` will invoke `drop_ctx` once instead).
    pub fn cancel_handle(&self) -> Arc<AtomicBool> {
        self.cancelled.clone()
    }

    /// Invokes the closure synchronously on the host's main thread with borrowed `handles`, unless
    /// cancelled beforehand via [`Self::cancel_handle`].
    pub fn run_with(mut self, handles: &abi::PlatformHandles) {
        if self.cancelled.swap(true, Ordering::AcqRel) {
            return;
        }
        self.done = true;
        // SAFETY: `self.done = true` prevents `Drop` from calling `drop_ctx`; `handles` stays
        // alive for the synchronous duration of this call.
        unsafe {
            (self.raw.run)(self.raw.user_data, handles);
        }
    }

    /// Moves ownership to a raw heap pointer for crossing C/Swift/JNI FFI boundaries.
    /// Must be reclaimed exactly once via [`Self::from_boxed_raw`].
    pub fn into_boxed_raw(self) -> *mut Self {
        Box::into_raw(Box::new(self))
    }

    /// Reclaims a pointer created by [`Self::into_boxed_raw`].
    ///
    /// # Safety
    /// `ptr` must have come from [`Self::into_boxed_raw`] and must not be reclaimed twice.
    pub unsafe fn from_boxed_raw(ptr: *mut Self) -> Self {
        *unsafe { Box::from_raw(ptr) }
    }
}

impl Drop for MainClosure {
    fn drop(&mut self) {
        if !self.done {
            self.done = true;
            // SAFETY: `run_with` was never called, so `drop_ctx` frees `user_data` once.
            unsafe {
                (self.raw.drop_ctx)(self.raw.user_data);
            }
        }
    }
}

/// Kind of Contract stream opened by a compiled source (`EXACT_STREAM_OPEN`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamKind {
    Latest,
    Every { capacity: u32 },
    Recent { capacity: u32 },
}

impl StreamKind {
    pub fn declared(self, policy: &str) -> Self {
        if policy == "latest" {
            return Self::Latest;
        }
        let Some((mode, size)) = policy.split_once('/') else {
            return self;
        };
        let Some(capacity) = size.parse::<u32>().ok().filter(|&n| n != 0) else {
            return self;
        };
        match mode {
            "every" => Self::Every { capacity },
            "recent" => Self::Recent { capacity },
            _ => self,
        }
    }
}

/// One sample pushed from a compiled stream (`EXACT_STREAM_EMIT*`).
#[derive(Clone)]
pub enum StreamSample {
    /// Plan-encoded value bytes.
    Bytes(Vec<u8>),
    /// IBSL v1 table handle borrowed without copying.
    Table(Table),
    /// Raw opaque bytes handle borrowed without copying.
    RawBytes(Table),
}

/// Lifecycle and sample events emitted by a streaming source call.
pub enum StreamEvent {
    Opened { kind: StreamKind },
    Sample(StreamSample),
    Ended,
    Failed(crate::Failure),
}

/// Service operation dispatched from the carrier thread to [`crate::Services::service`].
pub enum ServiceOp {
    TimerSet {
        opening: u64,
        call: u64,
        timer_id: u64,
        delay: Duration,
    },
    TimerClear {
        opening: u64,
        timer_id: u64,
    },
    LifeBeginTask {
        token: Token,
        name: String,
    },
    LifeEndTask {
        opening: u64,
        task_id: u64,
    },
    Secret {
        token: Token,
        req: SecretRequest,
    },
    File {
        token: Token,
        req: FileRequest,
    },
    Bg {
        token: Token,
        req: BgRequest,
    },
    PackageCall {
        token: Token,
        req: PackageCallRequest,
    },
    PackageSubscribe {
        opening: u64,
        call: u64,
        sub_id: u64,
        req: PackageSubscribeRequest,
    },
    PackageUnsubscribe {
        opening: u64,
        sub_id: u64,
    },
    PlatformMain {
        token: Token,
        closure: MainClosure,
    },
    HttpOpen {
        token: Token,
        req: HttpOpenRequest,
    },
    HttpRead {
        opening: u64,
        request: u64,
    },
    HttpBodyChunk {
        opening: u64,
        request: u64,
        bytes: Option<Table>,
        eof: bool,
    },
    HttpCancel {
        opening: u64,
        request: u64,
    },
    Transfer {
        token: Token,
        req: TransferRequest,
    },
    WsConnect {
        opening: u64,
        call: u64,
        socket: u64,
        req: WsConnectRequest,
    },
    WsSend {
        opening: u64,
        socket: u64,
        seq: u64,
        kind: u8,
        payload: Option<Table>,
    },
    WsRead {
        opening: u64,
        socket: u64,
        credits: Option<u32>,
    },
    WsClose {
        opening: u64,
        socket: u64,
        code: u16,
        reason: String,
    },
}

/// Result delivered back to the carrier via [`Replies::give_service`].
pub enum ServiceReply {
    LifeTask(Result<LifeTaskReply, ServiceError>),
    Secret(Result<SecretReply, ServiceError>),
    File(Result<FileReply, ServiceError>),
    Bg(Result<BgReply, ServiceError>),
    Package(Result<PackageReply, ServiceError>),
    PlatformMain(Result<(), ServiceError>),
    Transfer(Result<TransferReply, ServiceError>),
}

/// Helper for minimal [`crate::Services`] implementations that do not provide optional services.
pub fn refuse_unsupported_service(replies: &Replies, op: ServiceOp, reason: &str) {
    let err = || ServiceError::unsupported(reason);
    match op {
        ServiceOp::LifeBeginTask { token, .. } => {
            replies.give_service(token, ServiceReply::LifeTask(Err(err())));
        }
        ServiceOp::Secret { token, .. } => {
            replies.give_service(token, ServiceReply::Secret(Err(err())));
        }
        ServiceOp::File { token, .. } => {
            replies.give_service(token, ServiceReply::File(Err(err())));
        }
        ServiceOp::Bg { token, .. } => {
            replies.give_service(token, ServiceReply::Bg(Err(err())));
        }
        ServiceOp::PackageCall { token, .. } => {
            replies.give_service(token, ServiceReply::Package(Err(err())));
        }
        ServiceOp::PackageSubscribe {
            opening, sub_id, ..
        } => {
            replies.push_package_event(
                opening,
                PackageEvent {
                    sub_id,
                    kind: pkg_event::ERROR,
                    payload: Vec::new(),
                    views: Vec::new(),
                    error: Some(err()),
                },
            );
        }
        ServiceOp::PlatformMain { token, closure } => {
            // Dropping `closure` runs `drop_ctx` once before delivering the refusal.
            drop(closure);
            replies.give_service(token, ServiceReply::PlatformMain(Err(err())));
        }
        ServiceOp::HttpOpen { token, .. } => {
            replies.push_http(
                token,
                HttpStreamEvent::Failed {
                    kind: exact_library_abi::net_error_kind::OTHER,
                    reason: reason.to_owned(),
                },
            );
        }
        ServiceOp::Transfer { token, .. } => {
            replies.give_service(token, ServiceReply::Transfer(Err(err())));
        }
        ServiceOp::WsConnect {
            opening, socket, ..
        } => {
            replies.push_ws(
                opening,
                socket,
                WsEventWire::Failed {
                    kind: exact_library_abi::net_error_kind::OTHER,
                    reason: reason.to_owned(),
                    status: None,
                    headers: Vec::new(),
                },
            );
        }
        ServiceOp::WsSend {
            opening,
            socket,
            seq,
            ..
        } => {
            replies.push_ws(
                opening,
                socket,
                WsEventWire::Sent {
                    seq,
                    ok: false,
                    reason: reason.to_owned(),
                },
            );
        }
        ServiceOp::TimerSet { .. }
        | ServiceOp::TimerClear { .. }
        | ServiceOp::LifeEndTask { .. }
        | ServiceOp::HttpRead { .. }
        | ServiceOp::HttpBodyChunk { .. }
        | ServiceOp::HttpCancel { .. }
        | ServiceOp::WsRead { .. }
        | ServiceOp::WsClose { .. }
        | ServiceOp::PackageUnsubscribe { .. } => {}
    }
}

pub(crate) enum ServiceWork {
    TimerSet {
        call: u64,
        timer_id: u64,
        delay: Duration,
    },
    TimerClear {
        timer_id: u64,
    },
    LifeBeginTask {
        call: u64,
        request: u64,
        name: String,
    },
    LifeEndTask {
        task_id: u64,
    },
    Secret {
        call: u64,
        request: u64,
        req: SecretRequest,
    },
    File {
        call: u64,
        request: u64,
        req: FileRequest,
    },
    Bg {
        call: u64,
        request: u64,
        req: BgRequest,
    },
    PackageCall {
        call: u64,
        request: u64,
        req: PackageCallRequest,
    },
    PackageSubscribe {
        call: u64,
        sub_id: u64,
        req: PackageSubscribeRequest,
    },
    PackageUnsubscribe {
        sub_id: u64,
    },
    PlatformMain {
        call: u64,
        request: u64,
        closure: MainClosure,
    },
}

fn whole(value: &Value) -> Option<u64> {
    match value {
        Value::Number(n) if *n >= 0.0 && *n < 9e15 && n.fract() == 0.0 => Some(*n as u64),
        _ => None,
    }
}

fn opt_text(value: &Value) -> Option<Option<String>> {
    match value {
        Value::Option(None) => Some(None),
        Value::Option(Some(inner)) => Some(Some(inner.as_str()?.to_owned())),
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

fn view_list(value: &Value, views: &[Table]) -> Option<Vec<Table>> {
    let Value::List(items) = value else {
        return None;
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let idx = usize::try_from(whole(item)?).ok()?;
        out.push(views.get(idx)?.clone());
    }
    Some(out)
}

fn decode_main_closure(place: &Value, views: &[Table]) -> Option<MainClosure> {
    let idx = usize::try_from(whole(place)?).ok()?;
    let bytes = views.get(idx)?.bytes();
    if bytes.len() != std::mem::size_of::<abi::MainClosureRaw>() {
        return None;
    }
    // Validate function pointers are non-null before constructing `MainClosureRaw`.
    let words = std::mem::size_of::<usize>();
    let run_addr = usize::from_ne_bytes(bytes[0..words].try_into().ok()?);
    let drop_addr = usize::from_ne_bytes(bytes[words..2 * words].try_into().ok()?);
    if run_addr == 0 || drop_addr == 0 {
        return None;
    }
    // SAFETY: Length matches `MainClosureRaw`, both function pointers are non-null, and the
    // library packed `exact_main_closure` into this handle-0 view transferring ownership.
    let raw = unsafe { std::ptr::read_unaligned(bytes.as_ptr().cast::<abi::MainClosureRaw>()) };
    Some(unsafe { MainClosure::from_raw_abi(raw) })
}

fn decode_secret_options(value: &Value) -> Option<SecretOptionsWire> {
    let Value::List(items) = value else {
        return None;
    };
    if items.is_empty() {
        return Some(SecretOptionsWire::default());
    }
    if items.len() != 4 && items.len() != 5 {
        return None;
    }
    let accessible = u8::try_from(whole(&items[0])?).ok()?;
    let unlock = u8::try_from(whole(&items[1])?).ok()?;
    let prompt = opt_text(&items[2])?;
    let access_group = opt_text(&items[3])?;
    let require_hardware = match items.get(4) {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return None,
    };
    Some(SecretOptionsWire {
        accessible,
        unlock,
        prompt,
        access_group,
        require_hardware,
    })
}

pub(crate) fn decode_service_work(
    kind: u8,
    fields: &[Value],
    views: &[Table],
) -> Option<ServiceWork> {
    let text = |v: &Value| v.as_str().map(str::to_owned);
    Some(match (kind, fields) {
        (work::TIMER_SET, [call, timer_id, delay_secs, delay_nanos]) => {
            let timer_id = whole(timer_id)?;
            if timer_id == 0 {
                return None;
            }
            let secs = whole(delay_secs)?;
            let nanos = u32::try_from(whole(delay_nanos)?).ok()?;
            if nanos >= 1_000_000_000 {
                return None;
            }
            ServiceWork::TimerSet {
                call: whole(call)?,
                timer_id,
                delay: Duration::new(secs, nanos),
            }
        }
        (work::TIMER_CLEAR, [timer_id]) => ServiceWork::TimerClear {
            timer_id: whole(timer_id)?,
        },
        (work::LIFE_BEGIN_TASK, [call, request, name]) => ServiceWork::LifeBeginTask {
            call: whole(call)?,
            request: whole(request)?,
            name: text(name)?,
        },
        (work::LIFE_END_TASK, [task_id]) => ServiceWork::LifeEndTask {
            task_id: whole(task_id)?,
        },
        (work::SECRET, [call, request, action, key, data, options]) => ServiceWork::Secret {
            call: whole(call)?,
            request: whole(request)?,
            req: SecretRequest {
                action: u8::try_from(whole(action)?).ok()?,
                key: text(key)?,
                data: opt_view(data, views)?,
                options: decode_secret_options(options)?,
            },
        },
        (work::FILE, [call, request, action, arg, data, extra]) => ServiceWork::File {
            call: whole(call)?,
            request: whole(request)?,
            req: FileRequest {
                action: u8::try_from(whole(action)?).ok()?,
                arg: text(arg)?,
                data: opt_view(data, views)?,
                extra: extra.to_bytes(),
            },
        },
        (work::BG, [call, request, action, task_id, extra]) => ServiceWork::Bg {
            call: whole(call)?,
            request: whole(request)?,
            req: BgRequest {
                action: u8::try_from(whole(action)?).ok()?,
                task_id: text(task_id)?,
                extra: extra.to_bytes(),
            },
        },
        (work::PACKAGE_CALL, [call, request, package, operation, args, view_places]) => {
            ServiceWork::PackageCall {
                call: whole(call)?,
                request: whole(request)?,
                req: PackageCallRequest {
                    package: text(package)?,
                    operation: text(operation)?,
                    args: args.to_bytes(),
                    views: view_list(view_places, views)?,
                },
            }
        }
        (work::PACKAGE_SUBSCRIBE, [call, sub_id, package, event_name, args, view_places]) => {
            let sub_id = whole(sub_id)?;
            if sub_id == 0 {
                return None;
            }
            ServiceWork::PackageSubscribe {
                call: whole(call)?,
                sub_id,
                req: PackageSubscribeRequest {
                    package: text(package)?,
                    event: text(event_name)?,
                    args: args.to_bytes(),
                    views: view_list(view_places, views)?,
                },
            }
        }
        (work::PACKAGE_UNSUBSCRIBE, [sub_id]) => ServiceWork::PackageUnsubscribe {
            sub_id: whole(sub_id)?,
        },
        (work::PLATFORM_MAIN, [call, request, closure_place]) => ServiceWork::PlatformMain {
            call: whole(call)?,
            request: whole(request)?,
            closure: decode_main_closure(closure_place, views)?,
        },
        _ => return None,
    })
}

/// Encodes one `EXACT_CLOCK` record payload (without outer batch list header).
pub(crate) fn encode_clock_record(sample: ClockSample) -> Vec<u8> {
    let entropy = sample
        .entropy
        .into_iter()
        .map(|w| Value::Number(f64::from(w)))
        .collect();
    Value::list(vec![
        Value::Number(f64::from(event::CLOCK)),
        Value::Number(sample.wall_secs as f64),
        Value::Number(f64::from(sample.wall_nanos)),
        Value::Number(sample.mono_secs as f64),
        Value::Number(f64::from(sample.mono_nanos)),
        Value::List(entropy),
    ])
    .to_bytes()
}

pub(crate) fn encode_service_reply(
    request: u64,
    reply: ServiceReply,
    add_view: &mut impl FnMut(Table) -> u64,
) -> Vec<u8> {
    let opt_view = |data: Option<Table>, add: &mut dyn FnMut(Table) -> u64| match data {
        Some(table) => Value::Option(Some(Rc::new(Value::Number(add(table) as f64)))),
        None => Value::Option(None),
    };
    let decode_or_unit = |bytes: &[u8]| Value::from_bytes(bytes).unwrap_or(Value::Unit);
    match reply {
        ServiceReply::LifeTask(res) => match res {
            Ok(ok) => Value::list(vec![
                Value::Number(f64::from(event::LIFE_TASK_RESULT)),
                Value::Number(request as f64),
                Value::Bool(true),
                Value::Number(ok.task_id as f64),
                match ok.remaining_ms {
                    Some(ms) => Value::Option(Some(Rc::new(Value::Number(ms as f64)))),
                    None => Value::Option(None),
                },
                Value::str(""),
                Value::str(""),
            ])
            .to_bytes(),
            Err(err) => Value::list(vec![
                Value::Number(f64::from(event::LIFE_TASK_RESULT)),
                Value::Number(request as f64),
                Value::Bool(false),
                Value::Number(0.0),
                Value::Option(None),
                Value::str(&err.code),
                Value::str(&err.message),
            ])
            .to_bytes(),
        },
        ServiceReply::Secret(res) => match res {
            Ok(ok) => Value::list(vec![
                Value::Number(f64::from(event::SECRET_RESULT)),
                Value::Number(request as f64),
                Value::Bool(true),
                opt_view(ok.data, add_view),
                decode_or_unit(&ok.meta),
                Value::str(""),
                Value::str(""),
            ])
            .to_bytes(),
            Err(err) => Value::list(vec![
                Value::Number(f64::from(event::SECRET_RESULT)),
                Value::Number(request as f64),
                Value::Bool(false),
                Value::Option(None),
                Value::Unit,
                Value::str(&err.code),
                Value::str(&err.message),
            ])
            .to_bytes(),
        },
        ServiceReply::File(res) => match res {
            Ok(ok) => Value::list(vec![
                Value::Number(f64::from(event::FILE_RESULT)),
                Value::Number(request as f64),
                Value::Bool(true),
                opt_view(ok.data, add_view),
                decode_or_unit(&ok.meta),
                Value::str(""),
                Value::str(""),
            ])
            .to_bytes(),
            Err(err) => Value::list(vec![
                Value::Number(f64::from(event::FILE_RESULT)),
                Value::Number(request as f64),
                Value::Bool(false),
                Value::Option(None),
                Value::Unit,
                Value::str(&err.code),
                Value::str(&err.message),
            ])
            .to_bytes(),
        },
        ServiceReply::Bg(res) => match res {
            Ok(ok) => Value::list(vec![
                Value::Number(f64::from(event::BG_RESULT)),
                Value::Number(request as f64),
                Value::Bool(true),
                decode_or_unit(&ok.value),
                Value::str(""),
                Value::str(""),
            ])
            .to_bytes(),
            Err(err) => Value::list(vec![
                Value::Number(f64::from(event::BG_RESULT)),
                Value::Number(request as f64),
                Value::Bool(false),
                Value::Unit,
                Value::str(&err.code),
                Value::str(&err.message),
            ])
            .to_bytes(),
        },
        ServiceReply::Package(res) => match res {
            Ok(ok) => {
                let places = ok
                    .views
                    .into_iter()
                    .map(|t| Value::Number(add_view(t) as f64))
                    .collect();
                Value::list(vec![
                    Value::Number(f64::from(event::PACKAGE_RESULT)),
                    Value::Number(request as f64),
                    Value::Bool(true),
                    decode_or_unit(&ok.value),
                    Value::List(places),
                    Value::str(""),
                    Value::str(""),
                ])
                .to_bytes()
            }
            Err(err) => Value::list(vec![
                Value::Number(f64::from(event::PACKAGE_RESULT)),
                Value::Number(request as f64),
                Value::Bool(false),
                Value::Unit,
                Value::list(Vec::new()),
                Value::str(&err.code),
                Value::str(&err.message),
            ])
            .to_bytes(),
        },
        ServiceReply::PlatformMain(res) => match res {
            Ok(()) => Value::list(vec![
                Value::Number(f64::from(event::PLATFORM_MAIN_RESULT)),
                Value::Number(request as f64),
                Value::Bool(true),
                Value::str(""),
                Value::str(""),
            ])
            .to_bytes(),
            Err(err) => Value::list(vec![
                Value::Number(f64::from(event::PLATFORM_MAIN_RESULT)),
                Value::Number(request as f64),
                Value::Bool(false),
                Value::str(&err.code),
                Value::str(&err.message),
            ])
            .to_bytes(),
        },
        ServiceReply::Transfer(res) => match res {
            Ok(ok) => Value::list(vec![
                Value::Number(f64::from(event::TRANSFER_RESULT)),
                Value::Number(request as f64),
                Value::Bool(true),
                decode_or_unit(&ok.value),
                Value::str(""),
                Value::str(""),
            ])
            .to_bytes(),
            Err(err) => Value::list(vec![
                Value::Number(f64::from(event::TRANSFER_RESULT)),
                Value::Number(request as f64),
                Value::Bool(false),
                Value::Unit,
                Value::str(&err.code),
                Value::str(&err.message),
            ])
            .to_bytes(),
        },
    }
}

pub(crate) fn encode_package_event(
    ev: PackageEvent,
    add_view: &mut impl FnMut(Table) -> u64,
) -> Vec<u8> {
    let payload = if ev.payload.is_empty() {
        Value::Unit
    } else {
        Value::from_bytes(&ev.payload).unwrap_or(Value::Unit)
    };
    let places = ev
        .views
        .into_iter()
        .map(|t| Value::Number(add_view(t) as f64))
        .collect();
    let (code, msg) = match &ev.error {
        Some(err) => (err.code.as_str(), err.message.as_str()),
        None => ("", ""),
    };
    Value::list(vec![
        Value::Number(f64::from(event::PACKAGE_EVENT)),
        Value::Number(ev.sub_id as f64),
        Value::Number(f64::from(ev.kind)),
        payload,
        Value::List(places),
        Value::str(code),
        Value::str(msg),
    ])
    .to_bytes()
}
