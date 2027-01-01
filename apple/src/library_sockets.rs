//! Pooled `URLSessionWebSocketTask` transport for compiled app code on Apple hosts
//! (LLP 1279 step 5b, P9, P12).

use exact_service_sockets::{
    AsyncWebSocketClient, OnWsEvent, SocketOpenRequest, WsErrorKind, WsEvent, WsFailure, WsFrame,
    WsMessageKind, WsOpened,
};
use std::{
    collections::BTreeMap,
    ffi::c_void,
    sync::{Arc, Mutex},
};

const EV_OPENED: u8 = 1;
const EV_MESSAGE: u8 = 2;
const EV_MESSAGES: u8 = 6;
const EV_SENT: u8 = 3;
const EV_CLOSED: u8 = 4;
const EV_FAILED: u8 = 5;

const WS_TEXT: u8 = 1;
const WS_BINARY: u8 = 2;
const WS_PING: u8 = 3;
const WS_PONG: u8 = 4;

pub type OnWsCallback =
    unsafe extern "C" fn(*mut c_void, u64, u8, u64, u16, *const u8, usize, *const u8, usize);
pub type Release = unsafe extern "C" fn(*mut c_void);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ExactLibrarySocketsHooks {
    pub open: unsafe extern "C" fn(*mut c_void, OnWsCallback, Release) -> *mut c_void,
    pub connect: unsafe extern "C" fn(*mut c_void, u64, *const u8, usize),
    pub send: unsafe extern "C" fn(*mut c_void, u64, u64, u8, *const u8, usize),
    pub read: unsafe extern "C" fn(*mut c_void, u64, u32),
    pub close_socket: unsafe extern "C" fn(*mut c_void, u64, u16, *const u8, usize),
    pub drop_socket: unsafe extern "C" fn(*mut c_void, u64),
    pub close_pool: unsafe extern "C" fn(*mut c_void),
}

struct PoolState {
    sockets: Mutex<BTreeMap<u64, OnWsEvent>>,
}

struct AppleWebSocketClient {
    pool: *mut c_void,
    hooks: ExactLibrarySocketsHooks,
    state: Arc<PoolState>,
}

// SAFETY: `LibrarySocketsPool` is thread-safe (`@unchecked Sendable` with internal `NSLock`).
unsafe impl Send for AppleWebSocketClient {}
unsafe impl Sync for AppleWebSocketClient {}

pub(crate) fn open_client(
    hooks: ExactLibrarySocketsHooks,
) -> Result<Arc<dyn AsyncWebSocketClient>, String> {
    let state = Arc::new(PoolState {
        sockets: Mutex::default(),
    });
    let ctx = Arc::into_raw(state.clone()).cast_mut().cast::<c_void>();
    let pool = unsafe { (hooks.open)(ctx, on_ws_event, release_pool) };
    if pool.is_null() {
        unsafe { drop(Arc::from_raw(ctx.cast::<PoolState>())) };
        return Err("Apple WebSocket pool could not open".into());
    }
    Ok(Arc::new(AppleWebSocketClient { pool, hooks, state }))
}

impl AsyncWebSocketClient for AppleWebSocketClient {
    fn connect(&self, id: u64, req: SocketOpenRequest, on_event: OnWsEvent) {
        self.state
            .sockets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, on_event);
        let spec = encode_connect_spec(&req.url, &req.headers, &req.protocols);
        unsafe { (self.hooks.connect)(self.pool, id, spec.as_ptr(), spec.len()) };
    }

    fn send(&self, id: u64, seq: u64, frame: WsFrame) {
        let kind = match frame.kind {
            WsMessageKind::Text => WS_TEXT,
            WsMessageKind::Binary => WS_BINARY,
            WsMessageKind::Ping => WS_PING,
            WsMessageKind::Pong => WS_PONG,
        };
        unsafe {
            (self.hooks.send)(
                self.pool,
                id,
                seq,
                kind,
                frame.payload.as_ptr(),
                frame.payload.len(),
            );
        }
    }

    fn read_batch(&self, id: u64) {
        unsafe { (self.hooks.read)(self.pool, id, 0) };
    }

    fn read(&self, id: u64, credits: u32) {
        if credits == 0 {
            return;
        }
        unsafe { (self.hooks.read)(self.pool, id, credits) };
    }

    fn close(&self, id: u64, code: u16, reason: String) {
        unsafe {
            (self.hooks.close_socket)(self.pool, id, code, reason.as_ptr(), reason.len());
        }
    }

    fn drop_socket(&self, id: u64) {
        self.state
            .sockets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        unsafe { (self.hooks.drop_socket)(self.pool, id) };
    }
}

impl Drop for AppleWebSocketClient {
    fn drop(&mut self) {
        self.state
            .sockets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        unsafe { (self.hooks.close_pool)(self.pool) };
    }
}

unsafe extern "C" fn on_ws_event(
    ctx: *mut c_void,
    id: u64,
    kind: u8,
    arg_u64: u64,
    arg_u16: u16,
    p1: *const u8,
    l1: usize,
    p2: *const u8,
    l2: usize,
) {
    if ctx.is_null() {
        return;
    }
    let state = unsafe { &*ctx.cast::<PoolState>() };
    let terminal = matches!(kind, EV_CLOSED | EV_FAILED);
    let sink = {
        let mut map = state.sockets.lock().unwrap_or_else(|e| e.into_inner());
        if terminal {
            map.remove(&id)
        } else {
            map.get(&id).cloned()
        }
    };
    let Some(sink) = sink else { return };
    let b1 = if p1.is_null() || l1 == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(p1, l1) }
    };
    let b2 = if p2.is_null() || l2 == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(p2, l2) }
    };
    match kind {
        EV_OPENED => {
            let protocol = String::from_utf8_lossy(b1).into_owned();
            let headers = decode_ws_headers(b2).unwrap_or_default();
            sink(WsEvent::Opened(WsOpened { protocol, headers }));
        }
        EV_MESSAGES => sink(WsEvent::Packed(b1.to_vec())),
        EV_MESSAGE => {
            let msg_kind = match arg_u64 as u8 {
                WS_TEXT => WsMessageKind::Text,
                WS_BINARY => WsMessageKind::Binary,
                WS_PING => WsMessageKind::Ping,
                WS_PONG => WsMessageKind::Pong,
                _ => return,
            };
            sink(WsEvent::Message(WsFrame {
                kind: msg_kind,
                payload: b1.to_vec(),
            }));
        }
        EV_SENT => sink(WsEvent::Sent {
            seq: arg_u64,
            ok: arg_u16 != 0,
            reason: String::from_utf8_lossy(b1).into_owned(),
        }),
        EV_CLOSED => sink(WsEvent::Closed {
            code: arg_u16,
            reason: String::from_utf8_lossy(b1).into_owned(),
            clean: arg_u64 != 0,
        }),
        EV_FAILED => {
            let kind = WsErrorKind::from_u8(arg_u64 as u8);
            let message = String::from_utf8_lossy(b1).into_owned();
            let failure = if arg_u16 != 0 {
                let headers = decode_ws_headers(b2).unwrap_or_default();
                WsFailure::http_status(arg_u16, headers, message)
            } else {
                WsFailure::new(kind, message)
            };
            sink(WsEvent::Failed(failure));
        }
        _ => {}
    }
}

unsafe extern "C" fn release_pool(ctx: *mut c_void) {
    if !ctx.is_null() {
        unsafe { drop(Arc::from_raw(ctx.cast::<PoolState>())) };
    }
}

fn push_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn encode_connect_spec(url: &str, headers: &[(String, String)], protocols: &[String]) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 + url.len());
    push_str(&mut out, url);
    out.extend_from_slice(&(headers.len() as u32).to_le_bytes());
    for (k, v) in headers {
        push_str(&mut out, k);
        push_str(&mut out, v);
    }
    out.extend_from_slice(&(protocols.len() as u32).to_le_bytes());
    for p in protocols {
        push_str(&mut out, p);
    }
    out
}

fn decode_ws_headers(bytes: &[u8]) -> Result<Vec<(String, String)>, String> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let mut at = 0usize;
    let read_u32 = |at: &mut usize| -> Result<usize, String> {
        let slice = bytes
            .get(*at..*at + 4)
            .ok_or_else(|| "truncated headers".to_owned())?;
        *at += 4;
        Ok(u32::from_le_bytes(slice.try_into().unwrap()) as usize)
    };
    let read_str = |at: &mut usize| -> Result<String, String> {
        let len = read_u32(at)?;
        let slice = bytes
            .get(*at..*at + len)
            .ok_or_else(|| "truncated header field".to_owned())?;
        *at += len;
        std::str::from_utf8(slice)
            .map(str::to_owned)
            .map_err(|_| "invalid UTF-8 in header".to_owned())
    };
    let count = read_u32(&mut at)?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        out.push((read_str(&mut at)?, read_str(&mut at)?));
    }
    Ok(out)
}

#[cfg(all(test, target_os = "macos"))]
#[path = "library_sockets_tests.rs"]
mod tests;
