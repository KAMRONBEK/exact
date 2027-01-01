use super::tools;
use std::path::{Path, PathBuf};

/// The stub host with the real video host, and the sources of `VideoCanvasTest`.
pub fn sources(java: &Path, stubs: &[PathBuf]) -> Vec<PathBuf> {
    const REPLACED: [&str; 4] = [
        "ExactVideoHostStub.kt",
        "GestureControllerStub.kt",
        "ExactTransformsStub.kt",
        "MaterialBackdropStub.kt",
    ];
    const ADDED: [&str; 11] = [
        "video/ExactVideoControlsStub.kt",
        "video/VideoGeometry.kt",
        "video/VideoPositions.kt",
        "video/ExactVideoHost.kt",
        "media/PlaybackServiceStub.kt",
        "media/MediaSource.kt",
        "images/AppFiles.kt",
        "GestureController.kt",
        "GestureStyles.kt",
        "transforms/ExactTransforms.kt",
        "glass/MaterialBackdrop.kt",
    ];
    let hybrid = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut sources: Vec<PathBuf> = stubs
        .iter()
        .filter(|path| !REPLACED.iter().any(|name| path.ends_with(name)))
        .cloned()
        .chain(ADDED.map(|name| java.join(name)))
        .chain([hybrid.join("tests/jvm/VideoCanvasTest.kt")])
        .collect();
    sources.sort();
    sources
}

/// Check the host without optional features and remove compile-only facades before playback.
pub fn check(jdk: &tools::Jdk, stub_video_classes: &Path) {
    use super::run_checked;
    use std::fs;

    assert!(!stub_video_classes
        .join("exact/android/images/AppImages.class")
        .exists());
    fs::remove_file(stub_video_classes.join("exact/android/ExactPickerHostStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/TimePickerStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/FileDropsStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/FilePickerStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/ShowPickerStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/SelectMenuStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/ListRevealsStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/ListStripStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/RevealResultsStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/SceneOverflowStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/ChildOrderStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/ProgressStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/PlayerReportsStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/MediaSeekStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/MotionResultsStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/MotionTransactionStubKt.class"))
        .unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/PlaybackLevelStubKt.class")).unwrap();
    for stub in [
        "VideoAlphaStubKt",
        "VideoCutsStubKt",
        "VideoPartStubKt",
        "VideoStartStubKt",
        "VideoPictureStubKt",
        "VideoPosterStubKt",
    ] {
        fs::remove_file(stub_video_classes.join(format!("exact/android/{stub}.class"))).unwrap();
    }
    let plain_video = run_checked(
        jdk.command("javap")
            .args(["-p", "-c"])
            .arg(stub_video_classes.join("exact/android/ExactVideoHost.class")),
        "javap ExactVideoHost",
    );
    assert!(!plain_video.contains("VideoAlphaStubKt."));
    assert!(!plain_video.contains("VideoCutsStubKt."));
    assert!(!plain_video.contains("VideoPartStubKt."));
    assert!(!plain_video.contains("VideoStartStubKt."));
    assert!(!plain_video.contains("VideoPictureStubKt."));
    for absent in [
        "VideoPosterStubKt.",
        "setFilmShows",
        "postInvalidateOnAnimation",
    ] {
        assert!(!plain_video.contains(absent), "{absent} without a poster");
    }
    fs::remove_file(stub_video_classes.join("exact/android/TogglesStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/KeySurfaceStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/ChoiceKeysStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/FocusGroupsStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/FocusStopsStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/ShortcutsStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/SliderStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/FieldCommandsStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/SceneCommandsKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/LayoutPanStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/ScrollSnapStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/PullRefreshStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/ScrollZoomStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/ImageBlurStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/ImageFadeStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/ExactGradientsStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/AtomsStubKt.class")).unwrap();
    fs::remove_file(stub_video_classes.join("exact/android/FieldDecorationsStubKt.class")).unwrap();
    let stub_video_facade =
        stub_video_classes.join("exact/android/ExactNativeViewHostStubKt.class");
    if stub_video_facade.exists() {
        fs::remove_file(&stub_video_facade).unwrap();
    }
    for facade in ["GrowingFieldStubKt", "VerticalInputStubKt"] {
        let path = stub_video_classes.join(format!("exact/android/{facade}.class"));
        if path.exists() {
            fs::remove_file(&path).unwrap();
        }
    }
}
