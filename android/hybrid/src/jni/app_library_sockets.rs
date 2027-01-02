//! JNI bridge connecting compiled app libraries to Android's per-opening NIO WebSocket pool
//! (`LibrarySocketsFactory` / `LibrarySocketsPool`, LLP 1279 step 5b, P9, P12).

use super::raw::{exception_pending, read_byte_array, throw_refusal};
#[cfg(exact_actor_sockets)]
use super::window::JniCallback;
use super::{
    clear_exception, delete_global_ref, delete_local_ref, env_fn, new_global_ref, new_jstring,
    JByteArray, JClass, JInt, JLong, JMethodId, JNIEnv, JObject, JValue, JavaVM, ScopedEnv,
    FN_CALL_VOID_METHOD_A, FN_GET_METHOD_ID, FN_GET_OBJECT_CLASS, FN_NEW_DIRECT_BYTE_BUFFER,
};
#[cfg(exact_actor_sockets)]
use crate::data_actor::ActorRoute;
use exact_service_sockets::{
    AsyncWebSocketClient, OnWsEvent, SocketOpenRequest, WsErrorKind, WsEvent, WsFailure, WsFrame,
    WsMessageKind, WsOpened,
};
use std::collections::BTreeMap;
use std::ptr;
use std::sync::{Arc, Mutex};
#[cfg(all(exact_app_library, exact_app_sockets))]
use {
    super::{FN_GET_JAVA_VM, JNI_OK},
    crate::Session,
};

const FN_CALL_OBJECT_METHOD_A: usize = 36;

const EV_OPENED: i32 = 1;
const EV_MESSAGE: i32 = 2;
const EV_SENT: i32 = 3;
const EV_CLOSED: i32 = 4;
const EV_FAILED: i32 = 5;
const EV_MESSAGES: i32 = 6;

const WS_TEXT: i32 = 1;
const WS_BINARY: i32 = 2;
const WS_PING: i32 = 3;
const WS_PONG: i32 = 4;

pub(super) struct WsPoolState {
    #[cfg(exact_actor_sockets)]
    pub(super) route: Option<ActorRoute>,
    sockets: Mutex<BTreeMap<u64, OnWsEvent>>,
}

struct JniSocketsFactory {
    vm: JavaVM,
    factory_ref: JObject,
    open_method: JMethodId,
}

unsafe impl Send for JniSocketsFactory {}
unsafe impl Sync for JniSocketsFactory {}

impl Drop for JniSocketsFactory {
    fn drop(&mut self) {
        if let Some(guard) = unsafe { ScopedEnv::attach(self.vm) } {
            unsafe { delete_global_ref(guard.raw(), self.factory_ref) };
        }
    }
}

struct JniSocketsClient {
    vm: JavaVM,
    pool_ref: JObject,
    connect_method: JMethodId,
    send_method: JMethodId,
    read_method: JMethodId,
    close_socket_method: JMethodId,
    drop_socket_method: JMethodId,
    close_method: JMethodId,
    state: Arc<WsPoolState>,
}

unsafe impl Send for JniSocketsClient {}
unsafe impl Sync for JniSocketsClient {}

unsafe fn get_method(env: JNIEnv, obj: JObject, name: &[u8], sig: &[u8]) -> Option<JMethodId> {
    let get_class: extern "C" fn(JNIEnv, JObject) -> JClass =
        std::mem::transmute(env_fn(env, FN_GET_OBJECT_CLASS));
    let get_method: extern "C" fn(JNIEnv, JClass, *const i8, *const i8) -> JMethodId =
        std::mem::transmute(env_fn(env, FN_GET_METHOD_ID));
    let cls = get_class(env, obj);
    if cls.is_null() {
        if exception_pending(env) {
            clear_exception(env);
        }
        return None;
    }
    let id = get_method(env, cls, name.as_ptr().cast(), sig.as_ptr().cast());
    delete_local_ref(env, cls);
    if exception_pending(env) {
        clear_exception(env);
        return None;
    }
    (!id.is_null()).then_some(id)
}

unsafe fn call_close_on_local(env: JNIEnv, obj: JObject, close_method: Option<JMethodId>) -> bool {
    let Some(mid) = close_method else {
        return false;
    };
    let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) =
        std::mem::transmute(env_fn(env, FN_CALL_VOID_METHOD_A));
    call(env, obj, mid, ptr::null());
    if exception_pending(env) {
        clear_exception(env);
        return false;
    }
    true
}

impl JniSocketsFactory {
    fn open_client(
        &self,
        #[cfg(exact_actor_sockets)] route: Option<ActorRoute>,
    ) -> Result<Arc<dyn AsyncWebSocketClient>, String> {
        let guard = unsafe { ScopedEnv::attach(self.vm) }
            .ok_or("could not attach JVM thread for WebSocket pool")?;
        let env = guard.raw();
        let state = Arc::new(WsPoolState {
            #[cfg(exact_actor_sockets)]
            route,
            sockets: Mutex::default(),
        });
        let ctx_ptr = Arc::into_raw(state.clone());
        let ctx = ctx_ptr as usize as i64;
        unsafe {
            let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) -> JObject =
                std::mem::transmute(env_fn(env, FN_CALL_OBJECT_METHOD_A));
            let arg = JValue { j: ctx };
            let local_pool = call(env, self.factory_ref, self.open_method, &arg);
            if exception_pending(env) || local_pool.is_null() {
                if exception_pending(env) {
                    clear_exception(env);
                }
                if !local_pool.is_null() {
                    delete_local_ref(env, local_pool);
                }
                drop(Arc::from_raw(ctx_ptr));
                return Err("Android WebSocket pool failed to open".into());
            }
            let connect_method = get_method(
                env,
                local_pool,
                b"connect\0",
                b"(JLjava/nio/ByteBuffer;)V\0",
            );
            let send_method =
                get_method(env, local_pool, b"send\0", b"(JJILjava/nio/ByteBuffer;)V\0");
            let read_method = get_method(env, local_pool, b"read\0", b"(JI)V\0");
            let close_socket_method = get_method(
                env,
                local_pool,
                b"closeSocket\0",
                b"(JILjava/lang/String;)V\0",
            );
            let drop_socket_method = get_method(env, local_pool, b"dropSocket\0", b"(J)V\0");
            let close_method = get_method(env, local_pool, b"close\0", b"()V\0");
            let global_pool = new_global_ref(env, local_pool);
            if exception_pending(env) {
                clear_exception(env);
            }
            let (
                Some(connect_method),
                Some(send_method),
                Some(read_method),
                Some(close_socket_method),
                Some(drop_socket_method),
                Some(close_method),
            ) = (
                connect_method,
                send_method,
                read_method,
                close_socket_method,
                drop_socket_method,
                close_method,
            )
            else {
                let closed = call_close_on_local(env, local_pool, close_method);
                delete_local_ref(env, local_pool);
                if !global_pool.is_null() {
                    delete_global_ref(env, global_pool);
                }
                if !closed {
                    drop(Arc::from_raw(ctx_ptr));
                }
                return Err("Android LibrarySocketsPool is missing required methods".into());
            };
            if global_pool.is_null() {
                let closed = call_close_on_local(env, local_pool, Some(close_method));
                delete_local_ref(env, local_pool);
                if !closed {
                    drop(Arc::from_raw(ctx_ptr));
                }
                return Err("could not retain Android LibrarySocketsPool".into());
            }
            delete_local_ref(env, local_pool);
            Ok(Arc::new(JniSocketsClient {
                vm: self.vm,
                pool_ref: global_pool,
                connect_method,
                send_method,
                read_method,
                close_socket_method,
                drop_socket_method,
                close_method,
                state,
            }))
        }
    }
}

fn push_str(out: &mut Vec<u8>, s: &str) {
    let len = u32::try_from(s.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&s.as_bytes()[..len as usize]);
}

fn encode_connect_spec(url: &str, headers: &[(String, String)], protocols: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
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

// The selector already checked text and frame boundaries. Convert the short
// RFC 6455 headers here so the JVM can copy the whole run in one operation.
fn expand_short_messages(mut bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(bytes.len() * 2);
    while !bytes.is_empty() {
        let (&[tag, len], rest) = bytes.split_first_chunk()?;
        if !matches!(tag, 0x81 | 0x82) || len > 125 {
            return None;
        }
        let (body, rest) = rest.split_at_checked(usize::from(len))?;
        out.extend_from_slice(&[tag & 15, len, 0, 0, 0]);
        out.extend_from_slice(body);
        bytes = rest;
    }
    Some(out)
}

fn decode_ws_headers(bytes: &[u8]) -> Vec<(String, String)> {
    if bytes.is_empty() {
        return Vec::new();
    }
    let mut at = 0usize;
    let read_u32 = |at: &mut usize| -> Option<usize> {
        let s = bytes.get(*at..*at + 4)?;
        *at += 4;
        Some(u32::from_le_bytes(s.try_into().ok()?) as usize)
    };
    let read_str = |at: &mut usize| -> Option<String> {
        let n = read_u32(at)?;
        let s = bytes.get(*at..*at + n)?;
        *at += n;
        Some(String::from_utf8_lossy(s).into_owned())
    };
    let Some(count) = read_u32(&mut at) else {
        return Vec::new();
    };
    let max_possible = (bytes.len().saturating_sub(at)) / 8;
    let count = count.min(max_possible).min(1024);
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let (Some(k), Some(v)) = (read_str(&mut at), read_str(&mut at)) else {
            break;
        };
        out.push((k, v));
    }
    out
}

impl AsyncWebSocketClient for JniSocketsClient {
    fn connect(&self, id: u64, req: SocketOpenRequest, on_event: OnWsEvent) {
        self.state
            .sockets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, on_event);
        let spec = encode_connect_spec(&req.url, &req.headers, &req.protocols);
        let Some(guard) = (unsafe { ScopedEnv::attach(self.vm) }) else {
            if let Some(sink) = self
                .state
                .sockets
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id)
            {
                sink(WsEvent::Failed(WsFailure::new(
                    WsErrorKind::Other,
                    "could not attach JVM thread for WebSocket connect",
                )));
            }
            return;
        };
        let env = guard.raw();
        unsafe {
            let lend: extern "C" fn(JNIEnv, *const u8, JLong) -> JObject =
                std::mem::transmute(env_fn(env, FN_NEW_DIRECT_BYTE_BUFFER));
            let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) =
                std::mem::transmute(env_fn(env, FN_CALL_VOID_METHOD_A));
            let buf = lend(env, spec.as_ptr(), spec.len() as JLong);
            let mut failed = exception_pending(env) || buf.is_null();
            if exception_pending(env) {
                clear_exception(env);
            }
            if !failed {
                let args = [JValue { j: id as i64 }, JValue { l: buf }];
                call(env, self.pool_ref, self.connect_method, args.as_ptr());
                failed = exception_pending(env);
                if failed {
                    clear_exception(env);
                }
            }
            delete_local_ref(env, buf);
            if failed {
                if let Some(sink) = self
                    .state
                    .sockets
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id)
                {
                    sink(WsEvent::Failed(WsFailure::new(
                        WsErrorKind::Other,
                        "Android WebSocket connect failed to start",
                    )));
                }
            }
        }
    }

    fn send(&self, id: u64, seq: u64, frame: WsFrame) {
        let kind = match frame.kind {
            WsMessageKind::Text => WS_TEXT,
            WsMessageKind::Binary => WS_BINARY,
            WsMessageKind::Ping => WS_PING,
            WsMessageKind::Pong => WS_PONG,
        };
        let emit_send_fail = |why: &str| {
            let sink = self
                .state
                .sockets
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&id)
                .cloned();
            if let Some(sink) = sink {
                sink(WsEvent::Sent {
                    seq,
                    ok: false,
                    reason: why.to_owned(),
                });
            }
        };
        let Some(guard) = (unsafe { ScopedEnv::attach(self.vm) }) else {
            emit_send_fail("could not attach JVM thread for WebSocket send");
            return;
        };
        let env = guard.raw();
        unsafe {
            let lend: extern "C" fn(JNIEnv, *const u8, JLong) -> JObject =
                std::mem::transmute(env_fn(env, FN_NEW_DIRECT_BYTE_BUFFER));
            let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) =
                std::mem::transmute(env_fn(env, FN_CALL_VOID_METHOD_A));
            let anchor: u8 = 0;
            let ptr = if frame.payload.is_empty() {
                &anchor as *const u8
            } else {
                frame.payload.as_ptr()
            };
            let buf = lend(env, ptr, frame.payload.len() as JLong);
            let mut failed = exception_pending(env) || buf.is_null();
            if exception_pending(env) {
                clear_exception(env);
            }
            if !failed {
                let args = [
                    JValue { j: id as i64 },
                    JValue { j: seq as i64 },
                    JValue { i: kind },
                    JValue { l: buf },
                ];
                call(env, self.pool_ref, self.send_method, args.as_ptr());
                if exception_pending(env) {
                    clear_exception(env);
                    failed = true;
                }
            }
            delete_local_ref(env, buf);
            if failed {
                emit_send_fail("Android WebSocket send failed");
            }
        }
    }

    fn read_batch(&self, id: u64) {
        self.read(id, 0);
    }

    fn read(&self, id: u64, credits: u32) {
        let Some(guard) = (unsafe { ScopedEnv::attach(self.vm) }) else {
            return;
        };
        let env = guard.raw();
        unsafe {
            let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) =
                std::mem::transmute(env_fn(env, FN_CALL_VOID_METHOD_A));
            let args = [
                JValue { j: id as i64 },
                JValue {
                    i: credits.min(i32::MAX as u32) as i32,
                },
            ];
            call(env, self.pool_ref, self.read_method, args.as_ptr());
            if exception_pending(env) {
                clear_exception(env);
            }
        }
    }

    fn close(&self, id: u64, code: u16, reason: String) {
        let emit_unclean_close = |why: &str| {
            let sink = self
                .state
                .sockets
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            if let Some(sink) = sink {
                sink(WsEvent::Closed {
                    code: 1006,
                    reason: why.to_owned(),
                    clean: false,
                });
            }
        };
        let Some(guard) = (unsafe { ScopedEnv::attach(self.vm) }) else {
            emit_unclean_close("could not attach JVM thread for WebSocket close");
            return;
        };
        let env = guard.raw();
        unsafe {
            let jreason = new_jstring(env, &reason);
            let mut failed = exception_pending(env) || jreason.is_null();
            if exception_pending(env) {
                clear_exception(env);
            }
            if !failed {
                let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) =
                    std::mem::transmute(env_fn(env, FN_CALL_VOID_METHOD_A));
                let args = [
                    JValue { j: id as i64 },
                    JValue { i: code as i32 },
                    JValue { l: jreason },
                ];
                call(env, self.pool_ref, self.close_socket_method, args.as_ptr());
                if exception_pending(env) {
                    clear_exception(env);
                    failed = true;
                }
            }
            delete_local_ref(env, jreason);
            if failed {
                emit_unclean_close("Android WebSocket close failed");
            }
        }
    }

    fn drop_socket(&self, id: u64) {
        self.state
            .sockets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        let Some(guard) = (unsafe { ScopedEnv::attach(self.vm) }) else {
            return;
        };
        let env = guard.raw();
        unsafe {
            let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) =
                std::mem::transmute(env_fn(env, FN_CALL_VOID_METHOD_A));
            let arg = JValue { j: id as i64 };
            call(env, self.pool_ref, self.drop_socket_method, &arg);
            if exception_pending(env) {
                clear_exception(env);
            }
        }
    }
}

impl Drop for JniSocketsClient {
    fn drop(&mut self) {
        self.state
            .sockets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        if let Some(guard) = unsafe { ScopedEnv::attach(self.vm) } {
            let env = guard.raw();
            unsafe {
                let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) =
                    std::mem::transmute(env_fn(env, FN_CALL_VOID_METHOD_A));
                call(env, self.pool_ref, self.close_method, ptr::null());
                if exception_pending(env) {
                    clear_exception(env);
                }
                delete_global_ref(env, self.pool_ref);
            }
        }
    }
}

/// Reads a Kotlin `LibrarySocketsFactory` so that an open window and a headless background job
/// share one WebSocket transport (`P11`).
#[cfg(all(exact_app_library, exact_app_sockets))]
pub(crate) unsafe fn factory_from_jni(
    env: JNIEnv,
    factory: JObject,
) -> Result<Arc<exact_library_session::sockets::MakeSocketClient>, String> {
    if factory.is_null() {
        return Err("provide an Android LibrarySocketsFactory".into());
    }
    let mut vm: JavaVM = ptr::null();
    let get_vm: extern "C" fn(JNIEnv, *mut JavaVM) -> JInt =
        std::mem::transmute(env_fn(env, FN_GET_JAVA_VM));
    if get_vm(env, &mut vm) != JNI_OK || vm.is_null() {
        return Err("could not read JavaVM for LibrarySocketsFactory".into());
    }
    let Some(open_method) = get_method(
        env,
        factory,
        b"open\0",
        b"(J)Lexact/android/LibrarySocketsPool;\0",
    ) else {
        return Err("LibrarySocketsFactory is missing open(long)".into());
    };
    let factory_ref = new_global_ref(env, factory);
    if factory_ref.is_null() || exception_pending(env) {
        if exception_pending(env) {
            clear_exception(env);
        }
        if !factory_ref.is_null() {
            delete_global_ref(env, factory_ref);
        }
        return Err("could not retain LibrarySocketsFactory".into());
    }
    let factory = Arc::new(JniSocketsFactory {
        vm,
        factory_ref,
        open_method,
    });
    Ok(Arc::new(move || {
        factory.open_client(
            #[cfg(exact_actor_sockets)]
            None,
        )
    }))
}

#[cfg(all(exact_app_library, exact_app_sockets))]
session_jni!(Java_exact_android_LibrarySocketsInstall_install(
    env, session: &mut Session, factory: JObject,
) -> (), fallback(()) {
    match factory_from_jni(env, factory) {
        Ok(make_ws) => session.install_library_sockets(make_ws),
        Err(why) => throw_refusal(env, &why),
    }
});

/// Opens a client whose pool asks [`WsPoolState::route`] for the addresses that it may dial. Throws
/// when `factory` is not a `LibrarySocketsFactory`.
#[cfg(exact_actor_sockets)]
pub(super) unsafe fn routed_sockets(
    env: JNIEnv,
    factory: JObject,
) -> Option<impl Fn(ActorRoute) -> Result<Arc<dyn AsyncWebSocketClient>, String> + Send + Sync> {
    let open = b"(J)Lexact/android/LibrarySocketsPool;\0";
    let Some(held) = JniCallback::new(env, factory, b"open\0", open) else {
        throw_refusal(env, "provide an Android LibrarySocketsFactory");
        return None;
    };
    // The factory drops the global reference.
    let held = std::mem::ManuallyDrop::new(held);
    let factory = JniSocketsFactory {
        vm: held.vm,
        factory_ref: held.global_ref,
        open_method: held.method,
    };
    Some(move |route| factory.open_client(Some(route)))
}

#[test]
fn connect_spec_ends_after_the_protocols() {
    let spec = encode_connect_spec("ws://a/", &[], &[]);
    assert_eq!(spec, b"\x07\0\0\0ws://a/\0\0\0\0\0\0\0\0");
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_LibrarySocketsNative_onEvent(
    env: JNIEnv,
    _class: JClass,
    pool_ctx: JLong,
    id: JLong,
    kind: JInt,
    arg_long: JLong,
    arg_int: JInt,
    data1: JByteArray,
    data2: JByteArray,
) {
    if pool_ctx == 0 {
        return;
    }
    let state = &*(pool_ctx as usize as *const WsPoolState);
    let terminal = matches!(kind, EV_CLOSED | EV_FAILED);
    let sink = {
        let mut map = state.sockets.lock().unwrap_or_else(|e| e.into_inner());
        if terminal {
            map.remove(&(id as u64))
        } else {
            map.get(&(id as u64)).cloned()
        }
    };
    let Some(sink) = sink else { return };
    let b1 = if data1.is_null() {
        Vec::new()
    } else {
        let v = read_byte_array(env, data1).unwrap_or_default();
        if exception_pending(env) {
            clear_exception(env);
        }
        v
    };
    let b2 = if data2.is_null() {
        Vec::new()
    } else {
        let v = read_byte_array(env, data2).unwrap_or_default();
        if exception_pending(env) {
            clear_exception(env);
        }
        v
    };
    match kind {
        EV_OPENED => {
            let protocol = String::from_utf8_lossy(&b1).into_owned();
            let headers = decode_ws_headers(&b2);
            sink(WsEvent::Opened(WsOpened { protocol, headers }));
        }
        EV_MESSAGES if arg_long == 2 => match expand_short_messages(&b1) {
            Some(packed) => sink(WsEvent::Packed(packed)),
            None => sink(WsEvent::Failed(WsFailure::new(
                WsErrorKind::Protocol,
                "invalid short WebSocket frames",
            ))),
        },
        EV_MESSAGES if arg_long == 1 => sink(WsEvent::Packed(b1)),
        EV_MESSAGES => sink(WsEvent::decode_messages(&b1)),
        EV_MESSAGE => {
            let msg_kind = match arg_long as i32 {
                WS_TEXT => WsMessageKind::Text,
                WS_BINARY => WsMessageKind::Binary,
                WS_PING => WsMessageKind::Ping,
                WS_PONG => WsMessageKind::Pong,
                _ => return,
            };
            sink(WsEvent::Message(WsFrame {
                kind: msg_kind,
                payload: b1,
            }));
        }
        EV_SENT => sink(WsEvent::Sent {
            seq: arg_long as u64,
            ok: arg_int != 0,
            reason: String::from_utf8_lossy(&b1).into_owned(),
        }),
        EV_CLOSED => sink(WsEvent::Closed {
            code: arg_int.clamp(0, u16::MAX as i32) as u16,
            reason: String::from_utf8_lossy(&b1).into_owned(),
            clean: arg_long != 0,
        }),
        EV_FAILED => {
            let err_kind = WsErrorKind::from_u8(arg_long as u8);
            let message = String::from_utf8_lossy(&b1).into_owned();
            let failure = if arg_int > 0 {
                let headers = decode_ws_headers(&b2);
                WsFailure::http_status(arg_int.clamp(0, u16::MAX as i32) as u16, headers, message)
            } else {
                WsFailure::new(err_kind, message)
            };
            sink(WsEvent::Failed(failure));
        }
        _ => {}
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_LibrarySocketsNative_release(
    _env: JNIEnv,
    _class: JClass,
    pool_ctx: JLong,
) {
    if pool_ctx != 0 {
        drop(Arc::from_raw(pool_ctx as usize as *const WsPoolState));
    }
}
