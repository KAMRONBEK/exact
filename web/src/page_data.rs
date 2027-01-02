//! The live data that each document of a site without client navigation reads.
//!
//! A link between such documents loads the next one, so a page needs no source, action or
//! runtime that only another page uses. Each document is projected from a plan that holds
//! its own route's view, and the resources and mutations that this view reaches.
use crate::plan::Plan;
use crate::regions;
use exact_kernel_style::{NodeType, PropId};
use exact_plan::{
    bytecode::{instructions, Instruction},
    BindingKind, Code, Opcode, Operand,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

/// The rows that the code of one page can reach, by their index in the app's plan.
#[derive(Default)]
struct Reads {
    resources: BTreeSet<u32>,
    mutations: BTreeSet<u32>,
    /// The names of the sources that those rows and the page's sends request.
    sources: BTreeSet<String>,
}

/// The resource indices reached by a page under `arms` (or the whole plan when `None`).
pub(crate) fn reached_resource_ids(
    plan: &Plan,
    arms: Option<BTreeMap<u32, usize>>,
) -> BTreeSet<u32> {
    let mut view = plan.selection();
    if let Some(arms) = arms {
        view.facts.route_arms = Some(arms).into();
    }
    Reads::of(&view).resources
}

/// The resource source names reached by a page under `arms` (or the whole plan when `None`).
pub(crate) fn reached_resource_sources(
    plan: &Plan,
    arms: Option<BTreeMap<u32, usize>>,
) -> BTreeSet<String> {
    reached_resource_ids(plan, arms)
        .into_iter()
        .map(|id| plan.str(plan.resources[id as usize].source).to_owned())
        .collect()
}

type Arms = BTreeMap<u32, usize>;

pub(crate) struct Selected(Vec<Option<Selection>>);

enum Selection {
    Once(Arms),
    Shared(Rc<Data>),
}

pub(crate) struct Data {
    raw: exact_plan::Plan,
    sources: BTreeSet<String>,
    view: Arc<crate::plan::ViewIndex>,
}

/// How one page is published.
pub(crate) struct Page<'a> {
    pub(crate) plan: Plan<'a>,
    pub(crate) live: bool,
    pub(crate) turn_candidate: bool,
    pub(crate) single_session: bool,
}

/// Whether each document of the app selects its own data.
pub(crate) fn enabled(plan: &Plan, shared: &crate::route_documents::Shared<'_>) -> bool {
    shared.base_live
        && !shared.routed
        && !shared.options.development
        && plan.router.is_some()
        && !(plan.resources.is_empty() && plan.mutations.is_empty())
}

impl Selected {
    pub(crate) fn new(plan: &Plan, documents: &[(String, String)], total: usize) -> Self {
        // A worker or a retry can see only some documents. Its selections must not populate
        // the cache that the final accounting reads for the whole site.
        let subset;
        let routes = if documents.len() < total {
            subset = regions::document_selections(plan, documents);
            &subset[..]
        } else {
            regions::route_selections(plan, documents)
        };
        // A selection can serve several route names or several URLs of one route.
        // Keep a plan only when another document will use it.
        let mut counts = HashMap::new();
        for (url, _) in documents {
            let route = plan
                .route_pattern(url)
                .or_else(|| plan.route_index().fallback());
            if let Some(arms) = route.and_then(|id| routes[id].as_ref()) {
                *counts.entry(arms).or_insert(0) += 1;
            }
        }
        let mut shared = HashMap::new();
        let mut select = |arms: &Arms| {
            if counts[arms] == 1 {
                Selection::Once(arms.clone())
            } else {
                let data = shared
                    .entry(arms.clone())
                    .or_insert_with(|| Rc::new(Data::new(plan, arms)));
                Selection::Shared(data.clone())
            }
        };
        Self(
            routes
                .iter()
                .map(|arms| arms.as_ref().map(&mut select))
                .collect(),
        )
    }

    pub(crate) fn single(&self, plan: &Plan, route: usize) -> Option<Data> {
        match self.0[route].as_ref()? {
            Selection::Once(arms) => Some(Data::new(plan, arms)),
            Selection::Shared(_) => None,
        }
    }

    pub(crate) fn pages<'a>(
        &'a self,
        app: &Plan<'a>,
        shared: &crate::route_documents::Shared<'_>,
        census: &crate::census::Census,
    ) -> Vec<Option<Box<Page<'a>>>> {
        self.0
            .iter()
            .map(|selection| match selection {
                Some(Selection::Shared(data)) => Some(Box::new(data.page(app, shared, census))),
                _ => None,
            })
            .collect()
    }
}

impl Data {
    fn new(plan: &Plan, arms: &Arms) -> Self {
        let mut view = plan.selection();
        view.facts.route_arms = Some(arms.clone()).into();
        let reads = Reads::of(&view);
        Self {
            raw: reads.keep(&view),
            sources: reads.sources,
            view: plan.facts.view.of_page(),
        }
    }

    pub(crate) fn page<'a>(
        &'a self,
        app: &Plan<'a>,
        shared: &crate::route_documents::Shared<'_>,
        census: &crate::census::Census,
    ) -> Page<'a> {
        let plan = reading(app, self);
        Page {
            live: shared.runtime.page_live(&plan, false),
            turn_candidate: shared.runtime.turn_candidate(&plan),
            single_session: crate::tx_opt::release_single_session(
                &plan,
                shared.options,
                census,
                false,
            ),
            plan,
        }
    }
}

/// An instruction that names a resource or a mutation, by the table it indexes.
fn row(op: &Instruction) -> Option<(&'static str, u32)> {
    match op.op.operands().first() {
        Some(Operand::Idx(table @ ("resources" | "mutations"))) => Some((table, op.args[0] as u32)),
        _ => None,
    }
}

impl Reads {
    fn of(view: &Plan) -> Self {
        let mut codes = regions::codes_with_timer_actions(view);
        codes.extend(view.all_timer_codes());
        for (_, node) in view.view_nodes() {
            if regions::emitted_node(view, &node) {
                codes.extend(crate::drawing::codes(view, &node));
            }
        }
        codes.extend(view.external_actions().map(|id| view.action(id).body));
        let returns = |t: &exact_plan::ToolsRow| [t.returns, t.fails, t.available];
        let derives = view.tools.iter().flat_map(returns).flatten();
        codes.extend(derives.map(|id| view.derive(id).body));

        let mut reads = Self::default();
        // The actions of a stream change slots that a page may show without naming the stream. One
        // that also runs a command or sends belongs to every page.
        let mut streams = Vec::new();
        for (id, row) in view.resources.iter().enumerate() {
            let actions = view.facts.replies.stream_actions(row.name);
            let bodies = actions.map(|id| view.action(id).body).collect::<Vec<_>>();
            let acts = |op: &Instruction| matches!(op.op, Opcode::Command | Opcode::Send);
            if view.any_instruction(bodies.clone(), acts) {
                reads.resource(view, id as u32, &mut codes);
            }
            streams.push(crate::active::stores(view, bodies, false));
        }
        crate::active::visit(view, codes, |ops, pending| {
            for op in ops {
                match row(op) {
                    Some(("resources", id)) => reads.resource(view, id, pending),
                    Some((_, id)) if reads.mutations.insert(id) => pending.extend(
                        view.mutation_arms(id as usize)
                            .map(|action| view.action(action).body),
                    ),
                    _ => {}
                }
                match op.op {
                    Opcode::LoadSlot => {
                        let slot = op.args[0] as u32;
                        pending.push(view.slots[slot as usize].init);
                        for (id, writes) in streams.iter().enumerate() {
                            if writes.contains(&slot) {
                                reads.resource(view, id as u32, pending);
                            }
                        }
                    }
                    Opcode::Send => {
                        let source = view.str(exact_plan::StrId(op.args[1] as u32));
                        reads.sources.insert(source.to_owned());
                        // A message goes out on the connection of the stream that it names.
                        let socket = (view.fetches.iter()).find(|row| {
                            view.str(row.method) == contract_syntax::SourceForm::Socket.word()
                                && view.str(view.sources[row.source.0 as usize].name) == source
                        });
                        for (id, row) in view.resources.iter().enumerate() {
                            if socket.is_some_and(|socket| socket.url == row.source) {
                                reads.resource(view, id as u32, pending);
                            }
                        }
                    }
                    _ => {}
                }
            }
        });
        reads
    }

    fn resource(&mut self, plan: &Plan, id: u32, pending: &mut Vec<Code>) {
        if !self.resources.insert(id) {
            return;
        }
        let row = &plan.resources[id as usize];
        self.sources.insert(plan.str(row.source).to_owned());
        let actions = plan.facts.replies.stream_actions(row.name);
        pending.extend(actions.map(|action| plan.action(action).body));
        pending.extend(crate::active::resource_inputs(plan, row));
        if let Some(placeholder) = row.placeholder {
            self.resource(plan, placeholder.0, pending);
        }
    }

    /// The app's plan with only these rows and the nodes of the selected view. Code that names
    /// another row belongs to another page. It becomes a constant, so that no scan of the whole
    /// plan follows it.
    fn keep(&self, plan: &Plan) -> exact_plan::Plan {
        #[cfg(test)]
        crate::census::record_visit(&plan.facts.publication_work.data_plans);
        let mut page = exact_plan::Plan::clone(plan);
        let mut asm = exact_plan::asm::Asm::new();
        asm.bool(false).simple(Opcode::Return);
        let nothing = asm.finish();
        let mut bytes = page.code_bytes().into_owned();
        let constant = Code {
            offset: bytes.len() as u32,
            len: nothing.len() as u32,
        };
        bytes.extend(nothing);

        // Some scans read the whole table, so the rows of an absent node go too.
        let mut bound = BTreeSet::new();
        for node in page.nodes.to_mut() {
            if regions::emitted_node(plan, node) {
                bound.extend(node.bindings.iter().map(|id| id.0 as usize));
            } else {
                node.node_type = NodeType::View as u8;
                node.bindings.len = 0;
                node.handlers.len = 0;
                node.surface = None;
            }
        }
        for look in &mut page.looks {
            if regions::emitted_node(plan, &plan.node(look.node)) {
                bound.extend(look.bindings.iter().map(|id| id.0 as usize));
            } else {
                look.bindings.len = 0;
            }
        }
        for (id, binding) in page.bindings.to_mut().iter_mut().enumerate() {
            if !bound.contains(&id) {
                binding.kind = BindingKind::Prop;
                binding.id = PropId::TestId as u16;
                binding.expr = constant;
            }
        }

        let number =
            |ids: &BTreeSet<u32>| -> HashMap<u32, u32> { ids.iter().copied().zip(0..).collect() };
        let (resources, mutations) = (number(&self.resources), number(&self.mutations));

        let mut kept = HashMap::from([(constant, true)]);
        page.each_code_mut(&mut |code| {
            let own = *code;
            let keeps = *kept.entry(own).or_insert_with(|| {
                let body = plan.code(own);
                let rows = || {
                    instructions(body).flatten().filter_map(|op| {
                        let (table, id) = row(&op)?;
                        let ids = if table == "resources" {
                            &resources
                        } else {
                            &mutations
                        };
                        Some((own.offset as usize + op.pc + 1, ids.get(&id)))
                    })
                };
                let keeps = rows().all(|(_, id)| id.is_some());
                if keeps {
                    for (at, id) in rows() {
                        bytes[at..at + 4].copy_from_slice(&id.unwrap().to_le_bytes());
                    }
                }
                keeps
            });
            if !keeps {
                *code = constant;
            }
        });
        page.replace_code(bytes);

        let resource = |id: &mut exact_plan::ResourcesId| match resources.get(&id.0) {
            Some(&new) => {
                id.0 = new;
                true
            }
            None => false,
        };
        let mutation = |id: &mut exact_plan::MutationsId| match mutations.get(&id.0) {
            Some(&new) => {
                id.0 = new;
                true
            }
            None => false,
        };
        let mut ids = 0..;
        page.resources
            .retain(|_| self.resources.contains(&ids.next().unwrap()));
        for row in &mut page.resources {
            if let Some(id) = &mut row.placeholder {
                resource(id);
            }
        }
        page.resource_pages
            .retain_mut(|row| resource(&mut row.resource));
        page.visit_inputs
            .retain_mut(|row| resource(&mut row.resource));

        let mut ids = 0..;
        page.mutations
            .retain(|_| self.mutations.contains(&ids.next().unwrap()));
        let refreshes = std::mem::take(&mut page.mutation_refreshes);
        for row in &mut page.mutations {
            let start = page.mutation_refreshes.len() as u32;
            let own = &refreshes[row.refreshes.start as usize..][..row.refreshes.len as usize];
            page.mutation_refreshes.extend(
                own.iter()
                    .cloned()
                    .filter_map(|mut row| resource(&mut row.resource).then_some(row)),
            );
            row.refreshes.start = start;
            row.refreshes.len = page.mutation_refreshes.len() as u32 - start;
        }
        page.mutation_failures
            .retain_mut(|row| mutation(&mut row.mutation));
        page.send_keys.retain_mut(|row| mutation(&mut row.mutation));

        let requested = |id: exact_plan::SourcesId| {
            self.sources
                .contains(plan.str(plan.sources[id.0 as usize].name))
        };
        page.fetches.retain(|row| requested(row.source));
        page.lives.retain(|row| requested(row.source));
        page.timeouts.retain(|row| requested(row.source));
        page.refusals.retain(|row| requested(row.source));
        page.skipped_lists
            .retain(|row| row.source.is_none_or(&requested));
        page
    }
}

/// The same app over a page's own rows. What a scan of the app's rows found is found again.
fn reading<'a>(app: &Plan<'a>, data: &'a Data) -> Plan<'a> {
    let Data { raw, sources, view } = data;
    let mut facts = app.facts.worker()();
    facts.view = view.clone();
    let mut plan = Plan::with_facts(raw, facts);
    plan.event_fields = app.event_fields;
    plan.expansions = app.expansions;
    plan.moved = app.moved;
    plan.router_cache = app.router_cache;
    plan.locations = app.locations;
    plan.facts.replies.select(&Plan::new(raw));
    plan.facts.app_module.select(sources);
    plan
}

#[cfg(test)]
#[path = "page_data_tests.rs"]
mod tests;
