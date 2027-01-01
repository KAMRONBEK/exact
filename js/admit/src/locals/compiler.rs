use oxc_ast::{
    ast::{Argument, BindingPattern, VariableDeclarator},
    AstKind,
};
use oxc_semantic::{NodeId, Semantic};

pub(super) fn simple_binding(decl: AstKind<'_>) -> bool {
    match decl {
        AstKind::FormalParameter(p) => matches!(p.pattern, BindingPattern::BindingIdentifier(_)),
        AstKind::VariableDeclarator(d) => matches!(d.id, BindingPattern::BindingIdentifier(_)),
        _ => false,
    }
}

pub(super) fn function_read(sem: &Semantic<'_>, id: NodeId) -> Option<()> {
    let nodes = sem.nodes();
    let mut parents = nodes.ancestor_kinds(id);
    match parents.next()? {
        AstKind::StaticMemberExpression(p) if !p.optional && p.property.name == "prototype" => {
            let AstKind::StaticMemberExpression(method) = parents.next()? else {
                return None;
            };
            (!method.optional
                && matches!(method.property.name.as_str(), "call" | "apply" | "bind")
                && super::member_read(sem, method.node_id.get()))
            .then_some(())
        }
        AstKind::NewExpression(new)
            if new.callee.node_id() == id
                && matches!(new.arguments.as_slice(), [Argument::StringLiteral(s)] if s.value.is_empty()) =>
        {
            // Bundlers fold the success return into the tail of a comma expression.
            match parents.next()? {
                AstKind::ExpressionStatement(_) => {}
                AstKind::SequenceExpression(seq)
                    if seq.expressions.first()?.node_id() == new.node_id.get()
                        && matches!(parents.next()?, AstKind::ReturnStatement(_)) => {}
                _ => return None,
            }
            let AstKind::BlockStatement(block) = parents.next()? else {
                return None;
            };
            matches!(parents.next()?, AstKind::TryStatement(t)
                if t.handler.is_some() && t.block.node_id.get() == block.node_id.get())
            .then_some(())
        }
        AstKind::VariableDeclarator(d) => compiler_alias(sem, id, d),
        _ => None,
    }
}

// The alias cannot escape. Only the confined VM sees the construction,
// where compiling strings raises the catchable error used by JIT probes.
fn compiler_alias(sem: &Semantic<'_>, id: NodeId, d: &VariableDeclarator<'_>) -> Option<()> {
    let nodes = sem.nodes();
    let symbol = d.id.get_binding_identifier()?.symbol_id.get()?;
    let scopes = sem.scoping();
    let [use_id] = scopes.get_resolved_reference_ids(symbol) else {
        return None;
    };
    let read = scopes.get_reference(*use_id).node_id();
    let AstKind::NewExpression(new) = nodes.parent_kind(read) else {
        return None;
    };
    (new.callee.node_id() == read
        && scopes.symbol_redeclarations(symbol).is_empty()
        && nodes.ancestor_kinds(id).any(|p| p.is_function_like()))
    .then_some(())
}
