use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    println!("cargo::rustc-check-cfg=cfg(exact_swift_fixture)");
    println!("cargo::rerun-if-env-changed=CARGO_ENCODED_RUSTFLAGS");
    println!("cargo::rerun-if-env-changed=RUSTFLAGS");
    println!("cargo::rerun-if-env-changed=EXACT_SWIFT_TOOLCHAIN");
    println!("cargo::rerun-if-env-changed=EXACT_SWIFT_ANDROID_SDK");
    println!("cargo::rerun-if-env-changed=ANDROID_API_LEVEL");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let swift_root = manifest_dir.parent().unwrap();
    let abi_header = swift_root
        .parent()
        .unwrap()
        .join("abi/include/exact_library.h");
    let c_include = swift_root.join("Sources/CExactLibrary");
    let sdk_dir = swift_root.join("Sources/ExactApp");
    let notes_swift = manifest_dir.join("src/Notes.swift");
    let careless_swift = [
        manifest_dir.join("src/Careless.swift"),
        manifest_dir.join("src/Rules.swift"),
    ];
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    println!("cargo::rerun-if-changed={}", abi_header.display());
    println!(
        "cargo::rerun-if-changed={}",
        c_include.join("module.modulemap").display()
    );
    println!(
        "cargo::rerun-if-changed={}",
        c_include.join("shim.h").display()
    );
    println!("cargo::rerun-if-changed={}", notes_swift.display());
    for source in &careless_swift {
        println!("cargo::rerun-if-changed={}", source.display());
    }

    let mut sdk_sources: Vec<PathBuf> = fs::read_dir(&sdk_dir)
        .expect("read Sources/ExactApp")
        .map(|entry| entry.expect("dir entry").path())
        .filter(|path| path.extension().and_then(|s| s.to_str()) == Some("swift"))
        .collect();
    sdk_sources.sort();
    for source in &sdk_sources {
        println!("cargo::rerun-if-changed={}", source.display());
    }

    let vendor = env::var("CARGO_CFG_TARGET_VENDOR").unwrap_or_default();
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();

    if vendor == "apple" {
        build_apple(
            &c_include,
            &sdk_sources,
            &notes_swift,
            &careless_swift,
            &out_dir,
        );
        println!("cargo::rustc-cfg=exact_swift_fixture");
    } else if os == "android" {
        if build_android(
            &c_include,
            &sdk_sources,
            &notes_swift,
            &careless_swift,
            &out_dir,
        ) {
            println!("cargo::rustc-cfg=exact_swift_fixture");
        }
    } else if os == "linux" || os == "windows" {
        if build_desktop(
            &os,
            &c_include,
            &sdk_sources,
            &notes_swift,
            &careless_swift,
            &out_dir,
        ) {
            println!("cargo::rustc-cfg=exact_swift_fixture");
        }
    }
}

fn build_apple(
    c_include: &Path,
    sdk_sources: &[PathBuf],
    notes_swift: &Path,
    careless_swift: &[PathBuf; 2],
    out_dir: &Path,
) {
    let (sdk_name, swift_target) = apple_target();
    let sdk_path = xcrun_sdk_path(sdk_name);
    let release = is_release();
    let sanitizer = detect_sanitizer();
    let module_cache = out_dir.join("module-cache");
    fs::create_dir_all(&module_cache).expect("create module cache");

    let mut cmd = swiftc_apple(&sdk_path, &swift_target, &module_cache, release, sanitizer);
    cmd.args([
        "-parse-as-library",
        "-emit-library",
        "-static",
        "-emit-module",
    ])
    .args(["-module-name", "ExactApp"])
    .arg("-I")
    .arg(c_include)
    .arg("-emit-module-path")
    .arg(out_dir.join("ExactApp.swiftmodule"))
    .arg("-o")
    .arg(out_dir.join("libExactApp.a"))
    .args(sdk_sources);
    run(cmd, "compile ExactApp");

    let mut cmd = swiftc_apple(&sdk_path, &swift_target, &module_cache, release, sanitizer);
    cmd.args(["-parse-as-library", "-emit-library", "-static"])
        .args(["-module-name", "ExactNotesSwift"])
        .arg("-I")
        .arg(c_include)
        .arg("-I")
        .arg(out_dir)
        .arg("-o")
        .arg(out_dir.join("libexact_notes_swift.a"))
        .arg(notes_swift);
    run(cmd, "compile Notes.swift");

    let mut cmd = swiftc_apple(&sdk_path, &swift_target, &module_cache, release, sanitizer);
    cmd.args(["-parse-as-library", "-emit-library", "-static"])
        .args(["-module-name", "ExactCarelessSwift"])
        .arg("-I")
        .arg(c_include)
        .arg("-I")
        .arg(out_dir)
        .arg("-o")
        .arg(out_dir.join("libexact_careless_swift.a"))
        .args(careless_swift);
    run(cmd, "compile Careless.swift and Rules.swift");

    println!("cargo::rustc-link-search=native={}", out_dir.display());
    println!(
        "cargo::rustc-link-search=native={}/usr/lib/swift",
        sdk_path.display()
    );
    println!("cargo::rustc-link-search=native=/usr/lib/swift");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo::rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
        // Apple swiftc emits an Apple-specific ASan version-check symbol while rustc links LLVM's
        // ASan runtime (`v8`). Alias it when rustc supplies its own runtime so plain
        // `RUSTFLAGS=-Zsanitizer=address` links without extra flags.
        if sanitizer == Some("address") && !has_rustflag("external-clangrt") {
            if let Some(sym) = apple_asan_version_symbol(&out_dir.join("libExactApp.a")) {
                println!(
                    "cargo::rustc-link-arg=-Wl,-alias,___asan_version_mismatch_check_v8,{sym}"
                );
            }
        }
    }
    println!("cargo::rustc-link-lib=static=exact_notes_swift");
    println!("cargo::rustc-link-lib=static=exact_careless_swift");
    println!("cargo::rustc-link-lib=static=ExactApp");
}

fn resolve_swiftc_from_env() -> Option<(PathBuf, PathBuf)> {
    let tc = PathBuf::from(env::var("EXACT_SWIFT_TOOLCHAIN").ok()?);
    let exe = if cfg!(windows) {
        "swiftc.exe"
    } else {
        "swiftc"
    };
    let mut swiftc = if tc.is_file() {
        Some(tc.clone())
    } else if tc.join("usr/bin").join(exe).is_file() {
        Some(tc.join("usr/bin").join(exe))
    } else if tc.join("bin").join(exe).is_file() {
        Some(tc.join("bin").join(exe))
    } else {
        None
    };
    if swiftc.is_none() {
        for sub in [
            "Toolchains",
            "Program Files/Swift/Toolchains",
            "LocalApp/Programs/Swift/Toolchains",
        ] {
            let dir = tc.join(sub);
            if let Ok(rd) = fs::read_dir(&dir) {
                let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
                entries.sort();
                for e in entries {
                    let cand = e.join("usr/bin").join(exe);
                    if cand.is_file() {
                        swiftc = Some(cand);
                        break;
                    }
                }
            }
            if swiftc.is_some() {
                break;
            }
        }
    }
    let swiftc = swiftc?;
    let bin_dir = swiftc.parent()?.to_path_buf();
    Some((swiftc, bin_dir))
}

fn resolve_windows_sdk_from_env(tc_root: &Path) -> Option<PathBuf> {
    let is_sdk = |p: &Path| {
        p.join("usr/lib/swift/windows/x86_64/swiftCore.lib")
            .is_file()
            || p.join("SDKSettings.json").is_file()
    };
    if let Ok(sdkroot) = env::var("SDKROOT") {
        let p = PathBuf::from(sdkroot);
        if is_sdk(&p) {
            return Some(p);
        }
    }
    let mut bases = Vec::new();
    if let Ok(tc) = env::var("EXACT_SWIFT_TOOLCHAIN") {
        bases.push(PathBuf::from(tc));
    }
    for anc in tc_root.ancestors().take(5) {
        bases.push(anc.to_path_buf());
    }
    for base in bases {
        for plat in [
            base.join("Platforms"),
            base.join("Program Files/Swift/Platforms"),
            base.join("LocalApp/Programs/Swift/Platforms"),
        ] {
            let direct = plat.join("Windows.platform/Developer/SDKs/Windows.sdk");
            if is_sdk(&direct) {
                return Some(direct);
            }
            if let Ok(rd) = fs::read_dir(&plat) {
                for e in rd.flatten() {
                    let cand = e.path().join("Windows.platform/Developer/SDKs/Windows.sdk");
                    if is_sdk(&cand) {
                        return Some(cand);
                    }
                }
            }
        }
    }
    None
}

fn resolve_android_sdk_from_env() -> Option<PathBuf> {
    let base = PathBuf::from(env::var("EXACT_SWIFT_ANDROID_SDK").ok()?);
    let check = |d: &Path| {
        d.join("swift-resources/usr/lib/swift_static-aarch64/android/libswiftCore.a")
            .is_file()
    };
    if check(&base) {
        return Some(base);
    }
    let nested = base.join("swift-android");
    if check(&nested) {
        return Some(nested);
    }
    let bundle = base.join("swift-6.4.4-RELEASE_android.artifactbundle/swift-android");
    if check(&bundle) {
        return Some(bundle);
    }
    None
}

fn build_android(
    c_include: &Path,
    sdk_sources: &[PathBuf],
    notes_swift: &Path,
    careless_swift: &[PathBuf; 2],
    out_dir: &Path,
) -> bool {
    let Some((swiftc, bin_dir)) = resolve_swiftc_from_env() else {
        return false;
    };
    let Some(sdk_root) = resolve_android_sdk_from_env() else {
        return false;
    };
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "aarch64".into());
    let (swift_arch, res_subdir) = match arch.as_str() {
        "aarch64" => ("aarch64", "swift_static-aarch64"),
        "arm" => ("armv7", "swift_static-armv7"),
        "x86_64" => ("x86_64", "swift_static-x86_64"),
        _ => return false,
    };
    let api = env::var("ANDROID_API_LEVEL").unwrap_or_else(|_| "29".into());
    let swift_triple = format!("{swift_arch}-unknown-linux-android{api}");
    let sysroot = sdk_root.join("ndk-sysroot");
    if !sysroot.join("usr/include").is_dir() {
        return false;
    }
    let static_res = sdk_root.join("swift-resources/usr/lib").join(res_subdir);
    let static_android_lib = static_res.join("android");
    let swiftrt = static_android_lib.join(swift_arch).join("swiftrt.o");
    if !swiftrt.is_file() {
        return false;
    }

    let release = is_release();
    let module_cache = out_dir.join("module-cache");
    fs::create_dir_all(&module_cache).expect("create module cache");

    let base_cmd = || {
        let mut cmd = Command::new(&swiftc);
        cmd.args([
            "-swift-version",
            "6",
            "-enable-upcoming-feature",
            "NonisolatedNonsendingByDefault",
            "-warnings-as-errors",
            "-target",
            &swift_triple,
            "-sdk",
        ])
        .arg(&sysroot)
        .arg("-resource-dir")
        .arg(&static_res)
        .arg("-module-cache-path")
        .arg(&module_cache)
        .args(["-parse-as-library", "-I"])
        .arg(c_include);
        if release {
            cmd.args(["-O", "-whole-module-optimization"]);
        } else {
            cmd.args(["-Onone", "-gline-tables-only"]);
        }
        cmd
    };

    let exact_app_obj = out_dir.join("ExactApp.o");
    let notes_obj = out_dir.join("ExactNotesSwift.o");
    let careless_obj = out_dir.join("ExactCarelessSwift.o");

    let mut cmd = base_cmd();
    cmd.args([
        "-emit-object",
        "-whole-module-optimization",
        "-emit-module",
        "-module-name",
        "ExactApp",
        "-emit-module-path",
    ])
    .arg(out_dir.join("ExactApp.swiftmodule"))
    .arg("-o")
    .arg(&exact_app_obj)
    .args(sdk_sources);
    run(cmd, "compile ExactApp for Android");

    let mut cmd = base_cmd();
    cmd.args([
        "-emit-object",
        "-whole-module-optimization",
        "-module-name",
        "ExactNotesSwift",
        "-I",
    ])
    .arg(out_dir)
    .arg("-o")
    .arg(&notes_obj)
    .arg(notes_swift);
    run(cmd, "compile Notes.swift for Android");

    let mut cmd = base_cmd();
    cmd.args([
        "-emit-object",
        "-whole-module-optimization",
        "-module-name",
        "ExactCarelessSwift",
        "-I",
    ])
    .arg(out_dir)
    .arg("-o")
    .arg(&careless_obj)
    .args(careless_swift);
    run(cmd, "compile Careless.swift and Rules.swift for Android");

    let cc = env::var("CC_aarch64_linux_android")
        .or_else(|_| env::var("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"))
        .unwrap_or_else(|_| "clang".into());
    let compat_c = out_dir.join("exact_swift_android_compat.c");
    let compat_o = out_dir.join("exact_swift_android_compat.o");
    fs::write(
        &compat_c,
        r#"#include <stddef.h>
#include <stdint.h>
#if defined(__LP64__)
__attribute__((weak, visibility("hidden")))
size_t exact_ndk_hash_memory(const void *ptr, size_t len)
    __asm__("_ZNSt6__ndk113__hash_memoryEPKvm");
size_t exact_ndk_hash_memory(const void *ptr, size_t len) {
    const uint8_t *p = (const uint8_t *)ptr;
    uint64_t h = 14695981039346656037ULL;
    for (size_t i = 0; i < len; ++i) { h ^= (uint64_t)p[i]; h *= 1099511628211ULL; }
    h ^= h >> 33; h *= 0xff51afd7ed558ccdULL; h ^= h >> 33;
    return (size_t)h;
}
#else
__attribute__((weak, visibility("hidden")))
size_t exact_ndk_hash_memory(const void *ptr, size_t len)
    __asm__("_ZNSt6__ndk113__hash_memoryEPKvj");
size_t exact_ndk_hash_memory(const void *ptr, size_t len) {
    const uint8_t *p = (const uint8_t *)ptr;
    uint32_t h = 2166136261U;
    for (size_t i = 0; i < len; ++i) { h ^= (uint32_t)p[i]; h *= 16777619U; }
    h ^= h >> 16; h *= 0x85ebca6bU; h ^= h >> 13;
    return (size_t)h;
}
#endif
"#,
    )
    .expect("write android compat c");
    let mut cc_cmd = Command::new(&cc);
    cc_cmd
        .args(["-O2", "-fPIC", "-c"])
        .arg(&compat_c)
        .arg("-o")
        .arg(&compat_o);
    run(cc_cmd, "compile android libc++ compat shim");

    let ar = env::var("AR_aarch64_linux_android")
        .or_else(|_| env::var("AR"))
        .unwrap_or_else(|_| "ar".into());
    for (lib, objs) in [
        ("libExactApp.a", vec![&exact_app_obj, &compat_o]),
        ("libexact_notes_swift.a", vec![&notes_obj]),
        ("libexact_careless_swift.a", vec![&careless_obj]),
    ] {
        let arc = out_dir.join(lib);
        let _ = fs::remove_file(&arc);
        let mut a = Command::new(&ar);
        a.arg("rcs").arg(&arc).args(&objs);
        run(a, &format!("archive {lib}"));
    }

    let autolink_bin = bin_dir.join("swift-autolink-extract");
    let autolink_file = out_dir.join("fixture.autolink");
    let mut al = Command::new(&autolink_bin);
    al.args([&exact_app_obj, &notes_obj, &careless_obj])
        .arg("-o")
        .arg(&autolink_file);
    run(al, "extract Android Swift autolink flags");
    let al_text = fs::read_to_string(&autolink_file).expect("read autolink");

    println!("cargo::rustc-link-search=native={}", out_dir.display());
    println!("cargo::rustc-link-lib=static=exact_notes_swift");
    println!("cargo::rustc-link-lib=static=exact_careless_swift");
    println!("cargo::rustc-link-lib=static=ExactApp");

    println!("cargo::rustc-link-arg={}", swiftrt.display());
    println!("cargo::rustc-link-arg=-L{}", static_android_lib.display());
    println!("cargo::rustc-link-arg=-Wl,--start-group");
    let mut seen = BTreeSet::new();
    for tok in al_text.split_whitespace() {
        if matches!(tok, "-lm" | "-ldl" | "-llog") {
            continue;
        }
        if seen.insert(tok.to_owned()) {
            println!("cargo::rustc-link-arg={tok}");
        }
    }
    for lib in [
        "-lswiftCore",
        "-lswift_Concurrency",
        "-ldispatch",
        "-lBlocksRuntime",
        "-lswiftAndroid",
    ] {
        if seen.insert(lib.to_owned()) {
            println!("cargo::rustc-link-arg={lib}");
        }
    }
    println!("cargo::rustc-link-arg=-Wl,--end-group");
    println!("cargo::rustc-link-arg=-Wl,-Bstatic");
    println!("cargo::rustc-link-arg=-lc++_static");
    println!("cargo::rustc-link-arg=-lc++abi");
    // Rust invokes clang with -nodefaultlibs, so supply clang_rt builtins for __isOSVersionAtLeast.
    if let Some(prebuilt) = Path::new(&cc).parent().and_then(Path::parent) {
        if let Ok(rd) = fs::read_dir(prebuilt.join("lib/clang")) {
            let rt_name = format!("libclang_rt.builtins-{swift_arch}-android.a");
            for entry in rd.flatten() {
                let cand = entry.path().join("lib/linux").join(&rt_name);
                if cand.is_file() {
                    println!("cargo::rustc-link-arg={}", cand.display());
                    break;
                }
            }
        }
    }
    println!("cargo::rustc-link-arg=-Wl,-Bdynamic");
    println!("cargo::rustc-link-arg=-lm");
    println!("cargo::rustc-link-arg=-ldl");
    println!("cargo::rustc-link-arg=-llog");
    println!("cargo::rustc-link-arg=-lc");
    true
}

fn build_desktop(
    os: &str,
    c_include: &Path,
    sdk_sources: &[PathBuf],
    notes_swift: &Path,
    careless_swift: &[PathBuf; 2],
    out_dir: &Path,
) -> bool {
    let Some((swiftc, bin_dir)) = resolve_swiftc_from_env() else {
        return false;
    };
    let tc_root = bin_dir
        .parent()
        .and_then(Path::parent)
        .unwrap_or(&bin_dir)
        .to_path_buf();
    let release = is_release();
    let module_cache = out_dir.join("module-cache");
    fs::create_dir_all(&module_cache).expect("create module cache");

    let win_sdk = if os == "windows" {
        let Some(sdk) = resolve_windows_sdk_from_env(&tc_root) else {
            return false;
        };
        Some(sdk)
    } else {
        None
    };

    let base_cmd = || {
        let mut cmd = Command::new(&swiftc);
        if os == "windows" {
            if let Ok(tc) = env::var("EXACT_SWIFT_TOOLCHAIN") {
                let mut merged = std::ffi::OsString::from(&tc);
                merged.push(";");
                if let Some(cur) = env::var_os("PATH") {
                    merged.push(cur);
                }
                cmd.env("PATH", merged);
            }
        }
        cmd.args([
            "-swift-version",
            "6",
            "-enable-upcoming-feature",
            "NonisolatedNonsendingByDefault",
            "-warnings-as-errors",
        ]);
        if let Some(ref sdk) = win_sdk {
            cmd.arg("-sdk").arg(sdk);
        }
        cmd.arg("-module-cache-path")
            .arg(&module_cache)
            .args(["-parse-as-library", "-I"])
            .arg(c_include);
        if release {
            cmd.args(["-O", "-whole-module-optimization"]);
        } else {
            cmd.args(["-Onone", "-gline-tables-only"]);
        }
        cmd
    };

    let is_win = os == "windows";
    let exact_app_out = out_dir.join(if is_win {
        "ExactApp.obj"
    } else {
        "libExactApp.a"
    });
    let notes_out = out_dir.join(if is_win {
        "exact_notes_swift.obj"
    } else {
        "libexact_notes_swift.a"
    });
    let careless_out = out_dir.join(if is_win {
        "exact_careless_swift.obj"
    } else {
        "libexact_careless_swift.a"
    });

    let mut cmd = base_cmd();
    if is_win {
        cmd.args(["-emit-object", "-whole-module-optimization", "-static"]);
    } else {
        cmd.args(["-emit-library", "-static"]);
    }
    cmd.args([
        "-emit-module",
        "-module-name",
        "ExactApp",
        "-emit-module-path",
    ])
    .arg(out_dir.join("ExactApp.swiftmodule"))
    .arg("-o")
    .arg(&exact_app_out)
    .args(sdk_sources);
    run(cmd, "compile ExactApp");

    let mut cmd = base_cmd();
    if is_win {
        cmd.args(["-emit-object", "-whole-module-optimization", "-static"]);
    } else {
        cmd.args(["-emit-library", "-static"]);
    }
    cmd.args(["-module-name", "ExactNotesSwift", "-I"])
        .arg(out_dir)
        .arg("-o")
        .arg(&notes_out)
        .arg(notes_swift);
    run(cmd, "compile Notes.swift");

    let mut cmd = base_cmd();
    if is_win {
        cmd.args(["-emit-object", "-whole-module-optimization", "-static"]);
    } else {
        cmd.args(["-emit-library", "-static"]);
    }
    cmd.args(["-module-name", "ExactCarelessSwift", "-I"])
        .arg(out_dir)
        .arg("-o")
        .arg(&careless_out)
        .args(careless_swift);
    run(cmd, "compile Careless.swift and Rules.swift");

    if is_win {
        println!("cargo::rustc-link-arg={}", notes_out.display());
        println!("cargo::rustc-link-arg={}", careless_out.display());
        println!("cargo::rustc-link-arg={}", exact_app_out.display());
    } else {
        println!("cargo::rustc-link-search=native={}", out_dir.display());
        println!("cargo::rustc-link-lib=static=exact_notes_swift");
        println!("cargo::rustc-link-lib=static=exact_careless_swift");
        println!("cargo::rustc-link-lib=static=ExactApp");
    }

    if os == "linux" {
        let swift_lib = tc_root.join("usr/lib/swift/linux");
        let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "aarch64".into());
        let swiftrt = swift_lib.join(&arch).join("swiftrt.o");
        if swiftrt.is_file() {
            println!("cargo::rustc-link-arg={}", swiftrt.display());
        }
        println!("cargo::rustc-link-search=native={}", swift_lib.display());
        println!("cargo::rustc-link-arg=-Wl,-rpath,{}", swift_lib.display());
        for lib in [
            "swiftCore",
            "swift_Concurrency",
            "swiftSwiftOnoneSupport",
            "swiftGlibc",
            "swift_Builtin_float",
            "swiftSynchronization",
            "swift_StringProcessing",
            "swift_RegexParser",
            "dispatch",
            "BlocksRuntime",
        ] {
            if swift_lib.join(format!("lib{lib}.so")).is_file() {
                println!("cargo::rustc-link-lib=dylib={lib}");
            }
        }
    } else if os == "windows" {
        if let Some(ref sdk) = win_sdk {
            let win_lib = sdk.join("usr/lib/swift/windows/x86_64");
            if win_lib.is_dir() {
                let swiftrt = win_lib.join("swiftrt.obj");
                if swiftrt.is_file() {
                    println!("cargo::rustc-link-arg={}", swiftrt.display());
                }
                println!("cargo::rustc-link-search=native={}", win_lib.display());
                for lib in [
                    "swiftCore",
                    "swift_Concurrency",
                    "swiftSwiftOnoneSupport",
                    "swiftWinSDK",
                    "swiftCRT",
                    "swift_Builtin_float",
                    "swiftSynchronization",
                ] {
                    if win_lib.join(format!("{lib}.lib")).is_file() {
                        println!("cargo::rustc-link-lib=dylib={lib}");
                    }
                }
            }
        }
    }
    true
}

fn apple_target() -> (&'static str, String) {
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "aarch64".into());
    let swift_arch = match arch.as_str() {
        "aarch64" => "arm64",
        other => other,
    };
    let target = env::var("TARGET").unwrap_or_default();
    match os.as_str() {
        "ios" => {
            let sim =
                env::var("CARGO_CFG_TARGET_ABI").as_deref() == Ok("sim") || target.contains("-sim");
            if sim {
                (
                    "iphonesimulator",
                    format!("{swift_arch}-apple-ios16.0-simulator"),
                )
            } else {
                ("iphoneos", format!("{swift_arch}-apple-ios16.0"))
            }
        }
        _ => ("macosx", format!("{swift_arch}-apple-macos14.0")),
    }
}

fn xcrun_sdk_path(sdk: &str) -> PathBuf {
    let output = Command::new("xcrun")
        .args(["--sdk", sdk, "--show-sdk-path"])
        .output()
        .expect("xcrun --show-sdk-path");
    assert!(
        output.status.success(),
        "xcrun failed for {sdk}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
}

fn is_release() -> bool {
    matches!(env::var("OPT_LEVEL").as_deref(), Ok("2" | "3" | "s" | "z"))
        || env::var("PROFILE").as_deref() == Ok("release")
}

fn has_rustflag(needle: &str) -> bool {
    let encoded = env::var("CARGO_ENCODED_RUSTFLAGS").unwrap_or_default();
    let raw = env::var("RUSTFLAGS").unwrap_or_default();
    encoded.contains(needle) || raw.contains(needle)
}

fn detect_sanitizer() -> Option<&'static str> {
    if has_rustflag("sanitizer=address") {
        Some("address")
    } else if has_rustflag("sanitizer=thread") {
        Some("thread")
    } else {
        None
    }
}

fn apple_asan_version_symbol(archive: &Path) -> Option<String> {
    let output = Command::new("nm").args(["-u"]).arg(archive).output().ok()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .filter_map(|line| line.split_whitespace().last())
        .find(|sym| sym.starts_with("___asan_version_mismatch_check_apple_clang_"))
        .map(str::to_owned)
}

fn swiftc_apple(
    sdk: &Path,
    target: &str,
    module_cache: &Path,
    release: bool,
    sanitizer: Option<&str>,
) -> Command {
    let mut cmd = Command::new("xcrun");
    cmd.args([
        "swiftc",
        "-swift-version",
        "6",
        "-enable-upcoming-feature",
        "NonisolatedNonsendingByDefault",
        "-warnings-as-errors",
    ])
    .arg("-sdk")
    .arg(sdk)
    .args(["-target", target])
    .arg("-module-cache-path")
    .arg(module_cache);
    if release {
        cmd.args(["-O", "-whole-module-optimization"]);
    } else {
        cmd.args(["-Onone", "-gline-tables-only"]);
    }
    if let Some(san) = sanitizer {
        cmd.arg(format!("-sanitize={san}"));
    }
    cmd
}

fn run(mut cmd: Command, what: &str) {
    let output = cmd.output().unwrap_or_else(|e| panic!("{what}: {e}"));
    assert!(
        output.status.success(),
        "{what} failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}
