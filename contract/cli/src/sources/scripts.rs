//! What each TypeScript file that `app.ts` reaches says, kept by a session between its compiles
//! (LLP 1243.003 D2).

use super::data::{ImportedNames, WHOLE};
use exact_filesystem::Stamp;
use oxc_ast::ast::{
    BindingPattern, ExportAllDeclaration, ExportFromDeclaration, Expression, ImportDeclaration,
    ImportDeclarationSpecifier, ImportExpression,
};
use oxc_ast::AstKind;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::{Semantic, SemanticBuilder};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// A session can read the entries of several targets in turn. A file that none of this many walks
/// reached is dropped.
const WALKS: u64 = 8;

pub(crate) struct Scripts {
    files: HashMap<PathBuf, Kept>,
    walk: u64,
    pub(crate) reads: u64,
    pub(crate) parses: u64,
    /// A test moves the clock past the seconds in which a file settles.
    pub(crate) now: fn() -> SystemTime,
    /// A test replaces a file while it is read.
    pub(crate) read: fn(&Path) -> std::io::Result<String>,
}

impl Default for Scripts {
    fn default() -> Self {
        Self {
            files: HashMap::new(),
            walk: 0,
            reads: 0,
            parses: 0,
            now: SystemTime::now,
            read: |file| std::fs::read_to_string(file),
        }
    }
}

struct Kept {
    script: Arc<Script>,
    stamp: Option<Stamp>,
    walk: u64,
}

impl Scripts {
    /// Begin a walk from an entry.
    pub(super) fn walk(&mut self) {
        self.walk += 1;
        let walk = self.walk;
        self.files.retain(|_, kept| walk - kept.walk <= WALKS);
    }

    /// The script at `file`, or nothing when it cannot be read. A file with the stamp it had is not
    /// read, and one with the contents it had is not parsed.
    pub(super) fn get(&mut self, file: &Path) -> Option<Arc<Script>> {
        let now = (self.now)();
        let settled = || Stamp::settled(file, now).ok().flatten();
        let stamp = settled();
        let kept = self.files.get_mut(file);
        if let Some(kept) = kept.filter(|kept| stamp.is_some() && kept.stamp == stamp) {
            kept.walk = self.walk;
            return Some(Arc::clone(&kept.script));
        }
        self.reads += 1;
        let text = (self.read)(file).ok()?;
        // A file that was replaced in the meantime is read again.
        let stamp = stamp.filter(|stamp| settled().as_ref() == Some(stamp));
        let same = self.files.get(file).filter(|kept| kept.script.text == text);
        let script = match same {
            Some(kept) => Arc::clone(&kept.script),
            None => {
                self.parses += 1;
                Arc::new(read_script(file, text))
            }
        };
        let kept = Kept {
            script: Arc::clone(&script),
            stamp,
            walk: self.walk,
        };
        self.files.insert(file.to_owned(), kept);
        Some(script)
    }

    pub(crate) fn clear(&mut self) {
        self.files.clear();
    }
}

/// What one TypeScript file says, whoever imports it and whatever the target is.
pub(super) struct Script {
    pub(super) text: String,
    pub(super) imports: Vec<(String, ImportedNames, oxc_span::Span)>,
    pub(super) exports: BTreeSet<String>,
    /// The first import of `exact:secrets` itself, also a dynamic one.
    pub(super) secrets: Option<oxc_span::Span>,
    pub(super) grants: Option<exact_js_admit::GrantExport>,
    /// Each call that [`crate::modules::HOST_OPTIONS`] names, and whether it sets the option.
    pub(super) options: Vec<(&'static crate::modules::HostOption, bool, oxc_span::Span)>,
}

#[derive(Default)]
struct Imports {
    rows: Vec<(String, ImportedNames, oxc_span::Span)>,
    secrets: Option<oxc_span::Span>,
    /// Each namespace binding and the index of its import in `rows`.
    namespaces: Vec<(String, usize)>,
}

/// The names that code reads from the namespace import `binding`.
fn members(semantic: &Semantic<'_>, binding: &str) -> BTreeSet<String> {
    let nodes = semantic.nodes();
    let symbol = semantic.scoping().get_root_binding(binding.into());
    let references = symbol
        .into_iter()
        .flat_map(|s| semantic.symbol_references(s));
    let mut read = BTreeSet::new();
    for reference in references.filter(|reference| reference.is_value()) {
        let mut id = reference.node_id();
        while matches!(
            nodes.parent_kind(id),
            AstKind::ParenthesizedExpression(_)
                | AstKind::TSNonNullExpression(_)
                | AstKind::TSAsExpression(_)
                | AstKind::TSSatisfiesExpression(_)
        ) {
            id = nodes.parent_id(id);
        }
        let names = match nodes.parent_kind(id) {
            AstKind::StaticMemberExpression(member) => Some(vec![member.property.name.to_string()]),
            AstKind::ComputedMemberExpression(member) if member.object.node_id() == id => member
                .static_property_name()
                .and_then(|name| Some(vec![name.as_str()?.to_owned()])),
            AstKind::VariableDeclarator(row)
                if row.init.as_ref().is_some_and(|init| init.node_id() == id) =>
            {
                match &row.id {
                    BindingPattern::ObjectPattern(pattern) if pattern.rest.is_none() => {
                        let names = pattern.properties.iter();
                        names
                            .map(|p| Some(p.key.static_name()?.as_str()?.to_owned()))
                            .collect()
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        read.extend(names.unwrap_or_else(|| vec![WHOLE.into()]));
    }
    read
}

fn literal_string(literal: &oxc_ast::ast::StringLiteral<'_>) -> String {
    literal
        .value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| literal.value.display().to_string())
}

impl Imports {
    fn record(&mut self, source: String, bindings: ImportedNames, span: oxc_span::Span) {
        if source == exact_js_admit::secrets::IMPORT {
            self.secrets.get_or_insert(span);
        }
        self.rows.push((source, bindings, span));
    }

    fn namespace(&mut self, source: String, star: bool, span: oxc_span::Span) {
        self.record(
            source,
            ImportedNames {
                all: true,
                star,
                // `export *` forwards names, and each is asked for by itself.
                members: (!star).then(|| WHOLE.into()).into_iter().collect(),
                ..Default::default()
            },
            span,
        );
    }
}

impl<'a> Visit<'a> for Imports {
    fn visit_import_expression(&mut self, node: &ImportExpression<'a>) {
        if let Expression::StringLiteral(source) = &node.source {
            self.namespace(literal_string(source), false, node.span);
        }
        walk::walk_import_expression(self, node);
    }

    fn visit_import_declaration(&mut self, node: &ImportDeclaration<'a>) {
        let source = literal_string(&node.source);
        let local = source.starts_with("local/");
        let type_only = node.import_kind.is_type();
        if type_only && !local {
            return;
        }
        let mut bindings = ImportedNames::default();
        for specifier in node.specifiers.iter().flatten() {
            let (name, ty) = match specifier {
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(row) => {
                    bindings.all = !type_only;
                    if !type_only {
                        self.namespaces
                            .push((row.local.name.to_string(), self.rows.len()));
                    }
                    continue;
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => {
                    ("default".into(), type_only)
                }
                ImportDeclarationSpecifier::ImportSpecifier(row) => (
                    row.imported.name().to_string(),
                    type_only || row.import_kind.is_type(),
                ),
            };
            if ty {
                bindings.types.insert(name);
            } else {
                bindings.names.insert(name);
            }
        }
        if local
            || bindings.all
            || !bindings.names.is_empty()
            || node.specifiers.as_ref().is_none_or(|rows| rows.is_empty())
        {
            self.record(source, bindings, node.span);
        }
    }

    fn visit_export_from_declaration(&mut self, node: &ExportFromDeclaration<'a>) {
        let source = literal_string(&node.source);
        let local = source.starts_with("local/");
        if node.export_kind.is_type() && !local {
            return;
        }
        let mut bindings = ImportedNames::default();
        for row in &node.specifiers {
            let name = row.local.name().to_string();
            if node.export_kind.is_type() || row.export_kind.is_type() {
                bindings.types.insert(name);
            } else {
                bindings.names.insert(name);
            }
        }
        if local || !bindings.names.is_empty() || node.specifiers.is_empty() {
            self.record(source, bindings, node.span);
        }
    }

    fn visit_export_all_declaration(&mut self, node: &ExportAllDeclaration<'a>) {
        let source = literal_string(&node.source);
        if !node.export_kind.is_type() {
            self.namespace(source, node.exported.is_none(), node.span);
        } else if source.starts_with("local/") {
            self.rows
                .push((source, ImportedNames::default(), node.span));
        }
    }
}

fn host_options<'a>(
    program: &'a oxc_ast::ast::Program<'a>,
    rule: &'static crate::modules::HostOption,
) -> Vec<(&'static crate::modules::HostOption, bool, oxc_span::Span)> {
    use oxc_ast::ast::{ObjectPropertyKind, Statement};
    let bindings = program
        .body
        .iter()
        .filter_map(|stmt| {
            let Statement::ImportDeclaration(import) = stmt else {
                return None;
            };
            (import.source.value.as_str() == Some(rule.package)).then_some(import)
        })
        .flat_map(|import| import.specifiers.iter().flatten())
        .filter_map(|spec| match spec {
            ImportDeclarationSpecifier::ImportSpecifier(row)
                if row.imported.name() == rule.operation =>
            {
                Some((row.local.name, false))
            }
            ImportDeclarationSpecifier::ImportNamespaceSpecifier(row) => {
                Some((row.local.name, true))
            }
            _ => None,
        });
    let mut bindings = bindings.peekable();
    let mut found = Vec::new();
    if bindings.peek().is_none() {
        return found;
    }
    let built = SemanticBuilder::new().with_build_nodes(true).build(program);
    let semantic = &built.semantic;
    let nodes = semantic.nodes();
    for (binding, namespace) in bindings {
        let Some(symbol) = semantic.scoping().get_root_binding(binding) else {
            break;
        };
        for reference in semantic.symbol_references(symbol) {
            let mut id = reference.node_id();
            if namespace {
                let AstKind::StaticMemberExpression(member) = nodes.parent_kind(id) else {
                    continue;
                };
                if member.property.name != rule.operation {
                    continue;
                }
                id = nodes.parent_id(id);
            }
            let AstKind::CallExpression(call) = nodes.parent_kind(id) else {
                continue;
            };
            if call.callee.node_id() != id {
                continue;
            }
            let arg = call.arguments.first().and_then(|a| a.as_expression());
            let Some(Expression::ObjectExpression(obj)) = arg.map(Expression::get_inner_expression)
            else {
                continue;
            };
            let mut known = Some(false);
            // A later spread or computed key can override an earlier option.
            for field in obj.properties.iter().rev() {
                let ObjectPropertyKind::ObjectProperty(p) = field else {
                    known = None;
                    break;
                };
                if p.computed {
                    known = None;
                    break;
                }
                if p.key.static_name().is_some_and(|key| key == rule.field) {
                    let value = p.value.get_inner_expression();
                    let absent = value.is_null()
                        || value.is_void()
                        || (value.is_undefined()
                            && semantic.is_unresolved_reference(value.node_id()));
                    // These expressions never evaluate to `undefined`. Others need their type.
                    let present = matches!(
                        value,
                        Expression::StringLiteral(_)
                            | Expression::TemplateLiteral(_)
                            | Expression::BinaryExpression(_)
                    );
                    known = (absent || present).then_some(present);
                    break;
                }
            }
            found.extend(known.map(|present| (rule, present, call.span)));
        }
    }
    found
}

fn read_script(file: &Path, text: String) -> Script {
    let source =
        oxc_span::SourceType::from_path(file).unwrap_or_else(|_| oxc_span::SourceType::ts());
    let arena = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&arena, &text, source).parse();
    let exports = parsed.module_record.exported_bindings.keys();
    let exports = exports.map(|name| name.to_string()).collect();
    let mut imports = Imports::default();
    imports.visit_program(&parsed.program);
    if !imports.namespaces.is_empty() {
        let built = SemanticBuilder::new()
            .with_build_nodes(true)
            .build(&parsed.program);
        for (binding, row) in &imports.namespaces {
            imports.rows[*row].1.members = members(&built.semantic, binding);
        }
    }
    let grants = exact_js_admit::app_grant_export(&parsed.program, &mut Default::default());
    let options = crate::modules::HOST_OPTIONS.iter();
    let options = options.flat_map(|rule| host_options(&parsed.program, rule));
    Script {
        imports: imports.rows,
        exports,
        secrets: imports.secrets,
        grants: grants.ok().flatten(),
        options: options.collect(),
        text,
    }
}

#[cfg(test)]
#[path = "scripts_tests.rs"]
mod tests;
