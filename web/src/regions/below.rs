//! The views of other routes that a page draws as it starts (LLP 1191 D2.3).
//!
//! The router opens an address above the first route, and a loop over the visits draws those
//! below the top as well. The page cannot start before it has each view that it draws.
use super::data_arms::GROUP;
use crate::{census::Census, plan::Plan};
use exact_plan::{Opcode, RegionKind, RegionsId, RoutesRow};
use std::collections::BTreeMap;

pub(super) struct Below<'p, 'a> {
    plan: &'p Plan<'a>,
    census: &'p Census,
    /// The conditionals that draw a route's view for a visit of a loop, by the route's name, and
    /// whether that loop draws every tab.
    views: BTreeMap<&'p str, Vec<(RegionsId, bool)>>,
}

/// The routes on the stack of a page that its address opened: `route` and those below it.
pub(crate) fn opened_stack<'p>(plan: &'p Plan, route: usize) -> impl Iterator<Item = usize> + 'p {
    let parent = crate::routes::stack_parent(plan);
    let below = move |&at: &usize| match &plan.routes[at] {
        row if crate::routes::peer_tab(row).is_some() => None,
        row if row.notfound => crate::routes::first_root(plan),
        row => parent(row).map(|at| at as usize),
    };
    std::iter::successors(Some(route), below).take(plan.routes.len())
}

/// Whether a loop draws the visits below the top of a stack.
pub(crate) fn draws_stack(plan: &Plan) -> bool {
    let mut regions = (0..plan.regions.len() as u32).map(RegionsId);
    crate::active::reached(plan).stack
        || regions.any(|id| crate::route_scroll::visits(plan, id).is_some())
}

/// Whether a loop draws the visits of every tab. A tab panel waits for its tab.
pub(crate) fn every_tab(plan: &Plan) -> bool {
    let mut regions = (0..plan.regions.len() as u32).map(RegionsId);
    regions.any(|id| draws_every_tab(plan, id) == Some(true))
}

/// The same for one region, and none for a region that is no loop over visits.
fn draws_every_tab(plan: &Plan, id: RegionsId) -> Option<bool> {
    let tabs = crate::route_scroll::visits(plan, id)?;
    Some(tabs && !super::data_split::in_tab_panel(plan, id))
}

impl<'p, 'a> Below<'p, 'a> {
    pub(super) fn new(plan: &'p Plan<'a>, census: &'p Census) -> Self {
        let mut views: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for (id, row) in plan.regions.iter().enumerate() {
            let at = RegionsId(id as u32);
            // A test of the top visit alone reads no visit of a loop.
            let visit = |op: &exact_plan::bytecode::Instruction| match op.op {
                Opcode::LoadItem => true,
                Opcode::LoadDerive => plan.component_prop(op.args[0] as u32).is_some(),
                _ => false,
            };
            let target = census.route_targets.target(id, plan.routes.len());
            let Some(target) = target.filter(|_| {
                row.kind == RegionKind::When && plan.any_instruction(vec![row.subject], visit)
            }) else {
                continue;
            };
            // A component does not show which loop gives it the visit.
            let mut path = plan.arm_path(row.arm).map(|(_, region)| region);
            let tabs = path
                .find_map(|region| draws_every_tab(plan, region))
                .unwrap_or_else(|| every_tab(plan));
            let names = target.strip_prefix(GROUP).unwrap_or(&target);
            for route in &plan.routes {
                let name = plan.str(route.name);
                if names.split('+').any(|other| other == name) {
                    views.entry(name).or_default().push((at, tabs));
                }
            }
        }
        Self {
            plan,
            census,
            views,
        }
    }

    /// The routes, besides `route`, whose views the page at its address draws.
    pub(super) fn routes(&self, route: usize) -> Vec<&'p str> {
        let name = |row: &RoutesRow| self.plan.str(row.name);
        let stack = opened_stack(self.plan, route).skip(1);
        let stack = stack.map(|at| name(&self.plan.routes[at]));
        let tabs = self.roots().map(name);
        stack
            .filter(|name| self.draws(name, false))
            .chain(tabs.filter(|name| self.draws(name, true)))
            .collect()
    }

    /// The first routes of the tabs that every page draws.
    pub(super) fn drawn_roots(&self) -> impl Iterator<Item = &'p str> + '_ {
        let names = self.roots().map(|row| self.plan.str(row.name));
        names.filter(|name| self.draws(name, true))
    }

    /// The first route of each tab.
    fn roots(&self) -> impl Iterator<Item = &'p RoutesRow> {
        let parent = crate::routes::stack_parent(self.plan);
        let rows = self.plan.routes.iter();
        rows.filter(move |row| row.tab && parent(row).is_none())
    }

    /// Whether a loop draws the route's view, a loop over every tab if `tabs`. A covered pane can
    /// stay empty until its visit is on top.
    fn draws(&self, name: &str, tabs: bool) -> bool {
        let mut views = self.views.get(name).into_iter().flatten();
        views.any(|&(id, every_tab)| {
            let row = self.plan.region(id);
            let parent = crate::mode::dom_parent(self.plan, row.parent, row.arm);
            let mut panes = crate::mode::ancestry(self.plan, parent);
            (every_tab || !tabs)
                && !panes.any(|site| self.census.covered.contains(&(site.0 as usize)))
        })
    }

    /// The tabs that an address can name as the context of a page that is no tab, by their
    /// address. A page that draws every tab has their views already.
    pub(super) fn contexts(&self) -> BTreeMap<String, &'p str> {
        let mut pages = self.plan.routes.iter().filter(|row| !row.notfound);
        if !crate::routes::tab_contexts(self.plan) || pages.all(|row| row.tab) {
            return BTreeMap::new();
        }
        self.roots()
            .map(|row| (self.plan.str(row.pattern), self.plan.str(row.name)))
            .filter(|(_, name)| self.draws(name, false) && !self.draws(name, true))
            .map(|(pattern, name)| (exact_location::url::canonical(pattern), name))
            .collect()
    }
}
