use super::Sounds;
use crate::wav;
use jni::errors::{Result, ThrowRuntimeExAndDefault};
use jni::objects::{JByteArray, JClass, JObjectArray};
use jni::strings::JNIString;
use jni::sys::{jboolean, jint, jlong};
use jni::{jni_str, Env, EnvUnowned};

macro_rules! entry {
    ($name:ident($env:ident, $sounds:ident: &mut Sounds $(, $arg:ident: $ty:ty)*) -> $out:ty
        $body:block) => {
        entry!($name($env, handle: jlong $(, $arg: $ty)*) -> $out {
            // SAFETY: `open` made the handle, and one thread uses it until `close`.
            let $sounds = unsafe { (handle as *mut Sounds).as_mut() }
                .ok_or(jni::errors::Error::NullPtr("sound handle"))?;
            $body
        });
    };
    ($name:ident($env:ident $(, $arg:ident: $ty:ty)*) -> $out:ty $body:block) => {
        #[no_mangle]
        pub extern "system" fn $name<'frame>(
            mut env: EnvUnowned<'frame>,
            _class: JClass<'frame>,
            $($arg: $ty),*
        ) -> $out {
            env.with_env(|$env: &mut Env| -> Result<$out> { $body })
                .resolve::<ThrowRuntimeExAndDefault>()
        }
    };
}

entry!(Java_exact_android_SoundOutput_open(
    env, files: JObjectArray<'frame, JByteArray<'frame>>, measure: jboolean
) -> jlong {
    let mut clips = Vec::new();
    for index in 0..files.len(env)? {
        let file = files.get_element(env, index)?;
        // The compiler read the same bytes. An empty clip drops its hits.
        clips.push(wav::read(&env.convert_byte_array(&file)?).unwrap_or_default());
    }
    let sounds = Sounds::new(clips, measure);
    Ok(Box::into_raw(Box::new(sounds)) as jlong)
});

entry!(Java_exact_android_SoundOutput_start(env, sounds: &mut Sounds, usage: jint) -> () {
    sounds.start(usage).map_err(|why| {
        env.throw((jni_str!("java/lang/IllegalStateException"), JNIString::from(why)))
            .unwrap_err()
    })
});

entry!(Java_exact_android_SoundOutput_send(
    env, sounds: &mut Sounds, operations: JByteArray<'frame>
) -> jboolean {
    Ok(sounds.remote.send(&env.convert_byte_array(&operations)?))
});

entry!(Java_exact_android_SoundOutput_busy(_env, sounds: &mut Sounds) -> jboolean {
    Ok(sounds.remote.busy())
});

entry!(Java_exact_android_SoundOutput_failed(_env, sounds: &mut Sounds) -> jboolean {
    Ok(sounds.poll_failed())
});

entry!(Java_exact_android_SoundOutput_dropped(_env, sounds: &mut Sounds) -> jint {
    Ok(sounds.remote.take_dropped().late as jint)
});

entry!(Java_exact_android_SoundOutput_stop(_env, sounds: &mut Sounds) -> () {
    sounds.stop();
    Ok(())
});

entry!(Java_exact_android_SoundOutput_close(_env, handle: jlong) -> () {
    // SAFETY: `open` made the handle, and the caller drops it here.
    unsafe { Box::from_raw(handle as *mut Sounds) }.stop();
    Ok(())
});

entry!(Java_exact_android_SoundOutput_latency(_env, sounds: &mut Sounds, baseline: jboolean) -> jint {
    Ok(sounds.latency(baseline))
});

entry!(Java_exact_android_SoundOutput_disconnected(_env, sounds: &mut Sounds) -> jboolean {
    Ok(sounds.stream.as_ref().is_some_and(|stream| stream.failed()))
});

entry!(Java_exact_android_SoundOutput_reopen(_env, sounds: &mut Sounds) -> jboolean {
    Ok(sounds.reopen())
});
