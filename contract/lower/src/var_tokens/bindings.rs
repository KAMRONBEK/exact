//! Find the literal producers of a style value before expansion (LLP 1153 D6).
//! Only result positions carry CSS. A condition, comparison or displayed string
//! still reads the original spelling, even when it shares a binding with a row.

use super::{mentions, refusal, tags, value, Mode, Rewritten, Tokens};
use contract_syntax::{Attr, BinOp, Component, Expr, File, Node, Stmt};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Name {
    Local(usize, String),
    Function(String),
}

#[derive(Default)]
struct Reads {
    dependencies: BTreeMap<Name, BTreeSet<Name>>,
    users: BTreeMap<Name, Vec<Name>>,
    plain: BTreeSet<Name>,
    style: BTreeMap<Name, Attr>,
    // Each name that holds `var()` text, with a property that the text reads.
    variables: BTreeMap<Name, String>,
    scoped: Option<Scoped>,
}

/// What a search for element property reads follows, besides one component's bindings.
struct Scoped {
    components: BTreeMap<String, usize>,
    declared: BTreeSet<String>,
    // A property that a style row reads passes its value on to that row.
    read: BTreeSet<String>,
}

impl Scoped {
    /// The property that text in `e` reads, where the text can be part of its result.
    fn literal(&self, e: &Expr) -> Option<String> {
        match e {
            Expr::Str(..) | Expr::Template(..) => {
                super::scoped::reference(e, |name| self.declared.contains(name))
            }
            _ => (e.operands().enumerate())
                .filter(|(i, _)| carries(e, *i))
                .find_map(|(_, operand)| self.literal(operand)),
        }
    }
}

impl Reads {
    fn record(&mut self, source: Name, binding: Option<&Name>, style: Option<&Attr>) {
        if let Some(binding) = binding {
            self.dependencies
                .entry(binding.clone())
                .or_default()
                .insert(source);
        } else if let Some(a) = style {
            self.style.entry(source).or_insert_with(|| a.clone());
        } else {
            self.plain.insert(source);
        }
    }

    fn propagate(&mut self) {
        // A binding is used exclusively for style if every consumer ultimately paints it.
        let mut pending: Vec<_> = self.plain.iter().cloned().collect();
        while let Some(key) = pending.pop() {
            for dep in self.dependencies.get(&key).into_iter().flatten() {
                if self.plain.insert(dep.clone()) {
                    pending.push(dep.clone());
                }
            }
        }
        let mut pending: Vec<_> = self.style.keys().cloned().collect();
        while let Some(key) = pending.pop() {
            for dep in self.dependencies.get(&key).into_iter().flatten() {
                if !self.style.contains_key(dep) {
                    self.style.insert(dep.clone(), self.style[&key].clone());
                    pending.push(dep.clone());
                }
            }
        }
        for (name, deps) in &self.dependencies {
            for dep in deps {
                self.users
                    .entry(dep.clone())
                    .or_default()
                    .push(name.clone());
            }
        }
        let mut pending: Vec<_> = self.variables.keys().cloned().collect();
        while let Some(key) = pending.pop() {
            for user in self.users.get(&key).into_iter().flatten() {
                if !self.variables.contains_key(user) {
                    self.variables
                        .insert(user.clone(), self.variables[&key].clone());
                    pending.push(user.clone());
                }
            }
        }
        self.style.retain(|k, _| self.variables.contains_key(k));
    }

    fn passes(&self) -> fn(&Expr, usize) -> bool {
        self.scoped.as_ref().map_or(result_operand, |_| carries)
    }

    fn feeds_row(&self, attr: &str) -> bool {
        let read = self.scoped.as_ref().map(|s| &s.read);
        attr.strip_prefix("--")
            .is_some_and(|name| read.is_some_and(|r| r.contains(name)))
    }

    /// Record what `value` gives `target` in a search for element property reads.
    fn pass(&mut self, target: Name, value: &Expr, component: usize, bound: &mut Vec<String>) {
        if let Some(name) = self.scoped.as_ref().and_then(|s| s.literal(value)) {
            self.variables.entry(target.clone()).or_insert(name);
        }
        references(
            value,
            component,
            bound,
            Some(carries),
            &mut |key, result| {
                if result {
                    self.record(key, Some(&target), None);
                }
            },
        );
    }

    /// Follow a component's arguments, and the names that a `let`, `for` or `match` binds.
    fn pass_on(&mut self, node: &Node, component: usize, bound: &mut Vec<String>) {
        let Some(scoped) = &self.scoped else {
            return;
        };
        if let Node::Use { name, args, .. } = node {
            if let Some(&target) = scoped.components.get(name) {
                for a in args {
                    let prop = Name::Local(target, a.name.clone());
                    self.pass(prop, &a.value, component, bound);
                }
            }
            return;
        }
        for (_, names) in node.scoped_child_lists() {
            for name in names.iter() {
                for e in node.exprs() {
                    self.pass(Name::Local(component, name.to_owned()), e, component, bound);
                }
            }
        }
    }
}

fn result_operand(parent: &Expr, index: usize) -> bool {
    match parent {
        Expr::Typed(..) | Expr::Template(..) | Expr::Binary(BinOp::Add, ..) => true,
        Expr::Ternary(..) | Expr::Match { .. } | Expr::EnumMatch { .. } | Expr::Let { .. } => {
            index > 0
        }
        _ => false,
    }
}

/// Whether an operand's text can be part of the result, also through a call or a list.
fn carries(parent: &Expr, index: usize) -> bool {
    match parent {
        Expr::Ternary(..) => index > 0,
        Expr::Binary(op, ..) => *op == BinOp::Add,
        _ => true,
    }
}

fn references(
    expr: &Expr,
    component: usize,
    bound: &mut Vec<String>,
    result: Option<fn(&Expr, usize) -> bool>,
    f: &mut impl FnMut(Name, bool),
) {
    match expr {
        Expr::Ident(n, _) if !bound.contains(n) => {
            f(Name::Local(component, n.clone()), result.is_some())
        }
        Expr::Call(n, ..) => f(Name::Function(n.clone()), result.is_some()),
        _ => {}
    }
    for (i, (operand, names)) in expr.scoped_operands().enumerate() {
        let depth = bound.len();
        bound.extend(names.iter().map(str::to_owned));
        references(
            operand,
            component,
            bound,
            result.filter(|passes| passes(expr, i)),
            f,
        );
        bound.truncate(depth);
    }
}

/// Follow each published expression back to its producers. A shared input
/// can have several callers, each in its own component scope.
pub(super) fn published_inputs(file: &File) -> BTreeSet<contract_syntax::Span> {
    let components = || file.components.iter().chain(&file.members).enumerate();
    let mut pending = Vec::new();
    for (id, c) in components() {
        for node in Node::walk(&c.view) {
            if let Node::Element { tag, attrs, .. } = node {
                for a in attrs
                    .iter()
                    .filter(|a| crate::dataset::custom(tag, &a.name))
                {
                    pending.push((id, &a.value));
                }
            }
        }
    }
    let mut published = BTreeSet::new();
    if pending.is_empty() {
        return published;
    }
    let ids: BTreeMap<_, _> = components().map(|(id, c)| (&c.name, id)).collect();
    let mut sources = BTreeMap::new();
    for f in &file.fns {
        sources.insert(Name::Function(f.name.clone()), vec![(usize::MAX, &f.body)]);
    }
    for (id, c) in components() {
        for d in &c.derives {
            sources.insert(Name::Local(id, d.name.clone()), vec![(id, &d.expr)]);
        }
        for node in Node::walk(&c.view) {
            if let Node::Use { name, args, .. } = node {
                let Some(&target) = ids.get(name) else {
                    continue;
                };
                for a in args {
                    sources
                        .entry(Name::Local(target, a.name.clone()))
                        .or_default()
                        .push((id, &a.value));
                }
            }
        }
    }
    while let Some((id, e)) = pending.pop() {
        published.insert(e.span());
        references(e, id, &mut Vec::new(), None, &mut |key, _| {
            if let Some(values) = sources.remove(&key) {
                pending.extend(values);
            }
        });
    }
    published
}

fn view(nodes: &[Node], component: usize, bound: &mut Vec<String>, reads: &mut Reads) {
    let passes = reads.passes();
    for node in nodes {
        reads.pass_on(node, component, bound);
        let mut note = |reads: &mut Reads, expr: &Expr, style: Option<&Attr>| {
            references(
                expr,
                component,
                bound,
                style.map(|_| passes),
                &mut |key, result| {
                    reads.record(key, None, style.filter(|_| result));
                },
            );
        };
        match node {
            Node::Element { attrs, .. } | Node::WithStyle { attrs, .. } => {
                if let Node::Element { positional, .. } = node {
                    for e in positional {
                        note(reads, e, None);
                    }
                }
                for a in attrs {
                    let style = tags::style(&a.name) || reads.feeds_row(&a.name);
                    note(reads, &a.value, style.then_some(a));
                }
            }
            _ => {
                for e in node.exprs() {
                    note(reads, e, None);
                }
            }
        }
        for (children, names) in node.scoped_child_lists() {
            let depth = bound.len();
            if reads.scoped.is_none() || matches!(node, Node::Use { .. }) {
                bound.extend(names.iter().map(str::to_owned));
            }
            view(children, component, bound, reads);
            bound.truncate(depth);
        }
    }
}

// Include every write to a state, including those in a branch.
fn statements(items: &mut [Stmt], f: &mut impl FnMut(Option<&str>, &mut Expr)) {
    for stmt in items {
        if let Stmt::Send { key: Some(key), .. } = stmt {
            f(None, key);
        }
        match stmt {
            Stmt::Assign { target, expr, .. } => f(Some(target), expr),
            Stmt::Let { expr, .. } => f(None, expr),
            Stmt::Command { args, .. } | Stmt::Send { args, .. } => {
                for e in args {
                    f(None, e);
                }
            }
            Stmt::If {
                cond,
                then,
                otherwise,
                ..
            } => {
                f(None, cond);
                statements(then, f);
                statements(otherwise, f);
            }
            Stmt::Match {
                subject,
                some,
                none,
                ..
            } => {
                f(None, subject);
                statements(&mut some.1, f);
                statements(none, f);
            }
            Stmt::MatchArms { subject, arms, .. } => {
                f(None, subject);
                for arm in arms {
                    statements(&mut arm.body, f);
                }
            }
            Stmt::Call { body, .. } => statements(body, f),
            Stmt::Refresh { .. } | Stmt::More { .. } | Stmt::Retry { .. } => {}
        }
    }
}

fn bindings(file: &mut File, mut visit: impl FnMut(usize, Option<Name>, &mut Expr)) {
    for f in &mut file.fns {
        visit(
            usize::MAX,
            Some(Name::Function(f.name.clone())),
            &mut f.body,
        );
    }
    for (id, c) in file
        .components
        .iter_mut()
        .chain(file.members.as_mut())
        .enumerate()
    {
        let mut local =
            |n: Option<&str>, e: &mut Expr| visit(id, n.map(|s| Name::Local(id, s.to_owned())), e);
        for b in c.states.iter_mut().chain(&mut c.derives) {
            local(Some(&b.name), &mut b.expr);
        }
        for a in &mut c.actions {
            statements(&mut a.body, &mut local);
        }
    }
}

fn extra_reads(c: &Component, id: usize, reads: &mut Reads) {
    for e in c.provider_bindings().map(|b| &b.expr).chain(
        c.resources
            .iter()
            .flat_map(|r| r.args.iter().chain(&r.gate)),
    ) {
        references(e, id, &mut Vec::new(), None, &mut |n, _| {
            reads.record(n, None, None)
        });
    }
    for p in &c.states {
        if c.persists(&p.name) {
            reads.plain.insert(Name::Local(id, p.name.clone()));
        }
    }
}

// A shared literal binding must keep its value for non-style readers. Project
// the known alternatives only at a style use, evaluating its source once.
type Replacements = BTreeMap<Name, BTreeMap<String, String>>;

fn specialize(e: &mut Expr, id: usize, bound: &mut Vec<String>, changes: &Replacements) {
    let key = match e {
        Expr::Ident(n, _) if !bound.contains(n) => Some(Name::Local(id, n.clone())),
        Expr::Call(n, ..) => Some(Name::Function(n.clone())),
        _ => None,
    };
    if let Some(values) = key.and_then(|k| changes.get(&k)) {
        let span = e.span();
        let name = "$css".to_owned();
        let read = || Expr::Ident(name.clone(), span);
        let mut body = read();
        for (raw, css) in values {
            let test = Expr::Binary(
                BinOp::Eq,
                Box::new(read()),
                Box::new(Expr::Str(raw.clone(), span)),
                span,
            );
            body = Expr::Ternary(
                Box::new(test),
                Box::new(Expr::Str(css.clone(), span)),
                Box::new(body),
                span,
            );
        }
        *e = Expr::Let {
            name,
            value: Box::new(std::mem::replace(e, Expr::None(span))),
            body: Box::new(body),
            span,
        };
        return;
    }
    let results: Vec<_> = e
        .operands()
        .enumerate()
        .map(|(i, _)| result_operand(e, i))
        .collect();
    for ((child, names), result) in e.scoped_operands_mut().zip(results) {
        if !result {
            continue;
        }
        let depth = bound.len();
        bound.extend(names.iter().map(str::to_owned));
        specialize(child, id, bound, changes);
        bound.truncate(depth);
    }
}

fn specialize_view(nodes: &mut [Node], id: usize, bound: &mut Vec<String>, changes: &Replacements) {
    for n in nodes {
        if let Node::Element { attrs, .. } | Node::WithStyle { attrs, .. } = n {
            for a in attrs.iter_mut().filter(|a| tags::style(&a.name)) {
                specialize(&mut a.value, id, bound, changes);
            }
        }
        for (children, names) in n.scoped_child_lists_mut() {
            let depth = bound.len();
            bound.extend(names.iter().map(str::to_owned));
            specialize_view(children, id, bound, changes);
            bound.truncate(depth);
        }
    }
}

/// Follow each element property reference through props, bindings and binders.
fn scoped_reads(file: &mut File, declared: BTreeSet<String>, read: BTreeSet<String>) -> Reads {
    let all = || file.components.iter().chain(&file.members).enumerate();
    let components = all().map(|(id, c)| (c.name.clone(), id)).collect();
    let mut reads = Reads {
        scoped: Some(Scoped {
            components,
            declared,
            read,
        }),
        ..Reads::default()
    };
    for (id, c) in all() {
        for p in &c.props {
            if let Some(value) = file.prop_default(&c.name, &p.name) {
                reads.pass(Name::Local(id, p.name.clone()), value, id, &mut Vec::new());
            }
        }
        view(&c.view, id, &mut Vec::new(), &mut reads);
    }
    bindings(file, |id, key, e| {
        if let Some(key) = key {
            reads.pass(key, e, id, &mut Vec::new());
        }
    });
    reads.propagate();
    reads
}

/// The components whose props can hold a reference to one of `properties`.
pub(super) fn holders(file: &File, properties: &BTreeSet<String>) -> BTreeSet<usize> {
    let reads = scoped_reads(&mut file.clone(), properties.clone(), properties.clone());
    let held = reads.variables.into_keys().filter_map(|name| match name {
        Name::Local(id, _) => Some(id),
        Name::Function(_) => None,
    });
    held.collect()
}

/// A component's argument or default resolves where a row reads it. Refuse text that a
/// row can only receive as a run-time value.
pub(super) fn check_scoped_inputs(file: &mut File, tokens: &Tokens, out: &mut Rewritten) {
    if tokens.properties.is_empty() {
        return;
    }
    let read = super::scoped::Properties::new(file).used;
    let reads = scoped_reads(file, tokens.properties.keys().cloned().collect(), read);
    if reads.style.is_empty() {
        return;
    }
    let names: Vec<_> = (file.components.iter().chain(&file.members))
        .map(|c| c.declared_name().to_owned())
        .collect();
    let mut check = |target: &Name, e: &Expr, id: usize, stored: bool| {
        let Some(row) = reads.style.get(target) else {
            return;
        };
        let mut held = reads.scoped.as_ref().and_then(|s| s.literal(e));
        if stored {
            references(e, id, &mut Vec::new(), Some(carries), &mut |key, result| {
                if held.is_none() && result {
                    held = reads.variables.get(&key).cloned();
                }
            });
        }
        if let Some(name) = held {
            let place = names
                .get(id)
                .map_or(String::new(), |c| format!(" in `{c}`"));
            out.refused.push(crate::LowerError {
                id: "lower-attr-value",
                message: format!("`{}` receives `var(--{name})` from a stored value{place}, which has no element to read `--{name}` from. Write `var(--{name})` in the style row or pass it as a component argument.", row.name),
                span: e.span(),
            });
        }
    };
    for (id, c) in file.components.iter().chain(&file.members).enumerate() {
        for node in Node::walk(&c.view).filter(|n| !matches!(n, Node::Use { .. })) {
            for name in node
                .scoped_child_lists()
                .flat_map(|(_, names)| names.iter())
            {
                for e in node.exprs() {
                    check(&Name::Local(id, name.to_owned()), e, id, true);
                }
            }
        }
    }
    let states: BTreeSet<_> = (file.components.iter().chain(&file.members).enumerate())
        .flat_map(|(id, c)| {
            c.states
                .iter()
                .map(move |s| Name::Local(id, s.name.clone()))
        })
        .collect();
    bindings(file, |id, key, e| {
        if let Some(key) = key {
            check(&key, e, id, states.contains(&key));
        }
    });
}

pub(super) fn rewrite(file: &mut File, tokens: &Tokens, out: &mut Rewritten) {
    let mut reads = Reads::default();
    bindings(file, |_, k, e| {
        if let Some(k) = k.filter(|_| mentions(e, &|_| true)) {
            reads.variables.insert(k, String::new());
        }
    });
    if reads.variables.is_empty() {
        return;
    }
    bindings(file, |id, key, e| {
        references(
            e,
            id,
            &mut Vec::new(),
            Some(result_operand),
            &mut |source, result| {
                reads.record(source, key.as_ref().filter(|_| result), None);
            },
        );
    });
    for (id, c) in file
        .components
        .iter()
        .chain(file.members.as_ref())
        .enumerate()
    {
        view(&c.view, id, &mut Vec::new(), &mut reads);
        extra_reads(c, id, &mut reads);
    }
    reads.propagate();
    let mut changes = Replacements::new();
    bindings(file, |_, key, e| {
        let Some(k) = key else {
            return;
        };
        let Some(attr) = reads.style.get(&k) else {
            return;
        };
        if !mentions(e, &|_| true) {
            return;
        }
        let mut next = e.clone();
        let mut failed = None;
        value(&mut next, tokens, Mode::Row, out, &mut failed);
        if let Some((why, literal, span)) = failed {
            out.refused.push(refusal(attr, why, &literal, span, tokens));
        } else if !reads.plain.contains(&k) {
            *e = next;
        } else {
            for (raw, css) in e.walk().zip(next.walk()) {
                if let (Expr::Str(a, _), Expr::Str(b, _)) = (raw, css) {
                    if a != b {
                        changes
                            .entry(k.clone())
                            .or_default()
                            .insert(a.clone(), b.clone());
                    }
                }
            }
        }
    });
    if changes.is_empty() {
        return;
    }
    let mut queue: Vec<_> = changes.keys().cloned().collect();
    while let Some(key) = queue.pop() {
        for user in reads.users.get(&key).into_iter().flatten() {
            if reads.plain.contains(user) && reads.style.contains_key(user) {
                let incoming = changes[&key].clone();
                let values = changes.entry(user.clone()).or_default();
                let count = values.len();
                values.extend(incoming);
                if values.len() != count {
                    queue.push(user.clone());
                }
            }
        }
    }
    bindings(file, |id, key, e| {
        if key.is_some_and(|k| reads.style.contains_key(&k) && !reads.plain.contains(&k)) {
            specialize(e, id, &mut Vec::new(), &changes);
        }
    });
    for (id, c) in file
        .components
        .iter_mut()
        .chain(file.members.as_mut())
        .enumerate()
    {
        specialize_view(&mut c.view, id, &mut Vec::new(), &changes);
    }
}
