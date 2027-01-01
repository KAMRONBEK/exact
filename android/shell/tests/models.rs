#![cfg(all(feature = "models", any(target_os = "macos", target_os = "linux")))]
use exact_android_shell::models;
use jni::{jni_sig, jni_str, objects::JValue, InitArgsBuilder, JavaVM};
use std::{
    fs,
    path::Path,
    process::Command,
    sync::{mpsc, Arc, Mutex},
    time::Duration,
};

#[path = "../src/android/model_worker.rs"]
mod bridge;
#[path = "jvm/jdk.rs"]
mod jdk;

struct Activity {
    models: models::ModelPort,
}

#[test]
fn jni_model_worker_preserves_the_bundle_and_reports_closure() {
    let classes = jdk::Scratch::new("models");
    let surface = classes.0.join("ExactWorldSurface.java");
    fs::write(
        &surface,
        r#"
package dev.exact.shell;
public class ExactWorldSurface {
    final Object handleLock = new Object();
    long handle;
    boolean ready;
    boolean destroyed;

    static void refused(ExactWorldSurface surface) {
        try {
            WorldModels.send(surface, "stage", null);
            throw new AssertionError("accepted unavailable surface");
        } catch (IllegalStateException expected) {}
    }
    public static void exercise(long address) throws Exception {
        ExactWorldSurface surface = new ExactWorldSurface();
        surface.handle = address;
        try {
            WorldModels.send(null, "stage", null);
            throw new AssertionError();
        } catch (IllegalArgumentException expected) {}
        refused(surface);
        surface.ready = true;
        surface.destroyed = true;
        refused(surface);
        surface.destroyed = false;
        try {
            WorldModels.send(surface, "stage", new byte[(96 << 20) + 1]);
            throw new AssertionError("accepted oversized bundle");
        } catch (IllegalStateException expected) {
            if (!expected.getMessage().contains("96 MiB")) throw expected;
        }
        ModelDownloadsTest.exercise(surface);
        byte[] file = {0, -1, 1};
        if (!WorldModels.send(surface, "stage", file)) throw new AssertionError();
        if (WorldModels.send(surface, "stage", null)) throw new AssertionError();
        try {
            WorldModels.send(surface, "closed", file);
            throw new AssertionError();
        } catch (IllegalStateException expected) {
            if (!expected.getMessage().contains("closed")) throw expected;
        }
    }
}
"#,
    )
    .unwrap();
    let home = jdk::jdk_home();
    let java =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("models/dev/exact/shell/WorldModels.java");
    assert!(Command::new(home.join("bin/javac"))
        .arg("-d")
        .arg(&classes.0)
        .arg(surface)
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/jvm/ModelDownloadsTest.java"))
        .arg(java.with_file_name("ModelDownloads.java"))
        .arg(java)
        .status()
        .unwrap()
        .success());
    let args = InitArgsBuilder::new()
        .option(format!("-Djava.class.path={}", classes.0.display()))
        .build()
        .unwrap();
    let vm = JavaVM::with_libjvm(args, || Ok(home.join(jdk::jvm_library()))).unwrap();
    let activity = Activity {
        models: Default::default(),
    };
    let (tx, rx) = mpsc::channel();
    let (started, waiting) = mpsc::channel();
    let waiting = Mutex::new(waiting);
    let pending = Mutex::new(None);
    activity.models.publish(Arc::new(move |place, bundle| {
        let (answer, reply) = mpsc::channel();
        match place {
            "held" => {
                *pending.lock().unwrap() = Some(answer);
                started.send(()).unwrap();
                return Ok(reply);
            }
            "await-load" => waiting
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(10))
                .map_err(|_| "missing load")?,
            "release-load" => pending
                .lock()
                .unwrap()
                .take()
                .unwrap()
                .send(Ok(Some(vec![])))
                .unwrap(),
            "clear" if pending.lock().unwrap().is_some() => return Err("frame pending".into()),
            "clear" => (),
            _ => {
                if place == "stage" {
                    let loaded = bundle.as_ref().map(|_| {
                        vec![
                            ("Left".into(), 0.5),
                            ("Look up ↑".into(), 1.25),
                            ("Right".into(), 2.),
                        ]
                    });
                    answer.send(Ok(loaded)).unwrap();
                }
                tx.send((place.to_owned(), bundle)).unwrap();
                return Ok(reply);
            }
        }
        answer.send(Ok(None)).unwrap();
        Ok(reply)
    }));
    vm.attach_current_thread_for_scope(|env| -> jni::errors::Result<()> {
        let helper = classes.0.join("dev/exact/shell/WorldModels.class");
        let hidden = helper.with_extension("hidden");
        fs::rename(&helper, &hidden).unwrap();
        let mut registered = false;
        assert!(bridge::register(env, |_| {
            registered = true;
            Ok(())
        })
        .is_err());
        assert!(registered, "missing helper skipped surface registration");
        assert!(!env.exception_check());
        fs::rename(hidden, helper).unwrap();
        bridge::register(env, |_| Ok(()))?;
        env.call_static_method(
            jni_str!("dev/exact/shell/ExactWorldSurface"),
            jni_str!("exercise"),
            jni_sig!("(J)V"),
            &[JValue::Long(&activity as *const _ as i64)],
        )?;
        Ok(())
    })
    .unwrap();
    let worker = activity.models.worker().unwrap();
    activity.models.publish(Arc::new(|_, _| unreachable!()));
    assert!(Arc::ptr_eq(&worker, &activity.models.worker().unwrap()));
    activity.models.close();
    assert!(activity.models.worker().is_none());
    activity.models.publish(worker);
    assert!(activity.models.worker().is_none());
    drop(activity);
    let file = Some(vec![0, 255, 1]);
    assert_eq!(
        rx.into_iter().collect::<Vec<_>>(),
        [
            ("stage".into(), file.clone()),
            ("stage".into(), file.clone()),
            ("stage".into(), None),
            ("stage".into(), file.clone()),
            ("stage".into(), None),
            ("closed".into(), file)
        ]
    );
}
