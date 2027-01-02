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

    let uniform = read("uniform/Uniform.kt");
    assert!(
        uniform.contains(r#"releaseFiles().open("vectors.bin")"#),
        "the uniform renderer must draw the icons of the selected release"
    );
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
allow_cleartext=0; has_app_code=0; has_open_url=0; has_live_updates=0; drawn=; back_to_first_tab=0; has_fonts=0; has_tier2=0
printf 'keyboard=1\nmin_sdk=29\nstaged_native_views=2\ntext_root=0\nviewport_scheme=1\nshared_streams=1\nlossless_changes=1\nhas_data_actor=0\nmodule_streams=1\nbound_shapes=1\nbound_dashes=1\nbound_outlines=1\nvector_loops=1\n' > "$stage/providers.meta"
host_tool() { if [ "$1" = exact-core-link ]; then echo "1 1 1 1 1 0 14,16 0"; else sort "$5"; fi; }
"#;
    let asked = r#". "$2"
plan_answers --has-images "--has-clipboard-writer=$app_dir/app.json" --has-live-options --has-pan --has-route-sheets \
    --has-fonts --material-sp --tier2-text "$stage/assets/app.plan" > "$stage/plan-flags"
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
    let plain = "app-code=0\nback-to-first-tab=off\nbound_dashes=1\nbound_shapes=1\ncleartext=0\nclipboard-writer=1\ndrawn=\nfonts=0\nfonts=0\nimages=1\n\
                 keyboard=1\nlive-updates=0\nmaterial-sp=14,16\nnatural-orientation=off\nopen-url=0\ntier2-text=0\ntier2-text=0\nvector_loops=1\n";
    assert_eq!(staged(""), (plain.into(), String::new()));
    let (facts, _) = staged(
        "has_app_code=1; has_fonts=1; has_tier2=1; back_to_first_tab=1; drawn=\"the app's surfaces\"; \
         mkdir \"$stage/src\"; touch \"$stage/src/natural-orientation\"",
    );
    for fact in [
        "drawn=the app's surfaces",
        "app-code=1",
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

/// Windows need the system, so the calls that tell them of a refusal are checked in the source.
fn tells_windows(delivery: &str) -> bool {
    [
        "UpdateDownload(app, session).run() }\n                    publishRefusal(session)",
        "publishRefusal(session) { handle }\n            appHandle = handle",
        "followRefusals()\n    if (COLLECTION) return openRecords",
    ]
    .iter()
    .all(|call| delivery.contains(call))
}

#[test]
fn windows_hear_of_a_refusal_before_they_open_and_after_the_check() {
    let delivery = read("delivery/ExactDelivery.kt");
    assert!(tells_windows(&delivery));
    for call in [
        "publishRefusal(session) { sync",
        "publishRefusal(session) { h",
        "followRefusals()",
    ] {
        assert!(!tells_windows(&delivery.replacen(call, "", 1)), "{call}");
    }
}

/// An app that does not read the reason gets the library and the Kotlin of one without it.
#[cfg(unix)]
#[test]
fn only_an_app_that_reads_the_reason_builds_its_parts() {
    let choice = concat!(
        include_str!("../build.sh"),
        include_str!("../host-sources.sh")
    )
    .lines()
    .find(|line| line.contains("$refusals_source"))
    .unwrap();
    let script = format!(
        r#"set -eu
app_dir=/nowhere; host_dir=host; has_delivery_refusals=$2; has_collection=$4
. "$1"
has_delivery=$3
host_library() {{ echo "$1 $2 $4"; }}
delivery_library 3>/dev/null
set --
{choice}
echo "$@"
"#
    );
    for (reads, delivery, collection, parts) in [
        (
            "0",
            "1",
            "0",
            "delivery Delivery* \nhost/delivery/*.kt host/delivery/refusals/RefusalsStub.kt\n",
        ),
        (
            "1",
            "1",
            "0",
            "delivery Delivery* refusals\nhost/delivery/*.kt host/delivery/refusals/Refusals.kt\n",
        ),
        (
            "0",
            "1",
            "1",
            "delivery Delivery* collection\nhost/delivery/*.kt host/delivery/refusals/RefusalsStub.kt\n",
        ),
        (
            "1",
            "1",
            "1",
            "delivery Delivery* refusals,collection\nhost/delivery/*.kt host/delivery/refusals/Refusals.kt\n",
        ),
        ("1", "0", "1", "\n"),
    ] {
        let output = Command::new("/bin/sh")
            .args(["-c", &script, "sh"])
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/delivery.sh"))
            .args([reads, delivery, collection])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            parts,
            "{reads}{delivery}"
        );
        assert!(output.status.success());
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

    let mut java = walk(&hybrid.join("../shell/java"), "java");
    java.extend(walk(&hybrid.join("../shell/models"), "java"));
    java.extend(walk(&hybrid.join("tests/jvm/webkit_stubs"), "java"));
    javac(&[&android], &shell, &java);
    // The host with updates.
    let mut kt = walk(Path::new(HOST), "kt");
    kt.retain(|path| !path.to_str().unwrap().ends_with("Stub.kt"));
    // A signed update cannot replace widget plans, so widgets.sh selects the stub.
    kt.retain(|path| !path.parent().unwrap().ends_with("android/widget"));
    kt.push(Path::new(HOST).join("WidgetValuesStub.kt"));
    // A release uses AppCode.kt. Atoms.kt already declares the markdown labels.
    kt.retain(|path| {
        !path.ends_with("appcode/AppCodeDev.kt")
            && !path.ends_with("appcode/AppCodeKotlinDev.kt")
            && !path.ends_with("appcode/LibraryHttpUnused.kt")
            && !path.ends_with("appcode/LibraryTransfersUnused.kt")
            && !path.ends_with("RustSources.kt")
            && !path.ends_with("QueryFolders.kt")
            && !path.ends_with("world/SurfaceKeyboard.kt")
            && !path.ends_with("atoms/MarkdownLabels.kt")
            && !path.ends_with("world/ExactSurfaceHost.kt")
            && !path.ends_with("world/SurfaceNative.kt")
            && !path.ends_with("world/WorldModels.kt")
    });
    kt.push(Path::new(HOST).join("world/WorldModelsStub.kt"));
    kt.extend(["ExactProtocolStub.kt", "ExactControlsStub.kt"].map(|n| Path::new(HOST).join(n)));
    kt.push(Path::new(HOST).join("RustSourcesStub.kt"));
    kt.push(hybrid.join("../../modules/packages/clipboard/android/ClipboardText.kt"));
    kt.push(hybrid.join("tests/jvm/live_updates/Declared.kt"));
    kt.push(hybrid.join("tests/jvm/share/ShowFileGrants.kt"));
    kt.push(hybrid.join("tests/jvm/url/Grants.kt"));
    kt.push(hybrid.join("tests/jvm/capture/CaptureGrants.kt"));
    kt.push(hybrid.join("tests/jvm/SoundSession.kt"));
    kotlin(&[&android, &shell, &stdlib], &host, &kt);
    assert!(!host.join("exact/android/RustSources.class").exists());
    assert!(!host.join("exact/android/QueryFolders.class").exists());
    let client = std::fs::read(host.join("exact/android/ExactDelivery.class")).unwrap();
    let declaration = b"app.collection";
    assert!(client.windows(declaration.len()).any(|w| w == declaration));

    javac(
        &[&android],
        &stubs,
        &[
            "AssetManager.java",
            "Context.java",
            "DeliveryNative.java",
            "DeliveryRefusals.java",
            "JSONObject.java",
            "Log.java",
        ]
        .map(|name| hybrid.join("tests/updates").join(name)),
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
    // The same client without records or refusal reports.
    let mut plain = walk(&Path::new(HOST).join("delivery"), "kt");
    plain.retain(|path| !path.ends_with("refusals/Refusals.kt"));
    plain.push(Path::new(HOST).join("CollectionStub.kt"));
    let classes = folder("plain");
    kotlin(&[&host, &android, &shell, &stdlib], &classes, &plain);
    // Without R8, the APK holds every class that the build does not remove.
    let classes = classes.join("exact/android");
    let removed = include_str!("../compile/compile-only.txt");
    let stub = b"\0\x1cexact/android/RefusalsStubKt";
    let left = walk(&classes, "class").into_iter().filter(|class| {
        let name = class.strip_prefix(&classes).unwrap().to_str().unwrap();
        if removed.lines().any(|line| line == name) {
            return false;
        }
        let bytes = std::fs::read(class).unwrap();
        name.starts_with("RefusalsStub")
            || name.starts_with("CollectionStub")
            || [stub.as_slice(), b"CollectionStub.kt", declaration]
                .iter()
                .any(|part| bytes.windows(part.len()).any(|w| w == *part))
    });
    assert_eq!(left.collect::<Vec<_>>(), [PathBuf::new(); 0]);
    const WINDOWS: &str = "delivery/ReleaseWindows.kt";
    for (file, protection, without, reason) in [
        (
            "collection/Collection.kt",
            "releaseFiles().open(COLLECTION_FILE)",
            "assets.open(COLLECTION_FILE)",
            "wrong release declaration",
        ),
        (
            "delivery/ExactDelivery.kt",
            "return openRecords {",
            "return run {",
            "store is busy",
        ),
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
            "delivery/PriorExit.kt",
            " || parts[1] != apk",
            "",
            "another APK's launch",
        ),
        (
            "delivery/UpdateDownload.kt",
            "catch (failure: Throwable)",
            "catch (failure: Exception)",
            "a failed download ends the app",
        ),
        (
            "delivery/UpdateDownload.kt",
            "copy(it, METADATA_BYTES, metadata, ",
            "copy(it, 1, metadata, ",
            "the reason of a failed download",
        ),
        (
            "delivery/refusals/Refusals.kt",
            "if (!expected(failure)) ",
            "",
            "a refusal is reported once",
        ),
    ] {
        let source = read(file);
        let seeded = folder(reason);
        let seed = seeded.join(Path::new(file).file_name().unwrap());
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

#[cfg(unix)]
#[test]
fn plan_answers_must_fit_the_build_questions() {
    let probe = r#"set -eu
app_dir='a path: with spaces = [x]'
stage=$1
plan_answers() {
    for question do
        case "$question" in
            --has-audio) printf '1 ' ;;
            "--has-sounds=$app_dir/app.json") printf 'ambient ' ;;
            --material-sp) printf '12,16 ' ;;
            --tier2-text) printf '%s\n' "$last" ;;
            --*) printf '0 ' ;;
        esac
    done
}
. "$2"
test "$has_audio $sound_session $material_sp" = '1 ambient 12,16'
"#;
    let stage =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("answers-{}", std::process::id()));
    std::fs::create_dir(&stage).unwrap();
    for last in ["0", "", "0 1", "0\n1"] {
        let out = Command::new("/bin/sh")
            .args(["-c", probe, "sh"])
            .arg(&stage)
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/plan-features.sh"))
            .env("last", last)
            .output()
            .unwrap();
        assert_eq!(out.status.success(), last == "0", "{last:?}: {out:?}");
    }
    std::fs::remove_dir_all(stage).unwrap();
}

#[test]
#[ignore = "compiles delivery's app binding and refusal on the JVM"]
fn a_refused_update_releases_kept_storage_before_recovery() {
    let jdk = tools::Jdk::resolve(&["java"]);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let source = read("delivery/ExactDelivery.kt");
    let drop = source
        .split_once("    @Synchronized\n    private fun drop(")
        .unwrap()
        .1;
    let drop = &drop[..drop.find("\n    private external fun bindRelease").unwrap()];
    let bind = source
        .split_once("    @Synchronized\n    fun appHandle(")
        .unwrap()
        .1;
    let bind = &bind[..bind.find("\n    /**").unwrap()];
    let stage = tempfile::tempdir().unwrap();
    let mut compile = kotlinc();
    compile
        .args([
            "-jvm-target",
            "17",
            "-no-stdlib",
            "-no-reflect",
            "-nowarn",
            "-cp",
        ])
        .arg(&stdlib);
    for seed in [false, true] {
        let drop = if seed {
            drop.replace(
                "if (KEPT_MUTATIONS && appHandle != 0L) releaseKeptMutations(appHandle)",
                "",
            )
        } else {
            drop.to_owned()
        };
        let code = format!(
            r#"package case{seed}
import java.util.concurrent.Callable
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ScheduledThreadPoolExecutor
const val KEPT_MUTATIONS = true
const val ROOT_SETTINGS = false
object Context {{ const val MODE_PRIVATE = 0 }}
object Log {{ fun w(tag: String, text: String) {{}} }}
class JSONObject(value: String) {{ fun getLong(key: String) = 0L }}
object Native {{
    var next = 0L
    fun ensureLoaded() {{}}
    fun appCreate(plan: ByteArray) = ++next
}}
object KeptMutationsNative {{
    var holder = 0L
    var delivered = 0
    fun bind(handle: Long) {{
        if (holder == 0L) {{ holder = handle; if (handle != 1L) delivered++ }}
    }}
    fun release(handle: Long) {{ check(holder == handle); holder = 0L }}
}}
fun releaseKeptMutations(handle: Long) = KeptMutationsNative.release(handle)
class App {{
    fun bindKeptMutations(handle: Long) = KeptMutationsNative.bind(handle)
    fun getSharedPreferences(name: String, mode: Int) = Unit
}}
object DeliveryNative {{
    fun refuse(session: Long) {{}}
    fun status(session: Long) = byteArrayOf()
}}
class Files {{ var update = CompletableFuture.completedFuture<Map<String, ByteArray?>?>(mapOf("app.plan" to byteArrayOf())) as java.util.concurrent.Future<Map<String, ByteArray?>?> }}
class Delivery {{
    val app = App()
    val work = ScheduledThreadPoolExecutor(1)
    val files = Files()
    var appHandle = 0L
    val session = 1L
    val TAG = "test"
    fun selected(): Map<String, ByteArray?>? = null
    fun embedded(failure: Throwable): Map<String, ByteArray?>? = null
    fun createApp(plan: ByteArray, prefs: Unit) = Native.appCreate(plan)
    fun bindRelease(handle: Long, sequence: Long) {{}}
    fun publishRefusal(session: Long, app: () -> Long) {{}}
    @Synchronized private fun drop({drop}
    @Synchronized fun appHandle({bind}
    fun run() {{
        try {{
            check(appHandle(byteArrayOf()) == 1L)
            check(KeptMutationsNative.holder == 1L)
            drop(IllegalStateException("cannot open the update"))
            files.update.get()
            check(appHandle(byteArrayOf()) == 2L)
            check(KeptMutationsNative.delivered == 1) {{ "refused update keeps store locked" }}
        }} finally {{ work.shutdownNow() }}
    }}
}}
fun main() = Delivery().run()
"#
        );
        let path = stage.path().join(format!("Case{seed}.kt"));
        std::fs::write(&path, code).unwrap();
        compile.arg(path);
    }
    let jar = stage.path().join("delivery.jar");
    assert!(run(compile.arg("-d").arg(&jar), "compile refusal boundary")
        .status
        .success());
    for seed in [false, true] {
        let output = run(
            jdk.command("java")
                .arg("-cp")
                .arg(std::env::join_paths([&jar, &stdlib]).unwrap())
                .arg(format!("case{seed}.Case{seed}Kt")),
            "refused update",
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.success(), !seed, "{stderr}");
        if seed {
            assert!(
                stderr.contains("refused update keeps store locked"),
                "{stderr}"
            );
        }
    }
}
