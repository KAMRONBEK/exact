use super::{run, tools};
use std::{fs, path::Path};

#[test]
#[ignore = "compiles the folder boundary and seeded copies on the JVM"]
fn folder_policy_refuses_temporary_and_backup_seeds() {
    let jdk = tools::Jdk::resolve(&["java"]);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let stage = tempfile::tempdir().unwrap();
    let dir = stage.path();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source =
        fs::read_to_string(root.join("app/src/main/java/exact/android/kept/KeptMutations.kt"))
            .unwrap();
    let (source, _) = source
        .split_once("internal object KeptMutationsNative")
        .unwrap();
    let stubs = [
        (
            "Context.kt",
            r#"package android.content
import java.io.File
open class Context {
    val packageName = "test.app"
    val noBackupFilesDir = File("/private/test.app/no_backup")
    val filesDir = File("/private/test.app/files")
    val cacheDir = File("/private/test.app/cache")
    var receiver: BroadcastReceiver? = null
    fun registerReceiver(value: BroadcastReceiver, filter: IntentFilter) { receiver = value }
    fun unregisterReceiver(value: BroadcastReceiver) { check(receiver === value); receiver = null }
}
abstract class BroadcastReceiver { abstract fun onReceive(context: Context, intent: Intent) }
class Intent(val action: String) { companion object { const val ACTION_SCREEN_ON = "screen_on" } }
class IntentFilter(val action: String)
"#,
        ),
        (
            "Application.kt",
            r#"package android.app
import android.os.Bundle
open class Activity : android.content.Context()
open class Application : android.content.Context() {
    var callbacks: ActivityLifecycleCallbacks? = null
    fun registerActivityLifecycleCallbacks(value: ActivityLifecycleCallbacks) { callbacks = value }
    fun unregisterActivityLifecycleCallbacks(value: ActivityLifecycleCallbacks) { check(callbacks === value); callbacks = null }
    interface ActivityLifecycleCallbacks {
        fun onActivityDestroyed(activity: Activity)
        fun onActivityCreated(activity: Activity, state: Bundle?)
        fun onActivityStarted(activity: Activity)
        fun onActivityResumed(activity: Activity)
        fun onActivityPaused(activity: Activity)
        fun onActivityStopped(activity: Activity)
        fun onActivitySaveInstanceState(activity: Activity, state: Bundle)
    }
    companion object { var process = "test.app"; fun getProcessName() = process }
}
"#,
        ),
        ("Bundle.kt", "package android.os\nclass Bundle\n"),
    ];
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
    for (name, text) in stubs {
        let path = dir.join(name);
        fs::write(&path, text).unwrap();
        compile.arg(path);
    }
    for (i, replacement) in ["noBackupFilesDir", "cacheDir", "filesDir"]
        .iter()
        .enumerate()
    {
        for dev in [false, true] {
            let name = format!("case{i}{}", usize::from(dev));
            let package = format!("package exact.android.{name}");
            let code = source
                .replace("package exact.android", &package)
                .replace("noBackupFilesDir", replacement);
            let driver = format!(
                r#"
internal const val KEPT_DEVELOPMENT = {dev}
internal object KeptMutationsNative {{
    var folder: String? = null
    @JvmStatic fun bind(app: Long, value: String?) {{ check(app == 1L); folder = value }}
    @JvmStatic fun release(app: Long) {{ check(app == 1L) }}
}}
class ExactActivity : android.app.Activity() {{
    val application = android.app.Application()
    var wakes = 0
    fun syncAuthFenceAsync() {{ wakes++ }}
}}
fun main() {{
    val context = android.content.Context()
    context.bindKeptMutations(1L)
    val suffix = if (KEPT_DEVELOPMENT) "operations-development" else "operations"
    check(KeptMutationsNative.folder == "/private/test.app/no_backup/$suffix") {{ "unsafe folder: ${{KeptMutationsNative.folder}}" }}
    android.app.Application.process = "test.app:service"
    context.bindKeptMutations(1L)
    check(KeptMutationsNative.folder == null)
    val activity = ExactActivity()
    activity.watchKeptTime()
    activity.receiver!!.onReceive(activity, android.content.Intent(android.content.Intent.ACTION_SCREEN_ON))
    check(activity.wakes == 1)
    activity.application.callbacks!!.onActivityDestroyed(activity)
    check(activity.receiver == null && activity.application.callbacks == null)
    println("private lasting folder, separate development records, wake and release")
}}
"#
            );
            let file = dir.join(format!("{name}.kt"));
            fs::write(&file, format!("{code}\n{driver}")).unwrap();
            compile.arg(file);
        }
    }
    let jar = dir.join("folders.jar");
    run(compile.arg("-d").arg(&jar));
    for i in 0..3 {
        for dev in 0..2 {
            let name = format!("case{i}{dev}");
            let out = jdk
                .command("java")
                .arg("-cp")
                .arg(std::env::join_paths([&jar, &stdlib]).unwrap())
                .arg(format!("exact.android.{name}.Case{i}{dev}Kt"))
                .output()
                .unwrap();
            let trace = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.success(), i == 0, "{name}: {trace}");
            if i != 0 {
                assert!(trace.contains("unsafe folder:"), "{trace}");
            }
            println!(
                "{name}: {}",
                if i == 0 {
                    "passed"
                } else {
                    "unsafe folder seed caught"
                }
            );
        }
    }
    let host = dir.join("CustomHost.kt");
    fs::write(
        &host,
        r#"package custom.host
import exact.android.case00.bindKeptMutations
class Host : android.app.Application() {
    fun sharedAppHandle(): Long = 1L.also { bindKeptMutations(it) }
}
fun main() {
    check(Host().sharedAppHandle() == 1L)
    checkStartup()
}
"#,
    )
    .unwrap();
    let activity =
        fs::read_to_string(root.join("app/src/main/java/exact/android/ExactActivity.kt")).unwrap();
    let guard = activity
        .lines()
        .find(|line| line.contains("if (KEPT_MUTATIONS) check(appHost != null)"))
        .unwrap();
    let startup = dir.join("Startup.kt");
    fs::write(&startup, format!(r#"package custom.host
class Startup(val KEPT_MUTATIONS: Boolean, val appHost: Any?) {{
    fun open() {{ {guard} }}
}}
fun checkStartup() {{
    for ((kept, host, allowed) in listOf(Triple(false, null, true), Triple(true, Any(), true), Triple(true, null, false))) {{
        val outcome = runCatching {{ Startup(kept, host).open() }}
        check(outcome.isSuccess == allowed) {{ "missing shared host is not refused" }}
        if (!allowed) check(outcome.exceptionOrNull()!!.message!!.contains("bindKeptMutations"))
    }}
}}
"#)).unwrap();
    let custom = dir.join("custom.jar");
    run(kotlinc()
        .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
        .arg(std::env::join_paths([&jar, &stdlib]).unwrap())
        .arg(&host)
        .arg(&startup)
        .arg("-d")
        .arg(&custom));
    run(jdk
        .command("java")
        .arg("-cp")
        .arg(std::env::join_paths([&custom, &jar, &stdlib]).unwrap())
        .arg("custom.host.CustomHostKt"));
    let seeded = fs::read_to_string(&startup)
        .unwrap()
        .replace("check(appHost != null)", "check(true)");
    fs::write(&startup, seeded).unwrap();
    run(kotlinc()
        .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
        .arg(std::env::join_paths([&jar, &stdlib]).unwrap())
        .arg(&host)
        .arg(&startup)
        .arg("-d")
        .arg(&custom));
    let out = jdk
        .command("java")
        .arg("-cp")
        .arg(std::env::join_paths([&custom, &jar, &stdlib]).unwrap())
        .arg("custom.host.CustomHostKt")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("missing shared host is not refused"));
}
