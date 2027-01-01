//! Open-source swift.org Swift 6.4.4 toolchain, Android SDK, and WebAssembly SDK discovery
//! for cross-compiling `app.swift` (and native Linux/Windows Swift builds) (LLP 1279 D6).

#[cfg(not(unix))]
use crate::run;
use crate::{cached, env_value, fingerprint};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Exact open-source Swift toolchain version required for non-Apple targets (LLP 1279 D6).
pub const REQUIRED_SWIFT_VERSION: &str = "6.4.4";

/// Official swift.org Android SDK artifact bundle URL and SHA-256 checksum.
pub const SWIFT_ANDROID_SDK_URL: &str = "https://download.swift.org/swift-6.4.4-release/android-sdk/swift-6.4.4-RELEASE/swift-6.4.4-RELEASE_android.artifactbundle.tar.gz";
pub const SWIFT_ANDROID_SDK_SHA256: &str =
    "02cbb6152920de71709c135d21e4b6797ee136825f834ed68396246f4a20f770";

/// Official swift.org WebAssembly SDK artifact bundle URL and SHA-256 checksum.
pub const SWIFT_WASM_SDK_URL: &str = "https://download.swift.org/swift-6.4.4-release/wasm-sdk/swift-6.4.4-RELEASE/swift-6.4.4-RELEASE_wasm.artifactbundle.tar.gz";
pub const SWIFT_WASM_SDK_SHA256: &str =
    "01e9c7af493f398d545050d5279901fff0fd9f3d0bd2fb345fd5ea862063a734";

/// Located open-source swift.org 6.4.4 toolchain binaries.
#[derive(Clone, Debug)]
pub struct SwiftOrgToolchain {
    pub root: PathBuf,
    pub swiftc: PathBuf,
    pub swift: PathBuf,
    pub autolink_extract: Option<PathBuf>,
}

/// Located Swift 6.4.4 Android SDK artifact bundle layout.
#[derive(Clone, Debug)]
pub struct SwiftAndroidSdk {
    /// Directory containing `swift-sdk.json` and `swift-resources/`.
    pub sdk_root: PathBuf,
    /// Parent directory of `*.artifactbundle` passed to `swift build --swift-sdks-path`.
    pub sdks_path: PathBuf,
    pub swift_resources: PathBuf,
}

/// Located Swift 6.4.4 WebAssembly SDK artifact bundle layout.
#[derive(Clone, Debug)]
pub struct SwiftWasmSdk {
    /// Directory containing `swift-sdk.json`, `WASI.sdk/`, and `swift.xctoolchain/`.
    pub sdk_root: PathBuf,
    /// Parent directory of `*.artifactbundle` passed to `swift build --swift-sdks-path`.
    pub sdks_path: PathBuf,
    pub wasi_sdk: PathBuf,
    pub swift_static_resources: PathBuf,
    pub clang_resource_dir: PathBuf,
    pub tools_dir: PathBuf,
}

fn env_or_os(env: &[(&str, &str)], key: &str) -> Option<String> {
    env_value(env, key)
        .map(str::to_owned)
        .or_else(|| std::env::var(key).ok())
        .filter(|s| !s.is_empty())
}

fn swift_exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

fn resolve_swiftc_candidate(path: &Path) -> Option<PathBuf> {
    let exe = swift_exe("swiftc");
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    for rel in [
        PathBuf::from("usr/bin").join(&exe),
        PathBuf::from("bin").join(&exe),
        PathBuf::from(&exe),
    ] {
        let cand = path.join(rel);
        if cand.is_file() {
            return Some(cand);
        }
    }
    // Windows MSI/layout root (e.g. `<root>/Toolchains/<ver>+Asserts/usr/bin/swiftc.exe`
    // or `<root>/Program Files/Swift/Toolchains/...` or `<root>/Library/Developer/Toolchains/...`).
    for sub in [
        "Toolchains",
        "Program Files/Swift/Toolchains",
        "LocalApp/Programs/Swift/Toolchains",
        "Library/Developer/Toolchains",
    ] {
        let tc_dir = path.join(sub);
        if let Ok(entries) = fs::read_dir(&tc_dir) {
            let mut dirs: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            dirs.sort();
            for dir in dirs {
                let cand = dir.join("usr/bin").join(&exe);
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }
    None
}

fn swiftc_version_line(swiftc: &Path) -> Option<String> {
    let out = Command::new(swiftc).arg("--version").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .find(|l| l.contains("Swift version "))
        .or_else(|| text.lines().next())
        .map(|s| s.trim().to_owned())
}

fn parse_swift_version(line: &str) -> Option<String> {
    let after = line.split("Swift version ").nth(1)?;
    let ver = after.split_whitespace().next()?;
    Some(
        ver.trim_end_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.')
            .to_owned(),
    )
}

/// The toolchain's other tools are beside the compiler, so a bare name is not enough.
pub(crate) fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|folder| folder.join(name))
        .find(|file| file.is_file())
}

/// Finds the open-source swift.org 6.4.4 toolchain. When `require_cross` is true (Android or
/// WebAssembly cross-compilation on macOS), refuses Xcode's Apple `swiftc` because it lacks
/// `swift-autolink-extract` and rejects open-source `.swiftmodule` files.
pub fn find_swift_org_toolchain(
    env: &[(&str, &str)],
    require_cross: bool,
) -> Result<SwiftOrgToolchain, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(tc) = env_or_os(env, "EXACT_SWIFT_TOOLCHAIN") {
        let p = PathBuf::from(&tc);
        if let Some(c) = resolve_swiftc_candidate(&p) {
            candidates.push(c);
        } else {
            return Err(format!(
                "EXACT_SWIFT_TOOLCHAIN ({tc}) does not contain usr/bin/swiftc; install Swift {REQUIRED_SWIFT_VERSION} from https://www.swift.org/download/ (or `swiftly install {REQUIRED_SWIFT_VERSION}`) and point EXACT_SWIFT_TOOLCHAIN to the toolchain directory."
            ));
        }
    } else if let Some(bin) = env_or_os(env, "EXACT_SWIFT") {
        let named = PathBuf::from(&bin);
        let found = if named.components().count() == 1 {
            on_path(&bin)
        } else {
            None
        };
        candidates.push(found.unwrap_or(named));
    } else {
        if let Ok(home) = std::env::var("HOME") {
            let h = PathBuf::from(home);
            candidates.push(h.join(format!(
                ".swiftly/toolchains/{REQUIRED_SWIFT_VERSION}/usr/bin/swiftc"
            )));
            candidates.push(h.join(format!(
                ".local/share/swiftly/toolchains/{REQUIRED_SWIFT_VERSION}/usr/bin/swiftc"
            )));
            candidates.push(h.join(format!(
                "Library/Developer/Toolchains/swift-{REQUIRED_SWIFT_VERSION}-RELEASE.xctoolchain/usr/bin/swiftc"
            )));
        }
        if cfg!(target_os = "macos") {
            candidates.push(PathBuf::from(format!(
                "/Library/Developer/Toolchains/swift-{REQUIRED_SWIFT_VERSION}-RELEASE.xctoolchain/usr/bin/swiftc"
            )));
        }
        if cfg!(windows) {
            if let Ok(local) = std::env::var("LOCALAPPDATA") {
                let l = PathBuf::from(local);
                candidates.push(l.join(format!(
                    "Programs/Swift/Toolchains/{REQUIRED_SWIFT_VERSION}+Asserts/usr/bin/swiftc.exe"
                )));
            }
            candidates.push(PathBuf::from(format!(
                "C:\\Library\\Developer\\Toolchains\\swift-{REQUIRED_SWIFT_VERSION}-RELEASE.xctoolchain\\usr\\bin\\swiftc.exe"
            )));
            candidates.extend(on_path("swiftc.exe"));
        } else if !require_cross {
            candidates.extend(on_path("swiftc"));
            candidates.push(PathBuf::from("/usr/bin/swiftc"));
            candidates.push(PathBuf::from("/usr/local/bin/swiftc"));
        }
    }

    let mut found_wrong: Option<(String, PathBuf)> = None;
    let mut found_apple_xcode: Option<PathBuf> = None;

    for cand in candidates {
        if !cand.is_file() {
            continue;
        }
        let Some(line) = swiftc_version_line(&cand) else {
            continue;
        };
        let ver = parse_swift_version(&line).unwrap_or_else(|| line.clone());
        if ver != REQUIRED_SWIFT_VERSION {
            if found_wrong.is_none() {
                found_wrong = Some((ver, cand));
            }
            continue;
        }
        let bin_dir = cand
            .canonicalize()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .or_else(|| cand.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        let autolink = bin_dir.join(swift_exe("swift-autolink-extract"));
        let is_apple_xcode = line.contains("swiftlang-") && !autolink.is_file();
        if require_cross && is_apple_xcode {
            if found_apple_xcode.is_none() {
                found_apple_xcode = Some(cand);
            }
            continue;
        }
        let swift = bin_dir.join(swift_exe("swift"));
        let root = bin_dir
            .parent()
            .and_then(Path::parent)
            .unwrap_or(&bin_dir)
            .to_path_buf();
        return Ok(SwiftOrgToolchain {
            root,
            swiftc: cand,
            swift,
            autolink_extract: autolink.is_file().then_some(autolink),
        });
    }

    if let Some((found, path)) = found_wrong {
        return Err(format!(
            "Exact requires the open-source Swift {REQUIRED_SWIFT_VERSION} toolchain for non-Apple targets, found Swift {found} at {}; install Swift {REQUIRED_SWIFT_VERSION} via `swiftly install {REQUIRED_SWIFT_VERSION}` or from https://www.swift.org/download/ (or set EXACT_SWIFT_TOOLCHAIN).",
            path.display()
        ));
    }
    if let Some(path) = found_apple_xcode {
        return Err(format!(
            "Cross-compiling app.swift requires the open-source swift.org Swift {REQUIRED_SWIFT_VERSION} toolchain (found Xcode's Apple swiftc at {}, which cannot use swift.org Android or WebAssembly SDKs); install Swift {REQUIRED_SWIFT_VERSION} via `swiftly install {REQUIRED_SWIFT_VERSION}` or from https://www.swift.org/download/ and set EXACT_SWIFT_TOOLCHAIN.",
            path.display()
        ));
    }
    Err(format!(
        "Compiling app.swift for this target requires the open-source Swift {REQUIRED_SWIFT_VERSION} toolchain; install it via `swiftly install {REQUIRED_SWIFT_VERSION}` or from https://www.swift.org/download/ (or set EXACT_SWIFT_TOOLCHAIN)."
    ))
}

fn resolve_android_sdk_dir(base: &Path) -> Option<(PathBuf, PathBuf)> {
    // 1. Direct `swift-android` dir containing `swift-sdk.json`.
    if base
        .join("swift-resources/usr/lib/swift_static-aarch64/android/libswiftCore.a")
        .is_file()
    {
        let sdks_path = base
            .parent()
            .and_then(Path::parent)
            .unwrap_or(base)
            .to_path_buf();
        return Some((base.to_path_buf(), sdks_path));
    }
    // 2. `.artifactbundle` directory containing `swift-android/`.
    let nested = base.join("swift-android");
    if nested
        .join("swift-resources/usr/lib/swift_static-aarch64/android/libswiftCore.a")
        .is_file()
    {
        let sdks_path = base.parent().unwrap_or(base).to_path_buf();
        return Some((nested, sdks_path));
    }
    // 3. Parent directory containing `swift-6.4.4-RELEASE_android.artifactbundle/swift-android/`.
    let bundle = base.join(format!(
        "swift-{REQUIRED_SWIFT_VERSION}-RELEASE_android.artifactbundle/swift-android"
    ));
    if bundle
        .join("swift-resources/usr/lib/swift_static-aarch64/android/libswiftCore.a")
        .is_file()
    {
        return Some((bundle, base.to_path_buf()));
    }
    None
}

/// Finds the official Swift 6.4.4 Android SDK artifact bundle.
pub fn find_swift_android_sdk(env: &[(&str, &str)]) -> Result<SwiftAndroidSdk, String> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(p) = env_or_os(env, "EXACT_SWIFT_ANDROID_SDK") {
        roots.push(PathBuf::from(p));
    } else {
        if let Ok(home) = std::env::var("HOME") {
            let h = PathBuf::from(home);
            roots.push(h.join("Library/org.swift.swiftpm/swift-sdks"));
            roots.push(h.join(".swiftpm/swift-sdks"));
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            roots.push(PathBuf::from(local).join("swiftpm/swift-sdks"));
        }
    }
    for root in roots {
        if let Some((sdk_root, sdks_path)) = resolve_android_sdk_dir(&root) {
            let swift_resources = sdk_root.join("swift-resources");
            return Ok(SwiftAndroidSdk {
                sdk_root,
                sdks_path,
                swift_resources,
            });
        }
    }
    Err(format!(
        "Compiling app.swift for Android requires the official Swift {REQUIRED_SWIFT_VERSION} Android SDK; install it with `swift sdk install {SWIFT_ANDROID_SDK_URL} --checksum {SWIFT_ANDROID_SDK_SHA256}` (or unpack it and set EXACT_SWIFT_ANDROID_SDK)."
    ))
}

fn resolve_wasm_sdk_dir(base: &Path) -> Option<(PathBuf, PathBuf)> {
    let check = |dir: &Path| {
        dir.join("WASI.sdk").is_dir()
            && dir
                .join("swift.xctoolchain/usr/lib/swift_static/wasi/libswiftCore.a")
                .is_file()
    };
    if check(base) {
        let sdks_path = base
            .parent()
            .and_then(Path::parent)
            .and_then(Path::parent)
            .unwrap_or(base)
            .to_path_buf();
        return Some((base.to_path_buf(), sdks_path));
    }
    let from_bundle = base.join(format!(
        "swift-{REQUIRED_SWIFT_VERSION}-RELEASE_wasm/wasm32-unknown-wasip1"
    ));
    if check(&from_bundle) {
        let sdks_path = base.parent().unwrap_or(base).to_path_buf();
        return Some((from_bundle, sdks_path));
    }
    let from_parent = base.join(format!(
        "swift-{REQUIRED_SWIFT_VERSION}-RELEASE_wasm.artifactbundle/swift-{REQUIRED_SWIFT_VERSION}-RELEASE_wasm/wasm32-unknown-wasip1"
    ));
    if check(&from_parent) {
        return Some((from_parent, base.to_path_buf()));
    }
    None
}

/// Finds the official Swift 6.4.4 WebAssembly SDK artifact bundle.
pub fn find_swift_wasm_sdk(env: &[(&str, &str)]) -> Result<SwiftWasmSdk, String> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(p) = env_or_os(env, "EXACT_SWIFT_WASM_SDK") {
        roots.push(PathBuf::from(p));
    } else {
        if let Ok(home) = std::env::var("HOME") {
            let h = PathBuf::from(home);
            roots.push(h.join("Library/org.swift.swiftpm/swift-sdks"));
            roots.push(h.join(".swiftpm/swift-sdks"));
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            roots.push(PathBuf::from(local).join("swiftpm/swift-sdks"));
        }
    }
    for root in roots {
        if let Some((sdk_root, sdks_path)) = resolve_wasm_sdk_dir(&root) {
            let wasi_sdk = sdk_root.join("WASI.sdk");
            let swift_static_resources = sdk_root.join("swift.xctoolchain/usr/lib/swift_static");
            let clang_resource_dir = sdk_root.join("swift.xctoolchain/usr/lib/clang");
            let tools_dir = sdk_root.join("swift.xctoolchain/usr/bin");
            return Ok(SwiftWasmSdk {
                sdk_root,
                sdks_path,
                wasi_sdk,
                swift_static_resources,
                clang_resource_dir,
                tools_dir,
            });
        }
    }
    Err(format!(
        "Compiling app.swift for the web requires the official Swift {REQUIRED_SWIFT_VERSION} WebAssembly SDK; install it with `swift sdk install {SWIFT_WASM_SDK_URL} --checksum {SWIFT_WASM_SDK_SHA256}` (or unpack it and set EXACT_SWIFT_WASM_SDK)."
    ))
}

/// Verifies that both the swift.org 6.4.4 toolchain and Swift 6.4.4 Android SDK are installed.
pub fn check_swift_android_tools() -> Result<(), String> {
    let _ = find_swift_org_toolchain(&[], true)?;
    let _ = find_swift_android_sdk(&[])?;
    Ok(())
}

/// Verifies that both the swift.org 6.4.4 toolchain and Swift 6.4.4 WebAssembly SDK are installed.
pub fn check_swift_wasm_tools() -> Result<(), String> {
    let _ = find_swift_org_toolchain(&[], true)?;
    let _ = find_swift_wasm_sdk(&[])?;
    Ok(())
}

/// Locates `Windows.sdk` for Swift 6.4.4 on Windows from `SDKROOT`, `EXACT_SWIFT_TOOLCHAIN`, or
/// ancestors of `toolchain.root`.
pub(crate) fn find_windows_swift_sdk(
    toolchain: &SwiftOrgToolchain,
    env: &[(&str, &str)],
) -> Result<PathBuf, String> {
    let is_win_sdk = |p: &Path| {
        p.join("usr/lib/swift/windows/x86_64/swiftCore.lib")
            .is_file()
            || p.join("usr/lib/swift/windows/aarch64/swiftCore.lib")
                .is_file()
            || p.join("SDKSettings.json").is_file()
    };
    if let Some(sdkroot) = env_or_os(env, "SDKROOT") {
        let p = PathBuf::from(&sdkroot);
        if is_win_sdk(&p) {
            return Ok(p);
        }
    }
    let mut bases = Vec::new();
    if let Some(tc) = env_or_os(env, "EXACT_SWIFT_TOOLCHAIN") {
        bases.push(PathBuf::from(tc));
    }
    for anc in toolchain.root.ancestors().take(5) {
        bases.push(anc.to_path_buf());
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        bases.push(PathBuf::from(local).join("Programs/Swift"));
    }
    for base in bases {
        for rel in [
            "Platforms/Windows.platform/Developer/SDKs/Windows.sdk",
            "Program Files/Swift/Platforms/Windows.platform/Developer/SDKs/Windows.sdk",
            "LocalApp/Programs/Swift/Platforms/Windows.platform/Developer/SDKs/Windows.sdk",
            "Library/Developer/Platforms/Windows.platform/Developer/SDKs/Windows.sdk",
        ] {
            let cand = base.join(rel);
            if is_win_sdk(&cand) {
                return Ok(cand);
            }
        }
        // Check versioned Platforms/<ver>/Windows.platform/...
        for plat_root in [
            base.join("Platforms"),
            base.join("Program Files/Swift/Platforms"),
            base.join("LocalApp/Programs/Swift/Platforms"),
        ] {
            if let Ok(entries) = fs::read_dir(&plat_root) {
                for e in entries.flatten() {
                    let cand = e.path().join("Windows.platform/Developer/SDKs/Windows.sdk");
                    if is_win_sdk(&cand) {
                        return Ok(cand);
                    }
                }
            }
        }
    }
    Err(format!(
        "Compiling app.swift on Windows requires the Swift {REQUIRED_SWIFT_VERSION} Windows SDK (Windows.sdk); set SDKROOT or point EXACT_SWIFT_TOOLCHAIN to the unpacked Swift {REQUIRED_SWIFT_VERSION} directory."
    ))
}

/// Locates runtime DLL directories (`swiftCore.dll`, `swift_Concurrency.dll`, `icudt*.dll`, etc.)
/// for Swift 6.4.4 on Windows.
pub(crate) fn find_windows_swift_runtime_bins(
    toolchain: &SwiftOrgToolchain,
    env: &[(&str, &str)],
) -> Vec<PathBuf> {
    let mut bases = Vec::new();
    if let Some(tc) = env_or_os(env, "EXACT_SWIFT_TOOLCHAIN") {
        bases.push(PathBuf::from(tc));
    }
    for anc in toolchain.root.ancestors().take(5) {
        bases.push(anc.to_path_buf());
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        bases.push(PathBuf::from(local).join("Programs/Swift"));
    }
    let mut dirs = Vec::new();
    let mut push_if = |p: PathBuf| {
        if p.is_dir() && !dirs.contains(&p) {
            dirs.push(p);
        }
    };
    for base in bases {
        for rt_root in [
            base.join("Runtimes"),
            base.join("Program Files/Swift/Runtimes"),
            base.join("LocalApp/Programs/Swift/Runtimes"),
            base.join("Library/Developer/Runtimes"),
        ] {
            if let Ok(entries) = fs::read_dir(&rt_root) {
                let mut versions: Vec<PathBuf> = entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .collect();
                versions.sort();
                for v in versions {
                    push_if(v.join("usr/bin"));
                    push_if(v.join("usr/bin64"));
                }
            }
        }
        if base.join("swiftCore.dll").is_file() {
            push_if(base.clone());
        }
        push_if(base.join("usr/bin"));
        push_if(base.join("Program Files/Swift/usr/bin"));
        push_if(base.join("LocalApp/Programs/Swift/usr/bin"));
    }
    if let Some(bin) = toolchain.swiftc.parent() {
        push_if(bin.to_path_buf());
    }
    dirs
}

/// Finds the Android NDK root (version >= 27) from compiler env, `ANDROID_NDK_HOME`, or
/// `ANDROID_HOME/ndk/*`.
pub(crate) fn find_android_ndk(env: &[(&str, &str)]) -> Result<PathBuf, String> {
    for key in [
        "CC_aarch64_linux_android",
        "CC_armv7_linux_androideabi",
        "ANDROID_NDK_HOME",
        "ANDROID_NDK_ROOT",
    ] {
        if let Some(val) = env_or_os(env, key) {
            let p = PathBuf::from(val);
            for anc in p.ancestors() {
                if anc.join("toolchains/llvm/prebuilt").is_dir() {
                    return Ok(anc.to_path_buf());
                }
            }
        }
    }
    let mut sdk_roots = Vec::new();
    for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(v) = env_or_os(env, var) {
            sdk_roots.push(PathBuf::from(v));
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let h = PathBuf::from(home);
        sdk_roots.push(h.join("Library/Android/sdk"));
        sdk_roots.push(h.join("Android/Sdk"));
    }
    for sdk in sdk_roots {
        let ndk_dir = sdk.join("ndk");
        if !ndk_dir.is_dir() {
            continue;
        }
        let mut versions: Vec<(Vec<u32>, PathBuf)> = fs::read_dir(&ndk_dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                if !p.join("toolchains/llvm/prebuilt").is_dir() {
                    return None;
                }
                let key: Vec<u32> = e
                    .file_name()
                    .to_string_lossy()
                    .split(|c: char| !c.is_ascii_digit())
                    .filter_map(|s| s.parse().ok())
                    .collect();
                if key.first().copied().unwrap_or(0) >= 27 {
                    Some((key, p))
                } else {
                    None
                }
            })
            .collect();
        versions.sort_by(|a, b| a.0.cmp(&b.0));
        if let Some((_, best)) = versions.pop() {
            return Ok(best);
        }
    }
    Err(
        "Compiling app.swift for Android requires Android NDK 27 or later; install an NDK under ANDROID_HOME/ndk or set ANDROID_NDK_HOME."
            .into(),
    )
}

/// Ensures `ndk-sysroot` exists for the Swift Android SDK (reusing the SDK's own `ndk-sysroot`
/// when `setup-android-sdk.sh` has been run, or creating a cached mirror under `work` without
/// mutating a read-only SDK directory).
pub(crate) fn ensure_android_ndk_sysroot(
    sdk: &SwiftAndroidSdk,
    work: &Path,
    env: &[(&str, &str)],
) -> Result<(PathBuf, Option<PathBuf>), String> {
    let sdk_sysroot = sdk.sdk_root.join("ndk-sysroot");
    let sdk_clang_link = sdk.swift_resources.join("usr/lib/swift/clang");
    if sdk_sysroot.join("usr/include").is_dir() && sdk_clang_link.exists() {
        return Ok((sdk_sysroot, None));
    }
    let ndk = find_android_ndk(env)?;
    let prebuilt_dir = ndk.join("toolchains/llvm/prebuilt");
    let host_prebuilt = fs::read_dir(&prebuilt_dir)
        .map_err(|e| format!("{}: {e}", prebuilt_dir.display()))?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.join("sysroot/usr/include").is_dir())
        .ok_or_else(|| {
            format!(
                "Android NDK sysroot missing under {}",
                prebuilt_dir.display()
            )
        })?;
    let clang_res = fs::read_dir(host_prebuilt.join("lib/clang"))
        .ok()
        .and_then(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .find(|p| p.join("include").is_dir())
        });
    let made = work.join("swift-android-sysroot");
    let stamp = fingerprint(
        &[&host_prebuilt.to_string_lossy()],
        &[&host_prebuilt.join("sysroot/usr/lib")],
        &[],
    )?;
    cached(
        &work.join("swift-android-sysroot.stamp"),
        &stamp,
        made.is_dir(),
        || {
            let mirror = &made;
            let _ = fs::remove_dir_all(mirror);
            let usr_lib = mirror.join("usr/lib");
            fs::create_dir_all(&usr_lib).map_err(|e| format!("{}: {e}", usr_lib.display()))?;
            symlink_or_copy(
                &host_prebuilt.join("sysroot/usr/include"),
                &mirror.join("usr/include"),
            )?;
            let src_lib = host_prebuilt.join("sysroot/usr/lib");
            if let Ok(entries) = fs::read_dir(&src_lib) {
                for entry in entries.flatten() {
                    let dst = usr_lib.join(entry.file_name());
                    symlink_or_copy(&entry.path(), &dst)?;
                }
            }
            Ok(())
        },
    )?;
    Ok((made, clang_res))
}

fn symlink_or_copy(src: &Path, dst: &Path) -> Result<(), String> {
    if dst.exists() || dst.is_symlink() {
        return Ok(());
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(src, dst)
            .map_err(|e| format!("symlink {} -> {}: {e}", dst.display(), src.display()))
    }
    #[cfg(not(unix))]
    {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "mklink", "/J"]).arg(dst).arg(src);
        run(cmd, "link Android NDK sysroot")
    }
}

/// Maps a Rust Android target triple + API level to `(swift_arch, swift_triple, static_resource_subdir)`.
pub(crate) fn swift_android_triple(
    target: &str,
    env: &[(&str, &str)],
) -> Result<(&'static str, String, &'static str), String> {
    let api_level = extract_android_api_level(target, env).unwrap_or(29);
    match target {
        "aarch64-linux-android" => Ok((
            "aarch64",
            format!("aarch64-unknown-linux-android{api_level}"),
            "swift_static-aarch64",
        )),
        "armv7-linux-androideabi" => Ok((
            "armv7",
            format!("armv7-unknown-linux-android{api_level}"),
            "swift_static-armv7",
        )),
        "x86_64-linux-android" => Ok((
            "x86_64",
            format!("x86_64-unknown-linux-android{api_level}"),
            "swift_static-x86_64",
        )),
        other => Err(format!(
            "app.swift does not support Android target `{other}`."
        )),
    }
}

fn extract_android_api_level(target: &str, env: &[(&str, &str)]) -> Option<u32> {
    if let Some(v) = env_or_os(env, "ANDROID_API_LEVEL") {
        if let Ok(n) = v.parse::<u32>() {
            return Some(n.max(23));
        }
    }
    let lower = target.replace('-', "_");
    let cc = env_or_os(env, &format!("CC_{lower}"))?;
    let name = Path::new(&cc).file_name()?.to_str()?;
    let digits: String = name
        .split("android")
        .nth(1)?
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<u32>().ok().map(|n| n.max(23))
}
