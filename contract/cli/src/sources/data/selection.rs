//! Follow named TypeScript imports from the Contract calls left on this platform.
use super::{with_program, Loader, Origin, Walked};
use crate::sources::{preflight::Calls, Kind};
use oxc_ast::{
    ast::{ExportDefaultDeclarationKind, Expression, ImportDeclarationSpecifier, Statement},
    AstKind,
};
use oxc_semantic::SemanticBuilder;
use std::collections::{BTreeMap, BTreeSet};

type Binding = (usize, String);

#[derive(Default)]
struct Graph {
    reads: BTreeMap<Binding, Vec<Binding>>,
    packages: BTreeMap<(String, String), Vec<Binding>>,
    roots: Vec<Binding>,
}

impl Graph {
    fn reached(&self, mut next: Vec<Binding>) -> BTreeSet<Binding> {
        let mut seen = BTreeSet::new();
        while let Some(key) = next.pop() {
            if seen.insert(key.clone()) {
                if let Some(reads) = self.reads.get(&key) {
                    next.extend_from_slice(reads);
                }
            }
        }
        seen
    }

    fn file(&mut self, i: usize, files: &[Walked]) -> Option<()> {
        let file = &files[i];
        // Module initializers run even when no exported function is called.
        self.roots.push((i, String::new()));
        with_program(&file.file, &file.script.text, |program| {
            let built = SemanticBuilder::new().with_build_nodes(true).build(program);
            let semantic = &built.semantic;
            let scope = semantic.scoping();
            let nodes = semantic.nodes();
            for symbol in scope.iter_bindings_in(scope.root_scope_id()) {
                let name = scope.symbol_name(symbol);
                for r in semantic.symbol_references(symbol).filter(|r| r.is_value()) {
                    let owner = nodes
                        .ancestor_kinds(r.node_id())
                        .find_map(|parent| {
                            let id = match parent {
                                AstKind::Function(f) => f.id.as_ref()?,
                                AstKind::VariableDeclarator(v)
                                    if matches!(
                                        v.init,
                                        Some(
                                            Expression::ArrowFunctionExpression(_)
                                                | Expression::FunctionExpression(_)
                                        )
                                    ) =>
                                {
                                    v.id.get_binding_identifier()?
                                }
                                _ => return None,
                            };
                            let symbol = id.symbol_id.get()?;
                            (scope.symbol_scope_id(symbol) == scope.root_scope_id())
                                .then(|| id.name.to_string())
                        })
                        .unwrap_or_default();
                    self.reads
                        .entry((i, owner))
                        .or_default()
                        .push((i, name.to_owned()));
                }
            }
            for stmt in &program.body {
                let import = match stmt {
                    Statement::ImportDeclaration(import) => import,
                    Statement::ExportDefaultDeclaration(export) => {
                        if let ExportDefaultDeclarationKind::FunctionDeclaration(f) =
                            &export.declaration
                        {
                            if let Some(id) = &f.id {
                                self.reads
                                    .entry((i, "default".into()))
                                    .or_default()
                                    .push((i, id.name.to_string()));
                            }
                        }
                        continue;
                    }
                    Statement::ExportFromDeclaration(_) => return None,
                    _ => continue,
                };
                let spec = import.source.value.as_str()?;
                let local = file.local.iter().find(|(s, _)| s == spec);
                for item in import.specifiers.iter().flatten() {
                    let (id, name) = match item {
                        ImportDeclarationSpecifier::ImportSpecifier(row) => {
                            (row.local.name.to_string(), row.imported.name().to_string())
                        }
                        ImportDeclarationSpecifier::ImportDefaultSpecifier(row) => {
                            (row.local.name.to_string(), "default".into())
                        }
                        ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) => return None,
                    };
                    let binding = (i, id);
                    if let Some((_, target)) = local {
                        let j = files.iter().position(|w| &w.file == target)?;
                        self.reads.entry(binding).or_default().push((j, name));
                    } else if spec.starts_with("@exact/") {
                        self.packages
                            .entry((spec.to_string(), name))
                            .or_default()
                            .push(binding);
                    }
                }
            }
            Some(())
        })
    }
}

fn omitted(files: &[Walked], omitted: &[String]) -> BTreeSet<(String, String)> {
    let mut graph = Graph::default();
    let mut removed = Vec::new();
    for name in &files[0].script.exports {
        let binding = (0, name.clone());
        if omitted.contains(name) {
            removed.push(binding);
        } else {
            graph.roots.push(binding);
        }
    }
    for (i, file) in files.iter().enumerate() {
        // A namespace or a forwarded export can expose any binding to another caller.
        if file.script.imports.iter().any(|(_, names, _)| names.all)
            || graph.file(i, files).is_none()
        {
            return BTreeSet::new();
        }
    }
    let removed = graph.reached(removed);
    let roots = std::mem::take(&mut graph.roots);
    let kept = graph.reached(roots);
    graph
        .packages
        .into_iter()
        .filter(|(_, names)| {
            names
                .iter()
                .all(|key| removed.contains(key) && !kept.contains(key))
        })
        .map(|(key, _)| key)
        .collect()
}

impl Loader<'_, '_> {
    pub(in crate::sources) fn select_script(
        &mut self,
        files: &[Walked],
        compiled: &BTreeSet<String>,
        written: &mut Calls,
        run: &Calls,
    ) {
        let exports = &files[0].script.exports;
        self.sources.omitted_exports = exports
            .iter()
            .filter(|name| written.contains_key(*name) && !run.contains_key(*name))
            .cloned()
            .collect();
        let Some((unique, _)) = &self.imports else {
            return;
        };
        if self.sources.omitted_exports.is_empty() || self.package_metadata.is_empty() {
            return;
        }
        let omitted = omitted(files, &self.sources.omitted_exports);
        // Keep the import in the whole program for manifest checks. A direct
        // Contract call on this target still reaches it through `run`.
        for &index in self.package_metadata.keys() {
            let Origin::Pinned(package) = &self.sources.origins[index] else {
                continue;
            };
            if compiled.contains(package) {
                continue;
            }
            for m in &mut self.units[index].file.modules {
                if m.imported && omitted.contains(&(package.clone(), m.declared.clone())) {
                    if let Some(key) = unique[index].get(&(Kind::Call, m.name.clone())) {
                        written.entry(key.clone()).or_default();
                        m.imported = false;
                    }
                }
            }
        }
    }
}
