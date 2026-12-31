//! Canonical digest pinning compiled app code across signed OTA updates (LLP 1172.014 E7).
//!
//! Editing `app.contract` UI/screens or `app.ts` leaves the digest unchanged so OTA updates apply
//! while the compiled library in the binary stays intact. Editing any compiled source file, its
//! dependencies, local modules, headers, or `code.<lang>` configuration, its grants, any Contract
//! source signature/type it exports, or any `exact:app`/`exact:table` direct function changes the
//! digest and refuses the update until a new binary ships.

use crate::{
    capabilities, cargo_toml, code_config, detect_all, direct, grants, kotlin, kotlin_maven, swift,
    swift_pkg, Language,
};
use exact_plan::{Plan, TypeKind, TypesId, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const DOMAIN: &[u8] = b"exact.app-code.v2\0";

const CONFIG_TARGETS: [&str; 8] = [
    "",
    "aarch64-apple-darwin",
    "aarch64-apple-ios",
    "aarch64-apple-watchos",
    "aarch64-linux-android",
    "x86_64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
    "wasm32-unknown-unknown",
];

/// Returns a 64-hex SHA-256 digest pinning every compiled app code file in `app` and its ABI
/// boundary with `plan`, or `Ok(None)` if `app` has no compiled app code file.
pub fn delivery_digest(
    app: &Path,
    plan: &Plan,
    manifest: &serde_json::Value,
) -> Result<Option<String>, String> {
    let found = detect_all(app)?;
    if found.is_empty() {
        return Ok(None);
    }

    let mut hash = Sha256::new();
    let mut feed = |bytes: &[u8]| {
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    };

    feed(DOMAIN);
    feed(&capabilities::ABI_VERSION.to_le_bytes());
    feed(&Value::ENCODING_VERSION.to_le_bytes());
    feed(grants(manifest)?.as_bytes());
    feed(&(found.len() as u64).to_le_bytes());

    let app_canon = app.canonicalize().unwrap_or_else(|_| app.to_path_buf());
    let mut all_exported = BTreeSet::new();
    let mut any_direct = false;

    for (lang, main_file) in &found {
        let text =
            fs::read_to_string(main_file).map_err(|e| format!("{}: {e}", main_file.display()))?;
        let mut exported = lang.sources_in(&text)?;
        exported.sort();
        for name in &exported {
            all_exported.insert(name.clone());
        }
        any_direct |= lang.supports_direct();

        feed(lang.id().as_bytes());
        feed(&(exported.len() as u64).to_le_bytes());
        for name in &exported {
            feed(name.as_bytes());
        }

        match lang {
            Language::Rust => {
                let mut rust_files = BTreeMap::new();
                collect_rust_modules(&app_canon, main_file, &mut rust_files)?;
                feed(&(rust_files.len() as u64).to_le_bytes());
                for (rel, bytes) in &rust_files {
                    feed(rel.as_bytes());
                    feed(bytes);
                }
                let author = cargo_toml::load(app)?;
                feed(&[u8::from(author.present)]);
                if author.present {
                    let mut cargo_files = BTreeMap::new();
                    for path in &author.files {
                        if path.is_file() {
                            let key = display_rel(&app_canon, path);
                            let bytes =
                                fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
                            cargo_files.insert(key, bytes);
                        }
                        if path.file_name().and_then(|n| n.to_str()) == Some("Cargo.toml")
                            && path.parent().is_some_and(|p| p != app && p != app_canon)
                        {
                            if let Some(dep_root) = path.parent() {
                                let prefix = display_rel(&app_canon, dep_root);
                                collect_dir_ext(
                                    &prefix,
                                    dep_root,
                                    dep_root,
                                    "rs",
                                    &mut cargo_files,
                                )?;
                            }
                        }
                    }
                    feed(&(cargo_files.len() as u64).to_le_bytes());
                    for (key, bytes) in &cargo_files {
                        feed(key.as_bytes());
                        feed(bytes);
                    }
                }
            }
            Language::C | Language::Cpp => {
                let mut files = BTreeMap::new();
                collect_c_includes(&app_canon, main_file, &mut files)?;
                let cfg_json =
                    collect_code_config(app, &app_canon, manifest, lang.id(), true, &mut files)?;
                feed(cfg_json.as_bytes());
                feed(&(files.len() as u64).to_le_bytes());
                for (rel, bytes) in &files {
                    feed(rel.as_bytes());
                    feed(bytes);
                }
            }
            Language::Zig => {
                let mut files = BTreeMap::new();
                collect_zig_imports(&app_canon, main_file, &mut files)?;
                let cfg_json =
                    collect_code_config(app, &app_canon, manifest, lang.id(), false, &mut files)?;
                feed(cfg_json.as_bytes());
                feed(&(files.len() as u64).to_le_bytes());
                for (rel, bytes) in &files {
                    feed(rel.as_bytes());
                    feed(bytes);
                }
            }
            Language::Laser | Language::Blood | Language::Alien => {
                let mut files = BTreeMap::new();
                files.insert(display_rel(&app_canon, main_file), text.into_bytes());
                if *lang == Language::Alien {
                    if let Ok(entries) = fs::read_dir(&app_canon) {
                        let mut siblings: Vec<PathBuf> = entries
                            .flatten()
                            .map(|e| e.path())
                            .filter(|p| {
                                p.is_file()
                                    && p.extension().and_then(|s| s.to_str()) == Some("aln")
                                    && p.file_name().and_then(|s| s.to_str()) != Some("app.aln")
                            })
                            .collect();
                        siblings.sort();
                        for sib in siblings {
                            insert_file(&app_canon, &sib, &mut files)?;
                        }
                    }
                }
                let cfg_json =
                    collect_code_config(app, &app_canon, manifest, lang.id(), false, &mut files)?;
                feed(cfg_json.as_bytes());
                feed(&(files.len() as u64).to_le_bytes());
                for (rel, bytes) in &files {
                    feed(rel.as_bytes());
                    feed(bytes);
                }
            }
            Language::Swift | Language::Kotlin => {
                let mut files = BTreeMap::new();
                let settings = if *lang == Language::Swift {
                    collect_swift_inputs(app, &app_canon, main_file, &mut files)?;
                    manifest.pointer("/code/swift")
                } else {
                    collect_kotlin_inputs(app, &app_canon, main_file, &mut files)?;
                    manifest.pointer("/code/kotlin")
                };
                feed(
                    settings
                        .map(ToString::to_string)
                        .unwrap_or_default()
                        .as_bytes(),
                );
                feed(&(files.len() as u64).to_le_bytes());
                for (rel, bytes) in &files {
                    feed(rel.as_bytes());
                    feed(bytes);
                }
            }
        }
    }

    feed(&[u8::from(any_direct)]);
    if any_direct {
        let surface = direct::inspect(app)?;
        feed(format!("{surface:?}").as_bytes());
    }

    // Active Contract source signatures answered by any compiled file.
    let mut active: Vec<_> = plan
        .sources
        .iter()
        .filter(|row| {
            let name = plan.str(row.name);
            all_exported.contains(name)
                && !exact_plan::runner_owned_source(name)
                && plan.module_named(name).is_none()
                && plan.fetch_named(name).is_none()
        })
        .collect();
    active.sort_by_key(|row| plan.str(row.name));
    feed(&(active.len() as u64).to_le_bytes());
    for row in active {
        feed(plan.str(row.name).as_bytes());
        feed(&(row.params.len as u64).to_le_bytes());
        for param_id in row.params.iter() {
            let ty = plan.source_params[param_id.0 as usize].ty;
            let mut sig = Vec::new();
            encode_type(plan, ty, 0, &mut sig)?;
            feed(&sig);
        }
        let mut ret = Vec::new();
        encode_type(plan, row.ty, 0, &mut ret)?;
        feed(&ret);
    }

    Ok(Some(format!("{:x}", hash.finalize())))
}

/// Helper files, `Package.swift`, its lock file and every file of a local package. A remote
/// package is pinned by its settings and the lock file.
fn collect_swift_inputs(
    app: &Path,
    app_canon: &Path,
    main_file: &Path,
    files: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    for target in CONFIG_TARGETS.iter().filter(|t| t.contains("-apple-")) {
        let cfg = swift_pkg::load_swift_config(app, target)?;
        for path in swift::collect_swift_sources(app, main_file, &cfg)?
            .iter()
            .chain(&cfg.watch)
        {
            insert_input(app_canon, path, files)?;
        }
        for package in &cfg.packages {
            if let swift_pkg::SwiftPackageDep::Local { path, .. } = package {
                collect_dir_all(&display_rel(app_canon, path), path, path, files)?;
            }
        }
    }
    Ok(())
}

/// Helper files, local archives and the lock file, which pins every downloaded package.
fn collect_kotlin_inputs(
    app: &Path,
    app_canon: &Path,
    main_file: &Path,
    files: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    for target in ["", "aarch64-linux-android", "wasm32-unknown-unknown"] {
        let cfg = kotlin_maven::load_kotlin_config(app, target)?;
        for path in kotlin::collect_kotlin_sources(app, main_file, &cfg)?
            .iter()
            .chain(&cfg.local_jars)
        {
            insert_input(app_canon, path, files)?;
        }
    }
    let lock = app.join(kotlin_maven::LOCK_FILE);
    if lock.is_file() {
        insert_input(app_canon, &lock, files)?;
    }
    Ok(())
}

/// Adds one input. `app.json` is left out: its settings and grants are read on their own, and the
/// rest of it may change in an update.
fn insert_input(
    app_canon: &Path,
    path: &Path,
    out: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    if path.file_name().is_some_and(|name| name == "app.json") || !path.is_file() {
        return Ok(());
    }
    insert_file(app_canon, path, out)
}

fn collect_code_config(
    app: &Path,
    app_canon: &Path,
    manifest: &serde_json::Value,
    lang_id: &str,
    scan_c_includes: bool,
    files: &mut BTreeMap<String, Vec<u8>>,
) -> Result<String, String> {
    let section = manifest
        .pointer(&format!("/code/{lang_id}"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let canonical = serde_json::to_string(&section).unwrap_or_default();
    if section.is_null() {
        return Ok(canonical);
    }
    for target in CONFIG_TARGETS {
        let cfg = code_config::load(app, lang_id, target)?;
        for src in &cfg.sources {
            if scan_c_includes {
                collect_c_includes(app_canon, src, files)?;
            } else {
                insert_file(app_canon, src, files)?;
            }
        }
        for inc_dir in &cfg.includes {
            let prefix = display_rel(app_canon, inc_dir);
            collect_dir_all(&prefix, inc_dir, inc_dir, files)?;
        }
        for dep in &cfg.libraries {
            match dep {
                code_config::LibraryDep::Archive(path) => insert_file(app_canon, path, files)?,
                code_config::LibraryDep::Named { path, .. } => {
                    if path.is_dir() {
                        let prefix = display_rel(app_canon, path);
                        collect_dir_all(&prefix, path, path, files)?;
                    } else {
                        insert_file(app_canon, path, files)?;
                    }
                }
                code_config::LibraryDep::Framework(_) | code_config::LibraryDep::System(_) => {}
            }
        }
    }
    Ok(canonical)
}

fn insert_file(
    app_canon: &Path,
    path: &Path,
    out: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let key = display_rel(app_canon, path);
    if !out.contains_key(&key) {
        let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        out.insert(key, bytes);
    }
    Ok(())
}

/// Names `path` relative to the app, with `..` for a file outside it, so that every checkout of
/// one commit gives the same digest.
fn display_rel(root: &Path, path: &Path) -> String {
    let canon = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let shared = root
        .components()
        .zip(canon.components())
        .take_while(|(a, b)| a == b)
        .count();
    let up = root.components().skip(shared).map(|_| "..".to_owned());
    let down = canon
        .components()
        .skip(shared)
        .map(|part| part.as_os_str().to_string_lossy().into_owned());
    up.chain(down).collect::<Vec<_>>().join("/")
}

fn collect_dir_all(
    prefix: &str,
    base: &Path,
    dir: &Path,
    out: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(());
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            if matches!(
                path.file_name().and_then(|n| n.to_str()),
                Some("target" | ".git" | ".exact" | ".build")
            ) {
                continue;
            }
            collect_dir_all(prefix, base, &path, out)?;
        } else if path.is_file() {
            let rel = path
                .strip_prefix(base)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let key = format!("{prefix}/{rel}");
            if !out.contains_key(&key) {
                let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                out.insert(key, bytes);
            }
        }
    }
    Ok(())
}

fn collect_dir_ext(
    prefix: &str,
    base: &Path,
    dir: &Path,
    ext: &str,
    out: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(());
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            if path.file_name().and_then(|n| n.to_str()) == Some("target") {
                continue;
            }
            collect_dir_ext(prefix, base, &path, ext, out)?;
        } else if path.extension().and_then(|s| s.to_str()) == Some(ext) {
            let rel = path
                .strip_prefix(base)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let key = format!("{prefix}/{rel}");
            let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            out.insert(key, bytes);
        }
    }
    Ok(())
}

fn collect_rust_modules(
    app_root: &Path,
    file: &Path,
    out: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let key = display_rel(app_root, file);
    if out.contains_key(&key) {
        return Ok(());
    }
    let bytes = fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    out.insert(key, bytes);
    let Ok(parsed) = syn::parse_file(&text) else {
        return Ok(());
    };
    let Some(dir) = file.parent() else {
        return Ok(());
    };
    let is_root_file = file
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == "app.rs" || n == "mod.rs");
    let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let sub_dir = if is_root_file {
        dir.to_path_buf()
    } else {
        dir.join(stem)
    };
    for item in parsed.items {
        let syn::Item::Mod(m) = item else {
            continue;
        };
        if m.content.is_some() {
            continue;
        }
        let explicit = m.attrs.iter().find_map(|attr| {
            if !attr.path().is_ident("path") {
                return None;
            }
            let syn::Meta::NameValue(nv) = &attr.meta else {
                return None;
            };
            let syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(s),
                ..
            }) = &nv.value
            else {
                return None;
            };
            Some(s.value())
        });
        let name = m.ident.to_string();
        let candidate = if let Some(rel) = explicit {
            let p = dir.join(&rel);
            p.is_file().then_some(p)
        } else {
            [
                sub_dir.join(format!("{name}.rs")),
                sub_dir.join(&name).join("mod.rs"),
            ]
            .into_iter()
            .find(|p| p.is_file())
        };
        if let Some(child) = candidate {
            let canon = child.canonicalize().unwrap_or(child);
            collect_rust_modules(app_root, &canon, out)?;
        }
    }
    Ok(())
}

fn collect_c_includes(
    app_root: &Path,
    file: &Path,
    out: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let key = display_rel(app_root, file);
    if out.contains_key(&key) {
        return Ok(());
    }
    let bytes = fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    out.insert(key, bytes);
    let Some(dir) = file.parent() else {
        return Ok(());
    };
    for line in text.lines() {
        let trimmed = line.trim_start();
        let Some(rest) = trimmed.strip_prefix("#include") else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(rest) = rest.strip_prefix('"') else {
            continue;
        };
        let Some((inc, _)) = rest.split_once('"') else {
            continue;
        };
        let candidate = dir.join(inc);
        if candidate.is_file() {
            let canon = candidate.canonicalize().unwrap_or(candidate);
            collect_c_includes(app_root, &canon, out)?;
        }
    }
    Ok(())
}

fn collect_zig_imports(
    app_root: &Path,
    file: &Path,
    out: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let key = display_rel(app_root, file);
    if out.contains_key(&key) {
        return Ok(());
    }
    let bytes = fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    out.insert(key, bytes);
    let Some(dir) = file.parent() else {
        return Ok(());
    };
    let mut rest = text.as_str();
    while let Some(idx) = rest.find("@import(\"") {
        rest = &rest[idx + 9..];
        let Some((spec, after)) = rest.split_once('"') else {
            break;
        };
        rest = after;
        if spec.ends_with(".zig") {
            let candidate = dir.join(spec);
            if candidate.is_file() {
                let canon = candidate.canonicalize().unwrap_or(candidate);
                collect_zig_imports(app_root, &canon, out)?;
            }
        }
    }
    Ok(())
}

fn encode_type(plan: &Plan, ty: TypesId, depth: usize, out: &mut Vec<u8>) -> Result<(), String> {
    if depth > 64 {
        return Err("Compiled app code source type nests deeper than 64.".into());
    }
    let row = plan.type_(ty);
    match row.kind {
        TypeKind::Number => out.push(0),
        TypeKind::Bool => out.push(1),
        TypeKind::String => out.push(2),
        TypeKind::Unit => out.push(3),
        TypeKind::Option => {
            out.push(5);
            let elem = row.elem.ok_or("Option type has no element")?;
            encode_type(plan, elem, depth + 1, out)?;
        }
        TypeKind::List => {
            out.push(6);
            let elem = row.elem.ok_or("List type has no element")?;
            encode_type(plan, elem, depth + 1, out)?;
        }
        TypeKind::Record => {
            out.push(7);
            out.extend_from_slice(&(row.fields.len as u32).to_le_bytes());
            for id in row.fields.iter() {
                let field = plan.field(id);
                let name = plan.str(field.name).as_bytes();
                out.extend_from_slice(&(name.len() as u32).to_le_bytes());
                out.extend_from_slice(name);
                encode_type(plan, field.ty, depth + 1, out)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::delivery_digest;
    use exact_plan::builder::PlanBuilder;
    use serde_json::json;
    use std::fs;

    fn plan_with_source(
        source: &str,
        ret: exact_plan::TypeKind,
        extra_source: Option<&str>,
    ) -> exact_plan::Plan {
        let mut b = PlanBuilder::new(0, 0);
        let ty = b.primitive(ret);
        b.source(source, &[], ty);
        if let Some(extra) = extra_source {
            let sty = b.primitive(exact_plan::TypeKind::String);
            b.source(extra, &[], sty);
        }
        b.finish().unwrap()
    }

    #[test]
    fn digest_survives_ts_and_ui_edits_and_catches_code_type_and_grant_changes() {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path();
        let manifest = json!({ "app": { "id": "dev.exact.pin", "name": "Pin" } });
        let rs = "use exact_app::Error;\n#[derive(Default)]\nstruct App;\nexact_app::export!(App: greeting);\nimpl App { async fn greeting(&self) -> Result<String, Error> { Ok(\"v1\".into()) } }\n";
        fs::write(app.join("app.rs"), rs).unwrap();
        fs::write(
            app.join("app.ts"),
            "export function label(): string { return \"v1\"; }\n",
        )
        .unwrap();
        fs::write(
            app.join("app.contract"),
            "component App:\n  resource g = greeting() as shape string\n  view:\n    text g\n",
        )
        .unwrap();

        let p1 = plan_with_source("greeting", exact_plan::TypeKind::String, Some("label"));
        let d1 = delivery_digest(app, &p1, &manifest).unwrap().unwrap();
        assert_eq!(d1.len(), 64);

        // Editing app.ts or adding another app.ts source leaves the compiled digest identical.
        fs::write(
            app.join("app.ts"),
            "export function label(): string { return \"v2\"; }\n",
        )
        .unwrap();
        let p_ts_edit = plan_with_source("greeting", exact_plan::TypeKind::String, Some("otherTs"));
        let d_ts = delivery_digest(app, &p_ts_edit, &manifest)
            .unwrap()
            .unwrap();
        assert_eq!(
            d1, d_ts,
            "TS-only edit must keep compiled app code digest identical"
        );

        // Editing app.rs changes the digest.
        fs::write(app.join("app.rs"), rs.replace("v1", "v2")).unwrap();
        let d_rs = delivery_digest(app, &p1, &manifest).unwrap().unwrap();
        assert_ne!(d1, d_rs, "app.rs edit must change compiled app code digest");
        fs::write(app.join("app.rs"), rs).unwrap();

        // Changing the Contract return type of an exported source changes the digest.
        let p_num = plan_with_source("greeting", exact_plan::TypeKind::Number, None);
        let d_type = delivery_digest(app, &p_num, &manifest).unwrap().unwrap();
        assert_ne!(
            d1, d_type,
            "exported source signature change must change digest"
        );

        // Changing grants changes the digest.
        let manifest_grant = json!({
            "app": { "id": "dev.exact.pin", "name": "Pin" },
            "grants": ["net.fetch https://example.com"]
        });
        let d_grant = delivery_digest(app, &p1, &manifest_grant).unwrap().unwrap();
        assert_ne!(d1, d_grant, "grant change must change digest");
    }

    #[test]
    fn digest_covers_every_compiled_language_in_a_mixed_app() {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path();
        let manifest = json!({ "app": { "id": "dev.exact.mix", "name": "Mix" } });
        fs::write(
            app.join("app.contract"),
            "component App:\n  resource a = fromRs() as shape string\n  resource b = fromCpp() as shape string\n  resource c = fromZig() as shape string\n  view:\n    text a\n",
        )
        .unwrap();
        fs::write(
            app.join("app.rs"),
            "use exact_app::Error;\n#[derive(Default)]\nstruct R;\nexact_app::export!(R: fromRs);\nimpl R { async fn from_rs(&self) -> Result<String, Error> { Ok(\"r1\".into()) } }\n",
        )
        .unwrap();
        let cpp = "#include \"exact_types.hpp\"\nstruct C { exact::Task<std::string> fromCpp() { co_return \"c1\"; } };\nEXACT_EXPORT(C, fromCpp);\n";
        fs::write(app.join("app.cpp"), cpp).unwrap();
        let zig = "const exact = @import(\"exact_app\");\npub const exact_sources = .{\"fromZig\"};\npub const App = struct { pub fn fromZig(_: *App, call: *exact.Call) void { call.answer(\"z1\"); } };\n";
        fs::write(app.join("app.zig"), zig).unwrap();

        let mut b = PlanBuilder::new(0, 0);
        let s = b.primitive(exact_plan::TypeKind::String);
        b.source("fromRs", &[], s);
        b.source("fromCpp", &[], s);
        b.source("fromZig", &[], s);
        let plan = b.finish().unwrap();

        let d0 = delivery_digest(app, &plan, &manifest).unwrap().unwrap();
        fs::write(app.join("app.cpp"), cpp.replace("c1", "c2")).unwrap();
        let d_cpp = delivery_digest(app, &plan, &manifest).unwrap().unwrap();
        assert_ne!(d0, d_cpp, "editing app.cpp in mixed app must change digest");
        fs::write(app.join("app.cpp"), cpp).unwrap();

        fs::write(app.join("app.zig"), zig.replace("z1", "z2")).unwrap();
        let d_zig = delivery_digest(app, &plan, &manifest).unwrap().unwrap();
        assert_ne!(d0, d_zig, "editing app.zig in mixed app must change digest");
    }

    #[test]
    fn digest_covers_helper_files_and_packages_of_swift_and_kotlin() {
        for (main, helper, package, setting) in [
            (
                "app.swift",
                "Help.swift",
                "pkg/Sources/P/p.swift",
                json!({"swift": {"packages": ["pkg"]}}),
            ),
            (
                "app.kt",
                "Help.kt",
                "kotlin.lock.json",
                json!({"kotlin": {"flags": ["-Xa"]}}),
            ),
        ] {
            let temp = tempfile::tempdir().unwrap();
            let app = temp.path();
            let write = |name: &str, text: &str| {
                let path = app.join(name);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text).unwrap();
            };
            write(
                main,
                if main == "app.kt" {
                    "class N { suspend fun f(): String = \"a\" }\nval exactApp = exactExport(::N, \"f\")\n"
                } else {
                    "final class N { func f() async throws -> String { \"a\" } }\nlet exactApp = exactExport(N.self, \"f\")\n"
                },
            );
            write(helper, "// one\n");
            write("pkg/Package.swift", "// swift-tools-version: 6.0\n");
            write(package, "{\"a\": 1}\n");
            let manifest = json!({ "app": { "id": "dev.exact.h", "name": "H" }, "code": setting });
            write("app.json", &manifest.to_string());
            let plan = plan_with_source("f", exact_plan::TypeKind::String, None);
            let digest = |m: &serde_json::Value| delivery_digest(app, &plan, m).unwrap().unwrap();

            let first = digest(&manifest);
            write(helper, "// two\n");
            assert_ne!(first, digest(&manifest), "{helper}");
            write(helper, "// one\n");
            write(package, "{\"a\": 2}\n");
            assert_ne!(first, digest(&manifest), "{package}");
            write(package, "{\"a\": 1}\n");
            assert_eq!(first, digest(&manifest));
            let mut other = manifest.clone();
            other["code"] = json!({});
            assert_ne!(first, digest(&other), "{main} settings");
        }
    }

    #[test]
    fn digest_is_the_same_in_every_checkout() {
        let digest = |header: &str| {
            let temp = tempfile::tempdir().unwrap();
            let app = temp.path().join("apps/one");
            fs::create_dir_all(&app).unwrap();
            fs::create_dir_all(temp.path().join("shared")).unwrap();
            fs::write(temp.path().join("shared/shared.h"), header).unwrap();
            fs::write(
                app.join("app.c"),
                "#include \"exact_app.h\"\n#include \"../../shared/shared.h\"\nEXACT_EXPORT(App, f);\n",
            )
            .unwrap();
            let manifest = json!({ "app": { "id": "dev.exact.s", "name": "S" } });
            let plan = plan_with_source("f", exact_plan::TypeKind::String, None);
            delivery_digest(&app, &plan, &manifest).unwrap().unwrap()
        };
        assert_eq!(digest("// one\n"), digest("// one\n"));
        assert_ne!(digest("// one\n"), digest("// two\n"));
    }
}
