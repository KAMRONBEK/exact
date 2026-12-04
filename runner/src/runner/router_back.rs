//! Native Back targets and commits (LLP 1115 D5, LLP 1115.001 D6).
use super::*;

/// Android Back destination from the root of another declared tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabBackTarget {
    /// The selected visit at that tab's root.
    pub from: u64,
    /// The first declared tab's name.
    pub tab: String,
    /// The first tab's retained top URL, or its root URL if unopened.
    pub location: String,
}

pub(super) struct TabBack {
    pub(super) location: String,
    pub(super) selection: Value,
    /// Pure `go(r, location)` results returned during the `navigate` action
    /// for an equivalent router; assigning one commits `selection` instead so
    /// `go` keeps its pure LLP 1038 value inside expressions.
    pub(super) returns: RefCell<Vec<Value>>,
}

/// The first declared tab's target when `router` sits at the root of another tab.
pub(super) fn tab_back_target(
    first: &exact_route::Route,
    router: &Router,
) -> Option<TabBackTarget> {
    let [top] = exact_route::stack(router) else {
        return None;
    };
    if router.tab == first.name {
        return None;
    }
    let location = router
        .tabs
        .iter()
        .find(|t| t.name == first.name)
        .map_or_else(
            || exact_route::canonical(&first.pattern),
            |t| t.stack.last().expect("retained tab has a root").url.clone(),
        );
    Some(TabBackTarget {
        from: top.id,
        tab: first.name.clone(),
        location,
    })
}

impl<D: DataSource> Runner<D> {
    /// The location of the visit beneath visit `id` on the stack that holds
    /// it, or `None` (no router, no such visit, or a stack's root). A host's
    /// own Back for a route with no authored Back control delivers it to the
    /// navigation root's `navigate`, as the web's history Back does (LLP
    /// 1115 D5; LLP 1038 D11 as amended 2026-10-03).
    pub fn location_beneath(&self, id: u64) -> Option<String> {
        let (_, router) = self.carry_router()?;
        router.tabs.iter().find_map(|tab| {
            let at = tab.stack.iter().position(|e| e.id == id)?;
            at.checked_sub(1).map(|below| tab.stack[below].url.clone())
        })
    }

    /// Where the platform's own Back goes from the selected visit, or
    /// `None` (no router, or the stack's root): the location of the visit
    /// beneath the selected stack's top, without its fragment, as
    /// [`Runner::location_beneath`] gives it. A host asks it for a
    /// navigation root with no routes that hears `navigate`, whose Back
    /// steps the router's visits as a browser steps session history (LLP
    /// 1115.000 D5.5).
    pub fn location_behind(&self) -> Option<String> {
        let (_, router) = self.carry_router()?;
        let stack = exact_route::stack(&router);
        stack
            .len()
            .checked_sub(2)
            .map(|below| stack[below].url.clone())
    }

    /// Android's cached start-destination Back target for declared tabs (LLP 1115.001 D6).
    /// `None` without declared tabs, on the first declared tab, or above a tab's root.
    pub fn tab_back_target(&self) -> Option<&TabBackTarget> {
        self.router.as_deref()?.tab_back_target()
    }

    /// The platform's own Back from the selected visit `id`, for a route
    /// with no authored Back control under a navigation root with no
    /// `navigate` handler (LLP 1115 D5): the router's `back`, written by the
    /// runner as one commit of its own, as the app's `nav = back(nav)`
    /// would be — journaled as `host back`, refused like any commit. `None`
    /// (nothing done) without a router, or when `id` is not the selected
    /// top or is its stack's root: a Back the app already took, or one
    /// with nowhere to go.
    pub fn host_back(&mut self, id: u64) -> Result<Option<CommitReceipt>, RunnerError> {
        let Some(context) = self.router.as_deref() else {
            return Ok(None);
        };
        let slot = context.slot().0 as usize;
        let current = self.slots[slot].clone();
        let Some(router) = context.read(&current) else {
            return Ok(None);
        };
        if exact_route::top(&router).map(|e| e.id) != Some(id) || exact_route::depth(&router) < 2 {
            return Ok(None);
        }
        let Some(next) = context.call(&self.plan, Stdlib::Back, &[current]) else {
            return Ok(None);
        };
        self.host_commit(slot, next, "host back")
    }

    /// Complete a platform Back-history jump in one commit. Both endpoints are
    /// visit identities: repeated URLs must retain the visit UIKit selected.
    /// A stale source or a destination outside the selected stack does nothing.
    pub fn host_back_to(
        &mut self,
        source: u64,
        destination: u64,
    ) -> Result<Option<CommitReceipt>, RunnerError> {
        let Some(context) = self.router.as_deref() else {
            return Ok(None);
        };
        let slot = context.slot().0 as usize;
        let Some(next) = context.back_to(&self.slots[slot], source, destination) else {
            return Ok(None);
        };
        self.host_commit(slot, next, "host back to")
    }

    /// Android Back from another declared tab's root (LLP 1115.001 D6).
    /// Delivers the first tab's retained top URL (or root URL if unopened) to
    /// `root`'s `navigate` handler, or applies `select` directly when `root`
    /// has no app `navigate` handler.
    pub(in crate::runner) fn host_tab_back(
        &mut self,
        root: ViewId,
        from: u64,
    ) -> Result<Option<CommitReceipt>, RunnerError> {
        let Some(context) = self.router.as_deref() else {
            return Ok(None);
        };
        let Some(target) = context.tab_back_target() else {
            return Ok(None);
        };
        if target.from != from {
            return Ok(None);
        }
        let (node, _) = self.find(root).ok_or(RunnerError::UnknownView(root))?;
        let is_webview = self
            .kernel
            .node(root)
            .is_some_and(|n| n.node_type == exact_kernel::NodeType::WebView);
        let navigate = (!is_webview)
            .then(|| {
                self.plan
                    .node(node)
                    .handlers
                    .iter()
                    .map(|handler| self.plan.handler(handler))
                    .find(|handler| handler.event == EventKind::Navigate)
                    .map(|handler| self.plan.action(handler.action).params.len > handler.args.len)
            })
            .flatten();
        let slot = context.slot().0 as usize;
        let current = &self.slots[slot];
        let location = target.location.clone();
        let next = context
            .call(
                &self.plan,
                Stdlib::Select,
                &[current.clone(), Value::str(&target.tab)],
            )
            .expect("checked router accepts select");
        if crate::compare::same(current, &next) {
            self.log_router_refusals();
            return Ok(None);
        }
        if let Some(takes_location) = navigate {
            if takes_location {
                self.router
                    .as_mut()
                    .unwrap()
                    .begin_tab_back(&location, next);
            }
            let result = self.dispatch(root, Event::Navigate(location));
            if takes_location {
                self.router.as_mut().unwrap().take_tab_back(None);
            }
            return result.map(Some);
        }
        self.host_commit(slot, next, "host back to first tab")
    }
}
