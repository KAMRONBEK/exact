//! Build configuration for compiled app languages (`code.<lang>` in `app.json`) naming sibling
//! source files, libraries, include directories, and compiler flags (LLP 1279 D6).

use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// One library dependency named under `code.<lang>.libraries` in `app.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LibraryDep {
    /// A static archive/object file inside the app workspace (`.a`, `.o`, `.lib`).
    Archive(PathBuf),
    /// An Apple framework (e.g. `"Accelerate.framework"`).
    Framework(String),
    /// A system library name passed as `-l<name>` (e.g. `"m"`, `"z"`).
    System(String),
    /// A named source module or package dependency (`{ "name": "math", "path": "vendor/math.zig" }`).
    Named { name: String, path: PathBuf },
}

/// Resolved per-language build inputs from `app.json` (`code.<lang>` + host override).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CodeConfig {
    /// Sibling source files compiled alongside `app.<ext>`.
    pub sources: Vec<PathBuf>,
    /// Extra include directories passed to the compiler (`-I`).
    pub includes: Vec<PathBuf>,
    /// Native archives, frameworks, system libraries, or named language modules/packages.
    pub libraries: Vec<LibraryDep>,
    /// Extra compiler flags passed verbatim as discrete arguments.
    pub flags: Vec<String>,
    /// Extra files (`app.json`, archives, named module roots) to watch in `exact dev` / `exact test`.
    pub watch: Vec<PathBuf>,
}

/// A provider owns its build settings. Grants always come from the app.
pub fn manifest_path(folder: &Path) -> PathBuf {
    match crate::providers::module_folder(folder) {
        Some(root) => root.join("module.json"),
        None => folder.join("app.json"),
    }
}

/// Loads the language settings and the host override from this library’s folder.
pub fn load(app: &Path, lang_id: &str, target: &str) -> Result<CodeConfig, String> {
    let manifest_path = manifest_path(app);
    if !manifest_path.is_file() {
        return Ok(CodeConfig::default());
    }
    let text = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("{}: {e}", manifest_path.display()))?;
    let json: Value =
        serde_json::from_str(&text).map_err(|e| format!("app.json could not be parsed: {e}"))?;
    let Some(section) = json.pointer(&format!("/code/{lang_id}")) else {
        return Ok(CodeConfig::default());
    };
    let obj = section
        .as_object()
        .ok_or_else(|| format!("app.json: `code.{lang_id}` must be an object."))?;

    let mut cfg = CodeConfig::default();
    let app_canon = app.canonicalize().unwrap_or_else(|_| app.to_path_buf());
    cfg.watch.push(self::manifest_path(&app_canon));

    let host_key = target_host_key(target);
    merge_layer(&app_canon, lang_id, obj, &mut cfg)?;
    if let Some(host_key) = host_key {
        if let Some(sub) = obj.get(host_key) {
            let sub_obj = sub.as_object().ok_or_else(|| {
                format!("app.json: `code.{lang_id}.{host_key}` must be an object.")
            })?;
            merge_layer(
                &app_canon,
                &format!("{lang_id}.{host_key}"),
                sub_obj,
                &mut cfg,
            )?;
        }
    }

    // Deduplicate watch paths deterministically.
    let dedup: BTreeSet<PathBuf> = cfg.watch.into_iter().collect();
    cfg.watch = dedup.into_iter().collect();
    Ok(cfg)
}

pub(crate) fn target_host_key(target: &str) -> Option<&'static str> {
    if target.starts_with("wasm32") {
        Some("web")
    } else if target.ends_with("-darwin") {
        Some("macos")
    } else if target.contains("-ios") {
        Some("ios")
    } else if target.contains("-watchos") {
        Some("watchos")
    } else if target.contains("-android") {
        Some("android")
    } else if target.contains("-linux") {
        Some("linux")
    } else if target.contains("-windows") {
        Some("windows")
    } else {
        None
    }
}

fn merge_layer(
    app: &Path,
    ctx: &str,
    obj: &serde_json::Map<String, Value>,
    out: &mut CodeConfig,
) -> Result<(), String> {
    if let Some(sources) = obj.get("sources") {
        let arr = sources.as_array().ok_or_else(|| {
            format!("app.json: `code.{ctx}.sources` must be a list of file paths.")
        })?;
        for item in arr {
            let rel = item.as_str().ok_or_else(|| {
                format!("app.json: `code.{ctx}.sources` entries must be strings.")
            })?;
            let path = resolve_existing_file(app, rel, &format!("code.{ctx}.sources"))?;
            if !out.sources.contains(&path) {
                out.sources.push(path.clone());
            }
            out.watch.push(path);
        }
    }
    if let Some(includes) = obj.get("includes") {
        let arr = includes.as_array().ok_or_else(|| {
            format!("app.json: `code.{ctx}.includes` must be a list of directory paths.")
        })?;
        for item in arr {
            let rel = item.as_str().ok_or_else(|| {
                format!("app.json: `code.{ctx}.includes` entries must be strings.")
            })?;
            let dir = resolve_existing_dir(app, rel, &format!("code.{ctx}.includes"))?;
            if !out.includes.contains(&dir) {
                out.includes.push(dir);
            }
        }
    }
    if let Some(libraries) = obj.get("libraries") {
        let arr = libraries
            .as_array()
            .ok_or_else(|| format!("app.json: `code.{ctx}.libraries` must be a list."))?;
        for item in arr {
            match item {
                Value::String(spec) => {
                    let s = spec.trim();
                    if s.is_empty() {
                        return Err(format!(
                            "app.json: `code.{ctx}.libraries` cannot contain an empty name."
                        ));
                    }
                    if let Some(fw) = s.strip_suffix(".framework") {
                        out.libraries.push(LibraryDep::Framework(fw.to_owned()));
                    } else if s.ends_with(".a")
                        || s.ends_with(".o")
                        || s.ends_with(".lib")
                        || s.contains('/')
                        || s.contains('\\')
                    {
                        let path = resolve_existing_file(app, s, &format!("code.{ctx}.libraries"))?;
                        out.watch.push(path.clone());
                        out.libraries.push(LibraryDep::Archive(path));
                    } else {
                        out.libraries.push(LibraryDep::System(s.to_owned()));
                    }
                }
                Value::Object(map) => {
                    let name = map
                        .get("name")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            format!(
                                "app.json: library object in `code.{ctx}.libraries` must set `name`."
                            )
                        })?;
                    let rel = map
                        .get("path")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            format!(
                                "app.json: library `{name}` in `code.{ctx}.libraries` must set `path`."
                            )
                        })?;
                    let path = resolve_existing_path(app, rel, &format!("code.{ctx}.libraries"))?;
                    out.watch.push(path.clone());
                    out.libraries.push(LibraryDep::Named {
                        name: name.to_owned(),
                        path,
                    });
                }
                _ => {
                    return Err(format!(
                        "app.json: `code.{ctx}.libraries` entries must be library names, paths, or `{{ \"name\", \"path\" }}` objects."
                    ));
                }
            }
        }
    }
    if let Some(flags) = obj.get("flags") {
        let arr = flags
            .as_array()
            .ok_or_else(|| format!("app.json: `code.{ctx}.flags` must be a list of strings."))?;
        for item in arr {
            let flag = item
                .as_str()
                .ok_or_else(|| format!("app.json: `code.{ctx}.flags` entries must be strings."))?;
            if flag.is_empty() || flag.contains('\0') {
                return Err(format!(
                    "app.json: `code.{ctx}.flags` cannot contain empty or NUL flags."
                ));
            }
            out.flags.push(flag.to_owned());
        }
    }
    Ok(())
}

fn resolve_existing_file(app: &Path, rel: &str, field: &str) -> Result<PathBuf, String> {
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

fn resolve_existing_dir(app: &Path, rel: &str, field: &str) -> Result<PathBuf, String> {
    let joined = app.join(rel);
    let canon = joined.canonicalize().map_err(|_| {
        format!("app.json: `{field}` names `{rel}`, which does not exist beside app.contract.")
    })?;
    if !canon.is_dir() {
        return Err(format!(
            "app.json: `{field}` names `{rel}`, which is not a directory."
        ));
    }
    Ok(canon)
}

fn resolve_existing_path(app: &Path, rel: &str, field: &str) -> Result<PathBuf, String> {
    let joined = app.join(rel);
    joined.canonicalize().map_err(|_| {
        format!("app.json: `{field}` names `{rel}`, which does not exist beside app.contract.")
    })
}

/// The exports in a data crate's entry file. A mixed crate still supplies its drawer.
#[derive(Default)]
pub struct DataExports {
    pub queries: bool,
    pub draws: bool,
    drawing_only: bool,
}

pub fn data_exports(entry: &Path) -> DataExports {
    let mut exports = DataExports::default();
    let Ok(text) = fs::read_to_string(entry) else {
        return exports;
    };
    let Ok(file) = syn::parse_file(&text) else {
        return exports;
    };
    let single = file.shebang.is_none()
        && file.attrs.iter().all(|a| a.path().is_ident("doc"))
        && file.items.len() == 1;
    for item in file.items {
        let syn::Item::Macro(m) = item else { continue };
        let path = &m.mac.path.segments;
        if path.len() != 2 || path[0].ident != "exact_logic_abi" {
            continue;
        }
        if path[1].ident == "export_draw" {
            exports.draws = true;
            exports.drawing_only = single && m.attrs.is_empty() && m.ident.is_none();
        } else if path[1].ident == "export" {
            exports.queries = true;
        }
    }
    exports
}

/// Whether `app/logic/src/lib.rs` declares only `exact_logic_abi::export_draw!` (Canvas 2D
/// drawing without legacy `exact_logic_abi::export!` data queries), so it can coexist with
/// compiled app code (`app.rs`, `app.c`, `app.swift`, `app.kt`).
pub fn drawing_only_module(app: &Path) -> bool {
    data_exports(&app.join("logic/src/lib.rs")).drawing_only
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_host_adds_its_own_entries() {
        let schema = include_str!("../../../tools/browser/app.schema.json");
        let schema: Value = serde_json::from_str(schema).unwrap();
        let keys = &schema["$defs"]["codeLanguage"]["properties"];
        let app = tempfile::tempdir().unwrap();
        for (target, host) in [
            ("aarch64-apple-darwin", "macos"),
            ("aarch64-apple-ios-sim", "ios"),
            ("aarch64-apple-watchos", "watchos"),
            ("aarch64-linux-android", "android"),
            ("armv7-linux-androideabi", "android"),
            ("x86_64-unknown-linux-gnu", "linux"),
            ("x86_64-pc-windows-msvc", "windows"),
            ("wasm32-unknown-unknown", "web"),
        ] {
            let mut code = serde_json::json!({"c": {"flags": ["-Wall"]}});
            code["c"][host] = serde_json::json!({"flags": ["-O3"]});
            let manifest = serde_json::json!({ "code": code }).to_string();
            fs::write(app.path().join("app.json"), manifest).unwrap();
            assert_eq!(
                load(app.path(), "c", target).unwrap().flags,
                ["-Wall", "-O3"]
            );
            assert!(keys[host].is_object(), "app.schema.json refuses `{host}`");
        }
    }
}
