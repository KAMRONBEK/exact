//! Check private targets while the written component still owns all its names.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

fn error(span: Span, message: impl Into<String>) -> SyntaxError {
    SyntaxError {
        id: "syntax-local-id",
        message: message.into(),
        span,
    }
}

// Count placements per slot, including forwarded fills. Two means many.
// Counts only increase, even when the file contains a component cycle.
pub(super) type Slots = BTreeMap<String, BTreeMap<String, u8>>;

fn placements(slots: &Slots, receiver: &str, child: &Node) -> u8 {
    let slot = match child {
        Node::Section { name, .. } => name.as_str(),
        _ => "",
    };
    slots
        .get(receiver)
        .and_then(|m| m.get(slot))
        .copied()
        .unwrap_or(0)
}

/// How often each instance of `child` appears in one of `node`.
pub(super) fn copies(node: &Node, child: &Node, slots: &Slots) -> u8 {
    match node {
        Node::Use { name, .. } => placements(slots, name, child),
        Node::Each { .. } if !node.is_keyed_use() => 2,
        _ => 1,
    }
}

pub(super) fn slot_counts(file: &File) -> Slots {
    fn visit(node: &Node, count: u8, slots: &Slots, out: &mut BTreeMap<String, u8>) {
        let slot = match node {
            Node::Children { .. } => "",
            Node::Slot { name, .. } => name.as_deref().unwrap_or_default(),
            _ => {
                for child in node.child_lists().flatten() {
                    let copies = copies(node, child, slots);
                    if copies != 0 {
                        visit(child, (count * copies).min(2), slots, out);
                    }
                }
                return;
            }
        };
        let n = out.entry(slot.to_owned()).or_default();
        *n = (*n + count).min(2);
    }
    let mut slots = Slots::new();
    loop {
        let mut next = Slots::new();
        for c in file.components.iter().filter(|c| c.slot) {
            let mut counts = BTreeMap::new();
            for node in &c.view {
                visit(node, 1, &slots, &mut counts);
            }
            next.insert(c.name.clone(), counts);
        }
        if next == slots {
            return slots;
        }
        slots = next;
    }
}

pub(super) struct Targets<'a> {
    ids: BTreeMap<String, (Span, bool)>,
    slots: &'a Slots,
    copies: u8,
    /// Whether the app declares its own `langOf`.
    own_lang_of: bool,
}

impl Rewriter<'_> {
    pub(super) fn region_nodes(&mut self, receiver: Option<&str>, nodes: &mut [Node]) -> R {
        let Some(targets) = &self.targets else {
            return self.nodes(nodes);
        };
        let (outer, slots) = (targets.copies, targets.slots);
        for node in nodes {
            let copies = receiver.map_or(2, |name| placements(slots, name, node));
            self.targets.as_mut().unwrap().copies = (outer * copies).min(2);
            self.nodes(std::slice::from_mut(node))?;
        }
        self.targets.as_mut().unwrap().copies = outer;
        Ok(())
    }

    pub(super) fn private_target(
        &mut self,
        expr: &Expr,
        declare: bool,
    ) -> Result<bool, SyntaxError> {
        let Expr::Ident(name, span) = expr else {
            return Ok(false);
        };
        let Some(targets) = &mut self.targets else {
            return Ok(false);
        };
        let Some((_, seen)) = targets.ids.get_mut(name) else {
            return Ok(false);
        };
        if self.bound.get(name) != Some(&1) {
            return Ok(false);
        }
        if declare && targets.copies == 0 {
            return Ok(true);
        }
        if declare && targets.copies > 1 {
            return Err(error(*span, "A localId needs one element per instance. Declare it in a component inside the loop or repeated slot."));
        }
        if declare && std::mem::replace(seen, true) {
            return Err(error(*span, format!("A localId target appears once. Give the other element its own derive and id instead of `id={name}`.")));
        }
        Ok(true)
    }
}

impl Rewriter<'_> {
    /// `langOf` gives away no id, so it takes a private one.
    pub(super) fn reads_private_target(
        &mut self,
        call: &str,
        args: &[Expr],
    ) -> Result<bool, SyntaxError> {
        let standard = |targets: &Targets| call == "langOf" && !targets.own_lang_of;
        if !self.targets.as_ref().is_some_and(standard) || self.local(call) {
            return Ok(false);
        }
        match args {
            [id] => self.private_target(id, false),
            _ => Ok(false),
        }
    }
}

pub(super) fn path(root: bool, at: Span, suffix: String) -> Expr {
    if root {
        Expr::Str(format!("_exact_local{suffix}"), at)
    } else {
        Expr::Template(
            vec![
                TemplatePart::Expr(Expr::Ident(LOCAL_ID_PATH.into(), at)),
                TemplatePart::Text(suffix),
            ],
            at,
        )
    }
}

pub(crate) fn expand(file: &mut File, whole: bool) -> R {
    let mut needed = view_targets::qualify(file);
    needed.extend(private_ids(file, whole)?);
    pass_paths(file, needed);
    Ok(())
}

/// Resolve each `localId`. Returns the components that declare one.
fn private_ids(file: &mut File, whole: bool) -> Result<BTreeSet<String>, SyntaxError> {
    let mut needed = BTreeSet::new();
    let declared = |name: &str| {
        file.fns.iter().any(|f| f.name == name) || file.shapes.iter().any(|s| s.name == name)
    };
    if declared("localId") {
        return Ok(needed);
    }
    let own_lang_of = declared("langOf");
    let slots = std::cell::OnceCell::new();
    for i in 0..file.components.len() {
        let c = &mut file.components[i];
        let mut names = BTreeSet::new();
        let mut ids = BTreeMap::new();
        for d in &mut c.derives {
            let Expr::Call(name, args, at) = &d.expr else {
                continue;
            };
            if name != "localId" {
                continue;
            }
            let [Expr::Str(key, _)] = args.as_slice() else {
                return Err(error(
                    *at,
                    r#"Give localId one nonempty string literal, as in `derive fieldID = localId("field")`."#,
                ));
            };
            if key.trim().is_empty() {
                return Err(error(*at, "Give localId a nonempty name for this target."));
            }
            if !names.insert(key.clone()) {
                return Err(error(*at, format!("Declare `localId({key:?})` once in this component. Use a different name for each target.")));
            }
            ids.insert(d.name.clone(), (*at, false));
            d.expr = path(i == 0, *at, format!(":f{}", names.len()));
        }
        if names.is_empty() {
            continue;
        }
        let scope = Scope::default();
        let mut check = Rewriter::new(&scope, None);
        check.targets = Some(Targets {
            ids,
            slots: slots.get_or_init(|| slot_counts(file)),
            copies: 1,
            own_lang_of,
        });
        let c = &mut file.components[i];
        // The loader has spliced these names into the declarations already.
        let outer = std::mem::take(&mut c.members.outer);
        let result = check.component(c, true, None, &c.name.clone());
        c.members.outer = outer;
        result?;
        for (name, (at, seen)) in check.targets.unwrap().ids {
            if whole && !seen {
                return Err(error(
                    at,
                    format!("Bind this localId to one element in this component with `id={name}`."),
                ));
            }
        }
        needed.insert(c.name.clone());
    }
    Ok(needed)
}

/// Give each instance of the `needed` components its path from the root.
fn pass_paths(file: &mut File, mut needed: BTreeSet<String>) {
    if needed.is_empty() {
        return;
    }
    // A route's implicit component call needs a site just like a written call.
    if let Some(view) = crate::inline::routes::expand_outlets(file, &file.components[0].view) {
        file.components[0].view = view;
    }
    // Only calls on the way to a private target need a path. Shared bodies
    // receive it as an ordinary value prop. Inlining substitutes the same value.
    let mut callers = BTreeMap::<_, Vec<_>>::new();
    for c in &file.components {
        for node in Node::walk(&c.view) {
            if let Node::Use { name, .. } = node {
                callers.entry(name).or_default().push(&c.name);
            }
        }
    }
    let mut pending = Vec::from_iter(needed.iter().cloned());
    while let Some(name) = pending.pop() {
        for &caller in callers.get(&name).into_iter().flatten() {
            if needed.insert(caller.clone()) {
                pending.push(caller.clone());
            }
        }
    }
    for (i, c) in file.components.iter_mut().enumerate() {
        if !needed.contains(&c.name) {
            continue;
        }
        if i != 0 {
            c.props.push(Param {
                name: LOCAL_ID_PATH.into(),
                ty: Some(TypeExpr::Named("string".into(), c.span)),
                span: c.span,
            });
        }
        calls(&mut c.view, &needed, i == 0, &mut 0, &mut Vec::new());
    }
    if let Some(syntax) = file.names.vnext.as_deref_mut() {
        needed.remove(&file.components[0].name);
        for preview in &mut syntax.previews {
            calls(&mut preview.body, &needed, true, &mut 0, &mut Vec::new());
        }
        for scenario in &mut syntax.assert_scenarios {
            if needed.contains(&scenario.component) {
                scenario.args.push(Attr {
                    name: LOCAL_ID_PATH.into(),
                    value: path(true, scenario.span, String::new()),
                    span: scenario.span,
                    written: false,
                });
            }
        }
    }
}

fn calls(
    nodes: &mut [Node],
    needed: &BTreeSet<String>,
    root: bool,
    site: &mut usize,
    keys: &mut Vec<Expr>,
) {
    for node in nodes {
        let keyed_call = node.is_keyed_use();
        if let Node::Each {
            key,
            var,
            index,
            list,
            body,
            span,
            ..
        } = node
        {
            let before = *site;
            let old_index = index.clone();
            let (segment, source) = row_key(key, keyed_call, list, var, index, keys.len(), *span);
            let capture = push_key(keys, segment, body, keyed_call, *span);
            calls(body, needed, root, site, keys);
            keys.pop();
            if *site != before {
                bind_key(body, capture);
                bind_source(node, source);
            } else {
                *index = old_index;
            }
            continue;
        }
        if let Node::Use {
            name, args, span, ..
        } = node
        {
            if needed.contains(name) {
                *site += 1;
                let value = path(root, *span, format!(":u{site}"));
                args.push(Attr {
                    name: LOCAL_ID_PATH.into(),
                    value: keyed(value, keys, *span),
                    span: *span,
                    written: false,
                });
            }
        }
        for children in node.child_lists_mut() {
            calls(children, needed, root, site, keys);
        }
    }
}

// Equal keys are numbered in list order. Only earlier rows with the same
// key count, so moving a different key past the editor keeps its identity.
pub(crate) fn row_key(
    key: &Expr,
    keyed_call: bool,
    list: &Expr,
    var: &str,
    index: &mut Option<String>,
    depth: usize,
    span: Span,
) -> (Expr, Option<String>) {
    use crate::inline::routes::{ROUTE_ENTRY_VAR, ROUTE_TAB_VAR};
    let encoded = Expr::Call(LOCAL_ID_KEY.into(), vec![key.clone()].into(), span);
    if keyed_call
        || matches!(var, ROUTE_ENTRY_VAR | ROUTE_TAB_VAR)
        || matches!(list, Expr::List(items, _) if items.len() <= 1)
        || matches!(key, Expr::Ident(id, _) if index.as_ref() == Some(id))
    {
        return (encoded, None);
    }
    let position = index.get_or_insert_with(|| format!("@ordinal{depth}"));
    // In `for row in row.children` the list reads the outer row.
    let source = list
        .walk()
        .any(|e| matches!(e, Expr::Ident(name, _) if name == var || name == position))
        .then(|| format!("@source{depth}"));
    let list = source
        .as_ref()
        .map_or_else(|| list.clone(), |name| Expr::Ident(name.clone(), span));
    let prefix = Expr::Call(
        "slice".into(),
        vec![
            list,
            Expr::Number(0., span),
            Expr::Ident(position.clone(), span),
        ]
        .into(),
        span,
    );
    let prior = crate::inline::subst_values(
        key,
        &BTreeMap::from([
            (var.to_owned(), Expr::Ident("@prior".into(), span)),
            (position.clone(), Expr::Ident("@at".into(), span)),
        ]),
    );
    let matches = Expr::Arrow {
        params: vec!["@prior".into(), "@at".into()],
        body: Box::new(Expr::Binary(
            BinOp::Eq,
            Box::new(prior),
            Box::new(key.clone()),
            span,
        )),
        span,
    };
    let same = Expr::Call("filter".into(), vec![prefix, matches].into(), span);
    let ordinal = Expr::Call("length".into(), vec![same].into(), span);
    (
        Expr::Template(
            vec![
                TemplatePart::Expr(encoded),
                TemplatePart::Text(":d".into()),
                TemplatePart::Expr(ordinal),
            ],
            span,
        ),
        source,
    )
}

pub(crate) fn bind_source(node: &mut Node, source: Option<String>) {
    let (Some(name), Node::Each { list, span, .. }) = (source, &mut *node) else {
        return;
    };
    let span = *span;
    let value = std::mem::replace(list, Expr::Ident(name.clone(), span));
    let body = vec![std::mem::replace(node, Node::Empty(span))];
    *node = Node::Let {
        name,
        value,
        body: body.into(),
        span,
    };
}

// Keep the direct row element visible to collection and swipe lowering.
// Only a name shadowed on the way to a target needs a separate binding.
pub(crate) fn push_key(
    keys: &mut Vec<Expr>,
    value: Expr,
    body: &[Node],
    keyed_call: bool,
    span: Span,
) -> Option<Binding> {
    let shadowed = !keyed_call
        && Node::walk(body).any(|n| {
            n.scoped_child_lists().any(|(_, binds)| {
                !binds.is_empty()
                    && value
                        .walk()
                        .any(|e| matches!(e, Expr::Ident(id, _) if binds.contains(id)))
            })
        });
    if shadowed {
        let name = format!("@row{}", keys.len());
        keys.push(Expr::Ident(name.clone(), span));
        Some(Binding {
            name,
            expr: value,
            span,
        })
    } else {
        keys.push(value);
        None
    }
}

pub(crate) fn bind_key(body: &mut Vec<Node>, capture: Option<Binding>) {
    if let Some(Binding { name, expr, span }) = capture {
        let body = match body.as_mut_slice() {
            [Node::Element { children, .. }] => &mut **children,
            _ => body,
        };
        *body = vec![Node::Let {
            name,
            value: expr,
            body: std::mem::take(body).into(),
            span,
        }];
    }
}

fn keyed(value: Expr, keys: &[Expr], span: Span) -> Expr {
    if keys.is_empty() {
        return value;
    }
    let mut parts = vec![TemplatePart::Expr(value)];
    for key in keys {
        parts.push(TemplatePart::Text(":k".into()));
        parts.push(TemplatePart::Expr(key.clone()));
    }
    Expr::Template(parts, span)
}

impl Node {
    /// An editor supplied through a slot needs the receiver's yield site and row keys.
    pub fn has_local_id_calls(nodes: &[Node]) -> bool {
        Node::walk(nodes).any(|n| {
            matches!(n, Node::Use { args, .. }
            if args.iter().any(|a| a.name == LOCAL_ID_PATH))
        })
    }
}

pub(crate) fn qualify_fill(nodes: &mut [Node], site: usize, keys: &[Expr]) {
    for node in nodes {
        if let Node::Use { args, span, .. } = node {
            if let Some(path) = args.iter_mut().find(|a| a.name == LOCAL_ID_PATH) {
                let value = Expr::Template(
                    vec![
                        TemplatePart::Expr(path.value.clone()),
                        TemplatePart::Text(format!(":s{site}")),
                    ],
                    *span,
                );
                path.value = keyed(value, keys, *span);
            }
        }
        for children in node.child_lists_mut() {
            qualify_fill(children, site, keys);
        }
    }
}

pub(super) fn escape(span: Span) -> SyntaxError {
    error(span, "A localId is private. Use it only as an element's id and the argument of focus or langOf in this component. Pass a public ID to another component.")
}
