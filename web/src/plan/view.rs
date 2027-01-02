//! What the plan alone decides. Every page and every thread of a build shares one answer.
use super::*;

#[derive(Default)]
pub(crate) struct Analysis {
    pub(crate) decoded: crate::active::Decoded,
    pub(super) places: Arc<Places>,
    pub(super) style_reached: ReachCache,
    pub(super) style_writes: OnceLock<Arc<NumberChecks>>,
    pub(crate) finite_writes: NumberChecks,
}

impl Analysis {
    /// Reuse the program's analysis without carrying over any helper selections.
    pub(crate) fn isolated(self: &Arc<Self>) -> Facts {
        Facts {
            view: Arc::new(ViewIndex {
                analysis: self.clone(),
                ..ViewIndex::default()
            }),
            ..Facts::default()
        }
    }
}

impl ViewIndex {
    /// The index of a page's own plan (`page_data`).
    pub(crate) fn of_page(&self) -> Arc<Self> {
        Arc::new(Self {
            analysis: Arc::new(Analysis {
                places: self.analysis.places.clone(),
                ..Analysis::default()
            }),
            ..Self::default()
        })
    }
}

#[derive(Default)]
pub(crate) struct ViewIndex {
    pub(crate) analysis: Arc<Analysis>,
    pub(crate) asset_sources: OnceLock<crate::assets::SourceIndex>,
    pub(crate) url_prelude: [OnceLock<String>; 2],
    pub(crate) has_navigate_handler: OnceLock<bool>,
    pub(crate) has_href: OnceLock<bool>,
    pub(crate) pane_presentations: OnceLock<Box<[(usize, Code)]>>,
    pub(crate) split_ranges_only: OnceLock<bool>,
    pub(crate) opens_unmatched: OnceLock<bool>,
    pub(crate) route_hash: OnceLock<String>,
    pub(crate) unowned_scope: OnceLock<String>,
    pub(crate) native_route: OnceLock<crate::native_route::Invariants>,
    pub(crate) failures: OnceLock<crate::resource::sources::Failures>,
    pub(crate) changing_regions: OnceLock<bool>,
    pub(crate) constant_guards: OnceLock<Vec<(u32, usize)>>,
    pub(crate) fns: OnceLock<crate::expr::fns::Bodies>,
    pub(crate) every_page_lists: OnceLock<bool>,
    /// What each page reaches when none has a validator of its own.
    pub(crate) reached: OnceLock<Arc<crate::active::Reached>>,
    pub(super) session_fieldset: OnceLock<bool>,
    /// Whether the window scrolls a page of the app, and whether one has a header.
    pub(crate) page_scroll: OnceLock<(bool, bool)>,
    pub(super) scroll_sites: OnceLock<ScrollSites>,
    /// The sites of each `BoxScript`, by its attribute.
    pub(super) box_sites: Mutex<BTreeMap<&'static str, Arc<[u32]>>>,
    pub(crate) commands: SharedCommands,
    pub(crate) whole_presses: OnceLock<crate::control::large_presses::Presses>,
    pub(crate) split_declaration: OnceLock<bool>,
    pub(crate) link_window: OnceLock<bool>,
    pub(crate) press_surroundings: OnceLock<crate::control::large_presses::Surroundings>,
    pub(crate) recorded_buttons: OnceLock<Vec<usize>>,
    pub(crate) fixed_ancestors: OnceLock<BTreeSet<NodesId>>,
    /// See `state_paint::dims_alike`.
    pub(crate) dims_alike: OnceLock<bool>,
    pub(crate) dialog_rows: OnceLock<crate::commands::DialogRows>,
    pub(super) baked_arms: OnceLock<BTreeMap<exact_plan::RegionsId, usize>>,
    pub(crate) row_labels: OnceLock<BTreeMap<NodesId, crate::resource::range_rows::ButtonLabel>>,
}

impl Plan<'_> {
    /// Counts the nodes, action bodies or records read for what the pages share.
    pub(crate) fn count_shared_visits(&self, _count: usize) {
        #[cfg(test)]
        (self.facts.publication_work.shared_visits).update(|visits| visits + _count);
    }

    /// The sites of the view that `holds` accepts, in order. `key` names the question.
    pub(crate) fn sites(
        &self,
        key: &'static str,
        holds: fn(&Plan, usize, &NodesRow) -> bool,
    ) -> Arc<[u32]> {
        let known = &self.facts.view.box_sites;
        if let Some(sites) = known.lock().unwrap().get(key) {
            return sites.clone();
        }
        // `holds` can ask this plan another question, so the lock is free while it runs.
        let sites: Arc<[u32]> = self
            .view_nodes()
            .filter(|(site, node)| {
                self.count_shared_visits(1);
                holds(self, *site, node)
            })
            .map(|(site, _)| site as u32)
            .collect();
        known.lock().unwrap().insert(key, sites.clone());
        sites
    }
}

/// The commands of the app's actions, for the plans that differ from the first only in what their
/// routes show.
#[derive(Default)]
pub(crate) struct SharedCommands(Mutex<Option<(CommandInputs, crate::commands::Selection)>>);

/// What the commands depend on beside the plan.
#[derive(PartialEq)]
struct CommandInputs {
    modules: crate::modules::Modules,
    worlds: bool,
    mounted_refs: bool,
}

impl SharedCommands {
    pub(crate) fn get(
        &self,
        plan: &Plan,
        select: fn(&Plan) -> crate::commands::Selection,
    ) -> crate::commands::Selection {
        let facts = &plan.facts;
        let whole = plan.timers.is_whole();
        if !whole || facts.cold_region.is_some() || !facts.route_inputs.is_empty() {
            return select(plan);
        }
        let inputs = CommandInputs {
            modules: facts.modules.clone(),
            worlds: facts.worlds.enabled(),
            mounted_refs: facts.mounted_refs,
        };
        if let Some((known, selection)) = &*self.0.lock().unwrap() {
            if *known == inputs {
                return selection.clone();
            }
        }
        // `select` can ask this plan for its commands, so the lock is free while it runs.
        let selection = select(plan);
        *self.0.lock().unwrap() = Some((inputs, selection.clone()));
        selection
    }
}
