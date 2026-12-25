//! Runs `VideoPlaybackTest.kt` and `AudioPlaybackTest.kt` on the JVM against the real hosts.

use super::tools;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

/// `classes` is a class path with the framework doubles, the host's other production classes,
/// the Android library and the Kotlin library. The test reads the internals of `production`.
/// `scratch` receives the compiled classes.
pub fn check(
    kotlinc: impl Fn() -> Command,
    jdk: &tools::Jdk,
    scratch: &Path,
    classes: &OsStr,
    production: &Path,
) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let app = root.join("app/src/main/java/exact/android");
    let source = std::fs::read_to_string(root.join("tests/jvm/VideoPlaybackTest.kt")).unwrap();
    // The control bar is a constant of the build, so an app without it runs other branches.
    for controls in [true, false] {
        let out = scratch.join(format!("video-controls-{controls}"));
        std::fs::create_dir_all(&out).unwrap();
        let test = out.join("VideoPlaybackTest.kt");
        let setting = "const val ENABLED = ";
        assert_eq!(source.matches(setting).count(), 1);
        let seeded = source.replace("const val ENABLED = true", &format!("{setting}{controls}"));
        std::fs::write(&test, seeded).unwrap();
        let built = kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(classes)
            .arg(format!("-Xfriend-paths={}", production.display()))
            .arg("-d")
            .arg(&out)
            .arg(app.join("video/ExactVideoHost.kt"))
            .arg(app.join("video/VideoGeometry.kt"))
            .arg(app.join("media/PlaybackService.kt"))
            .arg(app.join("media/MediaArtwork.kt"))
            .arg(app.join("audio/ExactAudioHost.kt"))
            .arg(root.join("tests/jvm/playback"))
            .arg(root.join("tests/jvm/AudioPlaybackTest.kt"))
            .arg(app.join("media/MediaSource.kt"))
            .arg(app.join("images/AppFiles.kt"))
            .arg(&test)
            .output()
            .expect("invoke kotlinc for the video host");
        assert!(
            built.status.success(),
            "{}",
            tools::diagnostic(&built.stderr)
        );
        // The real video host comes before the production stub.
        let path: Vec<PathBuf> = std::iter::once(out)
            .chain(std::env::split_paths(classes))
            .collect();
        let path = std::env::join_paths(path).unwrap();
        for suite in ["VideoPlaybackTest", "AudioPlaybackTest"] {
            let run = jdk
                .command("java")
                .arg("-cp")
                .arg(&path)
                .arg(format!("exact.android.{suite}"))
                .output()
                .expect("invoke java");
            assert!(
                run.status.success()
                    && tools::diagnostic(&run.stdout).contains(&format!("{suite} passed")),
                "{suite}, controls {controls}: {}",
                tools::diagnostic(&run.stderr)
            );
        }
    }
}
