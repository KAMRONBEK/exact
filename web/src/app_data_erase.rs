//! Erases what only the type checker reads from the TypeScript of a page (LLP 1208 D1).
use crate::control_emission::optional;
use exact_js_ts_build::MapWriter;
use oxc_ast::{
    ast::{ExportNamedDeclaration, ExportSpecifier, Expression, ModuleExportName},
    AstKind,
};
use oxc_semantic::{AstNode, Semantic};
use oxc_span::{GetSpan, Span};
use std::collections::BTreeSet;

const MARKS: &str = "abstract declare override private protected public readonly ? !";

/// Add the values of an export list to `exports`. The edit leaves out the names that have only a
/// type, which JavaScript does not know.
pub(super) fn export_list(
    semantic: &Semantic<'_>,
    list: &ExportNamedDeclaration<'_>,
    exports: &mut BTreeSet<String>,
) -> Option<(Span, String)> {
    if list.export_kind.is_type() {
        return Some((list.span, String::new()));
    }
    let scope = semantic.scoping();
    let is_value = |spec: &&ExportSpecifier<'_>| {
        let ExportSpecifier { local, .. } = spec;
        let symbol = match local {
            ModuleExportName::IdentifierReference(name) => name
                .reference_id
                .get()
                .and_then(|id| scope.get_reference(id).symbol_id()),
            _ => None,
        };
        !spec.export_kind.is_type()
            && symbol.is_none_or(|id| scope.symbol_flags(id).can_be_referenced_by_value())
    };
    let mut values = Vec::new();
    for spec in list.specifiers.iter().filter(is_value) {
        let (local, name) = (spec.local.name(), spec.exported.name());
        exports.insert(name.as_str().to_owned());
        values.push(if local == name {
            local.to_string()
        } else {
            format!("{local} as {name}")
        });
    }
    if values.len() == list.specifiers.len() {
        return None;
    }
    let js = optional(!values.is_empty(), || {
        format!("export {{{}}};", values.join(","))
    });
    Some((list.span, js))
}

pub(super) fn types(edits: &mut Vec<(Span, String)>, semantic: &Semantic<'_>, node: &AstNode<'_>) {
    let source = semantic.source_text();
    let mut cut = |start, end, text: &str| edits.push((Span::new(start, end), text.into()));
    let Span { start, end, .. } = node.span();
    // The places between two parts of a declaration that can hold `MARKS`.
    let mut gaps = Vec::new();
    match node.kind() {
        // A `;` keeps the statements around a declaration apart.
        AstKind::TSTypeAliasDeclaration(_)
        | AstKind::TSInterfaceDeclaration(_)
        | AstKind::TSIndexSignature(_) => cut(start, end, ";"),
        AstKind::Function(f) if f.body.is_none() => cut(start, end, ";"),
        AstKind::MethodDefinition(m) if m.value.body.is_none() => cut(start, end, ";"),
        AstKind::MethodDefinition(m) => gaps.push((start, m.key.span().start)),
        AstKind::PropertyDefinition(p) if p.declare || p.r#type.is_abstract() => {
            cut(start, end, ";");
        }
        AstKind::PropertyDefinition(p) => {
            let value = p.value.as_ref().map_or(end, |v| v.span().start);
            let value = p.type_annotation.as_ref().map_or(value, |t| t.span.start);
            gaps.extend([(start, p.key.span().start), (p.key.span().end, value)]);
        }
        AstKind::Class(c) => {
            let body = c.body.span.start;
            let name = (c.heritage.as_ref()).map_or(body, |h| h.expression.span().start);
            gaps.push((start, c.id.as_ref().map_or(name, |id| id.span.start)));
            if let Some(first) = c.implements.first() {
                let word = source[..first.span().start as usize].rfind("implements");
                cut(word.expect("its keyword") as u32, body, "");
            }
        }
        AstKind::VariableDeclarator(d) if d.definite => gaps.push((d.id.span().end, end)),
        AstKind::FormalParameter(p) if p.optional => gaps.push((p.pattern.span().end, end)),
        AstKind::TSTypeAnnotation(_)
        | AstKind::TSTypeParameterDeclaration(_)
        | AstKind::TSTypeParameterInstantiation(_) => cut(start, end, ""),
        AstKind::TSAsExpression(e) => cut(e.expression.span().end, end, ""),
        AstKind::TSSatisfiesExpression(e) => cut(e.expression.span().end, end, ""),
        AstKind::TSNonNullExpression(e) => cut(e.expression.span().end, end, ""),
        // Without its cast, an object after `=>` would be a block.
        AstKind::TSTypeAssertion(e) if matches!(e.expression, Expression::ObjectExpression(_)) => {
            cut(start, e.expression.span().start, "(");
            cut(end, end, ")");
        }
        AstKind::TSTypeAssertion(e) => cut(start, e.expression.span().start, ""),
        _ => {}
    }
    for (start, end) in gaps {
        for mark in MARKS.split(' ') {
            if let Some(at) = source[start as usize..end as usize].find(mark) {
                let at = start + at as u32;
                cut(at, at + mark.len() as u32, "");
            }
        }
    }
}

/// Writes the edits into the source, and their positions into the map.
pub(super) fn apply(
    source: &str,
    mut edits: Vec<(Span, String)>,
    mut positions: Option<&mut MapWriter>,
) -> String {
    // Outer edits own nested syntax. For equal spans a replacement takes priority.
    edits.sort_by_key(|(span, text)| (span.start, std::cmp::Reverse(span.end), text.is_empty()));
    let mut out = String::with_capacity(source.len());
    let mut at = 0;
    let mut removed = false;
    for (span, text) in edits {
        if span.start < at {
            if removed && text.is_empty() && span.end > at {
                if let Some(map) = &mut positions {
                    map.remove(&source[at as usize..span.end as usize]);
                }
                at = span.end;
            }
            continue;
        }
        let copied = &source[at as usize..span.start as usize];
        if let Some(map) = &mut positions {
            map.copy(copied);
            map.remove(span.source_text(source));
            map.insert(&text);
        }
        out.push_str(copied);
        out.push_str(&text);
        at = span.end;
        removed = text.is_empty();
    }
    let rest = &source[at as usize..];
    if let Some(map) = positions {
        map.copy(rest);
    }
    out.push_str(rest);
    out
}
