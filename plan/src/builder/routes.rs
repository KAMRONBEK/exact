//! The routes of a plan and the policies declared on them.
use super::*;

impl PlanBuilder {
    /// One app-wide query declaration; the lowerer supplies the sorted set.
    pub fn query_param(&mut self, name: &str) {
        let name = self.str(name);
        self.plan.query_params.push(QueryParamsRow { name });
    }

    /// A route in declaration order. @ref LLP 1038 D2.
    pub fn route(
        &mut self,
        name: &str,
        pattern: &str,
        parent: Option<RoutesId>,
        tab: bool,
        notfound: bool,
    ) -> RoutesId {
        let name = self.str(name);
        let pattern = self.str(pattern);
        self.plan.routes.push(RoutesRow {
            name,
            pattern,
            parent,
            tab,
            notfound,
            render: RenderPolicy::Client,
            activate: ActivatePolicy::Inferred,
            paint: PaintPolicy::Settled,
            pages: StrId(0),
            pages_args: Bytes { offset: 0, len: 0 },
            presentation: RoutePresentation::Push,
            detents: StrId(0),
        });
        let id = RoutesId(self.plan.routes.len() as u32 - 1);
        self.plan.routes[id.0 as usize].pages = self.str("");
        self.plan.routes[id.0 as usize].pages_args = self.no_data();
        self.plan.routes[id.0 as usize].detents = self.str("");
        id
    }

    /// Set a route's presentation and optional comma-separated static sheet detents (`LLP 1209` D2/D3).
    pub fn set_route_presentation(
        &mut self,
        id: RoutesId,
        presentation: RoutePresentation,
        detents: &str,
    ) {
        let detents = self.str(detents);
        let row = &mut self.plan.routes[id.0 as usize];
        row.presentation = presentation;
        row.detents = detents;
    }

    /// Declare one route-scoped typed path or query parameter (`LLP 1209` D2/D4).
    #[allow(clippy::too_many_arguments)]
    pub fn route_param(
        &mut self,
        route: RoutesId,
        name: &str,
        is_query: bool,
        kind: RouteParamKind,
        identity: bool,
        required: bool,
        default_value: &str,
        enum_values: &str,
    ) -> RouteParamsId {
        let name = self.str(name);
        let default_value = self.str(default_value);
        let enum_values = self.str(enum_values);
        self.plan.route_params.push(RouteParamsRow {
            route,
            name,
            is_query,
            kind,
            identity,
            required,
            default_value,
            enum_values,
        });
        RouteParamsId(self.plan.route_params.len() as u32 - 1)
    }

    /// Declare one static acyclic single-hop redirect rule (`LLP 1209` D1/D2/D4).
    pub fn redirect(
        &mut self,
        from_pattern: &str,
        to_route: RoutesId,
        param_map: &str,
        status: u32,
    ) -> RedirectsId {
        let from_pattern = self.str(from_pattern);
        let param_map = self.str(param_map);
        self.plan.redirects.push(RedirectsRow {
            from_pattern,
            to_route,
            param_map,
            status,
        });
        RedirectsId(self.plan.redirects.len() as u32 - 1)
    }

    /// Declare one route guard (`when <pred> else redirect <target>`, `LLP 1212`, `LLP 1212.001`).
    pub fn route_guard(
        &mut self,
        route: RoutesId,
        predicate: Code,
        redirect_to: RoutesId,
        slot_name: &str,
    ) -> RouteGuardsId {
        self.route_guard_full(route, predicate, redirect_to, slot_name, &[], "", None)
    }

    /// Declare one route guard with optional settled-guard resource dependencies,
    /// `pending=` component name, and synthesized `@route_hold` slot (`LLP 1212.001` D2).
    #[allow(clippy::too_many_arguments)]
    pub fn route_guard_full(
        &mut self,
        route: RoutesId,
        predicate: Code,
        redirect_to: RoutesId,
        slot_name: &str,
        resource_indices: &[u32],
        pending_component: &str,
        hold_slot: Option<SlotsId>,
    ) -> RouteGuardsId {
        let slot_name = self.str(slot_name);
        let pending_component = self.str(pending_component);
        let res_str = resource_indices
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let resources = self.str(&res_str);
        self.plan.route_guards.push(RouteGuardsRow {
            route,
            predicate,
            redirect_to,
            slot_name,
            resources,
            pending_component,
            hold_slot,
        });
        RouteGuardsId(self.plan.route_guards.len() as u32 - 1)
    }

    /// Declare an adaptive split column on a parent route (`LLP 1212.000` D2).
    pub fn route_split(&mut self, route: RoutesId, width: u32, min_width: u32) -> RouteSplitsId {
        self.route_split_bounds(route, width, min_width, 0, 0)
    }

    /// Declare an adaptive split column with optional user-resizable pane bounds (`LLP 1212.002` D2).
    pub fn route_split_bounds(
        &mut self,
        route: RoutesId,
        width: u32,
        min_width: u32,
        min_pane: u32,
        max_pane: u32,
    ) -> RouteSplitsId {
        self.plan.route_splits.push(RouteSplitsRow {
            route,
            width,
            min_width,
            min_pane,
            max_pane,
        });
        RouteSplitsId(self.plan.route_splits.len() as u32 - 1)
    }

    /// Declare a non-default inbound window targeting policy on a route (`LLP 1212.000` D3).
    pub fn route_window(&mut self, route: RoutesId, policy: u32) -> RouteWindowsId {
        self.plan
            .route_windows
            .push(RouteWindowsRow { route, policy });
        RouteWindowsId(self.plan.route_windows.len() as u32 - 1)
    }

    /// The source that lists a parameterized route's pages, with its
    /// arguments (LLP 1048.000 D2).
    pub fn set_route_pages(&mut self, id: RoutesId, source: &str, args: &[Value]) {
        let source = self.str(source);
        let args = self.data(&Value::list(args.to_vec()));
        let row = &mut self.plan.routes[id.0 as usize];
        row.pages = source;
        row.pages_args = args;
    }

    /// A route's declared render, activation and first-paint policies (LLP
    /// 1048.003 D5, LLP 1048.005); a route declares none is `client`,
    /// activation inferred, painted settled.
    pub fn set_route_policy(
        &mut self,
        id: RoutesId,
        render: RenderPolicy,
        activate: ActivatePolicy,
        paint: PaintPolicy,
    ) {
        let row = &mut self.plan.routes[id.0 as usize];
        row.render = render;
        row.activate = activate;
        row.paint = paint;
    }

    /// The root slot filled with the launch location. @ref LLP 1038 D2/D5.
    pub fn set_router(&mut self, slot: SlotsId) {
        self.plan.router = Some(slot);
    }
}
