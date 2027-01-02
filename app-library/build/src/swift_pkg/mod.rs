//! Swift package resolution (`Package.swift` beside `app.swift` or `code.swift.packages` in
//! `app.json`), system framework flags, and `code.swift` configuration loading (LLP 1279 D6).

mod pif;

use crate::{cached, fingerprint, run, write_changed};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) use pif::framework_is_static;

/// One SwiftPM package dependency from `code.swift.packages` or `<app>/Package.swift`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SwiftPackageDep {
    Local {
        path: PathBuf,
        products: Vec<String>,
    },
    Remote {
        url: String,
        requirement: SwiftVersionReq,
        products: Vec<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SwiftVersionReq {
    From(String),
    Exact(String),
    Branch(String),
    Revision(String),
}

impl SwiftVersionReq {
    pub(crate) fn to_swift_decl(&self) -> String {
        match self {
            Self::From(v) => format!("from: {v:?}"),
            Self::Exact(v) => format!("exact: {v:?}"),
            Self::Branch(b) => format!("branch: {b:?}"),
            Self::Revision(r) => format!("revision: {r:?}"),
        }
    }
}

/// Parsed `code.swift` settings from `<app>/app.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SwiftConfig {
    pub(crate) sources: Vec<PathBuf>,
    pub(crate) packages: Vec<SwiftPackageDep>,
    pub(crate) frameworks: Vec<String>,
    pub(crate) archives: Vec<PathBuf>,
    pub(crate) system_libs: Vec<String>,
    pub(crate) flags: Vec<String>,
    pub(crate) watch: Vec<PathBuf>,
}

/// Resolved SwiftPM build outputs and link flags for `swiftc` and the Apple linker.
#[derive(Clone, Debug, Default)]
pub(crate) struct ResolvedSwiftDeps {
    pub(crate) swiftc_flags: Vec<String>,
    pub(crate) archives: Vec<PathBuf>,
    pub(crate) link_flags: Vec<String>,
    pub(crate) resource_bundles: Vec<PathBuf>,
    pub(crate) frameworks: Vec<PathBuf>,
    pub(crate) watch_files: Vec<PathBuf>,
}

/// Loads `code.swift` (plus matching `macos`/`ios`/`watchos` override) from `<app>/app.json`.
pub(crate) fn load_swift_config(app: &Path, target: &str) -> Result<SwiftConfig, String> {
    let app_canon = app.canonicalize().unwrap_or_else(|_| app.to_path_buf());
    let mut cfg = SwiftConfig::default();

    let manifest_path = crate::code_config::manifest_path(&app_canon);
    if manifest_path.is_file() {
        let text = fs::read_to_string(&manifest_path)
            .map_err(|e| format!("{}: {e}", manifest_path.display()))?;
        let json: Value = serde_json::from_str(&text)
            .map_err(|e| format!("{} could not be parsed: {e}", manifest_path.display()))?;
        if let Some(section) = json.pointer("/code/swift") {
            let obj = section
                .as_object()
                .ok_or_else(|| "app.json: `code.swift` must be an object.".to_owned())?;
            cfg.watch.push(manifest_path);
            merge_swift_layer(&app_canon, "swift", obj, &mut cfg)?;
            let host_key = if target.ends_with("-darwin") {
                Some("macos")
            } else if target.contains("-watchos") {
                Some("watchos")
            } else if target.contains("-ios") {
                Some("ios")
            } else if target.contains("android") {
                Some("android")
            } else if target.starts_with("wasm32") {
                Some("web")
            } else if target.contains("linux") {
                Some("linux")
            } else if target.contains("windows") {
                Some("windows")
            } else {
                None
            };
            if let Some(hk) = host_key {
                if let Some(sub) = obj.get(hk) {
                    let sub_obj = sub
                        .as_object()
                        .ok_or_else(|| format!("app.json: `code.swift.{hk}` must be an object."))?;
                    merge_swift_layer(&app_canon, &format!("swift.{hk}"), sub_obj, &mut cfg)?;
                }
            }
        }
    }

    // Also pick up a sibling `Package.swift` directly beside `app.swift`.
    let pkg_swift = app_canon.join("Package.swift");
    if pkg_swift.is_file() {
        cfg.watch.push(pkg_swift.clone());
        let resolved_lock = app_canon.join("Package.resolved");
        if resolved_lock.is_file() {
            cfg.watch.push(resolved_lock);
        }
        for dep in parse_sibling_package_swift(&app_canon)? {
            if !cfg.packages.contains(&dep) {
                cfg.packages.push(dep);
            }
        }
    }

    let dedup: BTreeSet<PathBuf> = cfg.watch.into_iter().collect();
    cfg.watch = dedup.into_iter().collect();
    Ok(cfg)
}

fn merge_swift_layer(
    app: &Path,
    ctx: &str,
    obj: &serde_json::Map<String, Value>,
    out: &mut SwiftConfig,
) -> Result<(), String> {
    if let Some(sources) = obj.get("sources") {
        let arr = sources.as_array().ok_or_else(|| {
            format!("app.json: `code.{ctx}.sources` must be a list of file paths.")
        })?;
        for item in arr {
            let rel = item.as_str().ok_or_else(|| {
                format!("app.json: `code.{ctx}.sources` entries must be strings.")
            })?;
            let path = resolve_file(app, rel, &format!("code.{ctx}.sources"))?;
            if !out.sources.contains(&path) {
                out.sources.push(path.clone());
            }
            out.watch.push(path);
        }
    }
    if let Some(pkgs) = obj.get("packages") {
        let arr = pkgs.as_array().ok_or_else(|| {
            format!("app.json: `code.{ctx}.packages` must be a list of Swift package entries.")
        })?;
        for item in arr {
            let dep = parse_package_entry(app, item, &format!("code.{ctx}.packages"))?;
            if let SwiftPackageDep::Local { ref path, .. } = dep {
                out.watch.push(path.join("Package.swift"));
            }
            if !out.packages.contains(&dep) {
                out.packages.push(dep);
            }
        }
    }
    if let Some(fws) = obj.get("frameworks") {
        let arr = fws.as_array().ok_or_else(|| {
            format!("app.json: `code.{ctx}.frameworks` must be a list of framework names.")
        })?;
        for item in arr {
            let raw = item.as_str().ok_or_else(|| {
                format!("app.json: `code.{ctx}.frameworks` entries must be strings.")
            })?;
            let fw = raw.trim().strip_suffix(".framework").unwrap_or(raw.trim());
            if fw.is_empty() {
                return Err(format!(
                    "app.json: `code.{ctx}.frameworks` cannot contain empty names."
                ));
            }
            if !out.frameworks.iter().any(|x| x == fw) {
                out.frameworks.push(fw.to_owned());
            }
        }
    }
    if let Some(libs) = obj.get("libraries") {
        let arr = libs
            .as_array()
            .ok_or_else(|| format!("app.json: `code.{ctx}.libraries` must be a list."))?;
        for item in arr {
            let spec = item.as_str().ok_or_else(|| {
                format!("app.json: `code.{ctx}.libraries` entries must be strings.")
            })?;
            let s = spec.trim();
            if s.is_empty() {
                return Err(format!(
                    "app.json: `code.{ctx}.libraries` cannot contain empty entries."
                ));
            }
            if let Some(fw) = s.strip_suffix(".framework") {
                if !out.frameworks.iter().any(|x| x == fw) {
                    out.frameworks.push(fw.to_owned());
                }
            } else if s.ends_with(".a") || s.ends_with(".o") || s.contains('/') {
                let path = resolve_file(app, s, &format!("code.{ctx}.libraries"))?;
                if !out.archives.contains(&path) {
                    out.archives.push(path.clone());
                }
                out.watch.push(path);
            } else if !out.system_libs.iter().any(|x| x == s) {
                out.system_libs.push(s.to_owned());
            }
        }
    }
    if let Some(flags) = obj.get("flags") {
        let arr = flags
            .as_array()
            .ok_or_else(|| format!("app.json: `code.{ctx}.flags` must be a list of strings."))?;
        for item in arr {
            let f = item
                .as_str()
                .ok_or_else(|| format!("app.json: `code.{ctx}.flags` entries must be strings."))?;
            if f.is_empty() || f.contains('\0') {
                return Err(format!(
                    "app.json: `code.{ctx}.flags` cannot contain empty or NUL flags."
                ));
            }
            out.flags.push(f.to_owned());
        }
    }
    // Validate `entitlements` and `infoPlist` shapes here so `exact check` catches mistakes early.
    for key in ["entitlements", "infoPlist"] {
        if let Some(val) = obj.get(key) {
            let map = val.as_object().ok_or_else(|| {
                format!("app.json: `code.{ctx}.{key}` must be an object of plist values.")
            })?;
            validate_plist_map(map, &format!("code.{ctx}.{key}"))?;
        }
    }
    Ok(())
}

fn validate_plist_map(map: &serde_json::Map<String, Value>, ctx: &str) -> Result<(), String> {
    for (k, v) in map {
        if k.trim().is_empty() {
            return Err(format!("app.json: `{ctx}` cannot contain an empty key."));
        }
        validate_plist_value(v, &format!("{ctx}.{k}"))?;
    }
    Ok(())
}

fn validate_plist_value(val: &Value, ctx: &str) -> Result<(), String> {
    match val {
        Value::Null => Err(format!("app.json: `{ctx}` cannot be null.")),
        Value::Bool(_) | Value::Number(_) => Ok(()),
        Value::String(s) => validate_xml_string(s, ctx),
        Value::Array(items) => {
            for item in items {
                validate_plist_value(item, ctx)?;
            }
            Ok(())
        }
        Value::Object(map) => {
            if map.len() == 1 {
                if let Some(env_val) = map.get("env") {
                    let ok = env_val.as_str().is_some_and(|s| !s.trim().is_empty());
                    if !ok {
                        return Err(format!(
                            "app.json: `{ctx}.env` must be a non-empty environment variable name."
                        ));
                    }
                    return Ok(());
                }
            }
            validate_plist_map(map, ctx)
        }
    }
}

fn validate_xml_string(s: &str, ctx: &str) -> Result<(), String> {
    for code in s.chars().map(u32::from) {
        let allowed = matches!(
            code,
            0x09 | 0x0A | 0x0D | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF
        );
        if !allowed {
            return Err(format!(
                "app.json: `{ctx}` contains U+{code:04X}, which XML 1.0 forbids in property lists."
            ));
        }
    }
    Ok(())
}

fn resolve_file(app: &Path, rel: &str, field: &str) -> Result<PathBuf, String> {
    let joined = app.join(rel);
    let canon = joined.canonicalize().map_err(|_| {
        format!("app.json: `{field}` names `{rel}`, which does not exist beside app.contract.")
    })?;
    if !canon.is_file() {
        return Err(format!(
            "app.json: `{field}` names `{rel}`, which is not a file."
        ));
    }
    Ok(canon)
}

fn parse_package_entry(app: &Path, item: &Value, field: &str) -> Result<SwiftPackageDep, String> {
    if let Some(rel) = item.as_str() {
        let dir = resolve_swift_package_dir(app, rel, field)?;
        return Ok(SwiftPackageDep::Local {
            path: dir,
            products: Vec::new(),
        });
    }
    let map = item.as_object().ok_or_else(|| {
        format!("app.json: `{field}` entries must be a local package path or a package object.")
    })?;
    let products: Vec<String> = match map.get("products") {
        None => Vec::new(),
        Some(v) => {
            let arr = v.as_array().ok_or_else(|| {
                format!("app.json: `{field}` `products` must be a list of names.")
            })?;
            arr.iter()
                .map(|p| {
                    p.as_str()
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .ok_or_else(|| {
                            format!(
                                "app.json: `{field}` `products` entries must be non-empty strings."
                            )
                        })
                })
                .collect::<Result<_, _>>()?
        }
    };
    if let Some(rel) = map.get("path").and_then(Value::as_str) {
        let dir = resolve_swift_package_dir(app, rel, field)?;
        return Ok(SwiftPackageDep::Local {
            path: dir,
            products,
        });
    }
    if let Some(url) = map.get("url").and_then(Value::as_str) {
        if url.trim().is_empty() {
            return Err(format!(
                "app.json: `{field}` package `url` cannot be empty."
            ));
        }
        let req = if let Some(v) = map.get("from").and_then(Value::as_str) {
            SwiftVersionReq::From(v.to_owned())
        } else if let Some(v) = map.get("exact").and_then(Value::as_str) {
            SwiftVersionReq::Exact(v.to_owned())
        } else if let Some(v) = map.get("branch").and_then(Value::as_str) {
            SwiftVersionReq::Branch(v.to_owned())
        } else if let Some(v) = map.get("revision").and_then(Value::as_str) {
            SwiftVersionReq::Revision(v.to_owned())
        } else {
            return Err(format!(
                "app.json: remote Swift package `{url}` in `{field}` must set one of `from`, `exact`, `branch`, or `revision`."
            ));
        };
        if products.is_empty() {
            return Err(format!(
                "app.json: remote Swift package `{url}` in `{field}` must list `products` to link."
            ));
        }
        return Ok(SwiftPackageDep::Remote {
            url: url.to_owned(),
            requirement: req,
            products,
        });
    }
    Err(format!(
        "app.json: `{field}` package object must set either `path` or `url`."
    ))
}

fn resolve_swift_package_dir(app: &Path, rel: &str, field: &str) -> Result<PathBuf, String> {
    let joined = app.join(rel);
    let canon = joined.canonicalize().map_err(|_| {
        format!("app.json: `{field}` names `{rel}`, which does not exist beside app.contract.")
    })?;
    if !canon.is_dir() || !canon.join("Package.swift").is_file() {
        return Err(format!(
            "app.json: `{field}` names `{rel}`, which does not contain a Package.swift."
        ));
    }
    Ok(canon)
}

fn dump_package_json_with(pkg_dir: &Path, swift_bin: Option<&Path>) -> Result<Value, String> {
    let mut cmd = if let Some(bin) = swift_bin {
        let mut c = Command::new(bin);
        c.args(["package", "--package-path"]);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = Command::new("xcrun");
        c.args(["swift", "package", "--package-path"]);
        c
    } else {
        let tc = crate::swift_sdk::find_swift_org_toolchain(&[], false)?;
        let mut c = Command::new(&tc.swift);
        c.args(["package", "--package-path"]);
        c
    };
    #[cfg(windows)]
    {
        if let Ok(tc) = crate::swift_sdk::find_swift_org_toolchain(&[], false) {
            if let Ok(sdk) = crate::swift_sdk::find_windows_swift_sdk(&tc, &[]) {
                cmd.env("SDKROOT", &sdk);
            }
            let rt_bins = crate::swift_sdk::find_windows_swift_runtime_bins(&tc, &[]);
            if !rt_bins.is_empty() {
                let mut merged = std::ffi::OsString::new();
                for d in &rt_bins {
                    merged.push(d);
                    merged.push(";");
                }
                if let Some(cur) = std::env::var_os("PATH") {
                    merged.push(cur);
                }
                cmd.env("PATH", merged);
            }
        }
    }
    let clean_pkg = crate::c::msvc_path(pkg_dir);
    let out = cmd
        .arg(&clean_pkg)
        .arg("dump-package")
        .output()
        .map_err(|e| format!("swift package dump-package ({}): {e}", pkg_dir.display()))?;
    if !out.status.success() {
        return Err(format!(
            "parse {}:\n{}",
            pkg_dir.join("Package.swift").display(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("parse dump-package JSON for {}: {e}", pkg_dir.display()))
}

fn dump_package_json(pkg_dir: &Path) -> Result<Value, String> {
    dump_package_json_with(pkg_dir, None)
}

/// Parses `<app>/Package.swift` via `swift package dump-package` so authors can declare Swift
/// dependencies in a standard `Package.swift` beside `app.swift`.
pub(crate) fn parse_sibling_package_swift(app: &Path) -> Result<Vec<SwiftPackageDep>, String> {
    let dump = dump_package_json(app)?;
    let mut products_by_pkg: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if let Some(targets) = dump.get("targets").and_then(Value::as_array) {
        for t in targets {
            for dep in t
                .get("dependencies")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(prod) = dep.get("product").and_then(Value::as_array) {
                    if let (Some(pname), Some(pkg_id)) = (
                        prod.first().and_then(Value::as_str),
                        prod.get(1).and_then(Value::as_str),
                    ) {
                        let list = products_by_pkg
                            .entry(pkg_id.to_ascii_lowercase())
                            .or_default();
                        if !list.iter().any(|x| x == pname) {
                            list.push(pname.to_owned());
                        }
                    }
                }
            }
        }
    }

    let mut out = Vec::new();
    for dep in dump
        .get("dependencies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(fs_arr) = dep.get("fileSystem").and_then(Value::as_array) {
            for item in fs_arr {
                let Some(path_str) = item.get("path").and_then(Value::as_str) else {
                    continue;
                };
                let identity = item
                    .get("identity")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let resolved = PathBuf::from(path_str);
                let dir = if resolved.is_absolute() {
                    resolved
                } else {
                    app.join(resolved)
                };
                let canon = dir.canonicalize().map_err(|_| {
                    format!("Package.swift names local package `{path_str}`, which does not exist.")
                })?;
                let products = products_by_pkg.remove(&identity).unwrap_or_default();
                out.push(SwiftPackageDep::Local {
                    path: canon,
                    products,
                });
            }
        }
        if let Some(sc_arr) = dep.get("sourceControl").and_then(Value::as_array) {
            for item in sc_arr {
                let Some(url) = item
                    .pointer("/location/remote/0/urlString")
                    .and_then(Value::as_str)
                else {
                    continue;
                };
                let identity = item
                    .get("identity")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let req = parse_dump_requirement(item.get("requirement"))?;
                let products = products_by_pkg.remove(&identity).unwrap_or_default();
                if products.is_empty() {
                    return Err(format!(
                        "Package.swift depends on remote package `{url}` without listing its `.product(name:package:)` in a target."
                    ));
                }
                out.push(SwiftPackageDep::Remote {
                    url: url.to_owned(),
                    requirement: req,
                    products,
                });
            }
        }
    }
    Ok(out)
}

fn parse_dump_requirement(val: Option<&Value>) -> Result<SwiftVersionReq, String> {
    let Some(obj) = val.and_then(Value::as_object) else {
        return Err("Package.swift remote dependency is missing a version requirement.".into());
    };
    if let Some(v) = obj
        .get("range")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|r| r.get("lowerBound"))
        .and_then(Value::as_str)
    {
        return Ok(SwiftVersionReq::From(v.to_owned()));
    }
    if let Some(v) = obj
        .get("exact")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_str)
    {
        return Ok(SwiftVersionReq::Exact(v.to_owned()));
    }
    if let Some(b) = obj
        .get("branch")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_str)
    {
        return Ok(SwiftVersionReq::Branch(b.to_owned()));
    }
    if let Some(r) = obj
        .get("revision")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_str)
    {
        return Ok(SwiftVersionReq::Revision(r.to_owned()));
    }
    Err("Package.swift remote dependency has an unsupported version requirement.".into())
}

pub(crate) fn local_package_identity_and_products_with(
    pkg_dir: &Path,
    swift_bin: &Path,
) -> Result<(String, Vec<String>, Value), String> {
    let dump = dump_package_json_with(pkg_dir, Some(swift_bin))?;
    extract_local_identity_and_products(pkg_dir, dump)
}

fn local_package_identity_and_products(
    pkg_dir: &Path,
) -> Result<(String, Vec<String>, Value), String> {
    let dump = dump_package_json(pkg_dir)?;
    extract_local_identity_and_products(pkg_dir, dump)
}

fn extract_local_identity_and_products(
    pkg_dir: &Path,
    dump: Value,
) -> Result<(String, Vec<String>, Value), String> {
    let identity = pkg_dir
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Swift package directory must be UTF-8")?
        .to_owned();
    let mut products = Vec::new();
    for p in dump
        .get("products")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if p.pointer("/type/library").is_some() {
            if let Some(name) = p.get("name").and_then(Value::as_str) {
                products.push(name.to_owned());
            }
        }
    }
    if products.is_empty() {
        if let Some(name) = dump.get("name").and_then(Value::as_str) {
            products.push(name.to_owned());
        }
    }
    Ok((identity, products, dump))
}

/// Recursively collects every input file for a local SwiftPM package from its `dump-package`
/// description: `Package.swift`, `Package.resolved`, custom and default target paths,
/// `publicHeadersPath`, declared `resources`, local `binaryTarget` `.xcframework` paths, and
/// nested local `fileSystem` package dependencies.
pub(crate) fn collect_local_package_inputs_with(
    pkg_dir: &Path,
    dump: &Value,
    swift_bin: &Path,
    visited_pkgs: &mut BTreeSet<PathBuf>,
    local_pkg_dirs: &mut Vec<PathBuf>,
    out_files: &mut BTreeSet<PathBuf>,
) -> Result<(), String> {
    collect_local_package_inputs_impl(
        pkg_dir,
        dump,
        Some(swift_bin),
        visited_pkgs,
        local_pkg_dirs,
        out_files,
    )
}

fn collect_local_package_inputs(
    pkg_dir: &Path,
    dump: &Value,
    visited_pkgs: &mut BTreeSet<PathBuf>,
    local_pkg_dirs: &mut Vec<PathBuf>,
    out_files: &mut BTreeSet<PathBuf>,
) -> Result<(), String> {
    collect_local_package_inputs_impl(pkg_dir, dump, None, visited_pkgs, local_pkg_dirs, out_files)
}

fn collect_local_package_inputs_impl(
    pkg_dir: &Path,
    dump: &Value,
    swift_bin: Option<&Path>,
    visited_pkgs: &mut BTreeSet<PathBuf>,
    local_pkg_dirs: &mut Vec<PathBuf>,
    out_files: &mut BTreeSet<PathBuf>,
) -> Result<(), String> {
    let canon_pkg = pkg_dir
        .canonicalize()
        .unwrap_or_else(|_| pkg_dir.to_path_buf());
    if !visited_pkgs.insert(canon_pkg.clone()) {
        return Ok(());
    }
    local_pkg_dirs.push(canon_pkg.clone());

    let manifest = canon_pkg.join("Package.swift");
    if manifest.is_file() {
        out_files.insert(manifest);
    }
    let resolved = canon_pkg.join("Package.resolved");
    if resolved.is_file() {
        out_files.insert(resolved);
    }

    for target in dump
        .get("targets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let kind = target.get("type").and_then(Value::as_str).unwrap_or("");
        if kind == "test" {
            continue;
        }
        let name = target.get("name").and_then(Value::as_str).unwrap_or("");
        let explicit_path = target
            .get("path")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());

        let target_root = if let Some(rel) = explicit_path {
            Some(canon_pkg.join(rel))
        } else if kind == "binary" {
            None
        } else {
            default_spm_target_dir(&canon_pkg, name)
        };

        if let Some(root) = target_root {
            collect_path_recursive(&root, out_files);
            if let Some(hdr) = target
                .get("publicHeadersPath")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                collect_path_recursive(&root.join(hdr), out_files);
            }
            for res in target
                .get("resources")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(rel) = res.get("path").and_then(Value::as_str) {
                    collect_path_recursive(&root.join(rel), out_files);
                }
            }
            for src in target
                .get("sources")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(rel) = src.as_str() {
                    collect_path_recursive(&root.join(rel), out_files);
                }
            }
        }
    }

    for dep in dump
        .get("dependencies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        for item in dep
            .get("fileSystem")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(path_str) = item.get("path").and_then(Value::as_str) else {
                continue;
            };
            let dep_path = PathBuf::from(path_str);
            let full = if dep_path.is_absolute() {
                dep_path
            } else {
                canon_pkg.join(dep_path)
            };
            if full.join("Package.swift").is_file() {
                let dep_dump = dump_package_json_with(&full, swift_bin)?;
                collect_local_package_inputs_impl(
                    &full,
                    &dep_dump,
                    swift_bin,
                    visited_pkgs,
                    local_pkg_dirs,
                    out_files,
                )?;
            }
        }
    }
    Ok(())
}

fn default_spm_target_dir(pkg_dir: &Path, target_name: &str) -> Option<PathBuf> {
    if target_name.is_empty() {
        return None;
    }
    for base in ["Sources", "Source", "src", "srcs"] {
        let named = pkg_dir.join(base).join(target_name);
        if named.exists() {
            return Some(named);
        }
    }
    // Single-target packages may put sources directly under `Sources/`.
    for base in ["Sources", "Source", "src", "srcs"] {
        let flat = pkg_dir.join(base);
        if flat.is_dir() {
            return Some(flat);
        }
    }
    None
}

fn collect_path_recursive(path: &Path, out: &mut BTreeSet<PathBuf>) {
    if !path.exists() {
        return;
    }
    if path.is_file() {
        out.insert(path.canonicalize().unwrap_or_else(|_| path.to_path_buf()));
        return;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name.starts_with('.') {
            continue;
        }
        if p.is_dir() {
            collect_path_recursive(&p, out);
        } else if p.is_file() {
            out.insert(p.canonicalize().unwrap_or(p));
        }
    }
}

pub(crate) fn remote_package_identity(url: &str) -> String {
    let trimmed = url.trim_end_matches('/').trim_end_matches(".git");
    trimmed
        .rsplit(['/', ':'])
        .next()
        .unwrap_or("package")
        .to_owned()
}

/// Builds any declared Swift packages for `(sdk_path, swift_target)` and returns compiler flags,
/// static archives, linker flags, resource `.bundle`s, `.xcframework` slices, and watched files.
#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_swift_deps(
    app: &Path,
    work: &Path,
    sdk: &str,
    sdk_path: &Path,
    swift_target: &str,
    cfg: &SwiftConfig,
    release: bool,
) -> Result<ResolvedSwiftDeps, String> {
    let mut out = ResolvedSwiftDeps::default();
    out.swiftc_flags.extend(cfg.flags.clone());
    out.archives.extend(cfg.archives.clone());
    out.watch_files.extend(cfg.watch.clone());
    for fw in &cfg.frameworks {
        out.link_flags.push("-framework".to_owned());
        out.link_flags.push(fw.clone());
    }
    for lib in &cfg.system_libs {
        out.link_flags.push(format!("-l{lib}"));
    }

    if cfg.packages.is_empty() {
        return Ok(out);
    }

    let has_remote = cfg
        .packages
        .iter()
        .any(|p| matches!(p, SwiftPackageDep::Remote { .. }));
    let app_lock = app.join("Package.resolved");
    if has_remote && release && !app_lock.is_file() {
        return Err(
            "Release builds with remote Swift packages require Package.resolved beside app.swift; run `exact check` or `exact dev` first to generate it."
                .into(),
        );
    }

    let mode = if release { "release" } else { "debug" };
    let config_name = if release { "Release" } else { "Debug" };
    let root = work
        .join("swift-pkgs")
        .join(swift_target)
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
            SwiftPackageDep::Local { path, products } => {
                let (identity, inferred, dump) = local_package_identity_and_products(path)?;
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
                collect_local_package_inputs(
                    path,
                    &dump,
                    &mut visited_pkgs,
                    &mut local_pkg_dirs,
                    &mut local_inputs_set,
                )?;
            }
            SwiftPackageDep::Remote {
                url,
                requirement,
                products,
            } => {
                let identity = remote_package_identity(url);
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
    for p in &local_inputs {
        out.watch_files.push(p.clone());
    }

    let (arch, os_part) = swift_target
        .split_once("-apple-")
        .ok_or_else(|| format!("invalid Apple Swift target `{swift_target}`"))?;
    let (platform_decl, spm_triple) = if let Some(ver) = os_part
        .strip_prefix("macosx")
        .or_else(|| os_part.strip_prefix("macos"))
    {
        (format!(".macOS({ver:?})"), format!("{arch}-apple-macos"))
    } else if let Some(ver) = os_part.strip_prefix("ios") {
        if let Some(sim_ver) = ver.strip_suffix("-simulator") {
            (
                format!(".iOS({sim_ver:?})"),
                format!("{arch}-apple-ios-simulator"),
            )
        } else {
            (format!(".iOS({ver:?})"), format!("{arch}-apple-ios"))
        }
    } else if let Some(ver) = os_part.strip_prefix("watchos") {
        if let Some(sim_ver) = ver.strip_suffix("-simulator") {
            (
                format!(".watchOS({sim_ver:?})"),
                format!("{arch}-apple-watchos-simulator"),
            )
        } else {
            (
                format!(".watchOS({ver:?})"),
                format!("{arch}-apple-watchos"),
            )
        }
    } else {
        return Err(format!("unsupported Apple Swift target `{swift_target}`"));
    };

    let manifest = format!(
        "// swift-tools-version: 6.0\n\
         import PackageDescription\n\
         let package = Package(\n\
         \x20 name: \"ExactSwiftDeps\",\n\
         \x20 platforms: [{platform_decl}],\n\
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

    let use_swiftbuild = pif::swift_build_supports_swiftbuild();
    let lock_text = fs::read_to_string(&root_lock).unwrap_or_default();
    let sdk_str = sdk_path.to_string_lossy();
    let stamp = fingerprint(
        &[
            "swift-pkgs-v2",
            if use_swiftbuild {
                "swiftbuild"
            } else {
                "native"
            },
            swift_target,
            mode,
            &sdk_str,
            &manifest,
            &lock_text,
        ],
        &[],
        &local_inputs,
    )?;
    let bin_path_file = root.join("bin-path.txt");

    let build_if_needed = || -> Result<(), String> {
        let mut base_args = vec![
            "swift".to_owned(),
            "build".to_owned(),
            "--package-path".to_owned(),
            root.display().to_string(),
            "--configuration".to_owned(),
            mode.to_owned(),
            "--product".to_owned(),
            "ExactSwiftDeps".to_owned(),
            "--triple".to_owned(),
            spm_triple.clone(),
            "--sdk".to_owned(),
            sdk_path.display().to_string(),
        ];
        if use_swiftbuild {
            base_args.push("--build-system".to_owned());
            base_args.push("swiftbuild".to_owned());
        }
        if has_remote && release {
            base_args.push("--disable-automatic-resolution".to_owned());
        }
        let mut cmd = Command::new("xcrun");
        cmd.args(&base_args);
        run(cmd, "build Swift packages")?;

        let mut show = Command::new("xcrun");
        show.args(&base_args).arg("--show-bin-path");
        let shown = show
            .output()
            .map_err(|e| format!("swift build --show-bin-path: {e}"))?;
        if !shown.status.success() {
            return Err(format!(
                "swift build --show-bin-path:\n{}",
                String::from_utf8_lossy(&shown.stderr)
            ));
        }
        let bin_str = String::from_utf8_lossy(&shown.stdout).trim().to_owned();
        write_changed(&bin_path_file, &bin_str)?;

        if has_remote && !release && root_lock.is_file() {
            if let Ok(resolved_text) = fs::read_to_string(&root_lock) {
                write_changed(&app_lock, &resolved_text)?;
            }
        }
        Ok(())
    };

    let cached_bin_ok = fs::read_to_string(&bin_path_file)
        .ok()
        .map(|s| {
            let bin = PathBuf::from(s.trim());
            bin.join("libExactSwiftDeps.a").is_file()
                && (!use_swiftbuild || root.join(".build/manifest.pif").is_file())
        })
        .unwrap_or(false);
    cached(&root.join("stamp"), &stamp, cached_bin_ok, build_if_needed)?;

    let bin_dir = PathBuf::from(
        fs::read_to_string(&bin_path_file)
            .map_err(|e| format!("{}: {e}", bin_path_file.display()))?
            .trim(),
    );
    let archive = bin_dir.join("libExactSwiftDeps.a");
    if !archive.is_file() {
        return Err(format!(
            "Swift package build did not produce {}",
            archive.display()
        ));
    }
    out.archives.push(archive.clone());
    out.swiftc_flags.push("-I".to_owned());
    out.swiftc_flags.push(bin_dir.display().to_string());
    let modules_dir = bin_dir.join("Modules");
    if modules_dir.is_dir() {
        out.swiftc_flags.push("-I".to_owned());
        out.swiftc_flags.push(modules_dir.display().to_string());
    }

    if use_swiftbuild {
        let pif_path = root.join(".build/manifest.pif");
        let pif_bytes = fs::read(&pif_path)
            .map_err(|e| format!("read SwiftPM PIF {}: {e}", pif_path.display()))?;
        let extracted = pif::extract_pif_imports(
            &pif_bytes,
            &root.join(".build"),
            &bin_dir,
            arch,
            sdk,
            config_name,
            &local_pkg_dirs,
        )?;
        out.swiftc_flags.extend(extracted.swiftc_flags);
        out.archives.extend(extracted.extra_archives);
        out.link_flags.extend(extracted.link_flags);
        out.resource_bundles.extend(extracted.resource_bundles);
        out.frameworks.extend(extracted.frameworks);
    } else if let Ok(entries) = fs::read_dir(&bin_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() && p.extension().is_some_and(|e| e == "bundle") {
                out.resource_bundles.push(p);
            }
        }
        out.resource_bundles.sort();
    }

    // Link `-lc++` ONLY when a built SwiftPM archive or static `.xcframework` actually references
    // C++ runtime symbols (or already requested `-lc++` via `OTHER_LDFLAGS`).
    let already_links_cxx = out
        .link_flags
        .iter()
        .any(|f| f == "-lc++" || f == "-lstdc++");
    if !already_links_cxx {
        let mut needs_cxx = out.archives.iter().any(|a| pif::binary_needs_libcxx(a));
        if !needs_cxx {
            for fw in &out.frameworks {
                if pif::framework_is_static(fw) {
                    if let Some(stem) = fw.file_stem().and_then(|s| s.to_str()) {
                        if pif::binary_needs_libcxx(&fw.join(stem)) {
                            needs_cxx = true;
                            break;
                        }
                    }
                }
            }
        }
        if needs_cxx {
            out.link_flags.push("-lc++".to_owned());
        }
    }

    Ok(out)
}
