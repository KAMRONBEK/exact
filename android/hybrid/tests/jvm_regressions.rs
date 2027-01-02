//! The hybrid JVM check compiles the full host and its stubs against Android 36.
//! The app file reader needs only the JDK and Kotlin.

#[path = "jvm/audio_host.rs"]
mod audio_host;
#[path = "jvm/bound_shapes.rs"]
mod bound_shapes;
#[cfg(exact_collection)]
#[path = "jvm/collection.rs"]
mod collection;
#[path = "jvm/full_host.rs"]
mod full_host;
#[path = "jvm/host_classes.rs"]
mod host_classes;
#[path = "jvm/plain_classes.rs"]
mod plain_classes;
#[path = "jvm/plain_video.rs"]
mod plain_video;
#[path = "jvm/provider.rs"]
mod provider;
#[path = "jvm/tools.rs"]
mod tools;

#[cfg(all(exact_native, exact_android_placement))]
#[path = "../../../engine/core-engine/tests/scroll_placement/shown.rs"]
mod shown;

mod wire;
#[path = "jvm/world.rs"]
mod world;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "jvm/links.rs"]
mod links;
#[cfg(all(exact_reminder_clicks, exact_local_calls))]
#[path = "jvm/reminders.rs"]
mod reminders;

#[path = "jvm/account.rs"]
mod account;
#[path = "jvm/app_files.rs"]
mod app_files;
#[path = "jvm/app_http.rs"]
mod app_http;
#[path = "jvm/app_library.rs"]
mod app_library;
#[path = "jvm/app_surface.rs"]
mod app_surface;
#[path = "jvm/event_streams.rs"]
mod event_streams;
#[path = "jvm/frame_counts.rs"]
mod frame_counts;
#[path = "jvm/kept_secrets.rs"]
mod kept_secrets;
#[path = "jvm/library_http.rs"]
mod library_http;
#[path = "jvm/library_services.rs"]
mod library_services;
#[cfg(exact_orientationlock)]
#[path = "jvm/orientation.rs"]
mod orientation;
#[path = "jvm/pan.rs"]
mod pan;
#[path = "jvm/quiet.rs"]
mod quiet;
#[path = "jvm/share_target.rs"]
mod share_target;
#[path = "jvm/steps.rs"]
mod steps;
use steps::{
    collect_files, names_no_settings_stub, native_event_tags, repo_root, run_checked, TempDir,
};
#[cfg(exact_window_requests)]
#[path = "jvm/window_requests.rs"]
mod window_requests;

/// Android sends the `Host` that a client sets. A JVM does so only with this switch.
const SEND_HOST: &str = "-Dsun.net.http.allowRestrictedHeaders=true";

#[test]
#[ignore = "compiles Android hybrid Kotlin host against android-36/android.jar and runs AndroidHybridRegressionTest on the JVM"]
fn android_hybrid_kotlin_compiles_full_and_stub_and_passes_jvm_regressions() {
    let jdk = tools::Jdk::resolve(&["java", "javac"]);
    let android_jar = tools::android_jar(36, false);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);

    let root = repo_root();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let stage = TempDir(
        std::env::temp_dir().join(format!("exact-android-jvm-{}-{nanos}", std::process::id())),
    );
    let shell_classes = stage.0.join("shell-classes");
    let stub_android_classes = stage.0.join("stub-android-classes");
    let full_classes = stage.0.join("full-classes");
    let stub_classes = stage.0.join("stub-classes");
    let stub_video_classes = stage.0.join("stub-video-classes");
    for d in [
        &shell_classes,
        &stub_android_classes,
        &full_classes,
        &stub_classes,
        &stub_video_classes,
    ] {
        fs::create_dir_all(d).unwrap();
    }

    let mut shell_java = Vec::new();
    collect_files(
        &root.join("android/shell/java"),
        "java",
        None,
        &mut shell_java,
    );
    collect_files(
        &root.join("android/shell/models"),
        "java",
        None,
        &mut shell_java,
    );
    collect_files(
        &root.join("android/hybrid/tests/jvm/webkit_stubs"),
        "java",
        None,
        &mut shell_java,
    );
    run_checked(
        jdk.command("javac")
            .args(["--release", "17", "-cp"])
            .arg(&android_jar)
            .arg("-d")
            .arg(&shell_classes)
            .args(&shell_java),
        "javac android/shell/java",
    );

    let mut jvm_stubs = Vec::new();
    collect_files(
        &root.join("android/hybrid/tests/jvm/stubs"),
        "java",
        None,
        &mut jvm_stubs,
    );
    collect_files(
        &root.join("android/hybrid/tests/jvm/image_stubs"),
        "java",
        None,
        &mut jvm_stubs,
    );
    run_checked(
        jdk.command("javac")
            .args(["--release", "17", "-cp"])
            .arg(&android_jar)
            .arg("-d")
            .arg(&stub_android_classes)
            .args(&jvm_stubs),
        "javac jvm stubs",
    );

    let mut full_kt = Vec::new();
    collect_files(
        &root.join("android/hybrid/app/src/main/java"),
        "kt",
        Some("Stub.kt"),
        &mut full_kt,
    );
    // tests/updates.rs compiles the host with updates.
    full_kt.retain(|path| !path.to_str().unwrap().contains("android/delivery/"));
    full_kt.retain(|p| !p.ends_with("RustSources.kt") && !p.ends_with("QueryFolders.kt"));
    // An app has the host of a world or the one of its own surfaces.
    full_kt.retain(|p| {
        !p.ends_with("world/SurfaceKeyboard.kt")
            && !p.ends_with("world/ExactSurfaceHost.kt")
            && !p.ends_with("world/SurfaceNative.kt")
    });
    // A release uses AppCode.kt, an app without inline atoms no MarkdownLabels.kt,
    // an app that transfers files LibraryTransferService.kt.
    let left_out = [
        "appcode/AppCodeDev.kt",
        "appcode/AppCodeKotlinDev.kt",
        "appcode/LibraryTransfersUnused.kt",
        "appcode/LibraryHttpUnused.kt",
        "atoms/MarkdownLabels.kt",
    ];
    full_kt.retain(|p| !left_out.iter().any(|name| p.ends_with(name)));
    full_kt.push(root.join("android/hybrid/app/src/main/java/exact/android/RustSourcesStub.kt"));
    full_kt.push(root.join("android/hybrid/app/src/main/java/exact/android/DeliveryStub.kt"));
    full_kt.push(root.join("android/hybrid/app/src/main/java/exact/android/ExactProtocolStub.kt"));
    full_kt.push(root.join("android/hybrid/app/src/main/java/exact/android/ExactControlsStub.kt"));
    full_kt.push(root.join("modules/packages/clipboard/android/ClipboardText.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/AndroidHybridRegressionTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ButtonPaintTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/SceneDecodingTests.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/SoundSession.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/DeclaredWidgets.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/live_updates/Declared.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/HttpTransportTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/AppHttpRequestTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/PressAndPriorityTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/OwnerSettleWaitersTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/SplashExitTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/NativePressTest.kt"));
    full_kt.push(root.join("android/tool/src/native_views/SharedPngs.kt"));
    full_kt.push(root.join("android/tool/src/native_views/LentFiles.kt"));
    full_kt.push(root.join("android/tool/src/native_views/ShownFiles.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/share/ShowFileGrants.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/url/Grants.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/capture/CaptureGrants.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/GeometryProjectionTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/FieldGeometryTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/MotionPositionsTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/StillUpdateTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/GrowingFieldTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/CaretTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/HitSlopTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ListRevealsTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ScrollSnapTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/WheelScrollTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/Wave3AccessibilityTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/DatePickerTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/SelectMenuTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/OptionMenusTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/TextLineInkTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/TogglesTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/SliderTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/TextSelectionTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ContextPressTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ScreenDumpTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/PointerInputTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/TouchActionTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/GlyphBackgroundTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/BackdropBlurTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ImageDiskCacheTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ImageEventsTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ImageLoadTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ImageRedirectTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ImageRoomTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ImageStartTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/SourcePicturesTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/FontWeightAxisTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/FrameDocumentTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/FrameTabsTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/VideoCanvasTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/StackedVideoTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/VideoCutsTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ListPlacementTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/WallClockTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/VideoControlsTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/DialogSheetTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/GradientCanvasTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/BoundShapesTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/LayoutPanTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/AtomsTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/FieldDecorationsTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/MarkdownFieldTest.kt"));
    let full_cp = std::env::join_paths([&android_jar, &shell_classes, &stdlib]).unwrap();
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&full_cp)
            .args(&full_kt)
            .arg("-d")
            .arg(&full_classes),
        "kotlinc full + AndroidHybridRegressionTest",
    );
    let host = root.join("android/hybrid/app/src/main/java/exact/android");
    let surface_classes = stage.0.join("surface-classes");
    assert!(!full_classes
        .join("exact/android/QueryFolders.class")
        .exists());
    let mut surfaces = full_kt
        .iter()
        .filter(|file| {
            file.starts_with(root.join("android/hybrid/app"))
                && !file.ends_with("pickers/FileFolders.kt")
                && !file.ends_with("world/WorldModels.kt")
                && !file.ends_with("world/ExactWorldHost.kt")
                && !file.ends_with("ExactWorldPostQueue.kt")
                && !file.ends_with("atoms/Atoms.kt")
                && !file.ends_with("atoms/FieldAtoms.kt")
                && !file.ends_with("text/TextDecoration.kt")
                && !file.ends_with("text/TextLineInk.kt")
        })
        .cloned()
        .collect::<Vec<_>>();
    surfaces.extend([
        host.join("pickers/FileFoldersStub.kt"),
        host.join("world/ExactSurfaceHost.kt"),
        host.join("world/SurfaceNative.kt"),
        host.join("world/SurfaceKeyboard.kt"),
        host.join("atoms/MarkdownLabels.kt"),
        host.join("TextDecorationStub.kt"),
        host.join("TextLineInkStub.kt"),
        root.join("android/hybrid/tests/jvm/MarkdownLabelsTest.kt"),
    ]);
    surfaces.push(root.join("android/hybrid/tests/jvm/SoundSession.kt"));
    surfaces.push(root.join("android/hybrid/tests/jvm/DeclaredWidgets.kt"));
    surfaces.push(root.join("android/hybrid/tests/jvm/live_updates/Declared.kt"));
    surfaces.push(root.join("modules/packages/clipboard/android/ClipboardText.kt"));
    surfaces.push(root.join("android/hybrid/tests/jvm/share/ShowFileGrants.kt"));
    surfaces.push(root.join("android/hybrid/tests/jvm/url/Grants.kt"));
    surfaces.push(root.join("android/hybrid/tests/jvm/capture/CaptureGrants.kt"));
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&full_cp)
            .args(&surfaces)
            .arg("-d")
            .arg(&surface_classes),
        "kotlinc the activity with the host of an app's own surfaces",
    );

    // D8 keeps unused methods. An ordinary picker must compile without tree references.
    let package = surface_classes.join("exact/android");
    assert!(!package.join("FolderOverflow.class").exists());
    for class in ["FilePicker", "FilePickerKt"] {
        let bytes = fs::read(package.join(format!("{class}.class"))).unwrap();
        for name in [
            "OPEN_DOCUMENT_TREE",
            "Choose folder",
            "too-many-files",
            "10,000",
            "FileFoldersStubKt",
        ] {
            assert!(
                !bytes.windows(name.len()).any(|w| w == name.as_bytes()),
                "{class} keeps {name}"
            );
        }
    }

    // Run the compiled controller and canvas with framework, image and JNI stand-ins.
    let gesture_classes = stage.0.join("gesture-classes");
    let mut gestures = vec![root.join("android/hybrid/tests/jvm/GestureHandoffTest.java")];
    collect_files(
        &root.join("android/hybrid/tests/jvm/nv_stubs"),
        "java",
        None,
        &mut gestures,
    );
    collect_files(
        &root.join("android/hybrid/tests/jvm/stubs/android/text/style"),
        "java",
        None,
        &mut gestures,
    );
    gestures.extend(
        [
            "android/graphics/Bitmap",
            "android/graphics/BitmapShader",
            "android/graphics/Matrix",
            "android/graphics/Shader",
            "android/graphics/Typeface",
            "android/os/Handler",
            "android/os/LocaleList",
            "android/os/Looper",
            "android/view/Display",
            "android/widget/OverScroller",
            "org/json/JSONArray",
        ]
        .map(|name| root.join(format!("android/hybrid/tests/jvm/stubs/{name}.java"))),
    );
    gestures.push(root.join("android/hybrid/tests/jvm/AtomCanvasTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/LineRoomTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/BaseDirectionTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/FadedHolesTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/ImageFitTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/ImageFadeTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/PixelGridTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/MediaEdgesTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/FrameFitTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/MovingPanelTest.java"));
    gestures.push(
        root.join("android/hybrid/tests/jvm/gesture_stubs/exact/android/images/ImageStore.java"),
    );
    collect_files(
        &root.join("android/hybrid/tests/jvm/gesture_stubs/android"),
        "java",
        None,
        &mut gestures,
    );
    gestures.push(root.join("android/hybrid/tests/jvm/flight/LayoutNative.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/flight/PageKeyframesNative.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/KeyboardDismissalTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/ScrollDragsTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/SnapChangesTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/PinchTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/InterruptedScrollTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/RevealResultsTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/MotionResultsTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/PullRefreshTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/TileReorderTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/ExitMotionTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/SlidingPagesTest.java"));
    gestures
        .push(root.join("android/hybrid/tests/jvm/gesture_stubs/exact/android/ExitNative.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/ScrollClipTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/ScrollZoomTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/KeySurfaceTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/CanvasDragTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/CanvasHandoffTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/CanvasContactTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/KneePressTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/PressFeedbackTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/KeyframesTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/PhotoTimingTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/HoverLookTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/CanvasCaptureTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/WindowBarsTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/DisplayCornerTest.java"));
    gestures
        .push(root.join("android/hybrid/tests/jvm/gesture_stubs/exact/android/CornerNative.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/ScreenTurnTest.java"));
    gestures.push(
        root.join("android/hybrid/tests/jvm/gesture_stubs/exact/android/ScreenTurnNative.java"),
    );
    gestures.push(root.join("android/hybrid/tests/jvm/PointersTest.java"));
    gestures.push(
        root.join("android/hybrid/tests/jvm/gesture_stubs/exact/android/PointersNative.java"),
    );
    gestures.push(root.join("android/hybrid/tests/jvm/DialogBackdropTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/LayerPlacesTest.java"));
    gestures
        .push(root.join("android/hybrid/tests/jvm/gesture_stubs/exact/android/LayerNative.java"));
    let gesture_cp =
        std::env::join_paths([&full_classes, &android_jar, &shell_classes, &stdlib]).unwrap();
    run_checked(
        jdk.command("javac")
            .args(["--release", "17", "-cp"])
            .arg(&gesture_cp)
            .arg("-d")
            .arg(&gesture_classes)
            .args(&gestures),
        "javac GestureHandoffTest",
    );
    let gesture_run_cp = std::env::join_paths([
        &gesture_classes,
        &full_classes,
        &android_jar,
        &shell_classes,
        &stdlib,
    ])
    .unwrap();
    let shares = stage.0.join("share-classes");
    let mut sources = Vec::new();
    collect_files(
        &root.join("android/hybrid/tests/jvm/share"),
        "java",
        None,
        &mut sources,
    );
    run_checked(
        jdk.command("javac")
            .args(["--release", "17", "-cp"])
            .arg(&gesture_run_cp)
            .arg("-d")
            .arg(&shares)
            .args(sources),
        "javac ShareTest",
    );
    let paths = std::iter::once(shares).chain(std::env::split_paths(&gesture_run_cp));
    let paths = std::env::join_paths(paths).unwrap();
    for test in ["ShareTest", "ShowFileTest"] {
        run_checked(
            jdk.command("java")
                .args(["-ea", "-cp"])
                .arg(&paths)
                .arg(format!("exact.android.{test}"))
                .arg(stage.0.join(test)),
            test,
        );
    }
    let markdown_cp = [
        &gesture_classes,
        &stub_android_classes,
        &surface_classes,
        &android_jar,
        &stdlib,
    ];
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(std::env::join_paths(markdown_cp).unwrap())
            .arg("exact.android.MarkdownLabelsTest"),
        "java MarkdownLabelsTest",
    );
    // The real canvas with the input of a surface, whose native half records what it hears.
    let touch_classes = stage.0.join("touch-classes");
    let touch_cp = [
        &touch_classes,
        &gesture_classes,
        &surface_classes,
        &android_jar,
        &shell_classes,
        &stdlib,
    ];
    let tests = root.join("android/hybrid/tests/jvm");
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(std::env::join_paths(&touch_cp[1..]).unwrap())
            .arg(format!("-Xfriend-paths={}", surface_classes.display()))
            .arg(tests.join("surface/Surface.kt"))
            .arg(tests.join("SurfaceTouchTest.kt"))
            .arg(tests.join("NativeSlotsTest.kt"))
            .arg("-d")
            .arg(&touch_classes),
        "kotlinc SurfaceTouchTest and NativeSlotsTest",
    );
    for test in ["SurfaceTouchTest", "NativeSlotsTest"] {
        run_checked(
            jdk.command("java")
                .arg("-cp")
                .arg(std::env::join_paths(touch_cp).unwrap())
                .arg(format!("exact.android.{test}")),
            test,
        );
    }
    run_checked(
        // Compiled code keeps the first `SDK_INT` as a constant, and `SdkLevel` could not change it.
        jdk.command("java")
            .args(["-Xint", "-cp"])
            .arg(&gesture_run_cp)
            .arg("exact.android.GestureHandoffTest"),
        "java GestureHandoffTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&gesture_run_cp)
            .arg("exact.android.StillUpdateTest"),
        "java StillUpdateTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&gesture_run_cp)
            .arg("exact.android.OptionMenusTest"),
        "java OptionMenusTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&gesture_run_cp)
            .arg("exact.android.TextLineInkTest"),
        "java TextLineInkTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&gesture_run_cp)
            .arg("exact.android.ImageFitTest"),
        "java ImageFitTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&gesture_run_cp)
            .arg("exact.android.ImageFadeTest"),
        "java ImageFadeTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&gesture_run_cp)
            .arg("exact.android.LineRoomTest"),
        "java LineRoomTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&gesture_run_cp)
            .arg("exact.android.BaseDirectionTest"),
        "java BaseDirectionTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&gesture_run_cp)
            .arg("exact.android.PixelGridTest"),
        "java PixelGridTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&gesture_run_cp)
            .arg("exact.android.AtomCanvasTest")
            .args(native_event_tags(["atom-press"]).map(|n| n.to_string())),
        "java AtomCanvasTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&gesture_run_cp)
            .arg("exact.android.CanvasCaptureTest")
            .args(native_event_tags(["capture"]).map(|n| n.to_string())),
        "java CanvasCaptureTest",
    );

    #[cfg(all(exact_native, exact_android_placement))]
    shown::exercise(
        jdk.command("java")
            .arg("-cp")
            .arg(&gesture_run_cp)
            .arg("exact.android.CanvasHandoffTest"),
    );

    let mut stub_kt = Vec::new();
    for entry in fs::read_dir(root.join("android/hybrid/app/src/main/java/exact/android")).unwrap()
    {
        let p = entry.unwrap().path();
        if p.extension().and_then(|s| s.to_str()) == Some("kt") {
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if !matches!(
                name,
                "Tier2Shaper.kt" | "InputEditText.kt" | "GestureController.kt" | "GestureStyles.kt"
            ) {
                stub_kt.push(p);
            }
        } else if p.is_dir() {
            let mut sub = Vec::new();
            collect_files(&p, "kt", None, &mut sub);
            stub_kt.extend(sub.into_iter().filter(|f| {
                f.file_name().and_then(|s| s.to_str()).is_some_and(|n| {
                    n.ends_with("Stub.kt")
                        && !matches!(
                            n,
                            "MotionTracksStub.kt"
                                | "ExactVideoControlsStub.kt"
                                | "PlaybackServiceStub.kt"
                                | "ImageDataStub.kt"
                                | "SurfaceKeyboardStub.kt"
                                | "WorldModelsStub.kt"
                                // These need the page of an iframe.
                                | "FrameFormsStub.kt"
                                | "FrameTabsStub.kt"
                                // It stands in for a part of EventStreams.kt.
                                | "SocketStreamStub.kt"
                                // Only a linear gradient needs the alias for its single ramp.
                                | "BackgroundLayersStub.kt"
                                // Only a file input needs the folder stub.
                                | "FileFoldersStub.kt"
                                // They stand in for parts of SelectMenu.kt.
                                | "OptionGroupsStub.kt"
                                | "OptionLinesStub.kt"
                                // It needs the code that an app wrote.
                                | "AppCodeKotlinStub.kt"
                        )
                })
            }));
        }
    }
    stub_kt.sort();
    let stub_cp = std::env::join_paths([&android_jar, &stdlib]).unwrap();
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&stub_cp)
            .args(&stub_kt)
            .arg("-d")
            .arg(&stub_classes),
        "kotlinc core stub variant",
    );

    // An app with gestures and no grid of tiles links the full controller, and D8 gets no
    // TileReorderStubKt.
    let controller_classes = stage.0.join("controller-classes");
    let controller_cp = std::env::join_paths([&stub_classes, &android_jar, &stdlib]).unwrap();
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&controller_cp)
            .arg(format!("-Xfriend-paths={}", stub_classes.display()))
            .arg(root.join("android/hybrid/app/src/main/java/exact/android/GestureController.kt"))
            .arg(root.join("android/hybrid/app/src/main/java/exact/android/GestureStyles.kt"))
            .arg(host.join("motion/MotionTracks.kt"))
            .arg("-d")
            .arg(&controller_classes),
        "kotlinc GestureController with stubs",
    );
    let controller =
        fs::read(controller_classes.join("exact/android/GestureController.class")).unwrap();
    assert!(!controller
        .windows(b"motionTracks".len())
        .any(|w| w == b"motionTracks"));
    // Nor does D8 get AnimationStartStubKt when no animation has an explicit start.
    let tracks = fs::read(controller_classes.join("exact/android/MotionTracksKt.class")).unwrap();
    let start = b"AnimationStartStubKt";
    assert!(!tracks.windows(start.len()).any(|w| w == start));
    // The length before the name tells a class reference from the source map of an inlined call.
    let stub = b"\0\x1fexact/android/TileReorderStubKt";
    assert!(!controller.windows(stub.len()).any(|w| w == stub));
    // D8 keeps an unused private method, so the pinch in a sheet has none.
    assert!(!controller.windows(7).any(|w| w == b"\0\x05pinch"));

    // Compile behavioral plain-app tests against `stub_classes` (`EXACT_NATIVE_VIEWS_ENABLED = false`),
    // then delete the inline-only stub facade class (mirroring `build.sh`) BEFORE executing on `java`
    // to prove zero runtime references to `ExactNativeViewHostStubKt` (no `NoClassDefFoundError` on D8)
    // alongside plain-app occlusion/hit-test/video parity.
    let plain_test_src = stage.0.join("PlainStubParityTest.kt");
    fs::write(
        &plain_test_src,
        r#"package exact.android

import android.view.View

object PlainEditorLines {
    @JvmStatic
    fun main(args: Array<String>) {
        val edit = android.widget.TextView(null)
        val field = SceneNode(1)
        val natural = edit.lineHeight
        for (line in listOf(20f, 60f, 0f)) {
            field.lineHeight = line
            syncFontLines(field, edit, 1.5f, 0)
            val expected = if (line == 0f) natural else (line * 1.5f).toInt()
            check(edit.lineHeight == expected) { "line height ${edit.lineHeight}, expected $expected" }
        }
    }
}

object PlainStubParityTest {
    @JvmStatic
    fun main(args: Array<String>) {
        check(!ROOT_SETTINGS)
        check(!LAYOUT_PANS)
        check(!EXACT_NATIVE_VIEWS_ENABLED) { "stub build must compile with EXACT_NATIVE_VIEWS_ENABLED=false" }
        check(!EXACT_FIELD_SIZING_ENABLED) { "stub build must compile with EXACT_FIELD_SIZING_ENABLED=false" }
        check(!EXACT_HOLES_ENABLED) { "an app without video or native views has nothing behind its canvas" }
        check(!MATERIAL_BACKDROPS)
        check(!EXACT_PAGE)
        check(!EXACT_WALL_CLOCK) { "stub build must compile with EXACT_WALL_CLOCK=false" }
        check(!SCROLL_SNAP && !PULL_REFRESH && !TILE_REORDER && !SCROLL_ZOOM)
        check(!LIST_REVEALS && !FIELD_COMMANDS && !DISCLOSURES)
        check(!CANVAS_SCROLL)
        val measurer = TextMeasurer(1f)
        val price = SceneNode(1).apply { kind = KIND_TEXT }
        val plain = measurer.drawPaintFor(price, -1)
        price.textFlags = 12
        check(measurer.drawPaintFor(price, -1) === plain)
        check(!plain.isStrikeThruText && !plain.isUnderlineText)
        // A label keeps no language that its app does not declare.
        val bases = generateSequence<Class<*>>(SceneNode::class.java) { it.superclass }
        check(bases.none { type -> type.declaredFields.any { it.name == "language" } })
        check(TextMeasurer::class.java.superclass == Any::class.java)
        val s = SceneState()
        val empty = java.nio.ByteBuffer.allocate(45).order(java.nio.ByteOrder.LITTLE_ENDIAN)
        check(s.applyDelta(empty.putLong(1L).putInt(1).put(1.toByte()).array()) == null)
        val leaving = java.nio.ByteBuffer.allocate(45).order(java.nio.ByteOrder.LITTLE_ENDIAN)
        leaving.putLong(2L).putInt(1).put(3.toByte())
        check(runCatching { s.applyDelta(leaving.array()) }.isFailure) { "an exit in an app without exits" }
        val rail = SceneNode(4).apply {
            width = 240f
            contentWidth = 720f
            scrollX = 156f
        }
        val scroller = android.widget.OverScroller(null)
        check(!scroller.releaseScroll(s, rail, true, 0f, 50, 1f))
        check(scroller.releaseScroll(s, rail, true, 400f, 50, 1f) && scroller.finalX == 256)
        // A plain canvas defers quiet samples without allocating a pending map.
        rail.flags = FLAG_SCROLLS or FLAG_DIALOG_ROOT
        rail.height = 60f
        rail.scrollFlags = 2
        rail.quietLo = 0f
        rail.quietHi = 240f
        val sheet = SceneState().apply { nodes[rail.id] = rail }
        val sent = mutableListOf<Float>()
        val queue = CanvasScrollReports(sheet) { _, x -> sent.add(x) }
        queue.queueWrites(rail.id)
        queue.offer(rail, force = false)
        rail.opacity = 0f
        queue.flush(rail.id)
        check(sent.isEmpty()) { "the hidden rail settled in a plain canvas" }
        rail.opacity = 0.5f
        queue.offer(rail, force = false)
        queue.flush(rail.id)
        check(sent == listOf(156f)) { "the visible sheet lost its own rail" }
        val p = SceneNode(1).apply {
            kind = KIND_BOX
            width = 200f
            height = 200f
            opacity = 0.5f
            children = intArrayOf(2, 3)
        }
        val vid = SceneNode(2).apply {
            parentId = 1
            kind = KIND_VIDEO
            width = 100f
            height = 100f
        }
        val roundedCover = SceneNode(3).apply {
            parentId = 1
            kind = KIND_BOX
            width = 100f
            height = 100f
            bgColor = 0xFFFF0000.toInt()
            radiusTL = 24f
            radiusTR = 24f
            radiusBR = 24f
            radiusBL = 24f
        }
        s.nodes[1] = p
        s.nodes[2] = vid
        s.nodes[3] = roundedCover
        s.roots = intArrayOf(1)
        // Plain video app keeps accumulated parentAlpha occlusion so rounded cover inside a 0.5 group never retires visible video.
        check(!s.coveredByLaterSibling(2, 0f, 0f, 100f, 100f, strictOpaqueUnrounded = EXACT_NATIVE_VIEWS_ENABLED)) {
            "plain stub build must not retire video under rounded cover inside translucent group"
        }
        check(!s.isOverflowAncestor(1)) { "plain stub build disables overflow ancestry" }
        check(!s.gradients.hasGradient(1) && !s.gradients.isOpaque(1)) { "plain stub build disables gradients" }
        val btn = SceneNode(4).apply {
            parentId = 1
            kind = KIND_BUTTON
            x = 120f
            y = 10f
            width = 60f
            height = 40f
            flags = FLAG_PRESSABLE
            label = "Tap"
        }
        s.nodes[4] = btn
        p.children = intArrayOf(2, 3, 4)
        check(hitTestScene(s, 0, { null }, 150f, 30f).pressableId == 4) { "plain stub hitTest hits button" }
        check(CanvasAccessibility.hitVirtualAt(s, 150f, 30f, 200f, 200f) == 4) { "plain stub TalkBack hitVirtualAt hits button" }
        check(CanvasAccessibility.hitVirtualAt(s, 50f, 50f, 200f, 200f) == View.NO_ID) { "plain stub TalkBack hitVirtualAt returns NO_ID on non-exposable box" }
        // Plain stub build preserves baseline zero-size occlusion stop.
        val sZero = SceneState()
        sZero.nodes[1] = SceneNode(1).apply {
            kind = KIND_BOX
            width = 200f
            height = 200f
            children = intArrayOf(2, 3)
        }
        sZero.nodes[2] = SceneNode(2).apply {
            parentId = 1
            kind = KIND_BOX
            width = 80f
            height = 80f
        }
        sZero.nodes[3] = SceneNode(3).apply {
            parentId = 1
            kind = KIND_BOX
            width = 0f
            height = 0f
            children = intArrayOf(4)
        }
        sZero.nodes[4] = SceneNode(4).apply {
            parentId = 3
            kind = KIND_BOX
            width = 80f
            height = 80f
            bgColor = 0xFF000000.toInt()
        }
        sZero.roots = intArrayOf(1)
        check(!sZero.coveredByLaterSibling(2, 0f, 0f, 80f, 80f)) {
            "plain stub build keeps baseline zero-size occlusion early exit"
        }
        val parentBox = SceneNode(10).apply {
            kind = KIND_BOX
            width = 100f
            height = 100f
            children = intArrayOf(11)
        }
        val opaqueChild = SceneNode(11).apply {
            parentId = 10
            kind = KIND_BOX
            width = 100f
            height = 100f
            bgColor = 0xFF000000.toInt()
        }
        val sOcc = SceneState().apply {
            nodes[10] = parentBox
            nodes[11] = opaqueChild
            roots = intArrayOf(10)
        }
        check(isNodeOccludedByOpaqueChild(sOcc, parentBox, false, 0, false) {
            error("plain canvas requested a child transform")
        })
        println("PlainStubParityTest passed")
    }
}
"#,
    )
    .unwrap();
    let plain_test_classes = stage.0.join("plain-test-classes");
    fs::create_dir_all(&plain_test_classes).unwrap();
    let plain_compile_cp = std::env::join_paths([&stub_classes, &android_jar, &stdlib]).unwrap();
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&plain_compile_cp)
            .arg(format!("-Xfriend-paths={}", stub_classes.display()))
            .arg(&plain_test_src)
            .arg(root.join("android/hybrid/app/src/main/java/exact/android/scroll/ScrollDrags.kt"))
            .arg(root.join("android/hybrid/app/src/main/java/exact/android/fields/FocusPairs.kt"))
            .arg("-d")
            .arg(&plain_test_classes),
        "kotlinc PlainStubParityTest against stub_classes",
    );
    // An app that hears drags need not place its lists. Its package has no placement classes.
    let drags = fs::read(plain_test_classes.join("exact/android/ScrollDrags.class")).unwrap();
    let placement = b"exact/android/PlacementStub";
    assert!(!drags.windows(placement.len()).any(|w| w == placement));
    // Nor need an app that names the other element of a focus move take keys outside its fields.
    let pairs = fs::read(plain_test_classes.join("exact/android/FocusPairs.class")).unwrap();
    let keys = b"\0\x1eexact/android/KeySurfaceStubKt";
    assert!(!pairs.windows(keys.len()).any(|w| w == keys));
    // An app with dialogs need not style its status bar. Its package has no such class.
    let dialog_classes = stage.0.join("dialog-classes");
    let host = root.join("android/hybrid/app/src/main/java/exact/android");
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&plain_compile_cp)
            .arg(format!("-Xfriend-paths={}", stub_classes.display()))
            .args(
                [
                    "Alerts.kt",
                    "DialogBackdrop.kt",
                    "ExactDialogHost.kt",
                    "SheetDetentState.kt",
                    "SheetPredictiveBackState.kt",
                ]
                .map(|file| host.join("dialogs").join(file)),
            )
            .arg("-d")
            .arg(&dialog_classes),
        "kotlinc dialogs against stub_classes",
    );
    let dialogs = fs::read(dialog_classes.join("exact/android/ExactDialogHost.class")).unwrap();
    let status = b"\0\x1dexact/android/StatusBarStubKt";
    assert!(!dialogs.windows(status.len()).any(|w| w == status));
    let android = stub_classes.join("exact/android");
    let compile_only = include_str!("../compile/compile-only.txt");
    plain_classes::check(&android, compile_only);
    host_classes::check(&jdk, &full_classes, &stub_classes);
    let native_stub = android.join("ExactNativeViewHostStubKt.class");
    if native_stub.try_exists().unwrap() {
        fs::remove_file(native_stub).unwrap();
    }
    let image_classes = stage.0.join("image-classes");
    let java = root.join("android/hybrid/app/src/main/java/exact/android");
    // An app that awaits only a layout change or an exit links no gesture controller.
    let results_classes = stage.0.join("results-classes");
    let mut results_kt = stub_kt.clone();
    results_kt.retain(|p| !p.ends_with("MotionResultsStub.kt"));
    for source in ["MotionResults.kt", "MotionTracksStub.kt"] {
        results_kt.push(java.join("motion").join(source));
    }
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&stub_cp)
            .args(&results_kt)
            .arg("-d")
            .arg(&results_classes),
        "kotlinc motion results without a gesture controller",
    );
    let keys_classes = stage.0.join("keys-classes");
    let mut keys_kt = stub_kt.clone();
    keys_kt.retain(|p| !p.ends_with("KeySurfaceStub.kt") && !p.ends_with("FocusStopsStub.kt"));
    for source in ["KeySurface.kt", "FocusStops.kt", "KeyNames.kt"] {
        keys_kt.push(java.join("keyboard").join(source));
    }
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&stub_cp)
            .args(&keys_kt)
            .arg("-d")
            .arg(&keys_classes),
        "kotlinc keyboard without sliders",
    );
    let focus = run_checked(
        jdk.command("javap")
            .args(["-p", "-c"])
            .arg(keys_classes.join("exact/android/FocusStops.class")),
        "javap FocusStops",
    );
    assert!(!focus.contains("SliderStubKt."));
    assert!(!focus.contains("ChildOrderStubKt."));

    let mut image_kt = stub_kt.clone();
    image_kt.retain(|p| !p.ends_with("ImageStoreStub.kt") && !p.ends_with("ExactSymbolStub.kt"));
    image_kt.push(java.join("symbols/ExactSymbolRenderer.kt"));
    image_kt.retain(|p| {
        !p.ends_with("ExactTransformsStub.kt") && !p.ends_with("VirtualHitTestStub.kt")
    });
    image_kt.push(java.join("transforms/ExactTransforms.kt"));
    image_kt.push(java.join("geometry/VirtualHitTest.kt"));
    image_kt.push(java.join("images/AppFiles.kt"));
    image_kt.push(java.join("images/AppImages.kt"));
    image_kt.retain(|p| !p.ends_with("ImageSizesStub.kt"));
    // This app reads the clock but no UTC offset or format locale.
    image_kt.retain(|p| !p.ends_with("ExactWallClockStub.kt"));
    image_kt.push(java.join("clock/ExactWallClock.kt"));
    image_kt.push(java.join("images/ImageSizes.kt"));
    image_kt.push(java.join("images/ImageShrink.kt"));
    image_kt.push(java.join("images/ImageStore.kt"));
    image_kt.push(java.join("images/stubs/ImageDataStub.kt"));
    image_kt.push(java.join("images/ImageDiskCache.kt"));
    image_kt.push(root.join("android/hybrid/compile/ImageResultsStub.kt"));
    image_kt.push(root.join("android/hybrid/tests/jvm/ImageSizesTest.kt"));
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&stub_cp)
            .args(&image_kt)
            .arg("-d")
            .arg(&image_classes),
        "kotlinc images without handlers",
    );
    // Most apps with pictures ask for no size of one.
    let small_kt = image_kt.iter().map(|p| match p.file_name().unwrap() {
        name if name == "ImageSizes.kt" => java.join("ImageSizesStub.kt"),
        _ => p.clone(),
    });
    let small_kt = small_kt.filter(|p| !p.ends_with("ImageSizesTest.kt"));
    let unsized_classes = stage.0.join("unsized-classes");
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&stub_cp)
            .args(small_kt)
            .arg("-d")
            .arg(unsized_classes),
        "kotlinc images without sizes",
    );
    for stub in ["ImageResultsStubKt", "ImageDataStubKt"] {
        fs::remove_file(image_classes.join(format!("exact/android/images/{stub}.class"))).unwrap();
    }
    let clock = run_checked(
        jdk.command("javap")
            .args(["-p", "-c"])
            .arg(image_classes.join("exact/android/ExactWallClock.class"))
            .arg(image_classes.join("exact/android/ExactWallClock$Companion.class")),
        "javap ExactWallClock",
    );
    for absent in [
        "OffsetWake",
        "Offset(",
        "WallClockSnapshot.copy",
        "ChosenHours",
        "Settings",
        "DateFormat",
    ] {
        assert!(!clock.contains(absent), "{absent} in {clock}");
    }
    let image_cp =
        std::env::join_paths([&stub_android_classes, &image_classes, &android_jar, &stdlib])
            .unwrap();
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(image_cp)
            .arg("exact.android.ImageSizesTest"),
        "java ImageSizesTest (images without handlers)",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(
                std::env::join_paths([&gesture_classes, &image_classes, &android_jar, &stdlib])
                    .unwrap(),
            )
            .arg("exact.android.CanvasHandoffTest$TurnedBox"),
        "java turned box without gestures",
    );
    for classes in [&stub_classes, &image_classes] {
        for file in [
            "ImageEventsStubKt.class",
            "LayoutPanStubKt.class",
            "images/LoadSizesStubKt.class",
            "images/SourcePicturesStubKt.class",
            "PictureCacheStubKt.class",
        ] {
            assert!(compile_only.lines().any(|name| name == file), "{file}");
            fs::remove_file(classes.join("exact/android").join(file)).unwrap();
        }
        let code = run_checked(
            jdk.command("javap")
                .args(["-p", "-c", "-s", "-classpath"])
                .arg(classes)
                .args([
                    "exact.android.ExactActivity",
                    "exact.android.OwnerRepliesKt",
                    "exact.android.ExactCanvasView",
                    "exact.android.NodeBodyKt",
                    "exact.android.FieldScrollLayout",
                    "exact.android.FieldScrollLayout$Contact",
                    "exact.android.GestureController",
                    "exact.android.CanvasHitResult",
                    "exact.android.CanvasHitTestKt",
                    "exact.android.SceneState",
                    "exact.android.SceneMetadataKt",
                ]),
            "javap on the listener-free host",
        );
        for helper in [
            "GestureController.setOnTransformUpdated",
            "ExactFieldHost.syncTransforms",
            "beginSnap",
            "cancelSnapSettle",
            "OverScroller.forceFinished",
            "LayoutPanStubKt",
            "beginLayoutPan",
            "startPanVelocity",
            "rememberPanDown",
            "discardPans",
            "continueLayoutPan",
            "cancelLayoutPan",
            "interruptPan",
            "retireChangedPan",
            "finishInterruptedPan",
            "refreshLayoutPans",
            "includePan",
            "keepPanStart",
            "choosePan",
        ] {
            assert!(!code.contains(helper), "listener-free host kept {helper}");
        }
        let mut plain_classes = Vec::new();
        collect_files(classes, "class", None, &mut plain_classes);
        for class in plain_classes {
            let bytes = fs::read(&class).unwrap();
            for absent in [
                "ImageEventsStubKt",
                "ImageResultsStubKt",
                "LoadSizesStubKt",
                "SourcePicturesStubKt",
                "PictureCacheStubKt",
                "ImageDataStubKt",
                "ImageDataKt",
                "data:image/png;base64,",
                "ImageResults",
                "ImageRequest",
                "bindImageEvents",
            ] {
                assert!(
                    !bytes.windows(absent.len()).any(|s| s == absent.as_bytes()),
                    "plain app references {absent} in {class:?}"
                );
            }
        }
    }
    // Run with the same classes as the plain host archive.
    for file in compile_only.lines().chain([
        "images/ImageSizesStubKt.class",
        "images/ImageSizesStub.class",
    ]) {
        let path = android.join(file);
        if path.try_exists().unwrap() {
            fs::remove_file(path).unwrap();
        }
    }
    let plain_gesture_cp =
        std::env::join_paths([&gesture_classes, &stub_classes, &android_jar, &stdlib]).unwrap();
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&plain_gesture_cp)
            .arg("exact.android.CanvasHandoffTest$PlainFling"),
        "java CanvasHandoffTest without list placement",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(
                std::env::join_paths([
                    &gesture_classes,
                    &plain_test_classes,
                    &stub_classes,
                    &android_jar,
                    &stdlib,
                ])
                .unwrap(),
            )
            .arg("exact.android.PlainEditorLines"),
        "java fixed editor without app fonts",
    );
    host_classes::panel(&jdk, &java, &stub_kt, &gesture_classes, &android_jar);
    let press_classes = stage.0.join("press-classes");
    let mut press_kt = stub_kt.clone();
    press_kt
        .retain(|p| !p.ends_with("PressFeedbackStub.kt") && !p.ends_with("GrowingFieldStub.kt"));
    press_kt.push(java.join("press/PressFeedback.kt"));
    press_kt.push(java.join("fields/GrowingField.kt"));
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&stub_cp)
            .args(&press_kt)
            .arg("-d")
            .arg(&press_classes),
        "kotlinc press feedback without gestures",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(
                std::env::join_paths([&gesture_classes, &press_classes, &android_jar, &stdlib])
                    .unwrap(),
            )
            .arg("exact.android.PressFeedbackTest$Alone"),
        "java press feedback without gestures",
    );
    let plain_run_cp = std::env::join_paths([
        &stub_android_classes,
        &plain_test_classes,
        &stub_classes,
        &android_jar,
        &stdlib,
    ])
    .unwrap();
    let plain_stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&plain_run_cp)
            .arg("exact.android.PlainStubParityTest"),
        "java PlainStubParityTest (stub variant with ExactNativeViewHostStubKt.class deleted)",
    );
    assert!(
        plain_stdout.contains("PlainStubParityTest passed"),
        "unexpected PlainStubParityTest output: {plain_stdout}"
    );

    // Compile and run VideoCanvasTest against a plain-video stub variant (real ExactVideoHost.kt +
    // ExactNativeViewHostStub.kt, EXACT_NATIVE_VIEWS_ENABLED = false) with ExactNativeViewHostStubKt.class
    // deleted to prove plain video apps keep full parity and zero native-view runtime dependencies.
    let stub_video_kt = plain_video::sources(&java, &stub_kt);
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&stub_cp)
            .args(&stub_video_kt)
            .arg("-d")
            .arg(&stub_video_classes),
        "kotlinc plain-video stub variant + VideoCanvasTest",
    );
    plain_video::check(&jdk, &stub_video_classes);
    let playback_cp =
        std::env::join_paths([&gesture_classes, &stub_video_classes, &android_jar, &stdlib])
            .unwrap();
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(playback_cp)
            .arg("exact.android.CanvasHandoffTest$StylePlayback"),
        "java StylePlayback with video and no native views",
    );
    let stub_video_run_cp = std::env::join_paths([
        &stub_android_classes,
        &stub_video_classes,
        &android_jar,
        &stdlib,
    ])
    .unwrap();
    let stub_video_stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&stub_video_run_cp)
            .arg("exact.android.VideoCanvasTest"),
        "java VideoCanvasTest (plain-video stub variant with ExactNativeViewHostStubKt.class deleted)",
    );
    assert!(
        stub_video_stdout.contains("VideoCanvasTest: all 10 suites passed"),
        "unexpected plain-video stub VideoCanvasTest output: {stub_video_stdout}"
    );

    let run_cp = std::env::join_paths([
        &stub_android_classes,
        &full_classes,
        &shell_classes,
        &android_jar,
        &stdlib,
    ])
    .unwrap();
    full_host::check(&root, &stage, &jdk, &run_cp);

    audio_host::check(&kotlinc, &jdk, &stage.0, &run_cp, &full_classes);
}

#[test]
#[ignore = "compiles the installed speech provider against a controllable Android voice"]
fn speech_ranges_belong_to_the_current_utterance() {
    provider::run("speech-synthesis", "Speech");
}

#[test]
#[ignore = "compiles the installed audio provider against a controllable static track"]
fn audio_mixes_before_replacement_and_retires_pending_starts() {
    provider::run("audio", "Audio");
}

#[test]
#[ignore = "compiles the installed MIDI provider against controllable Android devices"]
fn midi_notes_keep_their_time_across_split_and_running_messages() {
    provider::run("midi", "Midi");
}

#[test]
#[ignore = "compiles the installed microphone provider against a controllable recorder"]
fn microphone_samples_keep_their_time_across_drops_and_pauses() {
    provider::run("microphone", "Microphone");
}

#[test]
#[ignore = "compiles the sound player against a stand-in library, focus and thread"]
fn sounds_end_together_and_start_only_with_a_new_hit() {
    provider::sounds();
}

#[test]
#[ignore = "compiles the widgets of the home screen against a stand-in launcher"]
fn a_widget_shows_the_last_values_of_the_app_and_opens_its_route() {
    provider::widgets();
}

#[test]
#[ignore = "compiles the writer of `copyText` against a stand-in activity, clipboard and session"]
fn a_copy_that_is_too_large_is_refused_once_and_keeps_the_clipboard() {
    provider::clipboard_writer();
}

#[test]
#[ignore = "compiles the installed camera with a stand-in lens"]
fn camera_waits_for_close_and_keeps_review_until_retake() {
    provider::camera();
}

#[test]
#[ignore = "compiles the installed gallery provider against a controllable MediaStore"]
fn gallery_publishes_only_complete_images() {
    provider::run("gallery", "Gallery");
}

#[test]
#[ignore = "compiles the installed image cache provider and runs it on a folder of files"]
fn image_cache_removes_only_the_kept_pictures() {
    provider::run("image-cache", "ImageCache");
}
