//! The WebSockets and secrets of `dataActor`, which only a development APK has (LLP 1192 D1).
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

/// What a confined module asks for beyond HTTP, in words for the author.
fn asked(module: &[u8], app: Option<&Path>) -> Result<Vec<&'static str>> {
    let sockets = exact_js_ibex::socket_grants(module).map_err(|e| e.to_string())?;
    let secrets = exact_js_ibex::secret_grants(module).map_err(|e| e.to_string())?;
    // Bundling drops unused grants. An APK that refuses either grant checks declarations too.
    let (mut sockets, mut secrets) = (!sockets.is_empty(), !secrets.is_empty());
    if let Some(entry) = app.map(|app| app.join("app.ts")) {
        match std::fs::read_to_string(&entry) {
            Ok(text) => {
                if let Some(grants) =
                    exact_js_admit::check_app_grants(&text).map_err(|e| e.message)?
                {
                    sockets |= !grants.sockets.is_empty();
                    secrets |= !grants.secrets.is_empty();
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", entry.display())),
        }
    }
    let asked = [(sockets, "`net.websocket`"), (secrets, "`secret.keep`")];
    Ok(asked.into_iter().filter(|a| a.0).map(|a| a.1).collect())
}

/// Whether the module of `dataActor` opens WebSockets, after the refusal of an APK that cannot
/// carry them or its secrets.
pub fn admit(app: &Path, module: &[u8], development: bool) -> Result<bool> {
    let manifest = contract::Manifest::read(app)?;
    if manifest.data_actor().is_empty() {
        return Ok(false);
    }
    let beside = if manifest.json.get("auth").is_some() {
        Some("`auth`".into())
    } else if let Some(file) = exact_library_build::file(app) {
        let file = file.file_name().unwrap_or_default().to_string_lossy();
        Some(format!("`{file}`"))
    } else if manifest.json.pointer("/rust/module").is_some() {
        Some("`rust.module`".into())
    } else {
        None
    };
    let declarations = (!development || beside.is_some()).then_some(app);
    let asked = asked(module, declarations)?;
    if asked.is_empty() {
        return Ok(false);
    }
    let asked = asked.join(" and ");
    if !development {
        return Err(format!("A release APK does not yet give {asked} to the sources of `dataActor`. Run `exact build android` without --release, or remove the grant from app.ts."));
    }
    let Some(beside) = beside else {
        return Ok(asked.contains("net.websocket"));
    };
    Err(format!("An Android app with {beside} cannot give {asked} to the sources of `dataActor` yet. Remove {beside}, or remove the grant from app.ts."))
}

/// The sockets of the actor are in a development APK whose app.ts asks for them, and in no other.
/// `module` is the app's own, and is absent without the app's folder.
pub(crate) fn check(
    app: Option<(&contract::Manifest, Option<&[u8]>)>,
    host_dev: bool,
    dex: &HashSet<String>,
    exports: &HashSet<&str>,
) -> Result<bool> {
    let packed = dex.contains(NATIVE);
    reject_if!(dex.contains(STUB) => "DEX leaked compile-only {STUB}");
    reject_if!(packed && !host_dev =>
        "Only a development APK gives WebSockets to dataActor. Remove {NATIVE} from DEX");
    if let Some((manifest, module)) = app {
        let asked = match module.filter(|_| !manifest.data_actor().is_empty()) {
            Some(module) => asked(module, None)?,
            None => Vec::new(),
        };
        reject_if!(!host_dev && !asked.is_empty() =>
            "A release APK cannot give {} to dataActor. Rebuild the APK.", asked.join(" and "));
        reject_if!(asked.contains(&"`net.websocket`") != packed =>
            "{NATIVE} in DEX disagrees with the grants of app.ts. Rebuild the APK.");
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
    fn a_release_apk_gives_the_actor_http_alone() {
        let notes = app(&[("app.json", LISTED)]);
        let admit = |grant, development| admit(notes.path(), &module(grant), development);
        assert_eq!(admit(FETCH, false), Ok(false));
        assert_eq!(admit(SOCKET, true), Ok(true));
        assert_eq!(admit(SECRET, true), Ok(false));
        for (grant, name) in [(SOCKET, "`net.websocket`"), (SECRET, "`secret.keep`")] {
            let why = admit(grant, false).unwrap_err();
            assert!(why.contains("release APK") && why.contains(name), "{why}");
        }
    }

    #[test]
    fn what_cannot_share_the_apk_is_named() {
        let code = app(&[("app.json", LISTED), ("app.rs", "")]);
        assert_eq!(admit(code.path(), &module(FETCH), true), Ok(false));
        let why = admit(code.path(), &module(SOCKET), true).unwrap_err();
        assert!(why.contains("with `app.rs`"), "{why}");
        for (grant, name) in [(SOCKET, "`net.websocket`"), (SECRET, "`secret.keep`")] {
            let source = format!(r#"export const grants = "{grant}""#);
            std::fs::write(code.path().join("app.ts"), source).unwrap();
            let why = admit(code.path(), &module(FETCH), true).unwrap_err();
            assert!(why.contains("with `app.rs`") && why.contains(name), "{why}");
        }
    }

    #[test]
    fn the_apk_agrees_with_the_grants() {
        let notes = app(&[("app.json", LISTED)]);
        let manifest = contract::Manifest::read(notes.path()).unwrap();
        let (socket, fetch, secret) = (module(SOCKET), module(FETCH), module(SECRET));
        let with = (HashSet::from([NATIVE.to_owned()]), HashSet::from(EXPORTS));
        let none = (HashSet::new(), HashSet::new());
        let check = |module: &[u8], dev, (dex, exports): &(_, _)| {
            check(Some((&manifest, Some(module))), dev, dex, exports)
        };
        assert_eq!(check(&socket, true, &with), Ok(true));
        assert_eq!(check(&fetch, false, &none), Ok(false));
        assert_eq!(check(&secret, true, &none), Ok(false));
        assert!(check(&socket, false, &with).is_err());
        assert!(check(&socket, false, &none).is_err());
        assert!(check(&secret, false, &none).is_err());
        assert!(check(&fetch, true, &with).is_err());
        assert!(check(&socket, true, &none).is_err());
        assert!(super::check(None, true, &with.0, &none.1).is_err());
    }
}
