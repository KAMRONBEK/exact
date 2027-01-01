//! Multi-window `ExactApp`, `NavSnapshot`, `WindowIntent`, auth-fence, and foldable
//! hinge JNI exports (`LLP 1212.003` D3).

use super::raw::{exception_pending, new_byte_array, read_byte_array, throw_refusal};
use super::{
    call_void_method_a, clear_exception, create_jni, delete_global_ref, delete_local_ref, env_fn,
    get_method_id, get_object_class, new_global_ref, new_string_array, read_jstring, safe_area,
    try_read_jstring, JBoolean, JByteArray, JClass, JFloat, JInt, JLong, JMethodId, JNIEnv,
    JObject, JObjectArray, JString, JWindowFont, JWindowPreferences, JavaVM, ScopedEnv, WindowArgs,
    FN_GET_JAVA_VM, JNI_OK,
};
use crate::Session;
use std::ptr;

pub(super) struct JniCallback {
    pub(super) vm: JavaVM,
    pub(super) global_ref: JObject,
    pub(super) method: JMethodId,
}

// A global reference keeps its class and method alive. Each call attaches its own thread.
unsafe impl Send for JniCallback {}
unsafe impl Sync for JniCallback {}

unsafe fn checked(env: JNIEnv, handle: JObject) -> Option<JObject> {
    if exception_pending(env) {
        clear_exception(env);
        return None;
    }
    (!handle.is_null()).then_some(handle)
}

unsafe fn local_method(
    env: JNIEnv,
    obj: JObject,
    name: &[u8],
    signature: &[u8],
) -> Option<JMethodId> {
    if obj.is_null() {
        return None;
    }
    let cls = checked(env, get_object_class(env, obj))?;
    let method = get_method_id(env, cls, name, signature);
    delete_local_ref(env, cls);
    checked(env, method)
}

impl JniCallback {
    pub(super) unsafe fn new(
        env: JNIEnv,
        obj: JObject,
        name: &[u8],
        signature: &[u8],
    ) -> Option<Self> {
        let mut vm: JavaVM = ptr::null();
        let get_vm: extern "C" fn(JNIEnv, *mut JavaVM) -> JInt =
            std::mem::transmute(env_fn(env, FN_GET_JAVA_VM));
        if obj.is_null() || get_vm(env, &mut vm) != JNI_OK || vm.is_null() {
            return None;
        }
        Some(Self {
            vm,
            method: local_method(env, obj, name, signature)?,
            global_ref: checked(env, new_global_ref(env, obj))?,
        })
    }

    /// The callback must be onAuthFenceWake()V.
    unsafe fn wake(&self) {
        struct LiveWakeOps<'a> {
            env: JNIEnv,
            owner: &'a JniCallback,
        }
        impl crate::jni_measure::WakeOps for LiveWakeOps<'_> {
            fn invoke_wake(&mut self) {
                unsafe {
                    call_void_method_a(
                        self.env,
                        self.owner.global_ref,
                        self.owner.method,
                        ptr::null(),
                    );
                }
            }
            fn exception_pending(&mut self) -> bool {
                unsafe { exception_pending(self.env) }
            }
            fn clear_exception(&mut self) {
                unsafe { clear_exception(self.env) };
            }
        }
        unsafe {
            if let Some(guard) = ScopedEnv::attach(self.vm) {
                let mut ops = LiveWakeOps {
                    env: guard.raw(),
                    owner: self,
                };
                crate::jni_measure::guarded_wake(&mut ops);
            }
        }
    }
}

#[cfg(any(exact_rust_sources, exact_app_http, exact_app_library))]
pub(super) unsafe fn owner_wake(
    env: JNIEnv,
    obj: JObject,
) -> Option<std::sync::Arc<dyn Fn() + Send + Sync>> {
    let Some(callback) = JniCallback::new(env, obj, b"onAuthFenceWake\0", b"()V\0") else {
        throw_refusal(env, "provide an Android owner with onAuthFenceWake()");
        return None;
    };
    Some(std::sync::Arc::new(move || unsafe { callback.wake() }))
}

/// Copy the two package paths while the owner is local to this JNI call.
#[cfg(exact_query_files)]
pub(super) unsafe fn query_folders(env: JNIEnv, owner: JObject) -> [String; 2] {
    use super::JValue;
    const FN_CALL_OBJECT_METHOD_A: usize = 36;
    let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) -> JString =
        std::mem::transmute(env_fn(env, FN_CALL_OBJECT_METHOD_A));
    let Some(method) = local_method(env, owner, b"folder\0", b"(I)Ljava/lang/String;\0") else {
        return Default::default();
    };
    [0, 1].map(|i| {
        let value = call(env, owner, method, &JValue { i });
        if exception_pending(env) {
            clear_exception(env);
            return String::new();
        }
        let path = try_read_jstring(env, value).unwrap_or_default();
        delete_local_ref(env, value);
        if exception_pending(env) {
            clear_exception(env);
            return String::new();
        }
        path
    })
}

impl Drop for JniCallback {
    fn drop(&mut self) {
        unsafe {
            if let Some(guard) = ScopedEnv::attach(self.vm) {
                delete_global_ref(guard.raw(), self.global_ref);
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_Native_appCreate(
    env: JNIEnv,
    _class: JClass,
    plan_bytes: JByteArray,
) -> JLong {
    create_app(env, plan_bytes, |_| {})
}

#[cfg(exact_kept_mutations)]
#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_KeptMutationsNative_bind(
    env: JNIEnv,
    _class: JClass,
    handle: JLong,
    folder: JString,
) {
    if handle == 0 {
        return;
    }
    let app = &*(handle as *const crate::window::AndroidApp);
    // An empty path cannot open a store. The app stays open and sends fail with storage.
    let folder = try_read_jstring(env, folder).unwrap_or_default();
    app.set_kept_folder(folder);
}

#[cfg(exact_kept_mutations)]
#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_KeptMutationsNative_release(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
) {
    if handle != 0 {
        let app = &*(handle as *const crate::window::AndroidApp);
        app.release_kept();
    }
}

unsafe fn create_app(
    env: JNIEnv,
    plan_bytes: JByteArray,
    configure: impl FnOnce(&mut crate::window::AndroidApp),
) -> JLong {
    let Some(bytes) = read_byte_array(env, plan_bytes) else {
        return 0;
    };
    match crate::window::AndroidApp::from_bytes(&bytes) {
        Ok(mut app) => {
            configure(&mut app);
            Box::into_raw(Box::new(app)) as JLong
        }
        Err(refusal) => {
            throw_refusal(env, &format!("the app refused the plan: {refusal}"));
            0
        }
    }
}

/// Name the collection of a new app and the folder of its records.
#[cfg(exact_collection)]
#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_CollectionNative_bind(
    env: JNIEnv,
    _class: JClass,
    app: JLong,
    declaration: JByteArray,
    files: JString,
) {
    if app == 0 {
        throw_refusal(env, "A collection requires an Android app session");
        return;
    }
    let app = &*(app as *const crate::window::AndroidApp);
    let Some(declaration) = read_byte_array(env, declaration) else {
        return;
    };
    let Some(files) = try_read_jstring(env, files) else {
        return;
    };
    if let Err(refusal) = app.keep_collection(&declaration, files.as_ref()) {
        throw_refusal(env, &refusal);
    }
}

/// # Safety
/// The delivery host must own the new app exclusively and bind it before opening any window.
#[cfg(exact_android_delivery)]
#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_ExactDelivery_bindRelease(
    _env: JNIEnv,
    _delivery: JObject,
    app: JLong,
    sequence: JLong,
) {
    let app = &mut *(app as *mut crate::window::AndroidApp);
    app.release_sequence = sequence as u64;
}

#[cfg(exact_root_settings)]
#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_SettingsNative_createApp(
    env: JNIEnv,
    preferences: JObject,
    plan: JByteArray,
) -> JLong {
    use crate::window::settings::Preferences;
    let Some(callback) = JniCallback::new(
        env,
        preferences,
        b"setting\0",
        b"(Ljava/lang/String;Ljava/lang/String;I)Ljava/lang/String;\0",
    ) else {
        throw_refusal(env, "cannot attach the Android preferences store");
        return 0;
    };
    create_app(env, plan, |app| {
        let store = Preferences(move |key: &str, value: Option<&str>| callback.setting(key, value));
        app.settings = Some(std::sync::Arc::new(store));
    })
}

#[cfg(exact_root_settings)]
impl JniCallback {
    /// The callback must be SettingsNative.setting(String, String?, Int).
    unsafe fn setting(&self, key: &str, value: Option<&str>) -> Option<String> {
        use super::{new_jstring, try_read_jstring_utf16, JValue};
        const FN_CALL_OBJECT_METHOD_A: usize = 36;
        let guard = ScopedEnv::attach(self.vm)?;
        let env = guard.raw();
        let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) -> JString =
            std::mem::transmute(env_fn(env, FN_CALL_OBJECT_METHOD_A));
        let name = new_jstring(env, key);
        let mut text = ptr::null_mut();
        let mut result = ptr::null_mut();
        let read = (|| {
            if name.is_null() || exception_pending(env) {
                return None;
            }
            if let Some(value) = value {
                text = new_jstring(env, value);
                if text.is_null() || exception_pending(env) {
                    return None;
                }
            }
            let args = [
                JValue { l: name },
                JValue { l: text },
                JValue {
                    i: exact_plan_observe::PERSIST_LIMIT as JInt,
                },
            ];
            result = call(env, self.global_ref, self.method, args.as_ptr());
            if exception_pending(env) {
                result = ptr::null_mut();
                return None;
            }
            try_read_jstring_utf16(env, result)
        })();
        if exception_pending(env) {
            clear_exception(env);
            eprintln!("Android preferences call failed. Check app storage.");
        }
        for reference in [result, text, name] {
            delete_local_ref(env, reference);
        }
        read
    }
}

/// Whether the first page of a window always asks for `viewport-fit="cover"`.
#[cfg(exact_native)]
#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_Native_appOpensCovered(
    _env: JNIEnv,
    _class: JClass,
    app: JLong,
) -> JBoolean {
    let app = &*(app as *const crate::window::AndroidApp);
    u8::from(exact_core_plan::native_tables::opening_viewport_cover(
        app.app.plan(),
    ))
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_Native_appDestroy(
    _env: JNIEnv,
    _class: JClass,
    app_handle: JLong,
) {
    if app_handle != 0 {
        drop(Box::from_raw(app_handle as *mut crate::window::AndroidApp));
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_Native_appFindWindowByTarget(
    env: JNIEnv,
    _class: JClass,
    app_handle: JLong,
    target: JString,
) -> JLong {
    if app_handle == 0 || target.is_null() {
        return 0;
    }
    let app = &*(app_handle as *const crate::window::AndroidApp);
    let key = read_jstring(env, target);
    app.find_window_by_target(&key).unwrap_or(0) as JLong
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_Native_appAuthEpoch(
    _env: JNIEnv,
    _class: JClass,
    app_handle: JLong,
) -> JLong {
    if app_handle == 0 {
        return 0;
    }
    let app = &*(app_handle as *const crate::window::AndroidApp);
    app.auth_epoch() as JLong
}

create_jni!(window Java_exact_android_Native_createInApp);
#[cfg(feature = "ibex-carrier")]
create_jni!(window Java_exact_android_IbexNative_createInAppWithIbc, ibc_bytes);

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn create_in_app_with_kept_and_ibc_inner(
    env: JNIEnv,
    app_handle: JLong,
    session_id: JLong,
    is_primary: JBoolean,
    rooted: JBoolean,
    initial_url: JString,
    saved_nav: JByteArray,
    window: WindowArgs,
    wake_obj: JObject,
) -> JLong {
    if app_handle == 0 {
        return 0;
    }
    let app = &*(app_handle as *const crate::window::AndroidApp);
    #[cfg(exact_root_settings)]
    if app.settings.is_none() {
        throw_refusal(
            env,
            "persisted state requires the Android preferences store",
        );
        return 0;
    }
    let Some(url) = try_read_jstring(env, initial_url) else {
        return 0;
    };
    let Some(nav) = read_byte_array(env, saved_nav) else {
        return 0;
    };
    let Some(kept) = read_byte_array(env, window.kept) else {
        return 0;
    };
    let insets = window.insets;
    #[cfg(exact_rust_sources)]
    let sources = window.sources;
    let Some((inputs, viewport, measure)) = window.read(env, &kept) else {
        return 0;
    };
    #[cfg(not(exact_rust_sources))]
    let wake_box = JniCallback::new(env, wake_obj, b"onAuthFenceWake\0", b"()V\0");
    #[cfg(not(exact_rust_sources))]
    let wake_fn = move || {
        if let Some(ref w) = wake_box {
            w.wake();
        }
    };
    #[cfg(exact_rust_sources)]
    let (inputs, wake_fn) = {
        let Some(wake) = owner_wake(env, wake_obj) else {
            return 0;
        };
        (
            inputs.with_linked_sources(
                sources,
                wake.clone(),
                #[cfg(exact_query_files)]
                query_folders(env, wake_obj),
            ),
            move || wake(),
        )
    };
    #[cfg(all(feature = "tier2-text", exact_tier2_text))]
    let (vm, measurer) = (measure.vm, measure.measurer);
    let booted = Session::new_in_app_with_hook(
        app,
        session_id as u64,
        is_primary != 0,
        rooted != 0,
        &url,
        (!nav.is_empty()).then_some(nav.as_slice()),
        inputs,
        viewport,
        insets,
        measure,
        wake_fn,
        |_engine| {
            #[cfg(all(feature = "tier2-text", exact_tier2_text))]
            if !crate::tier2_text::install_jni(_engine, Some(app.app.plan()), vm, env, measurer) {
                return Err("failed to initialize Android Tier-2 JNI shaper bridge".into());
            }
            Ok(())
        },
    );
    match booted {
        Ok(session) => Box::into_raw(Box::new(session)) as JLong,
        Err(refusal) => {
            throw_refusal(env, &refusal.to_string());
            0
        }
    }
}

#[cfg(any(test, exact_quiet_push))]
session_jni!(Java_exact_android_QuietPush_matches(
    env, session: &Session,
    revision: JLong,
    root: JInt,
    path: JString,
) -> JBoolean, fallback(0) {
    let snap = session.snapshot();
    if snap.header.revision != revision as u64 || session.has_pending_revision() || !session.no_open_dialogs() {
        return 0;
    }
    let Some(page) = crate::window::push_page(snap, session.engine.plan(), &read_jstring(env, path)) else {
        return 0;
    };
    #[cfg(all(exact_native, exact_dialogs))]
    let in_sheet = session.dialogs.in_route_sheet(page);
    #[cfg(not(all(exact_native, exact_dialogs)))]
    let in_sheet = false;
    u8::from(root as u32 == if in_sheet { page } else { 0 })
});

#[cfg(exact_reminder_clicks)]
session_jni!(Java_exact_android_ReminderClicks_activate(
    env, session: &mut Session,
    event: JString,
    now_ms: JLong,
) -> JBoolean, fallback(0) {
    let text = read_jstring(env, event);
    let verdict = session.engine.module_activation("@exact/notifications", "notificationclick", |plan, ty| {
        let shape = exact_js_value::Shape::from_plan(plan, ty).ok()?;
        exact_js_value::from_json_text(&text, &shape).ok()
    });
    #[cfg(exact_local_calls)]
    session.activate_input(verdict);
    session.pump_loader(now_ms.max(0) as u64);
    u8::from(verdict == exact_engine_api::Verdict::Accepted)
});

session_jni!(Java_exact_android_Native_open(
    env, session: &mut Session,
    url: JString,
    now_ms: JLong,
) -> JBoolean, fallback(0) {
    let u = read_jstring(env, url);
    let now = now_ms.max(0) as u64;
    #[cfg(exact_reduced_motion)]
    let opened = session.open_with_motion(&u, super::raw::reduced_motion(env), now);
    #[cfg(not(exact_reduced_motion))]
    let opened = session.open_url_at(&u, now);
    u8::from(opened)
});

session_jni!(Java_exact_android_Native_exportNav(
    env, session: &Session
) -> JByteArray, fallback(ptr::null_mut()) {
    let Some(bytes) = session.export_nav_snapshot() else {
        return ptr::null_mut();
    };
    new_byte_array(env, &bytes)
});

session_jni!(Java_exact_android_Native_restoreNav(
    env, session: &mut Session,
    bytes: JByteArray,
) -> JBoolean, fallback(0), reject(bytes.is_null()) {
    let Some(raw) = read_byte_array(env, bytes) else {
        return 0;
    };
    u8::from(session.restore_nav_snapshot(&raw))
});

session_jni!(Java_exact_android_Native_syncAuthFence(
    _env, session: &mut Session, now_ms: JLong,
) -> JBoolean, fallback(0) {
    u8::from(session.wake_window(now_ms.max(0) as u64))
});

#[cfg(exact_rust_sources)]
session_jni!(Java_exact_android_RustSources_wake(
    _env, session: &mut Session, now_ms: JLong,
) -> JBoolean, fallback(0) {
    u8::from(session.owner_wake(now_ms.max(0) as u64))
});

session_jni!(Java_exact_android_Native_takeWindowIntents(
    env, session: &mut Session
) -> JObjectArray, fallback(ptr::null_mut()) {
    let intents = session.take_window_intents();
    if intents.is_empty() {
        return ptr::null_mut();
    }
    let mut flat = Vec::with_capacity(intents.len() * 4);
    for intent in intents {
        match intent {
            exact_engine_api::WindowIntent::Open {
                url,
                target_id,
                reuse,
                ..
            } => {
                flat.push("open".into());
                flat.push(url);
                flat.push(target_id.unwrap_or_default());
                flat.push(if reuse { "1" } else { "0" }.into());
            }
            exact_engine_api::WindowIntent::Close { force, .. } => {
                flat.push("close".into());
                flat.push(String::new());
                flat.push(String::new());
                flat.push(if force { "1" } else { "0" }.into());
            }
        }
    }
    new_string_array(env, &flat)
});

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn Java_exact_android_Native_setFoldGeometry(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
    dual_screen: JBoolean,
    horizontal: JBoolean,
    hinge_x_dp: JInt,
    hinge_w_dp: JInt,
    hinge_y_dp: JInt,
    hinge_h_dp: JInt,
) {
    if handle == 0 {
        return;
    }
    let session = &mut *(handle as *mut Session);
    session.set_viewport_fold(
        dual_screen != 0,
        horizontal != 0,
        hinge_x_dp.max(0) as u32,
        hinge_w_dp.max(0) as u32,
        hinge_y_dp.max(0) as u32,
        hinge_h_dp.max(0) as u32,
    );
}
