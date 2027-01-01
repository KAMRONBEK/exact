//! The program for one platform (LLP 1258.003 D4): the views and the actions without the arms and
//! the alternatives that a condition on `exactPage().platform` never takes there, and without the
//! actions that only such an arm starts.
//!
//! A condition is judged at its place in the tree, by the names bound there. Its span does not
//! identify it: a fragment called twice puts one span under two scopes.

use crate::ast::vnext::{AssertStep, MatchPattern};
use crate::ast::{Attr, BinOp, Component, Expr, File, Node, Stmt, UnOp, STYLE_LIST_ATTR};
use crate::scope::{Kind, Scope};
use crate::walk::Binds;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

mod const_eval;
pub use const_eval::{constant_call, eval_const_bool};
mod undecided;
pub use undecided::{undecided_platform, UndecidedPlatform};

/// The source that answers with the page's facts.
const PAGE: &str = "exactPage";

/// What an expression says on the target.
#[derive(Clone, Copy, PartialEq)]
enum Fact {
    /// The answer of [`PAGE`].
    Page,
    /// Its `platform`.
    Platform,
    /// Whether a condition on the platform holds.
    Is(bool),
    /// The only possible result, but evaluating the condition can trap.
    Runtime(bool),
}

/// The names in scope that hold a fact.
type Facts = BTreeMap<String, Fact>;

#[derive(Clone, Copy)]
enum Names<'a> {
    Merged,
    Local,
    Scoped(&'a [Scope]),
}

impl Names<'_> {
    fn key<'a>(&'a self, name: &'a str, span: crate::Span) -> Option<Cow<'a, str>> {
        match self {
            Self::Merged => Some(Cow::Borrowed(name)),
            Self::Local => Some(Cow::Owned(format!("{}:{name}", span.source_id))),
            Self::Scoped(scopes) => {
                let scope = scopes.get(span.source_id as usize)?;
                let key = scope.names.get(&(Kind::Call, name.to_owned()))?;
                Some(Cow::Borrowed(key))
            }
        }
    }
}

struct Platform<'a> {
    name: &'a str,
    known: &'a [&'a str],
    names: Names<'a>,
    helpers: BTreeMap<String, Option<Cow<'a, crate::FnDecl>>>,
}

impl<'a> Platform<'a> {
    fn function(&self, name: &str, span: crate::Span) -> Option<&crate::FnDecl> {
        let key = self.names.key(name, span)?;
        self.helpers.get(key.as_ref())?.as_deref()
    }

    fn new(
        name: &'a str,
        known: &'a [&'a str],
        names: Names<'a>,
        fns: impl Iterator<Item = Cow<'a, crate::FnDecl>>,
    ) -> Self {
        let mut helpers = BTreeMap::new();
        for f in fns {
            let Some(key) = names.key(&f.name, f.span) else {
                continue;
            };
            helpers
                .entry(key.into_owned())
                .and_modify(|slot| *slot = None)
                .or_insert(Some(f));
        }
        Self {
            name,
            known,
            names,
            helpers,
        }
    }
}

/// A merged program before normalization, with only what `platform` shows. `None` if it compares
/// the device's platform with none of the `known` names, so nothing can be left out.
///
/// An `@section` guard stays: normalization turns it into an `if` later. So does a condition that
/// can change or that another source answers. `started` are actions that something outside the
/// program starts.
pub fn select_platform(
    file: &File,
    platform: &str,
    known: &[&str],
    started: &[&str],
) -> Option<File> {
    if !compares_platform(&[file], platform, known) {
        return None;
    }
    let mut selected = [file.clone()];
    let changed = select_platform_files(&mut selected, platform, known, started);
    let [selected] = selected;
    changed.then_some(selected)
}

/// Whether the program that `files` hold compares the device's platform with one of the `known`
/// names, `platform` being one.
pub fn compares_platform(files: &[&File], platform: &str, known: &[&str]) -> bool {
    let target = Platform::new(platform, known, Names::Merged, std::iter::empty());
    known.contains(&platform) && !files.iter().any(|file| answered(file)) && target.compared(files)
}

/// Leave out what `platform` never shows or runs of a program that is not merged. The first file
/// with a component has the root. Whether there was something.
pub fn select_platform_files(
    files: &mut [File],
    platform: &str,
    known: &[&str],
    started: &[&str],
) -> bool {
    select_platform_scoped(files, platform, known, started, &[])
}

/// Select before merging, using the loader's declarations and imports for each source.
/// Without import scopes, a call in an unmerged program sees only local helpers.
pub fn select_platform_scoped(
    files: &mut [File],
    platform: &str,
    known: &[&str],
    started: &[&str],
    scopes: &[Scope],
) -> bool {
    let names = match (scopes, files.len()) {
        ([], 1) => Names::Merged,
        ([], _) => Names::Local,
        _ => Names::Scoped(scopes),
    };
    let declarations = files
        .iter()
        .flat_map(|file| file.fns.iter().cloned().map(Cow::Owned));
    let target = Platform::new(platform, known, names, declarations);
    // The whole program is normalized too, and reports a fragment that cannot expand.
    let mut expanded = files.iter_mut();
    expanded.all(|file| crate::normalize_vnext::expand_local_fragments(file).is_ok())
        && target.select_files(files, started)
}

/// The view of `root`, an expanded root of `file`, with only what `platform` shows.
pub fn platform_view(file: &File, root: &Component, platform: &str, known: &[&str]) -> Vec<Node> {
    let target = Platform::new(
        platform,
        known,
        Names::Merged,
        file.fns.iter().map(Cow::Borrowed),
    );
    let mut view = root.view.clone();
    if known.contains(&platform) && !answered(file) {
        let components: Vec<_> = file.components.iter().map(|c| (file, c)).collect();
        target.select(
            &mut view,
            &target.known_to((file, root), &components, &Facts::new()),
        );
    }
    view
}

/// Whether `gate`, a condition of `component` in `file`, never holds on `platform`.
pub fn platform_closes(
    file: &File,
    component: &Component,
    gate: &Expr,
    platform: &str,
    known: &[&str],
) -> bool {
    let target = Platform::new(
        platform,
        known,
        Names::Merged,
        file.fns.iter().map(Cow::Borrowed),
    );
    if !known.contains(&platform) || answered(file) {
        return false;
    }
    let components: Vec<_> = file.components.iter().map(|c| (file, c)).collect();
    let facts = target.facts(&components);
    let mut known = components.iter().zip(&facts);
    known
        .find(|((_, c), _)| c.name == component.name)
        .is_some_and(|(_, facts)| target.settles(gate, facts) == Some(false))
}

/// Whether a module or an app source of [`PAGE`]'s name answers instead of the device.
fn answered(file: &File) -> bool {
    let mut used = file.uses.iter().flat_map(|line| &line.names);
    used.any(|n| n.local() == PAGE)
        || file.modules.iter().any(|module| module.name == PAGE)
        || file.sources.iter().any(|source| source.name == PAGE)
}

/// The names of `outer` under `bound` ones.
fn visible<'a, V: Clone>(
    outer: &'a BTreeMap<String, V>,
    bound: Binds<'_>,
) -> Cow<'a, BTreeMap<String, V>> {
    let mut facts = Cow::Borrowed(outer);
    if bound.iter().any(|name| outer.contains_key(name)) {
        facts.to_mut().retain(|name, _| !bound.contains(name));
    }
    facts
}

/// The root component of a program whose components are `all`, unless another file declares it.
fn root<'a>(all: &[(&'a File, &'a Component)]) -> Option<&'a Component> {
    let &(file, first) = all.first()?;
    let app = file.names.vnext().and_then(|vnext| vnext.app.as_ref());
    match app {
        Some(app) => file.components.iter().find(|c| c.name == app.root),
        None => Some(first),
    }
}

/// The names that `exprs` read or call.
fn named<'a>(exprs: impl Iterator<Item = &'a Expr>, names: &mut Vec<&'a str>) {
    names.extend(exprs.flat_map(Expr::walk).filter_map(|expr| match expr {
        Expr::Ident(name, _) | Expr::Call(name, _, _) => Some(name.as_str()),
        _ => None,
    }));
}

/// The actions of `component` that something starts: its view, a value that it gives to another
/// component, a schedule, a tool, something `outside` of it, or an action that one of these starts, by a
/// call or by the continuation of a mutation that it sends.
fn started<'a>(component: &'a Component, outside: &[&'a str]) -> BTreeSet<&'a str> {
    fn run<'a>(body: &'a [Stmt], component: &'a Component, names: &mut Vec<&'a str>) {
        for stmt in body {
            match stmt {
                Stmt::Command { name, .. } => names.push(name),
                Stmt::Send { target, .. } => {
                    let sent = component.mutations.iter().filter(|m| m.name == *target);
                    let after = sent.flat_map(|mutation| mutation.continuations());
                    names.extend(after.map(|(action, _)| action.as_str()));
                }
                _ => {}
            }
            named(stmt.exprs(), names);
            for block in stmt.blocks() {
                run(block, component, names);
            }
        }
    }
    let mut names = outside.to_vec();
    named(
        Node::walk(&component.view).flat_map(Node::exprs),
        &mut names,
    );
    named(component.bindings().map(|b| &b.expr), &mut names);
    names.extend(component.tasks.iter().map(|task| task.timer.1.as_str()));
    let sequences = component.sequences.iter().filter_map(|s| s.ended.as_ref());
    names.extend(sequences.map(|(action, _)| action.as_str()));
    names.extend(component.tools.iter().map(|tool| tool.action.0.as_str()));
    let mut started = BTreeSet::new();
    while let Some(name) = names.pop() {
        for action in component.actions.iter().filter(|a| a.name == name) {
            if started.insert(action.name.as_str()) {
                run(&action.body, component, &mut names);
            }
        }
    }
    started
}

impl Platform<'_> {
    /// Whether an app that reads the page compares anything with a platform's name.
    fn compared(&self, files: &[&File]) -> bool {
        let components = || {
            let files = files.iter();
            files.flat_map(|file| file.components.iter().chain(&file.members))
        };
        let mut resources = components().flat_map(|c| &c.resources);
        if !resources.any(|resource| resource.source == PAGE) {
            return false;
        }
        let fragments = files.iter().filter_map(|file| file.names.vnext());
        let fragments = fragments.flat_map(|vnext| vnext.fragments.values());
        let views = components().map(|c| &c.view);
        let mut nodes = views
            .chain(fragments.map(|fragment| &fragment.body))
            .flat_map(|view| Node::walk(view));
        let mut bindings = components().flat_map(Component::bindings);
        let mut actions = components().flat_map(|c| &c.actions);
        nodes.any(|node| {
            let matches = match node {
                Node::MatchArms { arms, .. } => arms.iter().any(|arm| self.matched(&arm.pattern)),
                _ => false,
            };
            matches || node.exprs().any(|expr| self.compares(expr))
        }) || bindings.any(|binding| self.compares(&binding.expr))
            || actions.any(|action| self.compares_in(&action.body))
            || files
                .iter()
                .flat_map(|file| &file.fns)
                .any(|f| self.compares(&f.body))
    }

    fn compares(&self, expr: &Expr) -> bool {
        expr.walk().any(|expr| {
            let Expr::Binary(BinOp::Eq | BinOp::Ne, left, right, _) = expr else {
                return false;
            };
            [left, right]
                .iter()
                .any(|side| matches!(&***side, Expr::Str(name, _) if self.names(name)))
        })
    }

    fn compares_in(&self, body: &[Stmt]) -> bool {
        body.iter().any(|stmt| {
            let matches = match stmt {
                Stmt::MatchArms { arms, .. } => arms.iter().any(|arm| self.matched(&arm.pattern)),
                _ => false,
            };
            matches
                || stmt.exprs().any(|expr| self.compares(expr))
                || stmt.blocks().iter().any(|block| self.compares_in(block))
        })
    }

    fn matched(&self, pattern: &MatchPattern) -> bool {
        matches!(pattern, MatchPattern::StrLits(names) if names.iter().any(|name| self.names(name)))
    }

    /// Whether `platform` leaves out something of the program that `files` hold.
    fn select_files(&self, files: &mut [File], started: &[&str]) -> bool {
        let components: Vec<_> = (files.iter())
            .flat_map(|file| file.components.iter().map(move |c| (file, c)))
            .collect();
        let mut facts = self.facts(&components).into_iter();
        // A file can assert the component of another one, under its own name for it.
        let vnext = files.iter().filter_map(|file| file.names.vnext());
        let steps = vnext.flat_map(|vnext| &vnext.assert_scenarios);
        let steps = steps.flat_map(|scenario| &scenario.steps);
        let asserted: Vec<_> = steps
            .filter_map(|step| match step {
                AssertStep::Do { action, .. } => Some(action.clone()),
                AssertStep::Expect { .. } => None,
            })
            .collect();
        let started: Vec<_> = (started.iter().copied())
            .chain(asserted.iter().map(String::as_str))
            .collect();
        let mut changed = false;
        for component in files.iter_mut().flat_map(|file| &mut file.components) {
            let facts = facts.next().unwrap_or_default();
            changed |= !facts.is_empty() && self.select_component(component, &facts, &started);
        }
        changed
    }

    /// Leave out of `component` what the platform never shows or runs. An action that nothing
    /// starts in the whole component either stays.
    fn select_component(&self, component: &mut Component, facts: &Facts, outside: &[&str]) -> bool {
        let owned = |names: BTreeSet<&str>| -> BTreeSet<String> {
            names.into_iter().map(str::to_owned).collect()
        };
        let whole = owned(started(component, outside));
        let mut changed = false;
        let derives = component.derives.iter_mut();
        let provided = component.provides.iter_mut().chain(&mut component.exposes);
        for binding in derives.chain(provided) {
            changed |= self.choose(&mut binding.expr, facts, false);
        }
        changed |= self.select(&mut component.view, facts);
        for action in &mut component.actions {
            let mut facts = facts.clone();
            for param in &action.params {
                facts.remove(&param.name);
            }
            changed |= self.run(&mut action.body, &facts);
        }
        if changed {
            let left = owned(started(component, outside));
            let unused = |name: &String| whole.contains(name) && !left.contains(name);
            component.actions.retain(|action| !unused(&action.name));
            // A mutation that nothing sends any more would name a removed action.
            for mutation in &mut component.mutations {
                mutation.then.take_if(|(action, _)| unused(action));
                mutation.failed.take_if(|(action, _)| unused(action));
            }
        }
        changed
    }

    fn names(&self, name: &str) -> bool {
        self.known.contains(&name)
    }

    /// What each component of `file` knows. A component injects a fact if every component that
    /// provides the name provides that fact: then its place in the tree does not matter.
    fn facts(&self, all: &[(&File, &Component)]) -> Vec<Facts> {
        let mut injected = Facts::new();
        loop {
            let facts: Vec<_> = (all.iter())
                .map(|&component| self.known_to(component, all, &injected))
                .collect();
            let mut provided = BTreeMap::<&str, Option<Fact>>::new();
            for ((_, component), facts) in all.iter().zip(&facts) {
                for binding in component.provider_bindings() {
                    let fact = self.fact(&binding.expr, facts);
                    let all = provided.entry(&binding.name).or_insert(fact);
                    *all = all.filter(|all| Some(*all) == fact);
                }
            }
            let next = provided.into_iter();
            let next = next.filter_map(|(name, fact)| Some((name.to_owned(), fact?)));
            let next: Facts = next.collect();
            if next == injected {
                return facts;
            }
            injected = next;
        }
    }

    /// The names of `component`, one of `file`, that always hold a fact. A gate or a placeholder can
    /// replace the device's answer, and a default the provided one where no component of `all`
    /// provides it.
    ///
    /// A component that declares a name twice knows nothing, and the type check refuses it. So a name
    /// can gain a fact, or a runtime condition can become fully decided.
    fn known_to(
        &self,
        (file, component): (&File, &Component),
        all: &[(&File, &Component)],
        injected: &Facts,
    ) -> Facts {
        let injects = component.injects.iter().map(|param| &param.name);
        let resources = component.resources.iter().map(|r| &r.name);
        let mut names: Vec<_> = injects.chain(resources).collect();
        names.extend(component.derives.iter().map(|derive| &derive.name));
        names.sort_unstable();
        if names.windows(2).any(|pair| pair[0] == pair[1]) {
            return Facts::new();
        }
        let root = root(all);
        let settled = |name: &str| {
            file.prop_default(&component.name, name).is_none()
                || root.is_some_and(|root| root.provides.iter().any(|b| b.name == name))
        };
        let names = component.injects.iter().map(|param| &param.name);
        let mut facts: Facts = names
            .filter(|name| settled(name))
            .filter_map(|name| Some((name.clone(), *injected.get(name)?)))
            .collect();
        let pages = component.resources.iter();
        let pages = pages.filter(|r| r.source == PAGE && crate::inline::reads_device(r));
        facts.extend(pages.map(|r| (r.name.clone(), Fact::Page)));
        // A derive can read one that is written below it.
        loop {
            let mut changed = false;
            for derive in &component.derives {
                let fact = self
                    .fact(&derive.expr, &facts)
                    .or_else(|| self.settles(&derive.expr, &facts).map(Fact::Runtime));
                if let Some(fact) = fact {
                    changed |= facts.insert(derive.name.clone(), fact) != Some(fact);
                }
            }
            if !changed {
                return facts;
            }
        }
    }

    /// The fact that `expr` holds: a name, `page.platform`, a comparison of it by `==` or `!=` with
    /// the operands in either order, or decided conditions under `!`, `&&` and `||`.
    ///
    /// The right operand of `&&` and `||` counts only where it runs. An undecided left operand always
    /// runs and can trap, so it leaves the condition undecided.
    fn fact(&self, expr: &Expr, facts: &Facts) -> Option<Fact> {
        match expr {
            Expr::Ident(name, _) => facts
                .get(name)
                .copied()
                .filter(|f| !matches!(f, Fact::Runtime(_))),
            Expr::Call(name, args, span) => match self.helper(name, args, facts, *span)? {
                Expr::Bool(b, _) => Some(Fact::Is(b)),
                _ => None,
            },
            Expr::Member(page, field, _) if field == "platform" => {
                (self.fact(page, facts)? == Fact::Page).then_some(Fact::Platform)
            }
            Expr::Unary(UnOp::Not, of, _) => match self.fact(of, facts)? {
                Fact::Is(holds) => Some(Fact::Is(!holds)),
                _ => None,
            },
            Expr::Binary(op @ (BinOp::And | BinOp::Or), left, right, _) => {
                match self.fact(left, facts)? {
                    Fact::Is(holds) if holds == (*op == BinOp::Or) => Some(Fact::Is(holds)),
                    Fact::Is(_) => self.fact(right, facts),
                    _ => None,
                }
            }
            Expr::Binary(op @ (BinOp::Eq | BinOp::Ne), left, right, _) => {
                let ((Expr::Str(name, _), read) | (read, Expr::Str(name, _))) = (&**left, &**right)
                else {
                    return None;
                };
                let decided = self.names(name) && self.fact(read, facts)? == Fact::Platform;
                decided.then_some(Fact::Is((name == self.name) == (*op == BinOp::Eq)))
            }
            _ => None,
        }
    }

    /// Whether `cond` holds or not wherever it has a value. Unlike [`Self::fact`] it also reads an
    /// operand behind one that is undecided, so the condition itself must stay.
    fn settles(&self, cond: &Expr, facts: &Facts) -> Option<bool> {
        match cond {
            Expr::Ident(name, _) => match facts.get(name)? {
                Fact::Runtime(holds) | Fact::Is(holds) => Some(*holds),
                _ => None,
            },
            Expr::Unary(UnOp::Not, of, _) => self.settles(of, facts).map(|holds| !holds),
            Expr::Binary(op @ (BinOp::And | BinOp::Or), left, right, _) => {
                let sides = [self.settles(left, facts), self.settles(right, facts)];
                let decides = *op == BinOp::Or;
                if sides.contains(&Some(decides)) {
                    return Some(decides);
                }
                (sides == [Some(!decides); 2]).then_some(!decides)
            }
            _ => match self.fact(cond, facts)? {
                Fact::Is(holds) => Some(holds),
                _ => None,
            },
        }
    }

    /// The arm of a `match` on the platform that runs.
    fn arm<'a>(
        &self,
        subject: &Expr,
        mut patterns: impl Iterator<Item = &'a MatchPattern>,
        facts: &Facts,
    ) -> Option<usize> {
        if self.fact(subject, facts)? != Fact::Platform {
            return None;
        }
        patterns.position(|pattern| match pattern {
            MatchPattern::StrLits(names) => names.iter().any(|name| name == self.name),
            MatchPattern::Wildcard => true,
            MatchPattern::Variant { .. } => false,
        })
    }

    /// Replace each decided `if` and `match` of an action by the statements that run, and each
    /// decided `?:` by its value. An arm that never runs behind an undecided operand becomes empty.
    /// Whether there was one.
    fn run(&self, body: &mut Vec<Stmt>, facts: &Facts) -> bool {
        let mut facts = Cow::Borrowed(facts);
        let mut changed = false;
        let mut at = 0;
        while at < body.len() {
            let last = at + 1 == body.len();
            let arm = match &mut body[at] {
                Stmt::If {
                    cond,
                    then,
                    otherwise,
                    ..
                } => match self.fact(cond, &facts) {
                    Some(Fact::Is(holds)) => {
                        Some(std::mem::take(if holds { then } else { otherwise }))
                    }
                    _ => {
                        if let Some(holds) = self.settles(cond, &facts) {
                            let never = if holds { otherwise } else { then };
                            changed |= !never.is_empty();
                            never.clear();
                        }
                        None
                    }
                },
                Stmt::MatchArms { subject, arms, .. } => self
                    .arm(subject, arms.iter().map(|arm| &arm.pattern), &facts)
                    .map(|at| std::mem::take(&mut arms[at].body)),
                _ => None,
            };
            if let Some(arm) = arm {
                changed = true;
                let span = body[at].span();
                // Its locals end with it.
                if !last && arm.iter().any(|stmt| matches!(stmt, Stmt::Let { .. })) {
                    body[at] = Stmt::If {
                        cond: Expr::Bool(true, span),
                        then: arm,
                        otherwise: Vec::new(),
                        span,
                    };
                } else {
                    body.splice(at..=at, arm);
                    continue;
                }
            }
            for expr in body[at].exprs_mut() {
                changed |= self.choose(expr, &facts, false);
            }
            for (block, bound) in body[at].scoped_blocks_mut() {
                changed |= self.run(block, &visible(&facts, bound));
            }
            if let Stmt::Let { name, expr, .. } = &body[at] {
                let fact = self.fact(expr, &facts);
                if let Some(fact) = fact {
                    facts.to_mut().insert(name.clone(), fact);
                } else if facts.contains_key(name) {
                    facts.to_mut().remove(name);
                }
            }
            at += 1;
        }
        changed
    }

    /// Replace each decided `if` and `match` by its arm, and each decided `?:` of an attribute, an
    /// argument or a text by its value. An arm that never shows behind an undecided operand becomes
    /// empty. Whether there was one.
    fn select(&self, nodes: &mut Vec<Node>, facts: &Facts) -> bool {
        let mut changed = false;
        let mut at = 0;
        while at < nodes.len() {
            let arm = match &mut nodes[at] {
                Node::When {
                    cond,
                    then,
                    otherwise,
                    ..
                } => match self.fact(cond, facts) {
                    Some(Fact::Is(holds)) => {
                        Some(std::mem::take(if holds { then } else { otherwise }))
                    }
                    _ => {
                        if let Some(holds) = self.settles(cond, facts) {
                            let never = if holds { otherwise } else { then };
                            changed |= !never.is_empty();
                            never.clear();
                        }
                        None
                    }
                },
                Node::MatchArms { subject, arms, .. } => self
                    .arm(subject, arms.iter().map(|arm| &arm.pattern), facts)
                    .map(|at| std::mem::take(&mut arms[at].body)),
                _ => None,
            };
            if let Some(arm) = arm {
                nodes.splice(at..=at, arm);
                changed = true;
                continue;
            }
            let element = matches!(&nodes[at], Node::Element { .. });
            let (texts, attrs): (&mut [Expr], &mut [Attr]) = match &mut nodes[at] {
                Node::Element {
                    positional, attrs, ..
                } => (positional, attrs),
                Node::Use { args: attrs, .. }
                | Node::WithStyle { attrs, .. }
                | Node::Section { attrs, .. } => (&mut [], attrs),
                _ => (&mut [], &mut []),
            };
            for text in texts {
                changed |= self.choose(text, facts, false);
            }
            for attr in attrs {
                let styles = match &mut attr.value {
                    Expr::List(items, _) if attr.name == STYLE_LIST_ATTR => items,
                    value => std::slice::from_mut(value),
                };
                let styled = element && (attr.name == "class" || attr.name == STYLE_LIST_ATTR);
                for value in styles {
                    changed |= self.choose(value, facts, styled);
                }
            }
            for (list, bound) in nodes[at].scoped_child_lists_mut() {
                changed |= self.select(list, &visible(facts, bound));
            }
            at += 1;
        }
        changed
    }

    /// Replace each decided `?:` in `expr` by its value. Whether there was one. A value with `none`
    /// or `[]` keeps both alternatives, because the other one settles its type. For a style, `none`
    /// is a name.
    fn choose(&self, expr: &mut Expr, facts: &Facts, style: bool) -> bool {
        let mut changed = false;
        while let Expr::Ternary(cond, yes, no, span) = expr {
            let Some(Fact::Is(holds)) = self.fact(cond, facts) else {
                break;
            };
            let value = if holds { yes } else { no };
            if !style && untyped(value) {
                break;
            }
            *expr = std::mem::replace(&mut **value, Expr::None(*span));
            changed = true;
        }
        if !style {
            if let Expr::Call(name, args, span) = expr {
                if let Some(value) = self.helper(name, args, facts, *span) {
                    *expr = value;
                    return true;
                }
            }
        }
        for (operand, bound) in expr.scoped_operands_mut() {
            changed |= self.choose(operand, &visible(facts, bound), false);
        }
        changed
    }
}

/// Whether `value` holds `none` or `[]`, which take their type from the other alternative.
fn untyped(value: &Expr) -> bool {
    value.walk().any(|e| match e {
        Expr::None(_) => true,
        Expr::List(items, _) => items.is_empty(),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNOWN: [&str; 3] = ["ios", "android", "web"];
    const DEVICE: &str = "  resource page = exactPage() as shape Page\n";

    fn parse(body: &str) -> File {
        let source = format!("type Page = {{ platform: string }}\n\ncomponent App:\n{body}");
        crate::parse(&source).expect("parses")
    }

    /// The texts and the undecided `if`s of the app for `platform`.
    fn shown(file: &File, platform: &str) -> Option<String> {
        let selected = select_platform(file, platform, &KNOWN, &[])?;
        let view = &selected.components[0].view;
        let words = Node::walk(view).filter_map(|node| match node {
            Node::Element { positional, .. } => match positional.first() {
                Some(Expr::Str(text, _)) => Some(text.clone()),
                _ => None,
            },
            Node::When { .. } => Some("if".into()),
            _ => None,
        });
        Some(words.collect::<Vec<_>>().join(" "))
    }

    /// The calls of a body in order, with `if` for a condition that stays.
    fn calls(body: &[Stmt], words: &mut Vec<String>) {
        for stmt in body {
            match stmt {
                Stmt::Command { name, .. } => words.push(name.clone()),
                Stmt::Send { source, .. } => words.push(source.clone()),
                Stmt::If { .. } | Stmt::Match { .. } | Stmt::MatchArms { .. } => {
                    words.push("if".into());
                }
                _ => {}
            }
            for block in stmt.blocks() {
                calls(block, words);
            }
        }
    }

    /// Each action of the app for `platform` with its calls.
    fn actions(file: &File, platform: &str) -> Option<String> {
        let selected = select_platform(file, platform, &KNOWN, &[])?;
        let actions = selected.components[0].actions.iter().map(|action| {
            let mut words = vec![format!("{}:", action.name)];
            calls(&action.body, &mut words);
            words.join(" ")
        });
        Some(actions.collect::<Vec<_>>().join(", "))
    }

    #[test]
    fn an_action_keeps_the_statements_that_the_platform_runs() {
        for (body, ios, web) in [
            (
                "if page.platform == \"ios\":\n      badge()\n    end()",
                "badge end",
                "end",
            ),
            (
                "if page.platform != \"ios\":\n      other()\n    elif ready:\n      badge()\n    else:\n      clear()",
                "if badge clear",
                "other",
            ),
            (
                "if web:\n      other()\n    elif page.platform == \"android\":\n      robot()\n    else:\n      badge()",
                "badge",
                "other",
            ),
            (
                "if page.platform == \"ios\" && ready:\n      badge()",
                "if badge",
                "",
            ),
            // The first operand runs, so the condition stays, over nothing.
            (
                "if ready && page.platform == \"ios\":\n      badge()\n    else:\n      other()",
                "if badge other",
                "if other",
            ),
            (
                "if !(ready || !web):\n      other()\n    else:\n      badge()",
                "if badge",
                "if other badge",
            ),
            (
                "let ios = page.platform == \"ios\"\n    if ready:\n      if ios:\n        badge()\n    end()",
                "if badge end",
                "if end",
            ),
            (
                "match rows.at(0):\n      case some(page):\n        if page.platform == \"ios\":\n          badge()\n      case none:\n        if web:\n          other()",
                "if if badge",
                "if if badge other",
            ),
        ] {
            let file = parse(&format!(
                "{DEVICE}  state ready = true
  state rows: Page[] = []
  derive web = page.platform == \"web\"
  action go:
    {body}
  view:
    column:
      button \"Go\" press=go
      if page.platform == \"android\":
        text \"always left out\"
"
            ));
            for (platform, words) in [("ios", ios), ("web", web)] {
                let expected = format!("go: {words}");
                let go = actions(&file, platform);
                assert_eq!(go.as_deref(), Some(expected.trim_end()), "{platform}: {body}");
            }
        }
    }

    #[test]
    fn a_name_of_an_action_hides_the_page() {
        for (action, body) in [
            ("go(page: Page)", "if page.platform == \"web\":\n      a()"),
            (
                "go",
                "let page = Page(platform=\"ios\")\n    if page.platform == \"web\":\n      a()",
            ),
        ] {
            let file = parse(&format!(
                "{DEVICE}  action {action}:\n    {body}\n  view:\n    text \"a\"\n"
            ));
            assert_eq!(actions(&file, "web"), None, "{action}");
        }
    }

    #[test]
    fn the_locals_of_an_arm_end_with_it() {
        let file = parse(&format!(
            "{DEVICE}  state left = 5
  action go:
    if page.platform == \"web\":
      let left = 1
      a(left)
    b(left)
  action last:
    if page.platform == \"web\":
      let left = 1
      a(left)
  view:
    button \"Go\" press=go
"
        ));
        assert_eq!(
            actions(&file, "web").as_deref(),
            Some("go: if a b, last: a")
        );
        assert_eq!(actions(&file, "ios").as_deref(), Some("go: b, last:"));
    }

    #[test]
    fn a_match_on_the_platform_becomes_its_arm() {
        let source = "enum Host = \"ios\" | \"android\" | \"web\"
type Page = { platform: Host }

component App:
  resource page = exactPage() as shape Page
  action go:
    match page.platform:
      case \"ios\" | \"android\":
        phone()
      case _:
        other()
  view:
    column:
      match page.platform:
        case \"web\":
          text \"web\"
        case \"ios\" | \"android\":
          button \"Go\" press=go
";
        let file = crate::parse(source).expect("parses");
        assert_eq!(shown(&file, "ios").as_deref(), Some("Go"));
        assert_eq!(actions(&file, "ios").as_deref(), Some("go: phone"));
        assert_eq!(shown(&file, "web").as_deref(), Some("web"));
        // Only the other arm started it.
        assert_eq!(actions(&file, "web").as_deref(), Some(""));
    }

    #[test]
    fn an_action_that_only_a_left_out_arm_starts_goes_with_it() {
        let file = parse(&format!(
            "{DEVICE}  state due = 1
  mutation sent as shape string
    then after
    on failed(e):
      sorry()
  action review:
    due = due - 1
    if page.platform == \"ios\":
      show()
  action show:
    send sent = badge(due)
  action after:
    clear()
  action shown:
    show()
  action unused:
    idle()
  action timed:
    tick()
  task clock mount:
    every(1000, timed)
  view:
    column:
      button \"Review\" press=review
      if page.platform == \"ios\":
        button \"Show\" press=(ready ? shown : timed)
"
        ));
        let ios = "@failed:sent: sorry, review: show, show: badge, after: clear, shown: show, unused: idle, timed: tick";
        assert_eq!(actions(&file, "ios").as_deref(), Some(ios));
        let web = "review:, unused: idle, timed: tick";
        assert_eq!(actions(&file, "web").as_deref(), Some(web));
        // Nothing sends to the mutation, so it names none of the actions that went.
        let selected = select_platform(&file, "web", &KNOWN, &[]).unwrap();
        assert_eq!(
            selected.components[0].mutations[0].continuations().count(),
            0
        );
    }

    #[test]
    fn files_that_are_not_merged_share_the_facts_of_the_root() {
        let app = parse(&format!(
            "{DEVICE}  provide:\n    ios = page.platform == \"ios\"\n  view:\n    Review()\n"
        ));
        let review = crate::parse(
            "component Review:
  inject:
    ios: bool = false
  action go:
    if ios:
      badge()
  view:
    column:
      if ios:
        Count()
      button \"Go\" press=go

component Count:
  view:
    text \"1\"
",
        )
        .expect("parses");
        let words = |platform: &str| {
            let mut files = [app.clone(), review.clone()];
            if !compares_platform(&[&app, &review], platform, &KNOWN)
                || !select_platform_files(&mut files, platform, &KNOWN, &[])
            {
                return None;
            }
            let review = &files[1].components[0];
            let mut words = Vec::new();
            calls(&review.actions[0].body, &mut words);
            let uses = Node::walk(&review.view).filter(|node| matches!(node, Node::Use { .. }));
            Some((words.join(" "), uses.count()))
        };
        assert_eq!(words("ios"), Some(("badge".into(), 1)));
        assert_eq!(words("web"), Some((String::new(), 0)));
        assert_eq!(words("watch"), None);
        assert!(!compares_platform(&[&review], "web", &KNOWN));
        // A file that calls something else by the source's name is not selected.
        let alias = "use facts as exactPage from \"local/device\"\n\ncomponent Other:\n  view:\n    text \"\"\n";
        let alias = crate::parse(alias).expect("parses");
        assert!(!compares_platform(&[&app, &review, &alias], "web", &KNOWN));
    }

    #[test]
    fn an_action_that_starts_outside_the_program_stays() {
        let file = parse(&format!(
            "{DEVICE}  action heard:
    a()
  view:
    if page.platform == \"web\":
      button \"Hear\" press=heard
"
        ));
        assert_eq!(actions(&file, "ios").as_deref(), Some(""));
        let ios = select_platform(&file, "ios", &KNOWN, &["heard"]).unwrap();
        assert_eq!(ios.components[0].actions.len(), 1);
    }

    #[test]
    fn passing_the_page_is_not_a_platform_comparison() {
        for arg in ["page", "page.platform"] {
            let ty = if arg == "page" { "Page" } else { "string" };
            let source = format!(
                r#"type Page = {{ platform: string }}
fn tag(p: {ty}) -> bool = true
component App:
  resource page = exactPage() as shape Page
  view:
    column:
      if page.platform == "web":
        text "web"
      if tag({arg}):
        text "tag"
"#
            );
            assert_eq!(
                shown(&crate::parse(&source).unwrap(), "web").as_deref(),
                Some("web if tag")
            );
        }
    }

    #[test]
    fn without_import_scopes_each_file_sees_its_own_helpers() {
        let app = crate::parse_source(
            r#"type Page = { platform: string }
fn local(p: Page) -> bool = p.platform == "web"
component App:
  resource page = exactPage() as shape Page
  view:
    if local(page):
      text "web"
"#,
            4,
        )
        .unwrap();
        let library = crate::parse_source(
            r#"fn local(p: Page) -> bool = p.platform == "ios"
"#,
            6,
        )
        .unwrap();
        let mut files = [app, library];
        assert!(select_platform_files(&mut files, "web", &KNOWN, &[]));
        assert!(matches!(
            files[0].components[0].view.as_slice(),
            [Node::Element { .. }]
        ));
    }

    #[test]
    fn helper_names_belong_to_the_calling_file() {
        let library = crate::parse_source(
            r#"fn web(p: Page) -> bool = p.platform == "web"
fn onWeb(p: Page) -> bool = web(p)
"#,
            1,
        )
        .unwrap();
        let mut results = Vec::new();
        for name in ["isWeb", "onWeb"] {
            let app = crate::parse(&format!(
                r#"use onWeb as isWeb from "./helpers.contract"
type Page = {{ platform: string }}
component App:
  resource page = exactPage() as shape Page
  view:
    if {name}(page):
      text "web"
"#
            ))
            .unwrap();
            let mut files = [app, library.clone()];
            let mut scopes = [Scope::default(), Scope::default()];
            for (unit, local, unique) in [
                (0, "isWeb", "onWeb"),
                (1, "onWeb", "onWeb"),
                (1, "web", "web"),
            ] {
                scopes[unit]
                    .names
                    .insert((Kind::Call, local.into()), unique.into());
            }
            results.push(select_platform_scoped(
                &mut files,
                "web",
                &KNOWN,
                &[],
                &scopes,
            ));
        }
        assert_eq!(results, [true, false]);
    }

    #[test]
    fn page_arguments_alone_do_not_explain_a_platform_condition() {
        let file = crate::parse(
            r#"type Page = { platform: string, path: string }
fn isHome(p: Page) -> bool = p.path == "/"
fn home(q: Page) -> bool = isHome(q)
component App:
  resource page = exactPage() as shape Page
  view:
    column:
      if isHome(page):
        text "direct"
      if home(page):
        text "indirect"
"#,
        )
        .unwrap();
        assert_eq!(undecided_platform(&file, "web", &KNOWN), []);
    }

    #[test]
    fn helpers_share_device_facts_but_keep_runtime_arguments() {
        let source = r#"type Page = { platform: string }
fn web(p: Page) -> bool = p.platform == "web"
fn label(p: Page) -> string = web(p) ? "browser" : "native"
fn ignore(p: Page, n: number, flag: bool, busy: bool) -> bool = web(p)
component App:
  resource page = exactPage() as shape Page
  state busy = false
  derive native = busy && page.platform == "ios"
  action run:
    if web(page):
      show()
  view:
    column class=(web(page) ? Big : none):
      text label(page)
      if ignore(page, -1, !false, native):
        text "named"
      if ignore(page, -1, !false, busy):
        text "runtime"
"#;
        let file = crate::parse(source).unwrap();
        for (platform, words, action) in [
            ("web", "browser if named if runtime", "run: show"),
            ("ios", "native if named if runtime", "run:"),
        ] {
            assert_eq!(shown(&file, platform).as_deref(), Some(words));
            assert_eq!(actions(&file, platform).as_deref(), Some(action));
            let selected = select_platform(&file, platform, &KNOWN, &[]).unwrap();
            let open = undecided_platform(&selected, platform, &KNOWN);
            assert_eq!(open.len(), 2);
            assert!(open.iter().all(|u| u.reason.contains("`busy`")));
            let mut exprs = selected.components[0].view[0].exprs();
            assert!(!exprs.any(|e| matches!(e, Expr::Ternary(..))));
        }
        let gated = source.replace(
            "exactPage() as shape Page",
            "exactPage() when busy as shape Page else empty()",
        );
        assert_eq!(shown(&crate::parse(&gated).unwrap(), "web"), None);
    }

    #[test]
    fn an_if_on_the_platform_becomes_its_arm() {
        let file = parse(&format!(
            "{DEVICE}  view:
    column:
      if page.platform == \"web\":
        text \"web\"
      elif \"ios\" != page.platform:
        text \"other\"
      else:
        text \"ios\"
      text \"end\"
"
        ));
        for (platform, texts) in [
            ("web", "web end"),
            ("android", "other end"),
            ("ios", "ios end"),
        ] {
            assert_eq!(shown(&file, platform).as_deref(), Some(texts));
        }
        assert_eq!(shown(&file, "watch"), None);
    }

    #[test]
    fn a_page_predicate_reads_only_its_argument() {
        let file = crate::parse(
            r#"type Page = { platform: string }
fn onWeb(p: Page) -> bool = p.platform == "web"
component App:
  resource page = exactPage() as shape Page
  state rows: Page[] = [Page(platform="ios")]
  view:
    column:
      if onWeb(page):
        text "device"
      for page in rows key=page.platform:
        if onWeb(page):
          text "row"
"#,
        )
        .unwrap();
        assert_eq!(shown(&file, "web").as_deref(), Some("device if row"));
        assert_eq!(shown(&file, "ios").as_deref(), Some("if row"));
    }

    #[test]
    fn each_call_of_a_fragment_reads_the_page_of_its_own_place() {
        // The row's `page` is app data, under the span that the outer calls have too.
        let file = parse(&format!(
            "{DEVICE}  state rows: Page[] = [Page(platform=\"ios\")]
  fragment label():
    if page.platform == \"web\":
      text \"web\"
    else:
      text \"other\"
  view:
    column:
      label()
      for page in rows key=page.platform:
        label()
      label()
"
        ));
        assert_eq!(shown(&file, "web").as_deref(), Some("web if web other web"));
        assert_eq!(
            shown(&file, "ios").as_deref(),
            Some("other if web other other")
        );
    }

    #[test]
    fn a_condition_that_the_device_does_not_settle_keeps_both_arms() {
        for (declared, condition) in [
            ("  state page = Page(platform=\"ios\")\n", "page.platform == \"web\""),
            (
                "  state on = true\n  resource page = exactPage() when on as shape Page else empty()\n",
                "page.platform == \"web\"",
            ),
            ("  resource page = facts() as shape Page\n", "page.platform == \"web\""),
            (DEVICE, "page.platform == \"wbe\""),
            (DEVICE, "ready || page.platform == \"ios\""),
            (DEVICE, "ready && page.platform == \"web\""),
            (DEVICE, "page.platform == \"web\" && ready"),
            (DEVICE, "page.platform == \"ios\" || ready"),
            (DEVICE, "page.shell == \"web\""),
        ] {
            let file = parse(&format!(
                "{declared}  view:\n    column:\n      if {condition}:\n        text \"a\"\n"
            ));
            assert_eq!(shown(&file, "web"), None, "{declared}{condition}");
        }
    }

    #[test]
    fn a_compound_condition_is_decided_by_the_operands_that_run() {
        for (condition, web, ios) in [
            ("ios || page.platform == \"android\"", "no", "yes"),
            ("!(ios || page.platform == \"android\")", "yes", "no"),
            (
                "page.platform != \"ios\" && \"android\" != page.platform",
                "yes",
                "no",
            ),
            // The second operand runs on one of the two.
            ("ios && ready", "no", "if yes no"),
            ("!ios || ready", "yes", "if yes no"),
            ("ios && (ready || ios)", "no", "if yes"),
            // The first one runs and could trap, so the condition stays.
            ("ready && ios", "if no", "if yes no"),
            ("native", "if no", "if yes no"),
            ("!native", "if yes", "if yes no"),
            ("ready || !ios", "if yes", "if yes no"),
        ] {
            let file = parse(&format!(
                "{DEVICE}  state ready = true
  derive native = ready && ios
  derive ios = page.platform == \"ios\"
  view:
    column:
      if {condition}:
        text \"yes\"
      else:
        text \"no\"
      if page.platform == \"web\":
        text \"end\"
"
            ));
            let web = format!("{web} end");
            assert_eq!(shown(&file, "web"), Some(web), "{condition}");
            assert_eq!(shown(&file, "ios").as_deref(), Some(ios), "{condition}");
        }
    }

    #[test]
    fn a_value_that_compares_the_platform_becomes_its_alternative() {
        let file = parse(&format!(
            "{DEVICE}  state rows: Page[] = [Page(platform=\"ios\")]
  derive word = web ? \"web\" : \"other\"
  derive web = page.platform == \"web\"
  derive tip = word == \"\" ? none : web ? none : some(\"tip\")
  view:
    column gap=(web ? 4 : 8):
      text (page.platform == \"ios\" ? \"ios\" : \"not ios\")
      if !web:
        text \"native\"
      for page in rows key=page.platform:
        text (page.platform == \"web\" ? \"a\" : \"b\")
"
        ));
        assert_eq!(shown(&file, "web").as_deref(), Some("not ios"));
        assert_eq!(shown(&file, "ios").as_deref(), Some("ios native"));
        let web = select_platform(&file, "web", &KNOWN, &[]).unwrap();
        let app = &web.components[0];
        assert!(matches!(&app.derives[0].expr, Expr::Str(word, _) if word == "web"));
        let undecided = |file: &File| {
            let tip = file.components[0].derives[2].expr.walk();
            tip.filter(|e| matches!(e, Expr::Ternary(..))).count()
        };
        // Only the other alternative of `none` gives it a type.
        assert_eq!(undecided(&web), 2);
        let ios = select_platform(&file, "ios", &KNOWN, &[]).unwrap();
        assert_eq!(undecided(&ios), 1);
        let gap = app.view[0].exprs().next();
        assert!(matches!(gap, Some(Expr::Number(4.0, _))));
        // The row's `page` is app data.
        let row = Node::walk(&app.view).last().unwrap();
        assert!(matches!(row.exprs().next(), Some(Expr::Ternary(..))));
    }

    #[test]
    fn an_empty_value_is_taken_only_for_a_style() {
        for (view, undecided) in [
            ("column class=(web ? Big : none):\n      text \"a\"", 0),
            (
                "column class=((web ? [1] : []).length > 0 ? Big : none):\n      text \"a\"",
                2,
            ),
            ("column gap=(web ? 4 : none):\n      text \"a\"", 1),
            ("Chip(class=(web ? \"a\" : none))", 1),
        ] {
            let file = parse(&format!(
                "{DEVICE}  derive web = page.platform == \"web\"
  derive name = web ? \"web\" : \"other\"
  view:
    {view}

component Chip:
  props:
    class: option<string>
  view:
    text (class ?? \"b\")

style Big:
  font-size=20
"
            ));
            let ios = select_platform(&file, "ios", &KNOWN, &[]).unwrap();
            let values = ios.components[0].view[0].exprs().flat_map(Expr::walk);
            let open = values.filter(|e| matches!(e, Expr::Ternary(..)));
            assert_eq!(open.count(), undecided, "{view}");
        }
    }

    #[test]
    fn a_component_injects_what_every_provider_of_the_name_provides() {
        let words = |provided: &str, inject: &str, more: &str| {
            let file = parse(&format!(
                "{DEVICE}  provide:
    {provided}
  view:
    Outer()

component Outer:
  inject:
    {inject}
{more}  view:
    if {}:
      text \"web\"
    else:
      text \"other\"
",
                if inject.contains("bool") {
                    "web"
                } else if inject.contains("string") {
                    "platform == \"web\""
                } else {
                    "page.platform == \"web\""
                }
            ));
            let selected = select_platform(&file, "web", &KNOWN, &[])?;
            let nodes = Node::walk(&selected.components[1].view);
            let texts = nodes.filter_map(|node| match node.exprs().next() {
                Some(Expr::Str(text, _)) => Some(text.clone()),
                _ => None,
            });
            Some(texts.collect::<Vec<_>>().join(" "))
        };
        let web = Some("web".to_owned());
        assert_eq!(words("page", "page: Page", ""), web);
        assert_eq!(
            words("platform = page.platform", "platform: string", ""),
            web
        );
        assert_eq!(
            words("web = page.platform == \"web\"", "web: bool", ""),
            web
        );
        // The root provides the name, so the default is for a preview only.
        assert_eq!(
            words("page", "page: Page = Page(platform=\"ios\")", ""),
            web
        );
        // Another provider can be the nearest one.
        let other = "  provide:\n    page = Page(platform=\"ios\")\n";
        assert_eq!(words("page", "page: Page", other), None);
        assert_eq!(
            words("page = Page(platform=\"ios\")", "page: Page", ""),
            None
        );
    }

    #[test]
    fn a_name_that_is_declared_twice_holds_nothing() {
        let file = parse(&format!(
            "{DEVICE}  inject:
    x: bool
    t: bool
  derive t = !x
  derive x = page.platform == \"web\"
  derive x = t
  provide:
    x = x
    t = t
  view:
    column:
      if x:
        text \"a\"
"
        ));
        assert_eq!(shown(&file, "web"), None);
    }

    #[test]
    fn a_module_that_answers_as_exact_page_is_not_the_device() {
        let mut file = parse(&format!(
            "{DEVICE}  view:\n    column:\n      if page.platform == \"web\":\n        text \"a\"\n"
        ));
        assert_eq!(shown(&file, "web").as_deref(), Some("a"));
        let source = "source exactPage() -> Page:\n  get \"/page\"\n";
        file.sources = crate::parse(source).expect("parses").sources;
        assert_eq!(file.sources.len(), 1);
        assert_eq!(shown(&file, "web"), None);
    }
}
