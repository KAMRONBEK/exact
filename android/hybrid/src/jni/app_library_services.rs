//! JNI bridge connecting compiled app libraries to per-session Android Step 5a services
//! (`exact.android.LibraryServicesHost`, LLP 1279 step 5, P12) and headless background execution.

use super::raw::{exception_pending, new_byte_array, read_byte_array, throw_refusal};
use super::{
    clear_exception, delete_global_ref, delete_local_ref, env_fn, new_global_ref, try_read_jstring,
    JClass, JInt, JLong, JMethodId, JNIEnv, JObject, JString, JValue, JavaVM, ScopedEnv,
    FN_GET_JAVA_VM, FN_GET_METHOD_ID, FN_GET_OBJECT_CLASS, JNI_OK,
};
use crate::app_library::AppLibraries;
use crate::library_services::{
    AndroidBackgroundHooks, AndroidPlatformMainHook, AndroidServiceConfig, LifePusher,
};
use crate::Session;
use exact_library_session::{
    abi, background::BackgroundCancel, LifeEvent, MainClosure, ServiceError,
};
use std::ffi::{c_char, c_void};
use std::path::PathBuf;
use std::ptr;
use std::sync::Arc;
use std::time::Duration;

const FN_CALL_OBJECT_METHOD_A: usize = 36;

// Wire opcodes shared with `exact.android.LibraryServicesHost.call(op, opening, request, payload)`.
const OP_SECRET_READ: i32 = 1;
const OP_SECRET_WRITE: i32 = 2;
const OP_SECRET_DELETE: i32 = 3;
const OP_KEY_MAKE: i32 = 4;
const OP_KEY_PUBLIC: i32 = 5;
const OP_KEY_SIGN: i32 = 6;
const OP_KEY_AGREE: i32 = 7;
const OP_KEY_DELETE: i32 = 8;
const OP_CANCEL_AUTH: i32 = 9;
const OP_ASSET_READ: i32 = 10;
const OP_PICK_FILES: i32 = 11;
const OP_CANCEL_PICK: i32 = 12;
const OP_OPEN_PICKED: i32 = 13;
const OP_RELEASE_PICKED: i32 = 14;
const OP_BG_REGISTER: i32 = 15;
const OP_BG_REQUEST: i32 = 16;
const OP_BG_UNREGISTER: i32 = 17;
const OP_PLATFORM_MAIN: i32 = 18;

struct PendingAndroidMain {
    closure: Option<MainClosure>,
    done: Option<Box<dyn FnOnce(Result<(), ServiceError>) + Send>>,
}

struct JniServicesHost {
    vm: JavaVM,
    host_ref: JObject,
    call_method: JMethodId,
}

// SAFETY: `LibraryServicesHost` synchronizes all state with concurrent maps / atomics and posts UI
// operations to the Android main looper.
unsafe impl Send for JniServicesHost {}
unsafe impl Sync for JniServicesHost {}

impl Drop for JniServicesHost {
    fn drop(&mut self) {
        if let Some(guard) = unsafe { ScopedEnv::attach(self.vm) } {
            unsafe { delete_global_ref(guard.raw(), self.host_ref) };
        }
    }
}

enum CallOutcome {
    Ok(Vec<u8>),
    NotFound,
    Err(String, String),
}

impl JniServicesHost {
    fn invoke(&self, op: i32, opening: u64, request: u64, payload: &[u8]) -> CallOutcome {
        let Some(guard) = (unsafe { ScopedEnv::attach(self.vm) }) else {
            return CallOutcome::Err(
                "E_UNAVAILABLE".into(),
                "could not attach JVM thread for Android service".into(),
            );
        };
        let env = guard.raw();
        unsafe {
            let jbytes = if payload.is_empty() {
                ptr::null_mut()
            } else {
                let arr = new_byte_array(env, payload);
                if arr.is_null() || exception_pending(env) {
                    clear_exception(env);
                    return CallOutcome::Err(
                        "E_IO".into(),
                        "out of memory encoding service call".into(),
                    );
                }
                arr
            };
            let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) -> JObject =
                std::mem::transmute(env_fn(env, FN_CALL_OBJECT_METHOD_A));
            let args = [
                JValue { i: op },
                JValue { j: opening as i64 },
                JValue { j: request as i64 },
                JValue { l: jbytes },
            ];
            let res = call(env, self.host_ref, self.call_method, args.as_ptr());
            if !jbytes.is_null() {
                delete_local_ref(env, jbytes);
            }
            if exception_pending(env) {
                clear_exception(env);
                if !res.is_null() {
                    delete_local_ref(env, res);
                }
                return CallOutcome::Err(
                    "E_UNAVAILABLE".into(),
                    "Android service call threw an exception".into(),
                );
            }
            if res.is_null() {
                return CallOutcome::Ok(Vec::new());
            }
            let bytes = read_byte_array(env, res).unwrap_or_default();
            delete_local_ref(env, res);
            if bytes.is_empty() {
                return CallOutcome::Ok(Vec::new());
            }
            match bytes[0] {
                0 => CallOutcome::Ok(bytes[1..].to_vec()),
                1 => CallOutcome::NotFound,
                _ => {
                    let mut at = 1usize;
                    let code = read_str(&bytes, &mut at).unwrap_or_else(|| "E_UNAVAILABLE".into());
                    let msg = read_str(&bytes, &mut at).unwrap_or_default();
                    CallOutcome::Err(code, msg)
                }
            }
        }
    }
}

unsafe fn get_method(env: JNIEnv, obj: JObject, name: &[u8], sig: &[u8]) -> Option<JMethodId> {
    let get_class: extern "C" fn(JNIEnv, JObject) -> JClass =
        std::mem::transmute(env_fn(env, FN_GET_OBJECT_CLASS));
    let get_method: extern "C" fn(JNIEnv, JClass, *const i8, *const i8) -> JMethodId =
        std::mem::transmute(env_fn(env, FN_GET_METHOD_ID));
    let cls = get_class(env, obj);
    if cls.is_null() {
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

fn push_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn push_i64(out: &mut Vec<u8>, v: i64) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn push_bytes(out: &mut Vec<u8>, b: &[u8]) {
    push_u32(out, b.len() as u32);
    out.extend_from_slice(b);
}

fn push_str(out: &mut Vec<u8>, s: &str) {
    push_bytes(out, s.as_bytes());
}

fn read_u32(bytes: &[u8], at: &mut usize) -> Option<usize> {
    let s = bytes.get(*at..*at + 4)?;
    *at += 4;
    Some(u32::from_le_bytes(s.try_into().ok()?) as usize)
}

fn read_i32(bytes: &[u8], at: &mut usize) -> Option<i32> {
    let s = bytes.get(*at..*at + 4)?;
    *at += 4;
    Some(i32::from_le_bytes(s.try_into().ok()?))
}

fn read_u64(bytes: &[u8], at: &mut usize) -> Option<u64> {
    let s = bytes.get(*at..*at + 8)?;
    *at += 8;
    Some(u64::from_le_bytes(s.try_into().ok()?))
}

fn read_str(bytes: &[u8], at: &mut usize) -> Option<String> {
    let len = read_u32(bytes, at)?;
    let s = bytes.get(*at..*at + len)?;
    *at += len;
    String::from_utf8(s.to_vec()).ok()
}

fn static_code(code: &str) -> &'static str {
    match code {
        "E_CANCELLED" => "E_CANCELLED",
        "E_USER_CANCELLED" => "E_USER_CANCELLED",
        "E_AUTH_FAILED" => "E_AUTH_FAILED",
        "E_LOCKED" => "E_LOCKED",
        "E_DENIED" => "E_DENIED",
        "E_NOT_FOUND" => "E_NOT_FOUND",
        "E_INVALID" => "E_INVALID",
        "E_UNSUPPORTED" => "E_UNSUPPORTED",
        "E_IO" => "E_IO",
        _ => "E_UNAVAILABLE",
    }
}

#[cfg(exact_app_library_secrets)]
struct JniSecretStore(Arc<JniServicesHost>);

#[cfg(exact_app_library_secrets)]
impl exact_service_secrets::native::NativeSecretStore for JniSecretStore {
    fn read(
        &self,
        name: &str,
        options: &exact_service_secrets::native::SecretOptions,
    ) -> Result<Option<Vec<u8>>, exact_service_secrets::native::SecretError> {
        let mut req = Vec::new();
        push_str(&mut req, name);
        req.push(options.accessible as u8);
        req.push(options.unlock as u8);
        push_str(&mut req, options.prompt.as_deref().unwrap_or(""));
        match self
            .0
            .invoke(OP_SECRET_READ, options.scope.0, options.scope.1, &req)
        {
            CallOutcome::Ok(bytes) => Ok(Some(bytes)),
            CallOutcome::NotFound => Ok(None),
            CallOutcome::Err(code, msg) => Err(exact_service_secrets::native::SecretError::new(
                static_code(&code),
                msg,
            )),
        }
    }

    fn write(
        &self,
        name: &str,
        value: &[u8],
        options: &exact_service_secrets::native::SecretOptions,
    ) -> Result<(), exact_service_secrets::native::SecretError> {
        let mut req = Vec::new();
        push_str(&mut req, name);
        req.push(options.accessible as u8);
        req.push(options.unlock as u8);
        push_str(&mut req, options.prompt.as_deref().unwrap_or(""));
        push_bytes(&mut req, value);
        match self
            .0
            .invoke(OP_SECRET_WRITE, options.scope.0, options.scope.1, &req)
        {
            CallOutcome::Ok(_) => Ok(()),
            CallOutcome::NotFound => Ok(()),
            CallOutcome::Err(code, msg) => Err(exact_service_secrets::native::SecretError::new(
                static_code(&code),
                msg,
            )),
        }
    }

    fn delete(
        &self,
        name: &str,
        options: &exact_service_secrets::native::SecretOptions,
    ) -> Result<(), exact_service_secrets::native::SecretError> {
        let mut req = Vec::new();
        push_str(&mut req, name);
        match self
            .0
            .invoke(OP_SECRET_DELETE, options.scope.0, options.scope.1, &req)
        {
            CallOutcome::Ok(_) | CallOutcome::NotFound => Ok(()),
            CallOutcome::Err(code, msg) => Err(exact_service_secrets::native::SecretError::new(
                static_code(&code),
                msg,
            )),
        }
    }

    fn cancel_request(&self, opening: u64, request: u64) {
        let _ = self.0.invoke(OP_CANCEL_AUTH, opening, request, &[]);
    }

    fn cancel_opening(&self, opening: u64) {
        let _ = self.0.invoke(OP_CANCEL_AUTH, opening, 0, &[]);
    }
}

#[cfg(exact_app_library_secrets)]
struct JniHardwareKeys(Arc<JniServicesHost>);

#[cfg(exact_app_library_secrets)]
impl JniHardwareKeys {
    fn decode_key_info(
        bytes: &[u8],
    ) -> Result<exact_service_secrets::native::KeyInfo, exact_service_secrets::native::SecretError>
    {
        if bytes.len() < 2 {
            return Err(exact_service_secrets::native::SecretError::new(
                "E_UNAVAILABLE",
                "truncated hardware key reply",
            ));
        }
        Ok(exact_service_secrets::native::KeyInfo {
            hardware_backed: bytes[0] != 0,
            strong_box: bytes[1] != 0,
            public_key: bytes[2..].to_vec(),
        })
    }
}

#[cfg(exact_app_library_secrets)]
impl exact_service_secrets::native::HardwareKeyStore for JniHardwareKeys {
    fn make(
        &self,
        name: &str,
        options: &exact_service_secrets::native::KeyOptions,
    ) -> Result<exact_service_secrets::native::KeyInfo, exact_service_secrets::native::SecretError>
    {
        let mut req = Vec::new();
        push_str(&mut req, name);
        req.push(options.unlock as u8);
        req.push(u8::from(options.require_hardware));
        match self
            .0
            .invoke(OP_KEY_MAKE, options.scope.0, options.scope.1, &req)
        {
            CallOutcome::Ok(bytes) => Self::decode_key_info(&bytes),
            CallOutcome::NotFound => Err(exact_service_secrets::native::SecretError::new(
                "E_UNAVAILABLE",
                "key creation returned empty",
            )),
            CallOutcome::Err(code, msg) => Err(exact_service_secrets::native::SecretError::new(
                static_code(&code),
                msg,
            )),
        }
    }

    fn public_key(
        &self,
        name: &str,
        options: &exact_service_secrets::native::KeyOptions,
    ) -> Result<
        Option<exact_service_secrets::native::KeyInfo>,
        exact_service_secrets::native::SecretError,
    > {
        let mut req = Vec::new();
        push_str(&mut req, name);
        match self
            .0
            .invoke(OP_KEY_PUBLIC, options.scope.0, options.scope.1, &req)
        {
            CallOutcome::Ok(bytes) => Ok(Some(Self::decode_key_info(&bytes)?)),
            CallOutcome::NotFound => Ok(None),
            CallOutcome::Err(code, msg) => Err(exact_service_secrets::native::SecretError::new(
                static_code(&code),
                msg,
            )),
        }
    }

    fn sign(
        &self,
        name: &str,
        data: &[u8],
        options: &exact_service_secrets::native::KeyOptions,
    ) -> Result<Vec<u8>, exact_service_secrets::native::SecretError> {
        let mut req = Vec::new();
        push_str(&mut req, name);
        req.push(options.unlock as u8);
        push_str(&mut req, options.prompt.as_deref().unwrap_or(""));
        push_bytes(&mut req, data);
        match self
            .0
            .invoke(OP_KEY_SIGN, options.scope.0, options.scope.1, &req)
        {
            CallOutcome::Ok(sig) => Ok(sig),
            CallOutcome::NotFound => Err(exact_service_secrets::native::SecretError::new(
                "E_NOT_FOUND",
                format!("key `{name}` not found"),
            )),
            CallOutcome::Err(code, msg) => Err(exact_service_secrets::native::SecretError::new(
                static_code(&code),
                msg,
            )),
        }
    }

    fn decrypt(
        &self,
        _: &str,
        _: &[u8],
        _: &exact_service_secrets::native::KeyOptions,
    ) -> Result<Vec<u8>, exact_service_secrets::native::SecretError> {
        Err(exact_service_secrets::native::SecretError::new(
            "E_UNSUPPORTED",
            "Android Keystore does not support ECIES decryption on P-256 keys; use ECDH agree() with AES-GCM",
        ))
    }

    fn agree(
        &self,
        name: &str,
        peer_public_key: &[u8],
        options: &exact_service_secrets::native::KeyOptions,
    ) -> Result<Vec<u8>, exact_service_secrets::native::SecretError> {
        let mut req = Vec::new();
        push_str(&mut req, name);
        req.push(options.unlock as u8);
        push_str(&mut req, options.prompt.as_deref().unwrap_or(""));
        push_bytes(&mut req, peer_public_key);
        match self
            .0
            .invoke(OP_KEY_AGREE, options.scope.0, options.scope.1, &req)
        {
            CallOutcome::Ok(shared) => Ok(shared),
            CallOutcome::NotFound => Err(exact_service_secrets::native::SecretError::new(
                "E_NOT_FOUND",
                format!("key `{name}` not found"),
            )),
            CallOutcome::Err(code, msg) => Err(exact_service_secrets::native::SecretError::new(
                static_code(&code),
                msg,
            )),
        }
    }

    fn delete(
        &self,
        name: &str,
        options: &exact_service_secrets::native::KeyOptions,
    ) -> Result<(), exact_service_secrets::native::SecretError> {
        let mut req = Vec::new();
        push_str(&mut req, name);
        match self
            .0
            .invoke(OP_KEY_DELETE, options.scope.0, options.scope.1, &req)
        {
            CallOutcome::Ok(_) | CallOutcome::NotFound => Ok(()),
            CallOutcome::Err(code, msg) => Err(exact_service_secrets::native::SecretError::new(
                static_code(&code),
                msg,
            )),
        }
    }

    fn cancel_request(&self, opening: u64, request: u64) {
        let _ = self.0.invoke(OP_CANCEL_AUTH, opening, request, &[]);
    }

    fn cancel_opening(&self, opening: u64) {
        let _ = self.0.invoke(OP_CANCEL_AUTH, opening, 0, &[]);
    }
}

#[cfg(exact_app_files)]
struct JniAssetBackend(Arc<JniServicesHost>);

#[cfg(exact_app_files)]
impl exact_service_files::AssetBackend for JniAssetBackend {
    fn read_asset(&self, rel_path: &str) -> Result<Vec<u8>, exact_service_files::FileError> {
        let mut req = Vec::new();
        push_str(&mut req, rel_path);
        match self.0.invoke(OP_ASSET_READ, 0, 0, &req) {
            CallOutcome::Ok(bytes) => Ok(bytes),
            CallOutcome::NotFound => Err(exact_service_files::FileError::new(
                "E_NOT_FOUND",
                format!("asset `{rel_path}` not found"),
            )),
            CallOutcome::Err(code, msg) => {
                Err(exact_service_files::FileError::new(static_code(&code), msg))
            }
        }
    }
}

#[cfg(exact_app_files)]
struct JniPickedBackend(Arc<JniServicesHost>);

#[cfg(exact_app_files)]
impl exact_service_files::PickedBackend for JniPickedBackend {
    fn pick(
        &self,
        request: &exact_service_files::PickRequest,
    ) -> Result<Vec<exact_service_files::PickedItem>, exact_service_files::FileError> {
        self.pick_for(0, 0, request)
    }

    fn pick_for(
        &self,
        opening: u64,
        request_id: u64,
        request: &exact_service_files::PickRequest,
    ) -> Result<Vec<exact_service_files::PickedItem>, exact_service_files::FileError> {
        let mut req = Vec::new();
        req.push(u8::from(request.is_dir));
        req.push(u8::from(request.multiple));
        req.push(u8::from(request.writable));
        push_u32(&mut req, request.types.len() as u32);
        for t in &request.types {
            push_str(&mut req, t);
        }
        match self.0.invoke(OP_PICK_FILES, opening, request_id, &req) {
            CallOutcome::Ok(bytes) => {
                let mut at = 0usize;
                let count = read_u32(&bytes, &mut at).ok_or_else(|| {
                    exact_service_files::FileError::new("E_IO", "truncated SAF pick reply")
                })?;
                let mut items = Vec::with_capacity(count);
                for _ in 0..count {
                    let bookmark = read_str(&bytes, &mut at).ok_or_else(|| {
                        exact_service_files::FileError::new("E_IO", "truncated SAF URI")
                    })?;
                    let name = read_str(&bytes, &mut at).ok_or_else(|| {
                        exact_service_files::FileError::new("E_IO", "truncated SAF name")
                    })?;
                    let is_dir = bytes.get(at).copied().unwrap_or(0) != 0;
                    at += 1;
                    items.push(exact_service_files::PickedItem {
                        lease_id: 0,
                        bookmark,
                        name,
                        is_dir,
                        path: None,
                        fd: None,
                    });
                }
                Ok(items)
            }
            CallOutcome::NotFound => Err(exact_service_files::FileError::new(
                "E_CANCELLED",
                "user cancelled SAF document picker",
            )),
            CallOutcome::Err(code, msg) => {
                Err(exact_service_files::FileError::new(static_code(&code), msg))
            }
        }
    }

    fn cancel_pick(&self, opening: u64, request_id: u64) {
        let _ = self.0.invoke(OP_CANCEL_PICK, opening, request_id, &[]);
    }

    fn cancel_opening(&self, opening: u64) {
        let _ = self.0.invoke(OP_CANCEL_PICK, opening, 0, &[]);
    }

    fn open_picked(
        &self,
        bookmark: &str,
        writable: bool,
    ) -> Result<exact_service_files::PickedItem, exact_service_files::FileError> {
        let mut req = Vec::new();
        push_str(&mut req, bookmark);
        req.push(u8::from(writable));
        match self.0.invoke(OP_OPEN_PICKED, 0, 0, &req) {
            CallOutcome::Ok(bytes) => {
                let mut at = 0usize;
                let lease_id = read_u64(&bytes, &mut at).ok_or_else(|| {
                    exact_service_files::FileError::new("E_IO", "truncated SAF lease")
                })?;
                let fd = read_i32(&bytes, &mut at).ok_or_else(|| {
                    exact_service_files::FileError::new("E_IO", "truncated SAF fd")
                })?;
                Ok(exact_service_files::PickedItem {
                    lease_id,
                    bookmark: bookmark.to_owned(),
                    name: String::new(),
                    is_dir: false,
                    path: None,
                    fd: Some(fd),
                })
            }
            CallOutcome::NotFound => Err(exact_service_files::FileError::new(
                "E_NOT_FOUND",
                "SAF document could not be opened",
            )),
            CallOutcome::Err(code, msg) => {
                Err(exact_service_files::FileError::new(static_code(&code), msg))
            }
        }
    }

    fn release_picked(&self, lease_id: u64) {
        let _ = self.0.invoke(OP_RELEASE_PICKED, lease_id, 0, &[]);
    }
}

unsafe fn build_config_from_jni(
    env: JNIEnv,
    host: JObject,
    data_dir: JString,
    caches_dir: JString,
    temp_dir: JString,
) -> Option<AndroidServiceConfig> {
    let mut vm: JavaVM = ptr::null();
    let get_vm: extern "C" fn(JNIEnv, *mut JavaVM) -> JInt =
        std::mem::transmute(env_fn(env, FN_GET_JAVA_VM));
    if get_vm(env, &mut vm) != JNI_OK || vm.is_null() {
        throw_refusal(env, "could not read JavaVM for LibraryServicesHost");
        return None;
    }
    let Some(call_method) = get_method(env, host, b"call\0", b"(IJJ[B)[B\0") else {
        throw_refusal(
            env,
            "LibraryServicesHost is missing call(int, long, long, byte[])",
        );
        return None;
    };
    // Read all path strings before taking a JNI global ref so an early `?` return cannot leak it.
    let data = try_read_jstring(env, data_dir)?;
    let caches = try_read_jstring(env, caches_dir)?;
    let temp = try_read_jstring(env, temp_dir)?;
    let host_ref = new_global_ref(env, host);
    if host_ref.is_null() || exception_pending(env) {
        if !host_ref.is_null() {
            delete_global_ref(env, host_ref);
        }
        throw_refusal(env, "could not retain LibraryServicesHost");
        return None;
    }

    let shared = Arc::new(JniServicesHost {
        vm,
        host_ref,
        call_method,
    });

    let reg_h = shared.clone();
    let req_h = shared.clone();
    let unreg_h = shared.clone();
    let background = AndroidBackgroundHooks {
        register: Some(Arc::new(
            move |task_id, kind, source, earliest, net, power| {
                let mut buf = Vec::new();
                push_str(&mut buf, task_id);
                push_str(&mut buf, kind);
                push_str(&mut buf, source);
                push_i64(
                    &mut buf,
                    earliest.map_or(-1, |v| v.min(i64::MAX as u64) as i64),
                );
                buf.push(u8::from(net));
                buf.push(u8::from(power));
                match reg_h.invoke(OP_BG_REGISTER, 0, 0, &buf) {
                    CallOutcome::Ok(_) | CallOutcome::NotFound => Ok(()),
                    CallOutcome::Err(code, msg) => Err(ServiceError::new(static_code(&code), msg)),
                }
            },
        )),
        request: Some(Arc::new(move |task_id, earliest, net, power| {
            let mut buf = Vec::new();
            push_str(&mut buf, task_id);
            push_i64(
                &mut buf,
                earliest.map_or(-1, |v| v.min(i64::MAX as u64) as i64),
            );
            buf.push(u8::from(net));
            buf.push(u8::from(power));
            match req_h.invoke(OP_BG_REQUEST, 0, 0, &buf) {
                CallOutcome::Ok(_) | CallOutcome::NotFound => Ok(()),
                CallOutcome::Err(code, msg) => Err(ServiceError::new(static_code(&code), msg)),
            }
        })),
        unregister: Some(Arc::new(move |task_id| {
            let mut buf = Vec::new();
            push_str(&mut buf, task_id);
            match unreg_h.invoke(OP_BG_UNREGISTER, 0, 0, &buf) {
                CallOutcome::Ok(_) | CallOutcome::NotFound => Ok(()),
                CallOutcome::Err(code, msg) => Err(ServiceError::new(static_code(&code), msg)),
            }
        })),
    };

    let pm_host = shared.clone();
    let platform_main: AndroidPlatformMainHook = Arc::new(move |closure, done| {
        let boxed = Box::new(PendingAndroidMain {
            closure: Some(closure),
            done: Some(done),
        });
        let ptr = Box::into_raw(boxed) as usize as u64;
        match pm_host.invoke(OP_PLATFORM_MAIN, ptr, 0, &[]) {
            CallOutcome::Ok(_) | CallOutcome::NotFound => {}
            CallOutcome::Err(code, msg) => {
                // `LibraryServicesHost.call(OP_PLATFORM_MAIN, ...)` only returns Err if it did
                // not take ownership of `ptr` (e.g. JVM attach failure); clean up strictly once.
                let mut pending = unsafe { Box::from_raw(ptr as usize as *mut PendingAndroidMain) };
                drop(pending.closure.take());
                if let Some(done) = pending.done.take() {
                    done(Err(ServiceError::new(static_code(&code), msg)));
                }
            }
        }
    });

    let _ = (&data, &caches, &temp);
    Some(AndroidServiceConfig {
        background: Some(background),
        platform_main: Some(platform_main),
        packages: None,
        #[cfg(exact_app_library_secrets)]
        secrets: Some(Arc::new(JniSecretStore(shared.clone()))),
        #[cfg(exact_app_library_secrets)]
        keys: Some(Arc::new(JniHardwareKeys(shared.clone()))),
        #[cfg(exact_app_files)]
        folders: Some(exact_service_files::AppFolders {
            data: PathBuf::from(&data),
            caches: PathBuf::from(&caches),
            temp: PathBuf::from(&temp),
            shared: Some(PathBuf::from(&data)),
            assets: None,
        }),
        #[cfg(exact_app_files)]
        assets: Some(Arc::new(JniAssetBackend(shared.clone()))),
        #[cfg(exact_app_files)]
        picker: Some(Arc::new(JniPickedBackend(shared))),
    })
}

session_jni!(Java_exact_android_LibraryServicesNative_install(
    env, session: &mut Session,
    host: JObject,
    data_dir: JString,
    caches_dir: JString,
    temp_dir: JString,
) -> JLong, fallback(0) {
    if host.is_null() {
        throw_refusal(env, "provide an Android LibraryServicesHost");
        return 0;
    }
    let Some(config) = build_config_from_jni(env, host, data_dir, caches_dir, temp_dir) else {
        return 0;
    };
    let pusher = session.install_library_services(config);
    Box::into_raw(Box::new(pusher)) as usize as JLong
});

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_LibraryServicesNative_pushLife(
    _env: JNIEnv,
    _class: JClass,
    pusher: JLong,
    kind: JInt,
    task_id: JLong,
) {
    if pusher != 0 {
        let p = &*(pusher as usize as *const LifePusher);
        p.push(LifeEvent {
            kind: kind.clamp(0, 255) as u8,
            task_id: task_id.max(0) as u64,
        });
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_LibraryServicesNative_freeLife(
    _env: JNIEnv,
    _class: JClass,
    pusher: JLong,
) {
    if pusher != 0 {
        drop(Box::from_raw(pusher as usize as *mut LifePusher));
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_LibraryServicesNative_invokeMainClosure(
    env: JNIEnv,
    _class: JClass,
    closure_ptr: JLong,
    app: JObject,
    activity: JObject,
    class_loader: JObject,
) {
    if closure_ptr == 0 {
        return;
    }
    let mut pending = Box::from_raw(closure_ptr as usize as *mut PendingAndroidMain);
    let mut vm: JavaVM = ptr::null();
    let get_vm: extern "C" fn(JNIEnv, *mut JavaVM) -> JInt =
        std::mem::transmute(env_fn(env, FN_GET_JAVA_VM));
    let _ = get_vm(env, &mut vm);
    if let Some(closure) = pending.closure.take() {
        let mut handles = abi::PlatformHandles::empty(abi::platform_kind::ANDROID);
        handles.java_vm = vm as *mut c_void;
        handles.class_loader = class_loader;
        handles.android_application = app;
        handles.android_activity = activity;
        closure.run_with(&handles);
    }
    if let Some(done) = pending.done.take() {
        done(Ok(()));
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_LibraryServicesNative_dropMainClosure(
    env: JNIEnv,
    _class: JClass,
    closure_ptr: JLong,
    code: JString,
    message: JString,
) {
    if closure_ptr == 0 {
        return;
    }
    let mut pending = Box::from_raw(closure_ptr as usize as *mut PendingAndroidMain);
    drop(pending.closure.take());
    let code_str = if code.is_null() {
        "E_CANCELLED".to_owned()
    } else {
        try_read_jstring(env, code).unwrap_or_else(|| "E_CANCELLED".to_owned())
    };
    let msg_str = if message.is_null() {
        "session closed".to_owned()
    } else {
        try_read_jstring(env, message).unwrap_or_default()
    };
    if let Some(done) = pending.done.take() {
        done(Err(ServiceError::new(static_code(&code_str), msg_str)));
    }
}

#[no_mangle]
pub extern "C" fn Java_exact_android_LibraryServicesNative_bgCancelNew(
    _env: JNIEnv,
    _class: JClass,
) -> JLong {
    Box::into_raw(Box::new(BackgroundCancel::new())) as usize as JLong
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_LibraryServicesNative_bgCancelTrigger(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
) {
    if handle != 0 {
        (&*(handle as usize as *const BackgroundCancel)).cancel();
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_LibraryServicesNative_bgCancelFree(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
) {
    if handle != 0 {
        drop(Box::from_raw(handle as usize as *mut BackgroundCancel));
    }
}

type AppEntry = unsafe extern "C" fn() -> *const AppLibraries;

/// Opens `libexact_app_code.so` headlessly (no Activity, no JS engine), composes full Android
/// services and network (timers, files/assets, Keystore secrets/keys, pooled HTTP with file
/// folder and background transfers, and WebSockets via the same factory as an open window), runs
/// `source`, honors cancellation on `JobService.onStopJob`, and returns `0` on success, `1` on
/// retryable failure, `2` on invalid input (`P9`, `P11`).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn Java_exact_android_LibraryServicesNative_runBackground(
    env: JNIEnv,
    _class: JClass,
    source: JString,
    class_loader: JObject,
    timeout_ms: JLong,
    cancel_handle: JLong,
    host: JObject,
    data_dir: JString,
    caches_dir: JString,
    temp_dir: JString,
    http_factory: JObject,
    sockets_factory: JObject,
) -> JInt {
    if source.is_null() || class_loader.is_null() || host.is_null() {
        return 2;
    }
    let Some(source_str) = try_read_jstring(env, source) else {
        return 2;
    };
    let Some(config) = build_config_from_jni(env, host, data_dir, caches_dir, temp_dir) else {
        return 2;
    };
    let mut vm: JavaVM = ptr::null();
    let get_vm: extern "C" fn(JNIEnv, *mut JavaVM) -> JInt =
        std::mem::transmute(env_fn(env, FN_GET_JAVA_VM));
    if get_vm(env, &mut vm) != JNI_OK || vm.is_null() {
        return 2;
    }
    // `exact_library.h` guarantees `exact_platform` and its `class_loader` global ref stay valid
    // until process exit; cache the process's immutable pair once so background wakes neither
    // dangle nor leak one global ref per run.
    static BG_PLATFORM: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let platform_ptr = match BG_PLATFORM.get().copied() {
        Some(ptr) => ptr as *const abi::Platform,
        None => {
            let global_loader = new_global_ref(env, class_loader);
            if global_loader.is_null() || exception_pending(env) {
                if !global_loader.is_null() {
                    delete_global_ref(env, global_loader);
                }
                clear_exception(env);
                return 2;
            }
            let boxed = Box::into_raw(Box::new(abi::Platform {
                java_vm: vm as *mut c_void,
                class_loader: global_loader,
            }));
            match BG_PLATFORM.set(boxed as usize) {
                Ok(()) => boxed as *const abi::Platform,
                Err(_) => {
                    let lost = Box::from_raw(boxed);
                    delete_global_ref(env, lost.class_loader);
                    BG_PLATFORM.get().copied().unwrap_or(0) as *const abi::Platform
                }
            }
        }
    };
    if platform_ptr.is_null() {
        return 2;
    }
    let dl = libc::dlopen(
        c"libexact_app_code.so".as_ptr(),
        libc::RTLD_NOW | libc::RTLD_LOCAL,
    );
    if dl.is_null() {
        return 2;
    }
    let sym = libc::dlsym(dl, c"exact_app_libraries".as_ptr() as *const c_char);
    if sym.is_null() {
        return 2;
    }
    let entry: AppEntry = std::mem::transmute(sym);
    let app = entry();
    if app.is_null() {
        return 2;
    }
    let Ok((library, grants_owned)) = (&*app).open_source(&*platform_ptr, &source_str) else {
        return 2;
    };
    let cancel = if cancel_handle == 0 {
        None
    } else {
        Some((&*(cancel_handle as usize as *const BackgroundCancel)).clone())
    };
    let budget = Duration::from_millis(timeout_ms.max(0) as u64);
    let _ = (http_factory, sockets_factory);
    #[cfg(all(exact_app_http, not(exact_no_library_http)))]
    let http = if !http_factory.is_null() {
        let Ok(h) = super::app_library_http::factory_from_jni(env, http_factory) else {
            return 1;
        };
        Some(crate::library_factory::AndroidHttpInstall {
            make_client: h.make_client,
            data_dir: h.data_dir,
            make_transfers: Some(h.make_transfers),
        })
    } else {
        None
    };
    #[cfg(exact_app_sockets)]
    let sockets = if !sockets_factory.is_null() {
        let Ok(s) = super::app_library_sockets::factory_from_jni(env, sockets_factory) else {
            return 1;
        };
        Some(s)
    } else {
        None
    };
    let net = crate::library_factory::AndroidBackgroundNet {
        #[cfg(all(exact_app_http, not(exact_no_library_http)))]
        http,
        #[cfg(exact_app_sockets)]
        sockets,
    };
    match crate::library_factory::run_android_background_with_factory(
        library,
        &grants_owned,
        &config,
        net,
        None,
        &source_str,
        &[],
        budget,
        cancel,
    ) {
        Ok(Ok(_)) => 0,
        Ok(Err(_)) | Err(_) => 1,
    }
}
