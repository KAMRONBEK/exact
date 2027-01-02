//! The app's generated declarations are a type dependency even when the editor
//! inserts an ordinary named import (LLP 1208 D1).
use oxc_ast::{
    ast::{Expression, ImportDeclarationSpecifier as Spec},
    AstKind,
};
use oxc_semantic::Semantic;
use oxc_span::Span;
use std::path::{Component, Path};

pub const ONLY_TYPES: &str = "provides only types. Use `import type` or `export type`, and get runtime values from a TypeScript module.";

/// Resolve relative to the importing file, without opening the editor's copy.
pub fn is_declaration(file: &Path, name: &str) -> bool {
    let path = Path::new(name);
    if !(name.starts_with("./") || name.starts_with("../"))
        || !matches!(
            path.file_name().and_then(|s| s.to_str()),
            Some("app.contract" | "app.contract.d.ts")
        )
    {
        return false;
    }
    let mut depth = file.parent().map_or(0, |dir| dir.components().count());
    for part in path.parent().unwrap().components() {
        match part {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir if depth > 0 => depth -= 1,
            _ => return false,
        }
    }
    depth == 0
}

/// Whether a binding that an ordinary import adds is read as a value. A binding
/// marked as a type leaves the name free for a value: a global or a declaration.
fn reads_value(semantic: &Semantic<'_>, spec: &Spec<'_>) -> bool {
    let symbol = match spec {
        Spec::ImportSpecifier(s) if s.import_kind.is_type() => return false,
        Spec::ImportSpecifier(s) => s.local.symbol_id.get(),
        Spec::ImportDefaultSpecifier(s) => s.local.symbol_id.get(),
        Spec::ImportNamespaceSpecifier(s) => s.local.symbol_id.get(),
    };
    let scope = semantic.scoping();
    symbol.is_some_and(|id| scope.get_resolved_references(id).any(|r| r.is_value()))
}

#[derive(Default)]
pub struct Imports {
    statements: Vec<Span>,
    literals: Vec<(Span, String)>,
    value: Option<String>,
}

fn candidate(source: &str) -> bool {
    source.contains("app.contract") || source.contains('\\')
}

impl Imports {
    pub fn read(file: &Path, source: &str) -> Self {
        if !candidate(source) {
            return Self::default();
        }
        let arena = oxc_allocator::Allocator::default();
        let parsed = oxc_parser::Parser::new(&arena, source, oxc_span::SourceType::ts()).parse();
        if !parsed.diagnostics.is_empty() {
            return Self::default();
        }
        let built = oxc_semantic::SemanticBuilder::new()
            .with_build_nodes(true)
            .build(&parsed.program);
        Self::collect(file, &built.semantic)
    }

    pub fn collect(file: &Path, semantic: &Semantic<'_>) -> Self {
        let mut imports = Self::default();
        if !candidate(semantic.source_text()) {
            return imports;
        }
        for node in semantic.nodes().iter() {
            // An empty list still evaluates the module.
            let (span, source, runtime) = match node.kind() {
                AstKind::ImportDeclaration(d) => {
                    let runtime = !d.import_kind.is_type()
                        && d.specifiers.as_ref().is_none_or(|specs| {
                            specs.is_empty() || specs.iter().any(|s| reads_value(semantic, s))
                        });
                    (d.span, &d.source, runtime)
                }
                AstKind::ExportFromDeclaration(d) => {
                    let runtime = !d.export_kind.is_type()
                        && (d.specifiers.is_empty()
                            || d.specifiers.iter().any(|s| !s.export_kind.is_type()));
                    (d.span, &d.source, runtime)
                }
                AstKind::ExportAllDeclaration(d) => (d.span, &d.source, !d.export_kind.is_type()),
                AstKind::ImportExpression(expr) => match expr.source.get_inner_expression() {
                    Expression::StringLiteral(source) => (expr.span, &**source, true),
                    _ => continue,
                },
                _ => continue,
            };
            let Some(name) = source.value.as_str().filter(|s| is_declaration(file, s)) else {
                continue;
            };
            if runtime {
                imports
                    .value
                    .get_or_insert_with(|| format!("{}: `{name}` {ONLY_TYPES}", file.display()));
            } else {
                imports.statements.push(span);
            }
            if let Some(short) = name.strip_suffix(".d.ts") {
                // TypeScript requires a declaration-wide `import type` for a literal
                // .d.ts path. Use its ordinary module name, keeping later columns intact.
                let span = source.span;
                let literal = format!("{short:?}");
                imports.literals.push((
                    span,
                    format!("{literal:<width$}", width = span.size() as usize),
                ));
            }
        }
        imports
    }

    /// Refuse a module that runs and needs a value from the declarations. One that
    /// is loaded only for its types may pass their names on.
    pub fn for_runtime(self) -> Result<Self, String> {
        match self.value {
            Some(why) => Err(why),
            None => Ok(self),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.statements.is_empty()
    }

    pub fn erases(&self, span: Span) -> bool {
        self.statements.contains(&span)
    }

    pub fn normalize(&self, source: &mut String) -> bool {
        for (span, literal) in self.literals.iter().rev() {
            source.replace_range(span.start as usize..span.end as usize, literal);
        }
        !self.literals.is_empty()
    }

    pub fn erase(&self, source: &mut String) {
        for span in self.statements.iter().rev() {
            let blank = span
                .source_text(source)
                .replace(|c| c != '\n' && c != '\r', " ");
            source.replace_range(span.start as usize..span.end as usize, &blank);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contract_imports_follow_bindings_and_resolve_only_the_app_root() {
        let file = Path::new("lib/read.ts");
        let source = "import { Result as R } from '../app.contract.d.ts';\nfunction read(R: string): R<'read'> { return R }";
        let imports = Imports::read(file, source).for_runtime().unwrap();
        let mut text = source.to_owned();
        imports.normalize(&mut text);
        assert_eq!(text.len(), source.len());
        assert!(text.contains("../app.contract"));
        assert!(!text.contains(".d.ts"));
        assert!(Imports::read(Path::new("app.ts"), source).is_empty());
        assert!(Imports::read(file, &source.replace("../", "./")).is_empty());
        for good in [
            "import type { Error } from '../app.contract'; throw new Error('x')",
            "import { type Result } from '../app.contract'; const Result = 1; f(Result)",
            "import type { Result } from '../app.contract'; export { Result }",
            "export type { Result } from '../app.contract'",
            "export { type Result } from '../app.contract.d.ts'",
            "export type * from '../app.contract'",
        ] {
            let imports = Imports::read(file, good).for_runtime().expect(good);
            assert!(!imports.is_empty(), "{good}");
        }
        for bad in [
            "import { Result as R } from '../app.contract'; const x = R",
            "import {type Result, Reply} from '../app.contract'; const x = Reply",
            "import { Result } from '../app.contract'; export { Result }",
            "import '../app.contract'",
            "export { Result } from '../app.contract'",
            "export * from '../app.contract.d.ts'",
            "async function read() { return import('../app.contract') }",
        ] {
            let refused = Imports::read(file, bad).for_runtime();
            assert!(refused.is_err_and(|e| e.contains("only types")), "{bad}");
        }
    }
}
