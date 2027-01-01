//! A development save of `app.ts` that changes only what its module does (LLP 1243.001 D5).
//!
//! The documents name the module by an address that its contents decide. When every other input
//! is as it was, the last build's documents differ from the new ones only in that address, in the
//! addresses of the scripts that hold it and in the digest of the inputs.

use crate::{
    app_data::esm::AppModule, chunk_api, modules::Modules, plan::Plan, ColdEntries, Prepared,
};
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine as _;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

type Files = BTreeMap<String, Vec<u8>>;

/// The files of `app.ts` in a publication.
pub(crate) struct Module {
    entry: String,
    files: Files,
    /// What the documents can know of the module, without its address.
    facts: String,
}

impl Module {
    /// Read the module before its files join the others.
    pub(crate) fn read(app: &AppModule, modules: &Modules, assets: &Files) -> Option<Self> {
        let mut app = app.clone();
        let mut modules = modules.clone();
        let calls = crate::app_data::esm::stateless_calls(&app.assets);
        let mut files = std::mem::take(&mut app.assets);
        // Only the entry may move in the document. Keep all other addresses in the facts,
        // including the separate TypeScript module of a combined entry.
        let entry = if modules.bundled_app_ts {
            let entry = std::mem::take(modules.loaders.get_mut("app")?);
            let (directory, _) = entry.rsplit_once('/')?;
            let prefix = format!("{directory}/");
            files.extend(
                assets
                    .iter()
                    .filter(|(path, _)| path.starts_with(&prefix))
                    .map(|(path, bytes)| (path.clone(), bytes.clone())),
            );
            entry
        } else if app.typescript {
            std::mem::take(&mut app.asset_path)
        } else {
            return None;
        };
        let facts = format!("{modules:?}{app:?}{calls}");
        files.contains_key(&entry).then_some(Self {
            entry,
            files,
            facts,
        })
    }

    /// The module with a digest of the site's other inputs: `others`, the plan, how its documents
    /// open, and the assets that are not among `inputs`.
    pub(crate) fn edit<'a>(
        self,
        others: impl Iterator<Item = (&'a String, &'a Vec<u8>)>,
        plan: &[u8],
        entries: ColdEntries,
        (assets, inputs): (&crate::assets::Cache, &Files),
    ) -> Option<Edit> {
        let mut digest = Sha256::new();
        let others = others.flat_map(|(name, bytes)| [name.as_bytes(), bytes]);
        // A page can quote the module's URL as text. Only projection can tell those
        // occurrences from the imports.
        let entry = memchr::memmem::Finder::new(self.entry.as_bytes());
        for part in others.chain([plan, self.facts.as_bytes(), &[entries as u8]]) {
            if entry.find(part).is_some() {
                return None;
            }
            digest.update((part.len() as u64).to_le_bytes());
            digest.update(part);
        }
        crate::assets::fingerprint(&mut digest, assets, inputs);
        Some(Edit {
            environment: digest.finalize().into(),
            entry: self.entry,
            module: self.files,
        })
    }
}

/// What a build has read when it could still take the last site.
pub(crate) struct Edit {
    /// A digest of every input of the site but the contents of its module.
    environment: [u8; 32],
    entry: String,
    module: Files,
}

/// The last site of a development session.
#[derive(Default)]
pub(crate) struct Cache {
    last: Option<(Edit, Prepared)>,
    pub(crate) translation: Option<Box<crate::translation_edit::Edit>>,
    #[cfg(test)]
    pub(crate) reused: usize,
    #[cfg(test)]
    pub(crate) compilations: usize,
    #[cfg(test)]
    pub(crate) projections: usize,
}

impl Cache {
    pub(crate) fn keep(&mut self, edit: Edit, site: &Prepared) {
        let regions = site.regions.as_ref();
        let whole = regions.is_none_or(|regions| regions["client_shell"] == true);
        self.last = (whole && site.route_loading.is_none()).then(|| (edit, copied(site)));
    }

    pub(crate) fn forget(&mut self) {
        self.last = None;
    }

    /// The site of a build that differs from the last only in its module.
    pub(crate) fn reuse(
        &mut self,
        edit: &Edit,
        inputs_sha256: &str,
        plan: &Plan,
        manifest: &serde_json::Value,
        head: &chunk_api::HeadSources,
    ) -> Option<Prepared> {
        let (last, site) = self.last.as_ref()?;
        if last.environment != edit.environment || last.module.len() != edit.module.len() {
            return None;
        }
        let mut site = copied(site);
        for name in last.module.keys() {
            site.files.remove(name);
        }
        // The bundler may rename and reorder lazy chunks. Replace them as a set. If a
        // document also names a disappearing chunk, only projection can update that link.
        for name in last.module.keys() {
            if name != &last.entry && !edit.module.contains_key(name) {
                let chunk = name.rsplit('/').next()?.as_bytes();
                if site
                    .files
                    .values()
                    .any(|bytes| memchr::memmem::find(bytes, chunk).is_some())
                {
                    return None;
                }
            }
        }
        let docs =
            |rows: &serde_json::Value| Some(rows.as_object()?.keys().cloned().collect::<Vec<_>>());
        let mut renamed = Names::from([
            (last.entry.clone(), edit.entry.clone()),
            (site.inputs_sha256, inputs_sha256.to_owned()),
        ]);
        renamed.retain(|old, new| old != new);
        (site.files, renamed) = readdressed(site.files, &renamed);
        if let Some(regions) = &mut site.regions {
            if let Some(text) = replaced(regions.to_string().as_bytes(), &renamed) {
                *regions = serde_json::from_slice(&text).ok()?;
            }
            for file in docs(&regions["policies"])? {
                sort_import_map(site.files.get_mut(&file)?)?;
            }
        }
        site.files.extend(edit.module.clone());
        site.inputs_sha256 = inputs_sha256.to_owned();
        // Read the inline scripts, including import maps, from the updated documents.
        let map = chunk_api::ImportMap::default();
        let split = site
            .regions
            .as_mut()
            .map(|regions| &mut regions["policies"]);
        for rows in site.head_policies.iter_mut().chain(split) {
            *rows = chunk_api::policies(
                &docs(rows)?,
                &site.files,
                &map,
                false,
                plan.facts.links_wasm(),
                plan.facts.modules.workers,
                head,
            )
            .ok()?;
        }
        if let Some((rows, worker, _)) = &mut site.reader_policies {
            (*rows, *worker) =
                chunk_api::reader_policies(&docs(rows)?, &site.files, &map, plan, manifest, head)
                    .ok()?;
            if let Some(regions) = &mut site.regions {
                regions["policies"] = rows.clone();
            }
        }
        #[cfg(test)]
        {
            self.reused += 1;
        }
        Some(site)
    }
}

/// The caller supplies the new build's plan, assets and lowering witness.
fn copied(site: &Prepared) -> Prepared {
    Prepared {
        head_policies: site.head_policies.clone(),
        reader_policies: site.reader_policies.clone(),
        permissions_policy: site.permissions_policy.clone(),
        local_workers: site.local_workers,
        statuses: site.statuses.clone(),
        files: site.files.clone(),
        inputs_sha256: site.inputs_sha256.clone(),
        closure: site.closure.clone(),
        regions: site.regions.clone(),
        control_needs: site.control_needs.clone(),
        static_route_reasons: site.static_route_reasons.clone(),
        long_list_hints: site.long_list_hints.clone(),
        warnings: site.warnings.clone(),
        enumerated_urls: site.enumerated_urls.clone(),
        ..Prepared::default()
    }
}

type Names = BTreeMap<String, String>;

/// `files` with the new names. A file that holds one gets another digest, so what names the file
/// by its digest changes too. Returns every name that changed.
fn readdressed(mut files: Files, names: &Names) -> (Files, Names) {
    let mut renamed = names.clone();
    let changed = loop {
        let changed: Files = files
            .iter()
            .filter_map(|(name, bytes)| Some((name.clone(), replaced(bytes, &renamed)?)))
            .collect();
        let mut next = names.clone();
        for (name, bytes) in &changed {
            let [old, new] = [&files[name], bytes].map(Sha256::digest);
            next.insert(STANDARD.encode(old), STANDARD.encode(new));
            let [old, new] = [old, new].map(|d| (URL_SAFE_NO_PAD.encode(d), format!("{d:x}")));
            next.insert(old.0, new.0);
            if name.contains(&old.1[..12]) {
                next.insert(name.clone(), name.replace(&old.1[..12], &new.1[..12]));
            }
        }
        if next == renamed {
            break changed;
        }
        renamed = next;
    };
    for (name, bytes) in changed {
        files.remove(&name);
        let name = replaced(name.as_bytes(), &renamed)
            .map(|name| String::from_utf8(name).expect("an ASCII digest"))
            .unwrap_or(name);
        files.insert(name, bytes);
    }
    (files, renamed)
}

/// Put a split document's import map back in the order of its addresses.
fn sort_import_map(html: &mut Vec<u8>) -> Option<()> {
    // The site can give the tag more attributes, before or after this one.
    let tag = memchr::memmem::find(html, br#"type="importmap""#)?;
    let from = tag + memchr::memchr(b'>', &html[tag..])? + 1;
    let to = from + memchr::memmem::find(&html[from..], b"</script>")?;
    let map: serde_json::Value = serde_json::from_slice(&html[from..to]).ok()?;
    html.splice(
        from..to,
        crate::sanitize::escape_inline_script(&map.to_string()).bytes(),
    );
    Some(())
}

/// `bytes` with the new names, or `None` if it holds no old one.
fn replaced(bytes: &[u8], names: &Names) -> Option<Vec<u8>> {
    let mut out: Option<Vec<u8>> = None;
    // A digest without `+` and `/` has the same letters in a file name as in an `integrity`, which
    // adds padding. Backwards, the padded name comes first and keeps its own alphabet.
    for (old, new) in names.iter().rev() {
        let text = out.as_deref().unwrap_or(bytes);
        let mut places = memchr::memmem::find_iter(text, old).peekable();
        if places.peek().is_none() {
            continue;
        }
        let mut next = Vec::with_capacity(text.len());
        let mut from = 0;
        for at in places {
            next.extend_from_slice(&text[from..at]);
            next.extend_from_slice(new.as_bytes());
            from = at + old.len();
        }
        next.extend_from_slice(&text[from..]);
        out = Some(next);
    }
    out
}

#[cfg(test)]
#[path = "module_edit_tests.rs"]
mod tests;
