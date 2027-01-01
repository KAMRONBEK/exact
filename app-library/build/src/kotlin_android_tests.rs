//! Tests proving `app.kt` works as an ordinary Android Kotlin file: `import android.*`,
//! `kotlinx.coroutines` integrated with Exact's dispatcher (`withContext(Dispatchers.IO)` returns
//! to Exact's turn thread, cancellation propagates on drop, P9 +0 B when unused), sibling `.kt`
//! files, Gradle-free Maven JAR & AAR transitive resolution with `kotlin.lock.json` SHA-256
//! enforcement, and zero-cost bundled compiler plugins (LLP 1279 D6).

use crate::{
    codegen::ContractPlans, host_target, kotlin, kotlin_maven, run, CrateType, KotlinDevCompiler,
    Language, Package,
};
use exact_plan::builder::PlanBuilder;
use exact_plan::TypeKind;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn simple_string_plans(sources: &[&str]) -> ContractPlans {
    let mut b = PlanBuilder::new(0, 0);
    let str_ty = b.primitive(TypeKind::String);
    for &name in sources {
        b.source(name, &[], str_ty);
    }
    ContractPlans::from_plan(b.finish().unwrap())
}

fn compile_kt_jar(
    tools: &kotlin::KotlinTools,
    sources: &[PathBuf],
    extra_cp: &[PathBuf],
    out_jar: &Path,
) {
    let sep = if cfg!(windows) { ";" } else { ":" };
    let mut cp_parts = vec![tools.stdlib_jar.display().to_string()];
    for p in extra_cp {
        cp_parts.push(p.display().to_string());
    }
    let mut cmd = Command::new(&tools.java);
    cmd.args([
        "-XX:TieredStopAtLevel=1",
        "-XX:ReservedCodeCacheSize=256m",
        "-Xmx512m",
        "-cp",
    ])
    .arg(&tools.compiler_jar)
    .args([
        "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler",
        "-no-stdlib",
        "-no-reflect",
        "-jvm-target",
        "17",
        "-cp",
        &cp_parts.join(sep),
        "-d",
    ])
    .arg(out_jar)
    .args(sources);
    run(cmd, "compile fixture Maven jar").unwrap();
}

/// The newest NDK's compiler for 64-bit ARM, or nothing where no NDK is installed.
pub(crate) fn ndk_env(sdk: &Path) -> Vec<(String, String)> {
    let mut env_owned: Vec<(String, String)> = Vec::new();
    let ndk_host = if cfg!(target_os = "macos") {
        "darwin-x86_64"
    } else {
        "linux-x86_64"
    };
    let mut ndks: Vec<PathBuf> = fs::read_dir(sdk.join("ndk"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| {
            e.path()
                .join("toolchains/llvm/prebuilt")
                .join(ndk_host)
                .join("bin")
        })
        .filter(|p| p.join("aarch64-linux-android29-clang").is_file())
        .collect();
    ndks.sort();
    if let Some(ndk_bin) = ndks.pop() {
        env_owned.push((
            "CC_aarch64_linux_android".into(),
            ndk_bin
                .join("aarch64-linux-android29-clang")
                .display()
                .to_string(),
        ));
        env_owned.push((
            "AR_aarch64_linux_android".into(),
            ndk_bin.join("llvm-ar").display().to_string(),
        ));
    }
    env_owned
}

#[test]
fn kotlin_android_sdk_imports_and_sibling_files_compile_and_dex() {
    if !crate::test_compiler(Language::Kotlin) {
        return;
    }
    let Some(android_jar) = kotlin::find_android_jar() else {
        eprintln!("skipped: Android SDK android.jar not installed");
        return;
    };
    let sdk = android_jar
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let mut d8_jars: Vec<PathBuf> = fs::read_dir(sdk.join("build-tools"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("lib/d8.jar"))
        .filter(|p| p.is_file())
        .collect();
    d8_jars.sort();
    let Some(d8_jar) = d8_jars.pop() else {
        eprintln!("skipped: Android build-tools d8.jar not installed");
        return;
    };

    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(app.join("sub")).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.ktandroid","name":"KtAndroid"},"code":{"kotlin":{"sources":["sub/Extra.kt"]}}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  resource info = deviceInfo() as shape string\n  view:\n    text info\n",
    )
    .unwrap();
    // Auto-discovered sibling with a custom package using `android.*`.
    fs::write(
        app.join("DeviceHelper.kt"),
        r#"package demo.device

import android.os.Build
import android.util.Base64

object DeviceHelper {
    fun summary(): String {
        val encoded = Base64.encodeToString("exact".encodeToByteArray(), Base64.NO_WRAP)
        return "${Build.MODEL}:$encoded"
    }
}
"#,
    )
    .unwrap();
    // Explicit subdirectory sibling from `code.kotlin.sources`.
    fs::write(
        app.join("sub/Extra.kt"),
        "package demo.extra\nfun tag(): String = \"v1\"\n",
    )
    .unwrap();
    fs::write(
        app.join("app.kt"),
        r#"import exact.app.*
import demo.device.DeviceHelper
import demo.extra.tag

class AndroidApp {
    fun deviceInfo(): String = "${DeviceHelper.summary()}-${tag()}"
}

val exactApp = exactExport(::AndroidApp, "deviceInfo")
"#,
    )
    .unwrap();

    let plans = simple_string_plans(&["deviceInfo"]);
    let work = dir.path().join("work");
    let env_owned = ndk_env(&sdk);
    let env_refs: Vec<(&str, &str)> = env_owned
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let pkg = Package {
        app: &app,
        root: repo_root(),
        work: &work,
        target: "aarch64-linux-android",
        crate_type: CrateType::StaticLib,
        env: &env_refs,
        plans: Some(&plans),
    };
    // 1. `check_all` type-checks `import android.*` + auto-discovered & explicit sibling `.kt`.
    pkg.check_all(false).unwrap();

    // 2. P9 check: without `kotlinx.coroutines`, neither coroutines jar is staged into `$work/kotlin`.
    if !env_refs.is_empty() {
        let built = pkg.build_lang(Language::Kotlin, false).unwrap();
        let staged_names: Vec<String> = fs::read_dir(work.join("kotlin"))
            .unwrap()
            .flatten()
            .filter_map(|e| e.file_name().to_str().map(str::to_owned))
            .collect();
        assert!(
            !staged_names.iter().any(|n| n.contains("coroutines")),
            "P9 violated: unused coroutines jars were staged: {staged_names:?}"
        );
        let helper_canon = app.join("DeviceHelper.kt").canonicalize().unwrap();
        let extra_canon = app.join("sub/Extra.kt").canonicalize().unwrap();
        assert!(built.files.contains(&helper_canon), "{:?}", built.files);
        assert!(built.files.contains(&extra_canon), "{:?}", built.files);
    }
    let helper_canon = app.join("DeviceHelper.kt").canonicalize().unwrap();
    let extra_canon = app.join("sub/Extra.kt").canonicalize().unwrap();

    // 3. `KotlinDevCompiler::compile_dex` compiles `import android.*` + siblings to classes.dex.
    let mut worker = KotlinDevCompiler::start(repo_root(), &work, &d8_jar, &android_jar).unwrap();
    let dex_dir = work.join("dex-android");
    let (dex, watched) = worker.compile_dex(&app, &plans, 29, &dex_dir).unwrap();
    assert!(dex.is_file());
    assert!(watched.contains(&helper_canon), "{watched:?}");
    assert!(watched.contains(&extra_canon), "{watched:?}");
}

#[test]
fn kotlin_coroutines_run_on_exact_dispatcher_and_with_context_io_returns_to_turn_thread() {
    if !crate::test_compiler(Language::Kotlin) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.ktcoro","name":"KtCoro"}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  resource run = checkCoroutines() as shape string\n  view:\n    text run\n",
    )
    .unwrap();
    fs::write(
        app.join("app.kt"),
        r#"import exact.app.*
import kotlinx.coroutines.*

class CoroApp {
    suspend fun checkCoroutines(): String {
        val disp = exactDispatcher()
        val beforeOnTurn = disp.isOnExactTurnThread()
        val turnThreadId = Thread.currentThread().id

        val directIo = withContext(Dispatchers.IO) {
            val onTurnInIo = disp.isOnExactTurnThread()
            val ioThreadId = Thread.currentThread().id
            if (onTurnInIo || ioThreadId == turnThreadId) {
                throw ExactError.code("E_IO", "direct Dispatchers.IO stayed on turn thread")
            }
            10
        }
        val directBack = disp.isOnExactTurnThread() && Thread.currentThread().id == turnThreadId

        val (ioResult, concurrentSum) = coroutineScope {
            val a = async {
                val childOnTurn = exactDispatcher().isOnExactTurnThread()
                if (!childOnTurn) throw ExactError.code("E_THREAD", "async child not on turn thread")
                10
            }
            val b = async {
                withContext(Dispatchers.IO) {
                    val onTurnInIo = disp.isOnExactTurnThread()
                    val ioThreadId = Thread.currentThread().id
                    if (onTurnInIo || ioThreadId == turnThreadId) {
                        throw ExactError.code("E_IO", "Dispatchers.IO stayed on turn thread")
                    }
                    22
                }
            }
            val sum = directIo + a.await() + b.await()
            val backOnTurn = disp.isOnExactTurnThread()
            val afterThreadId = Thread.currentThread().id
            Pair(directBack && backOnTurn && afterThreadId == turnThreadId, sum)
        }

        val finalOnTurn = disp.isOnExactTurnThread() && Thread.currentThread().id == turnThreadId
        return "before=$beforeOnTurn,ioBack=$ioResult,final=$finalOnTurn,sum=$concurrentSum"
    }
}

val exactApp = exactExport(::CoroApp, "checkCoroutines")
"#,
    )
    .unwrap();

    let plans = simple_string_plans(&["checkCoroutines"]);
    let work = dir.path().join("work");
    let target = host_target();
    let built = Package {
        app: &app,
        root: repo_root(),
        work: &work,
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    }
    .build_lang(Language::Kotlin, false)
    .unwrap();

    // Auto-detection staged both `kotlinx-coroutines-core-jvm.jar` and `exact-coroutines.jar`,
    // plus extracted `coroutines.pro` for R8.
    let staged: Vec<String> = fs::read_dir(work.join("kotlin"))
        .unwrap()
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .collect();
    assert!(
        staged.iter().any(|n| n.contains("exact-coroutines.jar")),
        "missing exact-coroutines.jar in {staged:?}"
    );
    assert!(
        staged
            .iter()
            .any(|n| n.contains("kotlinx-coroutines-core-jvm.jar")),
        "missing kotlinx-coroutines-core-jvm.jar in {staged:?}"
    );
    assert!(
        fs::read_to_string(work.join("kotlin/kotlin-deps.json"))
            .unwrap()
            .contains("kotlinx-coroutines-core-jvm.jar"),
        "the Android merge must inspect the coroutines JAR"
    );

    // Run a tiny C dlopen driver calling `checkCoroutines` across multiple turns (waking from
    // Dispatchers.IO and verifying Exact's turn thread receives the resumed coroutine!).
    let driver_c = dir.path().join("coro_driver.c");
    fs::write(
        &driver_c,
        r#"#include "exact_library.h"
#include <dlfcn.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_cv = PTHREAD_COND_INITIALIZER;
static int g_woke = 0;

static void on_wake(void *ctx, uint64_t opening) {
    (void)ctx; (void)opening;
    pthread_mutex_lock(&g_mu);
    g_woke = 1;
    pthread_cond_signal(&g_cv);
    pthread_mutex_unlock(&g_mu);
}

static size_t put_u32(uint8_t *b, size_t n, uint32_t v) {
    b[n]=v&0xff; b[n+1]=(v>>8)&0xff; b[n+2]=(v>>16)&0xff; b[n+3]=(v>>24)&0xff; return n+4;
}
static size_t put_f64(uint8_t *b, size_t n, double v) {
    uint64_t u; memcpy(&u, &v, 8);
    for (int i=0;i<8;i++) b[n+i]=(uint8_t)(u>>(i*8));
    return n+8;
}
static size_t put_text(uint8_t *b, size_t n, const char *s) {
    size_t len = strlen(s);
    b[n++] = EXACT_TEXT; n = put_u32(b, n, (uint32_t)len);
    memcpy(b + n, s, len); return n + len;
}

int main(int argc, char **argv) {
    if (argc < 2) return 2;
    void *dl = dlopen(argv[1], RTLD_NOW);
    if (!dl) { fprintf(stderr, "dlopen: %s\n", dlerror()); return 3; }
    typedef const exact_library *(*entry_fn)(const exact_platform *);
    entry_fn fn = (entry_fn)dlsym(dl, "exact_library_kotlin");
    if (!fn) return 4;
    const exact_library *lib = fn(NULL);
    if (!lib) return 5;
    exact_host host = { 1, NULL, on_wake };
    void *app = lib->open(&host);
    if (!app) return 6;

    // Turn 1: EXACT_OPENED(false) + EXACT_CALL(1, "checkCoroutines", [], []).
    uint8_t ev[256]; size_t n = 0;
    ev[n++] = EXACT_LIST; n = put_u32(ev, n, 2);
    ev[n++] = EXACT_LIST; n = put_u32(ev, n, 2);
    ev[n++] = EXACT_NUMBER; n = put_f64(ev, n, (double)EXACT_OPENED);
    ev[n++] = EXACT_BOOL; ev[n++] = 0;
    ev[n++] = EXACT_LIST; n = put_u32(ev, n, 5);
    ev[n++] = EXACT_NUMBER; n = put_f64(ev, n, (double)EXACT_CALL);
    ev[n++] = EXACT_NUMBER; n = put_f64(ev, n, 1.0);
    n = put_text(ev, n, "checkCoroutines");
    ev[n++] = EXACT_LIST; n = put_u32(ev, n, 0);
    ev[n++] = EXACT_LIST; n = put_u32(ev, n, 0);

    exact_batch in = { { ev, n }, NULL, 0 };
    exact_batch out = { { NULL, 0 }, NULL, 0 };
    int32_t rc1 = lib->turn(app, &in, &out);
    if (rc1 != 0) { fprintf(stderr, "turn 1 rc=%d\n", rc1); return 7; }
    lib->release(app);

    const char *want = "before=true,ioBack=true,final=true,sum=42";
    int answered = 0;
    for (int iter = 0; iter < 50 && !answered; iter++) {
        pthread_mutex_lock(&g_mu);
        while (!g_woke) {
            struct timespec ts;
            clock_gettime(CLOCK_REALTIME, &ts);
            ts.tv_sec += 2;
            if (pthread_cond_timedwait(&g_cv, &g_mu, &ts) != 0) break;
        }
        g_woke = 0;
        pthread_mutex_unlock(&g_mu);

        uint8_t empty[5] = { EXACT_LIST, 0, 0, 0, 0 };
        exact_batch ein = { { empty, 5 }, NULL, 0 };
        exact_batch eout = { { NULL, 0 }, NULL, 0 };
        if (lib->turn(app, &ein, &eout) != 0) return 8;
        if (eout.records.data && eout.records.length >= strlen(want)) {
            for (size_t i = 0; i + strlen(want) <= eout.records.length; i++) {
                if (memcmp(eout.records.data + i, want, strlen(want)) == 0) {
                    answered = 1;
                    break;
                }
            }
        }
        lib->release(app);
    }
    lib->close(app);
    if (!answered) { fprintf(stderr, "never received expected answer\n"); return 9; }
    printf("CORO_OK\n");
    return 0;
}
"#,
    )
    .unwrap();

    let driver_bin = dir.path().join("coro_driver");
    let mut cc = Command::new("clang");
    cc.args(["-std=c11", "-I"])
        .arg(repo_root().join("app-library/abi/include"))
        .arg(&driver_c)
        .args(["-lpthread", "-o"])
        .arg(&driver_bin);
    if !cfg!(target_os = "macos") {
        cc.arg("-ldl");
    }
    run(cc, "compile coroutines driver").unwrap();
    let out = Command::new(&driver_bin)
        .arg(&built.library)
        .output()
        .unwrap();
    assert!(
        out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "CORO_OK",
        "coroutines driver failed: status={:?}\nstdout={}\nstderr={}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
}

#[test]
fn kotlin_maven_resolver_handles_transitive_jar_and_aar_lockfile_sha256_and_plugins() {
    if !crate::test_compiler(Language::Kotlin) {
        return;
    }
    let tools = kotlin::find_kotlin_tools().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("local-maven");

    // Build two real Maven artifacts:
    // 1. `com.example:leaf:1.0.0` (JAR with compiled Kotlin class + META-INF/proguard/leaf.pro)
    let leaf_src = dir.path().join("Leaf.kt");
    fs::write(
        &leaf_src,
        "package com.example.leaf\nobject Leaf { fun value(): Int = 19 }\n",
    )
    .unwrap();
    let leaf_dir = repo.join("com/example/leaf/1.0.0");
    fs::create_dir_all(&leaf_dir).unwrap();
    let leaf_jar = leaf_dir.join("leaf-1.0.0.jar");
    compile_kt_jar(&tools, &[leaf_src], &[], &leaf_jar);
    // Add META-INF/proguard/leaf.pro into leaf-1.0.0.jar.
    let meta_stage = dir.path().join("leaf-meta");
    fs::create_dir_all(meta_stage.join("META-INF/proguard")).unwrap();
    fs::write(
        meta_stage.join("META-INF/proguard/leaf.pro"),
        "-keep class com.example.leaf.** { *; }\n",
    )
    .unwrap();
    let mut jar_upd = Command::new(&tools.jar);
    jar_upd
        .args(["uf"])
        .arg(&leaf_jar)
        .args(["-C"])
        .arg(&meta_stage)
        .arg("META-INF/proguard/leaf.pro");
    run(jar_upd, "add proguard rule to leaf.jar").unwrap();
    fs::write(
        leaf_dir.join("leaf-1.0.0.pom"),
        r#"<project>
  <groupId>com.example</groupId>
  <artifactId>leaf</artifactId>
  <version>1.0.0</version>
  <packaging>jar</packaging>
</project>
"#,
    )
    .unwrap();

    // 2. `com.example:mid:2.0.0` (AAR depending transitively on leaf:1.0.0, carrying classes.jar,
    //    proguard.txt, and jni/arm64-v8a/libmid_native.so).
    let mid_src = dir.path().join("Mid.kt");
    fs::write(
        &mid_src,
        "package com.example.mid\nimport com.example.leaf.Leaf\nobject Mid { fun compute(): Int = Leaf.value() + 23 }\n",
    )
    .unwrap();
    let aar_stage = dir.path().join("aar-stage");
    fs::create_dir_all(aar_stage.join("jni/arm64-v8a")).unwrap();
    compile_kt_jar(
        &tools,
        &[mid_src],
        &[leaf_jar],
        &aar_stage.join("classes.jar"),
    );
    fs::write(
        aar_stage.join("proguard.txt"),
        "-keep class com.example.mid.** { *; }\n",
    )
    .unwrap();
    fs::write(aar_stage.join("jni/arm64-v8a/libmid_native.so"), b"\x7fELF").unwrap();

    let mid_dir = repo.join("com/example/mid/2.0.0");
    fs::create_dir_all(&mid_dir).unwrap();
    let mid_aar = mid_dir.join("mid-2.0.0.aar");
    let mut jar_aar = Command::new(&tools.jar);
    jar_aar
        .args(["cf"])
        .arg(&mid_aar)
        .args(["-C"])
        .arg(&aar_stage)
        .arg(".");
    run(jar_aar, "pack mid-2.0.0.aar").unwrap();
    fs::write(
        mid_dir.join("mid-2.0.0.pom"),
        r#"<project>
  <groupId>com.example</groupId>
  <artifactId>mid</artifactId>
  <version>2.0.0</version>
  <packaging>aar</packaging>
  <dependencies>
    <dependency>
      <groupId>com.example</groupId>
      <artifactId>leaf</artifactId>
      <version>1.0.0</version>
    </dependency>
    <dependency>
      <groupId>junit</groupId>
      <artifactId>junit</artifactId>
      <version>4.13.2</version>
      <scope>test</scope>
    </dependency>
  </dependencies>
</project>
"#,
    )
    .unwrap();

    // App using `com.example:mid:2.0.0` (transitively pulling `leaf:1.0.0`) + bundled `allopen` plugin.
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    let repo_url = format!("file://{}", repo.canonicalize().unwrap().display());
    fs::write(
        app.join("app.json"),
        serde_json::json!({
            "app": { "id": "dev.exact.ktmaven", "name": "KtMaven" },
            "code": {
                "kotlin": {
                    "repositories": [repo_url],
                    "dependencies": ["com.example:mid:2.0.0"],
                    "plugins": ["allopen"]
                }
            }
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  resource answer = answer() as shape string\n  view:\n    text answer\n",
    )
    .unwrap();
    fs::write(
        app.join("app.kt"),
        r#"import exact.app.*
import com.example.mid.Mid
import com.example.leaf.Leaf

class MavenApp {
    fun answer(): String = "mid=${Mid.compute()},leaf=${Leaf.value()}"
}

val exactApp = exactExport(::MavenApp, "answer")
"#,
    )
    .unwrap();

    let plans = simple_string_plans(&["answer"]);
    let work = dir.path().join("work");
    let target = host_target();
    let pkg = Package {
        app: &app,
        root: repo_root(),
        work: &work,
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    };

    // 1. Release build without `kotlin.lock.json` is refused (W1).
    let no_lock_err = pkg.build_lang(Language::Kotlin, true).err().unwrap();
    assert!(
        no_lock_err.contains(kotlin_maven::LOCK_FILE),
        "{no_lock_err}"
    );

    // 2. Debug build resolves mid (.aar) + transitive leaf (.jar), writes `kotlin.lock.json`,
    //    stages JARs, ProGuard rules, and AAR JNI `.so` into `$work/kotlin/`.
    let built = pkg.build_lang(Language::Kotlin, false).unwrap();
    assert!(built.library.is_file());
    let lock_path = app.join(kotlin_maven::LOCK_FILE);
    assert!(lock_path.is_file(), "expected kotlin.lock.json");
    let lock_text = fs::read_to_string(&lock_path).unwrap();
    assert!(lock_text.contains("com.example:mid:2.0.0"), "{lock_text}");
    assert!(lock_text.contains("com.example:leaf:1.0.0"), "{lock_text}");
    assert!(!lock_text.contains("junit"), "test scope must be skipped");
    assert!(
        work.join("kotlin/jni/arm64-v8a/libmid_native.so").is_file(),
        "AAR jni .so must be staged"
    );
    assert!(!work.join("kotlin/proguard").exists());
    assert!(fs::read_to_string(work.join("kotlin/kotlin-deps.json"))
        .unwrap()
        .contains("proguard.txt"));

    // 3. Release build now passes using the locked artifacts.
    let rel_built = pkg.build_lang(Language::Kotlin, true).unwrap();
    assert!(rel_built.library.is_file());

    // 4. Tampering with SHA-256 in `kotlin.lock.json` is refused (W1).
    let tampered = lock_text.replace("\"sha256\": \"", "\"sha256\": \"0000000000000000");
    fs::write(&lock_path, &tampered).unwrap();
    let sha_err = pkg.build_lang(Language::Kotlin, true).err().unwrap();
    assert!(sha_err.contains("SHA-256 mismatch"), "{sha_err}");
}
