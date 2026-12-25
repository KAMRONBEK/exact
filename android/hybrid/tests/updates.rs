//! The Kotlin side of signed updates (LLP 1030.006). `android/delivery` tests the native side.

#[path = "jvm/tools.rs"]
mod tools;

use std::path::{Path, PathBuf};
use std::process::Command;

const HOST: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/app/src/main/java/exact/android"
);

fn read(name: &str) -> String {
    let path = Path::new(HOST).join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Names a way for anything but the APK and the verified store to choose a release.
fn outside_input(source: &str) -> Option<&'static str> {
    [
        "intent",
        "Extra",
        "Uri",
        "getProperty",
        "getenv",
        "Settings.",
        "External",
        "registerReceiver",
    ]
    .into_iter()
    .find(|input| source.contains(input))
}

#[test]
fn only_the_apk_and_the_store_choose_a_release() {
    let files = [
        "delivery/ExactDelivery.kt",
        "delivery/PriorExit.kt",
        "delivery/UpdateDownload.kt",
    ]
    .map(read);
    for source in &files {
        assert_eq!(outside_input(source), None);
    }
    let [delivery, _, download] = &files;
    let origin = r#"URL(JSONObject(String(bootstrap)).getString("origin"))"#;
    let bootstrap = r#"val bootstrap = app.assets.open("delivery.json").use { it.readBytes() }"#;
    assert!(download.contains(bootstrap) && download.contains(origin));
    assert!(delivery.contains(r#"val bootstrap = asset("delivery.json")"#));
    assert!(delivery.contains(r#"bootstrap, asset("delivery-assets.json"), root.path"#));

    let seeded = download.replace(origin, r#"URL(app.intent.getStringExtra("origin"))"#);
    assert_eq!(outside_input(&seeded), Some("intent"));

    // The activity takes the plan from the selected release and opens none itself.
    let activity = read("ExactActivity.kt");
    let open = r#"windows.open { files, start -> open(files.open("app.plan")"#;
    assert!(activity.contains("openRelease { plan, start ->") && delivery.contains(open));
    assert!(!activity.contains("app.plan"));
}

/// What the host must do once, and in this order.
fn launch_fault(activity: &str, delivery: &str) -> Option<&'static str> {
    let part = |source: &str, from: &str, to: &str| -> String {
        let rest = source.split_once(from).map_or("", |(_, rest)| rest);
        rest.split_once(to).map_or("", |(part, _)| part).to_owned()
    };
    let frame = part(
        activity,
        "private val splashExit = SplashExit(",
        "\n    }\n",
    );
    let shown = part(delivery, "    fun shown() {\n", "\n    }\n");
    let check = "attempt { UpdateDownload(app, session).run() }";
    let once = "if (!shown.compareAndSet(false, true)) return\n";
    if !frame.contains("releaseShown()") || delivery.matches("UpdateDownload(").count() != 1 {
        return Some("the first frame starts the check");
    }
    if !shown.trim_start().starts_with(once) || !shown.contains(check) {
        return Some("one check in each launch");
    }
    let selected = part(delivery, "private fun selected()", "\n    }\n");
    let named = selected.find("PriorExit.name(app, apk, boot)");
    if named.is_none() || named > selected.find("DeliveryNative.files(") {
        return Some("a kill while the files are read has a report");
    }
    let embedded = part(delivery, "private fun embedded(", "\n    }\n");
    let unnamed = embedded.split_once("boot = 0L\n");
    if !unnamed.is_some_and(|(_, rest)| rest.contains("PriorExit.name(app, apk, boot)")) {
        return Some("an update that did not open reports nothing");
    }
    None
}

#[test]
fn a_launch_is_named_first_and_its_first_frame_starts_one_check() {
    let activity = read("ExactActivity.kt");
    let delivery = read("delivery/ExactDelivery.kt");
    assert_eq!(launch_fault(&activity, &delivery), None);
    let without = |source: &str, line: &str| {
        assert!(source.contains(line), "{line}");
        source.replacen(line, "", 1)
    };
    let no_frame = without(&activity, "        releaseShown()\n");
    assert!(launch_fault(&no_frame, &delivery).is_some());
    for line in [
        "        if (!shown.compareAndSet(false, true)) return\n",
        "                attempt { UpdateDownload(app, session).run() }\n",
        "        PriorExit.name(app, apk, boot)\n",
        "        boot = 0L\n",
        "        runCatching { PriorExit.name(app, apk, boot) }\n",
    ] {
        let seeded = without(&delivery, line);
        assert!(launch_fault(&activity, &seeded).is_some(), "{line}");
    }
}

/// Runs `delivery.sh` as `build.sh` does, with `set` in place of what the build found.
#[cfg(unix)]
fn staged(set: &str) -> (String, String) {
    staged_for("{}", set)
}

#[cfg(unix)]
fn staged_for(bootstrap: &str, set: &str) -> (String, String) {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(app.path().join("delivery.json"), bootstrap).unwrap();
    let build = r#"set -eu
app_dir=$1; stage=$1; nv_stage=$1; installed=0; use_core=1
allow_cleartext=0; has_open_url=0; world_game=; back_to_first_tab=0; has_fonts=0; has_tier2=0
printf 'keyboard=1\nmin_sdk=29\nstaged_native_views=2\ntext_root=0\nviewport_scheme=1\n' > "$stage/providers.meta"
host_tool() { if [ "$1" = exact-core-link ]; then echo "1 1 1 0 14,16 0"; else sort "$5"; fi; }
"#;
    let asked = r#". "$2"
plan_answers --has-images "--has-clipboard-writer=$app_dir/app.json" --has-pan --has-fonts \
    --material-sp --tier2-text "$stage/assets/app.plan" > "$stage/plan-flags"
delivery_assets
"#;
    let script = format!("{build}{set}\n{asked}");
    let output = Command::new("/bin/sh")
        .args(["-c", &script, "sh"])
        .arg(app.path())
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/delivery.sh"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (text(output.stdout), text(output.stderr))
}

#[cfg(unix)]
#[test]
fn the_build_hands_over_every_host_feature_it_links() {
    let plain = "back-to-first-tab=off\ncleartext=0\nclipboard-writer=1\nfonts=0\nfonts=0\nimages=1\n\
                 keyboard=1\nmaterial-sp=14,16\nnatural-orientation=off\nopen-url=0\ntier2-text=0\ntier2-text=0\nworld=\n";
    assert_eq!(staged(""), (plain.into(), String::new()));
    let (facts, _) = staged(
        "has_fonts=1; has_tier2=1; back_to_first_tab=1; \
         mkdir \"$stage/src\"; touch \"$stage/src/natural-orientation\"",
    );
    for fact in [
        "fonts=1",
        "tier2-text=1",
        "back-to-first-tab=on",
        "natural-orientation=on",
    ] {
        assert!(facts.lines().any(|line| line == fact), "{fact}: {facts}");
    }
}

#[cfg(unix)]
#[test]
fn a_build_that_cannot_have_updates_says_why() {
    for (set, reason) in [
        ("installed=1", "this toolchain has no update library"),
        ("use_core=0", "only a build with --core"),
    ] {
        let (facts, warning) = staged(set);
        assert_eq!(facts, "", "{set}");
        assert!(warning.contains("leaves out delivery.json"), "{warning}");
        assert!(warning.contains(reason), "{warning}");
    }
}

#[cfg(unix)]
#[test]
fn an_app_keeps_its_ios_file_when_it_builds_for_android() {
    let (facts, warning) = staged_for(r#"{"target": "ios-arm64"}"#, "");
    assert_eq!(facts, "");
    assert!(warning.contains("it is for ios-arm64"), "{warning}");
    for own in [
        r#"{"target": "android-arm64"}"#,
        r#"{"target": 1}"#,
        "not JSON",
    ] {
        let (facts, warning) = staged_for(own, "");
        assert!(!facts.is_empty() && warning.is_empty(), "{own}: {warning}");
    }
}

fn run(command: &mut Command, label: &str) -> std::process::Output {
    let output = command
        .output()
        .unwrap_or_else(|e| panic!("spawn {label}: {e}"));
    println!(
        "{label}: {}{}",
        tools::diagnostic(&output.stdout),
        tools::diagnostic(&output.stderr)
    );
    output
}

fn walk(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(walk(&path, ext));
        } else if path.extension().is_some_and(|e| e == ext) {
            files.push(path);
        }
    }
    files
}

#[test]
#[ignore = "compiles the Kotlin host with updates against Android 36 and runs UpdatesTest on the JVM"]
fn the_update_client_compiles_and_passes_on_the_jvm() {
    let jdk = tools::Jdk::resolve(&["java", "javac"]);
    let android = tools::android_jar(36, false);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let hybrid = Path::new(env!("CARGO_MANIFEST_DIR"));
    let stage = tempfile::tempdir().unwrap();
    let folder = |name: &str| {
        let dir = stage.path().join(name);
        std::fs::create_dir(&dir).unwrap();
        dir
    };
    let [shell, stubs, host, test] = ["shell", "stubs", "host", "test"].map(folder);
    let path = |parts: &[&Path]| std::env::join_paths(parts).unwrap();
    let javac = |classpath: &[&Path], out: &Path, sources: &[PathBuf]| {
        let mut command = jdk.command("javac");
        command
            .args(["--release", "17", "-cp"])
            .arg(path(classpath));
        assert!(run(command.arg("-d").arg(out).args(sources), "javac")
            .status
            .success());
    };
    let kotlin = |classpath: &[&Path], out: &Path, sources: &[PathBuf]| {
        let mut command = kotlinc();
        command
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(path(classpath))
            // The seeded file uses the internals of the host it replaces a part of.
            .arg(format!("-Xfriend-paths={}", host.display()));
        assert!(run(command.arg("-d").arg(out).args(sources), "kotlinc")
            .status
            .success());
    };

    javac(
        &[&android],
        &shell,
        &walk(&hybrid.join("../shell/java"), "java"),
    );
    // The host with updates and every other optional part.
    let mut kt = walk(Path::new(HOST), "kt");
    kt.retain(|path| !path.to_str().unwrap().ends_with("Stub.kt"));
    kt.retain(|path| !path.ends_with("RustSources.kt"));
    kt.extend(["ExactProtocolStub.kt", "ExactControlsStub.kt"].map(|n| Path::new(HOST).join(n)));
    kt.push(Path::new(HOST).join("RustSourcesStub.kt"));
    kt.push(hybrid.join("../../modules/packages/clipboard/android/ClipboardText.kt"));
    kt.push(hybrid.join("tests/jvm/url/Grants.kt"));
    kotlin(&[&android, &shell, &stdlib], &host, &kt);
    assert!(!host.join("exact/android/RustSources.class").exists());

    javac(
        &[&android],
        &stubs,
        &["AssetManager.java", "Log.java"].map(|name| hybrid.join("tests/updates").join(name)),
    );
    javac(
        &[&stubs, &host, &android, &stdlib],
        &test,
        &[hybrid.join("tests/updates/UpdatesTest.java")],
    );
    let passes = |host: &[&Path]| {
        let mut classpath = vec![test.as_path(), stubs.as_path()];
        classpath.extend(host);
        classpath.extend([android.as_path(), stdlib.as_path()]);
        let mut command = jdk.command("java");
        command
            .arg("-cp")
            .arg(path(&classpath))
            .arg("exact.android.UpdatesTest");
        let output = run(&mut command, "UpdatesTest");
        (
            output.status.success(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    };
    assert!(passes(&[&host]).0);
    const WINDOWS: &str = "ReleaseWindows.kt";
    for (file, protection, without, reason) in [
        (
            WINDOWS,
            r#"files[name] ?: throw FileNotFoundException("The update has no $name")"#,
            "files[name] ?: return apk.open(name)",
            "never runs with a file of the APK",
        ),
        (
            WINDOWS,
            r#"start = "/""#,
            "start = null",
            "opens the app without it",
        ),
        (
            WINDOWS,
            "opened = true",
            "opened = false",
            "an open window keeps its release",
        ),
        (
            WINDOWS,
            "synchronized(this) {",
            "run {",
            "windows open in turn",
        ),
        (
            "PriorExit.kt",
            " || parts[1] != apk",
            "",
            "another APK's launch",
        ),
        (
            "UpdateDownload.kt",
            "catch (failure: Throwable)",
            "catch (failure: Exception)",
            "a failed download ends the app",
        ),
    ] {
        let source = read(&format!("delivery/{file}"));
        let seeded = folder(reason);
        let seed = seeded.join(file);
        assert_eq!(source.matches(protection).count(), 1, "{protection}");
        std::fs::write(&seed, source.replacen(protection, without, 1)).unwrap();
        kotlin(
            &[&host, &android, &shell, &stdlib],
            &seeded,
            std::slice::from_ref(&seed),
        );
        let (passed, stderr) = passes(&[&seeded, &host]);
        assert!(!passed && stderr.contains(reason), "{protection}: {stderr}");
    }
}
