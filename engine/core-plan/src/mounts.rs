//! Resolve the possible parents of a declaration across component calls and slot fills.
use crate::sites::enclosing_row;
use crate::vocab::NodeType;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::{boxed::Box, vec, vec::Vec};
use core::cell::{Cell, OnceCell, RefCell};
use exact_plan::{
    ArmsId, ComponentDefsId, ComponentSlotsRow, ComponentUsesRow, NodesId, NodesRow, Plan,
};

/// Nodes above a mounted site, including the starting node. A definition can
/// mount at every use. A fill mounts only at the outlets of its own caller.
pub fn ancestor_nodes(p: &Plan, start: Option<NodesId>, start_arm: Option<ArmsId>) -> Vec<NodesId> {
    let mut index = Default::default();
    let mounts = Mounts::<{ u32::MAX }>::new(p, &mut index);
    mounts.ancestors_until(start, start_arm, None, |_, _, _| false)
}

/// A component body can be entered by several definitions. A fill can also
/// occupy the same arm, but runs in the scope of the call that supplied it.
#[derive(Default)]
struct Entries<'p> {
    bodies: Vec<(&'p ComponentUsesRow, bool)>,
    fills: Vec<&'p ComponentUsesRow>,
}

#[derive(Default)]
struct Calls<'p> {
    entries: BTreeMap<ArmsId, Entries<'p>>,
    outlets: BTreeMap<ComponentDefsId, Vec<&'p ComponentSlotsRow>>,
    carriers: OnceCell<Vec<bool>>,
    linked: RefCell<BTreeMap<(ArmsId, ComponentDefsId), bool>>,
    forwarding: RefCell<BTreeMap<(ArmsId, ComponentDefsId), Vec<&'p ComponentUsesRow>>>,
}

impl<'p> Calls<'p> {
    fn new(p: &'p Plan) -> Box<Self> {
        let mut calls = Box::new(Self::default());
        for slot in &p.component_slots {
            calls.outlets.entry(slot.def).or_default().push(slot);
        }
        let scopes = exact_core_regions::template::component_scopes(p);
        for (u, scope) in p.component_uses.iter().zip(scopes) {
            let arm = p.component_def(u.def).arm;
            let body = calls.entries.entry(arm).or_default();
            body.bodies.push((u, scope.links_caller(u)));
            if let Some(fill) = scope.slot_arm {
                calls.entries.entry(fill).or_default().fills.push(u);
            }
        }
        calls
    }

    // An outlet reads the nearest call of its definition. A body without
    // a caller link ends the search even if its parent lies inside that definition.
    fn carries(&self, p: &Plan, start: Option<ArmsId>, owner: ComponentDefsId) -> bool {
        let Some(start) = start else { return false };
        let body = p.component_def(owner).arm;
        p.frame_cut(Some(start), Some(body)).is_some()
            || *self
                .linked
                .borrow_mut()
                .entry((start, owner))
                .or_insert_with(|| self.reaches(p, start, body))
    }

    fn reaches(&self, p: &Plan, start: ArmsId, body: ArmsId) -> bool {
        let mut seen = BTreeSet::new();
        let mut stack = vec![start];
        while let Some(arm) = stack.pop() {
            if arm == body {
                return true;
            }
            if !seen.insert(arm) {
                continue;
            }
            if let Some(parent) = p.region(p.arm(arm).region).arm {
                stack.push(parent);
            } else if let Some(entries) = self.entries.get(&arm) {
                for &(caller, _) in entries.bodies.iter().filter(|(_, linked)| *linked) {
                    stack.extend(caller.arm);
                }
                stack.extend(entries.fills.iter().filter_map(|u| u.arm));
            }
        }
        false
    }
}

#[derive(Default)]
pub struct ComponentCache<'p> {
    calls: OnceCell<Box<Calls<'p>>>,
    scanned: Cell<bool>,
    independent: RefCell<BTreeMap<(ArmsId, bool), bool>>,
    #[cfg(test)]
    body_visits: Cell<usize>,
}

/// Reuse one call and outlet index for the plan during a host check.
pub struct Mounts<'p, const SELECT: u32 = { u32::MAX }> {
    pub(super) plan: &'p Plan,
    pub(super) components: Option<&'p ComponentCache<'p>>,
}

// A fill returns to its own definition with the same first-node requirement.
type Outlet = (ComponentDefsId, bool);
type Caller = (Option<NodesId>, Option<ArmsId>, Option<Outlet>, u32);

#[derive(Default)]
struct Branches {
    seen: BTreeSet<NodesId>,
    nodes: BTreeSet<(NodesId, Option<Outlet>)>,
    arms: BTreeSet<(ArmsId, Option<Outlet>, bool)>,
    waiting: BTreeMap<Outlet, Vec<Caller>>,
    stack: Vec<(Option<NodesId>, Option<ArmsId>, Option<Outlet>, bool, u32)>,
}

impl<'p> Mounts<'p, { u32::MAX }> {
    pub fn plan(&self) -> &'p Plan {
        self.plan
    }

    /// The ancestors of a declaration, following fills back to their own calls.
    pub fn ancestors(&self, node: &NodesRow) -> Vec<NodesId> {
        self.ancestors_until(node.parent, node.arm, None, |_, _, _| false)
    }

    /// Whether one mount reaches the page through allowed nodes, including the site itself.
    pub fn can_mount_through(&self, site: NodesId, allowed: impl Fn(NodesRow) -> bool) -> bool {
        self.walk(
            Some(site),
            None,
            None,
            |id, _, _| !allowed(self.plan.node(id)),
            None,
        )
    }

    /// A declaration can reach the same ancestor through a different parent.
    /// Keep the caller that supplies this particular attachment.
    pub fn mounts_under(&self, node: &NodesRow, parent: NodesId, ancestor: NodesId) -> bool {
        let through = |id| id == parent;
        let stop = |id, _, _| id == ancestor;
        self.ancestors_until(node.parent, node.arm, Some(&through), stop)
            .contains(&ancestor)
    }

    /// Visit each possible (child, parent, order) in child declaration order.
    /// The order belongs to the site that attaches the child to that parent.
    /// Several calls can attach one declaration to the same parent.
    pub fn visit_child_sites(&self, mut visit: impl FnMut(NodesId, NodesId, u32)) {
        let p = self.plan;
        for (i, n) in p.nodes.iter().enumerate() {
            let child = NodesId(i as u32);
            if let Some(parent) = n.parent {
                visit(child, parent, n.order);
            } else if n.arm.is_some() {
                self.ancestors_until(None, n.arm, None, |parent, order, _| {
                    visit(child, parent, order);
                    true
                });
            }
        }
    }
}

impl<'p, const SELECT: u32> Mounts<'p, SELECT> {
    /// The exclusive borrow keeps two plans from sharing a populated index.
    pub fn new(plan: &'p Plan, index: &'p mut ComponentCache<'p>) -> Self {
        Self {
            plan,
            components: Some(index),
        }
    }

    // Checking the mask only at construction leaves the parent walk in
    // products that hide text without mounting components.
    fn selected_cache(&self) -> Option<&'p ComponentCache<'p>> {
        self.components.filter(|_| SELECT & crate::COMPONENTS != 0)
    }

    pub(super) fn independent(&self, n: &NodesRow) -> bool {
        let p = self.plan;
        // A native caption owns its whole subtree, even through a wrapper.
        let allowed = |node: &NodesRow, nearest: bool| match NodeType::from_wire(node.node_type) {
            Some(NodeType::View | NodeType::ScrollView) => true,
            Some(NodeType::List | NodeType::Pressable | NodeType::Canvas) => !nearest,
            _ => false,
        };
        let mut site = *n;
        let mut nearest = true;
        while let Some(parent) = enclosing_row(p, &site) {
            site = p.node(parent);
            if !allowed(&site, nearest) {
                return false;
            }
            nearest = false;
        }
        if p.component_defs.is_empty() || site.arm.is_none() {
            return true;
        }
        let Some(cache) = self.selected_cache() else {
            return false;
        };
        let root = core::iter::successors(site.arm, |&a| p.region(p.arm(a).region).arm)
            .last()
            .unwrap();
        let mut roots = cache.independent.borrow_mut();
        *roots.entry((root, nearest)).or_insert_with(|| {
            let mut valid = true;
            let parents = self.ancestors_until(None, Some(root), None, |id, _, first| {
                valid &= allowed(&p.node(id), nearest && first);
                !valid
            });
            if !nearest || !parents.is_empty() {
                return valid;
            }
            // Leave a missing container in an ordinary region to the region check.
            self.page_region(root)
        })
    }

    fn page_region(&self, arm: ArmsId) -> bool {
        let p = self.plan;
        let region = p.arm(arm).region;
        let Some(calls) = self.selected_cache().and_then(|cache| cache.calls.get()) else {
            return !p.is_component_region(region);
        };
        let carriers = calls.carriers.get_or_init(|| p.component_regions());
        !carriers[region.0 as usize]
    }

    /// Only follow paths whose first mounted node passes the filter.
    /// The boundary sees the node, its attachment order and whether it
    /// starts this path. Include the first boundary on each accepted path.
    pub(super) fn ancestors_until(
        &self,
        start: Option<NodesId>,
        start_arm: Option<ArmsId>,
        first: Option<&dyn Fn(NodesId) -> bool>,
        boundary: impl FnMut(NodesId, u32, bool) -> bool,
    ) -> Vec<NodesId> {
        let mut out = Vec::new();
        self.walk(start, start_arm, first, boundary, Some(&mut out));
        out
    }

    // Without a collection, stop as soon as one path reaches the page.
    fn walk(
        &self,
        start: Option<NodesId>,
        start_arm: Option<ArmsId>,
        first: Option<&dyn Fn(NodesId) -> bool>,
        mut boundary: impl FnMut(NodesId, u32, bool) -> bool,
        mut out: Option<&mut Vec<NodesId>>,
    ) -> bool {
        let p = self.plan;
        // One lookup without fills can scan the calls without allocating an index.
        // A second lookup shares the index with every later one.
        let mut scan = None;
        // Plan validation bounds the local chain. Even empty collections
        // would link their cleanup in products without component calls.
        let cache = self.selected_cache();
        let mut storage;
        let mut paths = None;
        if cache.is_some() && !p.component_uses.is_empty() {
            storage = Branches::default();
            paths = Some(&mut storage);
        }
        let mut next = Some((start, start_arm, None, true, 0));
        while let Some((node, arm, path, pending, order)) =
            next.take().or_else(|| paths.as_mut()?.stack.pop())
        {
            if let Some(id) = node {
                let n = p.node(id);
                if pending && first.is_some_and(|accept| !accept(id)) {
                    continue;
                }
                if let Some(out) = &mut out {
                    if paths.as_mut().is_none_or(|b| b.seen.insert(id)) {
                        out.push(id);
                    }
                }
                if !boundary(id, order, pending)
                    && paths.as_mut().is_none_or(|b| b.nodes.insert((id, path)))
                {
                    next = Some((n.parent, n.arm, path, false, n.order));
                }
                continue;
            }
            let Some(arm) = arm else {
                if out.is_none() {
                    return true;
                }
                continue;
            };
            let key = (arm, path, pending);
            if paths.as_mut().is_some_and(|b| !b.arms.insert(key)) {
                continue;
            }
            let r = p.region(p.arm(arm).region);
            if r.parent.is_some() || r.arm.is_some() {
                next = Some((r.parent, r.arm, path, pending, r.order));
                continue;
            }
            if out.is_none() && self.page_region(arm) {
                return true;
            }
            let Some((branches, cache)) = paths.as_mut().zip(cache) else {
                break;
            };
            let stack = &mut branches.stack;
            if *scan.get_or_insert_with(|| {
                !cache.scanned.replace(true)
                    && (p.component_slots.is_empty()
                        || !p.component_use_frames.iter().any(|f| f.slot_arm.is_some()))
            }) {
                for u in &p.component_uses {
                    if p.component_def(u.def).arm == arm {
                        stack.push((u.parent, u.arm, None, pending, u.order));
                    }
                }
                continue;
            }
            if let Some(owner) = path.filter(|&(def, _)| p.component_def(def).arm == arm) {
                for &(parent, arm, outer, order) in &branches.waiting[&owner] {
                    stack.push((parent, arm, outer, pending, order));
                }
            }
            let calls = cache.calls.get_or_init(|| Calls::new(p));
            let Some(entries) = calls.entries.get(&arm) else {
                continue;
            };
            let follow =
                |u: &ComponentUsesRow| stack.push((u.parent, u.arm, path, pending, u.order));
            if let Some((owner, _)) = path {
                // Each fill returns to its own caller above. Only other linked
                // definitions can also forward this outlet through their body.
                let mut forwarding = calls.forwarding.borrow_mut();
                let callers = forwarding.entry((arm, owner)).or_insert_with(|| {
                    #[cfg(test)]
                    cache
                        .body_visits
                        .set(cache.body_visits.get() + entries.bodies.len());
                    entries
                        .bodies
                        .iter()
                        .filter_map(|&(u, linked)| {
                            (u.def != owner && linked && calls.carries(p, u.arm, owner))
                                .then_some(u)
                        })
                        .collect()
                });
                callers.iter().copied().for_each(follow);
            } else {
                entries.bodies.iter().map(|&(u, _)| u).for_each(follow);
            }
            for u in &entries.fills {
                if path.is_some_and(|(def, _)| !calls.carries(p, u.arm, def)) {
                    continue;
                }
                let definition = p.component_def(u.def).arm;
                let outlet = (u.def, pending);
                let uses = branches.waiting.entry(outlet).or_default();
                if uses.is_empty() {
                    for s in &calls.outlets[&u.def] {
                        if calls.carries(p, s.arm, u.def) {
                            stack.push((s.parent, s.arm, Some(outlet), pending, s.order));
                        }
                    }
                }
                uses.push((u.parent, u.arm, path, u.order));
                for remaining in [false, true] {
                    let key = (definition, Some(outlet), remaining);
                    if branches.arms.contains(&key) {
                        stack.push((u.parent, u.arm, path, remaining, u.order));
                    }
                }
            }
        }
        false
    }
}

#[cfg(test)]
#[path = "mounts_tests.rs"]
mod tests;
