//! One expansion of a call for the places that a check cannot tell apart.
//!
//! On a large page, most of the expansion is small components that other components call: a button
//! draws an icon, and the icon draws its placeholder. Two calls of a component hold the same nodes
//! if everything that its body reads from outside is equal: the arguments as substituted, the
//! providers it can ask for and the place.
//!
//! Equal arguments can be written at different places. The nodes then have the spans of the first
//! call, which stand for those of the others. A finding at one of them could be needed at each
//! ([`Shared::stands_in`]), so the page is then checked again with its calls apart.
//!
//! An argument can name a state, and each instance would have a state of its own. Instances whose
//! declarations are equal therefore read the first one's ([`Ctx::declares`]). Each still has its
//! own entry in [`Expanded::instances`], with the number that it has in an expansion without this.
//!
//! What a check pairs by instance is always expanded: requests, tasks, IDs and what refers to
//! them ([`Body::apart`]). So is a component that reports, a read of the status of an input's
//! request, and a call that passes children. Lowering expands a page that shares a call again
//! ([`Expanded::repeats`]).

use super::ahead::LOOK_AHEAD;
use super::arms::Places;
use super::repeats::{Drawn, Place};
use super::use_node::Origin;
use super::{
    is_action, names_action, reads_device, status_input, untyped_leaf, Ctx, Expanded, Owner,
};
use crate::ast::{Attr, Component, Expr, File, Param, LOCAL_ID_PATH};
use crate::{Node, Span, VisitSpans};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::mem::discriminant;
use std::rc::Rc;

#[cfg(test)]
mod tests;

/// The calls and declarations of an expansion that later ones can share.
#[derive(Default)]
pub(super) struct Calls<'a> {
    bodies: HashMap<usize, Rc<Body<'a>>>,
    drawn: HashMap<u64, Vec<(Rc<Call>, Rc<Drawn>)>>,
    declared: HashMap<u64, Vec<Declared>>,
    /// The components whose views are being expanded, those around a fill too.
    active: Vec<usize>,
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
    /// Whether the look of a button here depends on the components around it.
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
    component: usize,
    /// The inputs, then what the providers give.
    values: Values,
    provides: Vec<(String, Origin)>,
    place: Place,
}

/// What instances read of an earlier one.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shared {
    /// Each instance that holds the nodes of an earlier one, with that one, in order.
    nodes: Vec<(u32, u32)>,
    /// The same for declarations.
    declarations: Vec<(u32, u32)>,
    /// The spans that stand for others.
    spans: BTreeSet<Span>,
    /// The regions whose arms own a state that an earlier instance declares for this one.
    regions: BTreeSet<u32>,
}

impl Shared {
    fn stand_in(&mut self, first: &Values, other: &Values) {
        let args = first.args.iter().copied().zip(other.args.iter().copied());
        let inside =
            (first.others(other)).flat_map(|(a, b)| apart(a).1.into_iter().zip(apart(b).1));
        let differ = args.chain(inside).filter(|(a, b)| a != b);
        self.spans.extend(differ.map(|(first, _)| first));
    }

    /// Whether a finding at `span` with this `message` could be needed at another place too. A
    /// message can name a line.
    pub fn stands_in(&self, span: Span, message: &str) -> bool {
        let number = |text: &str| {
            let end = text.find(|c: char| !c.is_ascii_digit());
            text[..end.unwrap_or(text.len())].parse::<u32>().ok()
        };
        let mut lines = message.split("line ").skip(1).filter_map(number);
        self.spans.contains(&span)
            || lines.any(|line| self.spans.iter().any(|span| span.line == line))
    }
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

fn pairs(node: &Node) -> bool {
    attrs(node).iter().any(|a| PAIRED.contains(&&*a.name))
}

/// Whether `node` is a button that leaves its look to the compiler, which reads the components
/// around it.
fn undecided(node: &Node) -> bool {
    matches!(node, Node::Element { tag, .. } if tag == "button")
        && !attrs(node).iter().any(|a| a.name == "appearance")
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

impl<'a> Ctx<'a> {
    /// Hash `exprs`, which `args` give. `None` if one reads a name that the view binds around this
    /// place: another place can give that name to something else.
    fn values(
        &self,
        exprs: Vec<Expr>,
        args: &[&Attr],
        hasher: &mut DefaultHasher,
    ) -> Option<Values> {
        for e in exprs.iter().flat_map(Expr::walk) {
            discriminant(e).hash(hasher);
            match e {
                Expr::Ident(name, _) => {
                    let bound = name.contains("#view")
                        || name.starts_with(['@', '?'])
                        || self.binders.contains(name);
                    if bound {
                        return None;
                    }
                    name.hash(hasher);
                }
                Expr::Call(name, ..) | Expr::Str(name, _) => name.hash(hasher),
                Expr::Number(value, _) => value.to_bits().hash(hasher),
                Expr::Bool(value, _) => value.hash(hasher),
                _ => {}
            }
        }
        let args = args.iter().map(|a| a.span).collect();
        Some(Values { exprs, args })
    }

    /// What tells instances of this component apart here, if the page is large enough to share.
    fn body_of(&mut self, index: usize) -> Option<Rc<Body<'a>>> {
        let apart = self.file.vnext().is_some_and(|v| v.expand_all_calls);
        // A screen can take the key and the path of the visit that draws it.
        let screen = self.route_entry.as_ref().is_some_and(|visit| {
            visit.parent_instance == self.instance && visit.depth == self.gates.len()
        });
        if self.mode.places() != Places::Checked || self.sites <= LOOK_AHEAD || apart || screen {
            return None;
        }
        let body = self.calls.bodies.entry(index);
        let body =
            body.or_insert_with(|| Rc::new(Body::of(self.file, &self.component_index, index)));
        let inside = self.calls.active.iter().any(|at| body.reaches.contains(at));
        (!body.apart && !inside).then(|| body.clone())
    }

    /// This call, if another one can hold its nodes. `inputs` has the value of each input.
    #[inline(never)]
    pub(super) fn call(
        &mut self,
        index: usize,
        args: &[Attr],
        inputs: &BTreeMap<String, Expr>,
    ) -> Option<(u64, Call)> {
        let body = self.body_of(index).filter(|body| !body.looks)?;
        let c = &self.file.components[index];
        let given = ordered(c, args);
        if given.len() != args.len() {
            return None;
        }
        let provides = self.provides.iter();
        let provides = provides.filter(|p| body.injects.contains(p.name.as_str()));
        let inputs = c.props.iter().chain(&c.injects).map(|p| &inputs[&p.name]);
        let values = inputs.chain(provides.clone().map(|p| &p.value));
        let mut hasher = DefaultHasher::new();
        index.hash(&mut hasher);
        let call = Call {
            component: index,
            values: self.values(values.cloned().collect(), &given, &mut hasher)?,
            provides: provides.map(|p| (p.name.clone(), p.origin)).collect(),
            place: self.place_of_call(),
        };
        Some((hasher.finish(), call))
    }

    /// Hold the nodes of an equal call. The one here is at `span`.
    #[inline(never)]
    pub(super) fn repeat_call(
        &mut self,
        (hash, call): &(u64, Call),
        span: Span,
        out: &mut Vec<Node>,
    ) -> bool {
        let mut known = self.calls.drawn.get(hash).into_iter().flatten();
        let Some((first, drawn)) = known.find(|(known, _)| *known.as_ref() == *call) else {
            return false;
        };
        let (first, drawn) = (first.clone(), drawn.clone());
        match self.hold(&drawn, out) {
            None => return false,
            Some(false) => return true,
            Some(true) => {}
        }
        self.shared.stand_in(&first.values, &call.values);
        if drawn.states {
            self.own_state(true);
        }
        let first = drawn.instances.start;
        let moved = (self.instances.len() - first) as u32;
        for at in drawn.instances.clone() {
            let mut instance = self.instances[at].clone();
            if at == first {
                instance.parent = Some(self.instance);
                instance.call = span;
                instance.span = self.capture_callers.then_some(span);
            } else {
                instance.parent = instance.parent.map(|parent| parent + moved);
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
        // A call without children draws no fill from before it.
        debug_assert_eq!(drawn.times.len(), drawn.instances.len());
        let before = self.instances.len() - drawn.times.len();
        self.times.resize(before, 1);
        self.times
            .extend(drawn.times.iter().map(|&(_, times)| times));
        let parents = drawn.use_parents.iter().map(|parent| parent + moved);
        self.use_parents.extend(parents);
        if self.sites >= self.count_at {
            self.count(span);
        }
        true
    }

    /// Keep the nodes of a call for the equal ones after it.
    #[inline(never)]
    pub(super) fn end_call(&mut self, (hash, call): (u64, Call), nodes: &[Node]) {
        if let Some(drawn) = self.end_draw(nodes) {
            let calls = self.calls.drawn.entry(hash).or_default();
            calls.push((Rc::new(call), drawn));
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
        if let Some(first) = known.iter().find(same) {
            self.shared.stand_in(&first.reads, &reads);
            self.shared.declarations.push((instance, first.instance));
            self.repeats = true;
            return (first.number, true);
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
