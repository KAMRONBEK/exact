//! The WebSockets of `dataActor` are Kotlin (LLP 1192 D1).
use super::app_library_sockets::{routed_sockets, WsPoolState};
use super::raw::{new_byte_array, throw_refusal};
use super::{try_read_jstring, JByteArray, JClass, JLong, JNIEnv, JObject, JString};
use crate::data_actor::ActorSockets;
use crate::Session;
use std::net::{IpAddr, ToSocketAddrs};
use std::ptr;
use std::sync::Arc;
use std::time::Duration;

fn resolve(host: &str) -> Result<Vec<IpAddr>, String> {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let found = (host, 0).to_socket_addrs().map_err(|e| e.to_string())?;
    Ok(found.map(|address| address.ip()).collect())
}

session_jni!(Java_exact_android_DataActorNative_install(
    env, session: &mut Session, sockets: JObject,
) -> (), fallback(()) {
    if let Some(open) = routed_sockets(env, sockets) {
        session.install_actor_sockets(ActorSockets {
            resolve: Arc::new(resolve),
            open: Arc::new(open),
            silence: Duration::from_secs(60),
        });
    }
});

/// The addresses that a WebSocket to `url` may dial. Each has its length before it and its port
/// after it, both in network order. Throws the reason when there are none. The pool calls this on
/// a thread of its own and holds `pool` meanwhile.
#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_DataActorNative_addresses(
    env: JNIEnv,
    _class: JClass,
    pool: JLong,
    url: JString,
) -> JByteArray {
    let Some(state) = (pool as usize as *const WsPoolState).as_ref() else {
        throw_refusal(env, "The WebSocket pool is closed");
        return ptr::null_mut();
    };
    let url = try_read_jstring(env, url).unwrap_or_default();
    let found = match &state.route {
        Some(route) => route(&url),
        None => Err("This socket has no grants".into()),
    };
    match found {
        Ok(addresses) => {
            let mut bytes = Vec::new();
            for address in addresses {
                match address.ip() {
                    IpAddr::V4(ip) => {
                        bytes.push(4);
                        bytes.extend(ip.octets());
                    }
                    IpAddr::V6(ip) => {
                        bytes.push(16);
                        bytes.extend(ip.octets());
                    }
                }
                bytes.extend(address.port().to_be_bytes());
            }
            new_byte_array(env, &bytes)
        }
        Err(why) => {
            throw_refusal(env, &why);
            ptr::null_mut()
        }
    }
}

#[test]
fn lookup_with_no_pool_preserves_the_pending_exception() {
    use super::JBoolean;
    use std::ffi::c_void;
    extern "C" fn pending(_: JNIEnv) -> JBoolean {
        1
    }
    let mut table = [ptr::null::<c_void>(); 229];
    table[228] = pending as *const c_void;
    let result = unsafe {
        Java_exact_android_DataActorNative_addresses(
            &table.as_ptr(),
            ptr::null_mut(),
            0,
            ptr::null_mut(),
        )
    };
    assert!(result.is_null());
}
