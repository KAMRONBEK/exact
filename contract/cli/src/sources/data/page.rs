//! The packages that TypeScript imports and the web does not have.
use super::{line_span, Loader, Origin, Walked};
use crate::{
    sources::{preflight::Calls, Kind},
    PreflightDiagnostic,
};
use exact_module_schema::local::page_script;
use serde_json::Value;
use std::collections::BTreeSet;

impl Loader<'_, '_> {
    /// Refuse the import of such a package where a page that runs `app.ts` has it. A page that does
    /// not run `app.ts` leaves the package out, as it does a call for another platform.
    pub(in crate::sources) fn select_page_script(
        &mut self,
        files: &[Walked],
        compiled: &BTreeSet<String>,
        manifest: &Value,
        written: &mut Calls,
        run: &mut Option<Calls>,
    ) {
        let Some((unique, _)) = &self.imports else {
            return;
        };
        let missing: Vec<_> = self
            .package_metadata
            .iter()
            .filter_map(|(&index, metadata)| {
                let (Origin::Pinned(name) | Origin::Package { name, .. }) =
                    &self.sources.origins[index]
                else {
                    return None;
                };
                let (why, hosts) = metadata.as_ref()?.lacks_web()?;
                let imported = self.units[index].file.modules.iter().any(|m| m.imported);
                let only_here = !compiled.contains(name)
                    && !self.sources.linked_locals.contains(name)
                    && !exact_library_build::supplies_missing(self.app_root, "web", name, why);
                (imported && only_here).then(|| (index, name.clone(), why.to_owned(), hosts))
            })
            .collect();
        if missing.is_empty() {
            return;
        }
        let library = exact_library_build::sources(self.app_root, exact_library_build::Host::Web)
            .unwrap_or_default();
        let calls = run.get_or_insert_with(|| written.clone());
        let requests: BTreeSet<_> = self
            .units
            .iter()
            .flat_map(|unit| &unit.file.sources)
            .filter(|source| !source.lines.is_empty())
            .map(|source| &source.name)
            .collect();
        let sources = self.data_calls().iter().any(|name| {
            calls.contains_key(name)
                && name != "empty"
                && !exact_plan::host_owned_source(name)
                && !requests.contains(name)
                && !library.contains(name)
        });
        // A page that calls a handler which app.ts does not export is refused for that.
        let exports = &files[0].script.exports;
        let handlers = page_script::FILE_HANDLERS
            .iter()
            .any(|name| exports.contains(*name));
        let runs = page_script::runs(self.app_root, manifest, sources, handlers);
        for (index, name, why, hosts) in missing {
            let site = files.iter().filter(|_| runs).find_map(|file| {
                let mut imports = file.script.imports.iter();
                let (_, _, at) = imports
                    .find(|(id, names, _)| *id == name && (names.all || !names.names.is_empty()))?;
                Some((file, *at))
            });
            if let Some((file, at)) = site {
                let bundling = page_script::bundling(manifest);
                let message = page_script::refusal(bundling, &name, &hosts, Some(&why));
                let span = line_span(&file.script.text, at);
                let refusal =
                    PreflightDiagnostic::unsupported_import(&file.file, span, name, message);
                self.declaration_diagnostics.push(refusal);
            }
            // The whole program keeps the calls for the checks of app.json.
            for m in &mut self.units[index].file.modules {
                if m.imported {
                    if let Some(key) = unique[index].get(&(Kind::Call, m.name.clone())) {
                        written.entry(key.clone()).or_default();
                        m.imported = false;
                    }
                }
            }
        }
    }
}
