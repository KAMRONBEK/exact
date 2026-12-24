//! The native methods of `exact.android.DeliveryNative`. A refusal is thrown as an
//! `IllegalStateException` with its reason.

use crate::Updates;
use exact_delivery::host::{prior_crash, prior_from_boot_id};
use jni::errors::{Result, ThrowRuntimeExAndDefault};
use jni::objects::{JByteArray, JClass, JObjectArray, JString};
use jni::strings::JNIString;
use jni::sys::{jboolean, jbyteArray, jlong, jobjectArray};
use jni::{jni_str, Env, EnvUnowned};
use std::path::PathBuf;

fn reported<T>(env: &mut Env<'_>, result: exact_delivery::Result<T>) -> Result<T> {
    result.map_err(|refusal| {
        let reason = JNIString::from(refusal.to_string());
        env.throw((jni_str!("java/lang/IllegalStateException"), reason))
            .unwrap_err()
    })
}

macro_rules! entry {
    ($name:ident($env:ident, $updates:ident: Updates $(, $arg:ident: $ty:ty)* $(,)?)
        -> $out:ty $body:block) => {
        entry!($name($env, handle: jlong $(, $arg: $ty)*) -> $out {
            // `open` leaks each session, so a handle it returned stays valid in this process.
            let $updates = unsafe { (handle as *const Updates).as_ref() }
                .ok_or(jni::errors::Error::NullPtr("delivery handle"))?;
            $body
        });
    };
    ($name:ident($env:ident $(, $arg:ident: $ty:ty)* $(,)?) -> $out:ty $body:block) => {
        #[no_mangle]
        pub extern "system" fn $name<'frame>(
            mut env: EnvUnowned<'frame>,
            _class: JClass<'frame>,
            $($arg: $ty),*
        ) -> $out {
            env.with_env(|$env| -> Result<$out> { $body })
                .resolve::<ThrowRuntimeExAndDefault>()
        }
    };
}

// `prior` is the boot the system reported an end of, or 0, and `crashed` the milliseconds from
// its start to its crash, or a negative number if it did not crash.
entry!(Java_exact_android_DeliveryNative_open(
    env, bootstrap: JByteArray<'frame>, embedded: JByteArray<'frame>, root: JString<'frame>,
    prior: jlong, crashed: jlong
) -> jlong {
    let bootstrap = env.convert_byte_array(&bootstrap)?;
    let embedded = env.convert_byte_array(&embedded)?;
    let root = PathBuf::from(root.try_to_string(env)?);
    let prior = match u64::try_from(crashed) {
        Ok(ms) => prior_crash(prior as u64, ms),
        Err(_) => prior_from_boot_id(prior as u64),
    };
    let updates = reported(env, Updates::open(&bootstrap, &embedded, &root, prior))?;
    Ok(Box::into_raw(Box::new(updates)) as jlong)
});

entry!(Java_exact_android_DeliveryNative_boot(_env, updates: Updates) -> jlong {
    Ok(updates.boot() as jlong)
});

// The verified files of the release that runs, in the order of the names, or null when the
// embedded release runs. A file the release lacks is null.
entry!(Java_exact_android_DeliveryNative_files(
    env, updates: Updates, names: JString<'frame>
) -> jobjectArray {
    let names: Vec<_> = names.try_to_string(env)?.lines().map(str::to_owned).collect();
    let Some(files) = reported(env, updates.files(&names))? else {
        return Ok(std::ptr::null_mut());
    };
    let array = JObjectArray::<JByteArray>::new(env, files.len(), JByteArray::null())?;
    for (index, bytes) in files.iter().enumerate() {
        if let Some(bytes) = bytes {
            let bytes = env.byte_array_from_slice(bytes)?;
            array.set_element(env, index, bytes)?;
        }
    }
    Ok(array.into_raw())
});

entry!(Java_exact_android_DeliveryNative_refuse(env, updates: Updates) -> () {
    reported(env, updates.refuse())
});

entry!(Java_exact_android_DeliveryNative_shown(env, updates: Updates) -> () {
    reported(env, updates.shown())
});

entry!(Java_exact_android_DeliveryNative_healthy(env, updates: Updates) -> () {
    reported(env, updates.healthy())
});

entry!(Java_exact_android_DeliveryNative_crashed(_env, updates: Updates) -> jboolean {
    Ok(updates.crashed())
});

entry!(Java_exact_android_DeliveryNative_stage(
    env, updates: Updates, metadata: JByteArray<'frame>
) -> jbyteArray {
    let metadata = env.convert_byte_array(&metadata)?;
    let missing = reported(env, updates.stage(&metadata))?;
    Ok(env.byte_array_from_slice(missing.as_bytes())?.into_raw())
});

entry!(Java_exact_android_DeliveryNative_blob(
    env, updates: Updates, digest: JString<'frame>, file: JString<'frame>
) -> () {
    let digest = digest.try_to_string(env)?;
    let file = PathBuf::from(file.try_to_string(env)?);
    reported(env, updates.blob(&digest, &file))
});

entry!(Java_exact_android_DeliveryNative_activate(env, updates: Updates) -> () {
    reported(env, updates.activate())
});

entry!(Java_exact_android_DeliveryNative_status(env, updates: Updates) -> jbyteArray {
    Ok(env.byte_array_from_slice(updates.status().as_bytes())?.into_raw())
});
