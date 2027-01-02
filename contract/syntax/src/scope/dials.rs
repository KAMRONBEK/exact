//! `dial("hue")` and `setDial("hue", value)` (LLP 1172.020 E3) as ordinary
//! state. The root gets a slot `#dial.hue`, a derive that every read goes
//! through, and an action that writes the slot. A child component injects what
//! it uses, and a `fn` that reads a dial takes it as a parameter.

use super::{walk, Rewriter, Scope};
use crate::ast::*;
use crate::inline::calls::shown;
use crate::parser::SyntaxError;
use crate::Span;
use std::collections::{BTreeMap, BTreeSet};

/// The refusal of a name that is no run-time dial, or of a place that cannot
/// follow one.
const RUNTIME: &str = "forma-dial-runtime";

/// A dial that an action can change while the app runs.
#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeDial {
    /// Its name.
    pub name: String,
    /// The design's default.
    pub initial: f64,
    /// The least value.
    pub low: f64,
    /// The greatest value, which is on a step.
    pub high: f64,
    /// The distance between two values.
    pub step: f64,
    /// The app keeps the value and opens with it.
    pub persist: bool,
    /// The dial's name in the design.
    pub span: Span,
}

/// What the app's design and the program say of the two words.
#[derive(Debug, Default)]
pub struct Dials {
    /// The run-time dials, in the design's order.
    pub runtime: Vec<RuntimeDial>,
    /// The dials that fold at build.
    pub fixed: Vec<String>,
    /// The design has errors of its own: a name it lacks is taken as a dial,
    /// so that the design's refusals are the ones reported.
    pub unreadable: bool,
    /// For each file, by the loader's index, the `fn` or shape that
    /// `dial(…)` calls there, by its name in the program.
    pub own: Vec<Option<String>>,
    /// Whether the program has a `fn` or shape named `dial`.
    pub declared: bool,
    /// Whether it has one named `setDial`.
    pub set_declared: bool,
}

/// The start of the name of each dial's slot.
pub const DIAL_SLOT: &str = "#dial.";

/// The root's slot of dial `name`.
pub fn dial_slot(name: &str) -> String {
    format!("{DIAL_SLOT}{name}")
}

/// The state `name` in a message: a dial's slot is shown as an author reads it.
pub fn shown_state(name: &str) -> String {
    let dial = name.strip_prefix(DIAL_SLOT);
    dial.map_or_else(|| name.to_owned(), dial_read)
}

/// The root's derive of dial `name`, spelled as an author reads it.
pub fn dial_read(name: &str) -> String {
    format!("dial(\"{name}\")")
}

/// The dial whose [`dial_read`] `derive` is.
pub fn dial_name(derive: &str) -> Option<&str> {
    derive.strip_prefix("dial(\"")?.strip_suffix("\")")
}

/// Whether `name` is one that a dial declares: its slot, derive or action.
pub fn dial_word(name: &str) -> bool {
    name.starts_with(DIAL_SLOT) || name.starts_with("dial(\"") || name.starts_with("setDial(\"")
}

fn dial_write(name: &str) -> String {
    format!("setDial(\"{name}\")")
}

/// Where a rewrite stands, which decides what a read becomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Place {
    /// A value that the build fixes.
    #[default]
    Fixed,
    /// A `fn`, which has a parameter for each dial it reads.
    Function,
    /// The root's state initializers, which cannot read a derive.
    Initial,
    /// A route's options, a preview, or the root itself.
    Root,
    /// A child component.
    Child,
}

/// The dials a component reads and writes.
#[derive(Debug, Default)]
struct Uses {
    read: BTreeSet<usize>,
    write: BTreeSet<usize>,
}

pub(super) struct Words {
    dials: Dials,
    place: Place,
    component: String,
    uses: BTreeMap<String, Uses>,
    /// The dials each `fn` reads, itself or through another.
    functions: BTreeMap<String, BTreeSet<usize>>,
    /// How many parameters the author gave each of those.
    parameters: BTreeMap<String, usize>,
    initial: bool,
    refused: Vec<SyntaxError>,
}

impl Words {
    pub(super) fn at(&mut self, place: Place) {
        self.place = place;
    }

    pub(super) fn enter(&mut self, component: &str, root: bool) {
        self.place = if root { Place::Root } else { Place::Child };
        self.component = component.to_owned();
    }

    /// The initializers of the component entered are next, or are done.
    pub(super) fn states(&mut self, begin: bool) {
        self.place = match (self.place, begin) {
            (Place::Root, true) => Place::Initial,
            (Place::Initial, false) => Place::Root,
            (place, _) => place,
        };
    }

    fn refuse(&mut self, id: &'static str, message: String, span: Span) {
        self.refused.push(SyntaxError { id, message, span });
    }

    /// Whether a call of `name` at `span` is one the author wrote as `dial(…)`
    /// for a `fn` or shape of the program.
    fn own(&self, name: &str, span: Span) -> bool {
        let own = self.dials.own.get(span.source_id as usize);
        own.is_some_and(|own| own.as_deref() == Some(name))
    }

    /// The dial `name`, or its refusal.
    fn find(&mut self, name: &str, span: Span) -> Option<usize> {
        if let Some(i) = self.dials.runtime.iter().position(|d| d.name == name) {
            return Some(i);
        }
        if self.dials.unreadable {
            self.dials.runtime.push(RuntimeDial {
                name: name.to_owned(),
                initial: 0.,
                low: 0.,
                high: 1.,
                step: 1.,
                persist: false,
                span,
            });
            return Some(self.dials.runtime.len() - 1);
        }
        let message = if self.dials.fixed.iter().any(|d| d == name) {
            format!("`{name}` is fixed at build. Add `runtime` to its line to change it while the app runs")
        } else {
            let names: Vec<_> = self
                .dials
                .runtime
                .iter()
                .map(|d| format!("`{}`", d.name))
                .collect();
            let has = match names.as_slice() {
                [] => "no run-time dial".into(),
                [one] => one.clone(),
                [most @ .., last] => format!("{} and {last}", most.join(", ")),
            };
            format!("`{name}` is not a run-time dial of the design. It has {has}")
        };
        self.refuse(RUNTIME, message, span);
        None
    }

    /// Dial `i` as the place reads it.
    fn value(&mut self, i: usize, span: Span) -> Expr {
        let dial = &self.dials.runtime[i];
        let name = dial_read(&dial.name);
        match self.place {
            Place::Fixed => {
                let message = format!("`{name}` changes while the app runs, and this value is fixed at build. Read it in a component and pass it on");
                self.refuse(RUNTIME, message, span);
            }
            Place::Initial => {
                self.initial = true;
                return dial.rounded(Expr::Ident(dial_slot(&dial.name), span), span);
            }
            Place::Child => {
                let uses = self.uses.entry(self.component.clone()).or_default();
                uses.read.insert(i);
            }
            Place::Function | Place::Root => {}
        }
        Expr::Ident(name, span)
    }

    /// Replace a call of the word `dial`; whether `e` was one. `handler` says
    /// that the component has an action, prop or inject of the name.
    pub(super) fn read(&mut self, e: &mut Expr, handler: bool) -> bool {
        let Expr::Call(name, args, span) = e else {
            return false;
        };
        let span = *span;
        let handler = handler && name == "dial";
        let own = handler || self.own(name, span);
        if name != "dial" && !own || self.dials.runtime.is_empty() && (own || self.dials.declared) {
            return false;
        }
        if own {
            let (what, place) = if handler {
                let owner = format!("`{}`", self.component);
                (format!("an action, prop or inject of {owner}"), owner)
            } else {
                ("a `fn` or shape of the app".into(), "the app".into())
            };
            let message = format!("`dial()` names both the value of a run-time dial and {what}. Rename the one in {place}");
            self.refuse("syntax-call-ambiguous", message, span);
            return true;
        }
        let found = match args.as_slice() {
            [Expr::Str(name, _)] => {
                let name = name.clone();
                self.find(&name, span)
            }
            _ => {
                self.refuse("type-dial", "`dial` takes the name of a run-time dial of the design, in quotes: `dial(\"hue\")`".into(), span);
                None
            }
        };
        *e = match found {
            Some(i) => self.value(i, span),
            None => Expr::Number(0., span),
        };
        true
    }

    /// Refuse `setDial(…)`, which no action of the component is, where a value
    /// belongs; whether it was refused.
    pub(super) fn written_as_value(&mut self, e: &Expr) -> bool {
        if self.dials.set_declared {
            return false;
        }
        let message = "`setDial` is a statement. Write it in an action of this component, and name that action here";
        self.refuse("type-dial", message.into(), e.span());
        true
    }

    /// The hidden arguments of a call of `fn` `name`.
    pub(super) fn arguments(&mut self, name: &str, args: &mut Vec<Expr>, span: Span) {
        let Some(dials) = self.functions.get(name).cloned() else {
            return;
        };
        let (takes, given) = (self.parameters[name], args.len());
        if takes != given {
            let name = shown(name);
            let message = format!("`{name}` takes {takes} argument(s), given {given}");
            return self.refuse("type-arity", message, span);
        }
        args.extend(dials.into_iter().map(|i| self.value(i, span)));
    }

    /// Rewrite a statement `setDial(…)` as a call of the root's action.
    /// `declared` says that the component has an action, prop or inject of
    /// the name.
    pub(super) fn write(
        &mut self,
        name: &mut String,
        args: &mut Vec<Expr>,
        span: Span,
        declared: bool,
    ) {
        if name != "setDial" || declared && self.dials.runtime.is_empty() {
            return;
        }
        if declared {
            let owner = &self.component;
            let message = format!("`setDial()` names both the statement that sets a run-time dial and an action, prop or inject of `{owner}`. Rename the one in `{owner}` and update its bindings");
            return self.refuse("syntax-call-ambiguous", message, span);
        }
        let dial = match args.as_slice() {
            [Expr::Str(name, _), value] if !matches!(value, Expr::NamedArg(..)) => name.clone(),
            _ => {
                return self.refuse(
                    "type-dial",
                    "`setDial` takes the name of a run-time dial, in quotes, and a number: `setDial(\"hue\", value)`".into(),
                    span,
                );
            }
        };
        let Some(i) = self.find(&dial, span) else {
            return;
        };
        let uses = self.uses.entry(self.component.clone()).or_default();
        uses.write.insert(i);
        *name = dial_write(&dial);
        args.remove(0);
    }
}

fn number(value: f64, span: Span) -> Expr {
    Expr::Number(value, span)
}

impl RuntimeDial {
    /// `value` clamped to the range and rounded to a step as a range input
    /// does. The checker's value of step `k` is `low + k * step` too.
    fn rounded(&self, value: Expr, span: Span) -> Expr {
        let name = |n: &str| Expr::Ident(n.into(), span);
        let binary = |op, a, b| Expr::Binary(op, Box::new(a), Box::new(b), span);
        let bind = |name: &str, value, body| Expr::Let {
            name: name.into(),
            value: Box::new(value),
            body: Box::new(body),
            span,
        };
        // `@` begins no authored name, so nothing here is captured.
        let (v, q) = ("@dial.value", "@dial.steps");
        let bound = |op, at: f64, otherwise| {
            Expr::choice(
                binary(op, name(v), number(at, span)),
                number(at, span),
                otherwise,
                span,
            )
        };
        let clamped = bound(BinOp::Lt, self.low, bound(BinOp::Gt, self.high, name(v)));
        let from_low = binary(BinOp::Sub, clamped, number(self.low, span));
        let steps = binary(
            BinOp::Add,
            binary(BinOp::Div, from_low, number(self.step, span)),
            number(0.5, span),
        );
        // `q` is not negative, so this is its floor.
        let whole = binary(
            BinOp::Sub,
            name(q),
            binary(BinOp::Rem, name(q), number(1., span)),
        );
        let on_step = binary(
            BinOp::Add,
            number(self.low, span),
            binary(BinOp::Mul, whole, number(self.step, span)),
        );
        bind(v, value, bind(q, steps, on_step))
    }

    /// The action that stores a rounded value. Neither comparison holds for a
    /// value that is not a number, which so changes nothing.
    fn setter(&self) -> Action {
        let span = self.span;
        let value = || Expr::Ident("value".into(), span);
        let compare = |op| {
            Expr::Binary(
                op,
                Box::new(value()),
                Box::new(number(self.low, span)),
                span,
            )
        };
        Action {
            name: dial_write(&self.name),
            params: vec![Param {
                name: "value".into(),
                ty: Some(TypeExpr::Named("number".into(), span)),
                span,
            }],
            requires: Vec::new(),
            body: vec![Stmt::If {
                cond: Expr::Binary(
                    BinOp::Or,
                    Box::new(compare(BinOp::Ge)),
                    Box::new(compare(BinOp::Lt)),
                    span,
                ),
                then: vec![Stmt::Assign {
                    target: dial_slot(&self.name),
                    expr: self.rounded(value(), span),
                    span,
                }],
                otherwise: Vec::new(),
                span,
            }],
            span,
        }
    }

    fn binding(&self, name: String, expr: Expr) -> Binding {
        Binding {
            name,
            expr,
            span: self.span,
        }
    }

    /// The slot and the derive, which a root and a preview's root declare.
    pub fn declare(&self, root: &mut Component) {
        let slot = dial_slot(&self.name);
        let read = self.rounded(Expr::Ident(slot.clone(), self.span), self.span);
        let initial = number(self.initial, self.span);
        if self.persist {
            root.persist.push(Persist {
                restore: false,
                name: slot.clone(),
                span: self.span,
            });
        }
        root.states.push(self.binding(slot, initial));
        root.derives.push(self.binding(dial_read(&self.name), read));
    }

    /// The root's action, when something sets the dial.
    pub fn declare_setter(&self, root: &mut Component) {
        root.actions.push(self.setter());
    }

    /// `name` of the root for the components that inject it.
    fn provide(&self, root: &mut Component, name: String) {
        let value = Expr::Ident(name.clone(), self.span);
        root.provides.push(self.binding(name, value));
    }
}

/// Rewrite the two words in `file`, whose root is its first component. The
/// refusals are in the order of the walk.
pub fn expand_dials(file: &mut File, dials: Dials) -> Result<(), Vec<SyntaxError>> {
    let mut words = Words {
        dials,
        place: Place::Fixed,
        component: String::new(),
        uses: BTreeMap::new(),
        functions: BTreeMap::new(),
        parameters: BTreeMap::new(),
        initial: false,
        refused: Vec::new(),
    };
    functions(file, &mut words);
    let scope = Scope::default();
    let mut rewriter = Rewriter::new(&scope, None);
    rewriter.dials = Some(&mut words);
    walk(file, rewriter).expect("an empty scope refuses nothing");
    let Words {
        uses,
        initial,
        refused,
        dials,
        ..
    } = words;
    if !refused.is_empty() {
        return Err(refused);
    }
    for c in file.components.iter_mut().skip(1) {
        let Some(uses) = uses.get(&c.name) else {
            continue;
        };
        for &i in &uses.read {
            let dial = &dials.runtime[i];
            c.injects.push(Param {
                name: dial_read(&dial.name),
                ty: Some(TypeExpr::Named("number".into(), dial.span)),
                span: dial.span,
            });
        }
        for &i in &uses.write {
            let dial = &dials.runtime[i];
            let value = TypeExpr::Named("number".into(), dial.span);
            c.injects.push(Param {
                name: dial_write(&dial.name),
                ty: Some(TypeExpr::Action(Some(vec![value]), dial.span)),
                span: dial.span,
            });
        }
    }
    let Some((root, children)) = file.components.split_first_mut() else {
        return Ok(());
    };
    let children = || children.iter().filter_map(|c| uses.get(&c.name));
    for (i, dial) in dials.runtime.iter().enumerate() {
        dial.declare(root);
        if children().any(|u| u.read.contains(&i)) {
            dial.provide(root, dial_read(&dial.name));
        }
        if uses.values().any(|u| u.write.contains(&i)) {
            dial.declare_setter(root);
        }
        if children().any(|u| u.write.contains(&i)) {
            dial.provide(root, dial_write(&dial.name));
        }
    }
    if initial {
        crate::dependencies::order_states(root);
    }
    Ok(())
}

/// Give each `fn` that reads a dial, itself or through another, a parameter
/// for it. The walk of the file then adds the arguments.
fn functions(file: &mut File, words: &mut Words) {
    words.at(Place::Function);
    let mut calls = BTreeMap::new();
    for f in &mut file.fns {
        let mut reads = BTreeSet::new();
        let mut called = BTreeSet::new();
        for e in f.body.walk() {
            let Expr::Call(name, args, span) = e else {
                continue;
            };
            called.insert(name.clone());
            if let ("dial", [Expr::Str(dial, _)], false) =
                (name.as_str(), args.as_slice(), words.own(name, *span))
            {
                let known = words.dials.runtime.iter().position(|d| d.name == *dial);
                reads.extend(known.or_else(|| {
                    words
                        .dials
                        .unreadable
                        .then(|| words.find(dial, *span))
                        .flatten()
                }));
            }
        }
        calls.insert(f.name.clone(), called);
        words.functions.insert(f.name.clone(), reads);
    }
    loop {
        let mut grew = false;
        for (name, called) in &calls {
            let through: BTreeSet<_> = called
                .iter()
                .filter_map(|c| words.functions.get(c))
                .flatten()
                .copied()
                .collect();
            let reads = words.functions.get_mut(name).expect("each `fn` is listed");
            let before = reads.len();
            reads.extend(through);
            grew |= reads.len() > before;
        }
        if !grew {
            break;
        }
    }
    words.functions.retain(|_, reads| !reads.is_empty());
    for f in &mut file.fns {
        let Some(dials) = words.functions.get(&f.name) else {
            continue;
        };
        words.parameters.insert(f.name.clone(), f.params.len());
        for &i in dials {
            f.params.push(Param {
                name: dial_read(&words.dials.runtime[i].name),
                ty: Some(TypeExpr::Named("number".into(), f.span)),
                span: f.span,
            });
        }
    }
}
