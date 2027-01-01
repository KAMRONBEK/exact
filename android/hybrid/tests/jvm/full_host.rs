use super::*;

pub(super) fn check(root: &Path, stage: &TempDir, jdk: &tools::Jdk, run_cp: &std::ffi::OsStr) {
    let stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.AndroidHybridRegressionTest")
            .arg(root.join("android/hybrid/app/proguard-rules.pro"))
            .args(native_event_tags(["pan", "pan-release", "pan-cancel"]).map(|n| n.to_string())),
        "java AndroidHybridRegressionTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.AtomsTest")
            .args(native_event_tags(["atom-press"]).map(|n| n.to_string())),
        "java AtomsTest",
    );
    assert!(
        stdout.contains("AndroidHybridRegressionTest passed"),
        "unexpected JVM output: {stdout}"
    );
    let native = stage.0.join("image-native");
    run_checked(
        jdk.command("javac")
            .args(["--release", "17", "-d"])
            .arg(&native)
            .arg(root.join("android/hybrid/tests/jvm/images/Native.java")),
        "javac images/Native.java",
    );
    let mut image_cp = native.into_os_string();
    image_cp.push(":");
    image_cp.push(&run_cp);
    let events = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(image_cp)
            .arg("exact.android.ImageLoadTest"),
        "java ImageLoadTest",
    );
    let [load] = native_event_tags(["load"]);
    assert_eq!(
        events,
        format!("event 7 3 1 2 {load} [40,30] 9\n").repeat(2)
    );
    for suite in [
        "exact.android.BackdropBlurTest",
        "exact.android.FieldDecorationsTest",
        "exact.android.MarkdownFieldTest",
        "exact.android.StackedVideoTest",
        "exact.android.VideoCutsTest",
        "exact.android.AppHttpRequestTest",
        "exact.android.HttpTransportTest",
        "exact.android.ImageRedirectTest",
        "exact.android.ImageStartTest",
        "exact.android.images.ImageDiskCacheTest",
        "exact.android.SourcePicturesTest",
        "exact.android.ListPlacementTest",
    ] {
        run_checked(
            jdk.command("java")
                .args([SEND_HOST, "-cp"])
                .arg(&run_cp)
                .arg(suite),
            suite,
        );
    }
    let video_stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.VideoCanvasTest"),
        "java VideoCanvasTest",
    );
    assert!(
        video_stdout.contains("VideoCanvasTest: all 10 suites passed"),
        "unexpected VideoCanvasTest output: {video_stdout}"
    );
    let wall_clock_stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.WallClockTest"),
        "java WallClockTest",
    );
    assert!(
        wall_clock_stdout.contains("WallClockTest passed"),
        "unexpected WallClockTest output: {wall_clock_stdout}"
    );
    let gradient_stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.GradientCanvasTest"),
        "java GradientCanvasTest",
    );
    assert!(
        gradient_stdout.contains("GradientCanvasTest: all 8 suites passed"),
        "unexpected GradientCanvasTest output: {gradient_stdout}"
    );
    let shapes = stage.0.join("bound-shapes");
    bound_shapes::write(&shapes);
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.BoundShapesTest")
            .arg(&shapes),
        "java BoundShapesTest",
    );
    let video_controls_stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.VideoControlsTest"),
        "java VideoControlsTest",
    );
    assert!(
        video_controls_stdout.contains("VideoControlsTest: all 13 suites passed"),
        "unexpected VideoControlsTest output: {video_controls_stdout}"
    );
    let http_stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.HttpTransportTest"),
        "java HttpTransportTest",
    );
    assert!(
        http_stdout.contains("HttpTransportTest: all cases passed"),
        "unexpected HttpTransportTest output: {http_stdout}"
    );
}
