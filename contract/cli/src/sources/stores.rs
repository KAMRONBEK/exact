//! Loading the files of an app with stores (LLP 1035.005.004).

use super::{uses, Loader, Refused};
use crate::CompileError;
use contract_lower::var_tokens::{rewrite_inputs, Tokens};
use contract_syntax::scope::{summary, FileRefSummary};
use contract_syntax::{File, Partial, Span, TypeExpr};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

/// Lift the stores of `file`, then resolve the tokens in what its components pass on: an argument
/// of a store is in the members by then. Returns each `var()` whose fallback was dropped.
pub(super) fn lift(
    file: &mut File,
    tokens: Option<&Tokens>,
) -> Result<Vec<(Span, String)>, Vec<CompileError>> {
    contract_syntax::stores::lift(file).map_err(|e| vec![e.into()])?;
    let Some(tokens) = tokens else {
        return Ok(Vec::new());
    };
    let inputs = rewrite_inputs(file, tokens);
    if !inputs.refused.is_empty() {
        return Err(inputs.refused.into_iter().map(CompileError::from).collect());
    }
    Ok(inputs.fallbacks)
}

/// Run `pass` over the components and the stores of `file`. A member of a store that a component
/// owns is refused there too, and is reported once.
pub(super) fn desugar(
    file: &mut File,
    pass: impl FnOnce(&mut File) -> Result<(), Vec<CompileError>>,
) -> Result<(), Vec<CompileError>> {
    let stores = !file.stores().is_empty();
    file.with_stores(pass).map_err(|mut errors| {
        let mut told = Vec::new();
        errors.retain(|e| {
            let new = !stores || !told.contains(e);
            told.extend(new.then(|| e.clone()));
            new
        });
        errors
    })
}

impl Loader<'_, '_> {
    /// Parse a file, without stores once no file is known to declare one.
    pub(super) fn parse(
        &mut self,
        path: &Path,
        src: &str,
        source_id: u32,
    ) -> Result<(File, Option<Arc<FileRefSummary>>), Partial> {
        if !self.other_stores {
            let file = contract_syntax::parse_source_without_stores(src, source_id)?;
            let summary = Arc::new(summary(&file));
            return Ok((file, Some(summary)));
        }
        match (self.cx).try_parse_cached(&mut self.file_load, path, src, source_id) {
            Some(parsed) => parsed.map(|(file, summary)| (file, Some(summary))),
            None => Ok((
                contract_syntax::parse_source_partial_raw(src, source_id)?,
                None,
            )),
        }
    }

    /// Load the root `src` and every file that it names. If a name was taken for a store and no
    /// file declares one, read them again without stores, so that the app is refused as any other.
    pub(super) fn load_root(&mut self, key: &Path, src: &str) -> Result<(), Vec<CompileError>> {
        let edges = self.edge_errors.len();
        let diagnostics = self.declaration_diagnostics.len();
        let consulted = self.sources.consulted.len();
        let packages = self.sources.packages.len();
        let loaded = self.load_source(key, src, 0);
        if !self.took_stores || self.has_store(key) {
            return loaded;
        }
        self.other_stores = false;
        let sources = &mut self.sources;
        sources.paths.truncate(1);
        sources.origins.truncate(1);
        sources.digests.truncate(1);
        sources.texts.truncate(1);
        sources.homes.clear();
        sources.endorsed.clear();
        sources.consulted.truncate(consulted);
        sources.packages.truncate(packages);
        self.edge_errors.truncate(edges);
        self.declaration_diagnostics.truncate(diagnostics);
        self.active.truncate(1);
        self.units.clear();
        self.cache.clear();
        self.package_metadata.clear();
        self.package_paths.clear();
        self.refused = Refused::default();
        self.load_source(key, src, 0)
    }

    /// Whether a loaded file has a store, or injects one that a file beside the root declares and
    /// only lacks the `use` line.
    fn has_store(&mut self, key: &Path) -> bool {
        let components = || self.units.iter().flat_map(|unit| &unit.file.components);
        if components().any(|c| c.stores.declared || !c.stores.owned.is_empty())
            || (self.refused.hidden.iter()).any(|(_, hidden)| hidden.kind == "store")
        {
            return true;
        }
        let injected: HashSet<&str> = components()
            .flat_map(|c| &c.injects)
            .filter_map(|p| match &p.ty {
                Some(TypeExpr::Named(name, _)) => Some(name.as_str()),
                _ => None,
            })
            .collect();
        let root = self.cx.policy_root().map(Path::to_path_buf);
        let reached = |path: &Path| self.cache.contains_key(path);
        let beside = uses::unreached(key, root.as_deref(), reached);
        beside.iter().any(|path| {
            crate::workspace_policy::read_for_diagnostics(self.cx.policy.as_mut(), path)
                .and_then(|text| contract_syntax::parse_source_partial_raw(&text, 0).ok())
                .is_some_and(|file| {
                    let mut stores = file.components.iter().filter(|c| c.stores.declared);
                    stores.any(|c| injected.contains(c.name.as_str()))
                })
        })
    }
}
