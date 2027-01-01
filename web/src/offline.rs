//! A site that opens without a connection: `host.web.offline` in `app.json` (LLP 1172.011 E13).
//!
//! `offline.js` allows for these differences between hosts and browsers:
//! - A host can add a slash to a route, or serve a page only under its file name.
//! - Browsers load media in parts, and WebKit plays it only from a 206 answer, so the worker cuts a part out of
//!   the stored file. It does not ask the server first: a browser can begin such an answer from its own HTTP
//!   cache and break it off without a connection, which stops the player.
//! - After a restart WebKit starts a waiting version without sending `activate`, and Firefox can lose the
//!   worker if it quits while `activate` has work to do. So a visit deletes the files of earlier versions,
//!   once the site still publishes the version that runs. Until then they may belong to an install that
//!   failed and will go on.
use crate::{assets::Cache, modules, routes::select_template};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// At the root, because a worker answers only for its own directory. Every version has this name.
pub(crate) const WORKER: &str = "exact-offline.js";
/// The script of each document. It installs the worker.
pub(crate) const START: &str = concat!("<script>", include_str!("offline-start.js"), "</script>");

/// Whether a document's policy must allow a worker of its own origin.
pub(crate) fn links_worker(files: &BTreeMap<String, Vec<u8>>) -> bool {
    let workers = [
        WORKER,
        crate::modules::PUSH_WORKER,
        crate::admission::auth::WORKER,
    ];
    workers.iter().any(|worker| files.contains_key(*worker))
}

/// The files and folders of the app and its packages that a browser stores only once a page has
/// loaded them. `None` for a site without a worker.
pub(crate) fn declared(manifest: &serde_json::Value) -> Option<Vec<&str>> {
    let offline = manifest.pointer("/host/web/offline")?;
    let except = offline["except"].as_array();
    (offline == true || except.is_some()).then(|| {
        let names = except.into_iter().flatten();
        names.filter_map(|name| name.as_str()).collect()
    })
}

/// The published paths of what `except` names. The site opens without them, so none may be a font,
/// style sheet or script of its pages or a script that its module starts with.
fn left_out(
    files: &BTreeMap<String, Vec<u8>>,
    assets: &Cache,
    except: &[&str],
    app: &Path,
    modules: &modules::Modules,
) -> Result<BTreeSet<String>, String> {
    if except.is_empty() {
        return Ok(BTreeSet::new());
    }
    let scripts = modules.opening_scripts(files);
    let own = files
        .keys()
        .filter_map(|path| Some((modules::source_name(app, path)?, path)));
    let named: Vec<_> = assets
        .iter()
        .map(|(name, asset)| (name.clone(), asset.published_path()))
        .chain(own)
        .collect();
    let mut later = BTreeSet::new();
    for entry in except {
        let within = |name: &str| {
            let rest = name.strip_prefix(entry);
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        for (name, path) in named.iter().filter(|(name, _)| within(name)) {
            let opens = |end: &&str| path.ends_with(*end);
            let page = [".woff2", ".css", ".js", ".mjs"].iter().any(opens);
            let part = if page && assets.contains_key(name) {
                "a font, style sheet or script of its pages"
            } else if scripts.contains(*path) {
                "a script that its module starts with"
            } else {
                later.insert((*path).clone());
                continue;
            };
            return Err(format!(
                "host.web.offline.except lists {entry:?}, but the site cannot open without {name}, {part}"
            ));
        }
        if !named.iter().any(|(name, _)| within(name)) {
            return Err(format!(
                "host.web.offline.except lists {entry:?}, but the build publishes no such file or folder"
            ));
        }
    }
    Ok(later)
}

/// Writes the worker over the place kept for it, with the digest of every other file. Nothing may
/// join the publication after it.
pub(crate) fn finish(
    files: &mut BTreeMap<String, Vec<u8>>,
    assets: &Cache,
    except: &[&str],
    app: &Path,
    modules: &modules::Modules,
    editor: Option<&str>,
) -> Result<(), String> {
    if files.remove(WORKER).is_some() {
        let later = left_out(files, assets, except, app, modules)?;
        let mut known: BTreeMap<&str, String> = files
            .iter()
            .map(|(name, bytes)| (name.as_str(), format!("{:x}", Sha256::digest(bytes))))
            .collect();
        // A stored response includes the ancestor policy. Keep the content digest
        // first for integrity, and version only documents when the editor changes.
        if let Some(editor) = editor {
            let suffix = format!("-{}", crate::chunk_api::digest(editor.as_bytes()));
            for (file, key) in &mut known {
                if file.ends_with(".html") {
                    key.push_str(&suffix);
                }
            }
        }
        for file in crate::assets::published(assets) {
            known.insert(&file.path, file.digest.clone());
        }
        // The worker carries the route table itself.
        known.remove("routes.json");
        let table = files.get("routes.json").map_or(&b"null"[..], |t| t);
        let list = match later.is_empty() {
            true => String::new(),
            false => format!(",later={}", serde_json::json!(later)),
        };
        let script = select_template(include_str!("offline.js"), "preview", editor.is_some());
        let worker = format!(
            "const files={},table={}{list};\n{}{}",
            serde_json::json!(known),
            String::from_utf8_lossy(table),
            include_str!("../serve/route-pattern.js").replace("export ", ""),
            select_template(&script, "later", !later.is_empty())
        );
        files.insert(WORKER.into(), worker.into_bytes());
    }
    Ok(())
}
