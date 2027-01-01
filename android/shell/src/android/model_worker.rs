//! Only acquire borrows the Activity, under ExactWorldSurface.handleLock.
use super::Activity;
use crate::models::Worker;
use jni::errors::{Result, ThrowRuntimeExAndDefault};
use jni::objects::{JByteArray, JClass, JString};
use jni::sys::jlong;
use jni::sys::jstring;
use jni::{jni_str, Env, EnvUnowned, NativeMethod};
use std::ffi::c_void;

unsafe extern "system" fn acquire(_: EnvUnowned<'_>, _: JClass<'_>, handle: jlong) -> jlong {
    // SAFETY: WorldModels holds the view lock and passes its live, nonzero handle.
    let activity = unsafe { &*(handle as *const Activity) };
    activity
        .models
        .worker()
        .map_or(0, |worker| Box::into_raw(Box::new(worker)) as jlong)
}

unsafe extern "system" fn submit<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    worker: jlong,
    place: JString<'local>,
    bytes: JByteArray<'local>,
) -> jstring {
    // SAFETY: the private Java caller transfers the result of acquire exactly once.
    let worker = unsafe { Box::from_raw(worker as *mut Worker) };
    env.with_env(|env| -> Result<jstring> {
        let place = place.try_to_string(env)?;
        let bundle = if bytes.is_null() {
            None
        } else {
            if bytes.len(env)? > 96 << 20 {
                env.throw_new(
                    jni_str!("java/lang/IllegalStateException"),
                    jni_str!("Load a model bundle of at most 96 MiB."),
                )?;
                return Ok(std::ptr::null_mut());
            }
            Some(env.convert_byte_array(&bytes)?)
        };
        let answer = worker(&place, bundle).and_then(|reply| {
            reply
                .recv()
                .unwrap_or_else(|_| Err("The world closed. Reopen the preview.".into()))
        });
        let error = match answer {
            Ok(None) if bytes.is_null() => return Ok(std::ptr::null_mut()),
            Ok(Some(clips)) if !bytes.is_null() => {
                let json = serde_json::to_string(&clips).expect("strings and seconds");
                return Ok(env.new_string(json)?.into_raw());
            }
            Ok(_) => "The world answered a different model operation.".to_owned(),
            Err(why) => why,
        };
        env.throw_new(
            jni_str!("java/lang/IllegalStateException"),
            jni::strings::JNIString::from(error),
        )?;
        Ok(std::ptr::null_mut())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

pub(super) fn register<'local>(
    env: &mut Env<'local>,
    register_surface: impl FnOnce(&mut Env<'local>) -> Result<()>,
) -> Result<()> {
    register_surface(env)?;
    let class = env.find_class(jni_str!("dev/exact/shell/WorldModels"))?;
    // SAFETY: these are the two static native signatures in WorldModels.java.
    unsafe {
        env.register_native_methods(
            &class,
            &[
                NativeMethod::from_raw_parts(
                    jni_str!("acquire"),
                    jni_str!("(J)J"),
                    acquire as *mut c_void,
                ),
                NativeMethod::from_raw_parts(
                    jni_str!("submit"),
                    jni_str!("(JLjava/lang/String;[B)Ljava/lang/String;"),
                    submit as *mut c_void,
                ),
            ],
        )
    }
}
