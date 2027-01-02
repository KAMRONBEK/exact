//! Follow named TypeScript imports from the Contract calls left on this platform.
use super::{with_program, Loader, Origin, Refused, Walked, WHOLE};
use crate::sources::{preflight::Calls, Kind};
use oxc_ast::{
    ast::{ExportDefaultDeclarationKind, Expression, ImportDeclarationSpecifier, Statement},
    AstKind,
};
use oxc_semantic::SemanticBuilder;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

type Binding = (usize, String);

#[derive(Default)]
struct Graph {
    reads: BTreeMap<Binding, Vec<Binding>>,
    /// The bindings of each name that a module outside the app gives.
    packages: BTreeMap<(String, String), Vec<Binding>>,
    /// The binding whose code makes each call with a host's option, by file and start.
    calls: BTreeMap<(usize, u32), Binding>,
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
                                // A default export without a name of its own.
                                AstKind::ExportDefaultDeclaration(export)
                                    if runs_nothing(&export.declaration) =>
                                {
                                    return Some("default".into())
                                }
                                _ => return None,
                            };
                            let symbol = id.symbol_id.get()?;
                            (scope.symbol_scope_id(symbol) == scope.root_scope_id())
                                .then(|| id.name.to_string())
                        })
                        .unwrap_or_default();
                    let at = semantic.reference_span(r);
                    for (_, _, call) in &file.script.options {
                        if call.contains_inclusive(at) {
                            self.calls.insert((i, call.start), (i, owner.clone()));
                        }
                    }
                    self.reads
                        .entry((i, owner))
                        .or_default()
                        .push((i, name.to_owned()));
                }
            }
            for stmt in &program.body {
                let import = match stmt {
                    // A type import reaches no operation.
                    Statement::ImportDeclaration(import) if import.import_kind.is_type() => {
                        continue
                    }
                    Statement::ExportFromDeclaration(export) if export.export_kind.is_type() => {
                        continue
                    }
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
                if local.is_none() && import.specifiers.as_ref().is_none_or(|s| s.is_empty()) {
                    // The module runs when this file does.
                    let key = (spec.to_string(), String::new());
                    let runs = self.packages.entry(key).or_default();
                    runs.push((i, String::new()));
                }
                for item in import.specifiers.iter().flatten() {
                    let (id, name) = match item {
                        ImportDeclarationSpecifier::ImportSpecifier(row)
                            if row.import_kind.is_type() =>
                        {
                            continue
                        }
                        ImportDeclarationSpecifier::ImportSpecifier(row) => {
                            (row.local.name.to_string(), row.imported.name().to_string())
                        }
                        ImportDeclarationSpecifier::ImportDefaultSpecifier(row) => {
                            (row.local.name.to_string(), "default".into())
                        }
                        // The members of a local file are bindings of their own.
                        ImportDeclarationSpecifier::ImportNamespaceSpecifier(_)
                            if local.is_some() =>
                        {
                            return None
                        }
                        ImportDeclarationSpecifier::ImportNamespaceSpecifier(row) => {
                            (row.local.name.to_string(), WHOLE.into())
                        }
                    };
                    let binding = (i, id);
                    if let Some((_, target)) = local {
                        let j = files.iter().position(|w| &w.file == target)?;
                        self.reads.entry(binding).or_default().push((j, name));
                    } else {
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

/// Whether the module only names or defines its default export, and calls nothing for it.
fn runs_nothing(default: &ExportDefaultDeclarationKind) -> bool {
    match default {
        ExportDefaultDeclarationKind::FunctionDeclaration(_) => true,
        default => default.as_expression().is_some_and(|value| {
            matches!(
                value.get_inner_expression(),
                Expression::ArrowFunctionExpression(_)
                    | Expression::FunctionExpression(_)
                    | Expression::Identifier(_)
            )
        }),
    }
}

/// Whether only the `omitted` exports of the first file reach each thing.
#[derive(Default)]
struct Names {
    /// The names that each module outside the app gives to `files`.
    given: BTreeMap<(String, String), bool>,
    /// The calls with a host's option.
    calls: BTreeMap<(PathBuf, u32), bool>,
}

fn names(files: &[Walked], omitted: &[String]) -> Names {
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
        // A namespace used as a value or a forwarded export can expose any binding to another
        // caller.
        let mut imports = file.script.imports.iter();
        if imports.any(|(_, names, _)| names.star || names.members.contains(WHOLE))
            || graph.file(i, files).is_none()
        {
            return Names::default();
        }
    }
    let removed = graph.reached(removed);
    let roots = std::mem::take(&mut graph.roots);
    let kept = graph.reached(roots);
    let only = |name: &Binding| removed.contains(name) && !kept.contains(name);
    let calls = graph.calls.iter();
    let calls = calls.map(|((i, at), owner)| ((files[*i].file.clone(), *at), only(owner)));
    let calls = calls.collect();
    let given = graph
        .packages
        .into_iter()
        .map(|(key, names)| {
            // The compiler drops a namespace that only types read.
            let left = |name| removed.contains(name) || key.1 == WHOLE;
            let omitted = names.iter().all(|name| left(name) && !kept.contains(name));
            (key, omitted)
        })
        .collect();
    Names { given, calls }
}

/// Whether this target leaves out every import that gives `operation` of `package`, or
/// anything of it.
fn left_out(names: &Names, package: &str, operation: impl Fn(&str) -> bool) -> bool {
    let mut given = names
        .given
        .iter()
        .filter(|((from, name), _)| from == package && (name == WHOLE || operation(name)))
        .map(|(_, omitted)| *omitted)
        .peekable();
    given.peek().is_some() && given.all(|omitted| omitted)
}

impl Loader<'_, '_> {
    pub(in crate::sources) fn select_script(
        &mut self,
        files: &[Walked],
        compiled: &BTreeSet<String>,
        written: &mut Calls,
        run: &Calls,
        refused: &mut Vec<Refused>,
        client: &[String],
    ) {
        let exports = &files[0].script.exports;
        self.sources.omitted_exports = exports
            .iter()
            .filter(|name| written.contains_key(*name) && !run.contains_key(*name))
            .cloned()
            .collect();
        let secrets = files.iter().any(|file| file.script.secrets.is_some());
        if self.sources.omitted_exports.is_empty()
            || self.package_metadata.is_empty() && refused.is_empty() && !secrets
        {
            return;
        }
        let names = names(files, &self.sources.omitted_exports);
        self.sources.omits_secrets = left_out(&names, exact_js_admit::secrets::IMPORT, |_| true);
        refused.retain(|row| {
            if let Some(call) = &row.call {
                return !names.calls.get(call).is_some_and(|omitted| *omitted);
            }
            let refuses = |name: &str| row.operation.as_deref().is_none_or(|op| op == name);
            !left_out(&names, &row.package, refuses)
        });
        // The client that lets Linux keep a secret can lose all its sources.
        let omitted = |name| self.sources.omitted_exports.contains(name);
        let clientless = !client.is_empty() && client.iter().all(omitted);
        if clientless && !self.sources.omits_secrets {
            refused.extend(super::without_client(files));
        }
        let Some((unique, _)) = &self.imports else {
            return;
        };
        // Keep the import in the whole program for manifest checks. A direct
        // Contract call on this target still reaches it through `run`.
        for &index in self.package_metadata.keys() {
            let package = match &self.sources.origins[index] {
                Origin::Pinned(name) | Origin::Package { name, .. } => name,
                _ => continue,
            };
            // app.json links these for every caller.
            let linked = self.sources.linked_locals.contains(package);
            if linked || compiled.contains(package) {
                continue;
            }
            let declaration: serde_json::Value =
                serde_json::from_str(&self.sources.texts[index]).unwrap_or_default();
            for m in &mut self.units[index].file.modules {
                let gives = |name: &str| {
                    name == m.declared
                        || crate::declaration::group_members(&declaration, name)
                            .contains(&m.declared)
                };
                if m.imported && left_out(&names, package, gives) {
                    if let Some(key) = unique[index].get(&(Kind::Call, m.name.clone())) {
                        written.entry(key.clone()).or_default();
                        m.imported = false;
                    }
                }
            }
        }
    }
}
