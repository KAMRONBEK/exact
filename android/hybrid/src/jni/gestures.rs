//! Gesture and drag-to-reorder JNI entry points for the Android hybrid host.

use super::raw::{new_int_array, read_byte_array};
use super::{
    env_fn, new_string_array, read_jstring, JArray, JBoolean, JByteArray, JClass, JDouble,
    JDoubleArray, JInt, JIntArray, JLong, JLongArray, JNIEnv, JObjectArray, JSize, JString,
    FN_GET_ARRAY_LENGTH, FN_SET_DOUBLE_ARRAY_REGION, FN_SET_LONG_ARRAY_REGION,
};
use crate::gestures::{ClockRows, HybridGestureSession, STYLE_PROPERTIES};
use std::ffi::c_void;
use std::ptr;

const FN_NEW_DOUBLE_ARRAY: usize = 182;
const FN_GET_LONG_ARRAY_REGION: usize = 204;

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_Native_gestureCreate(
    _env: JNIEnv,
    _class: JClass,
    scaled_touch_slop_dp: JDouble,
) -> JLong {
    Box::into_raw(Box::new(HybridGestureSession::new(scaled_touch_slop_dp))) as JLong
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_Native_gestureDestroy(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
) {
    if handle != 0 {
        drop(Box::from_raw(handle as *mut HybridGestureSession));
    }
}

session_jni!(Java_exact_android_Native_gestureRegisterDsl(
    env, session: &mut HybridGestureSession,
    node_id: JLong,
    dsl: JString,
    height_handle: JBoolean,
) -> JInt, fallback(0) {
    if height_handle != 0 {
        return session.register_height_handle(node_id as u64) as JInt;
    }
    let spec = read_jstring(env, dsl);
    session.register_dsl(node_id as u64, &spec) as JInt
});

session_jni!(Java_exact_android_Native_gestureRetune(
    env, session: &mut HybridGestureSession,
    node_id: JLong,
    from: JString,
    to: JString,
    contact_width: JDouble,
) -> JBoolean, fallback(0) {
    let (from, to) = (read_jstring(env, from), read_jstring(env, to));
    u8::from(session.retune(node_id as u64, &from, &to, contact_width))
});

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_Native_gestureMeasure(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
    node_id: JLong,
    width: JDouble,
) {
    if handle != 0 {
        let session = &mut *(handle as *mut HybridGestureSession);
        session.measure(node_id as u64, width);
    }
}

session_jni!(Java_exact_android_Native_gestureScrollArbitration(
    _env, session: &HybridGestureSession,
    gesture_id: JInt,
    scroller_axes: JInt,
) -> JInt, fallback(0) {
    session.scroll_arbitration(gesture_id as u32, scroller_axes as u32) as JInt
});

session_jni!(Java_exact_android_Native_gestureStepPointer(
    env, session: &mut HybridGestureSession,
    pointer_id: JInt,
    phase: JInt,
    x: JDouble,
    y: JDouble,
    time_s: JDouble,
    leading_edge: JDouble,
    trailing_edge: JDouble,
    hit_nodes: JLongArray,
    still: JBoolean,
) -> JInt, fallback(0) {
    let mut hit_u64 = Vec::new();
    if !hit_nodes.is_null() {
        let len_fn: extern "C" fn(JNIEnv, JArray) -> JSize =
            std::mem::transmute(env_fn(env, FN_GET_ARRAY_LENGTH));
        let len = len_fn(env, hit_nodes);
        if len > 0 {
            let mut raw = vec![0i64; len as usize];
            let get: extern "C" fn(JNIEnv, JLongArray, JSize, JSize, *mut JLong) =
                std::mem::transmute(env_fn(env, FN_GET_LONG_ARRAY_REGION));
            get(env, hit_nodes, 0, len, raw.as_mut_ptr());
            hit_u64 = raw.into_iter().map(|n| n as u64).collect();
        }
    }
    session.set_still(still != 0);
    session.step_pointer(
        pointer_id as u32,
        phase as u32,
        x,
        y,
        time_s,
        leading_edge,
        trailing_edge,
        &hit_u64,
    ) as JInt
});

session_jni!(Java_exact_android_Native_gestureAdvance(
    _env, session: &mut HybridGestureSession,
    now_s: JDouble,
    still: JBoolean,
) -> JInt, fallback(0) {
    session.set_still(still != 0);
    session.advance(now_s) as JInt
});

session_jni!(Java_exact_android_Native_gestureNextDeadline(
    _env, session: &HybridGestureSession
) -> JDouble, fallback(-1.0) {
    session.next_deadline()
});

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_Native_gestureUnregister(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
    node_id: JLong,
    replacing: JBoolean,
) {
    if handle != 0 {
        let session = &mut *(handle as *mut HybridGestureSession);
        session.unregister(node_id as u64, replacing != 0);
    }
}

session_jni!(Java_exact_android_Native_gestureSampleTransform(
    env, session: &mut HybridGestureSession,
    node_id: JLong,
    now_s: JDouble,
    out9: JDoubleArray,
) -> JBoolean, fallback(0), reject(out9.is_null()) {
    let (vals, active) = session.sample_transform(node_id as u64, now_s);
    let set: extern "C" fn(JNIEnv, JDoubleArray, JSize, JSize, *const JDouble) =
        std::mem::transmute(env_fn(env, FN_SET_DOUBLE_ARRAY_REGION));
    set(env, out9, 0, 9, vals.as_ptr());
    #[cfg(any(exact_list_transitions, all(exact_box_transforms, exact_android_keyframes)))]
    if node_id >= 1 << 32 {
        let matrix = session.sample_list(node_id as u64).unwrap_or([f64::NAN; 6]);
        set(env, out9, 9, 6, matrix.as_ptr());
    }
    u8::from(active)
});

session_jni!(Java_exact_android_Native_gestureHandoffBounds(
    env, session: &HybridGestureSession,
    node_id: JLong,
    out2: JDoubleArray,
) -> JBoolean, fallback(0), reject(out2.is_null()) {
    let Some((lo, hi)) = session.handoff_bounds(node_id as u64) else {
        return 0;
    };
    let pair = [lo, hi];
    let set: extern "C" fn(JNIEnv, JDoubleArray, JSize, JSize, *const JDouble) =
        std::mem::transmute(env_fn(env, FN_SET_DOUBLE_ARRAY_REGION));
    set(env, out2, 0, 2, pair.as_ptr());
    1
});

session_jni!(Java_exact_android_Native_gestureTakeHaptics(
    env, session: &mut HybridGestureSession
) -> JIntArray, fallback(ptr::null_mut()) {
    let codes = session.take_haptics();
    if codes.is_empty() {
        return ptr::null_mut();
    }
    new_int_array(env, &codes)
});

session_jni!(Java_exact_android_Native_gestureTakeCommits(
    env, session: &mut HybridGestureSession
) -> JObjectArray, fallback(ptr::null_mut()) {
    let commits = session.take_commits();
    if commits.is_empty() {
        return ptr::null_mut();
    }
    let mut flat = Vec::with_capacity(commits.len() * 3);
    for c in commits {
        flat.push(c.node.to_string());
        flat.push(c.wire_id().to_string());
        flat.push(c.format_payload());
    }
    new_string_array(env, &flat)
});

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_Native_gestureSetStill(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
    still: JBoolean,
) {
    if handle != 0 {
        (*(handle as *mut HybridGestureSession)).set_still(still != 0);
    }
}

session_jni!(Java_exact_android_Native_gestureSetClocks(
    env, session: &mut HybridGestureSession,
    node_id: JLong,
    rows: JDoubleArray,
    now_s: JDouble,
) -> JBoolean, fallback(0) {
    if rows.is_null() {
        return u8::from(session.set_clocks(node_id as u64, None, now_s));
    }
    let mut values: ClockRows = [0.; _];
    let len: extern "C" fn(JNIEnv, JArray) -> JSize =
        std::mem::transmute(env_fn(env, FN_GET_ARRAY_LENGTH));
    if len(env, rows) != values.len() as JSize {
        return 0;
    }
    let get: extern "C" fn(JNIEnv, JDoubleArray, JSize, JSize, *mut JDouble) =
        std::mem::transmute(env_fn(env, super::FN_GET_DOUBLE_ARRAY_REGION));
    get(env, rows, 0, values.len() as JSize, values.as_mut_ptr());
    u8::from(session.set_clocks(node_id as u64, Some(&values), now_s))
});

session_jni!(Java_exact_android_Native_gestureObserveStyle(
    _env, session: &mut HybridGestureSession,
    node_id: JLong,
    prop_code: JInt,
    x: JDouble,
    y: JDouble,
    z: JDouble,
    w: JDouble,
    width: JDouble,
    height: JDouble,
    now_s: JDouble,
) -> JBoolean, fallback(0), reject(prop_code < 0) {
    let (value, size) = ([x, y, z, w], (width, height));
    u8::from(session.observe_box_style(node_id as u64, prop_code as u32, value, size, now_s))
});

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_Native_gestureSyncReorder(
    env: JNIEnv,
    _class: JClass,
    handle: JLong,
    data: JByteArray,
    now_s: JDouble,
) -> JBoolean {
    if handle == 0 || data.is_null() {
        return 0;
    }
    let Some(bytes) = read_byte_array(env, data) else {
        return 0;
    };
    let session = &mut *(handle as *mut HybridGestureSession);
    u8::from(session.sync_reorder_bytes(&bytes, now_s))
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_Native_gestureReorderStepPointer(
    env: JNIEnv,
    _class: JClass,
    handle: JLong,
    pointer_id: JInt,
    phase: JInt,
    root_x: JDouble,
    root_y: JDouble,
    time_s: JDouble,
    hit_nodes: JLongArray,
) -> JInt {
    if handle == 0 || phase < 0 {
        return 0;
    }
    let mut hit: Vec<u64> = Vec::new();
    if !hit_nodes.is_null() {
        let len_fn: extern "C" fn(JNIEnv, *mut c_void) -> JSize =
            std::mem::transmute(env_fn(env, FN_GET_ARRAY_LENGTH));
        let len = len_fn(env, hit_nodes).max(0) as usize;
        if len > 0 {
            let mut raw = vec![0i64; len];
            let get: extern "C" fn(JNIEnv, JLongArray, JSize, JSize, *mut JLong) =
                std::mem::transmute(env_fn(env, FN_GET_LONG_ARRAY_REGION));
            get(env, hit_nodes, 0, len as JSize, raw.as_mut_ptr());
            hit.extend(raw.into_iter().map(|v| v as u64));
        }
    }
    let session = &mut *(handle as *mut HybridGestureSession);
    session.reorder_step_pointer(
        pointer_id as u32,
        phase as u32,
        root_x,
        root_y,
        time_s,
        &hit,
    ) as JInt
}

session_jni!(Java_exact_android_Native_gestureReorderStepScroll(
    _env, session: &mut HybridGestureSession,
    list_node: JLong,
    scroll_y: JDouble,
    now_s: JDouble,
) -> JBoolean, fallback(0) {
    u8::from(session.reorder_step_scroll(list_node as u64, scroll_y, now_s))
});

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_Native_gestureReorderRejectHold(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
    now_s: JDouble,
) {
    if handle != 0 {
        let session = &mut *(handle as *mut HybridGestureSession);
        session.reorder_reject_hold(now_s);
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_Native_gestureReorderCancel(
    _env: JNIEnv,
    _class: JClass,
    handle: JLong,
    now_s: JDouble,
) {
    if handle != 0 {
        let session = &mut *(handle as *mut HybridGestureSession);
        session.reorder_cancel(now_s);
    }
}

session_jni!(Java_exact_android_Native_gestureReorderAutoscroll(
    env, session: &HybridGestureSession,
    out3: JDoubleArray,
) -> JBoolean, fallback(0), reject(out3.is_null()) {
    let Some(vals) = session.reorder_autoscroll() else {
        return 0;
    };
    let set: extern "C" fn(JNIEnv, JDoubleArray, JSize, JSize, *const JDouble) =
        std::mem::transmute(env_fn(env, FN_SET_DOUBLE_ARRAY_REGION));
    set(env, out3, 0, 3, vals.as_ptr());
    1
});

session_jni!(Java_exact_android_Native_gestureReorderLifted(
    env, session: &mut HybridGestureSession,
    now_s: JDouble,
    out_nodes4: JLongArray,
    out_vals9: JDoubleArray,
) -> JBoolean, fallback(0), reject(out_nodes4.is_null() || out_vals9.is_null()) {
    let Some((nodes, vals)) = session.reorder_lifted(now_s) else {
        return 0;
    };
    let set_l: extern "C" fn(JNIEnv, JLongArray, JSize, JSize, *const JLong) =
        std::mem::transmute(env_fn(env, FN_SET_LONG_ARRAY_REGION));
    set_l(env, out_nodes4, 0, 4, nodes.as_ptr());
    let set_d: extern "C" fn(JNIEnv, JDoubleArray, JSize, JSize, *const JDouble) =
        std::mem::transmute(env_fn(env, FN_SET_DOUBLE_ARRAY_REGION));
    set_d(env, out_vals9, 0, 9, vals.as_ptr());
    1
});

session_jni!(Java_exact_android_Native_gestureReorderSiblingOffsets(
    env, session: &mut HybridGestureSession,
    now_s: JDouble,
) -> JDoubleArray, fallback(ptr::null_mut()) {
    let vals = session.reorder_sibling_offsets(now_s);
    let mk: extern "C" fn(JNIEnv, JSize) -> JDoubleArray =
        std::mem::transmute(env_fn(env, FN_NEW_DOUBLE_ARRAY));
    let arr = mk(env, vals.len() as JSize);
    if !arr.is_null() {
        let set: extern "C" fn(JNIEnv, JDoubleArray, JSize, JSize, *const JDouble) =
            std::mem::transmute(env_fn(env, FN_SET_DOUBLE_ARRAY_REGION));
        set(env, arr, 0, vals.len() as JSize, vals.as_ptr());
    }
    arr
});

session_jni!(Java_exact_android_Native_gestureReorderActions(
    env, session: &HybridGestureSession,
    handle_node: JLong,
) -> JObjectArray, fallback(ptr::null_mut()) {
    let avail = session.reorder_available_actions(handle_node as u64);
    let bits = u32::from(avail.can_move_up) | (u32::from(avail.can_move_down) << 1);
    let mut flat = Vec::with_capacity(1 + avail.target_lists.len() * 2);
    flat.push(bits.to_string());
    for (lid, id) in avail.target_lists {
        flat.push(lid.to_string());
        flat.push(id);
    }
    new_string_array(env, &flat)
});

session_jni!(Java_exact_android_Native_gestureReorderStepAction(
    _env, session: &mut HybridGestureSession,
    handle_node: JLong,
    kind: JInt,
    target_list_node: JLong,
    now_s: JDouble,
) -> JBoolean, fallback(0), reject(kind < 0) {
    u8::from(session.reorder_step_action(
        handle_node as u64,
        kind as u32,
        target_list_node as u64,
        now_s,
    ))
});

session_jni!(Java_exact_android_Native_gestureSetBoxStyle(
    _env, session: &mut HybridGestureSession,
    node: JLong,
    prop_code: JInt,
    x: JDouble,
    y: JDouble,
    z: JDouble,
    w: JDouble,
    width: JDouble,
    height: JDouble,
    curve: JInt,
    duration: JDouble,
    delay: JDouble,
    p1: JDouble,
    p2: JDouble,
    p3: JDouble,
    p4: JDouble,
    now: JDouble,
) -> JBoolean, fallback(0) {
    let Some(&property) = STYLE_PROPERTIES.get(prop_code as usize) else {
        return 0;
    };
    session.set_style(
        node as u64,
        property,
        [x, y, z, w],
        (width, height),
        curve,
        duration,
        delay,
        [p1, p2, p3, p4],
        now,
    ) as JBoolean
});

#[cfg(exact_list_transitions)]
session_jni!(Java_exact_android_ListNative_observe(
    env, session: &mut HybridGestureSession,
    node: JLong,
    text: JString,
    curve: JInt,
    duration: JDouble,
    delay: JDouble,
    p1: JDouble,
    p2: JDouble,
    p3: JDouble,
    p4: JDouble,
    now: JDouble,
) -> JBoolean, fallback(0), reject(text.is_null()) {
    let timing = crate::gestures::android_transition(exact_motion::TransitionProperty::Transform,
        curve, duration, delay, [p1,p2,p3,p4]);
    if curve != -1 && timing.is_none() { return 0; }
    session.set_list(node as u64, read_jstring(env, text), timing, now) as JBoolean
});

#[cfg(exact_android_keyframes)]
session_jni!(Java_exact_android_KeyframesNative_play(
    env, session: &mut HybridGestureSession,
    node: JLong,
    wire: JString,
    now: JDouble,
    still: JBoolean,
) -> JInt, fallback(0) {
    let wire = read_jstring(env, wire);
    let follows = session.play_keyframes(node as u64, &wire, now, still != 0);
    follows.map_or(0, |follows| 1 + JInt::from(follows))
});

#[cfg(exact_android_keyframes)]
session_jni!(Java_exact_android_KeyframesNative_fill(
    _env, session: &mut HybridGestureSession,
    node: JLong,
    resting: JInt,
) -> JInt, fallback(resting) {
    session.sample_fill(node as u64, resting as u32) as JInt
});

// `starting` is null, or the row of keyframes that the box has yet to start.
#[cfg(exact_motion_tracks)]
session_jni!(Java_exact_android_MotionResultsNative_tracks(
    env, session: &mut HybridGestureSession,
    node: JLong,
    now: JDouble,
    starting: JString,
) -> JString, fallback(ptr::null_mut()) {
    let starting = (!starting.is_null()).then(|| read_jstring(env, starting));
    let tracks = session.tracks(node as u64, now, starting.as_deref());
    super::new_jstring(env, &tracks)
});

#[test]
fn a_percent_knee_takes_the_width_from_kotlin() {
    let mut session = HybridGestureSession::new(8.);
    assert_ne!(session.register_dsl(1, "swipe(both, knee=25%)"), 0);
    let handle = (&raw mut session) as JLong;
    for (i, (width, commits)) in [(320., true), (600., false), (320., true)]
        .into_iter()
        .enumerate()
    {
        // The width belongs to the node of the card.
        unsafe {
            for (node, width) in [(1, width), (2, 40.)] {
                Java_exact_android_Native_gestureMeasure(
                    ptr::null(),
                    ptr::null_mut(),
                    handle,
                    node,
                    width,
                );
            }
        }
        let start = i as f64 * 3.;
        for (phase, x, t) in [(0, 0., 0.), (1, 12., 0.1), (1, 112., 0.5), (2, 112., 1.)] {
            session.step_pointer(1, phase, x, 0., start + t, 100., 100., &[1]);
        }
        assert_eq!(!session.take_commits().is_empty(), commits, "{width}");
        session.sample_transform(1, start + 2.5);
    }
}

#[test]
fn reduced_motion_reaches_the_session_at_release_and_on_the_next_frame() {
    for reduce_at_lift in [false, true] {
        let mut session = HybridGestureSession::new(8.);
        assert_ne!(session.register_dsl(1, "swipe(both, knee=64)"), 0);
        for (phase, x, t) in [(0, 0., 0.), (1, 12., 0.01), (1, 52., 0.02)] {
            session.step_pointer(1, phase, x, 0., t, 100., 100., &[1]);
        }
        assert_eq!(session.sample_transform(1, 0.02).0[0], 40.);
        let handle = (&raw mut session) as JLong;
        // Neither a lift without a hit chain nor a frame calls back into Java.
        unsafe {
            Java_exact_android_Native_gestureStepPointer(
                ptr::null(),
                ptr::null_mut(),
                handle,
                1,
                2,
                52.,
                0.,
                0.03,
                100.,
                100.,
                ptr::null_mut(),
                reduce_at_lift.into(),
            );
            assert_eq!(session.sample_transform(1, 0.03).1, !reduce_at_lift);
            Java_exact_android_Native_gestureAdvance(ptr::null(), ptr::null_mut(), handle, 0.04, 1);
        }
        let (pose, active) = session.sample_transform(1, 0.04);
        assert_eq!((pose[0], active), (0., false));
    }
}
