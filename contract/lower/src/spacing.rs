//! Gives each view of a route room in the plan's tables, for `exact dev` (LLP 1243.001 D6). A row's
//! place in its table is its number in the page's scripts, markup and keys. An element added to one
//! view takes one of the filler rows behind that view, so the views after it keep their numbers.
//! The fillers stand in the arm of a settled condition that no page includes.
use super::*;

/// A view takes a multiple of these rows, or of an eighth of its size if that is more. One that
/// outgrows its rows moves the later views once. Few edits do that, since a larger view has more
/// room, and the fillers stay few beside the app's own rows.
const NODES: usize = 16;
const BINDINGS: usize = 4 * NODES;
const REGIONS: usize = 8;

/// The lengths of the tables of nodes, bindings and regions where a view starts.
#[derive(Clone, Copy)]
pub(crate) struct ViewStart([usize; 3]);

pub(crate) struct Spacing {
    /// The router, and the derives and loop variables that read it.
    routed: BTreeSet<String>,
    filler: Option<(ArmsId, Code)>,
}

fn reads(names: &BTreeSet<String>, e: &Expr) -> bool {
    (e.walk()).any(|e| matches!(e, Expr::Ident(name, _) if names.contains(name.as_str())))
}

impl Spacing {
    pub(crate) fn new(router: &str, root: &contract_syntax::Component) -> Self {
        let mut routed = BTreeSet::from([router.to_owned()]);
        // A derive can read a later one.
        loop {
            let before = routed.len();
            for derive in &root.derives {
                if reads(&routed, &derive.expr) {
                    routed.insert(derive.name.to_string());
                }
            }
            if routed.len() == before {
                break;
            }
        }
        Self {
            routed,
            filler: None,
        }
    }
}

impl Lowerer<'_> {
    /// Whether the arms of a condition are views, which [`Lowerer::space_view`] gives their room.
    pub(crate) fn selects_view(&self, cond: &Expr) -> bool {
        (self.spacing.as_ref()).is_some_and(|spacing| reads(&spacing.routed, cond))
    }

    /// Takes the variable of a loop over the router's entries for a read of the router. Returns
    /// whether it was none before.
    pub(crate) fn enter_entries(&mut self, var: &str, list: &Expr) -> bool {
        (self.spacing.as_mut()).is_some_and(|spacing| {
            reads(&spacing.routed, list) && spacing.routed.insert(var.to_owned())
        })
    }

    pub(crate) fn leave_entries(&mut self, var: &str) {
        if let Some(spacing) = &mut self.spacing {
            spacing.routed.remove(var);
        }
    }

    pub(crate) fn view_start(&self) -> ViewStart {
        let plan = self.b.plan();
        ViewStart([plan.nodes.len(), plan.bindings.len(), plan.regions.len()])
    }

    /// Fills the rows of the view that began at `start`.
    pub(crate) fn space_view(&mut self, start: ViewStart, span: Span) {
        let Some(spacing) = &self.spacing else {
            return;
        };
        let (filler, never) = match spacing.filler {
            Some(filler) => filler,
            None => {
                let never = self.b.guard(false);
                self.derive_site("@filler".into(), span, 0);
                let filler = (self.filler_region(None, never, span), never);
                self.spacing.as_mut().expect("spaced views").filler = Some(filler);
                filler
            }
        };
        let ViewStart([nodes, bindings, regions]) = start;
        let room = |used: usize, least: usize| {
            let step = least.max(used.next_power_of_two() / 8);
            used.max(1).next_multiple_of(step) - used
        };
        for _ in 0..room(self.b.plan().regions.len() - regions, REGIONS) {
            self.filler_region(Some(filler), never, span);
        }
        // One filler node at least, for the bindings.
        let nodes = 1 + room(self.b.plan().nodes.len() + 1 - nodes, NODES);
        let bindings = room(self.b.plan().bindings.len() - bindings, BINDINGS);
        let expr = self.b.constant(&Value::str(""));
        for n in 0..nodes {
            let count = if n == 0 { bindings } else { 0 };
            let bindings = vec![
                BindingsRow {
                    kind: BindingKind::Prop,
                    id: exact_kernel_style::PropId::TestId as u16,
                    expr,
                    written: false,
                };
                count
            ];
            let node = NodeType::View as u8;
            self.b
                .node(node, None, Some(filler), n as u32, &bindings, &[], None);
            if let Some(sites) = &mut self.sites {
                let site = sites::node_site(span, 0, None, None, &[], &[], Vec::new());
                sites.nodes.push(site);
            }
        }
    }

    fn filler_region(&mut self, arm: Option<ArmsId>, never: Code, span: Span) -> ArmsId {
        let unit = self.b.constant(&Value::Unit);
        let order = self.b.plan().regions.len() as u32;
        let (_, arms) = (self.b).region(
            exact_plan::RegionKind::When,
            None,
            arm,
            order,
            never,
            unit,
            2,
        );
        if let Some(sites) = &mut self.sites {
            sites.region(0, span, None);
        }
        arms[0]
    }
}

#[cfg(test)]
#[path = "spacing_tests.rs"]
mod tests;
