//! APK verification for compiled Rust app code (`libexact_app_code.so`, LLP 1279).

use super::manifest::{library_background_tree, library_transfer_tree};
use super::{native, HybridTools, HybridVerifyOptions, HYBRID_LIB};
use crate::app_code::{
    self, DEV_CLASS, EXPORT, JNI_EXPORTS, JNI_EXPORT_PREFIX, KOTLIN_DEV_CLASS, LIB, NATIVE_CLASS,
    STUB_CLASS,
};
use crate::game::check_needed;
use crate::verify;
use crate::Result;
use exact_plan::Plan;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Gives compiled code its WebSockets. An actor has its own way in.
const SOCKETS_INSTALL: &str = "exact.android.LibrarySocketsInstall";
const SOCKETS_INSTALL_EXPORT: &str = "Java_exact_android_LibrarySocketsInstall_install";

/// Verifies `libexact_app_code.so` and `AppCodeNative` DEX/JNI P9 isolation and parity.
/// Returns `Some(sources)` when compiled app code is packed in the APK, or `None` otherwise.
pub(super) fn check(
    options: &HybridVerifyOptions,
    // The WebSockets of `dataActor` use the client of a compiled library.
    actor_sockets: bool,
    plan: &Plan,
    entries: &HashMap<&str, &[u8]>,
    dex: &HashSet<String>,
    android_exports: &HashSet<&str>,
    tools: &dyn HybridTools,
) -> Result<Option<Vec<String>>> {
    reject_if!(dex.contains(DEV_CLASS) != options.expect_app_code_dev =>
        "DEX must have {DEV_CLASS} in a development build that takes edits of app.rs, and in no other");
    let installs_sockets = dex.contains(SOCKETS_INSTALL);
    reject_if!(installs_sockets != android_exports.contains(SOCKETS_INSTALL_EXPORT) =>
        "{SOCKETS_INSTALL} and the JNI export {SOCKETS_INSTALL_EXPORT} must ship together. Rebuild the APK.");
    let app_has_code = options
        .app_dir
        .as_deref()
        .is_some_and(|app| app_code::uses_any(app, plan));
    let Some(lib) = entries.get(LIB).copied() else {
        reject_if!(app_has_code =>
            "app directory has compiled app code but APK is missing {LIB}; rebuild the APK");
        reject_if!(dex.contains(NATIVE_CLASS) =>
            "APK without compiled app code leaked {NATIVE_CLASS} in DEX (violates P9)");
        reject_if!(dex.contains("exact.android.LibraryServicesNative") =>
            "APK without compiled app code leaked exact.android.LibraryServicesNative in DEX (violates P9)");
        reject_if!(dex.contains("exact.android.LibraryServicesStubKt") =>
            "DEX leaked compile-only exact.android.LibraryServicesStubKt");
        reject_if!(!actor_sockets && dex.contains("exact.android.LibrarySocketsNative") =>
            "APK without compiled app code leaked exact.android.LibrarySocketsNative in DEX (violates P9)");
        reject_if!(installs_sockets =>
            "APK without compiled app code leaked {SOCKETS_INSTALL} in DEX (violates P9)");
        reject_if!(dex.contains("exact.android.LibrarySocketsStubKt") =>
            "DEX leaked compile-only exact.android.LibrarySocketsStubKt");
        reject_if!(dex.contains("exact.app.JniBridge") =>
            "APK without app.kt leaked exact.app.JniBridge in DEX (violates P9)");
        reject_if!(dex.contains(KOTLIN_DEV_CLASS) =>
            "APK without app.kt leaked {KOTLIN_DEV_CLASS} in DEX (violates P9)");
        reject_if!(dex.contains(STUB_CLASS) =>
            "DEX leaked compile-only {STUB_CLASS}");
        if !options.host_dev {
            if let Some(leaked) = android_exports.iter().find(|&&sym| {
                sym.starts_with(JNI_EXPORT_PREFIX)
                    || sym.starts_with("Java_exact_android_LibraryServicesNative_")
                    || (sym.starts_with("Java_exact_android_LibrarySocketsNative_")
                        && !(actor_sockets && crate::data_actor::CALLBACKS.contains(&sym)))
            }) {
                bail!("APK without compiled app code leaked JNI export {leaked} in {HYBRID_LIB} (violates P9)");
            }
        }
        return Ok(None);
    };

    if let Some(app) = options.app_dir.as_deref() {
        reject_if!(!app_code::uses_any(app, plan) =>
            "APK packed {LIB} without used compiled app code (violates P9)");
        let config = super::app_config(app)?;
        let services =
            exact_library_build::services_need(app, &config, exact_library_build::Host::Android);
        reject_if!(services.sockets != installs_sockets =>
            "{SOCKETS_INSTALL} in DEX disagrees with the WebSockets of the compiled app code. Rebuild the APK.");
    }
    reject_if!(!dex.contains(NATIVE_CLASS) =>
        "{LIB} is present but DEX is missing {NATIVE_CLASS}");
    reject_if!(dex.contains(STUB_CLASS) =>
        "DEX leaked compile-only {STUB_CLASS}");
    for export in JNI_EXPORTS {
        reject_if!(!android_exports.contains(export) =>
            "{LIB} is present but {HYBRID_LIB} is missing JNI export {export}");
    }

    check_needed(LIB, &tools.needed(LIB, lib)?, &native::PLATFORM)?;
    let exported = tools.exported(LIB, lib)?;
    let mut names: Vec<_> = verify::export_names(&exported).collect();
    names.sort_unstable();
    reject_if!(names != [EXPORT] =>
        "{LIB} exports {names:?}, expected [{EXPORT:?}]");

    let sources = match options.app_dir.as_deref() {
        Some(app) => {
            let entries: Vec<_> = app_code::detect_all_for(app, app_code::Host::Android)?
                .into_iter()
                .filter(|(l, _)| *l == app_code::Language::Kotlin)
                .map(|(_, source)| exact_library_build::kotlin_entry_class(&source))
                .collect();
            if !entries.is_empty() {
                for keep in ["exact.app.JniBridge", "exact.app.JniSession"]
                    .into_iter()
                    .chain(entries.iter().map(String::as_str))
                {
                    reject_if!(!dex.contains(keep) =>
                        "APK with app.kt is missing R8-kept class `{keep}` in DEX");
                }
                reject_if!(!options.expect_app_code_dev && dex.contains(KOTLIN_DEV_CLASS) =>
                    "Release APK with app.kt leaked {KOTLIN_DEV_CLASS} in DEX");
            } else {
                reject_if!(dex.contains("exact.app.JniBridge") =>
                    "APK without app.kt leaked exact.app.JniBridge in DEX (violates P9)");
                reject_if!(dex.contains(KOTLIN_DEV_CLASS) =>
                    "APK without app.kt leaked {KOTLIN_DEV_CLASS} in DEX (violates P9)");
            }
            app_code::sources(app)?
        }
        None => Vec::new(),
    };
    Ok(Some(sources))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world_table::WorldPackage;
    use std::path::Path;

    struct FakeTools {
        needed: String,
        exported: String,
    }

    impl HybridTools for FakeTools {
        fn inspect(&self) -> Result<(String, String)> {
            unreachable!()
        }
        fn compiled_xml(&self, _: &str) -> Result<String> {
            unreachable!()
        }
        fn resource_table(&self) -> Result<String> {
            unreachable!()
        }
        fn needed(&self, _: &str, _: &[u8]) -> Result<String> {
            Ok(self.needed.clone())
        }
        fn exported(&self, _: &str, _: &[u8]) -> Result<String> {
            Ok(self.exported.clone())
        }
        fn dynamic_symbols(&self, _: &str, _: &[u8]) -> Result<String> {
            unreachable!()
        }
        fn unstripped_symbols(&self, _: &str, _: &Path) -> Result<String> {
            unreachable!()
        }
        fn verify_shader_bundle(
            &self,
            _: &WorldPackage,
            _: &str,
            _: &[u8],
            _: Option<(&str, &[u8])>,
        ) -> Result<()> {
            unreachable!()
        }
    }

    #[test]
    fn verifies_app_code_exports_needed_and_p9_isolation() {
        let dir = tempfile::tempdir().unwrap();
        let options = HybridVerifyOptions {
            app_dir: Some(dir.path().to_path_buf()),
            ..Default::default()
        };
        let tools = FakeTools {
            needed: " 0x0000000000000001 (NEEDED) Shared library: [libc.so]\n 0x0000000000000001 (NEEDED) Shared library: [libdl.so]\n".into(),
            exported: "exact_app_libraries T 0 0\n".into(),
        };

        let plan = contract::compile(
            "component App:\n  resource g = greeting() as shape string\n  view:\n    text g\n",
        )
        .unwrap();
        let unused_plan = contract::compile(
            "component App:\n  resource o = other() as shape string\n  view:\n    text o\n",
        )
        .unwrap();

        // Without app.rs: clean APK passes; leaked AppCodeNative or JNI export fails.
        let empty = HashMap::new();
        let no_dex = HashSet::new();
        let no_exports = HashSet::new();
        assert_eq!(
            check(&options, false, &plan, &empty, &no_dex, &no_exports, &tools).unwrap(),
            None
        );

        let sockets = HashSet::from(crate::data_actor::CALLBACKS);
        let socket_dex = HashSet::from(["exact.android.LibrarySocketsNative".to_owned()]);
        assert!(check(&options, true, &plan, &empty, &socket_dex, &sockets, &tools).is_ok());
        assert!(check(&options, false, &plan, &empty, &no_dex, &sockets, &tools).is_err());
        let install_jni = HashSet::from([SOCKETS_INSTALL_EXPORT]);
        let install_dex = HashSet::from([SOCKETS_INSTALL.to_owned()]);
        for (dex, jni) in [
            (&install_dex, &no_exports),
            (&no_dex, &install_jni),
            (&install_dex, &install_jni),
        ] {
            assert!(check(&options, true, &plan, &empty, dex, jni, &tools).is_err());
        }

        let leaked_dex = HashSet::from([NATIVE_CLASS.to_owned()]);
        assert!(check(
            &options,
            false,
            &plan,
            &empty,
            &leaked_dex,
            &no_exports,
            &tools
        )
        .unwrap_err()
        .contains("violates P9"));

        let leaked_jni = HashSet::from(["Java_exact_android_AppCodeNative_install"]);
        assert!(
            check(&options, false, &plan, &empty, &no_dex, &leaked_jni, &tools)
                .unwrap_err()
                .contains("violates P9")
        );

        let dev = HashSet::from([DEV_CLASS.to_owned()]);
        assert!(
            check(&options, false, &plan, &empty, &dev, &no_exports, &tools)
                .unwrap_err()
                .contains("development build")
        );
        let shared = HybridVerifyOptions {
            app_dir: options.app_dir.clone(),
            host_dev: true,
            ..Default::default()
        };
        assert!(check(&shared, false, &plan, &empty, &dev, &no_exports, &tools).is_err());
        let edits = HybridVerifyOptions {
            app_dir: options.app_dir.clone(),
            expect_app_code_dev: true,
            ..Default::default()
        };
        assert!(check(&edits, false, &plan, &empty, &dev, &no_exports, &tools).is_ok());
        assert!(check(&edits, false, &plan, &empty, &no_dex, &no_exports, &tools).is_err());

        // With app.rs: missing libexact_app_code.so fails when plan uses it, passes when plan
        // uses none of its sources; valid lib + DEX + JNI passes.
        std::fs::write(
            dir.path().join("app.rs"),
            "exact_app::export!(Notes: greeting);\n",
        )
        .unwrap();
        assert_eq!(
            check(
                &options,
                false,
                &unused_plan,
                &empty,
                &no_dex,
                &no_exports,
                &tools
            )
            .unwrap(),
            None
        );
        assert!(
            check(&options, false, &plan, &empty, &no_dex, &no_exports, &tools)
                .unwrap_err()
                .contains("missing")
        );

        let with_lib = HashMap::from([(LIB, &b"elf"[..])]);
        let with_dex = HashSet::from([NATIVE_CLASS.to_owned()]);
        let with_jni = HashSet::from(JNI_EXPORTS);
        assert_eq!(
            check(&options, false, &plan, &with_lib, &with_dex, &with_jni, &tools).unwrap(),
            Some(vec!["greeting".into()])
        );
        // `app.rs` opens no WebSocket, so nothing may install its client.
        let all_jni: HashSet<_> = JNI_EXPORTS
            .into_iter()
            .chain([SOCKETS_INSTALL_EXPORT])
            .collect();
        let all_dex = HashSet::from([NATIVE_CLASS.to_owned(), SOCKETS_INSTALL.to_owned()]);
        let sockets = |dex, jni| check(&options, true, &plan, &with_lib, dex, jni, &tools);
        assert!(sockets(&with_dex, &with_jni).is_ok());
        for (dex, jni) in [
            (&with_dex, &all_jni),
            (&all_dex, &with_jni),
            (&all_dex, &all_jni),
        ] {
            assert!(sockets(dex, jni).unwrap_err().contains(SOCKETS_INSTALL));
        }
        let quiet = std::fs::read_to_string(dir.path().join("app.rs")).unwrap();
        std::fs::write(
            dir.path().join("app.rs"),
            format!("{quiet}use exact_app::socket;\n"),
        )
        .unwrap();
        assert!(sockets(&all_dex, &all_jni).is_ok());
        assert!(sockets(&with_dex, &with_jni).is_err());
        std::fs::write(dir.path().join("app.rs"), quiet).unwrap();
        // Non-Kotlin APK must not carry the Kotlin DEX loader class (P9).
        let leaked_kt_dev = HashSet::from([NATIVE_CLASS.to_owned(), KOTLIN_DEV_CLASS.to_owned()]);
        assert!(check(
            &options,
            false,
            &plan,
            &with_lib,
            &leaked_kt_dev,
            &with_jni,
            &tools
        )
        .unwrap_err()
        .contains("violates P9"));

        // Extra symbol leaked by libexact_app_code.so is refused.
        let bad_exports = FakeTools {
            needed: tools.needed.clone(),
            exported: "exact_app_libraries T 0 0\nexact_library_app T 0 0\n".into(),
        };
        assert!(check(
            &options,
            false,
            &plan,
            &with_lib,
            &with_dex,
            &with_jni,
            &bad_exports
        )
        .unwrap_err()
        .contains("expected"));

        // Kotlin APK must keep JniBridge, JniSession, and ExactAppEntry past R8.
        std::fs::remove_file(dir.path().join("app.rs")).unwrap();
        std::fs::write(
            dir.path().join("app.kt"),
            "val exactApp = exactExport(::Notes, \"greeting\")\n",
        )
        .unwrap();
        let missing_keep = check(
            &options, false, &plan, &with_lib, &with_dex, &with_jni, &tools,
        )
        .unwrap_err();
        assert!(missing_keep.contains("JniBridge"), "{missing_keep}");
        let kotlin_dex = HashSet::from([
            NATIVE_CLASS.to_owned(),
            "exact.app.JniBridge".to_owned(),
            "exact.app.JniSession".to_owned(),
            "ExactAppEntry".to_owned(),
        ]);
        assert_eq!(
            check(
                &options,
                false,
                &plan,
                &with_lib,
                &kotlin_dex,
                &with_jni,
                &tools
            )
            .unwrap(),
            Some(vec!["greeting".into()])
        );
    }

    #[test]
    fn an_app_is_debuggable_exactly_when_it_takes_edited_code() {
        let debuggable = "package: name='dev.exact.x'\napplication-debuggable\n";
        let ordinary = "package: name='dev.exact.x'\n";
        for (badge, takes_edits, passes) in [
            (debuggable, true, true),
            (ordinary, false, true),
            (debuggable, false, false),
            (ordinary, true, false),
        ] {
            assert_eq!(verify::debuggable(badge, takes_edits).is_ok(), passes);
        }
    }
}

/// Checks that the DEX has the background and transfer services exactly when the compiled code
/// uses them, and removes their declarations from the manifest `tree`.
pub(super) fn check_services(
    mut tree: String,
    dex: &HashSet<String>,
    manifest: Option<&serde_json::Value>,
    app: Option<&Path>,
) -> Result<String> {
    let need = match (manifest, app) {
        (Some(manifest), Some(app)) => Some(if app_code::present(app) {
            exact_library_build::services_need(app, manifest, exact_library_build::Host::Android)
        } else {
            Default::default()
        }),
        _ => None,
    };
    let background = dex.contains("exact.android.LibraryBackgroundService");
    reject_if!(need.is_some_and(|need| need.background != background) =>
        "LibraryBackgroundService in DEX disagrees with compiled app-code background tasks. Rebuild the APK.");
    if background {
        tree = library_background_tree(&tree)?;
    }
    let transfers = dex.contains("exact.android.LibraryTransferService");
    reject_if!(need.is_some_and(|need| need.transfers != transfers) =>
        "LibraryTransferService in DEX disagrees with the background transfers of the compiled app code. Rebuild the APK.");
    if transfers {
        tree = library_transfer_tree(&tree)?;
    }
    Ok(tree)
}
