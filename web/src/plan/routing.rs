//! The routing tables of a plan: built once, shared by the threads that project its documents.
use super::*;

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
        self.facts
            .view
            .route_table
            .get_or_init(|| exact_core_route::route_table(self.plan))
    }

    fn count_route_node(&self) {
        #[cfg(test)]
        self.facts
            .route_index_work
            .set(self.facts.route_index_work.get() + 1);
    }

    pub(crate) fn route_index(&self) -> &exact_route::PatternIndex {
        self.facts.view.route_index.get_or_init(|| {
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
