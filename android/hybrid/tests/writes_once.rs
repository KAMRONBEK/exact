//! The clients of the platform send a request again when a reused connection closes before the
//! reply. The host lets them repeat a read and never a write. Only a device has these clients:
//!
//! `cargo test -p exact-android --test writes_once -- --ignored --exact a_write_whose_connection_closes_is_not_sent_again`

#[path = "writes_once/failure_proof.rs"]
mod failure_proof;
#[path = "writes_once/kept_folder.rs"]
mod kept_folder;
#[path = "writes_once/kept_process.rs"]
mod kept_process;
#[path = "jvm/tools.rs"]
mod tools;

use std::{fs, path::Path, process::Command};

/// A case the host has to get wrong with the fault, and the fault.
const FAULTS: [(usize, &str, &str, &str); 9] = [
    (1, "Platform write POST 8", "if (writes) {", "if (false) {"),
    (1, "Platform write POST 0", "if (chunkedEmpty) -1L else ", ""),
    (
        1,
        "Platform read POST 7",
        "RequestUploadProvider(body, writes)",
        "RequestUploadProvider(body, true)",
    ),
    (
        1,
        "Platform write DELETE 0",
        "if (body.isNotEmpty() || writes) {\n                if",
        "if (body.isNotEmpty()) {\n                if",
    ),
    (
        0,
        "Pooled write DELETE 0",
        "if (body.isNotEmpty() || writes) {\n                conn",
        "if (body.isNotEmpty()) {\n                conn",
    ),
    (
        8,
        "Library write POST bytes",
        "if (writes) {\n            uploadDataSink.onRewindError(IOException(\"write request cannot be retried\"))\n        } else {\n            offset = 0",
        "if (false) {\n            uploadDataSink.onRewindError(IOException(\"write request cannot be retried\"))\n        } else {\n            offset = 0",
    ),
    (
        8,
        "Library write POST empty",
        "override fun getLength(): Long = if (chunkedEmpty) -1L else bytes.size.toLong()",
        "override fun getLength(): Long = bytes.size.toLong()",
    ),
    (
        8,
        "Library write POST stream",
        "writes && ((bodyKind == LIB_HTTP_BODY_STREAM && bodyLength == 0L) || fileProvider?.getLength() == 0L)",
        "false",
    ),
    (
        7,
        "LibraryUrl write POST bytes",
        "conn.setFixedLengthStreamingMode(bodyBytes.size.toLong())",
        "Unit",
    ),
];

fn run(command: &mut Command) -> String {
    let out = command
        .output()
        .unwrap_or_else(|e| panic!("{command:?}: {e}"));
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert!(out.status.success(), "{command:?}\n{stdout}\n{stderr}");
    stdout
}

fn adb() -> Command {
    let serial = std::env::var("ANDROID_SERIAL")
        .unwrap_or_else(|_| tools::unavailable("set ANDROID_SERIAL to the assigned device"));
    let mut command = Command::new("adb");
    command.args(["-s", &serial]);
    command
}

fn android_level() -> u32 {
    let level = adb()
        .args(["shell", "getprop", "ro.build.version.sdk"])
        .output();
    let level = level.map_or(String::new(), |out| {
        String::from_utf8_lossy(&out.stdout).into()
    });
    level.trim().parse().unwrap_or(0)
}

fn require_http_engine() {
    if android_level() < 34 {
        tools::unavailable("no device with API 34, or several without ANDROID_SERIAL");
    }
}

#[test]
#[ignore = "sends requests on a connected Android device"]
fn a_write_whose_connection_closes_is_not_sent_again() {
    let level = android_level();
    if level < 29 {
        tools::unavailable("no device with API 29, or several without ANDROID_SERIAL");
    }
    let jdk = tools::Jdk::resolve(&["java"]);
    let android_jar = tools::android_jar(36, false);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let sdk = android_jar.ancestors().nth(3).unwrap();
    let d8 = fs::read_dir(sdk.join("build-tools"))
        .unwrap()
        .map(|entry| entry.unwrap().path().join("lib/d8.jar"))
        .filter(|jar| jar.is_file())
        .max()
        .expect("d8 in the build tools of the SDK");

    let stage = tempfile::tempdir().unwrap();
    let dir = stage.path();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let host = root.join("app/src/main/java/exact/android");
    let sources = [
        host.join("HttpTransport.kt"),
        host.join("PlatformHttpEngineBackend.kt"),
        root.join("tests/writes_once/WritesOnce.kt"),
        host.join("ibex/AppHttp.kt"),
        host.join("ibex/AppUploadStub.kt"),
        host.join("ibex/AppDownloadStub.kt"),
        host.join("appcode/LibraryHttp.kt"),
        host.join("appcode/LibraryHttpUrlPool.kt"),
        host.join("appcode/LibraryHttpEngine.kt"),
        root.join("tests/writes_once/AppFailureProof.kt"),
    ]
    .map(|path| fs::read_to_string(path).unwrap());

    // The host's own code first, then a copy with each fault, in a package each.
    let mut compile = kotlinc();
    compile
        .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-nowarn"])
        .arg("-cp")
        .arg(std::env::join_paths([&android_jar, &stdlib]).unwrap());
    // Without HttpEngine, `WritesOnce.kt` sends from the older clients only.
    let faults = FAULTS.into_iter().filter(|(_, case, ..)| {
        level >= 34 || case.starts_with("Pooled") || case.starts_with("LibraryUrl")
    });
    let cases = std::iter::once((0, "", "", "")).chain(faults);
    for (i, (source, _, from, to)) in cases.clone().enumerate() {
        let found = sources[source].matches(from).count();
        assert!(i == 0 || found == 1, "{from}: {found} places");
        for (j, code) in sources.iter().enumerate() {
            let package = format!("package exact.android.case{i}\n");
            let code = if i == 0 || j != source {
                code.clone()
            } else {
                code.replace(from, to)
            };
            let file = dir.join(format!("Case{i}Source{j}.kt"));
            fs::write(&file, code.replacen("package exact.android\n", &package, 1)).unwrap();
            compile.arg(file);
        }
    }
    let jar = dir.join("cases.jar");
    run(compile.arg("-d").arg(&jar));
    let dex = dir.join("writes-once.jar");
    run(jdk
        .command("java")
        .arg("-cp")
        .arg(&d8)
        .arg("com.android.tools.r8.D8")
        .args(["--min-api", "29", "--lib"])
        .arg(&android_jar)
        .arg("--output")
        .args([&dex, &jar, &stdlib]));
    let device = "/data/local/tmp/exact-writes-once.jar";
    run(adb().arg("push").arg(dex).arg(device));
    let shown: Vec<_> = (0..cases.clone().count())
        .map(|i| {
            // The file with `main` is the third source.
            let start = format!(
                "CLASSPATH={device} app_process / exact.android.case{i}.Case{i}Source2Kt 2>&1; true"
            );
            run(adb().args(["shell", &start]))
        })
        .collect();
    run(adb().args(["shell", "rm", device]));
    for ((_, case, from, _), shown) in cases.zip(shown) {
        println!("{from:?}\n{shown}");
        assert_eq!(shown.contains("each write was sent once"), from.is_empty());
        let (client, request) = case.split_once(' ').unwrap_or_default();
        let wrong = |line: &str| line.starts_with(client) && line.contains(request);
        assert!(
            from.is_empty() || shown.lines().any(wrong),
            "the fault must show in {case}"
        );
    }
}
