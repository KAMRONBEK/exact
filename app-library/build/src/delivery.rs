//! Canonical digest pinning compiled app code across signed OTA updates (LLP 1172.014 E7).
//!
//! Editing `app.contract` UI/screens or `app.ts` leaves the digest unchanged so OTA updates apply
//! while the compiled library in the binary stays intact. Editing any compiled source file, its
//! dependencies, local modules, headers, or `code.<lang>` configuration, its grants, any Contract
//! source signature/type it exports, or any `exact:app`/`exact:table` direct function changes the
//! digest and refuses the update until a new binary ships.

use crate::{
    capabilities, cargo_toml, code_config, direct, grants, kotlin_maven, providers, swift_pkg,
    Language,
};
use exact_plan::{Plan, TypeKind, TypesId, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const DOMAIN: &[u8] = b"exact.app-code.v2\0";

use crate::Host;
#[cfg(test)]
mod build_tests;
mod inputs;
mod source;
pub(super) use inputs::check;

/// Check declarations even on hosts whose compiler runs on another machine.
pub fn validate_inputs(app: &Path, host: Host) -> Result<(), String> {
    inputs::validate(app)?;
    for (_, folder) in crate::provider_roots_for(app, host) {
        inputs::validate(&folder)?;
    }
    Ok(())
}

pub(crate) fn config_target(host: Host) -> &'static str {
    match host {
        Host::Macos => "aarch64-apple-darwin",
        Host::Ios => "aarch64-apple-ios",
        Host::Watchos => "aarch64-apple-watchos",
        Host::Android => "aarch64-linux-android",
        Host::Linux => "x86_64-unknown-linux-gnu",
        Host::Windows => "x86_64-pc-windows-msvc",
        Host::Web => "wasm32-unknown-unknown",
        Host::Hostless => "",
    }
}

fn settings(manifest: &serde_json::Value, lang: &str, host: Host) -> serde_json::Value {
    let mut code = manifest["code"][lang].clone();
    if let Some(map) = code.as_object_mut() {
        for other in Host::ALL {
            if *other != host {
                map.remove(other.id());
            }
        }
    }
    code
}

/// Returns a 64-hex SHA-256 digest pinning every compiled app code file in `app` and its ABI
/// boundary with `plan`, or `Ok(None)` if `app` has no compiled app code file.
pub fn delivery_digest(
    app: &Path,
    host: crate::Host,
    plan: &Plan,
    manifest: &serde_json::Value,
) -> Result<Option<String>, String> {
    let found = providers::detect(app, host)?;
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

    let mut all_exported = BTreeSet::new();
    let mut any_direct = false;

    for (lang, main_file) in &found {
        let text =
            fs::read_to_string(main_file).map_err(|e| format!("{}: {e}", main_file.display()))?;
        let folder = main_file.parent().unwrap_or(app);
        if let Some(id) = crate::provider_package(main_file) {
            feed(id.as_bytes());
        }
        let local;
        let manifest = if folder == app {
            manifest
        } else {
            local = inputs::manifest(folder)?;
            &local
        };
        let mut exported = crate::source_names(app, main_file, *lang, &text)?;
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

        feed(settings(manifest, lang.id(), host).to_string().as_bytes());
        let files = inputs::files(folder, *lang, host, manifest)?;
        feed(&(files.len() as u64).to_le_bytes());
        for (key, path) in files {
            let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            feed(key.as_bytes());
            feed(&bytes);
        }
    }

    feed(&[u8::from(any_direct)]);
    if any_direct {
        let surface = direct::inspect(app, host)?;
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

/// Names `path` relative to the app, with `..` for a file outside it, so that every checkout of
/// one commit gives the same digest.
pub fn display_rel(root: &Path, path: &Path) -> String {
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
        let d1 = delivery_digest(app, crate::Host::Ios, &p1, &manifest)
            .unwrap()
            .unwrap();
        assert_eq!(d1.len(), 64);

        // Editing app.ts or adding another app.ts source leaves the compiled digest identical.
        fs::write(
            app.join("app.ts"),
            "export function label(): string { return \"v2\"; }\n",
        )
        .unwrap();
        let p_ts_edit = plan_with_source("greeting", exact_plan::TypeKind::String, Some("otherTs"));
        let d_ts = delivery_digest(app, crate::Host::Ios, &p_ts_edit, &manifest)
            .unwrap()
            .unwrap();
        assert_eq!(
            d1, d_ts,
            "TS-only edit must keep compiled app code digest identical"
        );

        // Editing app.rs changes the digest.
        fs::write(app.join("app.rs"), rs.replace("v1", "v2")).unwrap();
        let d_rs = delivery_digest(app, crate::Host::Ios, &p1, &manifest)
            .unwrap()
            .unwrap();
        assert_ne!(d1, d_rs, "app.rs edit must change compiled app code digest");
        fs::write(app.join("app.rs"), rs).unwrap();

        // Changing the Contract return type of an exported source changes the digest.
        let p_num = plan_with_source("greeting", exact_plan::TypeKind::Number, None);
        let d_type = delivery_digest(app, crate::Host::Ios, &p_num, &manifest)
            .unwrap()
            .unwrap();
        assert_ne!(
            d1, d_type,
            "exported source signature change must change digest"
        );

        // Changing grants changes the digest.
        let manifest_grant = json!({
            "app": { "id": "dev.exact.pin", "name": "Pin" },
            "grants": ["net.fetch https://example.com"]
        });
        let d_grant = delivery_digest(app, crate::Host::Ios, &p1, &manifest_grant)
            .unwrap()
            .unwrap();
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

        let d0 = delivery_digest(app, crate::Host::Ios, &plan, &manifest)
            .unwrap()
            .unwrap();
        fs::write(app.join("app.cpp"), cpp.replace("c1", "c2")).unwrap();
        let d_cpp = delivery_digest(app, crate::Host::Ios, &plan, &manifest)
            .unwrap()
            .unwrap();
        assert_ne!(d0, d_cpp, "editing app.cpp in mixed app must change digest");
        fs::write(app.join("app.cpp"), cpp).unwrap();

        fs::write(app.join("app.zig"), zig.replace("z1", "z2")).unwrap();
        let d_zig = delivery_digest(app, crate::Host::Ios, &plan, &manifest)
            .unwrap()
            .unwrap();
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
            let digest = |m: &serde_json::Value| {
                delivery_digest(app, crate::Host::Ios, &plan, m)
                    .unwrap()
                    .unwrap()
            };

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
    fn module_helper_edits_change_delivery_identity() {
        let mut unchanged = Vec::new();
        for (ext, code) in [
            ("swift", r#"let exactApp = exactExport(N.self, "f")"#),
            ("kt", r#"val exactApp = exactExport(::N, "f")"#),
            ("lsr", r#"const EXACT_SOURCES = "f""#),
            ("blood", r#"pub const EXACT_SOURCES: str = "f""#),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let app = dir.path();
            let module = app.join("modules/deck");
            fs::create_dir_all(&module).unwrap();
            let manifest = json!({"packages": ["local/deck"]});
            fs::write(app.join("app.json"), manifest.to_string()).unwrap();
            fs::write(
                module.join("module.contract"),
                "module:\n  read f() -> string\n",
            )
            .unwrap();
            fs::write(module.join(format!("app.{ext}")), format!("{code}\n")).unwrap();
            let helper = format!("Help.{ext}");
            fs::write(module.join(&helper), "// first").unwrap();
            let plan = plan_with_source("f", exact_plan::TypeKind::String, None);
            let digest = || {
                delivery_digest(app, crate::Host::Ios, &plan, &manifest)
                    .unwrap()
                    .unwrap()
            };
            let initial = digest();
            fs::write(module.join(&helper), "// second").unwrap();
            if initial == digest() {
                unchanged.push(ext);
            }
        }
        assert!(unchanged.is_empty(), "missed helpers in {unchanged:?}");
    }

    #[test]
    fn module_compiler_settings_are_local_and_pinned() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        let module = app.join("modules/deck");
        fs::create_dir_all(&module).unwrap();
        let manifest = json!({"packages": ["local/deck"], "code":{"c":{"libraries":["m"]}}});
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        fs::write(
            module.join("module.contract"),
            "module:\n  read f() -> string\n",
        )
        .unwrap();
        fs::write(module.join("app.c"), "EXACT_EXPORT(App, f);\n").unwrap();
        let settings = module.join("module.json");
        let plan = plan_with_source("f", exact_plan::TypeKind::String, None);
        let digest = || {
            delivery_digest(app, crate::Host::Ios, &plan, &manifest)
                .unwrap()
                .unwrap()
        };
        let first = digest();
        fs::write(&settings, r#"{"code":{"c":{"libraries":["z"]}}}"#).unwrap();
        let config = crate::code_config::load(&module, "c", "aarch64-apple-darwin").unwrap();
        assert_eq!(
            config.libraries,
            [crate::code_config::LibraryDep::System("z".into())]
        );
        assert_ne!(first, digest());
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
            let manifest = json!({ "app": { "id": "dev.exact.s", "name": "S" }, "code":{"inputs":["../../shared/shared.h"]} });
            let plan = plan_with_source("f", exact_plan::TypeKind::String, None);
            delivery_digest(&app, crate::Host::Ios, &plan, &manifest)
                .unwrap()
                .unwrap()
        };
        assert_eq!(digest("// one\n"), digest("// one\n"));
        assert_ne!(digest("// one\n"), digest("// two\n"));
    }

    #[test]
    fn updates_pin_included_bytes_and_only_this_hosts_modules() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        let module = app.join("modules/deck");
        let manifest = json!({"packages":["local/deck"]});
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        fs::write(app.join("app.c"), "EXACT_EXPORT(App, f);").unwrap();
        fs::create_dir_all(module.join("linux")).unwrap();
        fs::write(
            module.join("module.contract"),
            "module:\n  read deal() -> string\n",
        )
        .unwrap();
        let plan = plan_with_source("f", exact_plan::TypeKind::String, None);
        let digest = |host: crate::Host| {
            delivery_digest(app, host, &plan, &manifest)
                .unwrap()
                .unwrap()
        };
        let ios = digest(crate::Host::Ios);
        fs::write(
            module.join("linux/app.rs"),
            "exact_app::export!(Deck: deal);\nconst TEXT: &str = include_str!(\"t.txt\");\n",
        )
        .unwrap();
        fs::write(
            module.join("module.json"),
            r#"{"code":{"inputs":["linux/t.txt","linux/selected.dat"]}}"#,
        )
        .unwrap();
        let selected = module.join("linux/selected.dat");
        fs::write(&selected, b"one").unwrap();
        let data = module.join("linux/t.txt");
        fs::write(&data, "first").unwrap();
        let linux = digest(crate::Host::Linux);
        fs::write(&data, "second").unwrap();
        assert_ne!(linux, digest(crate::Host::Linux));

        let before_edit = digest(crate::Host::Linux);
        fs::write(selected, b"two").unwrap();
        assert_ne!(before_edit, digest(crate::Host::Linux));
        assert_eq!(ios, digest(crate::Host::Ios));
    }

    #[test]
    #[cfg(unix)]
    fn moving_a_package_keeps_its_inputs_relative_to_its_declaration() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let manifest = json!({"packages":["local/deck"]});
        fs::create_dir_all(app.join("modules")).unwrap();
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        let plan = plan_with_source("f", exact_plan::TypeKind::String, None);
        let digest = |folder: &str| {
            let package = dir.path().join(folder);
            fs::create_dir_all(&package).unwrap();
            fs::write(package.join("app.c"), "EXACT_EXPORT(App, f);").unwrap();
            fs::write(
                package.join("module.contract"),
                "module:\n  read f() -> string\n",
            )
            .unwrap();
            let link = app.join("modules/deck");
            std::os::unix::fs::symlink(package, &link).unwrap();
            let value = delivery_digest(&app, crate::Host::Ios, &plan, &manifest).unwrap();
            fs::remove_file(link).unwrap();
            value.unwrap()
        };
        assert_eq!(
            digest("sdk/packages/deck"),
            digest("other/location/packages/deck")
        );
    }
}
