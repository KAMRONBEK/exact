//! A press in the JVM sends a permission request to the world host through JNI.
use super::*;

#[test]
#[ignore = "loads the hybrid JNI library built with exact_android_world"]
fn motion_answers_reach_the_game_page() {
    let jdk = tools::Jdk::resolve(&["java"]);
    let android = tools::android_jar(36, false);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let library =
        PathBuf::from(std::env::var_os("EXACT_ANDROID_JNI").expect("set EXACT_ANDROID_JNI"));
    let root = repo_root().join("android/hybrid");
    let stage =
        TempDir(std::env::temp_dir().join(format!("exact-world-motion-{}", std::process::id())));
    fs::create_dir(&stage.0).unwrap();
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(std::env::join_paths([&android, &stdlib]).unwrap())
            .arg(root.join("app/src/main/java/exact/android/world/ExactWorldHost.kt"))
            .arg(root.join("app/src/main/java/exact/android/ExactWorldPostQueue.kt"))
            .arg(root.join("tests/jvm/url/Native.kt"))
            .arg(root.join("tests/jvm/world"))
            .arg("-d")
            .arg(&stage.0),
        "kotlinc WorldMotionTest",
    );

    let source = r#"component App:
  mutation answer as shape string
  action ask:
    postMessage("a", "other")
    postMessage("b", "other")
    postMessage("one", "world")
    postMessage("two", "world")
    send answer = requestPermission("accelerometer", "other")
  view:
    column:
      canvas surface=world() width=80 height=48
      canvas surface=other() width=80 height=48 testId="other"
      button "Shake" press=ask testId="ask"
      text (failed(answer) ? "failed" : answer ?? "waiting")
"#;
    let bytes = contract::compile(source).unwrap().encode();
    let plan = stage.0.join("app.plan");
    fs::write(&plan, &bytes).unwrap();
    let viewport = exact_engine_api::Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let mut session = exact_android::Session::boot(
        &bytes,
        1,
        viewport,
        Default::default(),
        exact_android::FixedMeasure,
    )
    .unwrap();
    let mut mirror = wire::Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    let ask = mirror.by_test_id("ask").unwrap();
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(std::env::join_paths([&stage.0, &android, &stdlib]).unwrap())
            .arg("exact.android.WorldMotionTest")
            .arg(library.canonicalize().unwrap())
            .arg(plan)
            .arg(ask.to_string())
            .arg(mirror.nodes[&ask].generation.to_string())
            .arg(mirror.by_test_id("other").unwrap().to_string()),
        "java WorldMotionTest",
    );
}
