//! What a call writes under itself, as an equal call can hold it.
//!
//! The component draws these nodes in the scope of its caller. Two calls hold the same ones if
//! the nodes are written at the same place and every value that they read there is equal. Equal
//! nodes of another place stay apart, because the compiler keeps what it learns of a node by its
//! place. The instances that wrote them can differ, so each belongs to the instance that stands
//! in its place at the other call. A component can pass on the children that it got itself. Those
//! are compared too, in the scope of the call that wrote them.

use super::super::{subst, Fill, Subst};
use super::{binds_in_view, pairs, undecided, Body, Ctx};
use crate::ast::Expr;
use crate::state::state_of;
use crate::{Node, Nodes};
use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// The nodes that one call writes for the slots of its component.
struct Lists {
    /// Those of each slot. The call itself has its sections among its children.
    lists: Vec<(Option<String>, Nodes)>,
    caller: u32,
    /// Whether a read names a request of the caller, which its value does not tell.
    asks: bool,
    /// Which reads are values only.
    value_only: Vec<bool>,
    /// How many of the providers that the call compares are around this one.
    provided: usize,
}

/// The fill of a call and those that it draws in turn.
#[derive(Default)]
pub(super) struct Written(Vec<Lists>);

/// [`Written`], with what it reads and calls.
#[derive(Default)]
pub(super) struct Read<'a> {
    pub(super) written: Written,
    pub(super) values: Vec<Expr>,
    pub(super) bodies: Vec<Rc<Body<'a>>>,
    depths: Vec<usize>,
}

impl Lists {
    fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.lists.iter().flat_map(|(_, nodes)| Node::walk(nodes))
    }
}

impl Hash for Written {
    fn hash<H: Hasher>(&self, hasher: &mut H) {
        for (slot, nodes) in self.0.iter().flat_map(|fill| &fill.lists) {
            slot.hash(hasher);
            nodes.first().map(Node::span).hash(hasher);
        }
    }
}

impl PartialEq for Written {
    fn eq(&self, other: &Self) -> bool {
        let same = |(a, b): (&Lists, &Lists)| {
            (a.asks, a.provided) == (b.asks, b.provided)
                && (!a.asks || a.caller == b.caller)
                && a.value_only == b.value_only
                && a.lists == b.lists
        };
        // Each caller stands for one other, and the root only for itself.
        let callers = self.callers(other).all(|(a, b)| {
            (a == 0) == (b == 0) && self.callers(other).all(|(c, d)| (a == c) == (b == d))
        });
        self.0.len() == other.0.len() && callers && self.0.iter().zip(&other.0).all(same)
    }
}

impl Written {
    /// The instances that wrote the nodes here and, in their place, those at `other`.
    pub(super) fn callers<'s>(&'s self, other: &'s Self) -> impl Iterator<Item = (u32, u32)> + 's {
        let pairs = self.0.iter().zip(&other.0);
        pairs.map(|(a, b)| (a.caller, b.caller))
    }
}

/// Whether what a check says of `node` can depend on which component wrote the elements around
/// it, or names the calls that include it.
fn placed(node: &Node) -> bool {
    let Node::Element { tag, attrs, .. } = node else {
        return false;
    };
    let described = || {
        let alt = attrs.iter().rev().find(|a| a.name == "alt");
        let said = |text: &str| text.is_empty() || !text.trim().is_empty();
        alt.is_some_and(|a| matches!(&a.value, Expr::Str(text, _) if said(text)))
    };
    let dialog = |a: &crate::Attr| {
        a.name == "role" && !matches!(&a.value, Expr::Str(role, _) if !role.contains("dialog"))
    };
    matches!(&**tag, "dialog" | "dl" | "surface")
        || tag == "image" && !described()
        || (attrs.iter()).any(|a| dialog(a) || state_of(&a.name).is_some_and(|s| s.0 == "active"))
}

impl<'a> Ctx<'a> {
    /// What a call here with these `children` draws in its slots. `None` if another call cannot
    /// hold it.
    pub(super) fn written(
        &mut self,
        children: &Nodes,
        subst: &Subst<'_, Expr>,
    ) -> Option<Read<'a>> {
        let mut read = Read::default();
        if children.is_empty() {
            return Some(read);
        }
        let none = subst::Resources::default();
        let resources = subst.resources.unwrap_or(&none);
        let own = vec![(None, children.clone())];
        let scope = (subst.map(), resources, subst.value_only);
        self.read(own, self.instance, scope, &mut read)?;
        read.depths.push(self.provides.len());
        self.passed_on(self.fill.clone(), read)
    }

    /// [`Self::written`] for one list of `fill`, which its component draws here.
    pub(super) fn written_in(
        &mut self,
        fill: &Fill,
        slot: Option<&str>,
        nodes: &Nodes,
    ) -> Option<Read<'a>> {
        let mut read = Read::default();
        let lists = vec![(slot.map(Into::into), nodes.clone())];
        self.read_fill(fill, lists, &mut read)?;
        self.passed_on(fill.outer.clone(), read)
    }

    /// Add to `read` the fills that it draws in turn, of which `outer` is the next.
    fn passed_on(&mut self, mut outer: Option<Rc<Fill>>, mut read: Read<'a>) -> Option<Read<'a>> {
        let draws = |fill: &Lists| {
            (fill.nodes()).any(|n| matches!(n, Node::Children { .. } | Node::Slot { .. }))
        };
        while read.written.0.last().is_some_and(draws) {
            let fill = outer?;
            let named = fill.named.iter();
            let lists = std::iter::once((None, fill.nodes.clone()))
                .chain(named.map(|(name, nodes)| (Some(name.clone()), nodes.clone())));
            self.read_fill(&fill, lists.collect(), &mut read)?;
            outer = fill.outer.clone();
        }
        // A screen can take the key and the path of the visit that draws it.
        let visit = self.route_entry.as_ref().map(|visit| visit.parent_instance);
        let screen = read.written.0.iter().any(|fill| Some(fill.caller) == visit);
        (!screen).then_some(read)
    }

    fn read_fill(
        &mut self,
        fill: &Fill,
        lists: Vec<(Option<String>, Nodes)>,
        read: &mut Read<'a>,
    ) -> Option<()> {
        if fill.unknown || fill.local_ids || !fill.exposes.is_empty() {
            return None;
        }
        let scope = (&fill.subst, &fill.resources, &fill.value_only);
        self.read(lists, fill.instance, scope, read)?;
        read.depths.push(fill.provider_depth);
        Some(())
    }

    fn read(
        &mut self,
        lists: Vec<(Option<String>, Nodes)>,
        caller: u32,
        (map, resources, value_only): (
            &std::collections::BTreeMap<String, Expr>,
            &subst::Resources,
            &BTreeSet<String>,
        ),
        read: &mut Read<'a>,
    ) -> Option<()> {
        let nodes = || lists.iter().flat_map(|(_, nodes)| Node::walk(nodes));
        let (mut called, mut names, mut bound) =
            (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        for node in nodes() {
            if pairs(node) || undecided(node) || placed(node) {
                return None;
            }
            match node {
                Node::Use { name, .. } => {
                    called.insert(*self.component_index.get(name.as_str())?);
                }
                // The request that it reads is not among its expressions.
                Node::MatchArms {
                    outcome: Some(_), ..
                }
                | Node::Hole(_) => return None,
                _ => {}
            }
            for (_, binds) in node.scoped_child_lists() {
                bound.extend(binds.iter());
            }
            for expr in node.exprs().flat_map(Expr::walk) {
                if let Expr::Ident(name, _) | Expr::Call(name, ..) = expr {
                    names.insert(name.as_str());
                }
            }
        }
        let inputs = resources.inputs.as_deref();
        let (mut asks, mut only) = (false, Vec::new());
        for name in names {
            let named = resources.names.contains_key(name) || resources.visits.contains_key(name);
            asks |= named || inputs.is_some_and(|inputs| inputs.contains_key(name));
            if let Some(value) = map.get(name) {
                read.values.push(value.clone());
                only.push(value_only.contains(name));
            } else if self.binders.iter().any(|binder| binder == name)
                || !bound.contains(name) && binds_in_view(name)
            {
                return None;
            }
        }
        for index in called {
            read.bodies.push(self.body(index));
        }
        read.written.0.push(Lists {
            lists,
            caller,
            asks,
            value_only: only,
            provided: 0,
        });
        Some(())
    }
}

impl Read<'_> {
    /// Note how many of the providers for which `compared` holds are around each fill.
    pub(super) fn count_provided(&mut self, compared: &[bool]) {
        for (fill, depth) in self.written.0.iter_mut().zip(&self.depths) {
            fill.provided = compared[..*depth].iter().filter(|c| **c).count();
        }
    }
}
