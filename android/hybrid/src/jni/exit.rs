//! The canvas samples the exit of each element that has left on the display clock.
use super::{
    env_fn, new_byte_array, read_byte_array, read_jstring, JBoolean, JByteArray, JClass, JDouble,
    JDoubleArray, JLong, JNIEnv, JSize, JString, FN_SET_DOUBLE_ARRAY_REGION,
};
use crate::exit_player::Exit;

/// Zero for keyframes that this build cannot play.
#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_ExitNative_play(
    env: JNIEnv,
    _: JClass,
    wire: JByteArray,
    width: JDouble,
    height: JDouble,
    x: JDouble,
    y: JDouble,
    scale_x: JDouble,
    scale_y: JDouble,
    rotate: JDouble,
    opacity: JDouble,
    prior: JLong,
    age: JDouble,
) -> JLong {
    let wire = read_byte_array(env, wire).and_then(|bytes| String::from_utf8(bytes).ok());
    let look = [x, y, scale_x, scale_y, rotate, opacity];
    let mut exit = wire.and_then(|wire| Exit::play(&wire, [width, height], look));
    if let (Some(next), Some(previous)) = (exit.as_mut(), (prior as *const Exit).as_ref()) {
        next.carry(previous, age);
    }
    exit.map_or(0, |exit| Box::into_raw(Box::new(exit)) as JLong)
}

/// A departing picture already has its decoded address. A new mount supplies its row.
#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_ExitNative_address(
    env: JNIEnv,
    _: JClass,
    handle: JLong,
    wire: JString,
) -> JByteArray {
    let row;
    let address = if let Some(exit) = (handle as *const Exit).as_ref() {
        exit.address.as_deref()
    } else {
        row = crate::keyframes::wire::decode_base64_wire(&read_jstring(env, wire)).ok();
        row.as_ref().and_then(|m| m.exit_address.as_deref())
    };
    address.map_or(std::ptr::null_mut(), |bytes| new_byte_array(env, bytes))
}

session_jni!(Java_exact_android_ExitNative_turn(
    env, exit: &mut Exit, wire: JString, seconds: JDouble,
) -> JBoolean, fallback(0) {
    let entry = (!wire.is_null()).then(|| read_jstring(env, wire));
    exit.turn(entry.as_deref(), seconds).into()
});

// The live pose in, the returning pose out.
session_jni!(Java_exact_android_ExitNative_back(
    env, exit: &Exit, seconds: JDouble, width: JDouble, height: JDouble, out: JDoubleArray,
) -> JBoolean, fallback(0) {
    let mut live = [0.; 6];
    let get: extern "C" fn(JNIEnv, JDoubleArray, JSize, JSize, *mut JDouble) =
        std::mem::transmute(env_fn(env, super::FN_GET_DOUBLE_ARRAY_REGION));
    get(env, out, 0, 6, live.as_mut_ptr());
    if super::raw::exception_pending(env) { return 0; }
    let Some(look) = exit.back(seconds, [width, height], live) else { return 0 };
    write(env, out, look)
});

/// Write how the element looks to `out`, which holds six numbers. False once it is gone.
#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_ExitNative_sample(
    env: JNIEnv,
    _: JClass,
    handle: JLong,
    seconds: JDouble,
    out: JDoubleArray,
) -> JBoolean {
    let Some(look) = (handle as *mut Exit)
        .as_mut()
        .and_then(|exit| exit.sample(seconds))
    else {
        return 0;
    };
    write(env, out, look)
}

unsafe fn write(env: JNIEnv, out: JDoubleArray, look: [f64; 6]) -> JBoolean {
    let set: extern "C" fn(JNIEnv, JDoubleArray, JSize, JSize, *const JDouble) =
        std::mem::transmute(env_fn(env, FN_SET_DOUBLE_ARRAY_REGION));
    set(env, out, 0, look.len() as JSize, look.as_ptr());
    1
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_ExitNative_end(_: JNIEnv, _: JClass, handle: JLong) {
    if handle != 0 {
        drop(Box::from_raw(handle as *mut Exit));
    }
}
