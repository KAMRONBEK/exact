//! What a person or an owned view does to one element.
use super::*;

#[cfg(all(exact_native, exact_hrefs))]
session_jni!(Java_exact_android_HrefNative_pressOrExternalHref(
    env, session: &mut Session,
    revision: JLong,
    node: JInt,
    generation: JInt,
    now_ms: JLong,
    mouse: JString,
) -> JString, fallback(ptr::null_mut()) {
    let mouse = if cfg!(exact_press_detail) { read_jstring(env, mouse) } else { String::new() };
    match session.press_or_href(
        exact_scene::Target::new(revision as u64, node as u32, generation as u32),
        now_ms.max(0) as u64,
        mouse,
    ) {
        Some(url) => new_jstring(env, &url),
        None => ptr::null_mut(),
    }
});

session_jni!(Java_exact_android_Native_text(
    env, session: &mut Session,
    revision: JLong,
    node: JInt,
    generation: JInt,
    value: JString,
    secure: JBoolean,
    now_ms: JLong,
) -> JBoolean, fallback(0) {
    let Some(text) = try_read_jstring_utf16(env, value) else {
        return 0;
    };
    u8::from(session.text_with_capture(
        revision as u64,
        node as u32,
        generation as u32,
        text,
        secure != 0,
        now_ms.max(0) as u64,
    ))
});

target_jni!(Java_exact_android_Native_submit, submit);

session_jni!(Java_exact_android_Native_fieldEditQueued(
    _env, session: &Session,
    revision: JLong,
    node: JInt,
    generation: JInt,
) -> JBoolean, fallback(0) {
    u8::from(session.field_edit_queued(revision as u64, node as u32, generation as u32))
});

#[cfg(all(exact_native, exact_native_views))]
session_jni!(Java_exact_android_NativeMeasurement_report(
    _env, session: &mut Session,
    revision: JLong,
    node: JInt,
    generation: JInt,
    width: JFloat,
    height: JFloat,
    baseline: JFloat,
) -> JBoolean, fallback(0) {
    let target = exact_scene::Target::new(revision as u64, node as u32, generation as u32);
    let baseline = (!baseline.is_nan()).then_some(baseline);
    u8::from(
        session
            .engine
            .set_native_intrinsic(target, (width, height), baseline)
            == exact_engine_api::Verdict::Accepted,
    )
});

/// 1 where the child is laid out again, 0 where nothing changes and -1 for a refusal.
#[cfg(all(exact_native, exact_native_views, exact_native_slots))]
session_jni!(Java_exact_android_SlotNative_offer(
    _env, session: &mut Session,
    node: JInt,
    generation: JInt,
    width: JFloat,
) -> JInt, fallback(-1) {
    use exact_engine_api::Verdict;
    let width = (width >= 0.).then_some(width);
    match session.offer_slot(node as u32, generation as u32, width) {
        Verdict::Accepted => 1,
        Verdict::Idle => 0,
        _ => -1,
    }
});

#[cfg(all(exact_native, exact_composition))]
session_jni!(Java_exact_android_CompositionNative_report(
    env, session: &mut Session,
    revision: JLong,
    node: JInt,
    generation: JInt,
    start: JBoolean,
    value: JString,
    data: JString,
    secure: JBoolean,
    now_ms: JLong,
) -> JBoolean, fallback(0) {
    let Some(text) = try_read_jstring_utf16(env, value) else { return 0 };
    // The selection at start or the marked range at end can split a surrogate pair.
    let mut segment = match try_read_utf16(env, data) {
        Some(units) => crate::fields::decode_utf16_strict(&units).unwrap_or_default(),
        None => return 0,
    };
    let target = exact_scene::Target::new(revision as u64, node as u32, generation as u32);
    let request = (segment.len() as u64) << 1 | u64::from(secure != 0);
    segment.push_str(&text);
    let event = exact_engine_api::Event::Native {
        target,
        kind: if start != 0 {
            exact_scene::NativeEvent::CompositionStart
        } else {
            exact_scene::NativeEvent::CompositionEnd
        },
        request,
        value: segment,
    };
    u8::from(session.run_displayed(revision as u64, generation as u32, event.into(), now_ms.max(0) as u64, false))
});

/// One big-endian record per previous control. Adjacent controls in the same
/// cell share its bounds and keep their positions inside it.
#[cfg(exact_focus_groups)]
#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_FocusNative_order(
    env: JNIEnv,
    _: JClass,
    data: JByteArray,
    focused: JInt,
    key: JInt,
    options: JInt,
) -> JIntArray {
    let Some(bytes) = read_byte_array(env, data) else {
        return ptr::null_mut();
    };
    raw::new_int_array(
        env,
        &crate::focus::focus_order(&bytes, focused, key, options),
    )
}

/// What a key does in a listbox or a tree: the index of the element that takes the focus,
/// -1 to press the focused one, or -2 to leave the key alone.
#[cfg(exact_choice_keys)]
#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_ChoiceNative_choose(
    env: JNIEnv,
    _: JClass,
    group: JByteArray,
    focused: JInt,
    key: JByteArray,
    options: JInt,
) -> JInt {
    let (Some(group), Some(key)) = (read_byte_array(env, group), read_byte_array(env, key)) else {
        return crate::focus::choice::IGNORE;
    };
    crate::focus::choice::choose(&group, focused, &key, options)
}

#[cfg(all(exact_native, exact_key_routes))]
session_jni!(Java_exact_android_KeyNative_send(
    env, session: &mut Session,
    revision: JLong,
    node: JInt,
    generation: JInt,
    key: JString,
    now_ms: JLong,
) -> JBoolean, fallback(0) {
    let Some(key) = try_read_jstring_utf16(env, key) else { return 0 };
    u8::from(session.key(revision as u64, node as u32, generation as u32, key, now_ms.max(0) as u64))
});

/// The atoms of a field's text, which its editor asks for after each edit.
#[cfg(all(exact_native, exact_inline_atoms))]
#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_AtomNative_tokens(
    env: JNIEnv,
    _class: JClass,
    source: JString,
    kinds: JString,
    faces: JString,
    plain: JBoolean,
) -> JString {
    let source = try_read_utf16(env, source).unwrap_or_default();
    let [kinds, faces] = [kinds, faces].map(|text| read_jstring(env, text));
    new_jstring(
        env,
        &crate::fields::atoms(&source, &kinds, &faces, plain != 0),
    )
}

session_jni!(Java_exact_android_Native_nativeEvent(
    env, session: &mut Session,
    revision: JLong,
    node: JInt,
    generation: JInt,
    wire_kind: JInt,
    value: JString,
    now_ms: JLong,
) -> JBoolean, fallback(0), reject(wire_kind < 0) {
    let Some(payload) = try_read_jstring_utf16(env, value) else {
        return 0;
    };
    u8::from(session.native_event(
        revision as u64,
        node as u32,
        generation as u32,
        wire_kind as u32,
        payload,
        now_ms.max(0) as u64,
    ))
});
