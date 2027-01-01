//! Gives each view of a route room in the plan's tables, for `exact dev` (LLP 1243.001 D6). A row's
//! place in its table is its number in the page's scripts, markup and keys. An element added to one
//! view takes one of the filler rows behind that view, so the views after it keep their numbers.
//! The fillers stand in the arm of a settled condition that no page includes.
use super::*;
use contract_syntax::BinOp;

/// A view takes a multiple of these rows, or of an eighth of its size if that is more. One that
/// outgrows its rows moves the later views once. Few edits do that, since a larger view has more
/// room, and the fillers stay few beside the app's own rows.
const NODES: usize = 16;
const BINDINGS: usize = 4 * NODES;
const REGIONS: usize = 8;

#[derive(Clone, Copy)]
enum View {
    Outside,
    Group,
    Single,
}

pub(crate) struct ViewStart {
    rows: [usize; 3],
    outer: View,
}

#[derive(Clone, Copy)]
enum RouteRead {
    Value,
    Name,
    NamedPage,
}

pub(crate) struct Spacing {
    /// The router, and the derives and loop variables that read it.
    routed: BTreeMap<String, RouteRead>,
    view: View,
    filler: Option<(ArmsId, Code)>,
}

fn route_read(names: &BTreeMap<String, RouteRead>, e: &Expr) -> Option<RouteRead> {
    if let Expr::Ident(name, _) = e {
        return names.get(name).copied();
    }
    if !e
        .walk()
        .any(|e| matches!(e, Expr::Ident(name, _) if names.contains_key(name)))
    {
        return None;
    }
    let is_name = |e: &Expr| match e {
        Expr::Member(_, field, _) => field == "name",
        Expr::Ident(name, _) => matches!(names.get(name), Some(RouteRead::Name)),
        _ => false,
    };
    Some(match e {
        _ if is_name(e) => RouteRead::Name,
        Expr::Binary(BinOp::Eq, a, b, _)
            if (is_name(a) && matches!(**b, Expr::Str(..)))
                || (is_name(b) && matches!(**a, Expr::Str(..))) =>
        {
            RouteRead::NamedPage
        }
        _ => RouteRead::Value,
    })
}

impl Spacing {
    pub(crate) fn new(router: &str, root: &contract_syntax::Component) -> Self {
        let mut routed = BTreeMap::from([(router.to_owned(), RouteRead::Value)]);
        // A derive can read a later one.
        loop {
            let before = routed.len();
            for derive in &root.derives {
                if let Some(read) = route_read(&routed, &derive.expr) {
                    routed.insert(derive.name.to_string(), read);
                }
            }
            if routed.len() == before {
                break;
            }
        }
        Self {
            routed,
            view: View::Outside,
            filler: None,
        }
    }
}

impl Lowerer<'_> {
    pub(crate) fn match_view(&mut self, subject: &Expr) -> Option<ViewStart> {
        let spacing = self.spacing.as_ref()?;
        (matches!(spacing.view, View::Outside) && route_read(&spacing.routed, subject).is_some())
            .then(|| self.view_start())
    }

    pub(crate) fn conditional_view(&mut self, cond: &Expr, route_arm: bool) -> Option<ViewStart> {
        let spacing = self.spacing.as_ref()?;
        // The outer view's spare rows absorb edits to its conditions. Only a child
        // route or a named page within a group can load separately.
        if route_arm {
            return Some(self.view_start());
        }
        if matches!(spacing.view, View::Single) {
            return None;
        }
        match route_read(&spacing.routed, cond)? {
            RouteRead::NamedPage => Some(self.view_start()),
            _ if matches!(spacing.view, View::Outside) => Some(self.start(View::Group)),
            _ => None,
        }
    }

    /// Takes the variable of a loop over the router's entries for a read of the router. Returns
    /// whether it was none before.
    pub(crate) fn enter_entries(&mut self, var: &str, list: &Expr) -> bool {
        (self.spacing.as_mut()).is_some_and(|spacing| {
            if route_read(&spacing.routed, list).is_none() || spacing.routed.contains_key(var) {
                return false;
            }
            spacing.routed.insert(var.to_owned(), RouteRead::Value);
            true
        })
    }

    pub(crate) fn leave_entries(&mut self, var: &str) {
        if let Some(spacing) = &mut self.spacing {
            spacing.routed.remove(var);
        }
    }

    pub(crate) fn view_start(&mut self) -> ViewStart {
        self.start(View::Single)
    }

    fn start(&mut self, view: View) -> ViewStart {
        let outer = self.spacing.as_mut().map_or(View::Outside, |spacing| {
            std::mem::replace(&mut spacing.view, view)
        });
        let plan = self.b.plan();
        ViewStart {
            rows: [plan.nodes.len(), plan.bindings.len(), plan.regions.len()],
            outer,
        }
    }

    /// Fills the rows of the view that began at `start`.
    pub(crate) fn space_view(&mut self, start: ViewStart, span: Span) {
        let Some(spacing) = &mut self.spacing else {
            return;
        };
        spacing.view = start.outer;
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
        let [nodes, bindings, regions] = start.rows;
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
