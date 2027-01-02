//! Whether a web page runs `app.ts`, and why its TypeScript cannot import a package. The compiler
//! and the web publisher both ask here.
use serde_json::Value;
use std::path::Path;

/// The functions of `app.ts` that the page calls for files, besides the sources.
pub const FILE_HANDLERS: [&str; 3] = ["pickFiles", "saveFile", "shareFiles"];

/// Whether app.json runs the app's web code with the privileges of the page.
pub fn app_sources(manifest: &Value) -> bool {
    manifest["modules"]
        .as_array()
        .is_some_and(|tags| tags.iter().any(|tag| tag == "app-sources"))
}

/// The app's own web module, which takes the place of `app.ts` in a page with `app-sources`.
pub fn app_web_entry(app: &Path) -> Option<&'static str> {
    let dir = app.join("modules/web");
    ["index.mjs", "index.js"]
        .into_iter()
        .find(|name| dir.join(name).is_file())
}

/// Whether the page runs `app.ts`. `sources` says that it reads a source that compiled code does
/// not answer, and `handlers` that it calls one of [`FILE_HANDLERS`].
pub fn runs(app: &Path, manifest: &Value, sources: bool, handlers: bool) -> bool {
    if app_sources(manifest) {
        (sources || handlers) && app_web_entry(app).is_none()
    } else {
        sources
    }
}

/// The setting of app.json that keeps every package from the page's TypeScript.
pub fn bundling(manifest: &Value) -> Option<&'static str> {
    if app_sources(manifest) {
        Some("app-sources")
    } else {
        (!manifest["dataActor"].is_null()).then_some("dataActor")
    }
}

/// Why the page's TypeScript cannot import `package`, which works on `hosts`, and what to do.
/// `missing` is the reason of a package that the web does not have, without [`bundling`].
pub fn refusal(
    bundling: Option<&str>,
    package: &str,
    hosts: &[&str],
    missing: Option<&str>,
) -> String {
    let why = match bundling {
        Some(setting) => {
            format!("With `{setting}` in app.json, TypeScript on the web cannot call a package.")
        }
        None => {
            let why = missing.unwrap_or("The web does not have it");
            format!("{}.", why.trim_end_matches('.'))
        }
    };
    let remedy = if hosts.contains(&"web") {
        "Remove the import and call the package from Contract.".to_owned()
    } else if let Some(host) = hosts.first() {
        format!("Remove the import, or read the sources of app.ts only on those platforms, as under `if page.platform == \"{host}\":` in Contract.")
    } else {
        "Remove the import.".to_owned()
    };
    let works = match hosts.split_last() {
        None => String::new(),
        Some((only, [])) => format!(" The package works on {only}."),
        Some((last, rest)) => format!(" The package works on {} and {last}.", rest.join(", ")),
    };
    format!("The web page cannot run this import of `{package}`. {why}{works} {remedy}")
}
