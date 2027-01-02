//! `lower-stale-answer`: a resource that is asked again with other arguments reads its last
//! answer until the new one arrives, and for good if the new request fails. Shown, that is a
//! page a moment behind. Written, sent, edited or asked with, it is one record's data under
//! another's name.
//!
//! Only those uses are named, one for each resource, and only of a declared `source`, which
//! can be slow or fail. A `when` that turns false drops the answer (LLP 1161.002 D2), so a
//! sign-in token, which is empty in between, is no such argument. A test around the read keeps
//! it quiet: `current(x)`, `x is Ok`, `match x`, `pending(x)` with `failed(x)`, or a comparison
//! of the answer with another value, wherever it is declared.

use super::{clock::visit_statements, launch::authored};
use crate::repeats::{Once, Repeats};
use crate::LowerError;
use contract_syntax::inline::routes::collect_expr_idents;
use contract_syntax::{
    Action, Attr, BinOp, Component, Expr, File, Node, OutcomeSubject, ResourceDecl, Span, Stmt,
    Task,
};
use contract_types::Checked;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

type Names = BTreeSet<String>;

/// The tests of the answer around a read. `!pending(x)` and `!failed(x)` make `current(x)`.
type Tests = u8;
const PENDING: Tests = 1;
const FAILED: Tests = 2;
const CURRENT: Tests = PENDING | FAILED;

/// Calls that say something about their argument and pass nothing on.
const DECIDES: [&str; 5] = ["current", "pending", "failed", "failure", "includes"];

/// An untested read of the answer, what to say of the derive or local it goes through, and
/// whether it is one of the rows that the view draws.
type Read = (Span, String, bool);

#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Value {
    names: Names,
    tests: Tests,
    read: Option<Read>,
    /// The action that a component's prop holds.
    action: Option<String>,
}

/// Locals, and without a name the conditions around the code.
type Local = (String, Value);
type Scope = Vec<Local>;
/// An action, the scope that starts it and the task that does.
type Site<'a> = (String, Scope, Option<&'a Task>);
/// The worst use comes first: written, edited, asked with.
type Found = Vec<(u8, Span, String)>;

struct Answer<'a> {
    root: &'a Component,
    file: &'a File,
    derives: &'a BTreeMap<&'a str, &'a Expr>,
    of: &'a ResourceDecl,
    /// What the arguments read that a person changes.
    turns: Names,
    read: RefCell<BTreeMap<(&'a str, Tests), Option<Read>>>,
}

pub(super) fn check(checked: &Checked<'_>, repeats: &Repeats, out: &mut Vec<LowerError>) {
    let (file, root) = (checked.file, &checked.expanded.root);
    let declared = |r: &&ResourceDecl| file.sources.iter().any(|s| s.name == r.source);
    let resources = root.resources.iter().filter(declared);
    let tasks = || root.tasks.iter().chain(&checked.expanded.framed_tasks);
    let derives = root.derives.iter().map(|d| (d.name.as_str(), &d.expr));
    let derives = derives.collect();
    let picked = picked(root, file, repeats);
    let mut said = BTreeSet::new();
    // A list's requests and a page sequence start again for new arguments.
    for of in resources.filter(|r| r.each.is_none() && r.pages.is_none()) {
        let mut answer = Answer {
            root,
            file,
            derives: &derives,
            of,
            turns: Names::new(),
            read: RefCell::default(),
        };
        let args = &of.args[..of.identity.unwrap_or(of.args.len())];
        answer.turns = args.iter().flat_map(|a| answer.names(a, &[])).collect();
        answer.turns.retain(|name| picked.contains(name));
        let argument = args
            .iter()
            .flat_map(idents)
            .find(|n| match derives.get(&**n) {
                Some(derive) => answer.turned(std::slice::from_ref(derive), &[]),
                None => answer.turns.contains(n),
            });
        let Some(argument) = argument else { continue };
        let mut found = (Vec::new(), Found::new());
        answer.view(
            &root.view,
            &mut Vec::new(),
            &mut Once::new(repeats),
            &mut found,
        );
        let (mut sites, mut found) = found;
        sites.extend(tasks().filter_map(|t| answer.task(t)));
        for site in &sites {
            answer.action(site, &mut found);
        }
        for r in root.resources.iter().filter(declared) {
            answer.request(r, &mut found);
        }
        let worst = found.into_iter().min_by_key(|(rank, ..)| *rank);
        let Some((_, span, harm)) = worst.filter(|_| said.insert(of.span)) else {
            continue;
        };
        let (argument, name) = (authored(&argument), authored(&of.name));
        out.push(LowerError {
            id: "lower-stale-answer",
            message: format!(
                "when `{argument}` changes, `{name}` still reads the answer for the earlier `{argument}` until the new one arrives, and for good if that request fails. {harm}"
            ),
            span,
        });
    }
}

/// What a person changes from one value to the next: the route, and each state that a handler
/// assigns more than a constant.
fn picked(root: &Component, file: &File, repeats: &Repeats) -> Names {
    let mut picked: Names = file.routes.iter().map(|r| r.slot.clone()).collect();
    let handlers = repeats.walk(&root.view).flat_map(Node::exprs);
    let handlers: BTreeSet<_> = handlers.filter_map(called).collect();
    let by_hand = |a: &&Action| handlers.contains(a.name.as_str());
    for action in root.actions.iter().filter(by_hand) {
        let varies = |e: &Expr| e.walk().any(|e| matches!(e, Expr::Ident(..)));
        let mut assign = |s: &Stmt, _: &[(String, ())]| match s {
            Stmt::Assign { target, expr, .. } if varies(expr) => {
                picked.insert(target.clone());
            }
            _ => {}
        };
        visit_statements(&action.body, &mut Vec::new(), &|_, _| (), &mut assign);
    }
    picked
}

/// The action a handler names.
fn called(handler: &Expr) -> Option<&str> {
    match handler {
        Expr::Ident(name, _) | Expr::Call(name, ..) => Some(name),
        _ => None,
    }
}

fn attr<'a>(attrs: &'a [Attr], name: &str) -> Option<&'a Expr> {
    attrs.iter().find(|a| a.name == name).map(|a| &a.value)
}

fn local<'s>(scope: &'s [Local], name: &str) -> Option<&'s Value> {
    scope.iter().rfind(|(n, _)| n == name).map(|(_, v)| v)
}

/// The scope under a condition with these tests.
fn under(scope: &[Local], tests: Tests) -> Scope {
    let value = Value {
        tests,
        ..Value::default()
    };
    [scope, &[(String::new(), value)]].concat()
}

fn around(scope: &[Local]) -> Tests {
    let conditions = scope.iter().filter(|(name, _)| name.is_empty());
    conditions.fold(0, |all, (_, v)| all | v.tests)
}

fn idents(e: &Expr) -> Names {
    let mut idents = Names::new();
    collect_expr_idents(e, &mut Names::new(), &mut idents);
    idents
}

impl<'a> Answer<'a> {
    /// `e` and each derive it reads, once.
    fn reach<'e>(&'e self, e: &'e Expr) -> Vec<&'e Expr> {
        let (mut reach, mut at) = (vec![e], 0);
        while let Some(e) = reach.get(at).copied() {
            at += 1;
            for derive in idents(e).iter().filter_map(|n| self.derives.get(&**n)) {
                if !reach.iter().any(|e| std::ptr::eq(*e, *derive)) {
                    reach.push(derive);
                }
            }
        }
        reach
    }

    /// What `e` reads through derives and locals: states, resources and names bound inside.
    /// A drawn row says nothing about its list.
    fn names(&self, e: &Expr, scope: &[Local]) -> Names {
        let read = self.reach(e).into_iter().flat_map(idents);
        read.flat_map(|name| match local(scope, &name) {
            Some(value) => value.names.clone(),
            None if self.derives.contains_key(&*name) => Names::new(),
            None => Names::from([name]),
        })
        .collect()
    }

    fn is(&self, e: &Expr) -> bool {
        matches!(e, Expr::Ident(name, _) if *name == self.of.name)
    }

    /// Every test of the answer in `e`, through derives and locals.
    fn tests(&self, e: &Expr, scope: &[Local]) -> Tests {
        let test = |within: &Expr, e: &Expr| match e {
            Expr::Ident(name, _) => local(scope, name).map_or(0, |v| v.tests),
            Expr::Call(name, args, _) if args.first().is_some_and(|a| self.is(a)) => {
                match name.as_str() {
                    "current" => CURRENT,
                    "pending" => PENDING,
                    "failed" | "failure" => FAILED,
                    _ => 0,
                }
            }
            Expr::EnumMatch {
                outcome: Some(o), ..
            } if o.name == self.of.name => CURRENT,
            Expr::Binary(BinOp::Eq | BinOp::Ne, a, b, _) => {
                let (a, b) = (self.names(a, scope), self.names(b, scope));
                let compared =
                    !a.is_empty() && !b.is_empty() && a.union(&b).any(|n| *n != self.of.name);
                // `rows.find(r => r.id == id)` compares a name that the answer binds.
                let tested = compared && self.names(within, scope).contains(&self.of.name);
                CURRENT * Tests::from(tested)
            }
            _ => 0,
        };
        let mut tests = 0;
        for within in self.reach(e) {
            tests = within.walk().fold(tests, |all, e| all | test(within, e));
        }
        tests
    }

    /// An untested read whose data `e` passes on. One that only decides, as in a comparison,
    /// passes nothing on.
    fn read(&self, e: &Expr, scope: &[Local]) -> Option<Read> {
        let tests = around(scope);
        if tests == CURRENT {
            return None;
        }
        match e {
            Expr::Ident(name, span) => {
                let via = format!(" (through `{}`)", authored(name));
                let through = |(_, _, row)| (*span, via, row);
                if let Some(value) = local(scope, name) {
                    return value.read.clone().map(through);
                }
                if self.is(e) {
                    return Some((*span, String::new(), false));
                }
                let (&name, derive) = self.derives.get_key_value(name.as_str())?;
                if let Some(known) = self.read.borrow().get(&(name, tests)) {
                    return known.clone().map(through);
                }
                self.read.borrow_mut().insert((name, tests), None);
                let read = self.read(derive, &under(&[], tests));
                self.read.borrow_mut().insert((name, tests), read.clone());
                read.map(through)
            }
            Expr::Member(_, field, _) if field == "length" => None,
            Expr::Binary(op, ..) if !matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul) => None,
            Expr::Ternary(cond, a, b, _) => {
                let within = under(scope, self.tests(cond, scope));
                self.read(a, &within).or_else(|| self.read(b, &within))
            }
            Expr::Match { .. } | Expr::EnumMatch { .. } => {
                let (subject, _) = e.scoped_operands().next()?;
                let value = self.value(subject, scope);
                let within = under(scope, value.tests | self.tests(e, scope) & CURRENT);
                e.scoped_operands().skip(1).find_map(|(arm, binds)| {
                    let mut within = within.clone();
                    within.extend(binds.iter().map(|n| (n.to_owned(), value.clone())));
                    self.read(arm, &within)
                })
            }
            Expr::Call(name, ..) if DECIDES.contains(&&**name) => None,
            _ => e.operands().find_map(|e| self.read(e, scope)),
        }
    }

    fn value(&self, e: &Expr, scope: &[Local]) -> Value {
        Value {
            names: self.names(e, scope),
            tests: self.tests(e, scope),
            read: self.read(e, scope),
            action: called(e).map(|name| self.started(name, scope)),
        }
    }

    /// The subject of a `match` with arms, which tests the answer when it is the answer's.
    fn matched(&self, e: &Expr, of: &Option<Box<OutcomeSubject>>, scope: &[Local]) -> Value {
        let mut value = self.value(e, scope);
        let of = of.as_ref().is_some_and(|o| o.name == self.of.name);
        value.tests |= CURRENT * Tests::from(of);
        value
    }

    /// The action that a handler's `name` starts, also through a prop.
    fn started(&self, name: &str, scope: &[Local]) -> String {
        let prop = local(scope, name).and_then(|v| v.action.clone());
        prop.unwrap_or_else(|| name.to_owned())
    }

    /// Whether what `values` read changes with the question, and not only with its answer.
    fn turned(&self, values: &[Expr], scope: &[Local]) -> bool {
        (values.iter()).any(|v| !self.names(v, scope).is_disjoint(&self.turns))
    }

    fn body(&self, action: &str, scope: &Scope, visit: &mut impl FnMut(&Stmt, &[Local])) {
        let of = |s: &Stmt, scope: &[Local]| match s {
            Stmt::Let { expr, .. }
            | Stmt::If { cond: expr, .. }
            | Stmt::Match { subject: expr, .. } => self.value(expr, scope),
            Stmt::MatchArms {
                subject, outcome, ..
            } => self.matched(subject, outcome, scope),
            _ => Value::default(),
        };
        for action in self.root.actions.iter().filter(|a| a.name == action) {
            let params = action.params.iter();
            let mut scope = scope.clone();
            scope.extend(params.map(|p| (p.name.clone(), Value::default())));
            visit_statements(&action.body, &mut scope, &of, visit);
        }
    }

    fn current(&self) -> String {
        format!("current({})", authored(&self.of.name))
    }

    /// Another request that is asked with the answer.
    fn request(&self, r: &ResourceDecl, found: &mut Found) {
        let tests = r.gate.as_ref().map_or(0, |g| self.tests(g, &[]));
        let scope = under(&[], tests);
        let read = r.args.iter().find_map(|a| self.read(a, &scope));
        let Some(read) = read.filter(|_| r.name != self.of.name) else {
            return;
        };
        let (name, current, via) = (authored(&r.name), self.current(), read.1);
        let harm = format!(
            "`{name}` is then asked with the earlier answer{via}: add `{current}` to its `when`"
        );
        found.push((2, read.0, harm));
    }

    /// The editable fields that show the answer, and what starts each action.
    fn view(
        &self,
        nodes: &[Node],
        scope: &mut Scope,
        once: &mut Once<(Tests, Scope)>,
        out: &mut (Vec<Site<'a>>, Found),
    ) {
        // Of a condition, only its tests count.
        let named = || scope.iter().filter(|(name, _)| !name.is_empty());
        if !once.first(nodes, || (around(scope), named().cloned().collect())) {
            return;
        }
        for node in nodes {
            let depth = scope.len();
            let mut value = match node {
                Node::When { cond: e, .. }
                | Node::Match { subject: e, .. }
                | Node::Each { list: e, .. }
                | Node::Let { value: e, .. } => self.value(e, scope),
                Node::MatchArms {
                    subject, outcome, ..
                } => self.matched(subject, outcome, scope),
                _ => Value::default(),
            };
            match node {
                Node::Element { tag, attrs, .. } => {
                    let shut = ["disabled", "readonly", "inert"].map(|name| attr(attrs, name));
                    let shut = shut.into_iter().flatten();
                    value.tests = shut.fold(0, |all, e| all | self.tests(e, scope));
                    let within = under(scope, value.tests);
                    self.field(tag, attrs, &within, &mut out.1);
                    let started = attrs.iter().filter_map(|a| called(&a.value));
                    let started = started.map(|name| self.started(name, scope));
                    let tests = under(&[], around(&within));
                    let sites = started.map(|action| (action, tests.clone(), None));
                    out.0.extend(sites);
                }
                // A component that lowering keeps whole holds its own view.
                Node::Use { name, args, .. } => {
                    let used = self.file.components.iter().filter(|c| c.name == *name);
                    for component in used {
                        let mut inner = under(&[], around(scope));
                        for a in args {
                            inner.push((a.name.clone(), self.value(&a.value, scope)));
                        }
                        for d in &component.derives {
                            inner.push((d.name.clone(), self.value(&d.expr, &inner)));
                        }
                        self.view(&component.view, &mut inner, once, out);
                    }
                }
                Node::Each { .. } => {
                    value.names.clear();
                    value.read = value.read.map(|(span, via, _)| (span, via, true));
                }
                _ => {}
            }
            for (list, binds) in node.scoped_child_lists() {
                scope.push((String::new(), value.clone()));
                scope.extend(binds.iter().map(|n| (n.to_owned(), value.clone())));
                self.view(list, scope, once, out);
                scope.truncate(depth);
            }
        }
    }

    fn field(&self, tag: &str, attrs: &[Attr], scope: &Scope, found: &mut Found) {
        let edit = attr(attrs, "input").or(attr(attrs, "change"));
        let edit = edit
            .and_then(called)
            .filter(|_| tag == "textarea" || tag == "input" && attr(attrs, "type").is_none());
        let read = attr(attrs, "value").and_then(|v| self.read(v, scope));
        let (Some(edit), Some(read)) = (edit, read) else {
            return;
        };
        // A row's field edits that row, unless its action also reads what the question was.
        let mut asks = !read.2;
        self.body(&self.started(edit, scope), &Vec::new(), &mut |s, scope| {
            if let Stmt::Assign { expr, .. } = s {
                asks |= self.turned(std::slice::from_ref(expr), scope);
            }
        });
        if asks {
            let (current, via) = (self.current(), read.1);
            let harm = format!("This field then offers the earlier answer{via} for editing: make it `readonly` while `{current}` is false");
            found.push((1, read.0, harm));
        }
    }

    /// What `task` starts. A key that reads the answer runs it again for the new one.
    fn task(&self, task: &'a Task) -> Option<Site<'a>> {
        let again = |key: &Expr| self.names(key, &[]).contains(&self.of.name);
        if task.gate.is_none() && task.key.as_ref().is_some_and(again) {
            return None;
        }
        let tests = task.gate.iter().chain(&task.key);
        let tests = tests.fold(0, |all, e| all | self.tests(e, &[]));
        Some((task.timer.1.clone(), under(&[], tests), Some(task)))
    }

    /// What an action writes or sends. A press sends what is on the screen, so only what goes
    /// out beside the new question is wrong. A task acts on whatever is there.
    fn action(&self, (name, scope, task): &Site<'a>, found: &mut Found) {
        self.body(name, scope, &mut |s, scope| {
            let (values, verb): (&[Expr], _) = match s {
                Stmt::Send { args, .. } if self.turned(args, scope) => (args, "sends"),
                Stmt::Assign { expr, .. } if task.is_some() => {
                    (std::slice::from_ref(expr), "writes")
                }
                _ => return,
            };
            let Some(read) = values.iter().find_map(|v| self.read(v, scope)) else {
                return;
            };
            let (action, current, via) = (authored(name), self.current(), read.1);
            let task = task.map(|t| authored(&t.name));
            let remedy = match task {
                Some(task) => format!("add `{current}` to the `when` of `task {task}`"),
                None => format!("put this under `if {current}:`"),
            };
            let harm = format!("`{action}` then {verb} the earlier answer{via}: {remedy}");
            found.push((0, read.0, harm));
        });
    }
}
