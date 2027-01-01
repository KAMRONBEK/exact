//! The routing tables of a plan: built once, shared by the threads that project its documents.
use super::*;
use std::sync::PoisonError;

/// The arm that a route selects in each region, if a route is selected.
#[derive(Default)]
pub(crate) struct RouteArms {
    arms: Option<BTreeMap<u32, usize>>,
    /// The arms that `regions::included` accepts. A new selection starts without them.
    pub(crate) included: OnceCell<Vec<bool>>,
    /// What the calls in those arms pass to each component prop, by the prop's derive.
    pub(crate) arguments: OnceCell<BTreeMap<u32, Vec<exact_plan::Code>>>,
}

impl From<Option<BTreeMap<u32, usize>>> for RouteArms {
    fn from(arms: Option<BTreeMap<u32, usize>>) -> Self {
        Self {
            arms,
            included: OnceCell::new(),
            arguments: OnceCell::new(),
        }
    }
}

impl std::ops::Deref for RouteArms {
    type Target = Option<BTreeMap<u32, usize>>;
    fn deref(&self) -> &Self::Target {
        &self.arms
    }
}

#[derive(Default)]
pub(crate) struct RouterCache {
    key: Option<[u8; 32]>,
    routes: OnceCell<Result<Option<Rc<Routes>>, String>>,
}

impl RouterCache {
    pub(crate) fn for_publication(&mut self, key: [u8; 32]) -> &Self {
        if self.key != Some(key) {
            self.key = Some(key);
            self.routes.take();
        }
        self
    }
}

/// Checked tables shared by all projection threads.
pub(crate) struct SharedRouting {
    pub(crate) routes: Result<Option<Arc<RouteTables>>, String>,
    pub(crate) index: Arc<IndexTables>,
}

impl SharedRouting {
    /// A router cache over the shared tables, with reading caches of its own.
    pub(crate) fn router_cache(&self) -> RouterCache {
        let routes = self
            .routes
            .clone()
            .map(|tables| tables.map(|tables| Rc::new(Routes::sharing(tables))));
        RouterCache {
            key: None,
            routes: routes.into(),
        }
    }

    /// A plan index over the shared tables, with evaluation caches of its own.
    pub(crate) fn index(&self) -> OnceCell<Rc<PlanIndex>> {
        Rc::new(PlanIndex::sharing(self.index.clone())).into()
    }
}

impl Plan<'_> {
    /// The outlet draws the editor and a one-entry slice of the same stack
    /// beside it. Its first branch names the editor even when the outer
    /// condition also admits a field opened without that editor (LLP 1212 D2).
    pub(crate) fn visit_group(&self, arm: ArmsId) -> Option<(StrId, RegionsId)> {
        use Opcode::{
            Add, Call, Eq, Field, Jump, JumpIfFalse, LoadIndex, LoadItem, LoadSlot, Number, Return,
            Str,
        };
        let group = self.region(self.arm(arm).region);
        if group.kind != RegionKind::When || group.arms.iter().next() != Some(arm) {
            return None;
        }
        let ([], &[parent, child]) = self.sole_children(None, Some(arm))? else {
            return None;
        };
        let parent = &self.regions[parent];
        let field = &self.regions[child];
        if parent.kind != RegionKind::When
            || field.kind != RegionKind::Each
            || !crate::route_scroll::item_key(self, field.key)
        {
            return None;
        }
        let (1, name, true) = visit_comparison(self, parent.subject)? else {
            return None;
        };
        let outer = self.arm(group.arm?).region;
        let tabs = crate::route_scroll::entry_tabs(self, outer)?;
        let code = decode(self, field.subject).ok()?;
        let [source, stack, bounds @ .., slice, ret] = code.as_slice() else {
            return None;
        };
        // Only the generated range [i + (parent ? 1 : 0), i + (parent ? 2 : 1))
        // gives the field one owner. An arbitrary slice may repeat a visit.
        let bound = |ops: &[Instruction], offset: f64| {
            let [index, item, field, route, eq, branch, yes, end, no, add] = ops else {
                return false;
            };
            index.op == LoadIndex
                && index.args[0] == 1
                && item.op == LoadItem
                && item.args[0] == 1
                && field.op == Field
                && field.args[0] == 1
                && route.op == Str
                && route.args[0] == name
                && eq.op == Eq
                && branch.op == JumpIfFalse
                && end.op == Jump
                && yes.op == Number
                && yes.number == offset + 1.
                && no.op == Number
                && no.number == offset
                && add.op == Add
        };
        if slice.op != Call
            || slice.args[0] != exact_plan::Stdlib::Slice as u64
            || ret.op != Return
            || bounds.len() != 20
            || !bound(&bounds[..10], 0.)
            || !bound(&bounds[10..], 1.)
        {
            return None;
        }
        let pair = |op: &Instruction| (op.op, op.args[0]);
        let same = match (pair(source), pair(stack), tabs) {
            ((LoadSlot, id), (Call, op), None) => {
                op == exact_plan::Stdlib::Stack as u64 && id == u64::from(self.router?.0)
            }
            ((LoadItem, depth), (Field, 1), Some(tab)) => {
                self.lexical_arm(field.arm, depth as usize)?.1 == tab
            }
            _ => false,
        };
        same.then_some((StrId(name as u32), RegionsId(child as u32)))
    }

    pub(crate) fn presenting_stack(&self, child: RegionsId) -> Option<RegionsId> {
        let arm = self.region(child).arm?;
        let (_, field) = self.visit_group(arm)?;
        let group = self.region(self.arm(arm).region);
        (field == child).then_some(self.arm(group.arm?).region)
    }

    pub(super) fn cached_routes(&self, cache: &RouterCache) -> Result<Option<Rc<Routes>>, String> {
        cache
            .routes
            .get_or_init(|| {
                if self.router.is_none() {
                    return Ok(None);
                }
                #[cfg(all(test, debug_assertions))]
                if let Some(work) = &self.facts.publication_work.routing {
                    use std::sync::atomic::Ordering::Relaxed;
                    work.metadata.fetch_add(1, Relaxed);
                    work.table_checks.fetch_add(1, Relaxed);
                }
                Routes::with_index(self.plan, true).map(|r| Some(Rc::new(r)))
            })
            .clone()
    }

    pub(crate) fn evaluation_router(&self) -> Result<Option<Rc<Routes>>, String> {
        #[cfg(test)]
        if self.facts.publication_work.rebuild_evaluation_router {
            return self.cached_routes(&RouterCache::default());
        }
        match self.router_cache {
            Some(cache) => self.cached_routes(cache),
            None => self
                .router
                .is_some()
                .then(|| Routes::new(self.plan).map(Rc::new))
                .transpose(),
        }
    }

    /// Builds this publication's routing tables and plan index, or reads the ones built.
    pub(crate) fn shared_routing(&self) -> SharedRouting {
        let cache = self
            .router_cache
            .expect("a publication plan caches its router");
        let routes = self.cached_routes(cache);
        SharedRouting {
            routes: routes.map(|routes| routes.map(|routes| routes.tables().clone())),
            index: self
                .facts
                .snapshot_index
                .get_or_init(|| self.new_index())
                .tables()
                .clone(),
        }
    }

    pub(crate) fn route_table(&self) -> &exact_route::Table {
        self.row_places()
            .route_table
            .get_or_init(|| exact_core_route::route_table(self.plan))
    }

    fn count_route_node(&self) {
        #[cfg(test)]
        self.facts
            .route_index_work
            .set(self.facts.route_index_work.get() + 1);
    }

    /// The canonical form of an address in the app. Finding it checks every route, and each page can
    /// draw the same links.
    pub(crate) fn canonical_address(&self, raw: &str) -> Result<String, String> {
        let known = || {
            let table = self.row_places().addresses.lock();
            table.unwrap_or_else(PoisonError::into_inner)
        };
        if let Some(address) = known().get(raw) {
            return address.clone();
        }
        let address = exact_core_route::canonical_url(self, Some(raw)).map_err(|e| e.to_string());
        known().insert(raw.to_owned(), address.clone());
        address
    }

    pub(crate) fn route_index(&self) -> &exact_route::PatternIndex {
        self.row_places().route_index.get_or_init(|| {
            let mut table = std::borrow::Cow::Borrowed(self.route_table());
            for (i, row) in self.route_table().routes.iter().enumerate() {
                if row.notfound {
                    continue;
                }
                let key = web_path_key(&row.pattern, true).expect("checked web pattern");
                if key != row.pattern {
                    table.to_mut().routes[i].pattern = key.into_owned();
                }
            }
            table.pattern_index(|| self.count_route_node())
        })
    }

    pub(crate) fn route_pattern(&self, url: &str) -> Option<usize> {
        let path = web_path_key(url.split(['?', '#']).next()?, false)?;
        #[cfg(test)]
        if self.facts.scan_route_patterns {
            return self.scan_route_patterns(&path);
        }
        self.route_index().lookup(&path, || self.count_route_node())
    }

    #[cfg(test)]
    fn scan_route_patterns(&self, path: &str) -> Option<usize> {
        let segments = |path: &str| {
            if path == "/" {
                0
            } else {
                path[1..].split('/').count()
            }
        };
        self.routes.iter().position(|row| {
            self.count_route_node();
            if row.notfound {
                return false;
            }
            let pattern = web_path_key(self.str(row.pattern), true).unwrap();
            segments(&pattern) == segments(path)
                && pattern[1..]
                    .split('/')
                    .zip(path[1..].split('/'))
                    .all(|(part, input)| {
                        if part.starts_with(':') {
                            !input.is_empty()
                        } else {
                            part == input
                        }
                    })
        })
    }
}
