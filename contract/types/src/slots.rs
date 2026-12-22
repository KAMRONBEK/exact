//! Named slot fills and placeholders, checked against the slots a component
//! declares. Inlining looks each one up by name and draws nothing for a name
//! it does not find, so a name nothing answers is refused here.

use super::{Sink, TypeError};
use contract_syntax::{ast::vnext::NamedSlot, Component, Expr, File, Node, Span};
use std::collections::HashMap;

/// Check every view of the file, whether or not the root reaches it.
pub(super) fn check(file: &File, index: &HashMap<&str, usize>, sink: &mut Sink) {
    for c in &file.components {
        for node in &c.view {
            check_misplaced(node, false, sink);
        }
        check_nodes(&c.view, file, index, sink);
        check_placeholders(c, file, sink);
    }
    for p in file.previews() {
        for node in &p.body {
            check_misplaced(node, false, sink);
        }
        check_nodes(&p.body, file, index, sink);
    }
    check_routes(file, sink);
}

fn check_nodes(nodes: &[Node], file: &File, index: &HashMap<&str, usize>, sink: &mut Sink) {
    for node in Node::walk(nodes) {
        match node {
            Node::Use { .. } => check_use(node, file, index, sink),
            // Lowering has taken these from a component's view, not from a
            // preview's.
            Node::Element { tag, .. } if tag == "list" => {}
            _ => node
                .child_lists()
                .flatten()
                .for_each(|n| check_misplaced(n, matches!(node, Node::When { .. }), sink)),
        }
    }
}

/// A section anywhere but directly under a use or a `list` has no slot.
fn check_misplaced(node: &Node, conditional: bool, sink: &mut Sink) {
    let Node::Section {
        name, body, span, ..
    } = node
    else {
        return;
    };
    let fix = if body.is_empty() {
        format!(
            "; to draw this component's own slot on a condition, put `@{name}` alone in an `if`"
        )
    } else if conditional {
        format!("; its condition goes on it there, as in `@{name} when shown:`")
    } else {
        String::new()
    };
    sink.push(TypeError::new(
        "type-misplaced-slot",
        format!("`@{name}` must stand directly under the component's use or `list` it fills{fix}"),
        *span,
    ));
}

/// The placeholders of a component's own view, against the slots it declares.
fn check_placeholders(c: &Component, file: &File, sink: &mut Sink) {
    // Without any `slot`, expansion refuses the placeholder.
    if !c.slot {
        return;
    }
    let slots = file.named_slots(&c.name);
    let placeholders: Vec<(&str, Span)> = Node::walk(&c.view)
        .filter_map(|n| match n {
            Node::Slot { name, span } => Some((name.as_deref()?, *span)),
            _ => None,
        })
        .collect();
    // The slots spoken for: a misspelled placeholder explains the one it left
    // undrawn, and a section with nothing in it is a placeholder misplaced.
    let mut drawn: Vec<&str> = Node::walk(&c.view)
        .filter_map(|n| match n {
            Node::Slot { name, .. } => name.as_deref(),
            Node::Section { name, body, .. } if body.is_empty() => Some(name),
            _ => None,
        })
        .collect();
    for (name, span) in &placeholders {
        if slots.iter().any(|s| s.name == *name) {
            continue;
        }
        sink.push(TypeError::new(
            "syntax-children-without-slot",
            format!(
                "`@{name}` belongs in a component that declares `slot {name}`; {}",
                choices(&c.name, name, slots, &drawn)
            ),
            *span,
        ));
        drawn.extend(near(name, slots, &drawn));
    }
    // A typed hole stands for view still to be written.
    if Node::walk(&c.view).any(|n| matches!(n, Node::Hole(_))) {
        return;
    }
    let undrawn = slots
        .iter()
        .filter(|s| !drawn.contains(&s.name.as_str()))
        .map(|s| format!("`@{}`", s.name))
        .collect::<Vec<_>>();
    if !undrawn.is_empty() {
        sink.push(TypeError::new(
            "type-undrawn-slot",
            format!(
                "`{}` declares {} but never draws it in its view",
                c.name,
                undrawn.join(", ")
            ),
            c.span,
        ));
    }
}

/// The fills under one use, and the slots it must fill.
fn check_use(node: &Node, file: &File, index: &HashMap<&str, usize>, sink: &mut Sink) {
    let Node::Use {
        name: component,
        children,
        span,
        ..
    } = node
    else {
        return;
    };
    // An unknown component, or anything under one that declares no `slot`, has
    // its own refusal.
    let Some(callee) = index
        .get(component.as_str())
        .map(|&at| &file.components[at])
        .filter(|c| c.slot)
    else {
        return;
    };
    let slots = file.named_slots(component);
    let fills: Vec<(&str, Span)> = children
        .iter()
        .filter_map(|n| match n {
            Node::Section { name, span, .. } => Some((name.as_str(), *span)),
            _ => None,
        })
        .collect();
    // The slots spoken for. A misspelled fill already explains the one it
    // left empty.
    let mut filled: Vec<&str> = fills.iter().map(|(name, _)| *name).collect();
    for (name, at) in &fills {
        if slots.iter().any(|s| s.name == *name) {
            continue;
        }
        sink.push(TypeError::new(
            "type-unknown-slot",
            format!(
                "`{component}` has no slot `@{name}`; {}",
                choices(component, name, slots, &filled)
            ),
            *at,
        ));
        filled.extend(near(name, slots, &filled));
    }
    // Written with nothing under it, `@footer` is the enclosing component's
    // placeholder, which joins the callee's `children`.
    for node in children {
        let Node::Slot {
            name: Some(name),
            span,
        } = node
        else {
            continue;
        };
        let lost = |s: &NamedSlot| {
            s.name == *name
                && (s.required
                    || !Node::walk(&callee.view).any(|n| matches!(n, Node::Children { .. })))
        };
        if !filled.contains(&name.as_str()) && slots.iter().any(lost) {
            sink.push(TypeError::new(
                "type-misplaced-slot",
                format!(
                    "`@{name}` fills the slot of `{component}` only with content indented under \
                     `@{name}:`; to pass this component's own slot on, that content is `@{name}`"
                ),
                *span,
            ));
            filled.push(name);
        }
    }
    let missing = slots
        .iter()
        .filter(|s| s.required && !filled.contains(&s.name.as_str()))
        .map(|s| format!("`@{}`", s.name))
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        sink.push(TypeError::new(
            "type-missing-slot",
            format!("`{component}` needs {}", missing.join(", ")),
            *span,
        ));
    }
}

/// A route draws its components with nothing indented under them but the
/// shell's screen, so none of their named slots is ever filled.
fn check_routes(file: &File, sink: &mut Sink) {
    let Some(routes) = &file.routes else { return };
    let screens = routes
        .rows
        .iter()
        .filter_map(|r| Some((r.component.as_ref()?, r.span)));
    let fields = routes
        .fields
        .iter()
        .chain(routes.rows.iter().flat_map(|r| &r.fields))
        .filter(|f| matches!(f.name.as_str(), "shell" | "pending" | "empty"))
        .filter_map(|f| match &f.value {
            Expr::Ident(name, _) => Some((name, f.span)),
            _ => None,
        });
    for (component, span) in screens.chain(fields) {
        if let Some(s) = file.named_slots(component).iter().find(|s| s.required) {
            sink.push(TypeError::new(
                "type-missing-slot",
                format!(
                    "`{component}` needs `@{0}`, which a route cannot fill; \
                     declare it `@{0}?: view`",
                    s.name
                ),
                span,
            ));
        }
    }
}

/// The unfilled slot `name` most plausibly meant.
fn near<'a>(name: &str, slots: &'a [NamedSlot], filled: &[&str]) -> Option<&'a str> {
    let open = slots
        .iter()
        .map(|s| s.name.as_str())
        .filter(|s| !filled.contains(s));
    contract_syntax::suggestion(name, open.collect::<Vec<_>>())
}

/// The slots `component` declares, and the one `name` most plausibly meant.
fn choices(component: &str, name: &str, slots: &[NamedSlot], filled: &[&str]) -> String {
    if slots.is_empty() {
        return format!("`{component}` declares no named slots");
    }
    let names = slots
        .iter()
        .map(|s| format!("`@{}`", s.name))
        .collect::<Vec<_>>()
        .join(", ");
    let hint = near(name, slots, filled)
        .map(|n| format!("; did you mean `@{n}`?"))
        .unwrap_or_default();
    format!("available slots: {names}{hint}")
}
