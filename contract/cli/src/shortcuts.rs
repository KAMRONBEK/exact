//! Warnings for button shortcuts that a game's keys or a Windows host take.

use super::*;

/// The buttons whose `aria-keyshortcuts` chord types a key the game's
/// `Actions` also bind (LLP 1132 D11), as warnings: on every host the
/// shortcut takes that press, the key with exactly the chord's modifiers,
/// first, so the world does not hear it while the button shows; the key
/// with other modifiers still reaches the world. With a stale or missing
/// `.shells/keys.json`, a warning saying so. In an app with a Windows host,
/// the chords that never reach it there (LLP 1115.004 D9.6). For the web, a
/// shortcut that waits for `web_shortcuts`. Empty for an
/// app that declares no shortcut.
pub fn shortcut_findings(path: &Path) -> Result<Vec<CompileError>, Vec<CompileError>> {
    let src = read_source(path).map_err(|e| vec![e])?;
    let app_root = app_root(path)?;
    let (file, sources) = sources::load(path, &src, &app_root)?;
    contract_lower::check_collection_port(&file).map_err(|e| sources.resolve(e.into()))?;
    Ok(shortcut_warnings(&file, &app_root)
        .into_iter()
        .map(|e| sources.resolve(e))
        .collect())
}

fn shortcut_warnings(file: &contract_syntax::File, app_root: &Path) -> Vec<CompileError> {
    shortcut_warnings_with_manifest(file, app_root, None, None)
}

pub(super) fn shortcut_warnings_with_manifest(
    file: &contract_syntax::File,
    app_root: &Path,
    manifest: Option<&Manifest>,
    host: Option<&str>,
) -> Vec<CompileError> {
    if !contract_analyze::declares_shortcuts(file) {
        return Vec::new();
    }
    let mut out: Vec<CompileError> = match windows_host(app_root, manifest) {
        true => contract_analyze::check_windows_shortcuts(file)
            .into_iter()
            .map(|e| CompileError {
                pass: "warning",
                ..e.into()
            })
            .collect(),
        false => Vec::new(),
    };
    // A script in the page's head may read the keys.
    let own = |m: &Manifest| {
        m.json.get("web_shortcuts").is_some() || m.json.pointer("/host/web/head").is_some()
    };
    if host == Some("web") && !manifest.is_some_and(own) {
        out.extend(
            contract_analyze::check_web_shortcuts(file).map(|e| CompileError {
                pass: "warning",
                ..e.into()
            }),
        );
    }
    out.extend(game_shortcut_warnings(file, app_root, host));
    out
}

/// Whether the app has a Windows host: `app.json` declares `host.windows`,
/// or the app has a Windows crate (`windows/Cargo.toml`) to build one.
fn windows_host(app_root: &Path, manifest: Option<&Manifest>) -> bool {
    app_root.join("windows/Cargo.toml").is_file()
        || manifest.map_or_else(
            || Manifest::read(app_root).is_ok_and(|m| m.json.pointer("/host/windows").is_some()),
            |m| m.json.pointer("/host/windows").is_some(),
        )
}

fn game_shortcut_warnings(
    file: &contract_syntax::File,
    app_root: &Path,
    host: Option<&str>,
) -> Vec<CompileError> {
    let keys = app_root.join(".shells/keys.json");
    let stale = |message: String| CompileError {
        pass: "warning",
        id: "analyze-shortcut-keys-stale".into(),
        message,
        span: Span::default(),
        file: Some(keys.as_path().into()),
        related: Box::new([]),
    };
    // A game built before its GPU build wrote the keys: say so, rather
    // than check against none.
    if !keys.is_file() {
        return match app_root.join(".shells/surfaces.json").is_file() {
            true => vec![stale("no .shells/keys.json, so button shortcuts are not checked against the game's `Actions`; a web or native build writes it".into())],
            false => Vec::new(),
        };
    }
    let mut out: Vec<CompileError> =
        contract_analyze::check_shortcut_keys(file, &surface::keys(app_root), host)
            .into_iter()
            .map(|e| CompileError {
                pass: "warning",
                ..e.into()
            })
            .collect();
    if let Some(newer) = surface::newer_rust_than(app_root, ".shells/keys.json") {
        out.push(stale(format!(
            ".shells/keys.json is older than {}: it names the keys of the game's last GPU build; a web or native build rewrites it",
            newer.display()
        )));
    }
    out
}
