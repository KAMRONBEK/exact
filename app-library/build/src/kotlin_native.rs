//! Kotlin/Native compilation, caching, `cinterop`, and warm dev worker for `app.kt` on macOS,
//! iOS, Linux, and Windows (LLP 1279 D1, D2, D6).
//!
//! Uses prebuilt Kotlin/Native stdlib static caches (`klib/cache/<target>-gSTATIC-system`),
//! cached `exact-app-native.klib` / `exact-types-native.klib` / `exact-packages-native.klib` /
//! `cinterop` static caches, incremental compilation (`-Xenable-incremental-compilation`), and an
//! optional session-owned warm JVM worker (`KotlinNativeDevCompiler`, P12) running `K2Native`
//! in-process for repeated edits.

use crate::{
    apple_target, apple_triple, cached, codegen_kotlin, codegen_kotlin_native, collect_ext,
    env_value, fingerprint, kotlin, kotlin_maven, lock_work, run, write_changed, write_depfile,
    Built, ContractPlans, CrateType, Language, Package,
};
use std::{
    collections::BTreeSet,
    env, fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

pub const REQUIRED_KOTLIN_NATIVE_VERSION: &str = "2.5.0";

const KN_MAC_ARCHIVE: &str = "kotlin-native-prebuilt-macos-aarch64-2.5.0.tar.gz";
const KN_MAC_SHA256: &str = "70c5e9fd067b3f687ab9f176842b353972cbd675945cf2ed4a1f298c21112d19";
const KN_LINUX_X64_ARCHIVE: &str = "kotlin-native-prebuilt-linux-x86_64-2.5.0.tar.gz";
const KN_LINUX_X64_SHA256: &str =
    "1f45603592211f0bd5c23d31f9846625de4bc16a68c7c50011e2e1a82782c253";
const KN_WIN_X64_ARCHIVE: &str = "kotlin-native-prebuilt-windows-x86_64-2.5.0.zip";
const KN_WIN_X64_SHA256: &str = "d1634541e7ec7f11db597f89c63f5cd7ef06a530626a58c41536bc18a2dfc7af";

// A person compares the download with these. A SHA-256 has 64 hexadecimal digits.
const _: () = {
    assert!(KN_MAC_SHA256.len() == 64);
    assert!(KN_LINUX_X64_SHA256.len() == 64);
    assert!(KN_WIN_X64_SHA256.len() == 64);
};

pub(crate) struct KotlinNativeTools {
    pub(crate) home: PathBuf,
    pub(crate) konanc: PathBuf,
    pub(crate) cinterop: PathBuf,
    pub(crate) compiler_jar: PathBuf,
    pub(crate) konan_data_dir: PathBuf,
    pub(crate) java_home: PathBuf,
    pub(crate) java: PathBuf,
    pub(crate) javac: PathBuf,
}

impl KotlinNativeTools {
    pub(crate) fn prebuilt_cache_dir(&self, kn_target: &str, release: bool) -> Option<PathBuf> {
        let flavor = if release {
            format!("{kn_target}-optSTATIC-system")
        } else {
            format!("{kn_target}-gSTATIC-system")
        };
        let p = self.home.join("klib/cache").join(flavor);
        p.is_dir().then_some(p)
    }

    pub(crate) fn configure_cmd(&self, cmd: &mut Command) {
        cmd.env("JAVA_HOME", &self.java_home)
            .env("KONAN_DATA_DIR", &self.konan_data_dir);
    }
}

fn kn_install_help() -> String {
    if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        return format!(
            "JetBrains publishes Kotlin/Native {REQUIRED_KOTLIN_NATIVE_VERSION} host toolchains \
             for macOS arm64 ({KN_MAC_ARCHIVE}, SHA-256 {KN_MAC_SHA256}), Linux x86_64 \
             ({KN_LINUX_X64_ARCHIVE}, SHA-256 {KN_LINUX_X64_SHA256}), and Windows x86_64 \
             ({KN_WIN_X64_ARCHIVE}, SHA-256 {KN_WIN_X64_SHA256}), not Linux aarch64. \
             Cross-compile `linux_arm64` from macOS or Linux x86_64, or run hostless `exact test` \
             with EXACT_JAVA_HOME and EXACT_KOTLIN_HOME."
        );
    }
    let (archive, sha, host) = if cfg!(windows) {
        (KN_WIN_X64_ARCHIVE, KN_WIN_X64_SHA256, "Windows x86_64")
    } else if cfg!(target_os = "linux") {
        (KN_LINUX_X64_ARCHIVE, KN_LINUX_X64_SHA256, "Linux x86_64")
    } else {
        (KN_MAC_ARCHIVE, KN_MAC_SHA256, "macOS arm64")
    };
    format!(
        "Install Kotlin/Native {REQUIRED_KOTLIN_NATIVE_VERSION} from \
         https://github.com/JetBrains/kotlin/releases/tag/v{REQUIRED_KOTLIN_NATIVE_VERSION} \
         ({archive}, SHA-256 {sha} on {host}), unpack it, \
         and set EXACT_KOTLIN_NATIVE_HOME to the unpacked directory."
    )
}

fn find_java_home_for_kn(env_pairs: &[(&str, &str)]) -> Result<PathBuf, String> {
    for var in ["EXACT_JAVA_HOME", "JAVA_HOME"] {
        if let Some(v) = env_value(env_pairs, var)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os(var)
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from)
            })
        {
            let ext = if cfg!(windows) { ".exe" } else { "" };
            if v.join(format!("bin/java{ext}")).is_file() {
                return Ok(v);
            }
        }
    }
    Err(
        "Building app.kt with Kotlin/Native requires Java (JDK 17+); install a JDK and set \
         EXACT_JAVA_HOME (or JAVA_HOME) to its home directory."
            .to_owned(),
    )
}

fn check_kn_version(home: &Path) -> Result<(), String> {
    let props = home.join("konan/konan.properties");
    let text = fs::read_to_string(&props).map_err(|_| {
        format!(
            "EXACT_KOTLIN_NATIVE_HOME ({}) is missing konan/konan.properties. {}",
            home.display(),
            kn_install_help()
        )
    })?;
    let version = text.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "compilerVersion").then(|| value.trim())
    });
    if version != Some(REQUIRED_KOTLIN_NATIVE_VERSION) {
        return Err(format!(
            "EXACT_KOTLIN_NATIVE_HOME ({}) is not Kotlin/Native {REQUIRED_KOTLIN_NATIVE_VERSION}. {}",
            home.display(),
            kn_install_help()
        ));
    }
    Ok(())
}

/// Locates Kotlin/Native 2.5.0 without downloading anything, returning an actionable install
/// sentence naming the exact version and checksum when absent.
pub(crate) fn find_kotlin_native_tools(
    env_pairs: &[(&str, &str)],
) -> Result<KotlinNativeTools, String> {
    let raw = env_value(env_pairs, "EXACT_KOTLIN_NATIVE_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("EXACT_KOTLIN_NATIVE_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .ok_or_else(|| {
            format!(
                "Building app.kt for native hosts requires Kotlin/Native {REQUIRED_KOTLIN_NATIVE_VERSION}. {}",
                kn_install_help()
            )
        })?;
    let home = raw.canonicalize().unwrap_or(raw);
    let ext = if cfg!(windows) { ".bat" } else { "" };
    let konanc = home.join(format!("bin/konanc{ext}"));
    let cinterop = home.join(format!("bin/cinterop{ext}"));
    let compiler_jar = home.join("konan/lib/kotlin-native-compiler-embeddable.jar");
    let stdlib_klib = home.join("klib/common/stdlib");
    if !konanc.is_file() || !cinterop.is_file() || !compiler_jar.is_file() || !stdlib_klib.exists()
    {
        return Err(format!(
            "EXACT_KOTLIN_NATIVE_HOME ({}) is missing bin/konanc, bin/cinterop, or klib/common/stdlib. {}",
            home.display(),
            kn_install_help()
        ));
    }
    check_kn_version(&home)?;

    let java_home = find_java_home_for_kn(env_pairs)?;
    let jext = if cfg!(windows) { ".exe" } else { "" };
    let java = java_home.join(format!("bin/java{jext}"));
    let javac = java_home.join(format!("bin/javac{jext}"));

    let konan_data_dir = env_value(env_pairs, "KONAN_DATA_DIR")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("KONAN_DATA_DIR")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .or_else(|| {
            let user = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
            Some(PathBuf::from(user).join(".konan"))
        })
        .ok_or("Set KONAN_DATA_DIR to the folder for Kotlin/Native's dependencies.")?;

    Ok(KotlinNativeTools {
        home,
        konanc,
        cinterop,
        compiler_jar,
        konan_data_dir,
        java_home,
        java,
        javac,
    })
}

pub fn check_kotlin_native_tools(env_pairs: &[(&str, &str)]) -> Result<(), String> {
    find_kotlin_native_tools(env_pairs).map(|_| ())
}

/// Maps a Rust target triple to the corresponding Kotlin/Native `-target` name.
pub(crate) fn kn_target_for(rust_target: &str) -> Result<&'static str, String> {
    match rust_target {
        "aarch64-apple-darwin" => Ok("macos_arm64"),
        "aarch64-apple-ios" => Ok("ios_arm64"),
        "aarch64-apple-ios-sim" => Ok("ios_simulator_arm64"),
        "x86_64-apple-ios" => Ok("ios_x64"),
        "aarch64-apple-watchos" => Ok("watchos_device_arm64"),
        "aarch64-apple-watchos-sim" => Ok("watchos_simulator_arm64"),
        "aarch64-unknown-linux-gnu" => Ok("linux_arm64"),
        "x86_64-unknown-linux-gnu" => Ok("linux_x64"),
        "x86_64-pc-windows-msvc" | "x86_64-pc-windows-gnu" => Ok("mingw_x64"),
        other => Err(format!(
            "Kotlin/Native {REQUIRED_KOTLIN_NATIVE_VERSION} has no configured target for `{other}`."
        )),
    }
}

/// True when `target` and `crate_type` should compile `app.kt` with Kotlin/Native instead of JVM
/// or Kotlin/Wasm.
pub(crate) fn uses_kotlin_native(target: &str, crate_type: CrateType) -> bool {
    if target.starts_with("wasm32") || target.contains("android") {
        return false;
    }
    if target.contains("-apple-ios")
        || target.contains("-apple-watchos")
        || target.contains("-windows-")
    {
        return true;
    }
    if target.contains("-apple-darwin") || target.contains("-linux-") {
        return crate_type == CrateType::StaticLib;
    }
    false
}

fn ensure_static_cache_for_klib(
    tools: &KotlinNativeTools,
    kn_target: &str,
    klib: &Path,
    klib_stamp: &str,
    dep_klibs: &[PathBuf],
    dep_cache_dirs: &[PathBuf],
    cache_out: &Path,
    label: &str,
) -> Result<Option<PathBuf>, String> {
    let Some(stdlib_cache) = tools.prebuilt_cache_dir(kn_target, false) else {
        return Ok(None);
    };
    fs::create_dir_all(cache_out).map_err(|e| format!("{}: {e}", cache_out.display()))?;
    let stamp = fingerprint(
        &["kn-static-cache-v1", kn_target, klib_stamp],
        &[&tools.compiler_jar, klib],
        &[],
    )?;
    let has_cache = fs::read_dir(cache_out)
        .ok()
        .is_some_and(|mut it| it.next().is_some());
    cached(&cache_out.join("cache.stamp"), &stamp, has_cache, || {
        let _ = fs::remove_dir_all(cache_out);
        fs::create_dir_all(cache_out).map_err(|e| format!("{}: {e}", cache_out.display()))?;
        let mut cmd = Command::new(&tools.konanc);
        tools.configure_cmd(&mut cmd);
        cmd.args(["-target", kn_target, "-g", "-p", "static_cache"])
            .arg(format!("-Xcache-directory={}", stdlib_cache.display()));
        for dir in dep_cache_dirs {
            cmd.arg(format!("-Xcache-directory={}", dir.display()));
        }
        for dep in dep_klibs {
            cmd.arg("-l").arg(dep);
        }
        cmd.arg(format!("-Xadd-cache={}", klib.display()))
            .arg(format!("-Xcache-directory={}", cache_out.display()));
        run(cmd, label)
    })?;
    Ok(Some(cache_out.to_path_buf()))
}

pub(crate) fn ensure_exact_app_native_klib(
    root: &Path,
    work: &Path,
    tools: &KotlinNativeTools,
    kn_target: &str,
    build_cache: bool,
) -> Result<(PathBuf, Option<PathBuf>, String), String> {
    let sdk_root = crate::c::msvc_path(&work.join("kotlin-native-sdk").join(kn_target));
    fs::create_dir_all(&sdk_root).map_err(|e| format!("{}: {e}", sdk_root.display()))?;
    let klib = sdk_root.join("exact-app.klib");

    let kotlin_root = crate::c::msvc_path(&root.join("app-library/kotlin"));
    let mut sources: Vec<PathBuf> = collect_ext(&kotlin_root.join("src/common"), "kt")?
        .into_iter()
        .map(|p| crate::c::msvc_path(&p))
        .collect();
    sources.push(kotlin_root.join("src/native/Platform.kt"));
    if kn_target.starts_with("ios_") {
        sources.push(kotlin_root.join("src/native/HandlesIos.kt"));
    } else if kn_target.starts_with("watchos_") {
        sources.push(kotlin_root.join("src/native/HandlesWatchos.kt"));
    } else if kn_target.starts_with("macos_") {
        sources.push(kotlin_root.join("src/native/HandlesMacos.kt"));
    } else if kn_target.starts_with("linux_") {
        sources.push(kotlin_root.join("src/native/HandlesLinux.kt"));
    } else if kn_target.starts_with("mingw_") {
        sources.push(kotlin_root.join("src/native/HandlesWindows.kt"));
    }

    let stamp = fingerprint(
        &["kn-sdk-v1", kn_target],
        &[&tools.konanc, &tools.compiler_jar],
        &sources,
    )?;
    cached(&sdk_root.join("sdk.stamp"), &stamp, klib.is_file(), || {
        let mut cmd = Command::new(&tools.konanc);
        tools.configure_cmd(&mut cmd);
        cmd.args(["-target", kn_target, "-Werror", "-p", "library", "-o"])
            .arg(&klib)
            .args(&sources);
        run(cmd, "compile exact.app (Kotlin/Native)")
    })?;

    let cache_dir = if build_cache {
        ensure_static_cache_for_klib(
            tools,
            kn_target,
            &klib,
            &stamp,
            &[],
            &[],
            &sdk_root.join("cache"),
            "cache exact.app (Kotlin/Native)",
        )?
    } else {
        None
    };
    Ok((klib, cache_dir, stamp))
}

pub(crate) fn ensure_generated_native_klib(
    out_dir: &Path,
    name: &str,
    src_file: &str,
    source_text: &str,
    sdk_klib: &Path,
    sdk_cache: Option<&Path>,
    sdk_stamp: &str,
    tools: &KotlinNativeTools,
    kn_target: &str,
    build_cache: bool,
) -> Result<(PathBuf, Option<PathBuf>), String> {
    fs::create_dir_all(out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let kt_path = out_dir.join(src_file);
    let klib = out_dir.join(format!("{name}.klib"));
    write_changed(&kt_path, source_text)?;
    let stamp = fingerprint(
        &["kn-gen-v1", kn_target, name, sdk_stamp, source_text],
        &[&tools.konanc, &tools.compiler_jar],
        &[],
    )?;
    cached(
        &out_dir.join(format!("{name}.stamp")),
        &stamp,
        klib.is_file(),
        || {
            let mut cmd = Command::new(&tools.konanc);
            tools.configure_cmd(&mut cmd);
            cmd.args(["-target", kn_target, "-p", "library", "-l"])
                .arg(sdk_klib)
                .arg("-o")
                .arg(&klib)
                .arg(&kt_path);
            run(cmd, &format!("compile {src_file} (Kotlin/Native)"))
        },
    )?;

    let cache_dir = if build_cache {
        let dep_caches: Vec<PathBuf> = sdk_cache.into_iter().map(Path::to_path_buf).collect();
        ensure_static_cache_for_klib(
            tools,
            kn_target,
            &klib,
            &stamp,
            &[sdk_klib.to_path_buf()],
            &dep_caches,
            &out_dir.join(format!("{name}-cache")),
            &format!("cache {src_file} (Kotlin/Native)"),
        )?
    } else {
        None
    };
    Ok((klib, cache_dir))
}

pub(crate) struct PreparedNativeDeps {
    pub(crate) klibs: Vec<PathBuf>,
    pub(crate) cache_dirs: Vec<PathBuf>,
    pub(crate) extra_objects: Vec<PathBuf>,
    pub(crate) link_flags: Vec<String>,
    pub(crate) watch_files: Vec<PathBuf>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_native_cinterop_and_klibs(
    app: &Path,
    work: &Path,
    target: &str,
    kn_target: &str,
    cfg: &kotlin_maven::KotlinConfig,
    tools: &KotlinNativeTools,
    env_pairs: &[(&str, &str)],
    build_cache: bool,
    release: bool,
) -> Result<PreparedNativeDeps, String> {
    let mut out = PreparedNativeDeps {
        klibs: Vec::new(),
        cache_dirs: Vec::new(),
        extra_objects: Vec::new(),
        link_flags: Vec::new(),
        watch_files: Vec::new(),
    };
    let deps_root = work.join("kotlin-native-deps").join(kn_target);

    // 1. Prebuilt local `.klib` libraries declared under `code.kotlin[.host].libraries`.
    for lib in &cfg.local_jars {
        if lib.extension().and_then(|s| s.to_str()) == Some("klib") {
            out.klibs.push(lib.clone());
            out.watch_files.push(lib.clone());
            if build_cache {
                let stem = lib.file_stem().and_then(|s| s.to_str()).unwrap_or("lib");
                let lib_stamp = fingerprint(&["local-klib", kn_target], &[lib], &[])?;
                if let Some(cd) = ensure_static_cache_for_klib(
                    tools,
                    kn_target,
                    lib,
                    &lib_stamp,
                    &[],
                    &[],
                    &deps_root.join(format!("klib-cache-{stem}")),
                    &format!("cache {stem}.klib (Kotlin/Native)"),
                )? {
                    out.cache_dirs.push(cd);
                }
            }
        }
    }

    // 2. `cinterop` definitions (`.def` files or inline specs with optional C sources).
    for (idx, ci) in cfg.cinterop.iter().enumerate() {
        let ci_dir = deps_root.join(format!("cinterop-{idx}-{}", ci.name));
        fs::create_dir_all(&ci_dir).map_err(|e| format!("{}: {e}", ci_dir.display()))?;
        let def_path = if let Some(ref p) = ci.def_file {
            out.watch_files.push(p.clone());
            p.clone()
        } else {
            let mut def = String::new();
            if let Some(ref pkg) = ci.package {
                def.push_str(&format!("package = {pkg}\n"));
            }
            if !ci.headers.is_empty() {
                def.push_str(&format!("headers = {}\n", ci.headers.join(" ")));
            }
            if !ci.header_filter.is_empty() {
                def.push_str(&format!("headerFilter = {}\n", ci.header_filter.join(" ")));
            }
            if !ci.compiler_opts.is_empty() {
                def.push_str(&format!("compilerOpts = {}\n", ci.compiler_opts.join(" ")));
            }
            if !ci.linker_opts.is_empty() {
                def.push_str(&format!("linkerOpts = {}\n", ci.linker_opts.join(" ")));
            }
            let generated = ci_dir.join(format!("{}.def", ci.name));
            write_changed(&generated, &def)?;
            generated
        };

        let klib_out = ci_dir.join(format!("{}.klib", ci.name));
        let mut watch_for_hash: Vec<PathBuf> = vec![def_path.clone()];
        for h in &ci.headers {
            let hp = app.join(h);
            if hp.is_file() {
                let canon = hp.canonicalize().unwrap_or(hp);
                watch_for_hash.push(canon.clone());
                out.watch_files.push(canon);
            }
        }
        let def_text = fs::read_to_string(&def_path).unwrap_or_default();
        let mut options = def_values(&def_text, "compilerOpts", kn_target);
        options.extend(ci.compiler_opts.iter().cloned());
        if def_values(&def_text, "language", kn_target) == ["Objective-C"] {
            options.extend(["-x".into(), "objective-c".into()]);
        }
        let included = included_files(
            c_compiler(target, tools, env_pairs)?,
            app,
            &ci_dir,
            &def_values(&def_text, "headers", kn_target),
            &ci.sources,
            &options,
        )?;
        // Without the list nothing from an earlier build is known to be current.
        let unlisted = included
            .is_none()
            .then(|| format!("{:?}", std::time::SystemTime::now()))
            .unwrap_or_default();
        for file in included.into_iter().flatten() {
            if !watch_for_hash.contains(&file) {
                watch_for_hash.push(file.clone());
                out.watch_files.push(file);
            }
        }
        let ci_stamp = fingerprint(
            &[
                "kn-cinterop-v1",
                kn_target,
                &ci.name,
                &def_text,
                &ci.compiler_opts.join("\0"),
                &unlisted,
            ],
            &[&tools.cinterop, &tools.compiler_jar],
            &watch_for_hash,
        )?;
        cached(
            &ci_dir.join("cinterop.stamp"),
            &ci_stamp,
            klib_out.is_file(),
            || {
                let mut cmd = Command::new(&tools.cinterop);
                tools.configure_cmd(&mut cmd);
                cmd.args(["-def"])
                    .arg(&def_path)
                    .args(["-target", kn_target])
                    .arg("-compiler-option")
                    .arg(format!("-I{}", app.display()));
                for opt in &ci.compiler_opts {
                    cmd.arg("-compiler-option").arg(opt);
                }
                cmd.arg("-o").arg(&klib_out);
                run(cmd, &format!("run cinterop for {}", ci.name))
            },
        )?;
        out.klibs.push(klib_out.clone());
        if build_cache {
            if let Some(cd) = ensure_static_cache_for_klib(
                tools,
                kn_target,
                &klib_out,
                &ci_stamp,
                &[],
                &[],
                &ci_dir.join("cache"),
                &format!("cache cinterop {} (Kotlin/Native)", ci.name),
            )? {
                out.cache_dirs.push(cd);
            }
        }

        // Optional C source files compiled alongside the cinterop headers.
        for (si, csrc) in ci.sources.iter().enumerate() {
            out.watch_files.push(csrc.clone());
            let obj = ci_dir.join(format!("src_{si}.o"));
            let obj_stamp = fingerprint(
                &[
                    "kn-cinterop-c-v1",
                    &ci_stamp,
                    target,
                    if release { "rel" } else { "dbg" },
                ],
                &[],
                &[csrc.clone()],
            )?;
            cached(
                &ci_dir.join(format!("src_{si}.stamp")),
                &obj_stamp,
                obj.is_file(),
                || {
                    let mut cc = c_compiler(target, tools, env_pairs)?;
                    cc.args(["-std=c11", if release { "-Os" } else { "-O1" }]);
                    if !target.contains("windows") {
                        cc.arg("-fPIC");
                    }
                    cc.arg("-I").arg(app);
                    for opt in &ci.compiler_opts {
                        cc.arg(opt);
                    }
                    cc.arg("-c").arg(csrc).arg("-o").arg(&obj);
                    run(cc, &format!("compile cinterop C source {}", csrc.display()))
                },
            )?;
            out.extra_objects.push(obj);
        }
        out.link_flags.extend(ci.linker_opts.clone());
    }

    for fw in &cfg.frameworks {
        out.link_flags.push("-framework".into());
        out.link_flags.push(fw.clone());
    }
    Ok(out)
}

fn c_compiler(
    target: &str,
    tools: &KotlinNativeTools,
    env_pairs: &[(&str, &str)],
) -> Result<Command, String> {
    if apple_target(target).is_ok() {
        native_cc(target, env_pairs)
    } else {
        crate::kotlin_native_desktop::desktop_kn_cc(target, tools, env_pairs)
    }
}

/// The values of `key` in a `.def` file, also of its forms for one system, such as
/// `compilerOpts.osx` or `headers.ios_arm64`.
fn def_values(def: &str, key: &str, kn_target: &str) -> Vec<String> {
    let family = match kn_target.split('_').next().unwrap_or_default() {
        "macos" => "osx",
        other => other,
    };
    let mut values = Vec::new();
    // C source can follow this line.
    for line in def.lines().take_while(|line| line.trim() != "---") {
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let Some(system) = name.trim().strip_prefix(key) else {
            continue;
        };
        if system.is_empty()
            || system
                .strip_prefix('.')
                .is_some_and(|s| s == kn_target || s == family)
        {
            values.extend(value.split_whitespace().map(str::to_owned));
        }
    }
    values
}

/// Every file outside the system's folders that the headers and C sources of a binding include.
/// `cinterop` does not report them. None when the C compiler cannot read them.
fn included_files(
    mut cc: Command,
    app: &Path,
    dir: &Path,
    headers: &[String],
    sources: &[PathBuf],
    options: &[String],
) -> Result<Option<Vec<PathBuf>>, String> {
    if headers.is_empty() && sources.is_empty() {
        return Ok(Some(Vec::new()));
    }
    let entry = dir.join("headers.c");
    let text: String = headers
        .iter()
        .map(|h| format!("#include \"{h}\"\n"))
        .collect();
    write_changed(&entry, &text)?;
    cc.current_dir(app)
        .arg("-I")
        .arg(app)
        .args(options)
        .args(["-MM", "-MG"])
        .arg(&entry)
        .args(sources);
    let listed = cc.output().map_err(|e| format!("C compiler: {e}"))?;
    if !listed.status.success() {
        return Ok(None);
    }
    let mut files = crate::c::collect_c_deps(&String::from_utf8_lossy(&listed.stdout), app);
    files.retain(|file| *file != entry && !sources.contains(file) && file.is_file());
    Ok(Some(files))
}

fn native_cc(target: &str, env_pairs: &[(&str, &str)]) -> Result<Command, String> {
    if let Ok(apple) = apple_target(target) {
        let min = env_value(env_pairs, apple.min_env).unwrap_or(match apple.sdk {
            "macosx" => "14.0",
            "watchos" | "watchsimulator" => "26.0",
            _ => "16.0",
        });
        let triple = apple_triple(target, apple.clang_system, min, apple.simulator);
        let mut cc = Command::new("xcrun");
        cc.args(["--sdk", apple.sdk, "clang", "-target", &triple]);
        return Ok(cc);
    }
    let lower = target.replace('-', "_");
    let cc_bin = env_value(env_pairs, &format!("CC_{lower}")).unwrap_or("clang");
    Ok(Command::new(cc_bin))
}

fn apple_kn_link_flags(target: &str) -> Vec<String> {
    let mut flags = vec![
        "-lc++".into(),
        "-lobjc".into(),
        "-framework".into(),
        "Foundation".into(),
        "-framework".into(),
        "CoreFoundation".into(),
    ];
    if target.contains("-apple-ios") {
        flags.push("-framework".into());
        flags.push("UIKit".into());
    } else if target.contains("-apple-watchos") {
        flags.extend(["-framework".into(), "WatchKit".into()]);
    } else if target.contains("-apple-darwin") {
        flags.push("-framework".into());
        flags.push("AppKit".into());
    }
    flags
}

pub(crate) fn render_kotlin_native_generated(
    app: &Path,
    plans: &ContractPlans,
    target: &str,
) -> Result<(String, String, crate::ir::AppIr), String> {
    let (decl, combined) = kotlin::kotlin_exports(app, target)?;
    let shapes = crate::direct::contract_shapes(app)?;
    let direct_surface = crate::direct_kotlin::inspect_kotlin_direct(&combined, &decl, &shapes)?;
    let decl = decl.for_entry(&crate::entry_path(app, crate::Language::Kotlin));
    let app_ir = crate::ir::build(plans, &decl, &direct_surface)?;
    let types_src = codegen_kotlin::render_kotlin_types(&app_ir, false);
    let entry_kt = codegen_kotlin_native::render_kotlin_native_entry_kt(&app_ir);
    Ok((
        crate::kotlin_scope::generated(app, types_src),
        crate::kotlin_scope::generated(app, entry_kt),
        app_ir,
    ))
}

impl Package<'_> {
    /// Type-checks `app.kt` for a Kotlin/Native target via klib compilation (skips LLVM backend
    /// for fast diagnostics).
    pub(crate) fn check_kotlin_native(&self, source: &Path, release: bool) -> Result<(), String> {
        let plans = self
            .plans
            .ok_or_else(|| "app.kt requires compiled Contract plans for exact.types.".to_owned())?;
        let tools = find_kotlin_native_tools(self.env)?;
        let kn_target = kn_target_for(self.target)?;
        let out_dir = self
            .work
            .join("kotlin-native")
            .join(self.target)
            .join("check");
        fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;

        let cfg = kotlin_maven::load_kotlin_config(self.app, self.target)?;
        let all_sources = kotlin::collect_kotlin_sources(self.app, source, &cfg)?;
        let (sdk_klib, _, sdk_stamp) =
            ensure_exact_app_native_klib(self.root, self.work, &tools, kn_target, false)?;
        let (types_src, entry_kt_src, _) =
            render_kotlin_native_generated(self.app, plans, self.target)?;
        let (types_klib, _) = ensure_generated_native_klib(
            &out_dir.join("types"),
            "exact-types",
            "ExactTypes.kt",
            &types_src,
            &sdk_klib,
            None,
            &sdk_stamp,
            &tools,
            kn_target,
            false,
        )?;
        let pkg_klib =
            if let Some(pkg_src) = kotlin::render_used_kotlin_packages(self.app, Some(plans))? {
                Some(
                    ensure_generated_native_klib(
                        &out_dir.join("packages"),
                        "exact-packages",
                        "ExactPackages.kt",
                        &pkg_src,
                        &sdk_klib,
                        None,
                        &sdk_stamp,
                        &tools,
                        kn_target,
                        false,
                    )?
                    .0,
                )
            } else {
                None
            };
        let deps = prepare_native_cinterop_and_klibs(
            self.app,
            self.work,
            self.target,
            kn_target,
            &cfg,
            &tools,
            self.env,
            false,
            release,
        )?;

        let entry_kt = crate::c::msvc_path(&out_dir.join("ExactNativeEntry.kt"));
        write_changed(&entry_kt, &entry_kt_src)?;
        let check_klib = out_dir.join("check.klib");

        let mut cmd = Command::new(&tools.konanc);
        tools.configure_cmd(&mut cmd);
        cmd.args(["-target", kn_target, "-p", "library", "-l"])
            .arg(&sdk_klib)
            .arg("-l")
            .arg(&types_klib);
        if let Some(ref pk) = pkg_klib {
            cmd.arg("-l").arg(pk);
        }
        for k in &deps.klibs {
            cmd.arg("-l").arg(k);
        }
        let scoped = crate::kotlin_scope::sources(self.app, &out_dir, &all_sources)?;
        cmd.args(&cfg.flags)
            .arg("-o")
            .arg(&check_klib)
            .args(&scoped.paths)
            .arg(&entry_kt);
        run(cmd, "check app.kt (Kotlin/Native)").map_err(|e| scoped.diagnostic(e))
    }

    /// Compiles `app.kt` with Kotlin/Native 2.5.0 into either a static archive (`StaticLib`) or
    /// loadable shared library (`Cdylib`) exporting `exact_library_kotlin`.
    pub(crate) fn build_kotlin_native(
        &self,
        release: bool,
        source: &Path,
        symbol: &str,
    ) -> Result<Built, String> {
        self.compile_native(release, source, None, symbol)
    }

    /// Compile an edit with the current package's target, deployment minimum and plans.
    pub fn build_kotlin_edit(
        &self,
        compiler: &mut KotlinNativeDevCompiler,
        _lock: &crate::WorkLock,
    ) -> Result<Built, String> {
        self.compile_native(
            false,
            &self.app.join(Language::Kotlin.file_name()),
            Some(compiler),
            Language::Kotlin.entry_symbol(),
        )
    }

    pub(super) fn compile_native(
        &self,
        release: bool,
        source: &Path,
        worker: Option<&mut KotlinNativeDevCompiler>,
        symbol: &str,
    ) -> Result<Built, String> {
        let plans = self
            .plans
            .ok_or_else(|| "app.kt requires compiled Contract plans for exact.types.".to_owned())?;
        let tools = find_kotlin_native_tools(self.env)?;
        let kn_target = kn_target_for(self.target)?;
        let mode = if release { "release" } else { "debug" };
        let use_caches = !release;
        let out_dir = self.work.join("kotlin-native").join(self.target).join(mode);
        fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;

        let cfg = kotlin_maven::load_kotlin_config(self.app, self.target)?;
        let all_sources = kotlin::collect_kotlin_sources(self.app, source, &cfg)?;
        let (sdk_klib, sdk_cache, sdk_stamp) =
            ensure_exact_app_native_klib(self.root, self.work, &tools, kn_target, use_caches)?;
        let (types_src, entry_kt_src, app_ir) =
            render_kotlin_native_generated(self.app, plans, self.target)?;
        let (types_klib, types_cache) = ensure_generated_native_klib(
            &out_dir.join("types"),
            "exact-types",
            "ExactTypes.kt",
            &types_src,
            &sdk_klib,
            sdk_cache.as_deref(),
            &sdk_stamp,
            &tools,
            kn_target,
            use_caches,
        )?;
        let pkg_built =
            if let Some(pkg_src) = kotlin::render_used_kotlin_packages(self.app, Some(plans))? {
                Some(ensure_generated_native_klib(
                    &out_dir.join("packages"),
                    "exact-packages",
                    "ExactPackages.kt",
                    &pkg_src,
                    &sdk_klib,
                    sdk_cache.as_deref(),
                    &sdk_stamp,
                    &tools,
                    kn_target,
                    use_caches,
                )?)
            } else {
                None
            };
        let deps = prepare_native_cinterop_and_klibs(
            self.app,
            self.work,
            self.target,
            kn_target,
            &cfg,
            &tools,
            self.env,
            use_caches,
            release,
        )?;

        let entry_kt = crate::c::msvc_path(&out_dir.join("ExactNativeEntry.kt"));
        write_changed(&entry_kt, &entry_kt_src)?;
        let entry_c_src = codegen_kotlin_native::render_kotlin_native_entry_c(&app_ir);
        let entry_c = out_dir.join("exact_kotlin_native_entry.c");
        write_changed(&entry_c, &entry_c_src)?;

        // 1. Compile the Kotlin/Native static library, using static caches + IC in debug. Its
        // Objective-C classes take their prefix from this name, so each library has its own.
        let kn_base = out_dir.join(symbol);
        let kn_archive = out_dir.join(format!("lib{symbol}.a"));
        let mut cmd = Command::new(&tools.konanc);
        tools.configure_cmd(&mut cmd);
        cmd.args(["-target", kn_target, "-p", "static"]);
        if release {
            cmd.arg("-opt");
        } else {
            cmd.arg("-g");
            if let Some(stdlib_cache) = tools.prebuilt_cache_dir(kn_target, false) {
                cmd.arg(format!("-Xcache-directory={}", stdlib_cache.display()));
            }
            if let Some(ref sc) = sdk_cache {
                cmd.arg(format!("-Xcache-directory={}", sc.display()));
            }
            if let Some(ref tc) = types_cache {
                cmd.arg(format!("-Xcache-directory={}", tc.display()));
            }
            if let Some((_, Some(ref pc))) = pkg_built {
                cmd.arg(format!("-Xcache-directory={}", pc.display()));
            }
            for cd in &deps.cache_dirs {
                cmd.arg(format!("-Xcache-directory={}", cd.display()));
            }
            if tools.prebuilt_cache_dir(kn_target, false).is_some() {
                let ic_dir = out_dir.join("ic-cache");
                fs::create_dir_all(&ic_dir).map_err(|e| format!("{}: {e}", ic_dir.display()))?;
                cmd.arg("-Xenable-incremental-compilation")
                    .arg(format!("-Xic-cache-dir={}", ic_dir.display()));
            }
        }
        cmd.arg("-l").arg(&sdk_klib).arg("-l").arg(&types_klib);
        if let Some((ref pk, _)) = pkg_built {
            cmd.arg("-l").arg(pk);
        }
        for k in &deps.klibs {
            cmd.arg("-l").arg(k);
        }
        let scoped = crate::kotlin_scope::sources(self.app, &out_dir, &all_sources)?;
        cmd.args(&cfg.flags)
            .arg("-o")
            .arg(&kn_base)
            .args(&scoped.paths)
            .arg(&entry_kt);
        if let Some(worker) = worker {
            let args: Vec<_> = cmd
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect();
            let jvm = match &mut worker.jvm {
                Some(jvm) => jvm,
                slot => slot.insert(Worker::spawn(self.work, &tools)?),
            };
            jvm.exec_in_worker(&args, self.work, &tools)
                .map_err(|e| scoped.diagnostic(e))?;
        } else {
            run(cmd, "compile app.kt (Kotlin/Native)").map_err(|e| scoped.diagnostic(e))?;
        }

        // 2. Compile generated C11 ABI wrapper (`exact_kotlin_native_entry.o`).
        let entry_o = out_dir.join("exact_kotlin_native_entry.o");
        let mut cc = if apple_target(self.target).is_ok() {
            native_cc(self.target, self.env)?
        } else {
            crate::kotlin_native_desktop::desktop_kn_cc(self.target, &tools, self.env)?
        };
        cc.arg(format!("-Dexact_library_kotlin={symbol}"));
        cc.args([
            "-std=c11",
            "-ffunction-sections",
            "-fdata-sections",
            if release { "-Os" } else { "-O1" },
        ]);
        if !self.target.contains("windows") {
            cc.arg("-fPIC");
        }
        cc.arg("-I")
            .arg(crate::c::msvc_path(
                &self.root.join("app-library/abi/include"),
            ))
            .arg("-I")
            .arg(crate::c::msvc_path(
                &self.root.join("app-library/kotlin/shim"),
            ))
            .arg("-c")
            .arg(&entry_c)
            .arg("-o")
            .arg(&entry_o);
        run(cc, "compile Kotlin/Native ABI shim")?;

        let mut link_flags = if apple_target(self.target).is_ok() {
            apple_kn_link_flags(self.target)
        } else if self.target.contains("linux") {
            vec![
                "-lstdc++".into(),
                "-lpthread".into(),
                "-ldl".into(),
                "-lm".into(),
            ]
        } else {
            Vec::new()
        };
        link_flags.extend(deps.link_flags);

        // 3. Assemble final `StaticLib` or `Cdylib`.
        let library = out_dir.join(self.crate_type.artifact(self.target));
        let _ = fs::remove_file(&library);
        if self.crate_type == CrateType::Cdylib {
            if apple_target(self.target).is_ok() {
                let mut link = native_cc(self.target, self.env)?;
                link.args([
                    "-dynamiclib",
                    if release { "-Os" } else { "-O1" },
                    "-Wl,-adhoc_codesign",
                    "-Wl,-dead_strip",
                    "-Wl,-u,_exact_library_kotlin",
                    "-Wl,-exported_symbol,_exact_library_kotlin",
                ])
                .arg(&entry_o)
                .arg(&kn_archive)
                .args(&deps.extra_objects)
                .args(&link_flags)
                .arg("-o")
                .arg(&library);
                run(link, "link app.kt (Kotlin/Native)")?;
            } else {
                crate::kotlin_native_desktop::link_desktop_kn_cdylib(
                    self.target,
                    &tools,
                    self.env,
                    &out_dir,
                    release,
                    &entry_o,
                    std::slice::from_ref(&kn_archive),
                    &deps.extra_objects,
                    &link_flags,
                    "exact_library_kotlin",
                    &library,
                )?;
            }
        } else if apple_target(self.target).is_ok() {
            let mut lt = Command::new("xcrun");
            lt.args(["libtool", "-static", "-o"])
                .arg(&library)
                .arg(&entry_o)
                .arg(&kn_archive)
                .args(&deps.extra_objects);
            run(lt, "archive app.kt (Kotlin/Native)")?;
        } else {
            crate::kotlin_native_desktop::archive(
                self.target,
                &tools,
                self.env,
                &library,
                &kn_archive,
                &entry_o,
                &deps.extra_objects,
            )?;
        }

        let mut watch_set = BTreeSet::new();
        for s in all_sources {
            watch_set.insert(s);
        }
        for w in cfg.watch {
            watch_set.insert(w);
        }
        for w in deps.watch_files {
            watch_set.insert(w);
        }
        for cf in &plans.contract_files {
            watch_set.insert(cf.canonicalize().unwrap_or_else(|_| cf.clone()));
        }
        let files: Vec<PathBuf> = watch_set.into_iter().collect();
        write_depfile(&library, files.iter().map(PathBuf::as_path))?;
        Ok(Built {
            library,
            files,
            link_flags,
            resource_bundles: Vec::new(),
            frameworks: Vec::new(),
        })
    }
}

const KN_WORKER_JAVA: &str = r#"import java.io.*;
import java.nio.charset.StandardCharsets;
import org.jetbrains.kotlin.cli.bc.K2Native;
import org.jetbrains.kotlin.cli.common.ExitCode;

public final class ExactKotlinNativeDevWorker {
    private static String encode(String s) { return s.replace("\r", "").replace("\n", "\\n"); }
    public static void main(String[] args) throws Exception {
        final PrintStream proto = System.out;
        BufferedReader in = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
        for (String line; (line = in.readLine()) != null; ) {
            if (line.isEmpty()) continue;
            ByteArrayOutputStream toolBuf = new ByteArrayOutputStream();
            PrintStream toolPs = new PrintStream(toolBuf, true, StandardCharsets.UTF_8);
            System.setOut(toolPs);
            System.setErr(toolPs);
            try {
                String[] kargs = line.split("\t");
                K2Native compiler = new K2Native();
                ExitCode rc = compiler.exec(toolPs, kargs);
                toolPs.flush();
                if (rc == ExitCode.OK) {
                    proto.println("OK");
                } else {
                    proto.println("ERR\t" + encode(toolBuf.toString(StandardCharsets.UTF_8)));
                }
            } catch (Throwable t) {
                toolPs.flush();
                String msg = (toolBuf.toString(StandardCharsets.UTF_8).trim() + "\n" + t).trim();
                proto.println("ERR\t" + encode(msg));
            }
            proto.flush();
        }
    }
}
"#;

/// Session-owned warm JVM worker that runs `K2Native` in-process with prebuilt stdlib/SDK static
/// caches and incremental compilation for repeated `app.kt` edits on macOS and iOS (P12).
#[derive(Default)]
pub struct KotlinNativeDevCompiler {
    jvm: Option<Worker>,
}

struct Worker {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Worker {
    fn spawn(work: &Path, tools: &KotlinNativeTools) -> Result<Self, String> {
        let worker_dir = work.join("kotlin-native-dev-worker");
        fs::create_dir_all(&worker_dir).map_err(|e| format!("{}: {e}", worker_dir.display()))?;
        let stamp = fingerprint(
            &[KN_WORKER_JAVA],
            &[&tools.javac, &tools.java, &tools.compiler_jar],
            &[],
        )?;
        cached(
            &worker_dir.join("worker.stamp"),
            &stamp,
            worker_dir
                .join("ExactKotlinNativeDevWorker.class")
                .is_file(),
            || {
                let java_src = worker_dir.join("ExactKotlinNativeDevWorker.java");
                fs::write(&java_src, KN_WORKER_JAVA.as_bytes())
                    .map_err(|e| format!("{}: {e}", java_src.display()))?;
                let mut javac = Command::new(&tools.javac);
                javac
                    .arg("-cp")
                    .arg(&tools.compiler_jar)
                    .arg("-d")
                    .arg(&worker_dir)
                    .arg(&java_src);
                run(javac, "compile Kotlin/Native dev worker")
            },
        )?;

        let cp = format!(
            "{}{}{}",
            worker_dir.display(),
            kotlin::CP_SEP,
            tools.compiler_jar.display()
        );
        let mut child = Command::new(&tools.java)
            .env("KONAN_DATA_DIR", &tools.konan_data_dir)
            .args([
                "-Xmx3G",
                "-Dfile.encoding=UTF-8",
                &format!("-Dkonan.home={}", tools.home.display()),
                "-cp",
                &cp,
                "ExactKotlinNativeDevWorker",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("start Kotlin/Native dev worker: {e}"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or("Kotlin/Native dev worker stdin unavailable")?;
        let stdout = BufReader::new(
            child
                .stdout
                .take()
                .ok_or("Kotlin/Native dev worker stdout unavailable")?,
        );
        Ok(Self {
            child,
            stdin,
            stdout,
        })
    }

    fn exec_in_worker(
        &mut self,
        args: &[String],
        work: &Path,
        tools: &KotlinNativeTools,
    ) -> Result<(), String> {
        let line = format!("{}\n", args.join("\t"));
        for attempt in 0..2 {
            let sent = self
                .stdin
                .write_all(line.as_bytes())
                .and_then(|()| self.stdin.flush());
            if sent.is_ok() {
                let mut resp = String::new();
                match self.stdout.read_line(&mut resp) {
                    Ok(n) if n > 0 => {
                        let trimmed = resp.trim_end_matches(['\r', '\n']);
                        if trimmed == "OK" {
                            return Ok(());
                        }
                        let detail = trimmed
                            .strip_prefix("ERR\t")
                            .unwrap_or(trimmed)
                            .replace("\\n", "\n");
                        return Err(format!("compile app.kt (Kotlin/Native):\n{detail}"));
                    }
                    _ => {}
                }
            }
            if attempt == 0 {
                *self = Self::spawn(work, tools)?;
            }
        }
        Err("Kotlin/Native dev worker exited unexpectedly".into())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Builds a standalone Kotlin/Native loadable shared library (`Cdylib`) for `app` on `target`
/// (used by native macOS/Linux/Windows tests such as `net_rules.rs`).
pub fn build_kotlin_native_cdylib(
    app: &Path,
    root: &Path,
    work: &Path,
    target: &str,
    plans: &ContractPlans,
    release: bool,
) -> Result<Built, String> {
    let _lock = lock_work(work)?;
    let source = app.join(Language::Kotlin.file_name());
    let pkg = Package {
        app,
        root,
        work,
        target,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(plans),
    };
    pkg.build_kotlin_native(release, &source, Language::Kotlin.entry_symbol())
}

#[cfg(test)]
#[path = "kotlin_native_tests.rs"]
mod tests;
