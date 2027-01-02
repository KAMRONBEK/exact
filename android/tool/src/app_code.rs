//! Compiled app code (`app.rs`, `app.c`, `app.kt` beside `app.contract`) for Android (LLP 1279).
//! Compiles native app code into a standalone shared library (`libexact_app_code.so`) exporting
//! only `exact_app_libraries`, packed beside `libexact_android.so` in releases and pushed on edits
//! in development.

use crate::Result;
use exact_grants::PlainHttp;
pub use exact_library_build::{
    check_kotlin_tools, detect_all_for, direct, Host, KotlinDevCompiler, Language,
};
use exact_library_build::{CrateType, Package};
use exact_plan::Plan;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const LIB: &str = "lib/arm64-v8a/libexact_app_code.so";
pub const NATIVE_CLASS: &str = "exact.android.AppCodeNative";
pub const STUB_CLASS: &str = "exact.android.AppCodeStubKt";
/// Only a development build opens a library by its path.
pub const DEV_CLASS: &str = "exact.android.AppCodeDevKt";
/// Only a development build of `app.kt` carries the child-first DEX loader.
pub const KOTLIN_DEV_CLASS: &str = "exact.android.AppCodeKotlinDevKt";
pub const EXPORT: &str = "exact_app_libraries";
pub const JNI_EXPORTS: [&str; 2] = [
    "Java_exact_android_AppCodeNative_install",
    "Java_exact_android_AppCodeNative_wake",
];
pub const JNI_EXPORT_PREFIX: &str = "Java_exact_android_AppCodeNative_";

pub fn present(app: &Path) -> bool {
    exact_library_build::file(app, exact_library_build::Host::Android).is_some()
}

pub fn uses_any(app: &Path, plan: &Plan) -> bool {
    let Ok(exported) = sources(app) else {
        return false;
    };
    if exact_core_plan::app_source_names(plan).any(|name| exported.iter().any(|own| own == name)) {
        return true;
    }
    exact_core_plan::has_app_sources(plan)
        && exact_library_build::uses_direct(app, exact_library_build::Host::Android)
}

pub fn sources(app: &Path) -> Result<Vec<String>> {
    exact_library_build::sources(app, exact_library_build::Host::Android)
}

/// Collects extra Android manifest permissions, features, queries, and optional
/// `android/AndroidManifest.xml` fragment declared for compiled app code (LLP 1279 step 5c).
pub fn manifest_contributions(
    app: &Path,
    config: &serde_json::Value,
) -> Result<Vec<exact_module_schema::BundleContribution>> {
    use exact_module_schema::BundleContribution;
    if !present(app) {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    if let Some(perms) = config
        .pointer("/android/permissions")
        .and_then(|v| v.as_array())
    {
        for p in perms {
            if let Some(name) = p.as_str().filter(|s| !s.is_empty()) {
                out.push(BundleContribution::AndroidPermission {
                    name: name.to_owned(),
                });
            }
        }
    }
    if let Some(features) = config
        .pointer("/host/android/features")
        .and_then(|v| v.as_array())
    {
        for f in features {
            if let Some(name) = f["name"].as_str().filter(|s| !s.is_empty()) {
                let required = f["required"].as_bool().unwrap_or(false);
                out.push(BundleContribution::AndroidFeature {
                    name: name.to_owned(),
                    required,
                });
            }
        }
    }
    if let Some(queries) = config
        .pointer("/host/android/queries")
        .and_then(|v| v.as_array())
    {
        for q in queries {
            if let Some(action) = q["action"].as_str().filter(|s| !s.is_empty()) {
                out.push(BundleContribution::AndroidQueryAction {
                    name: action.to_owned(),
                });
            }
            if let Some(pkg) = q["package"].as_str().filter(|s| !s.is_empty()) {
                out.push(BundleContribution::AndroidQueryPackage {
                    name: pkg.to_owned(),
                });
            }
        }
    }
    let fragment = app.join("android/AndroidManifest.xml");
    if fragment.is_file() {
        let xml =
            fs::read_to_string(&fragment).map_err(|e| format!("{}: {e}", fragment.display()))?;
        out.push(BundleContribution::AndroidManifestFragment {
            path: "android/AndroidManifest.xml".into(),
            xml,
        });
    }
    Ok(out)
}

fn has_rust_module_queries(app: &Path) -> Result<bool> {
    if !app.join("app.json").is_file() {
        return Ok(false);
    }
    let manifest = contract::Manifest::read(app)?;
    Ok(manifest.json.pointer("/rust/module/package").is_some()
        && !exact_library_build::drawing_only_module(app)
        && exact_engine_carrier::live::unanswered(app))
}

/// Checks compiled app code on Android (host support, host pack availability, grants, source
/// ownership, and Kotlin toolchain).
pub fn check_android(app: &Path, plan: &Plan, _has_collection: bool, has_pack: bool) -> Result<()> {
    crate::app_code_aars::check_inputs(app, has_pack)?;
    let langs = detect_all_for(app, Host::Android)?;
    if langs.is_empty() {
        return Ok(());
    }
    let file = langs[0].0.file_name();
    if has_pack {
        return Err(format!(
            "Android cannot use {file} with a prebuilt host pack yet; build from an Exact checkout or an installed toolchain with android-builder without --host-pack."
        ));
    }
    let manifest_json = if app.join("app.json").is_file() {
        let manifest = contract::Manifest::read(app)?;
        exact_library_build::grants(&manifest.json)?;
        manifest.json
    } else {
        serde_json::Value::Null
    };
    exact_library_build::check_service_grants(app, &manifest_json, Host::Android)?;
    let contract_sources = exact_core_plan::app_sources(plan);
    let exported: Vec<String> = exact_library_build::check_all_sources(
        app,
        exact_library_build::Host::Android,
        &contract_sources,
    )?
    .into_iter()
    .flat_map(|(_, srcs)| srcs)
    .collect();
    if langs.iter().any(|(l, _)| *l == Language::Kotlin) {
        check_kotlin_tools()?;
    }
    if langs.iter().any(|(l, _)| *l == Language::Swift) {
        exact_library_build::check_swift_android_tools()?;
    }
    let mut remaining = contract_sources;
    remaining.retain(|name| !exported.contains(name));
    if !remaining.is_empty() && !app.join("app.ts").is_file() && !has_rust_module_queries(app)? {
        let export_form = langs[0].0.export_hint();
        return Err(format!(
            "Android cannot answer {}; add them to {export_form} in {file} or export them from app.ts.",
            remaining.join(", ")
        ));
    }
    Ok(())
}

fn kotlin_folders(app: &Path, found: &[(Language, PathBuf)]) -> Vec<PathBuf> {
    found
        .iter()
        .filter(|(lang, _)| *lang == Language::Kotlin)
        .map(|(_, path)| exact_library_build::library_work(app, path).join("kotlin"))
        .collect()
}

fn kotlin_folder(folders: &[PathBuf]) -> Option<PathBuf> {
    match folders {
        [] => None,
        [one] => Some(one.clone()),
        _ => Some(PathBuf::from("kotlin-libraries")),
    }
}

/// Build-time summary of compiled app code for `android/hybrid/build.sh`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub has_app_code: bool,
    pub kotlin: Option<PathBuf>,
    pub needs_ts: bool,
    pub sends_http: bool,
    pub plain_http: bool,
    pub services: exact_library_build::ServicesNeed,
}

pub fn info(app: &Path, plan: &Plan, has_collection: bool, has_pack: bool) -> Result<Info> {
    let langs = detect_all_for(app, Host::Android)?;
    if langs.is_empty() {
        crate::app_code_aars::check_inputs(app, has_pack)?;
        return Ok(Info {
            has_app_code: false,
            kotlin: None,
            needs_ts: exact_core_plan::has_app_sources(plan),
            sends_http: false,
            plain_http: false,
            services: exact_library_build::ServicesNeed::default(),
        });
    }
    check_android(app, plan, has_collection, has_pack)?;
    let config = crate::hybrid_verify::app_config(app)?;
    let exported = sources(app)?;
    let has_app_code = exact_core_plan::app_source_names(plan)
        .any(|name| exported.iter().any(|own| own == name))
        || (exact_core_plan::has_app_sources(plan)
            && exact_library_build::uses_direct(app, exact_library_build::Host::Android));
    let has_remaining =
        exact_core_plan::app_source_names(plan).any(|name| !exported.iter().any(|own| own == name));
    let needs_ts =
        has_remaining && (app.join("app.ts").is_file() || !has_rust_module_queries(app)?);
    let services = if has_app_code {
        exact_library_build::services_need(app, &config, exact_library_build::Host::Android)
    } else {
        exact_library_build::ServicesNeed::default()
    };
    Ok(Info {
        has_app_code,
        kotlin: if has_app_code {
            kotlin_folder(&kotlin_folders(app, &langs))
        } else {
            None
        },
        needs_ts,
        sends_http: has_app_code && exact_library_build::sends(&config),
        plain_http: has_app_code && exact_library_build::plain_http(&config)? != PlainHttp::NONE,
        services,
    })
}

fn version_key(name: &str) -> Vec<u32> {
    name.split(|c: char| !c.is_ascii_digit())
        .filter_map(|p| p.parse().ok())
        .collect()
}

fn find_sdk_jar(subdir: &str, prefix: &str, rel: &str) -> Result<PathBuf> {
    let sdk = exact_toolchain_api::android_sdk::root()
        .ok_or("Android SDK is missing; set ANDROID_HOME to the SDK directory")?;
    let mut jars: Vec<(Vec<u32>, PathBuf)> = fs::read_dir(sdk.join(subdir))
        .map_err(|e| format!("read {subdir}: {e}"))?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name();
            let ver = name.to_str()?.strip_prefix(prefix)?;
            let key = version_key(ver);
            let jar = e.path().join(rel);
            (!key.is_empty() && jar.is_file()).then_some((key, jar))
        })
        .collect();
    jars.sort_by(|(a, _), (b, _)| a.cmp(b));
    jars.pop()
        .map(|(_, jar)| jar)
        .ok_or_else(|| format!("missing {subdir}/{prefix}*/{rel} under {}", sdk.display()))
}

pub fn find_d8_jar() -> Result<PathBuf> {
    find_sdk_jar("build-tools", "", "lib/d8.jar")
}

pub fn find_android_jar() -> Result<PathBuf> {
    find_sdk_jar("platforms", "android-", "android.jar")
}

pub(crate) fn plain_http(app: &Path, config: &serde_json::Value) -> Result<PlainHttp> {
    if !present(app) {
        return Ok(PlainHttp::NONE);
    }
    exact_library_build::plain_http(config)
}

pub(crate) fn sends_http(app: &Path, config: &serde_json::Value) -> bool {
    present(app) && exact_library_build::sends(config)
}

/// The files that the last development libraries in `work` were compiled from.
pub fn files(app: &Path, work: &Path, target: &str) -> Vec<PathBuf> {
    Package {
        app,
        root: work,
        work,
        target,
        crate_type: CrateType::StaticLib,
        env: &[],
        plans: None,
    }
    .built_files(false)
}

fn ndk_bin() -> Result<PathBuf> {
    let sdk = exact_toolchain_api::android_sdk::root()
        .ok_or("Android SDK is missing; set ANDROID_HOME to the SDK directory")?;
    let host = match std::env::consts::OS {
        "windows" => "windows-x86_64",
        "macos" => "darwin-x86_64",
        _ => "linux-x86_64",
    };
    let ndk = exact_toolchain_api::android_sdk::hybrid_ndk(&sdk);
    let bin = ndk.join(format!("toolchains/llvm/prebuilt/{host}/bin"));
    if !bin.is_dir() {
        return Err(format!("Android NDK tools missing at {}", bin.display()));
    }
    Ok(bin)
}

fn android_abi(target: &str) -> Option<(&'static str, u32)> {
    match target {
        "aarch64-linux-android" => Some(("aarch64-linux-android", 16384)),
        "armv7-linux-androideabi" => Some(("armv7a-linux-androideabi", 16384)),
        _ => None,
    }
}

pub fn c_headers(app: &Path, target: Option<&str>, api_level: u32) -> Vec<PathBuf> {
    if !app.join("app.c").is_file() && !app.join("app.cpp").is_file() {
        return Vec::new();
    }
    let Ok(root) = crate::workspace() else {
        return Vec::new();
    };
    let target = target.unwrap_or("aarch64-linux-android");
    let lower = target.replace('-', "_");
    let cc = android_abi(target)
        .and_then(|(prefix, _)| {
            ndk_bin()
                .ok()
                .map(|bin| bin.join(format!("{prefix}{api_level}-clang")))
        })
        .filter(|p| p.is_file())
        .and_then(|p| p.to_str().map(|s| (format!("CC_{lower}"), s.to_owned())));
    let env: Vec<_> = cc.iter().map(|(k, v)| (&k[..], &v[..])).collect();
    let mut out = exact_library_build::c_headers(app, &root, target, &env);
    out.extend(exact_library_build::cpp_headers(app, &root, target, &env));
    out
}

/// Compiles app code into a stripped shared library at `out_so` exporting only
/// `exact_app_libraries`, using an explicit Exact SDK/checkout root.
pub fn build_with_root(
    app: &Path,
    root: &Path,
    work: &Path,
    target: &str,
    api_level: u32,
    release: bool,
    out_so: &Path,
) -> Result<Vec<PathBuf>> {
    build_with_root_unstripped(app, root, work, target, api_level, release, out_so, None)
}

/// Like [`build_with_root`], also copying the unstripped ELF (with `.symtab` and `.debug_line`)
/// to `unstripped_out` when requested, for Play debug metadata and symbol bundles.
#[allow(clippy::too_many_arguments)]
pub fn build_with_root_unstripped(
    app: &Path,
    root: &Path,
    work: &Path,
    target: &str,
    api_level: u32,
    release: bool,
    out_so: &Path,
    unstripped_out: Option<&Path>,
) -> Result<Vec<PathBuf>> {
    let lock = exact_library_build::lock_work(work)?;
    let found = detect_all_for(app, Host::Android)?;
    if found.is_empty() {
        return Err(format!("compiled app code is missing in {}", app.display()));
    }
    let langs: Vec<Language> = found.iter().map(|(l, _)| *l).collect();
    let label: Vec<_> = langs.iter().map(|l| l.file_name()).collect();
    let file_label = label.join(", ");
    let config = crate::hybrid_verify::app_config(app)?;
    let expected = sources(app)?;
    let symbols = exact_library_build::entry_symbols(&langs);
    let entry = exact_library_build::write_entry(work, &config, &symbols, &expected)?;
    let map = work.join("exports.map");
    exact_library_build::write_changed(
        &map,
        &format!("{{\n  global: {EXPORT};\n  local: *;\n}};\n"),
    )?;
    if let Some(parent) = out_so.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }

    let (clang, ar, strip, objcopy, lld, page_size) =
        if let Some((clang_prefix, page_size)) = android_abi(target) {
            let bin = ndk_bin()?;
            let clang = bin.join(format!("{clang_prefix}{api_level}-clang"));
            if !clang.is_file() {
                return Err(format!(
                    "Android NDK compiler missing at {}",
                    clang.display()
                ));
            }
            (
                clang,
                Some(bin.join("llvm-ar")),
                Some(bin.join("llvm-strip")),
                Some(bin.join("llvm-objcopy")),
                Some(bin.join("ld.lld")),
                Some(page_size),
            )
        } else {
            (PathBuf::from("clang"), None, None, None, None, None)
        };

    let lower = target.replace('-', "_");
    let upper = lower.to_ascii_uppercase();
    let mut tools = Vec::new();
    if let Some(ar) = &ar {
        let text = |path: &Path| path.to_str().map(str::to_owned).ok_or("non-UTF-8 NDK path");
        let cxx = clang.with_file_name(
            clang
                .file_name()
                .and_then(|s| s.to_str())
                .map(|s| format!("{s}++"))
                .unwrap_or_else(|| "clang++".to_owned()),
        );
        tools = vec![
            (format!("CARGO_TARGET_{upper}_LINKER"), text(&clang)?),
            (format!("CC_{lower}"), text(&clang)?),
            (format!("CXX_{lower}"), text(&cxx)?),
            (format!("AR_{lower}"), text(ar)?),
            ("ANDROID_API_LEVEL".to_owned(), api_level.to_string()),
        ];
    }
    let plans = if langs.iter().any(|l| l.needs_plans()) {
        Some(contract::app_code_plans(app, None, Some("android"))?)
    } else {
        None
    };
    let env: Vec<_> = tools.iter().map(|(k, v)| (&k[..], &v[..])).collect();
    let built_all = Package {
        app,
        root,
        work,
        target,
        crate_type: CrateType::StaticLib,
        env: &env,
        plans: plans.as_ref(),
    }
    .build_all_with_lock(release, &lock)?;
    let folders = kotlin_folders(app, &found);
    if folders.len() > 1 {
        crate::app_code_aars::combine(work, &kotlin_folder(&folders).unwrap(), &folders)?;
    }

    let mut all_files = Vec::new();
    let mut all_flags = Vec::new();
    let mut link_inputs = Vec::with_capacity(built_all.len());
    let multi = built_all.len() > 1;
    for ((lang, built), symbol) in built_all.into_iter().zip(&symbols) {
        all_files.extend(built.files);
        all_flags.extend(built.link_flags);
        if multi {
            if let (Some(lld_bin), Some(copy_bin)) = (
                lld.as_ref().filter(|p| p.is_file()),
                objcopy.as_ref().filter(|p| p.is_file()),
            ) {
                let reloc = work.join(format!("app_code_{symbol}.o"));
                let mut ld = Command::new(lld_bin);
                ld.arg("-r");
                // Swift metadata (`swift5_*`) is retained by `swiftrt.o` at final link time.
                if lang != Language::Swift {
                    ld.arg("--gc-sections");
                }
                ld.args(["-u", symbol])
                    .arg(&built.library)
                    .arg("-o")
                    .arg(&reloc);
                exact_library_build::run(ld, &format!("isolate {}", lang.file_name()))?;
                let mut copy = Command::new(copy_bin);
                copy.arg(format!("--keep-global-symbol={}", symbol))
                    .arg(&reloc);
                exact_library_build::run(copy, &format!("localize {}", lang.file_name()))?;
                link_inputs.push(reloc);
                continue;
            }
        }
        link_inputs.push(built.library);
    }

    let unstripped = work.join(format!("unstripped-{target}.so"));
    let mut link = Command::new(&clang);
    if let Some(page_size) = page_size {
        link.args([
            "-shared",
            if release { "-O2" } else { "-O0" },
            "-g1",
            "-Wl,--gc-sections",
            &format!("-Wl,--version-script={}", map.display()),
            &format!("-Wl,-z,max-page-size={page_size}"),
            "-Wl,--build-id=sha1",
            "-Wl,--exclude-libs,ALL",
            "-Wl,--as-needed",
        ]);
        if langs.contains(&Language::Swift) {
            link.arg("-Wl,-z,defs");
        }
        link.arg(&entry)
            .args(&link_inputs)
            .args(&all_flags)
            .args(["-lm", "-ldl", "-llog", "-o"])
            .arg(&unstripped);
    } else if target.contains("apple-darwin") {
        link.args([
            "-dynamiclib",
            "-Wl,-dead_strip",
            &format!("-Wl,-exported_symbol,_{EXPORT}"),
        ])
        .arg(&entry)
        .args(&link_inputs)
        .args(&all_flags)
        .args(["-o"])
        .arg(out_so);
    } else {
        link.args([
            "-shared",
            "-Wl,--gc-sections",
            &format!("-Wl,--version-script={}", map.display()),
            "-Wl,--exclude-libs,ALL",
        ])
        .arg(&entry)
        .args(&link_inputs)
        .args(&all_flags)
        .args(["-lm", "-ldl", "-lpthread", "-o"])
        .arg(out_so);
    }
    exact_library_build::run(link, &format!("link {file_label}"))?;

    if let Some(dest) = unstripped_out {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let src = if page_size.is_some() {
            &unstripped
        } else {
            out_so
        };
        fs::copy(src, dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    }
    if let Some(strip) = strip {
        if strip.is_file() {
            let mut cmd = Command::new(&strip);
            cmd.args(["--strip-all", "-o"]).arg(out_so).arg(&unstripped);
            exact_library_build::run(cmd, &format!("strip {file_label}"))?;
        } else {
            fs::copy(&unstripped, out_so).map_err(|e| format!("{}: {e}", out_so.display()))?;
        }
    }
    if langs.contains(&Language::Swift) {
        // The linker can discard ICU even when Foundation autolinks it.
        let size = fs::metadata(out_so)
            .map_err(|e| format!("{}: {e}", out_so.display()))?
            .len();
        eprintln!(
            "note: Android app code including Swift ({target}) is {size} bytes after linking."
        );
    }
    Ok(all_files)
}

/// Compiles app code into a stripped shared library at `out_so` exporting only
/// `exact_app_libraries`, and returns the files that it was compiled from. Does not compile any part
/// of the Android host.
pub fn build(
    app: &Path,
    work: &Path,
    target: &str,
    api_level: u32,
    release: bool,
    out_so: &Path,
) -> Result<Vec<PathBuf>> {
    build_unstripped(app, work, target, api_level, release, out_so, None)
}

pub fn build_unstripped(
    app: &Path,
    work: &Path,
    target: &str,
    api_level: u32,
    release: bool,
    out_so: &Path,
    unstripped_out: Option<&Path>,
) -> Result<Vec<PathBuf>> {
    let root = crate::workspace()?;
    build_with_root_unstripped(
        app,
        &root,
        work,
        target,
        api_level,
        release,
        out_so,
        unstripped_out,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(contract: &str) -> Plan {
        contract::compile(contract).expect("contract compiles")
    }

    #[test]
    fn a_module_supplies_the_apk_kotlin_jars() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let hand = root.join("modules/hand");
        fs::create_dir_all(&hand).unwrap();
        fs::write(
            root.join("app.json"),
            r#"{"app":{"name":"Hand","id":"dev.exact.hand"},"packages":["local/hand"]}"#,
        )
        .unwrap();
        fs::write(
            hand.join("module.contract"),
            "module:\n  read deal() -> string\n",
        )
        .unwrap();
        fs::write(
            hand.join("app.kt"),
            "val exactApp = exactExport(::Hand, \"deal\")\n",
        )
        .unwrap();
        let file = root.join("app.contract");
        fs::write(&file, "use deal from \"local/hand\"\ncomponent App:\n  resource card = deal() as shape string\n  view:\n    text card\n").unwrap();
        let plan = contract::compile_path(&file).unwrap();
        let selected = info(root, &plan, false, false).unwrap();
        assert_eq!(
            selected.kotlin.as_deref(),
            Some(Path::new("modules/local/hand/kotlin"))
        );
        fs::write(
            root.join("app.kt"),
            "val exactApp = exactExport(::Hand, \"player\")\n",
        )
        .unwrap();
        assert_eq!(
            info(root, &plan, false, false).unwrap().kotlin.as_deref(),
            Some(Path::new("kotlin-libraries"))
        );
    }

    #[test]
    fn root_manifest_is_checked_without_compiled_code() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        let p = plan("component App:\n  view:\n    text \"Hello\"\n");
        let file = app.join("AndroidManifest.xml");
        fs::write(&file, "<manifest><unknown/></manifest>").unwrap();
        let error = check_android(app, &p, false, false).unwrap_err();
        assert!(
            error.contains("AndroidManifest.xml") && error.contains("unknown"),
            "{error}"
        );
        fs::write(&file, "<manifest/>").unwrap();
        check_android(app, &p, false, false).unwrap();
        assert!(info(app, &p, false, true).is_err());
        let error = check_android(app, &p, false, true).unwrap_err();
        assert!(
            error.contains("AndroidManifest.xml") && error.contains("--host-pack"),
            "{error}"
        );
    }

    #[test]
    fn check_android_allows_combined_features_and_refuses_host_pack_and_conflicts() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("app.rs"),
            "exact_app::export!(Notes: greeting);\n",
        )
        .unwrap();
        let p = plan(
            "component App:\n  resource g = greeting() as shape string\n  view:\n    text g\n",
        );

        // Collections, signed updates, and rust.module.package combine cleanly with app.rs.
        check_android(dir.path(), &p, true, false).unwrap();

        let pack = check_android(dir.path(), &p, false, true).unwrap_err();
        assert!(
            pack.contains("host pack") && pack.contains("checkout"),
            "{pack}"
        );

        fs::write(dir.path().join("delivery.json"), "{}").unwrap();
        check_android(dir.path(), &p, false, false).unwrap();
        fs::remove_file(dir.path().join("delivery.json")).unwrap();

        fs::write(
            dir.path().join("app.json"),
            r#"{"app":{"id":"dev.exact.x","name":"X"},"rust":{"module":{"package":"x"}}}"#,
        )
        .unwrap();
        check_android(dir.path(), &p, false, false).unwrap();

        fs::write(
            dir.path().join("app.json"),
            r#"{"app":{"id":"dev.exact.x","name":"X"},"grants":["net.fetch http://127.0.0.1:4799"]}"#,
        )
        .unwrap();
        check_android(dir.path(), &p, false, false).unwrap();

        let two = plan(
            "component App:\n  resource a = greeting() as shape string\n  resource b = other() as shape string\n  view:\n    text a\n",
        );
        let missing = check_android(dir.path(), &two, false, false).unwrap_err();
        assert!(missing.contains("other"), "{missing}");
        fs::write(
            dir.path().join("app.ts"),
            "export function other() { return \"ok\"; }\n",
        )
        .unwrap();
        check_android(dir.path(), &two, false, false).unwrap();

        // Extra source not declared in Android's plan is allowed, and `info()` skips building or
        // linking compiled app code when Android's plan uses none of its sources.
        let one =
            plan("component App:\n  resource b = other() as shape string\n  view:\n    text b\n");
        check_android(dir.path(), &one, false, false).unwrap();
        let unused = info(dir.path(), &one, false, false).unwrap();
        assert!(!unused.has_app_code && unused.needs_ts);

        // Source exported by both app.rs and app.ts (including via `export *`) is refused.
        fs::write(
            dir.path().join("helpers.ts"),
            "export function greeting() { return \"ts\"; }\nexport function other() { return \"ok\"; }\n",
        )
        .unwrap();
        fs::write(dir.path().join("app.ts"), "export * from './helpers';\n").unwrap();
        let overlap = check_android(dir.path(), &two, false, false).unwrap_err();
        assert!(
            overlap.contains("greeting") && overlap.contains("both"),
            "{overlap}"
        );
        fs::remove_file(dir.path().join("helpers.ts")).unwrap();
        fs::write(
            dir.path().join("app.ts"),
            "export function other() { return \"ok\"; }\n",
        )
        .unwrap();

        // Standalone app.c passes beside app.ts.
        fs::remove_file(dir.path().join("app.rs")).unwrap();
        fs::write(dir.path().join("app.c"), "EXACT_EXPORT(App, greeting);\n").unwrap();
        check_android(dir.path(), &two, false, false).unwrap();
        fs::remove_file(dir.path().join("app.c")).unwrap();

        // Direct-only and unused-source + direct app.rs / app.c / app.kt keep has_app_code = true in
        // info() and uses_any() when app.ts imports exact:app, and stay skipped when it does not.
        let kotlin = ["EXACT_JAVA_HOME", "EXACT_KOTLIN_HOME"]
            .iter()
            .all(|home| std::env::var_os(home).is_some_and(|path| !path.is_empty()));
        for (file, header) in [
            (
                "app.rs",
                "exact_app::export!(direct: best);\nfn best() -> f64 { 1.0 }\n",
            ),
            (
                "app.rs",
                "exact_app::export!(Notes: desktopOnly; best);\nfn best() -> f64 { 1.0 }\n",
            ),
            (
                "app.c",
                "EXACT_EXPORT_DIRECT(best);\nstatic double best(void) { return 1.0; }\n",
            ),
            (
                "app.kt",
                "fun best(): Double = 1.0\nval exactApp = exactExport(direct = listOf(\"best\"))\n",
            ),
            (
                "app.kt",
                "fun best(): Double = 1.0\nval exactApp = exactExport(::Notes, \"desktopOnly\", direct = listOf(\"best\"))\n",
            ),
        ] {
            if file == "app.kt" && !kotlin {
                eprintln!("skipped app.kt: this computer names no JDK or Kotlin compiler");
                continue;
            }
            let _ = fs::remove_file(dir.path().join("app.rs"));
            let _ = fs::remove_file(dir.path().join("app.c"));
            let _ = fs::remove_file(dir.path().join("app.kt"));
            fs::write(dir.path().join(file), header).unwrap();
            fs::write(
                dir.path().join("app.ts"),
                "export function other() { return \"ok\"; }\n",
            )
            .unwrap();
            assert!(!uses_any(dir.path(), &one));
            assert!(!info(dir.path(), &one, false, false).unwrap().has_app_code);
            fs::write(
                dir.path().join("app.ts"),
                "import { best } from 'exact:app';\nexport function other() { return String(best()); }\n",
            )
            .unwrap();
            assert!(uses_any(dir.path(), &one));
            let used = info(dir.path(), &one, false, false).unwrap();
            assert!(used.has_app_code && used.needs_ts);
        }

        // SDK and build-tools versions compare numerically.
        assert!(version_key("36.1.0") > version_key("9.0.0"));
        assert!(version_key("android-36-ext17") > version_key("android-36.1"));
        assert!(version_key("android-36.1") > version_key("android-35"));
    }

    #[test]
    fn builds_app_c_shared_library_for_android_exporting_only_exact_app_libraries() {
        let Ok(bin) = ndk_bin() else {
            return;
        };
        let nm = bin.join("llvm-nm");
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("app.json"),
            r#"{"app":{"id":"dev.exact.c","name":"C"},"grants":["net.fetch http://127.0.0.1:4799"]}"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("app.contract"),
            "component App:\n  resource g = greeting() as shape string\n  view:\n    text g\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("app.c"),
            r#"#include "exact_types.h"
typedef struct { int unused; } App;
static void greeting(App *a, exact_call *call) {
    (void)a;
    exact_answer_greeting(call, exact_str_lit("ok"));
}
EXACT_EXPORT(App, greeting);
"#,
        )
        .unwrap();
        let work = tempfile::tempdir().unwrap();
        let out_so = work.path().join("libexact_app_code.so");
        let built_files = build(
            dir.path(),
            work.path(),
            "aarch64-linux-android",
            26,
            true,
            &out_so,
        )
        .unwrap();
        assert!(out_so.is_file());
        let app_c = dir.path().canonicalize().unwrap().join("app.c");
        assert!(
            built_files
                .iter()
                .filter_map(|p| p.canonicalize().ok())
                .any(|p| p == app_c),
            "{built_files:?}"
        );
        let out = Command::new(&nm)
            .args(["--dynamic", "--defined-only", "--format=posix"])
            .arg(&out_so)
            .output()
            .unwrap();
        assert!(out.status.success());
        let stdout = String::from_utf8_lossy(&out.stdout);
        let mut names: Vec<_> = crate::verify::export_names(&stdout).collect();
        names.sort_unstable();
        assert_eq!(names, [EXPORT]);

        // Adding app.rs with a disjoint source links both languages into one `.so` exporting only
        // `exact_app_libraries`.
        fs::write(
            dir.path().join("app.contract"),
            "component App:\n  resource g = greeting() as shape string\n  resource r = fromRust() as shape string\n  view:\n    column:\n      text g\n      text r\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("app.rs"),
            "use exact_app::Error;\n#[derive(Default)]\nstruct R;\nexact_app::export!(R: fromRust);\nimpl R { async fn from_rust(&self) -> Result<String, Error> { Ok(\"r\".into()) } }\n",
        )
        .unwrap();
        let mixed_so = work.path().join("libexact_app_code_mixed.so");
        build(
            dir.path(),
            work.path(),
            "aarch64-linux-android",
            26,
            false,
            &mixed_so,
        )
        .unwrap();
        let out2 = Command::new(&nm)
            .args(["--dynamic", "--defined-only", "--format=posix"])
            .arg(&mixed_so)
            .output()
            .unwrap();
        assert!(out2.status.success());
        let stdout2 = String::from_utf8_lossy(&out2.stdout);
        let mut names2: Vec<_> = crate::verify::export_names(&stdout2).collect();
        names2.sort_unstable();
        assert_eq!(names2, [EXPORT]);
    }

    #[test]
    fn builds_app_cpp_shared_library_for_android_exporting_only_exact_app_libraries() {
        let Ok(bin) = ndk_bin() else {
            return;
        };
        let nm = bin.join("llvm-nm");
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("app.json"),
            r#"{"app":{"id":"dev.exact.cpp","name":"Cpp"},"grants":["net.fetch http://127.0.0.1:4799"]}"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("app.contract"),
            "component App:\n  resource g = greeting() as shape string\n  view:\n    text g\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("app.cpp"),
            r#"#include "exact_types.hpp"
struct App {
    exact::Task<std::string> greeting() { co_return std::string("cpp-ok"); }
};
EXACT_EXPORT(App, greeting);
"#,
        )
        .unwrap();
        let work = tempfile::tempdir().unwrap();
        let out_so = work.path().join("libexact_app_code.so");
        build(
            dir.path(),
            work.path(),
            "aarch64-linux-android",
            26,
            true,
            &out_so,
        )
        .unwrap();
        assert!(out_so.is_file());
        let out = Command::new(&nm)
            .args(["--dynamic", "--defined-only", "--format=posix"])
            .arg(&out_so)
            .output()
            .unwrap();
        assert!(out.status.success());
        let stdout = String::from_utf8_lossy(&out.stdout);
        let mut names: Vec<_> = crate::verify::export_names(&stdout).collect();
        names.sort_unstable();
        assert_eq!(names, [EXPORT]);
    }

    #[test]
    fn builds_app_zig_shared_library_for_android_exporting_only_exact_app_libraries() {
        if !exact_library_build::test_compiler(Language::Zig) {
            return;
        }
        let Ok(bin) = ndk_bin() else {
            return;
        };
        let nm = bin.join("llvm-nm");
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("app.json"),
            r#"{"app":{"id":"dev.exact.zig","name":"Zig"},"grants":["net.fetch http://127.0.0.1:4799"]}"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("app.contract"),
            "component App:\n  resource g = greeting() as shape string\n  view:\n    text g\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("app.zig"),
            r#"const exact = @import("exact_app");
pub const exact_sources = .{"greeting"};
pub const App = struct {
    pub fn greeting(_: *App, call: *exact.Call) void { call.answer("zig-ok"); }
};
"#,
        )
        .unwrap();
        let work = tempfile::tempdir().unwrap();
        let out_so = work.path().join("libexact_app_code.so");
        build(
            dir.path(),
            work.path(),
            "aarch64-linux-android",
            26,
            true,
            &out_so,
        )
        .unwrap();
        assert!(out_so.is_file());
        let out = Command::new(&nm)
            .args(["--dynamic", "--defined-only", "--format=posix"])
            .arg(&out_so)
            .output()
            .unwrap();
        assert!(out.status.success());
        let stdout = String::from_utf8_lossy(&out.stdout);
        let mut names: Vec<_> = crate::verify::export_names(&stdout).collect();
        names.sort_unstable();
        assert_eq!(names, [EXPORT]);
    }

    #[test]
    fn builds_app_laser_shared_library_for_android_exporting_only_exact_app_libraries() {
        if !exact_library_build::test_compiler(Language::Laser) {
            return;
        }
        let Ok(bin) = ndk_bin() else {
            return;
        };
        let nm = bin.join("llvm-nm");
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("app.json"),
            r#"{"app":{"id":"dev.exact.laser","name":"Laser"},"grants":["net.fetch http://127.0.0.1:4799"]}"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("app.contract"),
            "component App:\n  resource g = greeting() as shape string\n  view:\n    text g\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("app.lsr"),
            "use exact_app\nuse exact_types\n\nconst EXACT_SOURCES = \"greeting\"\n\nrecord App:\n\t_unused: u32\n\nfn greeting(edit app: App, call: u64):\n\tanswer_greeting(call, \"laser-ok\")\n",
        )
        .unwrap();
        let work = tempfile::tempdir().unwrap();
        let out_so = work.path().join("libexact_app_code.so");
        build(
            dir.path(),
            work.path(),
            "aarch64-linux-android",
            26,
            true,
            &out_so,
        )
        .unwrap();
        assert!(out_so.is_file());
        let out = Command::new(&nm)
            .args(["--dynamic", "--defined-only", "--format=posix"])
            .arg(&out_so)
            .output()
            .unwrap();
        assert!(out.status.success());
        let stdout = String::from_utf8_lossy(&out.stdout);
        let mut names: Vec<_> = crate::verify::export_names(&stdout).collect();
        names.sort_unstable();
        assert_eq!(names, [EXPORT]);
    }

    #[test]
    fn builds_app_swift_shared_library_for_android_exporting_only_exact_app_libraries() {
        if exact_library_build::check_swift_android_tools().is_err() {
            assert!(
                std::env::var_os("EXACT_REQUIRE_ALL_LANGS").is_none_or(|v| v != "1"),
                "EXACT_REQUIRE_ALL_LANGS=1 requires Swift 6.4.4 Android SDK"
            );
            return;
        }
        let Ok(bin) = ndk_bin() else {
            return;
        };
        let nm = bin.join("llvm-nm");
        let readelf = bin.join("llvm-readelf");
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("app.json"),
            r#"{"app":{"id":"dev.exact.swift","name":"Swift"},"grants":["net.fetch http://127.0.0.1:4799"]}"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("app.contract"),
            "component App:\n  resource g = greeting() as shape string\n  view:\n    text g\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("app.swift"),
            r#"import ExactApp
import ExactTypes
final class App {
  func greeting() async throws -> String { "swift-android-ok" }
}
let exactApp = exactExport(App.self, "greeting")
"#,
        )
        .unwrap();
        let work = tempfile::tempdir().unwrap();
        let out_so = work.path().join("libexact_app_code.so");
        build(
            dir.path(),
            work.path(),
            "aarch64-linux-android",
            29,
            true,
            &out_so,
        )
        .unwrap();
        assert!(out_so.is_file());
        let out = Command::new(&nm)
            .args(["--dynamic", "--defined-only", "--format=posix"])
            .arg(&out_so)
            .output()
            .unwrap();
        assert!(out.status.success());
        let stdout = String::from_utf8_lossy(&out.stdout);
        let mut names: Vec<_> = crate::verify::export_names(&stdout).collect();
        names.sort_unstable();
        assert_eq!(names, [EXPORT]);

        // Static Swift runtime leaves only Android platform NDK libraries in DT_NEEDED.
        let dyn_out = Command::new(&readelf)
            .args(["-d"])
            .arg(&out_so)
            .output()
            .unwrap();
        assert!(dyn_out.status.success());
        let needed_text = String::from_utf8_lossy(&dyn_out.stdout);
        crate::game::check_needed(LIB, &needed_text, &crate::hybrid_verify::native::PLATFORM)
            .unwrap();

        // Also verify `import Foundation` compiles and links cleanly into one self-contained `.so`.
        fs::write(
            dir.path().join("app.swift"),
            r#"import ExactApp
import ExactTypes
import Foundation
final class App {
  func greeting() async throws -> String {
    let locale = Locale(identifier: "de")
    let name = locale.localizedString(forLanguageCode: "ja") ?? "ja"
    let data = Data(name.utf8)
    return "\(name):\(data.count)"
  }
}
let exactApp = exactExport(App.self, "greeting")
"#,
        )
        .unwrap();
        let foundation_so = work.path().join("libexact_app_code_foundation.so");
        build(
            dir.path(),
            work.path(),
            "aarch64-linux-android",
            29,
            true,
            &foundation_so,
        )
        .unwrap();
        assert!(foundation_so.is_file());
        let f_dyn = Command::new(&readelf)
            .args(["-d"])
            .arg(&foundation_so)
            .output()
            .unwrap();
        assert!(f_dyn.status.success());
        crate::game::check_needed(
            LIB,
            &String::from_utf8_lossy(&f_dyn.stdout),
            &crate::hybrid_verify::native::PLATFORM,
        )
        .unwrap();
        assert!(
            fs::metadata(&foundation_so).unwrap().len() > fs::metadata(&out_so).unwrap().len(),
            "Foundation build should be larger than core-only build"
        );
    }

    #[test]
    fn swift_android_all_suite_apps_and_mixed_c_build() {
        if exact_library_build::check_swift_android_tools().is_err() {
            assert!(
                std::env::var_os("EXACT_REQUIRE_ALL_LANGS").is_none_or(|v| v != "1"),
                "EXACT_REQUIRE_ALL_LANGS=1 requires Swift 6.4.4 Android SDK"
            );
            return;
        }
        let Ok(bin) = ndk_bin() else {
            return;
        };
        let root = crate::workspace().unwrap();
        let shared_work = tempfile::tempdir().unwrap();
        let suite_dir = root.join("app-library/suite");
        let mut rows: Vec<PathBuf> = fs::read_dir(&suite_dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.join("app.swift").is_file())
            .collect();
        rows.sort();
        assert!(
            rows.len() >= 20,
            "expected >=20 Swift suite rows, got {}",
            rows.len()
        );

        let cc = bin.join("aarch64-linux-android29-clang");
        let ar = bin.join("llvm-ar");
        let cc_s = cc.display().to_string();
        let ar_s = ar.display().to_string();
        let env = [
            ("CC_aarch64_linux_android", cc_s.as_str()),
            ("AR_aarch64_linux_android", ar_s.as_str()),
            ("ANDROID_API_LEVEL", "29"),
        ];

        for row in &rows {
            let name = row.file_name().unwrap().to_str().unwrap();
            let app_copy = tempfile::tempdir().unwrap();
            for entry in fs::read_dir(row).unwrap().flatten() {
                let p = entry.path();
                if p.is_file() {
                    let fname = entry.file_name();
                    let s = fname.to_string_lossy();
                    // Keep only contract, manifest, assets, and app.swift (exclude other languages).
                    if s == "app.swift"
                        || !s.starts_with("app.")
                        || s == "app.contract"
                        || s == "app.json"
                    {
                        fs::copy(&p, app_copy.path().join(&fname)).unwrap();
                    }
                }
            }
            let plans = contract::app_code_plans(app_copy.path(), None, Some("android"))
                .unwrap_or_else(|e| panic!("plans for suite/{name}: {e}"));
            Package {
                app: app_copy.path(),
                root: &root,
                work: shared_work.path(),
                target: "aarch64-linux-android",
                crate_type: CrateType::StaticLib,
                env: &env,
                plans: Some(&plans),
            }
            .check_all(false)
            .unwrap_or_else(|e| panic!("check_swift_android failed for suite/{name}: {e}"));
        }

        // Mixed app.swift + app.c links cleanly on Android and exports only exact_app_libraries.
        let mixed = tempfile::tempdir().unwrap();
        fs::write(
            mixed.path().join("app.json"),
            r#"{"app":{"id":"dev.exact.swiftc","name":"SwiftC"}}"#,
        )
        .unwrap();
        fs::write(
            mixed.path().join("app.contract"),
            "component App:\n  resource a = fromSwift() as shape string\n  resource b = fromC() as shape string\n  view:\n    column:\n      text a\n      text b\n",
        )
        .unwrap();
        fs::write(
            mixed.path().join("app.swift"),
            "import ExactApp\nfinal class S { func fromSwift() -> String { \"s\" } }\nlet exactApp = exactExport(S.self, \"fromSwift\")\n",
        )
        .unwrap();
        fs::write(
            mixed.path().join("app.c"),
            r#"#include "exact_types.h"
typedef struct { int unused; } CApp;
static void fromC(CApp *app, exact_call *call) {
  (void)app;
  exact_answer_fromC(call, (exact_str){"c", 1});
}
EXACT_EXPORT(CApp, fromC);
"#,
        )
        .unwrap();
        let mixed_so = shared_work.path().join("libmixed_swift_c.so");
        build(
            mixed.path(),
            shared_work.path(),
            "aarch64-linux-android",
            29,
            true,
            &mixed_so,
        )
        .unwrap();
        let out = Command::new(bin.join("llvm-nm"))
            .args(["--dynamic", "--defined-only", "--format=posix"])
            .arg(&mixed_so)
            .output()
            .unwrap();
        assert!(out.status.success());
        let stdout = String::from_utf8_lossy(&out.stdout);
        let mut names: Vec<_> = crate::verify::export_names(&stdout).collect();
        names.sort_unstable();
        assert_eq!(names, [EXPORT]);
    }

    #[test]
    fn refuses_app_blood_on_android_with_actionable_sentence() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("app.json"),
            r#"{"app":{"id":"dev.exact.blood","name":"Blood"}}"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("app.contract"),
            "component App:\n  resource g = greeting() as shape string\n  view:\n    text g\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("app.blood"),
            "namespace app\npub const EXACT_SOURCES: str = \"greeting\"\n",
        )
        .unwrap();
        let p = plan(
            "component App:\n  resource g = greeting() as shape string\n  view:\n    text g\n",
        );
        let err = check_android(dir.path(), &p, false, false).unwrap_err();
        assert!(
            err.contains("Blood 0.0.28") && err.contains("Android"),
            "{err}"
        );
    }

    #[test]
    fn multi_language_compiled_apps_combine_on_android_and_refuse_blood() {
        let p = plan(
            "component App:\n  resource a = fromRs() as shape string\n  resource b = fromLang() as shape string\n  view:\n    column:\n      text a\n      text b\n",
        );
        for (file, code) in [
            ("app.cpp", "EXACT_EXPORT(App, fromLang);\n"),
            ("app.zig", "pub const exact_sources = .{\"fromLang\"};\n"),
            ("app.lsr", "const EXACT_SOURCES = \"fromLang\"\n"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            fs::write(
                dir.path().join("app.json"),
                r#"{"app":{"id":"dev.exact.and.mix","name":"AndMix"},"rust":{"module":{"package":"x"}}}"#,
            )
            .unwrap();
            fs::write(dir.path().join("delivery.json"), "{}").unwrap();
            fs::write(
                dir.path().join("app.rs"),
                "exact_app::export!(RsApp: fromRs);\n",
            )
            .unwrap();
            fs::write(dir.path().join(file), code).unwrap();
            check_android(dir.path(), &p, true, false).unwrap_or_else(|e| panic!("{file}: {e}"));
            let st = info(dir.path(), &p, true, false).unwrap();
            assert!(st.has_app_code && !st.needs_ts, "{file}: {st:?}");
        }
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("app.rs"),
            "exact_app::export!(RsApp: fromRs);\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("app.blood"),
            "namespace app\npub const EXACT_SOURCES: str = \"fromLang\"\n",
        )
        .unwrap();
        let err = check_android(dir.path(), &p, true, false).unwrap_err();
        assert!(
            err.contains("Blood 0.0.28") && err.contains("Android"),
            "{err}"
        );
    }
}
