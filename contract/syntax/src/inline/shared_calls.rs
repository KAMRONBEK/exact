//! One expansion of a call for the places that a check cannot tell apart.
//!
//! On a large page, most of the expansion is small components that other components call: a button
//! draws an icon, and the icon draws its placeholder. Two calls of a component hold the same nodes
//! if everything that its body reads from outside is equal: the arguments as substituted, the
//! providers it can ask for and the place.
//!
//! Equal arguments can be written at different places. The nodes then have the spans of the first
//! call, which stand for those of the others. A finding at one of them could be needed at each
//! ([`Shared::standing`]), so the view is then expanded again with the calls apart that have
//! these arguments ([`Shared::alike`]). The others stay shared.
//!
//! An argument can name a state, and each instance would have a state of its own. Instances whose
//! declarations are equal therefore read the first one's ([`Ctx::declares`]). Each still has its
//! own entry in [`Expanded::instances`], with the number that it has in an expansion without this.
//!
//! What a check pairs by instance is always expanded: requests, tasks, IDs and what refers to
//! them ([`Body::apart`]). So is a component that reports, a read of the status of an input's
//! request. What a call writes under itself is compared with what it reads in the scope of its
//! caller ([`written`]). Lowering expands a page that shares a call again
//! ([`Expanded::repeats`]).

use super::ahead::LOOK_AHEAD;
use super::arms::Places;
use super::repeats::{Drawn, Place};
use super::use_node::Origin;
use super::{
    is_action, names_action, reads_device, status_input, untyped_leaf, Ctx, Expanded, Fill, Owner,
    Subst,
};
use crate::ast::{Attr, Component, Expr, File, Param, LOCAL_ID_PATH};
use crate::{Node, Nodes, Span, VisitSpans};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::mem::discriminant;
use std::rc::Rc;

#[cfg(test)]
mod tests;
mod written;

/// The calls and declarations of an expansion that later ones can share.
#[derive(Default)]
pub(super) struct Calls<'a> {
    bodies: HashMap<usize, Rc<Body<'a>>>,
    drawn: HashMap<u64, Vec<(Rc<Call>, Rc<Drawn>)>>,
    /// The hashes of those in `drawn` that nothing has repeated yet.
    fresh: Vec<u64>,
    /// The hashes drawn more than once, whose draws stay.
    often: HashSet<u64>,
    /// The hashes of the draws that left `drawn`.
    left: HashSet<u64>,
    declared: HashMap<u64, Vec<Declared>>,
    /// The components whose views are being expanded, those around a fill too.
    active: Vec<usize>,
}

/// The most draws to keep that nothing has repeated. Each holds copies of its outermost nodes, and
/// in a large page most calls have an argument of their own.
const FRESH: usize = 2_048;

impl Calls<'_> {
    fn keep(&mut self, hash: u64, call: Call, drawn: Rc<Drawn>) {
        let calls = self.drawn.entry(hash).or_default();
        calls.push((Rc::new(call), drawn));
        if self.left.contains(&hash) {
            self.often.insert(hash);
        }
        if self.often.contains(&hash) {
            return;
        }
        self.fresh.push(hash);
        if self.fresh.len() > FRESH {
            for hash in self.fresh.drain(..) {
                if !self.often.contains(&hash) {
                    self.drawn.remove(&hash);
                    self.left.insert(hash);
                }
            }
        }
    }
}

/// The first instance with these declarations.
struct Declared {
    component: usize,
    reads: Values,
    number: u32,
    instance: u32,
}

/// What a component and those that it calls can read or declare.
struct Body<'a> {
    /// Every component that it can expand, with itself.
    reaches: BTreeSet<usize>,
    /// The names that these ask for from a provider, or give to a slot.
    injects: BTreeSet<&'a str>,
    /// Whether a check can tell two equal calls apart.
    apart: bool,
    /// Whether an element here is [`undecided`].
    looks: bool,
    /// The inputs that the component's own declarations read, unless it declares nothing that
    /// instances can share.
    declares: Option<Vec<&'a str>>,
}

/// What is equal when the expressions are, whatever their spans. They stay as they are here,
/// because calls can share a record.
struct Values {
    exprs: Vec<Expr>,
    /// The spans of the arguments.
    args: Vec<Span>,
}

impl Values {
    /// Each span here with the one in its place at `other`, where they differ.
    fn spans(&self, other: &Self) -> Vec<(Span, Span)> {
        let args = self.args.iter().copied().zip(other.args.iter().copied());
        let inside = (self.others(other)).flat_map(|(a, b)| apart(a).1.into_iter().zip(apart(b).1));
        args.chain(inside).filter(|(a, b)| a != b).collect()
    }

    /// Each two expressions that are not the same with their spans.
    fn others<'e>(&'e self, other: &'e Self) -> impl Iterator<Item = (&'e Expr, &'e Expr)> {
        self.exprs.iter().zip(&other.exprs).filter(|(a, b)| a != b)
    }
}

impl PartialEq for Values {
    fn eq(&self, other: &Self) -> bool {
        let same = |(a, b)| {
            let ((a, spans), (b, others)) = (apart(a), apart(b));
            a == b && spans.len() == others.len()
        };
        let counts = |v: &Self| (v.exprs.len(), v.args.len());
        counts(self) == counts(other) && self.others(other).all(same)
    }
}

/// `expr` without its spans, and these in order.
fn apart(expr: &Expr) -> (Expr, Vec<Span>) {
    let (mut expr, mut spans) = (expr.clone(), Vec::new());
    expr.visit_spans(&mut |span| spans.push(std::mem::take(span)));
    (expr, spans)
}

/// All that an expansion of a call reads from outside.
#[derive(PartialEq)]
pub(super) struct Call {
    /// `None` for what a slot draws.
    component: Option<usize>,
    /// The inputs, what the providers give, then what the children read.
    values: Values,
    provides: Vec<(String, Origin)>,
    written: written::Written,
    place: Place,
}

/// What instances read of an earlier one.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shared {
    /// Each instance that holds the nodes of an earlier one, with that one, in order.
    nodes: Vec<(u32, u32)>,
    /// The same for declarations.
    declarations: Vec<(u32, u32)>,
    /// The spans that stand for others, each with these. One that stands for itself is in a fill
    /// that other places hold.
    pub(super) spans: BTreeMap<Span, BTreeSet<Span>>,
    /// The regions whose arms own a state that an earlier instance declares for this one.
    pub(super) regions: BTreeSet<u32>,
}

impl Shared {
    /// Whether `at` stands for other spans.
    pub fn stands(&self, at: Span) -> bool {
        self.spans.contains_key(&at)
    }

    /// `at` with every span that stands for one of them or that one of them stands for. Calls
    /// that differ in none of these have the same findings there.
    pub fn alike(&self, mut at: BTreeSet<Span>) -> BTreeSet<Span> {
        loop {
            let before = at.len();
            for (first, others) in &self.spans {
                if at.contains(first) || others.iter().any(|other| at.contains(other)) {
                    at.insert(*first);
                    at.extend(others);
                }
            }
            if at.len() == before {
                return at;
            }
        }
    }

    /// The spans of a finding at `span` that stand for others. It could be needed at those too. A
    /// `message` can name a line.
    pub fn standing(&self, span: Span, message: &str) -> impl Iterator<Item = Span> + '_ {
        let number = |text: &str| {
            let end = text.find(|c: char| !c.is_ascii_digit());
            text[..end.unwrap_or(text.len())].parse::<u32>().ok()
        };
        let lines: Vec<_> = message.split("line ").skip(1).filter_map(number).collect();
        let stands = move |at: &&Span| **at == span || lines.contains(&at.line);
        self.spans.keys().filter(stands).copied()
    }

    /// Whether places share requests, tasks or private IDs, whose spans stand for themselves.
    pub fn works(&self) -> bool {
        self.work().next().is_some()
    }

    fn work(&self) -> impl Iterator<Item = Span> + '_ {
        let spans = self.spans.iter();
        spans.filter_map(|(at, others)| others.contains(at).then_some(*at))
    }

    /// Where to keep calls apart ([`keep_calls_apart`]) for what was `found`, each a span and a
    /// message. A place whose work is `refused` can hide that another one's is too.
    pub fn apart<'a>(
        &self,
        found: impl Iterator<Item = (Span, &'a str)>,
        refused: bool,
    ) -> BTreeSet<Span> {
        let at = found.flat_map(|(span, message)| self.standing(span, message));
        let mut at = self.alike(at.collect());
        if refused {
            at.extend(self.work());
        }
        at
    }
}

/// Expand the calls of `file` apart for the checks that differ at the spans `at`, or each call if
/// a check with calls apart still has a finding that stands for others.
pub fn keep_calls_apart(file: &mut File, at: BTreeSet<Span>) {
    let names = file.names.vnext_mut();
    names.expand_all_calls = !names.calls_apart_at.is_empty();
    names.calls_apart_at = at;
}

/// The instance that `at` reads from, which is itself unless it is in `shared`.
fn earlier(shared: &[(u32, u32)], at: u32) -> u32 {
    let found = shared.binary_search_by_key(&at, |&(at, _)| at);
    found.map_or(at, |i| shared[i].1)
}

impl<'a> Body<'a> {
    fn of(file: &'a File, components: &HashMap<&str, usize>, index: usize) -> Self {
        let mut reaches = BTreeSet::new();
        let mut pending = vec![index];
        while let Some(at) = pending.pop() {
            if reaches.insert(at) {
                pending.extend(
                    Node::walk(&file.components[at].view).filter_map(|n| match n {
                        Node::Use { name, .. } => components.get(name.as_str()).copied(),
                        _ => None,
                    }),
                );
            }
        }
        let all = || reaches.iter().map(|&at| &file.components[at]);
        let apart = all().any(|c| {
            let asks = c.resources.iter().any(|r| !reads_device(r));
            let works = !c.mutations.is_empty() || !c.tasks.is_empty();
            // A report reads its inputs where its component stands, and a row cannot have one.
            let reports = c.states.iter().any(|s| s.name.starts_with("@report:"));
            // Which request an input names is not part of its value.
            let status = c.injects.iter().any(|p| status_input(&p.name).is_some());
            asks || works
                || reports
                || status
                || c.name == "Count"
                || Node::walk(&c.view).any(pairs)
        });
        let c = &file.components[index];
        Self {
            injects: all()
                .flat_map(|c| {
                    let injects = c.injects.iter().map(|p| p.name.as_str());
                    injects.chain(c.exposes.iter().map(|b| b.name.as_str()))
                })
                .collect(),
            looks: all().flat_map(|c| Node::walk(&c.view)).any(undecided),
            declares: (!apart).then(|| declares(c)).flatten(),
            apart,
            reaches,
        }
    }
}

fn attrs(node: &Node) -> &[Attr] {
    match node {
        Node::Element { attrs, .. }
        | Node::WithStyle { attrs, .. }
        | Node::Use { args: attrs, .. } => attrs,
        _ => &[],
    }
}

/// Attributes that a check pairs with another element: by its ID and the instance of both, or, for
/// a transform drag, by the states around both.
const PAIRED: &[&str] = &[
    "id",
    "for",
    "form",
    "list",
    "surface",
    "commandfor",
    "interestfor",
    "popovertarget",
    "transformDragFor",
    "aria-actions",
    "aria-activedescendant",
    "aria-controls",
    "aria-describedby",
    "aria-details",
    "aria-labelledby",
    LOCAL_ID_PATH,
];

/// Whether a view binds `name`, so that another place can give it to something else.
fn binds_in_view(name: &str) -> bool {
    name.contains("#view") || name.starts_with(['@', '?'])
}

fn pairs(node: &Node) -> bool {
    attrs(node).iter().any(|a| PAIRED.contains(&&*a.name))
}

/// Whether `node` leaves to the compiler, which reads the components around it, how a button looks
/// or whether a text with a level is a heading.
fn undecided(node: &Node) -> bool {
    let has = |name| attrs(node).iter().any(|a| a.name == name);
    matches!(node, Node::Element { tag, .. } if tag == "button") && !has("appearance")
        || has("aria-level") && !has("role")
}

/// The inputs that the initializers of `c` read, and the actions that its own actions call.
/// `None` if an instance can give one of the declarations a type of its own.
fn declares(c: &Component) -> Option<Vec<&str>> {
    let inputs = || c.props.iter().chain(&c.injects);
    let typed = inputs()
        .chain(c.actions.iter().flat_map(|a| &a.params))
        .all(|p| p.ty.is_some());
    if c.states.is_empty() && c.actions.is_empty()
        || !typed
        || c.states.iter().any(|s| untyped_leaf(&s.expr))
    {
        return None;
    }
    let mut read = BTreeSet::new();
    let mut pending: Vec<&Expr> = c.states.iter().map(|s| &s.expr).collect();
    while let Some(expr) = pending.pop() {
        for e in expr.walk() {
            if let Expr::Ident(name, _) = e {
                if read.insert(name.as_str()) {
                    let derives = c.derives.iter().filter(|d| d.name == *name);
                    pending.extend(derives.map(|d| &d.expr));
                }
            }
        }
    }
    let calls = |name: &str| c.actions.iter().any(|a| names_action(&a.body, name));
    let reads = inputs().filter(|p| {
        read.contains(p.name.as_str()) || p.ty.as_ref().is_some_and(is_action) && calls(&p.name)
    });
    Some(reads.map(|p| p.name.as_str()).collect())
}

/// The arguments in the order of the inputs they supply.
fn ordered<'e>(c: &Component, args: &'e [Attr]) -> Vec<&'e Attr> {
    let given = |p: &Param| args.iter().find(|a| a.name == p.name);
    c.props.iter().filter_map(given).collect()
}

/// Whether calls that differ in the spans of `pairs` have to be `apart`.
fn keeps_apart(apart: Option<&BTreeSet<Span>>, pairs: &[(Span, Span)]) -> bool {
    apart.is_some_and(|at| {
        !at.is_empty() && pairs.iter().any(|(a, b)| at.contains(a) || at.contains(b))
    })
}

fn hash(expr: &Expr, hasher: &mut impl Hasher) {
    for e in expr.walk() {
        discriminant(e).hash(hasher);
        match e {
            Expr::Ident(name, _) | Expr::Call(name, ..) | Expr::Str(name, _) => name.hash(hasher),
            Expr::Number(value, _) => value.to_bits().hash(hasher),
            Expr::Bool(value, _) => value.hash(hasher),
            _ => {}
        }
    }
}

impl<'a> Ctx<'a> {
    /// Hash `exprs`, which `args` give. `None` if one reads a name that the view binds around this
    /// place: another place can give that name to something else.
    fn values(
        &self,
        exprs: Vec<Expr>,
        args: &[&Attr],
        hasher: &mut DefaultHasher,
    ) -> Option<Values> {
        let bound = |e: &Expr| match e {
            Expr::Ident(name, _) => binds_in_view(name) || self.binders.contains(name),
            _ => false,
        };
        if exprs.iter().flat_map(Expr::walk).any(bound) {
            return None;
        }
        for expr in &exprs {
            hash(expr, hasher);
        }
        let args = args.iter().map(|a| a.span).collect();
        Some(Values { exprs, args })
    }

    /// What tells instances of this component apart here, if the page is large enough to share.
    fn body_of(&mut self, index: usize) -> Option<Rc<Body<'a>>> {
        if !self.shares_calls() {
            return None;
        }
        Some(self.body(index)).filter(|body| !body.apart && !self.inside(body))
    }

    /// Whether the page is large enough to share, and this is not the view of a screen, which can
    /// take the key and the path of the visit that draws it.
    fn shares_calls(&self) -> bool {
        let apart = || self.file.vnext().is_some_and(|v| v.expand_all_calls);
        let screen = || {
            (self.route_entry.as_ref()).is_some_and(|visit| {
                visit.parent_instance == self.instance && visit.depth == self.gates.len()
            })
        };
        matches!(self.mode.places(), Places::Checked | Places::Sources)
            && self.sites > LOOK_AHEAD
            && !apart()
            && !screen()
    }

    fn body(&mut self, index: usize) -> Rc<Body<'a>> {
        let body = self.calls.bodies.entry(index);
        body.or_insert_with(|| Rc::new(Body::of(self.file, &self.component_index, index)))
            .clone()
    }

    /// Whether a component around this place is one that `body` reaches.
    fn inside(&self, body: &Body<'_>) -> bool {
        self.calls.active.iter().any(|at| body.reaches.contains(at))
    }

    /// This call, if another one can hold its nodes. `inputs` has the value of each input, and
    /// `subst` is the scope of the `children`.
    #[inline(never)]
    pub(super) fn call(
        &mut self,
        index: usize,
        (args, children): (&[Attr], &Nodes),
        inputs: &BTreeMap<String, Expr>,
        subst: &Subst<'_, Expr>,
    ) -> Option<(u64, Call)> {
        let body = self.body_of(index).filter(|body| !body.looks)?;
        let c = &self.file.components[index];
        let given = ordered(c, args);
        let drawn = || c.slot && !self.discarded_slots.contains(&c.name);
        if given.len() != args.len() || !children.is_empty() && !drawn() {
            return None;
        }
        let mut read = self.written(children, subst)?;
        let inputs = c.props.iter().chain(&c.injects).map(|p| &inputs[&p.name]);
        let place = if children.is_empty() {
            self.place_of_call()
        } else {
            self.place()
        };
        let values = inputs.cloned().collect();
        read.bodies.push(body);
        self.key(
            Some(index),
            (values, &given),
            self.provides.len(),
            read,
            place,
        )
    }

    /// The draw of `nodes` of `fill` here, if the draw of another call can hold its nodes. The
    /// component around it can then differ.
    #[inline(never)]
    pub(super) fn fill_call(
        &mut self,
        fill: &Fill,
        slot: Option<&str>,
        nodes: &Nodes,
    ) -> Option<(u64, Call)> {
        // Each place has the outermost nodes for itself.
        let holds =
            |n: &Node| matches!(n, Node::Use { .. }) || n.child_lists().any(|l| !l.is_empty());
        // A component with more than one place for its fill holds the first draw in the others.
        if fill.draws.is_some() || !self.shares_calls() || !nodes.iter().any(holds) {
            return None;
        }
        let read = self.written_in(fill, slot, nodes)?;
        let place = self.place();
        self.key(None, (Vec::new(), &[]), fill.provider_depth, read, place)
    }

    /// What tells a draw here apart that reads `inputs`, the first `providers` and `read`.
    fn key(
        &mut self,
        component: Option<usize>,
        (mut values, args): (Vec<Expr>, &[&Attr]),
        providers: usize,
        mut read: written::Read<'a>,
        place: Place,
    ) -> Option<(u64, Call)> {
        let apart = |body: &Rc<Body<'_>>| body.apart || body.looks || self.inside(body);
        if read.bodies.iter().any(apart) {
            return None;
        }
        let asked =
            |p: &super::Provided| (read.bodies.iter()).any(|b| b.injects.contains(p.name.as_str()));
        let around = &self.provides[..providers];
        let compared: Vec<_> = around.iter().map(asked).collect();
        read.count_provided(&compared);
        let provides = around.iter().zip(&compared);
        let provides = provides.filter_map(|(p, compared)| compared.then_some(p));
        let mut hasher = DefaultHasher::new();
        component.hash(&mut hasher);
        read.written.hash(&mut hasher);
        values.extend(provides.clone().map(|p| p.value.clone()));
        values.extend(read.values);
        let call = Call {
            component,
            provides: provides.map(|p| (p.name.clone(), p.origin)).collect(),
            values: self.values(values, args, &mut hasher)?,
            written: read.written,
            place,
        };
        Some((hasher.finish(), call))
    }

    /// Hold the nodes of an equal draw. The one here is a call at `span`, or what a slot draws.
    #[inline(never)]
    pub(super) fn repeat_call(
        &mut self,
        (hash, call): &(u64, Call),
        span: Option<Span>,
        out: &mut Vec<Node>,
    ) -> bool {
        let apart = self.file.vnext().map(|v| &v.calls_apart_at);
        let known = self.calls.drawn.get(hash).into_iter().flatten();
        let Some((first, drawn, pairs)) = known
            .filter(|(known, _)| *known.as_ref() == *call)
            .map(|(first, drawn)| {
                let pairs = first.values.spans(&call.values);
                (first.clone(), drawn.clone(), pairs)
            })
            .find(|(.., pairs)| !keeps_apart(apart, pairs))
        else {
            return false;
        };
        let start = drawn.instances.start;
        let moved = (self.instances.len() - start) as u32;
        // What an instance of the first call is here. Those before it wrote its children.
        let here = |at: u32| {
            if at as usize >= start {
                return at + moved;
            }
            let mut callers = first.written.callers(&call.written);
            callers.find(|(a, _)| *a == at).map_or(at, |(_, b)| b)
        };
        let scopes: Vec<_> = (drawn.scopes.iter())
            .map(|&(at, span)| (here(at), span))
            .collect();
        match self.hold(&drawn, &drawn.copies, &scopes, out) {
            None => return false,
            Some(false) => return true,
            Some(true) => {}
        }
        self.calls.often.insert(*hash);
        // What stands for a span of the first call stands for the one in its place here.
        let moves: HashMap<Span, Span> = pairs.iter().copied().collect();
        let moved_to = |span: &Span| *moves.get(span).unwrap_or(span);
        let held = drawn.stands.iter();
        let held = held.map(|(at, other)| (*at, moved_to(other)));
        self.stand_in(held.chain(pairs.iter().copied()));
        if drawn.states {
            self.own_state(true);
        }
        for at in drawn.instances.clone() {
            let mut instance = self.instances[at].clone();
            instance.parent = instance.parent.map(here);
            if instance.number > 0 {
                instance.number += *self.counter - drawn.names - drawn.named_from;
            }
            if let Some(span) = span.filter(|_| at == start) {
                instance.parent = Some(self.instance);
                instance.call = span;
                instance.span = self.capture_callers.then_some(span);
            }
            self.instances.push(instance);
            let at = at as u32;
            let Shared {
                nodes,
                declarations,
                ..
            } = &mut self.shared;
            nodes.push((at + moved, earlier(nodes, at)));
            declarations.push((at + moved, earlier(declarations, at)));
        }
        let before = self.instances.len() - drawn.times.len();
        self.times.resize(before, 1);
        self.times
            .extend(drawn.times.iter().map(|&(_, times)| times));
        let parents = drawn.use_parents.iter().map(|&parent| here(parent));
        self.use_parents.extend(parents);
        if self.sites >= self.count_at {
            self.count(span.unwrap_or(self.instances[self.instance as usize].call));
        }
        true
    }

    /// Keep the nodes of a call for the equal ones after it.
    #[inline(never)]
    pub(super) fn end_call(&mut self, (hash, call): (u64, Call), nodes: &[Node]) {
        // A fill of its children can hold the nodes of a draw before it. An equal call has a draw
        // of its own there.
        let drawn = self.end_draw(nodes);
        if let Some(drawn) =
            drawn.filter(|drawn| drawn.times.len() == drawn.instances.len() && drawn.work.is_none())
        {
            self.calls.keep(hash, call, drawn);
        }
    }

    /// The number in the names of what the next instance declares, and whether an earlier
    /// instance has declared it. `number` is the instance's own.
    #[inline(never)]
    pub(super) fn declares(
        &mut self,
        index: usize,
        args: &[Attr],
        inputs: &BTreeMap<String, Expr>,
        number: u32,
    ) -> (u32, bool) {
        let own = (number, false);
        // Source discovery follows values written by actions, even when their types agree.
        if self.mode.places() == Places::Sources {
            return own;
        }
        let Some(body) = self.body_of(index) else {
            return own;
        };
        // A state can start from a request of the same owner, which each instance is told of.
        let Some(reads) = body.declares.as_ref().filter(|_| !self.asks()) else {
            return own;
        };
        let exprs = reads.iter().map(|name| inputs[*name].clone()).collect();
        let mut given = ordered(&self.file.components[index], args);
        given.retain(|a| reads.contains(&a.name.as_str()));
        let mut hasher = DefaultHasher::new();
        index.hash(&mut hasher);
        let Some(reads) = self.values(exprs, &given, &mut hasher) else {
            return own;
        };
        let instance = self.instances.len() as u32;
        let known = self.calls.declared.entry(hasher.finish()).or_default();
        let same = |d: &&Declared| d.component == index && d.reads == reads;
        let apart = self.file.vnext().map(|v| &v.calls_apart_at);
        let found = known.iter().filter(same).find_map(|first| {
            let pairs = first.reads.spans(&reads);
            (!keeps_apart(apart, &pairs)).then_some((first.number, first.instance, pairs))
        });
        if let Some((number, first, pairs)) = found {
            self.stand_in(pairs);
            self.shared.declarations.push((instance, first));
            self.repeats = true;
            return (number, true);
        }
        known.push(Declared {
            component: index,
            reads,
            number,
            instance,
        });
        own
    }

    /// Note that the arm here owns a state, which an earlier instance declares if `known`.
    pub(super) fn own_state(&mut self, known: bool) {
        let owner = self.owner();
        for draw in self.drawing.iter_mut().filter(|draw| draw.owner == owner) {
            draw.states = true;
        }
        if let Owner::Arm { tag, .. } = owner {
            if known {
                self.shared.regions.insert(tag);
            }
        }
    }

    /// Note that each first span stands for the second here.
    pub(super) fn stand_in(&mut self, pairs: impl IntoIterator<Item = (Span, Span)>) {
        for (at, other) in pairs.into_iter().filter(|(at, other)| at != other) {
            self.shared.spans.entry(at).or_default().insert(other);
            for draw in &mut self.drawing {
                draw.stands.insert((at, other));
            }
        }
    }

    pub(super) fn enter_component(&mut self, name: &str) {
        self.calls.active.push(self.component_index[name]);
    }

    pub(super) fn leave_component(&mut self) {
        self.calls.active.pop();
    }
}

impl Expanded {
    /// What the instances share, which is nothing without [`Self::repeats`].
    pub fn shared_calls(&self) -> &Shared {
        &self.shared
    }

    /// The regions whose arms own a state of an instance.
    pub fn owning_regions(&self) -> BTreeSet<u32> {
        let owners = self.owners.iter().filter_map(|owner| match owner {
            Owner::Arm { tag, .. } => Some(*tag),
            Owner::Root | Owner::Instance => None,
        });
        owners.chain(self.shared.regions.iter().copied()).collect()
    }

    /// The instance whose states and actions `at` reads.
    pub fn declarer(&self, at: u32) -> u32 {
        earlier(&self.shared.declarations, at)
    }

    /// Each instance that holds the nodes of an earlier one, with that one.
    pub fn shared_nodes(&self) -> &[(u32, u32)] {
        &self.shared.nodes
    }

    /// How many declarations an expansion that shares none has, where `instances` has the
    /// declaring instance of each one here.
    pub fn declarations(&self, instances: &[u32]) -> usize {
        let mut times: Vec<_> = (0..self.instances.len()).map(|at| self.times(at)).collect();
        for &(at, first) in &self.shared.declarations {
            times[first as usize] += self.times(at as usize);
        }
        instances.iter().map(|&at| times[at as usize]).sum()
    }
}
