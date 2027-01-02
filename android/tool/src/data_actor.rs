//! WebSocket admission and packaging for `dataActor` (LLP 1192 D1).
use crate::Result;
use std::collections::HashSet;
use std::path::Path;

/// The Kotlin side of the WebSockets.
const NATIVE: &str = "exact.android.DataActorNative";
const STUB: &str = "exact.android.DataActorStubKt";
const EXPORTS: [&str; 2] = [
    "Java_exact_android_DataActorNative_addresses",
    "Java_exact_android_DataActorNative_install",
];

pub(super) const CALLBACKS: [&str; 2] = [
    "Java_exact_android_LibrarySocketsNative_onEvent",
    "Java_exact_android_LibrarySocketsNative_release",
];

fn declarations(app: &Path) -> Result<Option<exact_js_admit::GrantExport>> {
    let entry = app.join("app.ts");
    match std::fs::read_to_string(&entry) {
        Ok(text) => exact_js_admit::check_app_grants(&text).map_err(|e| e.message.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", entry.display())),
    }
}

/// A release checks even grants dropped by the bundler. Only the retained ones select the client.
pub fn admit(app: &Path, module: &[u8], development: bool) -> Result<bool> {
    let manifest = contract::Manifest::read(app)?;
    if manifest.data_actor().is_empty() {
        return Ok(false);
    }
    let sockets = exact_js_ibex::socket_grants(module).map_err(|e| e.to_string())?;
    let rust = manifest.json.pointer("/rust/module").is_some();
    if rust || !development {
        let declared = declarations(app)?;
        if !development {
            contract::Manifest::require_secure_sockets(&sockets)?;
            if let Some(grants) = &declared {
                contract::Manifest::require_secure_sockets(&grants.sockets)?;
            }
        }
        if rust {
            let secrets = exact_js_ibex::secret_grants(module).map_err(|e| e.to_string())?;
            let asked = declared.is_some_and(|g| !g.sockets.is_empty() || !g.secrets.is_empty());
            reject_if!(asked || !sockets.is_empty() || !secrets.is_empty() =>
                "Android cannot give `net.websocket` or `secret.keep` to `dataActor` beside `rust.module`. Remove rust.module or the grants from app.ts.");
        }
    }
    Ok(!sockets.is_empty())
}

/// Without the app folder, check the packaged bytecode against DEX and JNI.
pub(crate) fn check(
    manifest: Option<&contract::Manifest>,
    module: Option<&[u8]>,
    host_dev: bool,
    dex: &HashSet<String>,
    exports: &HashSet<&str>,
) -> Result<bool> {
    let packed = dex.contains(NATIVE);
    reject_if!(dex.contains(STUB) => "DEX leaked compile-only {STUB}");
    if manifest.is_some() || packed {
        let actor = manifest.is_none_or(|m| !m.data_actor().is_empty());
        let sockets = match module.filter(|_| actor) {
            Some(module) => exact_js_ibex::socket_grants(module).map_err(|e| e.to_string())?,
            None => Vec::new(),
        };
        if !host_dev {
            contract::Manifest::require_secure_sockets(&sockets)?;
        }
        reject_if!(sockets.is_empty() == packed =>
            "{NATIVE} in DEX disagrees with the grants of app.ts. Rebuild the APK.");
    }
    if packed {
        reject_if!(!dex.contains("exact.android.LibrarySocketsNative")
            || !CALLBACKS.iter().all(|name| exports.contains(name)) =>
            "{NATIVE} requires the WebSocket client and its JNI callbacks. Rebuild the APK.");
    }
    for export in EXPORTS {
        reject_if!(exports.contains(export) != packed =>
            "{NATIVE} and the JNI export {export} must ship together. Rebuild the APK.");
    }
    Ok(packed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_js_ibex_compile::{compile_bundle, BundleInput};

    fn app(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            std::fs::write(dir.path().join(name), text).unwrap();
        }
        dir
    }

    fn module(grant: &str) -> Vec<u8> {
        let source = "const notes = () => 1;\nexport { notes };";
        let range = source.find("export").unwrap()..source.len();
        let names = [("notes".into(), "notes".into())];
        let input = BundleInput::admit(source, range.clone(), &names).unwrap();
        let code = compile_bundle("app.bundle.mjs", &input, Some(range)).unwrap();
        let grants = [grant.to_owned()];
        let code = match grant.split(' ').next() {
            Some("secret.keep") => code.with_secret_grants(&grants),
            _ => code.with_fetch_grants(&grants),
        };
        code.confined_actor().bytes
    }

    const FETCH: &str = "net.fetch https://a.example.test";
    const SOCKET: &str = "net.websocket wss://a.example.test";
    const SECRET: &str = "secret.keep notes.token";
    const LISTED: &str = r#"{"app":{"id":"com.example.notes","name":"Notes"},"dataActor":{"scope":"session-reset","sources":["notes"]}}"#;

    #[test]
    fn releases_link_only_the_requested_client_and_require_secure_sockets() {
        let notes = app(&[("app.json", LISTED), ("app.ts", "")]);
        let admit = |grant: &str, development| admit(notes.path(), &module(grant), development);
        for development in [false, true] {
            assert_eq!(admit(FETCH, development), Ok(false));
            assert_eq!(admit(SECRET, development), Ok(false));
            assert_eq!(admit(SOCKET, development), Ok(true));
        }
        for origin in [
            "ws://127.0.0.1",
            "ws://*.example.org",
            "ws:",
            "local-network",
        ] {
            let line = format!("net.websocket {origin}");
            assert_eq!(admit(&line, true), Ok(true));
            let source = format!(r#"export const grants = "{line}""#);
            std::fs::write(notes.path().join("app.ts"), source).unwrap();
            for grant in [&*line, FETCH] {
                let why = admit(grant, false).unwrap_err();
                assert!(why.contains("net.websocket wss://"), "{why}");
            }
        }
    }

    #[test]
    fn compiled_sources_and_account_calls_can_share_the_apk() {
        let code = app(&[("app.json", LISTED), ("app.rs", ""), ("app.ts", "")]);
        let account = include_str!("../../hybrid/tests/fixtures/account/app.json").replacen(
            '{',
            r#"{"dataActor":{"scope":"session-reset","sources":["notes"]},"#,
            1,
        );
        let login = app(&[("app.json", &account), ("app.ts", "")]);
        for app in [code, login] {
            for dev in [true, false] {
                assert_eq!(admit(app.path(), &module(SOCKET), dev), Ok(true));
                assert_eq!(admit(app.path(), &module(SECRET), dev), Ok(false));
            }
        }
    }

    #[test]
    fn rust_module_still_refuses_even_unused_grants() {
        let manifest = LISTED.replacen('{', r#"{"rust":{"module":{"package":"notes"}},"#, 1);
        let code = app(&[("app.json", &manifest)]);
        for grant in [SOCKET, SECRET] {
            let source = format!(r#"export const grants = "{grant}""#);
            std::fs::write(code.path().join("app.ts"), source).unwrap();
            for dev in [true, false] {
                let why = admit(code.path(), &module(FETCH), dev).unwrap_err();
                assert!(why.contains("rust.module"), "{why}");
            }
        }
    }

    #[test]
    fn the_apk_agrees_with_the_grants() {
        let notes = app(&[("app.json", LISTED)]);
        let manifest = contract::Manifest::read(notes.path()).unwrap();
        let (socket, fetch, secret) = (module(SOCKET), module(FETCH), module(SECRET));
        let with = (
            HashSet::from([
                NATIVE.to_owned(),
                "exact.android.LibrarySocketsNative".to_owned(),
            ]),
            EXPORTS.into_iter().chain(CALLBACKS).collect(),
        );
        let none = (HashSet::new(), HashSet::new());
        let check = |module: &[u8], dev, (dex, exports): &(_, _)| {
            check(Some(&manifest), Some(module), dev, dex, exports)
        };
        assert_eq!(check(&socket, true, &with), Ok(true));
        assert_eq!(check(&fetch, false, &none), Ok(false));
        assert_eq!(check(&secret, true, &none), Ok(false));
        assert_eq!(check(&socket, false, &with), Ok(true));
        let insecure = module("net.websocket ws://127.0.0.1");
        assert!(check(&insecure, false, &with).is_err());
        assert!(check(&socket, false, &none).is_err());
        assert_eq!(check(&secret, false, &none), Ok(false));
        assert!(check(&fetch, true, &with).is_err());
        assert!(check(&socket, true, &none).is_err());
        assert!(super::check(None, Some(&insecure), false, &with.0, &with.1).is_err());
        assert!(super::check(None, Some(&socket), true, &with.0, &HashSet::from(EXPORTS)).is_err());
        assert!(super::check(
            None,
            Some(&socket),
            true,
            &with.0,
            &HashSet::from(CALLBACKS)
        )
        .is_err());
    }
}
