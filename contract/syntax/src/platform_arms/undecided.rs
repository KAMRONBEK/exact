//! Why a program for one platform keeps both alternatives of a condition on it (LLP 1258.003 D4).
//! Only a refusal and `exact why` ask, so this reads the program that the selection left.

use super::{answered, untyped, visible, Fact, Facts, Platform, PAGE};
use crate::ast::{Attr, BinOp, Component, Expr, File, Node, Stmt, UnOp};
use crate::walk::Binds;
use crate::Span;
use std::borrow::Cow;
use std::collections::BTreeMap;

/// A condition on the device's platform that the build could not decide, with places as `At`.
#[derive(Debug, Clone, PartialEq)]
pub struct UndecidedPlatform<At = Span> {
    /// The condition.
    pub condition: At,
    /// The part of it, or of a derive that it reads, that is not known.
    pub input: At,
    /// Why, as a clause that names the input.
    pub reason: String,
    /// What decides it, as a sentence.
    pub advice: &'static str,
    /// Where each element, argument and value of the alternatives is.
    pub kept: Vec<At>,
}

const APART: &str = "Put the code of one host under a condition that only compares `platform`.";

/// What a name holds that is no [`Fact`].
#[derive(Clone, Copy)]
struct Input<'a> {
    kind: Kind<'a>,
    /// Whether its value comes from the device's platform.
    platform: bool,
}

#[derive(Clone, Copy)]
enum Kind<'a> {
    /// An answer of [`PAGE`] that a gate or a placeholder can replace.
    Page,
    Prop,
    Injected,
    Derived(&'a Expr),
    Changing,
}

#[derive(Clone)]
struct Scope<'a> {
    facts: Facts,
    inputs: BTreeMap<String, Input<'a>>,
}

impl Scope<'_> {
    fn under(&self, bound: Binds<'_>) -> Cow<'_, Self> {
        if bound.is_empty() {
            return Cow::Borrowed(self);
        }
        Cow::Owned(Scope {
            facts: visible(&self.facts, bound).into_owned(),
            inputs: visible(&self.inputs, bound).into_owned(),
        })
    }

    fn page(&self, expr: &Expr) -> bool {
        let Expr::Ident(name, _) = expr else {
            return false;
        };
        self.facts.get(name) == Some(&Fact::Page)
            || matches!(self.inputs.get(name), Some(input) if matches!(input.kind, Kind::Page))
    }

    /// Follow each page parameter once. A helper sees its parameters, not the caller's names.
    fn reads_platform(&self, expr: &Expr, target: &Platform<'_>) -> bool {
        let mut pending = vec![(expr, None)];
        let mut seen = std::collections::BTreeSet::new();
        while let Some((body, param)) = pending.pop() {
            let page = |arg: &Expr| match param {
                None => self.page(arg),
                Some(p) => matches!(arg, Expr::Ident(name, _) if name == p),
            };
            for part in body.walk() {
                match part {
                    Expr::Ident(name, _) if param.is_none() => {
                        if matches!(self.facts.get(name), Some(Fact::Platform | Fact::Is(_)))
                            || self.inputs.get(name).is_some_and(|input| input.platform)
                        {
                            return true;
                        }
                    }
                    Expr::Member(base, field, _) if field == "platform" && page(base) => {
                        return true
                    }
                    Expr::Call(name, args, span) => {
                        let Some(f) = target.function(name, *span) else {
                            continue;
                        };
                        for (arg, p) in args.iter().zip(&f.params) {
                            if page(arg) && seen.insert((&f.name, &p.name)) {
                                pending.push((&f.body, Some(&p.name)));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        false
    }
}

/// The conditions on the device's platform that stay in `file`, the program that a build for
/// `platform` selected.
pub fn undecided_platform(file: &File, platform: &str, known: &[&str]) -> Vec<UndecidedPlatform> {
    if !known.contains(&platform) || answered(file) {
        return Vec::new();
    }
    let target = Platform::new(
        platform,
        known,
        super::Names::Merged,
        file.fns.iter().map(Cow::Borrowed),
    );
    let components: Vec<_> = file.components.iter().map(|c| (file, c)).collect();
    let mut found = Found {
        target,
        all: Vec::new(),
    };
    let scopes = found.target.scopes(&components);
    for (component, scope) in file.components.iter().zip(&scopes) {
        for binding in component
            .derives
            .iter()
            .chain(component.provider_bindings())
        {
            found.value(&binding.expr, scope, None);
        }
        found.view(&component.view, scope);
        for action in &component.actions {
            let mut scope = scope.clone();
            for param in &action.params {
                scope.facts.remove(&param.name);
                scope.inputs.remove(&param.name);
            }
            found.body(&mut action.body.clone(), scope);
        }
    }
    found.all
}

impl Platform<'_> {
    /// What each of `components` knows, and what its other names hold. A name can get a value that
    /// comes from the platform through a prop, a `provide` or a derive, so this repeats until none
    /// does.
    fn scopes<'a>(&self, components: &[(&'a File, &'a Component)]) -> Vec<Scope<'a>> {
        let mut scopes: Vec<_> = (components.iter().zip(self.facts(components)))
            .map(|((_, component), facts)| Scope {
                inputs: inputs(component, &facts),
                facts,
            })
            .collect();
        let calls: Vec<_> = (components.iter().enumerate())
            .flat_map(|(at, (_, c))| Node::walk(&c.view).map(move |node| (at, node)))
            .filter_map(|(at, node)| match node {
                Node::Use { name, args, .. } => Some((at, name, args)),
                _ => None,
            })
            .collect();
        loop {
            let mut reached = Vec::new();
            for (at, (_, component)) in components.iter().enumerate() {
                for (name, input) in scopes[at].inputs.iter().filter(|(_, i)| !i.platform) {
                    let platform = match input.kind {
                        Kind::Page => false,
                        Kind::Derived(expr) => scopes[at].reads_platform(expr, self),
                        Kind::Changing => {
                            let mut states = component.states.iter();
                            states.any(|s| {
                                s.name == *name && scopes[at].reads_platform(&s.expr, self)
                            })
                        }
                        Kind::Prop => calls.iter().any(|(from, callee, args)| {
                            let given = |a: &Attr| {
                                a.name == *name && scopes[*from].reads_platform(&a.value, self)
                            };
                            **callee == component.name && args.iter().any(given)
                        }),
                        Kind::Injected => components.iter().zip(&scopes).any(|((_, c), scope)| {
                            c.provider_bindings()
                                .any(|b| b.name == *name && scope.reads_platform(&b.expr, self))
                        }),
                    };
                    if platform {
                        reached.push((at, name.clone()));
                    }
                }
            }
            if reached.is_empty() {
                return scopes;
            }
            for (at, name) in reached {
                scopes[at]
                    .inputs
                    .entry(name)
                    .and_modify(|i| i.platform = true);
            }
        }
    }

    /// The part of `expr` that leaves it undecided, and why. `Err` is the place of a part that no
    /// name tells about.
    fn undecided(
        &self,
        expr: &Expr,
        scope: &Scope<'_>,
        derives: &mut Vec<String>,
    ) -> Result<(Span, String, &'static str), Span> {
        let decided = |expr| self.fact(expr, &scope.facts).is_some();
        match expr {
            Expr::Call(_, args, at) => {
                for arg in args {
                    if !self.known_argument(arg, &scope.facts) {
                        return self.undecided(arg, scope, derives);
                    }
                }
                Err(*at)
            }
            Expr::Unary(UnOp::Not, of, _) => self.undecided(of, scope, derives),
            Expr::Binary(BinOp::And | BinOp::Or | BinOp::Eq | BinOp::Ne, left, right, _) => {
                match (&**left, &**right) {
                    (Expr::Str(name, at), read) | (read, Expr::Str(name, at)) => {
                        if decided(read) {
                            let reason = format!("no host has the name `\"{name}\"`");
                            Ok((*at, reason, "Correct the name."))
                        } else {
                            self.undecided(read, scope, derives)
                        }
                    }
                    (left, right) => {
                        let open = if decided(left) { right } else { left };
                        self.undecided(open, scope, derives)
                    }
                }
            }
            Expr::Member(page, _, _) if matches!(&**page, Expr::Ident(name, _) if scope.inputs.get(name).is_some_and(|i| matches!(i.kind, Kind::Page))) => {
                self.undecided(page, scope, derives)
            }
            Expr::Ident(name, at) => {
                let changing = || format!("`{name}` is known only while the app runs");
                let input = scope.inputs.get(name);
                let kind = input.map(|input| input.kind);
                let advice = match kind {
                    Some(Kind::Prop) if input.is_some_and(|i| i.platform) => {
                        "Pass it with `provide` and `inject`, which a check follows."
                    }
                    _ => APART,
                };
                let reason = match kind {
                    Some(Kind::Page) => {
                        let reason = format!("`{name}` has a gate or a placeholder, which can replace the answer of the device");
                        return Ok((*at, reason, "Read `exactPage()` without it."));
                    }
                    Some(Kind::Prop) => format!("`{name}` is a prop, and a check does not follow what each caller passes"),
                    Some(Kind::Injected) => format!("not every component that provides `{name}` gives it the same answer about the platform"),
                    Some(Kind::Derived(of)) if !derives.contains(name) => {
                        derives.push(name.clone());
                        if let Ok(found) = self.undecided(of, scope, derives) {
                            return Ok(found);
                        }
                        changing()
                    }
                    _ => changing(),
                };
                Ok((*at, reason, advice))
            }
            _ => Err(expr.span()),
        }
    }
}

/// The names of `component` that hold no fact.
fn inputs<'a>(component: &'a Component, facts: &Facts) -> BTreeMap<String, Input<'a>> {
    let page = |source: &str| {
        if source == PAGE {
            Kind::Page
        } else {
            Kind::Changing
        }
    };
    let props = component.props.iter().map(|p| (&p.name, Kind::Prop));
    let injects = component.injects.iter().map(|p| (&p.name, Kind::Injected));
    let states = component.states.iter().map(|s| (&s.name, Kind::Changing));
    let resources = component
        .resources
        .iter()
        .map(|r| (&r.name, page(&r.source)));
    let derives = component.derives.iter();
    let derives = derives.map(|d| (&d.name, Kind::Derived(&d.expr)));
    props
        .chain(injects)
        .chain(states)
        .chain(resources)
        .chain(derives)
        .filter(|(name, _)| matches!(facts.get(*name), None | Some(Fact::Runtime(_))))
        .map(|(name, kind)| {
            let platform = false;
            (name.clone(), Input { kind, platform })
        })
        .collect()
}

struct Found<'a> {
    target: Platform<'a>,
    all: Vec<UndecidedPlatform>,
}

impl Found<'_> {
    // Only an `if` can lose an arm while its condition still runs.
    fn add_if(&mut self, cond: &Expr, scope: &Scope<'_>, kept: Vec<Span>) {
        if self.target.settles(cond, &scope.facts).is_none() {
            self.add(cond, scope, kept);
        }
    }

    /// Add `cond`, which stays, if it reads the platform. A fragment that is called twice has it
    /// twice.
    fn add(&mut self, cond: &Expr, scope: &Scope<'_>, kept: Vec<Span>) {
        let target = &self.target;
        if !scope.reads_platform(cond, target) {
            return;
        }
        let (input, reason, advice) = target
            .undecided(cond, scope, &mut Vec::new())
            .unwrap_or_else(|at| {
                let reason = "this value is known only while the app runs";
                (at, reason.into(), APART)
            });
        self.push(UndecidedPlatform {
            condition: cond.span(),
            input,
            reason,
            advice,
            kept,
        });
    }

    fn push(&mut self, found: UndecidedPlatform) {
        let place = |u: &UndecidedPlatform| (u.condition, u.input);
        match self.all.iter_mut().find(|u| place(u) == place(&found)) {
            Some(known) => known.kept.extend(found.kept),
            None => self.all.push(found),
        }
    }

    fn view(&mut self, nodes: &[Node], scope: &Scope<'_>) {
        for node in nodes {
            if let Node::When {
                cond,
                then,
                otherwise,
                ..
            } = node
            {
                let mut kept = Vec::new();
                for node in Node::walk(then).chain(Node::walk(otherwise)) {
                    kept.push(node.span());
                    kept.extend(attrs(node).iter().map(|a| a.span));
                    kept.extend(node.exprs().flat_map(Expr::walk).map(Expr::span));
                }
                self.add_if(cond, scope, kept);
            }
            for expr in node.exprs() {
                let mut attrs = attrs(node).iter();
                let attr = attrs.find(|a| std::ptr::eq(&a.value, expr));
                self.value(expr, scope, attr.map(|a| a.span));
            }
            for (list, bound) in node.scoped_child_lists() {
                self.view(list, &scope.under(bound));
            }
        }
    }

    /// The conditional values in `expr`, the value of the attribute at `attr` if it has one.
    fn value(&mut self, expr: &Expr, scope: &Scope<'_>, attr: Option<Span>) {
        if let Expr::Ternary(cond, yes, no, _) = expr {
            let kept = yes.walk().chain(no.walk()).map(Expr::span).chain(attr);
            let kept = kept.collect();
            if let Some(Fact::Is(holds)) = self.target.fact(cond, &scope.facts) {
                // `Platform::choose` leaves an untyped value, and `Platform::select` passes it no
                // list of a `for`.
                let reason = if untyped(if holds { yes } else { no }) {
                    "`none` and `[]` take their type from the other alternative"
                } else {
                    "a `?:` in this place keeps both values"
                };
                self.push(UndecidedPlatform {
                    condition: cond.span(),
                    input: cond.span(),
                    reason: reason.into(),
                    advice: "Put the element of one host under an `if`.",
                    kept,
                });
            } else {
                self.add(cond, scope, kept);
            }
        }
        for (operand, bound) in expr.scoped_operands() {
            self.value(operand, &scope.under(bound), attr);
        }
    }

    fn body(&mut self, body: &mut [Stmt], mut scope: Scope<'_>) {
        for stmt in body {
            if let Stmt::If { cond, .. } = &*stmt {
                let mut kept = Vec::new();
                places(stmt, &mut kept);
                self.add_if(cond, &scope, kept);
            }
            for expr in stmt.exprs() {
                self.value(expr, &scope, None);
            }
            if let Stmt::Let { name, expr, .. } = &*stmt {
                let fact = self.target.fact(expr, &scope.facts);
                let local = Input {
                    kind: Kind::Changing,
                    platform: scope.reads_platform(expr, &self.target),
                };
                scope.inputs.insert(name.clone(), local);
                scope.facts.remove(name);
                scope.facts.extend(fact.map(|fact| (name.clone(), fact)));
            }
            for (block, bound) in stmt.scoped_blocks_mut() {
                self.body(block, scope.under(bound).into_owned());
            }
        }
    }
}

/// The place of each statement and value in the blocks of `stmt`.
fn places(stmt: &Stmt, kept: &mut Vec<Span>) {
    for stmt in stmt.blocks().into_iter().flatten() {
        kept.push(stmt.span());
        kept.extend(stmt.exprs().flat_map(Expr::walk).map(Expr::span));
        places(stmt, kept);
    }
}

fn attrs(node: &Node) -> &[Attr] {
    match node {
        Node::Element { attrs, .. }
        | Node::Use { args: attrs, .. }
        | Node::WithStyle { attrs, .. }
        | Node::Section { attrs, .. } => attrs,
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNOWN: [&str; 3] = ["ios", "android", "web"];

    /// `line: reason` of each condition that a build for Android keeps.
    fn kept(page: &str, body: &str) -> Vec<String> {
        let source = format!(
            "type Page = {{ platform: string }}\n\ncomponent App:\n  resource page = exactPage(){page} as shape Page\n{body}"
        );
        let mut file = crate::parse(&source).expect("parses");
        let selected = crate::select_platform(&file, "android", &KNOWN, &[]);
        file = selected.unwrap_or(file);
        crate::normalize_selected(&mut file).expect("normalizes");
        let found = undecided_platform(&file, "android", &KNOWN).into_iter();
        found
            .map(|u| {
                let input = source.lines().nth(u.input.line as usize - 1).unwrap();
                let input = &input[u.input.col as usize - 1..u.input.end_col as usize - 1];
                format!("{input}: {}", u.reason)
            })
            .collect()
    }

    #[test]
    fn the_input_that_leaves_a_condition_open_is_named() {
        let state = "  state busy = false\n";
        let changing = "busy: `busy` is known only while the app runs";
        for (page, body, reason) in [
            ("", "  view:\n    if busy || page.platform == \"ios\":\n      text \"a\"\n", changing),
            ("", "  view:\n    text \"a\" color=(page.platform == \"android\" && busy ? \"red\" : \"blue\")\n", changing),
            ("", "  state other = false\n  derive native = busy && page.platform == \"ios\"\n  view:\n    if native || other:\n      text \"a\"\n", changing),
            ("", "  derive native = busy && page.platform == \"ios\"\n  view:\n    text \"a\" color=(native ? \"red\" : \"blue\")\n", changing),
            // The derive is followed to what it reads.
            ("", "  derive native = busy || page.platform == \"ios\"\n  view:\n    if !native:\n      text \"a\"\n", changing),
            ("", "  action go:\n    if busy || page.platform == \"ios\":\n      ring()\n  view:\n    button \"a\" press=go\n", changing),
            ("", "  action go:\n    let open = busy || page.platform == \"ios\"\n    if open:\n      ring()\n  view:\n    button \"a\" press=go\n", "open: `open` is known only while the app runs"),
            ("", "  state a: string[] = []\n  view:\n    for item in (page.platform == \"ios\" ? a : a) key=item:\n      text item\n", "platform: a `?:` in this place keeps both values"),
            ("", "  view:\n    if page.platform == \"wbe\":\n      text \"a\"\n", "\"wbe\": no host has the name `\"wbe\"`"),
            ("", "  derive tip = page.platform == \"ios\" ? some(\"a\") : none\n  view:\n    text \"a\"\n", "platform: `none` and `[]` take their type from the other alternative"),
            ("", "  view:\n    Row(native=page.platform == \"ios\")\n\ncomponent Row:\n  props:\n    native: bool\n  view:\n    if native:\n      text \"a\"\n", "native: `native` is a prop, and a check does not follow what each caller passes"),
            ("", "  provide:\n    native = busy || page.platform == \"ios\"\n  view:\n    Row()\n\ncomponent Row:\n  inject:\n    native: bool\n  view:\n    if native:\n      text \"a\"\n", "native: not every component that provides `native` gives it the same answer about the platform"),
        ] {
            assert_eq!(kept(page, &format!("{state}{body}")), [reason], "{body}");
        }
        let gated = kept(
            " when busy",
            &format!("{state}  view:\n    if page.platform == \"ios\":\n      text \"a\"\n"),
        );
        assert_eq!(gated, ["page: `page` has a gate or a placeholder, which can replace the answer of the device"]);
    }

    #[test]
    fn a_decided_condition_and_one_without_the_platform_are_not_named() {
        let state = "  state busy = false\n  state rows: string[] = []\n";
        for body in [
            "if page.platform == \"ios\":\n      text \"a\"",
            "if busy:\n      text \"a\"",
            // Never holds on Android, so its arm is empty.
            "if busy && page.platform == \"ios\":\n      text \"a\"",
            // The row hides the derive.
            "for native in rows key=native:\n      if native == \"a\":\n        text \"a\"",
        ] {
            let derive = "  derive native = busy || page.platform == \"ios\"\n";
            assert_eq!(
                kept("", &format!("{state}{derive}  view:\n    {body}\n")),
                [""; 0],
                "{body}"
            );
        }
    }
}
