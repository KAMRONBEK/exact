//! Cross-platform Swift 6.4.4 compilation for `app.swift` on Android (and later WebAssembly,
//! Linux, and Windows) using the official swift.org toolchain and Swift SDKs (LLP 1279 D6).
//!
//! Android links the Swift runtime statically (`swift_static-<arch>`) with `--gc-sections` so
//! `libexact_app_code.so` is self-contained (only Android platform NDK libraries in `DT_NEEDED`,
//! 1.9 MB APK-deflated without Foundation vs. 2.81 MB dynamic, and 20 MB deflated with
//! Foundation + ICU vs. 22.89 MB dynamic).

use crate::swift::Kit;
use crate::{
    cached, collect_ext, depends, env_value, fingerprint, run, swift, swift_pkg, swift_sdk,
    write_changed, write_depfile, Built, CrateType, Package,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub(crate) struct CrossSwiftDeps {
    pub(crate) swiftc_flags: Vec<String>,
    pub(crate) archives: Vec<PathBuf>,
    pub(crate) link_flags: Vec<String>,
    pub(crate) watch_files: Vec<PathBuf>,
}

const ANDROID_LIBCXX_COMPAT_C: &str = r#"#include <stddef.h>
#include <stdint.h>

/* Swift 6.4.4 Android SDK static archives call std::__ndk1::__hash_memory, which NDKs older
 * than libc++ 20 do not export in libc++_static.a. Provide a weak hidden fallback so linking
 * with -Wl,-z,defs succeeds on NDK 27..29 while deferring to any strong NDK definition. */
#if defined(__LP64__)
__attribute__((weak, visibility("hidden")))
size_t exact_ndk_hash_memory(const void *ptr, size_t len)
    __asm__("_ZNSt6__ndk113__hash_memoryEPKvm");
size_t exact_ndk_hash_memory(const void *ptr, size_t len) {
    const uint8_t *p = (const uint8_t *)ptr;
    uint64_t h = 14695981039346656037ULL;
    for (size_t i = 0; i < len; ++i) {
        h ^= (uint64_t)p[i];
        h *= 1099511628211ULL;
    }
    h ^= h >> 33;
    h *= 0xff51afd7ed558ccdULL;
    h ^= h >> 33;
    return (size_t)h;
}
#else
__attribute__((weak, visibility("hidden")))
size_t exact_ndk_hash_memory(const void *ptr, size_t len)
    __asm__("_ZNSt6__ndk113__hash_memoryEPKvj");
size_t exact_ndk_hash_memory(const void *ptr, size_t len) {
    const uint8_t *p = (const uint8_t *)ptr;
    uint32_t h = 2166136261U;
    for (size_t i = 0; i < len; ++i) {
        h ^= (uint32_t)p[i];
        h *= 16777619U;
    }
    h ^= h >> 16;
    h *= 0x85ebca6bU;
    h ^= h >> 13;
    return (size_t)h;
}
#endif
"#;

fn ensure_android_libcxx_compat(
    sdk_out: &Path,
    target: &str,
    env: &[(&str, &str)],
) -> Result<PathBuf, String> {
    let lower = target.replace('-', "_");
    let cc_bin = env_value(env, &format!("CC_{lower}"))
        .ok_or_else(|| format!("building app.swift for Android requires CC_{lower}"))?;
    let src = sdk_out.join("exact_swift_android_compat.c");
    let obj = sdk_out.join("exact_swift_android_compat.o");
    write_changed(&src, ANDROID_LIBCXX_COMPAT_C)?;
    let stamp = fingerprint(
        &["swift-android-compat-v1", target, ANDROID_LIBCXX_COMPAT_C],
        &[],
        &[],
    )?;
    cached(&sdk_out.join("compat.stamp"), &stamp, obj.is_file(), || {
        let mut cmd = Command::new(cc_bin);
        cmd.args(["-O2", "-fPIC", "-c"])
            .arg(&src)
            .arg("-o")
            .arg(&obj);
        run(cmd, "compile Android Swift libc++ compatibility shim")
    })?;
    Ok(obj)
}

fn swiftc_android_base(
    toolchain: &swift_sdk::SwiftOrgToolchain,
    sysroot: &Path,
    static_res: &Path,
    clang_res: Option<&Path>,
    swift_triple: &str,
    module_cache: &Path,
    c_include: &Path,
    release: bool,
) -> Command {
    let mut cmd = Command::new(&toolchain.swiftc);
    cmd.args([
        "-swift-version",
        "6",
        "-enable-upcoming-feature",
        "NonisolatedNonsendingByDefault",
        "-target",
        swift_triple,
        "-sdk",
    ])
    .arg(sysroot)
    .arg("-resource-dir")
    .arg(static_res)
    .arg("-module-cache-path")
    .arg(module_cache)
    .args(["-parse-as-library", "-I"])
    .arg(c_include);
    if let Some(cr) = clang_res {
        cmd.args(["-Xcc", "-resource-dir", "-Xcc"]).arg(cr);
    }
    if release {
        cmd.args(["-O", "-whole-module-optimization", "-gline-tables-only"]);
    } else {
        cmd.args(["-Onone", "-gline-tables-only"]);
    }
    cmd
}

/// Builds declared Swift packages (`Package.swift` or `code.swift.packages`) for a Swift SDK
/// cross-compilation target (`--swift-sdk`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_swift_sdk_deps(
    app: &Path,
    work: &Path,
    toolchain: &swift_sdk::SwiftOrgToolchain,
    sdks_path: &Path,
    swift_sdk_id: &str,
    extra_triple: Option<&str>,
    cfg: &swift_pkg::SwiftConfig,
    release: bool,
    static_stdlib: bool,
    host_label: &str,
) -> Result<CrossSwiftDeps, String> {
    if !cfg.frameworks.is_empty() {
        return Err(format!(
            "app.json: Apple frameworks ({}) in `code.swift.frameworks` are not available on {host_label}; move Apple-only frameworks under `code.swift.ios` or `code.swift.macos`.",
            cfg.frameworks.join(", ")
        ));
    }

    let mut out = CrossSwiftDeps {
        swiftc_flags: cfg.flags.clone(),
        archives: cfg.archives.clone(),
        link_flags: cfg.system_libs.iter().map(|l| format!("-l{l}")).collect(),
        watch_files: cfg.watch.clone(),
    };
    if cfg.packages.is_empty() {
        return Ok(out);
    }

    let has_remote = cfg
        .packages
        .iter()
        .any(|p| matches!(p, swift_pkg::SwiftPackageDep::Remote { .. }));
    let app_lock = app.join("Package.resolved");
    if has_remote && release && !app_lock.is_file() {
        return Err(
            "Release builds with remote Swift packages require Package.resolved beside app.swift; run `exact check` or `exact dev` first to generate it."
                .into(),
        );
    }

    let mode = if release { "release" } else { "debug" };
    let cache_key = extra_triple.unwrap_or(swift_sdk_id);
    let root = work
        .join("swift-pkgs")
        .join(cache_key)
        .join(mode)
        .join("ExactSwiftDeps");
    let sources_dir = root.join("Sources/ExactSwiftDeps");
    fs::create_dir_all(&sources_dir).map_err(|e| format!("{}: {e}", sources_dir.display()))?;

    let mut pkg_decls = Vec::new();
    let mut prod_decls = Vec::new();
    let mut local_inputs_set: BTreeSet<PathBuf> = BTreeSet::new();
    let mut visited_pkgs: BTreeSet<PathBuf> = BTreeSet::new();
    let mut local_pkg_dirs: Vec<PathBuf> = Vec::new();

    for dep in &cfg.packages {
        match dep {
            swift_pkg::SwiftPackageDep::Local { path, products } => {
                let (identity, inferred, dump) =
                    swift_pkg::local_package_identity_and_products_with(path, &toolchain.swift)?;
                let use_products = if products.is_empty() {
                    inferred
                } else {
                    products.clone()
                };
                if use_products.is_empty() {
                    return Err(format!(
                        "Local Swift package {} exports no library product.",
                        path.display()
                    ));
                }
                let path_str = path
                    .to_str()
                    .ok_or("Swift package path must be valid UTF-8")?;
                pkg_decls.push(format!(".package(path: {path_str:?})"));
                for prod in use_products {
                    prod_decls.push(format!(".product(name: {prod:?}, package: {identity:?})"));
                }
                swift_pkg::collect_local_package_inputs_with(
                    path,
                    &dump,
                    &toolchain.swift,
                    &mut visited_pkgs,
                    &mut local_pkg_dirs,
                    &mut local_inputs_set,
                )?;
            }
            swift_pkg::SwiftPackageDep::Remote {
                url,
                requirement,
                products,
            } => {
                let identity = swift_pkg::remote_package_identity(url);
                pkg_decls.push(format!(
                    ".package(url: {url:?}, {})",
                    requirement.to_swift_decl()
                ));
                for prod in products {
                    prod_decls.push(format!(".product(name: {prod:?}, package: {identity:?})"));
                }
            }
        }
    }
    let local_inputs: Vec<PathBuf> = local_inputs_set.into_iter().collect();
    out.watch_files.extend(local_inputs.iter().cloned());

    let manifest = format!(
        "// swift-tools-version: 6.0\n\
         import PackageDescription\n\
         let package = Package(\n\
         \x20 name: \"ExactSwiftDeps\",\n\
         \x20 products: [.library(name: \"ExactSwiftDeps\", type: .static, targets: [\"ExactSwiftDeps\"])],\n\
         \x20 dependencies: [{}],\n\
         \x20 targets: [.target(name: \"ExactSwiftDeps\", dependencies: [{}])]\n\
         )\n",
        pkg_decls.join(", "),
        prod_decls.join(", ")
    );
    write_changed(&root.join("Package.swift"), &manifest)?;
    write_changed(
        &sources_dir.join("Anchor.swift"),
        "enum ExactSwiftDepsAnchor {}\n",
    )?;

    let root_lock = root.join("Package.resolved");
    if app_lock.is_file() {
        let lock_bytes =
            fs::read_to_string(&app_lock).map_err(|e| format!("{}: {e}", app_lock.display()))?;
        write_changed(&root_lock, &lock_bytes)?;
        out.watch_files.push(app_lock.clone());
    }
    let lock_text = fs::read_to_string(&root_lock).unwrap_or_default();
    let scratch = root.join(".build");
    let products_path_file = root.join("products-dir.txt");
    let stamp = fingerprint(
        &[
            "swift-cross-pkgs-v1",
            swift_sdk_id,
            extra_triple.unwrap_or(""),
            mode,
            &manifest,
            &lock_text,
        ],
        &[&toolchain.swift],
        &local_inputs,
    )?;

    let cached_ok = fs::read_to_string(&products_path_file)
        .ok()
        .map(|s| {
            PathBuf::from(s.trim())
                .join("libExactSwiftDeps.a")
                .is_file()
        })
        .unwrap_or(false);

    cached(&root.join("stamp"), &stamp, cached_ok, || {
        let mut cmd = Command::new(&toolchain.swift);
        cmd.args(["build", "--package-path"])
            .arg(&root)
            .arg("--scratch-path")
            .arg(&scratch)
            .arg("--swift-sdks-path")
            .arg(sdks_path)
            .args([
                "--swift-sdk",
                swift_sdk_id,
                "-c",
                mode,
                "--product",
                "ExactSwiftDeps",
            ]);
        if let Some(triple) = extra_triple {
            cmd.args(["--triple", triple]);
        }
        if static_stdlib {
            cmd.arg("--static-swift-stdlib");
        }
        if has_remote && release {
            cmd.arg("--disable-automatic-resolution");
        }
        run(cmd, &format!("build Swift packages for {host_label}"))?;

        let archive = find_file_recursive(&scratch, "libExactSwiftDeps.a").ok_or_else(|| {
            format!(
                "Swift package build for {host_label} did not produce libExactSwiftDeps.a under {}",
                scratch.display()
            )
        })?;
        let products_dir = archive.parent().unwrap_or(&scratch);
        write_changed(&products_path_file, &products_dir.display().to_string())?;
        if has_remote && !release && root_lock.is_file() {
            if let Ok(resolved_text) = fs::read_to_string(&root_lock) {
                write_changed(&app_lock, &resolved_text)?;
            }
        }
        Ok(())
    })?;

    let products_dir = PathBuf::from(
        fs::read_to_string(&products_path_file)
            .map_err(|e| format!("{}: {e}", products_path_file.display()))?
            .trim(),
    );
    let archive = products_dir.join("libExactSwiftDeps.a");
    out.archives.push(archive);
    out.swiftc_flags.push("-I".to_owned());
    out.swiftc_flags.push(products_dir.display().to_string());
    let modules_dir = products_dir.join("Modules");
    if modules_dir.is_dir() {
        out.swiftc_flags.push("-I".to_owned());
        out.swiftc_flags.push(modules_dir.display().to_string());
    }
    // Expose public C/C++ headers and generated SwiftPM Clang modulemaps from packages.
    for dir in &local_pkg_dirs {
        collect_public_include_dirs(dir, &mut out.swiftc_flags);
    }
    collect_swiftpm_modulemaps(&scratch, &mut out.swiftc_flags);
    Ok(out)
}

pub(crate) fn collect_swiftpm_modulemaps(dir: &Path, swiftc_flags: &mut Vec<String>) {
    let mut found = BTreeSet::new();
    collect_modulemaps_recursive(dir, &mut found);
    // Deduplicate by filename (swiftbuild emits each modulemap both in `GeneratedModuleMaps-*`
    // and inside `<target>.build/`) and skip Swift-to-ObjC `-Swift.h` wrappers.
    let mut by_name: BTreeMap<String, PathBuf> = BTreeMap::new();
    for mm in found {
        let Ok(text) = fs::read_to_string(&mm) else {
            continue;
        };
        if text.contains("-Swift.h") {
            continue;
        }
        let Some(name) = mm.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
            continue;
        };
        let is_gen = mm.to_string_lossy().contains("GeneratedModuleMaps");
        by_name
            .entry(name)
            .and_modify(|prev| {
                if is_gen {
                    *prev = mm.clone();
                }
            })
            .or_insert(mm);
    }
    for mm in by_name.into_values() {
        if let Some(parent) = mm.parent() {
            swiftc_flags.push("-I".to_owned());
            swiftc_flags.push(parent.display().to_string());
        }
        swiftc_flags.push("-Xcc".to_owned());
        swiftc_flags.push(format!("-fmodule-map-file={}", mm.display()));
    }
}

fn collect_modulemaps_recursive(dir: &Path, out: &mut BTreeSet<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("modulemap") {
            out.insert(p);
        } else if p.is_dir() {
            collect_modulemaps_recursive(&p, out);
        }
    }
}

pub(crate) fn find_file_recursive(dir: &Path, filename: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() && p.file_name().and_then(|n| n.to_str()) == Some(filename) {
            return Some(p);
        }
        if p.is_dir() {
            subdirs.push(p);
        }
    }
    subdirs.sort();
    for sub in subdirs {
        if let Some(found) = find_file_recursive(&sub, filename) {
            return Some(found);
        }
    }
    None
}

pub(crate) fn collect_public_include_dirs(pkg_dir: &Path, swiftc_flags: &mut Vec<String>) {
    let sources = pkg_dir.join("Sources");
    let Ok(entries) = fs::read_dir(&sources) else {
        return;
    };
    for entry in entries.flatten() {
        let inc = entry.path().join("include");
        if inc.is_dir() {
            swiftc_flags.push("-Xcc".to_owned());
            swiftc_flags.push("-I".to_owned());
            swiftc_flags.push("-Xcc".to_owned());
            swiftc_flags.push(inc.display().to_string());
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn ensure_exact_app_android(
    kit: Kit<'_>,
    sdk_out: &Path,
    toolchain: &swift_sdk::SwiftOrgToolchain,
    sysroot: &Path,
    static_res: &Path,
    clang_res: Option<&Path>,
    swift_triple: &str,
    module_cache: &Path,
    c_include: &Path,
    abi_header: &Path,
    sdk_sources: &[PathBuf],
    release: bool,
) -> Result<PathBuf, String> {
    let name = kit.name("ExactApp");
    let module_path = sdk_out.join(format!("{name}.swiftmodule"));
    let archive_path = sdk_out.join("libExactApp.a");
    let mut inputs = vec![
        abi_header.to_path_buf(),
        c_include.join("module.modulemap"),
        c_include.join("shim.h"),
    ];
    inputs.extend_from_slice(sdk_sources);
    let mode = if release { "release" } else { "debug" };
    let res_str = static_res.to_string_lossy();
    let stamp = fingerprint(
        &[&name, "swift-android-sdk-v1", swift_triple, &res_str, mode],
        &[&toolchain.swiftc],
        &inputs,
    )?;
    cached(
        &sdk_out.join("stamp"),
        &stamp,
        module_path.is_file() && archive_path.is_file(),
        || {
            let mut cmd = swiftc_android_base(
                toolchain,
                sysroot,
                static_res,
                clang_res,
                swift_triple,
                module_cache,
                c_include,
                release,
            );
            kit.apply(&mut cmd);
            cmd.args([
                "-warnings-as-errors",
                "-emit-library",
                "-static",
                "-emit-module",
                "-module-name",
                &name,
                "-emit-module-path",
            ])
            .arg(&module_path)
            .arg("-o")
            .arg(&archive_path)
            .args(sdk_sources);
            run(cmd, "compile ExactApp for Android")
        },
    )?;
    Ok(archive_path)
}

#[allow(clippy::too_many_arguments)]
fn ensure_generated_module_android(
    kit: Kit<'_>,
    mod_out: &Path,
    mod_name: &str,
    src_text: &str,
    sdk_out: &Path,
    toolchain: &swift_sdk::SwiftOrgToolchain,
    sysroot: &Path,
    static_res: &Path,
    clang_res: Option<&Path>,
    swift_triple: &str,
    module_cache: &Path,
    c_include: &Path,
    release: bool,
) -> Result<PathBuf, String> {
    fs::create_dir_all(mod_out).map_err(|e| format!("{}: {e}", mod_out.display()))?;
    let src_path = mod_out.join(format!("{mod_name}.swift"));
    let name = kit.name(mod_name);
    let module_path = mod_out.join(format!("{name}.swiftmodule"));
    let archive_path = mod_out.join(format!("lib{mod_name}.a"));
    write_changed(&src_path, src_text)?;

    let sdk_stamp = fs::read_to_string(sdk_out.join("stamp")).unwrap_or_default();
    let mode = if release { "release" } else { "debug" };
    let stamp = fingerprint(
        &[
            &name,
            "swift-android-mod-v1",
            mod_name,
            swift_triple,
            mode,
            &sdk_stamp,
            src_text,
        ],
        &[],
        &[],
    )?;
    cached(
        &mod_out.join("stamp"),
        &stamp,
        module_path.is_file() && archive_path.is_file(),
        || {
            let mut cmd = swiftc_android_base(
                toolchain,
                sysroot,
                static_res,
                clang_res,
                swift_triple,
                module_cache,
                c_include,
                release,
            );
            kit.apply(&mut cmd);
            cmd.args([
                "-emit-library",
                "-static",
                "-emit-module",
                "-module-name",
                &name,
                "-I",
            ])
            .arg(sdk_out)
            .arg("-emit-module-path")
            .arg(&module_path)
            .arg("-o")
            .arg(&archive_path)
            .arg(&src_path);
            run(cmd, &format!("compile {mod_name} for Android"))
        },
    )?;
    Ok(archive_path)
}

/// The objects of an archive, each with how many members have its name.
fn archive_objects(ar_bin: &str, archive: &Path) -> Result<BTreeMap<String, usize>, String> {
    let listed = Command::new(ar_bin)
        .arg("t")
        .arg(archive)
        .output()
        .map_err(|e| format!("{ar_bin}: {e}"))?;
    if !listed.status.success() {
        return Err(format!(
            "{}: {}",
            archive.display(),
            String::from_utf8_lossy(&listed.stderr).trim()
        ));
    }
    let mut objects = BTreeMap::new();
    for name in String::from_utf8_lossy(&listed.stdout).lines() {
        if name.ends_with(".o") {
            *objects.entry(name.to_owned()).or_insert(0) += 1;
        }
    }
    Ok(objects)
}

/// Extracts every `.o` member from `archives` plus `direct_objs`, repacks them into `out_archive`
/// with unique prefixes so object filenames never collide, and returns all object files for
/// `swift-autolink-extract`.
pub(crate) fn repack_android_archive(
    ar_bin: &str,
    scratch: &Path,
    direct_objs: &[PathBuf],
    archives: &[PathBuf],
    out_archive: &Path,
) -> Result<Vec<PathBuf>, String> {
    let extract_dir = scratch.join("objs");
    let _ = fs::remove_dir_all(&extract_dir);
    fs::create_dir_all(&extract_dir).map_err(|e| format!("{}: {e}", extract_dir.display()))?;

    let mut all_objs = Vec::new();
    for (idx, obj) in direct_objs.iter().enumerate() {
        let dst = extract_dir.join(format!("d{idx:02}.o"));
        fs::copy(obj, &dst).map_err(|e| format!("copy {}: {e}", obj.display()))?;
        all_objs.push(dst);
    }
    for (idx, arc) in archives.iter().enumerate() {
        if arc.extension().and_then(|s| s.to_str()) == Some("o") {
            let dst = extract_dir.join(format!("a{idx:02}.o"));
            fs::copy(arc, &dst).map_err(|e| format!("copy {}: {e}", arc.display()))?;
            all_objs.push(dst);
            continue;
        }
        let sub = extract_dir.join(format!("a{idx:02}"));
        fs::create_dir_all(&sub).map_err(|e| format!("{}: {e}", sub.display()))?;
        let mut members = 0;
        let mut keep = |member: &Path| {
            let dst = extract_dir.join(format!("a{idx:02}_{members:03}.o"));
            members += 1;
            fs::rename(member, &dst).map_err(|e| format!("rename {}: {e}", member.display()))?;
            all_objs.push(dst);
            Ok::<_, String>(())
        };
        let mut ex = Command::new(ar_bin);
        ex.current_dir(&sub).arg("x").arg(arc);
        run(ex, "extract Swift static archive")?;
        for (name, count) in archive_objects(ar_bin, arc)? {
            if count == 1 {
                keep(&sub.join(&name))?;
                continue;
            }
            // Members with one name overwrote each other above, so take each out by its number.
            for nth in 1..=count {
                let mut ex = Command::new(ar_bin);
                ex.current_dir(&sub)
                    .args(["xN", &nth.to_string()])
                    .arg(arc)
                    .arg(&name);
                run(ex, "extract Swift static archive")?;
                keep(&sub.join(&name))?;
            }
        }
    }
    let _ = fs::remove_file(out_archive);
    let mut ar = Command::new(ar_bin);
    ar.arg("rcs").arg(out_archive).args(&all_objs);
    run(ar, "archive app.swift for Android")?;
    Ok(all_objs)
}

pub(crate) fn extract_autolink_flags(
    toolchain: &swift_sdk::SwiftOrgToolchain,
    objs: &[PathBuf],
    out_file: &Path,
) -> Result<Vec<String>, String> {
    let autolink = toolchain.autolink_extract.as_ref().ok_or_else(|| {
        format!(
            "swift-autolink-extract was not found beside {}; install the open-source Swift {} toolchain.",
            toolchain.swiftc.display(),
            swift_sdk::REQUIRED_SWIFT_VERSION
        )
    })?;
    let mut cmd = Command::new(autolink);
    cmd.args(objs).arg("-o").arg(out_file);
    run(cmd, "extract Swift autolink libraries")?;
    let text = fs::read_to_string(out_file).map_err(|e| format!("{}: {e}", out_file.display()))?;
    let mut seen = BTreeSet::new();
    let mut flags = Vec::new();
    for tok in text.split_whitespace() {
        if tok.is_empty() {
            continue;
        }
        if seen.insert(tok.to_owned()) {
            flags.push(tok.to_owned());
        }
    }
    Ok(flags)
}

impl Package<'_> {
    pub(crate) fn check_swift_android(&self, source: &Path, release: bool) -> Result<(), String> {
        let plans = self.plans.ok_or_else(|| {
            "app.swift requires compiled Contract plans for ExactTypes.".to_owned()
        })?;
        let toolchain = swift_sdk::find_swift_org_toolchain(self.env, true)?;
        let sdk = swift_sdk::find_swift_android_sdk(self.env)?;
        let (_arch, swift_triple, res_subdir) =
            swift_sdk::swift_android_triple(self.target, self.env)?;
        let (sysroot, clang_res) =
            swift_sdk::ensure_android_ndk_sysroot(&sdk, self.work, self.env)?;
        let static_res = sdk.swift_resources.join("usr/lib").join(res_subdir);

        let module_cache = self.work.join("swift-module-cache");
        let sdk_out = self
            .work
            .join("swift-sdk")
            .join(&swift_triple)
            .join("debug");
        let out_dir = self.work.join("swift").join(self.target).join("check");
        for dir in [&module_cache, &sdk_out, &out_dir] {
            fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }

        let cfg = swift_pkg::load_swift_config(self.app, self.target)?;
        let deps = prepare_swift_sdk_deps(
            self.app,
            self.work,
            &toolchain,
            &sdk.sdks_path,
            &swift_triple,
            None,
            &cfg,
            release,
            true,
            "Android",
        )?;

        let swift_root = self.root.join("app-library/swift");
        let c_include = swift_root.join("Sources/CExactLibrary");
        let sdk_sources = collect_ext(&swift_root.join("Sources/ExactApp"), "swift")?;
        let abi_header = self.root.join("app-library/abi/include/exact_library.h");
        let _ = ensure_exact_app_android(
            Kit::default(),
            &sdk_out,
            &toolchain,
            &sysroot,
            &static_res,
            clang_res.as_deref(),
            &swift_triple,
            &module_cache,
            &c_include,
            &abi_header,
            &sdk_sources,
            false,
        )?;

        let (types_src, entry_src, packages_src) =
            swift::render_swift_generated_for(self.app, plans, self.target)?;
        let types_out = out_dir.join("types");
        let _ = ensure_generated_module_android(
            Kit::default(),
            &types_out,
            "ExactTypes",
            &types_src,
            &sdk_out,
            &toolchain,
            &sysroot,
            &static_res,
            clang_res.as_deref(),
            &swift_triple,
            &module_cache,
            &c_include,
            false,
        )?;
        let packages_out = out_dir.join("packages");
        let has_packages = if let Some(pkg_src) = &packages_src {
            let _ = ensure_generated_module_android(
                Kit::default(),
                &packages_out,
                "ExactPackages",
                pkg_src,
                &sdk_out,
                &toolchain,
                &sysroot,
                &static_res,
                clang_res.as_deref(),
                &swift_triple,
                &module_cache,
                &c_include,
                false,
            )?;
            true
        } else {
            false
        };

        let all_sources = swift::collect_swift_sources(self.app, source, &cfg)?;
        let entry_swift = out_dir.join("ExactEntry.swift");
        write_changed(&entry_swift, &entry_src)?;

        let mut cmd = swiftc_android_base(
            &toolchain,
            &sysroot,
            &static_res,
            clang_res.as_deref(),
            &swift_triple,
            &module_cache,
            &c_include,
            false,
        );
        cmd.args([
            "-typecheck",
            "-module-name",
            &crate::swift::module_name(self.app),
            "-I",
        ])
        .arg(&sdk_out)
        .arg("-I")
        .arg(&types_out);
        if has_packages {
            cmd.arg("-I").arg(&packages_out);
        }
        cmd.args(&deps.swiftc_flags)
            .args(&all_sources)
            .arg(&entry_swift);
        run(cmd, "check app.swift for Android")
    }

    pub(crate) fn build_swift_android(
        &self,
        release: bool,
        source: &Path,
        symbol: &str,
    ) -> Result<Built, String> {
        let plans = self.plans.ok_or_else(|| {
            "app.swift requires compiled Contract plans for ExactTypes.".to_owned()
        })?;
        let toolchain = swift_sdk::find_swift_org_toolchain(self.env, true)?;
        let sdk = swift_sdk::find_swift_android_sdk(self.env)?;
        let (arch, swift_triple, res_subdir) =
            swift_sdk::swift_android_triple(self.target, self.env)?;
        let (sysroot, clang_res) =
            swift_sdk::ensure_android_ndk_sysroot(&sdk, self.work, self.env)?;
        let static_res = sdk.swift_resources.join("usr/lib").join(res_subdir);
        let static_android_lib = static_res.join("android");
        let swiftrt = static_android_lib.join(arch).join("swiftrt.o");
        if !swiftrt.is_file() {
            return Err(format!(
                "Swift Android SDK is missing {}; reinstall Swift {} Android SDK.",
                swiftrt.display(),
                swift_sdk::REQUIRED_SWIFT_VERSION
            ));
        }

        let mode = if release { "release" } else { "debug" };
        let module_cache = self.work.join("swift-module-cache");
        let sdk_out = self.work.join("swift-sdk").join(&swift_triple).join(mode);
        let out_dir = self.work.join("swift").join(self.target).join(mode);
        for dir in [&module_cache, &sdk_out, &out_dir] {
            fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }

        let cfg = swift_pkg::load_swift_config(self.app, self.target)?;
        let deps = prepare_swift_sdk_deps(
            self.app,
            self.work,
            &toolchain,
            &sdk.sdks_path,
            &swift_triple,
            None,
            &cfg,
            release,
            true,
            "Android",
        )?;

        let swift_root = self.root.join("app-library/swift");
        let c_include = swift_root.join("Sources/CExactLibrary");
        let sdk_sources = collect_ext(&swift_root.join("Sources/ExactApp"), "swift")?;
        let abi_header = self.root.join("app-library/abi/include/exact_library.h");
        let kit = Kit::new(symbol);
        let sdk_lib = ensure_exact_app_android(
            kit,
            &sdk_out,
            &toolchain,
            &sysroot,
            &static_res,
            clang_res.as_deref(),
            &swift_triple,
            &module_cache,
            &c_include,
            &abi_header,
            &sdk_sources,
            release,
        )?;

        let (types_src, entry_src, packages_src) =
            swift::render_swift_generated_for(self.app, plans, self.target)?;
        let types_out = out_dir.join("types");
        let types_lib = ensure_generated_module_android(
            kit,
            &types_out,
            "ExactTypes",
            &types_src,
            &sdk_out,
            &toolchain,
            &sysroot,
            &static_res,
            clang_res.as_deref(),
            &swift_triple,
            &module_cache,
            &c_include,
            release,
        )?;
        let packages_out = out_dir.join("packages");
        let packages_lib = if let Some(pkg_src) = &packages_src {
            Some(ensure_generated_module_android(
                kit,
                &packages_out,
                "ExactPackages",
                pkg_src,
                &sdk_out,
                &toolchain,
                &sysroot,
                &static_res,
                clang_res.as_deref(),
                &swift_triple,
                &module_cache,
                &c_include,
                release,
            )?)
        } else {
            None
        };

        let all_sources = swift::collect_swift_sources(self.app, source, &cfg)?;
        let entry_swift = out_dir.join("ExactEntry.swift");
        write_changed(&entry_swift, &kit.entry(&entry_src, self.crate_type))?;

        let app_obj = out_dir.join("app_swift.o");
        let mut cmd = swiftc_android_base(
            &toolchain,
            &sysroot,
            &static_res,
            clang_res.as_deref(),
            &swift_triple,
            &module_cache,
            &c_include,
            release,
        );
        kit.apply(&mut cmd);
        let module_name = crate::swift::module_name(self.app);
        cmd.args([
            "-emit-object",
            "-whole-module-optimization",
            "-module-name",
            &module_name,
            "-I",
        ])
        .arg(&sdk_out)
        .arg("-I")
        .arg(&types_out);
        if packages_lib.is_some() {
            cmd.arg("-I").arg(&packages_out);
        }
        cmd.args(&deps.swiftc_flags)
            .args(["-emit-dependencies", "-o"])
            .arg(&app_obj)
            .args(&all_sources)
            .arg(&entry_swift);
        run(cmd, "compile app.swift for Android")?;

        let lower = self.target.replace('-', "_");
        let ar_bin = env_value(self.env, &format!("AR_{lower}")).unwrap_or("ar");
        let library = out_dir.join(self.crate_type.artifact(self.target));

        let compat_obj = ensure_android_libcxx_compat(&sdk_out, self.target, self.env)?;

        let mut archives = vec![types_lib, sdk_lib];
        if let Some(pl) = packages_lib {
            archives.push(pl);
        }
        archives.extend(deps.archives.iter().cloned());

        let repacked_objs =
            repack_android_archive(ar_bin, &out_dir, &[app_obj], &archives, &library)?;
        let autolink_flags =
            extract_autolink_flags(&toolchain, &repacked_objs, &out_dir.join("app.autolink"))?;

        let mut link_flags: Vec<String> = Vec::new();
        link_flags.push(swiftrt.display().to_string());
        link_flags.push(compat_obj.display().to_string());
        link_flags.push("-L".to_owned());
        link_flags.push(static_android_lib.display().to_string());
        link_flags.push("-Wl,--start-group".to_owned());
        let mut group_seen = BTreeSet::new();
        for flag in &autolink_flags {
            // Skip `-lm` / `-ldl` / `-llog` inside start-group; Android clang adds them after.
            if matches!(flag.as_str(), "-lm" | "-ldl" | "-llog") {
                continue;
            }
            if group_seen.insert(flag.clone()) {
                link_flags.push(flag.clone());
            }
        }
        for core_lib in [
            "-lswiftCore",
            "-lswift_Concurrency",
            "-ldispatch",
            "-lBlocksRuntime",
            "-lswiftAndroid",
        ] {
            if group_seen.insert(core_lib.to_owned()) {
                link_flags.push(core_lib.to_owned());
            }
        }
        link_flags.push("-Wl,--end-group".to_owned());
        link_flags.push("-lc++_static".to_owned());
        link_flags.push("-lc++abi".to_owned());
        link_flags.extend(deps.link_flags);

        if self.crate_type == CrateType::Cdylib {
            let cc_bin = env_value(self.env, &format!("CC_{lower}")).ok_or_else(|| {
                format!("linking app.swift cdylib for Android requires CC_{lower}")
            })?;
            let static_arc = out_dir.join("libexact_app_code_static.a");
            fs::rename(&library, &static_arc)
                .map_err(|e| format!("rename {}: {e}", library.display()))?;
            let mut link = Command::new(cc_bin);
            link.args([
                "-shared",
                if release { "-O2" } else { "-O0" },
                "-Wl,--gc-sections",
                "-Wl,-z,max-page-size=16384",
                "-Wl,--exclude-libs,ALL",
                "-Wl,--as-needed",
            ])
            .arg(&static_arc)
            .args(&link_flags)
            .args(["-lm", "-ldl", "-llog", "-o"])
            .arg(&library);
            run(link, "link app.swift for Android")?;
        }

        let work_canon = self
            .work
            .canonicalize()
            .unwrap_or_else(|_| self.work.into());
        let sysroot_canon = sysroot.canonicalize().unwrap_or_else(|_| sysroot.clone());
        let res_canon = static_res
            .canonicalize()
            .unwrap_or_else(|_| static_res.clone());
        let mut watched: BTreeSet<PathBuf> = all_sources.into_iter().collect();
        for w in deps.watch_files {
            watched.insert(w.canonicalize().unwrap_or(w));
        }
        for cf in &plans.contract_files {
            watched.insert(cf.canonicalize().unwrap_or_else(|_| cf.clone()));
        }
        if let Ok(raw_dep) = fs::read_to_string(out_dir.join(format!("{module_name}.d"))) {
            for dep in depends(&raw_dep) {
                let canon = dep.canonicalize().unwrap_or(dep);
                if !canon.starts_with(&sysroot_canon)
                    && !canon.starts_with(&res_canon)
                    && !canon.starts_with(&work_canon)
                {
                    watched.insert(canon);
                }
            }
        }
        let files: Vec<_> = watched.into_iter().collect();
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
