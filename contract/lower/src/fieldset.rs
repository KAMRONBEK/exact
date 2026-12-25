//! A disabled group gates its controls. Disabling the container itself on
//! native hosts would also block links and the first legend's controls.

use super::*;
use contract_syntax::BinOp;
use exact_kernel_style::PropId;

pub(super) const GROUP: &str = "$fieldset";

pub(super) fn control(tag: &str) -> bool {
    matches!(tag, "button" | "input" | "textarea" | "select")
}

pub(super) fn condition(scope: &Scope, span: Span) -> Option<Expr> {
    scope.lookup(GROUP).map(|_| Expr::Ident(GROUP.into(), span))
}

// HTML gates ordinary controls itself. A folded look, a pending change or
// a select's implicit choice also needs to observe the condition in the plan.
pub(super) fn reads_group(tag: &str, attrs: &[Attr], native: bool) -> bool {
    control(tag)
        && (native
            || tag == "select" && !attrs.iter().any(|a| a.name == "value")
            || attrs.iter().any(|a| {
                a.name == "change"
                    || contract_syntax::state::state_of(&a.name)
                        .is_some_and(|(s, _)| s == "disabled")
            }))
}

// Before class expansion, a class may supply a disabled look.
pub(super) fn may_read_group(node: &Node, native: bool) -> bool {
    matches!(node, Node::Element { tag, attrs, .. } if reads_group(tag, attrs, native)
        || control(tag) && attrs.iter().any(|a| a.name == "class"))
}

pub(super) fn inherit(
    native: bool,
    tag: &str,
    attrs: &[Attr],
    scope: &Scope,
    span: Span,
) -> Option<Vec<Attr>> {
    if tag != "fieldset" && !reads_group(tag, attrs, native) {
        return None;
    }
    let group = condition(scope, span)?;
    let own = attrs.iter().rposition(|a| a.name == "disabled");
    if tag == "fieldset" && own.is_none() {
        return None;
    }
    let mut attrs = attrs.to_vec();
    if let Some(i) = own {
        let local = &mut attrs[i].value;
        *local = Expr::Binary(
            BinOp::Or,
            Box::new(group),
            Box::new(local.clone()),
            local.span(),
        );
    } else {
        attrs.push(Attr {
            name: "disabled".into(),
            value: group,
            span,
            written: false,
        });
    }
    Some(attrs)
}

pub(super) struct Group {
    scope: Scope,
    first: Option<usize>,
}

impl Lowerer<'_> {
    pub(super) fn group_scope(
        &mut self,
        children: &[Node],
        scope: &Scope,
        arm: Option<ArmsId>,
        span: Span,
        bindings: &mut Vec<BindingsRow>,
        origins: &mut Option<Vec<sites::Origin>>,
    ) -> Result<Option<Box<Group>>, LowerError> {
        let Some(i) = bindings
            .iter()
            .position(|b| b.kind == BindingKind::Prop && b.id == PropId::Disabled as u16)
        else {
            return Ok(None);
        };
        let first = first_legend(children)?;
        if !self.cx.native_scene
            && !Node::walk(children)
                .any(|n| matches!(n, Node::Use { .. }) || may_read_group(n, false))
        {
            return Ok(None);
        }
        let code = bindings[i].expr;
        if self.cx.native_scene {
            bindings.remove(i);
            if let Some(origins) = origins {
                origins.remove(i);
            }
        }
        // Capture at the declaration so a row or local named like the condition
        // inside the group cannot change which value it reads.
        let (index, _) = self.push_unsettled_derive(GROUP.into(), &Ty::Bool, code, arm, span)?;
        let mut inner = scope.clone();
        inner.push(vec![(GROUP.into(), Ref::Derive(index), Ty::Bool)]);
        Ok(Some(Box::new(Group {
            scope: inner,
            first,
        })))
    }

    pub(super) fn has_form_controls(&self, children: &[Node]) -> bool {
        let mut seen = std::collections::BTreeSet::new();
        let mut pending = vec![children];
        while let Some(nodes) = pending.pop() {
            for node in Node::walk(nodes) {
                match node {
                    Node::Element { tag, .. } if control(tag) => return true,
                    Node::Use { name, .. } if seen.insert(name) => {
                        if let Some(def) = self
                            .components
                            .defs
                            .values()
                            .find(|d| d.component.name == *name)
                        {
                            pending.push(&def.component.view);
                        }
                    }
                    _ => {}
                }
            }
        }
        false
    }
}

fn legend(node: &Node) -> bool {
    match node {
        Node::Element { tag, .. } => tag == "legend",
        Node::Use { .. } => false,
        _ => node.children().any(legend),
    }
}

pub(super) fn grouped(children: &[Node], disabled: bool) -> impl Iterator<Item = (&Node, bool)> {
    let first = if disabled {
        children.iter().position(legend)
    } else {
        None
    };
    children
        .iter()
        .enumerate()
        .map(move |(i, child)| (child, disabled && first != Some(i)))
}

fn first_legend(children: &[Node]) -> Result<Option<usize>, LowerError> {
    let Some(i) = children.iter().position(legend) else {
        return Ok(None);
    };
    if !matches!(children[i], Node::Element { .. }) {
        let wrapper = match children[i] {
            Node::Let { .. } => "`let`",
            Node::WithStyle { .. } => "`with style`",
            _ => "the condition or loop",
        };
        return err(
            "lower-attr-tag",
            format!(
                "Put the first `legend` directly under `fieldset`. Move {wrapper} inside `legend`."
            ),
            children[i].span(),
        );
    }
    Ok(Some(i))
}

/// The children of an element in one or three parts, each with the scope it lowers in. The first
/// legend escapes only its own fieldset: it lowers in the outer scope.
pub(super) fn parts<'a>(
    children: &'a [Node],
    outer: &'a Scope,
    group: Option<&'a Group>,
) -> impl Iterator<Item = (&'a [Node], &'a Scope)> {
    let inner = group.map_or(outer, |group| &group.scope);
    let (parts, count) = match group.and_then(|group| group.first) {
        Some(i) => (
            [
                (&children[..i], inner),
                (&children[i..=i], outer),
                (&children[i + 1..], inner),
            ],
            3,
        ),
        None => ([(children, inner); 3], 1),
    };
    parts.into_iter().take(count)
}
