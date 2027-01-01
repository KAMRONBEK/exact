use super::{crypto_method, Locals};
use oxc_ast::{
    ast::{
        AssignmentOperator, AssignmentTarget, BinaryOperator, Expression, LogicalOperator,
        UnaryOperator, VariableDeclarationKind,
    },
    AstKind,
};
use oxc_semantic::{NodeId, Semantic, SymbolId};
use oxc_span::GetSpan;

// esbuild can split a module variable from its initializer. The assignment
// must discard its result so the cache is the only way to reach the value.
fn cache_binding(sem: &Semantic<'_>, id: NodeId) -> Option<(SymbolId, Option<NodeId>)> {
    let nodes = sem.nodes();
    let scopes = sem.scoping();
    let (decl, write) = match nodes.kind(id) {
        AstKind::VariableDeclarator(_) => (id, None),
        AstKind::AssignmentExpression(a) if a.operator == AssignmentOperator::Assign => {
            let AssignmentTarget::AssignmentTargetIdentifier(target) = &a.left else {
                return None;
            };
            let mut parents = nodes.ancestor_kinds(id);
            if !matches!(parents.next()?, AstKind::ExpressionStatement(_))
                || !matches!(parents.next()?, AstKind::FunctionBody(_))
                || !matches!(parents.next()?, AstKind::Function(_))
                || !matches!(parents.next()?, AstKind::ObjectProperty(p) if p.method)
                || !matches!(parents.next()?, AstKind::ObjectExpression(_))
                || !matches!(parents.next()?, AstKind::CallExpression(c) if c.callee.is_specific_id("__esm"))
            {
                return None;
            }
            let reference = scopes.get_reference(target.reference_id.get()?);
            (
                scopes.symbol_declaration(reference.symbol_id()?),
                Some(reference.node_id()),
            )
        }
        _ => return None,
    };
    let AstKind::VariableDeclarator(var) = nodes.kind(decl) else {
        return None;
    };
    let parent = nodes.parent_id(decl);
    if !matches!(nodes.parent_kind(parent), AstKind::Program(_))
        || write.is_some()
            && (var.init.is_some()
                || !matches!(nodes.kind(parent), AstKind::VariableDeclaration(v) if v.kind == VariableDeclarationKind::Var))
    {
        return None;
    }
    Some((var.id.get_binding_identifier()?.symbol_id.get()?, write))
}

// A package can cache the result of a presence test. Send calls through
// the same grant and trap checks as a free crypto reference at that site.
pub(super) fn probe(sem: &Semantic<'_>, id: NodeId, locals: &mut Locals) -> Option<()> {
    let nodes = sem.nodes();
    let scopes = sem.scoping();
    let AstKind::ConditionalExpression(cond) = nodes.parent_kind(id) else {
        return None;
    };
    let Expression::LogicalExpression(test) = &cond.test else {
        return None;
    };
    let Expression::BinaryExpression(has) = &test.right else {
        return None;
    };
    if cond.consequent.node_id() != id
        || !cond.alternate.is_void_0()
        || test.operator != LogicalOperator::And
        || has.operator != BinaryOperator::In
        || !has.left.is_specific_string_literal("crypto")
        || !has.right.is_specific_id("globalThis")
        || !sem.is_unresolved_reference(has.right.node_id())
    {
        return None;
    }
    let (symbol, write) = cache_binding(sem, nodes.parent_id(cond.node_id.get()))?;
    if !scopes.symbol_redeclarations(symbol).is_empty() {
        return None;
    }
    let mut calls = Vec::new();
    for r in scopes.get_resolved_references(symbol) {
        let id = r.node_id();
        if Some(id) == write {
            continue;
        }
        match nodes.parent_kind(id) {
            AstKind::LogicalExpression(e)
                if e.operator == LogicalOperator::And && e.left.node_id() == id => {}
            AstKind::StaticMemberExpression(m) if crypto_method(&m.property.name) => {
                match nodes.parent_kind(m.node_id.get()) {
                    AstKind::UnaryExpression(u) if u.operator == UnaryOperator::Typeof => {}
                    AstKind::CallExpression(c) if c.callee.node_id() == m.node_id.get() => {
                        calls.push(m.span.start as usize)
                    }
                    _ => return None,
                }
            }
            _ => return None,
        }
    }
    locals.crypto_calls.extend(calls);
    locals
        .crypto_probes
        .insert(cond.consequent.span().start as usize);
    Some(())
}
