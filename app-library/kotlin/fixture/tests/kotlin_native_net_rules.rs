//! `app.kt` compiled with Kotlin/Native 2.5.0 follows all 12 rules of
//! `app-library/fixtures/net_rules.rs` (LLP 1279 step 6e).

use exact_library_abi as abi;
use exact_library_carrier::{Library, Table};
use std::env;
use std::ffi::CString;
use std::fs;
use std::path::PathBuf;
#[cfg(not(target_os = "ios"))]
use std::process::Command;
use std::time::{Duration, Instant};

#[allow(unused_macros, unused_imports)]
#[path = "../../../fixtures/net_rules.rs"]
mod net_rules;

#[cfg(not(target_os = "ios"))]
const RULES_NATIVE_ENTRY_KT: &str = r#"@file:OptIn(
    kotlin.experimental.ExperimentalNativeApi::class,
    kotlinx.cinterop.ExperimentalForeignApi::class,
)
package exact.notes

import exact.app.*
import kotlinx.cinterop.*
import kotlin.native.CName

private val ruleSources = listOf(
    "rules open and keep",
    "rules read kept",
    "rules two socket readers",
    "rules two reply readers",
    "rules stopped read",
    "rules read in time",
    "rules refused upload",
    "rules closed upload",
    "rules package bytes",
    "rules package events",
    "rules stopped event",
    "rules http error",
    "rules socket error",
    "rules transfer error",
    "read past the end",
    "slow closure",
)

private class RulesNativeApp(afterFailure: Boolean) : App {
    private val rules = Rules()
    override suspend fun call(source: String, args: List<Value>, tables: List<RawTable>): Value =
        when (source) {
            "read past the end" -> Value.Text(tables[0].read { bytes ->
                listOf<() -> Any>(
                    { bytes.getByte(bytes.byteLength) },
                    { bytes.getIntLE(bytes.byteLength - 3) },
                    { bytes.getDoubleLE(bytes.byteLength - 7) },
                    { bytes.getByte(-1) },
                    { bytes.getDoubleLE(bytes.byteLength - 8) },
                ).joinToString(" ") { read ->
                    try {
                        read().toString()
                    } catch (_: IndexOutOfBoundsException) {
                        "refused"
                    }
                }
            })
            "slow closure" -> {
                Platform.mainThread { platform.posix.sleep(2u) }
                Value.Text("done")
            }
            else -> rules.call(source)
        }
}

private val encodedRuleExports: ByteArray by lazy {
    Export.encode(ruleSources.map { Export.source(it, "") })
}

@CName("exact_kn_init_ops")
fun _exactKnInitOps(opsPtr: COpaquePointer?) = exactKnInitOps(opsPtr)

@CName("exact_kn_exports")
fun _exactKnExports(outBytes: COpaquePointer?): Int =
    writeNativeExports(outBytes, encodedRuleExports)

@CName("exact_kn_open")
fun _exactKnOpen(opening: Long, hostCtx: COpaquePointer?, wakeFn: COpaquePointer?): COpaquePointer =
    openNativeSession(opening, hostCtx, wakeFn) { afterFailure -> RulesNativeApp(afterFailure) }

@CName("exact_kn_turn")
fun _exactKnTurn(
    ktSession: COpaquePointer?,
    recordsData: CPointer<ByteVar>?,
    recordsLen: Long,
    viewHandles: CPointer<ULongVar>?,
    viewPtrs: CPointer<CPointerVar<ByteVar>>?,
    viewLens: CPointer<LongVar>?,
    viewCount: Int,
    cSession: COpaquePointer?,
): Int = exactKnTurn(ktSession, recordsData, recordsLen, viewHandles, viewPtrs, viewLens, viewCount, cSession)

@CName("exact_kn_close")
fun _exactKnClose(ktSession: COpaquePointer?) = exactKnClose(ktSession)

@CName("exact_kn_free")
fun _exactKnFree(ktSession: COpaquePointer?) = exactKnFree(ktSession)

@CName("exact_kn_invoke_main")
fun _exactKnInvokeMain(
    ktSession: COpaquePointer?,
    closureId: Long,
    platformKind: Int,
    iosScene: COpaquePointer?,
    iosWindow: COpaquePointer?,
    iosVc: COpaquePointer?,
    macosWindow: COpaquePointer?,
    windowsHwnd: COpaquePointer?,
    linuxGtk: COpaquePointer?,
    watchApp: COpaquePointer?,
    watchDevice: COpaquePointer?,
) = exactKnInvokeMain(ktSession, closureId, platformKind, iosScene, iosWindow, iosVc, macosWindow, windowsHwnd, linuxGtk, watchApp, watchDevice)

@CName("exact_kn_drop_main")
fun _exactKnDropMain(ktSession: COpaquePointer?, closureId: Long) = exactKnDropMain(ktSession, closureId)
"#;

#[cfg(not(target_os = "ios"))]
const RULES_NATIVE_ENTRY_C: &str = r#"#include "exact_kotlin_native.c"

extern int32_t exact_kn_exports(void *out_bytes);
extern void *exact_kn_open(uint64_t opening, void *host_ctx, void *wake_fn);

static void *rules_open(const exact_host *host) {
    return kn_open_session(host, exact_kn_open);
}

static exact_library g_rules_library = {
    EXACT_LIBRARY_VERSION,
    sizeof(exact_library),
    {NULL, 0},
    NULL,
    0u,
    rules_open,
    kn_turn,
    kn_release,
    kn_close,
    kn_drop_view,
};

#ifdef _WIN32
static INIT_ONCE g_rules_once = INIT_ONCE_STATIC_INIT;
static BOOL CALLBACK rules_init_cb(PINIT_ONCE o, PVOID p, PVOID *c) {
    (void)o; (void)p; (void)c;
    exact_kn_init_ops(g_kn_ops);
    (void)exact_kn_exports(&g_rules_library.exports);
    return TRUE;
}
#else
static pthread_once_t g_rules_once = PTHREAD_ONCE_INIT;
static void rules_init_cb(void) {
    exact_kn_init_ops(g_kn_ops);
    (void)exact_kn_exports(&g_rules_library.exports);
}
#endif

#ifdef _WIN32
__declspec(dllexport)
#else
__attribute__((visibility("default")))
#endif
const exact_library *exact_library_kotlin_native_rules(const exact_platform *platform) {
    (void)platform;
#ifdef _WIN32
    InitOnceExecuteOnce(&g_rules_once, rules_init_cb, NULL, NULL);
#else
    pthread_once(&g_rules_once, rules_init_cb);
#endif
    return &g_rules_library;
}
"#;

#[cfg(not(target_os = "ios"))]
fn run_ok(cmd: &mut Command, what: &str) {
    let out = cmd.output().unwrap_or_else(|e| panic!("{what}: {e}"));
    assert!(
        out.status.success(),
        "{what} failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[cfg(not(target_os = "ios"))]
fn find_kn_env() -> Option<(PathBuf, PathBuf)> {
    let kn = env::var_os("EXACT_KOTLIN_NATIVE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)?;
    let java = env::var_os("EXACT_JAVA_HOME")
        .or_else(|| env::var_os("JAVA_HOME"))
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)?;
    let kext = if cfg!(windows) { ".bat" } else { "" };
    let jext = if cfg!(windows) { ".exe" } else { "" };
    if kn.join(format!("bin/konanc{kext}")).is_file()
        && java.join(format!("bin/java{jext}")).is_file()
    {
        Some((kn, java))
    } else {
        None
    }
}

#[cfg(windows)]
fn load_rules_entry(
    lib_path: &std::path::Path,
) -> unsafe extern "C" fn(*const abi::Platform) -> *const abi::Library {
    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(name: *const i8) -> *mut std::ffi::c_void;
        fn GetProcAddress(module: *mut std::ffi::c_void, name: *const i8) -> *mut std::ffi::c_void;
    }
    let cpath = CString::new(lib_path.to_str().unwrap()).unwrap();
    let dl = unsafe { LoadLibraryA(cpath.as_ptr()) };
    assert!(!dl.is_null(), "LoadLibraryA {} failed", lib_path.display());
    let sym = CString::new("exact_library_kotlin_native_rules").unwrap();
    let raw = unsafe { GetProcAddress(dl, sym.as_ptr()) };
    assert!(!raw.is_null(), "missing exact_library_kotlin_native_rules");
    unsafe { std::mem::transmute(raw) }
}

#[cfg(unix)]
fn load_rules_entry(
    lib_path: &std::path::Path,
) -> unsafe extern "C" fn(*const abi::Platform) -> *const abi::Library {
    let cpath = CString::new(lib_path.to_str().unwrap()).unwrap();
    let dl = unsafe { libc::dlopen(cpath.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
    assert!(!dl.is_null(), "dlopen {} failed", lib_path.display());
    let sym = CString::new("exact_library_kotlin_native_rules").unwrap();
    let raw = unsafe { libc::dlsym(dl, sym.as_ptr()) };
    assert!(!raw.is_null(), "missing exact_library_kotlin_native_rules");
    unsafe { std::mem::transmute(raw) }
}

#[cfg(windows)]
fn find_mingw_gcc(konan_data: &std::path::Path) -> PathBuf {
    let deps = konan_data.join("dependencies");
    for entry in fs::read_dir(&deps)
        .expect("read konan-data/dependencies")
        .flatten()
    {
        let p = entry.path();
        if p.is_dir()
            && p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("msys2-mingw-w64-x86_64"))
        {
            for rel in [
                "bin/gcc.exe",
                "bin/x86_64-w64-mingw32-gcc.exe",
                "bin/clang.exe",
            ] {
                let c = p.join(rel);
                if c.is_file() {
                    return c;
                }
            }
        }
    }
    panic!(
        "msys2-mingw-w64-x86_64 gcc not found under {}",
        deps.display()
    );
}

fn reads_stay_inside_a_table(host: net_rules::Host) {
    let answer = host.ask_with("read past the end", vec![Table::new(&[0; 16])]);
    assert_eq!(answer, "refused refused refused refused 0.0");
}

/// A dialog that the app opened on the main thread can stay open for minutes.
fn a_running_closure_does_not_hold_the_close(host: net_rules::Host) {
    let closure = host.main_closure("slow closure");
    let (begun, begins) = std::sync::mpsc::channel();
    let main = std::thread::spawn(move || {
        begun.send(()).unwrap();
        closure.run_with(&abi::PlatformHandles::empty(0));
    });
    begins.recv().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let started = Instant::now();
    host.close();
    assert!(started.elapsed() < Duration::from_secs(1));
    main.join().unwrap();
}

#[test]
fn kotlin_native_follows_all_12_net_rules() {
    let scratch = env::temp_dir().join(format!("exact-kn-net-rules-{}", std::process::id()));
    let _ = fs::remove_dir_all(&scratch);

    let prebuilt = env::var_os("EXACT_KN_RULES_LIB")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    #[cfg(target_os = "ios")]
    let (lib_path, cleanup_scratch) = (
        prebuilt.expect("set EXACT_KN_RULES_LIB to the Simulator dylib built on the Mac"),
        false,
    );
    #[cfg(not(target_os = "ios"))]
    let (lib_path, cleanup_scratch) = if let Some(prebuilt) = prebuilt {
        (prebuilt, false)
    } else {
        let Some((kn_home, java_home)) = find_kn_env() else {
            assert!(
                env::var_os("EXACT_REQUIRE_ALL_LANGS").is_none_or(|v| v != "1"),
                "EXACT_REQUIRE_ALL_LANGS=1: EXACT_KOTLIN_NATIVE_HOME is not set"
            );
            eprintln!("skipped: EXACT_KOTLIN_NATIVE_HOME is not set");
            return;
        };

        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let kotlin_root = manifest.parent().unwrap();
        let repo_root = kotlin_root.parent().unwrap().parent().unwrap();
        let konan_data = env::var_os("KONAN_DATA_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                kn_home
                    .parent()
                    .map(|p| p.join("konan-data"))
                    .unwrap_or_else(|| kn_home.join("konan-data"))
            });
        fs::create_dir_all(&konan_data).unwrap();
        fs::create_dir_all(&scratch).unwrap();

        let (kn_target, handles_file) = if cfg!(target_os = "macos") {
            ("macos_arm64", "HandlesMacos.kt")
        } else if cfg!(windows) {
            ("mingw_x64", "HandlesWindows.kt")
        } else if cfg!(target_arch = "aarch64") {
            ("linux_arm64", "HandlesLinux.kt")
        } else {
            ("linux_x64", "HandlesLinux.kt")
        };

        let konanc = kn_home.join(if cfg!(windows) {
            "bin/konanc.bat"
        } else {
            "bin/konanc"
        });
        let stdlib_cache = kn_home.join(format!("klib/cache/{kn_target}-gSTATIC-system"));

        let mut sdk_sources: Vec<PathBuf> = fs::read_dir(kotlin_root.join("src/common"))
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "kt"))
            .collect();
        sdk_sources.sort();
        sdk_sources.push(kotlin_root.join("src/native/Platform.kt"));
        sdk_sources.push(kotlin_root.join("src/native").join(handles_file));

        let sdk_klib = scratch.join("exact-app.klib");
        let mut cmd = Command::new(&konanc);
        cmd.env("JAVA_HOME", &java_home)
            .env("KONAN_DATA_DIR", &konan_data)
            .args(["-target", kn_target, "-p", "library", "-o"])
            .arg(&sdk_klib)
            .args(&sdk_sources);
        run_ok(&mut cmd, "compile exact-app.klib");

        let entry_kt = scratch.join("RulesNativeEntry.kt");
        fs::write(&entry_kt, RULES_NATIVE_ENTRY_KT).unwrap();
        let kn_base = scratch.join("rules_kn");
        let mut cmd = Command::new(&konanc);
        cmd.env("JAVA_HOME", &java_home)
            .env("KONAN_DATA_DIR", &konan_data)
            .args(["-target", kn_target, "-g", "-p", "static"]);
        if stdlib_cache.is_dir() {
            cmd.arg(format!("-Xcache-directory={}", stdlib_cache.display()));
        }
        cmd.arg("-l")
            .arg(&sdk_klib)
            .arg("-o")
            .arg(&kn_base)
            .arg(manifest.join("src/Rules.kt"))
            .arg(&entry_kt);
        run_ok(&mut cmd, "compile Rules.kt (Kotlin/Native)");

        let entry_c = scratch.join("rules_entry.c");
        fs::write(&entry_c, RULES_NATIVE_ENTRY_C).unwrap();

        #[cfg(target_os = "macos")]
        let built_lib = {
            let dylib = scratch.join("librules_kn.dylib");
            let mut link = Command::new("xcrun");
            link.args([
                "--sdk",
                "macosx",
                "clang",
                "-target",
                "arm64-apple-macos14.0",
                "-std=c11",
                "-dynamiclib",
                "-O1",
                "-I",
            ])
            .arg(repo_root.join("app-library/abi/include"))
            .arg("-I")
            .arg(kotlin_root.join("shim"))
            .arg(&entry_c)
            .arg(scratch.join("librules_kn.a"))
            .args([
                "-lc++",
                "-lobjc",
                "-framework",
                "Foundation",
                "-framework",
                "CoreFoundation",
                "-framework",
                "AppKit",
                "-Wl,-adhoc_codesign",
                "-Wl,-dead_strip",
                "-Wl,-u,_exact_library_kotlin_native_rules",
                "-Wl,-exported_symbol,_exact_library_kotlin_native_rules",
                "-o",
            ])
            .arg(&dylib);
            run_ok(&mut link, "link Kotlin/Native net_rules dylib");
            dylib
        };

        #[cfg(target_os = "linux")]
        let built_lib = {
            let so = scratch.join("librules_kn.so");
            let mut link = Command::new("clang");
            link.args(["-std=c11", "-shared", "-fPIC", "-O1", "-I"])
                .arg(repo_root.join("app-library/abi/include"))
                .arg("-I")
                .arg(kotlin_root.join("shim"))
                .arg(&entry_c)
                .arg(scratch.join("librules_kn.a"))
                .args(["-lstdc++", "-lpthread", "-ldl", "-lm", "-o"])
                .arg(&so);
            run_ok(&mut link, "link Kotlin/Native net_rules so");
            so
        };

        #[cfg(windows)]
        let built_lib = {
            let dll = scratch.join("rules_kn.dll");
            let def = scratch.join("rules_kn.def");
            fs::write(&def, "EXPORTS\n  exact_library_kotlin_native_rules\n").unwrap();
            let gcc = find_mingw_gcc(&konan_data);
            let mut link = Command::new(&gcc);
            if let Some(bin) = gcc.parent() {
                let cur = env::var_os("PATH").unwrap_or_default();
                let mut merged = std::ffi::OsString::from(bin);
                merged.push(";");
                merged.push(cur);
                link.env("PATH", merged);
            }
            link.args([
                "-std=c11",
                "-shared",
                "-O1",
                "-static-libgcc",
                "-static-libstdc++",
                "-I",
            ])
            .arg(repo_root.join("app-library/abi/include"))
            .arg("-I")
            .arg(kotlin_root.join("shim"))
            .arg(&def)
            .arg(&entry_c)
            .arg(scratch.join("librules_kn.a"))
            .args([
                "-Wl,-Bstatic",
                "-lstdc++",
                "-lwinpthread",
                "-Wl,-Bdynamic",
                "-lbcrypt",
                "-lws2_32",
                "-ladvapi32",
                "-luserenv",
                "-lpsapi",
                "-lole32",
                "-lkernel32",
                "-o",
            ])
            .arg(&dll);
            run_ok(&mut link, "link Kotlin/Native net_rules dll");
            dll
        };

        (built_lib, true)
    };

    let entry = load_rules_entry(&lib_path);

    let make_host =
        || net_rules::Host::start(unsafe { Library::new(entry(&abi::Platform::NONE)) }.unwrap());

    let rules: &[(&str, fn(net_rules::Host))] = &[
        (
            "open_socket_outlives_its_call",
            net_rules::open_socket_outlives_its_call,
        ),
        (
            "connecting_socket_closes_with_its_call",
            net_rules::connecting_socket_closes_with_its_call,
        ),
        (
            "two_tasks_read_one_socket",
            net_rules::two_tasks_read_one_socket,
        ),
        (
            "two_tasks_read_one_reply",
            net_rules::two_tasks_read_one_reply,
        ),
        (
            "stopped_read_leaves_the_reply_open",
            net_rules::stopped_read_leaves_the_reply_open,
        ),
        (
            "time_limit_loses_no_bytes",
            net_rules::time_limit_loses_no_bytes,
        ),
        (
            "reply_that_ends_first_ends_the_upload",
            net_rules::reply_that_ends_first_ends_the_upload,
        ),
        (
            "closed_upload_ends_a_waiting_send",
            net_rules::closed_upload_ends_a_waiting_send,
        ),
        (
            "package_bytes_travel_beside_the_value",
            net_rules::package_bytes_travel_beside_the_value,
        ),
        (
            "package_events_wait_for_a_reader",
            net_rules::package_events_wait_for_a_reader,
        ),
        (
            "stopped_event_read_still_unsubscribes",
            net_rules::stopped_event_read_still_unsubscribes,
        ),
        (
            "errors_have_the_same_codes",
            net_rules::errors_have_the_same_codes,
        ),
    ];
    for &(name, rule_fn) in rules {
        eprintln!("running kotlin/native net_rule: {name}");
        rule_fn(make_host());
    }

    reads_stay_inside_a_table(make_host());
    a_running_closure_does_not_hold_the_close(make_host());

    if cleanup_scratch {
        let _ = fs::remove_dir_all(&scratch);
    }
}
