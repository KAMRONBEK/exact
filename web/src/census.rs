use crate::events::Template;
use crate::plan::Plan;
use crate::{
    active,
    diagnostic::{refusal, STATIC},
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[cfg(all(test, debug_assertions))]
pub(crate) use crate::census_tests::RouterWork;
#[cfg(test)]
pub(crate) use crate::census_tests::{record_visit, PublicationWork};

type ActionSite = (exact_plan::ActionsId, Option<usize>);
/// The site of a refusal, its message and the command that it is about.
pub(crate) type RefusalKey = (String, String, Option<ActionSite>);

/// The records by item. Each worker, each document and each cached script has most items of a large
/// app, so they share the names.
pub(crate) type Records = BTreeMap<Arc<str>, Classes>;

/// Where an item of the plan went, as a bit for each of [`Classes::NAMES`]. There is one of these
/// for each binding and handler of an app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Classes(u8);

impl Classes {
    /// In the order of their names.
    const NAMES: [&'static str; 3] = ["build", "markup", "script"];

    fn insert(&mut self, class: &str) {
        let at = Self::NAMES.iter().position(|name| *name == class);
        self.0 |= 1 << at.expect("a class of the census");
    }

    pub(crate) fn extend(&mut self, other: Self) {
        self.0 |= other.0;
    }

    pub(crate) fn contains(self, class: &str) -> bool {
        self.iter().any(|name| name == class)
    }

    pub(crate) fn iter(self) -> impl Iterator<Item = &'static str> {
        (Self::NAMES.into_iter().enumerate())
            .filter_map(move |(at, name)| (self.0 >> at & 1 == 1).then_some(name))
    }
}

impl serde::Serialize for Classes {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_seq(self.iter())
    }
}

#[derive(Default)]
pub(crate) struct Census {
    /// Settings for the optional request renderer.
    pub(crate) prepare_requests: Option<Box<crate::request::Preparation>>,
    /// Optional session-owned compiler context (for overlays & Layer 1 incremental cache, `LLP 1243.003`).
    pub(crate) compile_session: Option<contract::CompileSession>,
    pub(crate) agent_manifest: bool,
    /// A build to publish, not one of `exact dev`, installs the worker that the app declares.
    pub(crate) offline: bool,
    pub(crate) test_hooks: bool,
    /// The plan of a page under test, its web sign-in and the names of its `event_streams`.
    pub(crate) test_plan: Option<(
        Box<exact_plan::Plan>,
        Option<contract::WebAuth>,
        Vec<String>,
        Vec<(String, String)>,
    )>,
    pub(crate) drawings: crate::drawing::Drawings,
    pub(crate) uniform: Option<crate::uniform::Paint>,
    pub(crate) worlds: crate::world::Worlds,
    pub(crate) surfaces: crate::world::Compiler,
    pub(crate) tooltips: contract::TooltipSettings,
    pub(crate) shortcuts: Option<crate::shortcuts::Policy>,
    pub(crate) modules: crate::modules::Modules,
    pub(crate) motion: crate::motion::Motion,
    pub(crate) media: crate::media::Media,
    pub(crate) length_stops: crate::bindings::stops::Stops,
    pub(crate) tab_keys: crate::tab_keys::Selection,
    pub(crate) frame_sizing: crate::preview::FrameSizing,
    pub control_paint: BTreeMap<usize, String>,
    /// Other sites that can print the same control number as the first site with their paint.
    pub(crate) control_aliases: BTreeMap<usize, usize>,
    /// The rules that the current page's script added to `control_paint`, in order.
    pub(crate) press_rules: Vec<(usize, String)>,
    pub layout_defaults: crate::projection::styles::LayoutDefaults,
    pub editable_button_layout: bool,
    pub input: bool,
    pub(crate) shared_buttons: BTreeSet<usize>,
    pub(crate) view_functions: crate::shapes::ViewFunctions,
    pub(crate) view_outlet: Option<std::sync::Arc<str>>,
    pub(crate) emitted_component_defs: BTreeSet<u32>,
    pub(crate) preemitted_arms:
        std::collections::HashMap<exact_plan::ArmsId, crate::shapes::ViewPart>,
    pub(crate) member_tables: Option<String>,
    pub(crate) literal_regions: bool,
    pub(crate) region_view_code: String,
    pub(crate) row_markup: Option<std::rc::Rc<crate::markup::row::Bake>>,
    pub(crate) row_tables: BTreeSet<u32>,
    /// The panes whose content the script leaves out until their visit is on top.
    pub(crate) covered: BTreeSet<usize>,
    pub events_multiple: bool,
    pub(crate) list_windows: crate::list_window::Selection,
    pub(crate) activation_cache:
        Option<std::sync::Arc<crate::activation_cache::SharedActivationCache>>,
    pub regions: Option<serde_json::Value>,
    pub split_regions: bool,
    pub(crate) tx_split: bool,
    /// A listed route admitted the transactional split below its weight.
    pub(crate) weight_waived: bool,
    pub(crate) map_in_head: bool,
    pub(crate) sdui_document: bool,
    /// Every document's activation runs as a route module its inline boot opens
    /// (LLP 1191 D2.3, the data split).
    pub(crate) data_regions: bool,
    /// `exact dev` splits the views of a client shell as the release does (LLP 1243.001 D6).
    pub(crate) dev_split: bool,
    /// The last split of a session of `exact dev`.
    pub(crate) kept_split: Option<crate::regions::kept::Kept>,
    /// A split client shell shares the opening URL reader with its activation.
    pub(crate) shell_codec: Option<String>,
    /// A release shell names this entry on the script tag so editing a module
    /// does not invalidate the whole script.
    pub(crate) shell_entry: Option<String>,
    /// A route module hands the loader a continuation after preparing its first view.
    pub(crate) cooperative_boot: bool,
    /// What the early input and media events of each document of a data split need.
    pub(crate) cold_documents: BTreeMap<String, crate::control::ColdControls>,
    /// The documents being projected all keep a log, and whether it has the edits of a choice.
    pub(crate) shared_log: Option<bool>,
    /// The documents being projected keep early presses and choices (`control::large_presses`).
    pub(crate) keeps_early: bool,
    /// The documents being projected keep their scripts, although others share modules.
    pub(crate) own_scripts: bool,
    pub(crate) route_targets: crate::regions::RouteTargets,
    /// The region that emitted each (test, arm function) pair.
    pub(crate) route_selectors: BTreeMap<(String, String), usize>,
    pub(crate) shared_region_url: bool,
    pub(crate) region_template: bool,
    pub(crate) defer_art: bool,
    #[cfg(test)]
    pub(crate) publication_work: std::rc::Rc<PublicationWork>,
    #[cfg(test)]
    pub(crate) scan_route_patterns: bool,
    pub(crate) defer_route_links: bool,
    pub(crate) deferred_route_hrefs: BTreeSet<exact_plan::NodesId>,
    pub route_launch: bool,
    pub boots: BTreeMap<String, crate::tx_lazy::Boot>,
    pub defer_cover: bool,
    /// A request takes its scripts from the published page (`request_document.rs`).
    pub(crate) markup_only: bool,
    /// The published shell places scroll boxes within the markup it replaces.
    pub(crate) request_placement: bool,
    /// The view shows the answers of a request, not the first values that a build starts from.
    pub(crate) answered: bool,
    pub pattern_cover: bool,
    pub development: bool,
    pub(crate) session_selection: bool,
    pub emitted_live: bool,
    pub local_turn: bool,
    pub(crate) image_requests: BTreeSet<(String, usize)>,
    pub refusals: BTreeMap<RefusalKey, exact_diag::Diagnostic>,
    /// How often this thread refused something, also what `refusals` already has.
    pub(crate) refused: usize,
    /// What `refused` was when the projection came to this document.
    pub(crate) refused_before: usize,
    pub(crate) findings: Arc<crate::provisional::Findings>,
    pub native: bool,
    pub fragment_mode: Option<String>,
    pub title: String,
    pub app_id: Option<String>,
    /// The document language app.json names.
    pub(crate) lang: Option<String>,
    pub(crate) mounted_refs: bool,
    pub(crate) settings: Option<crate::web_persist::Settings>,
    /// The root states that say `restore`, which only this tab keeps.
    pub(crate) restored: std::collections::BTreeSet<String>,
    /// The manifest's `auth.web`, with its issuer, for a page with web sign-in (`auth.rs`).
    pub(crate) web_auth: Option<contract::WebAuth>,
    pub webpage_origin: Option<String>,
    pub scheme_cookie: Option<crate::commands::SchemeCookie>,
    pub sites: Vec<crate::provenance::Site>,
    pub selections: Option<crate::provenance::Selections>,
    pub inspector: Option<crate::mutation::Inspector>,
    pub inspector_documents: usize,
    pub styles: BTreeMap<usize, String>,
    pub root_height: bool,
    pub local_insets: u32,
    pub(crate) sides: crate::projection::styles::Sides,
    pub(crate) unreachable_destructive: BTreeSet<exact_plan::NodesId>,
    pub mounted_shadows: BTreeSet<usize>,
    pub literal_window: Option<u32>,
    pub(crate) pointer: crate::viewport_pointer::Sheet,
    pub(crate) css_sheet: crate::css_sheet::Sheet,
    pub(crate) css_sheet_used: Option<BTreeSet<usize>>,
    /// The canvas observer reads this root's inline paint on initial and live rows.
    pub(crate) inline_ground: Option<exact_plan::NodesId>,
    pub mode_css: BTreeMap<(String, usize), String>,
    pub ink_order: &'static str,
    pub mode_children: bool,
    pub fragment: Option<String>,
    pub embed: Option<crate::route_embed::EmbedBuild>,
    pub edit_mode_css: BTreeMap<String, String>,
    pub edit_sheets: BTreeMap<String, String>,
    pub paired_documents: BTreeSet<String>,
    pub edit_scheme: &'static str,
    pub edit_only: bool,
    /// The build only checks the app, so the release decides which routes load separately.
    pub check_only: bool,
    /// The plan is not the one that this build publishes: it still has the arms that the published
    /// one leaves out. Only what the app gets wrong is of interest, not how its scripts split.
    pub(crate) unpublished: bool,
    /// `exact dev` serves the preview origin, or a check leaves the need for one to the build.
    pub dev_previews: bool,
    pub jobs: crate::CheckJobs,
    /// The page around an embedded module owns the fit, also while the excluded arms are checked.
    pub outer_fit: bool,
    pub keep_omitted_style_reader: bool,
    pub edit_environment: String,
    pub shadow_edit: Option<ShadowEdit>,
    pub paint: Option<crate::paint_edit::Preparation>,
    pub edit_scripts: Option<crate::tokens::EditScripts>,
    pub asset_cache: Option<std::sync::Arc<crate::assets::Cache>>,
    pub app_bundle: Option<exact_js_ts_build::AppBundleCache>,
    pub app_code: Option<crate::app_data::code::Cache>,
    pub(crate) dev_site: Option<crate::module_edit::Cache>,
    #[cfg(test)]
    pub asset_work: (usize, usize),
    /// Some documents of this publication are static and others live, so an item may be markup in one and script in another.
    pub mixed: bool,
    /// The routes with a document whose script runs turns (`Page::turns`).
    pub(crate) scripted: BTreeSet<usize>,
    pub(crate) expected: BTreeSet<String>,
    pub emitted_handlers: usize,
    pub emitted: Records,
    /// The handler records of the document being projected; `emitted` holds every document's.
    pub document_handlers: Records,
    /// The shared scripts that `emitted` and `route_selectors` hold.
    pub(crate) taken_scripts: crate::activation_cache::Taken,
    #[cfg(test)]
    pub omit: Option<String>,
    #[cfg(test)]
    pub first_expression_refusal: bool,
    #[cfg(test)]
    pub omitted_records: usize,
    #[cfg(test)]
    pub seed_release_omissions: bool,
    #[cfg(test)]
    pub route_cases: Vec<(String, String)>,
}

/// `Send` accumulated output of one parallel worker's `Census`.
pub(crate) struct WorkerCensusDelta {
    boots: BTreeMap<String, crate::tx_lazy::Boot>,
    css_sheet: crate::css_sheet::Sheet,
    mixed: bool,
    scripted: BTreeSet<usize>,
    emitted_live: bool,
    local_turn: bool,
    input: bool,
    events_multiple: bool,
    mode_children: bool,
    editable_button_layout: bool,
    emitted_handlers: usize,
    route_selectors: BTreeMap<(String, String), usize>,
    image_requests: BTreeSet<(String, usize)>,
    refusals: BTreeMap<RefusalKey, exact_diag::Diagnostic>,
    emitted: Records,
    document_handlers: Records,
    row_tables: BTreeSet<u32>,
    covered: BTreeSet<usize>,
    shared_buttons: BTreeSet<usize>,
    layout_defaults: crate::projection::styles::LayoutDefaults,
    press_rules: Vec<(usize, String)>,
    styles: BTreeMap<usize, String>,
    site_patches: Vec<(usize, crate::provenance::Patch)>,
    #[cfg(test)]
    thread: std::thread::ThreadId,
    #[cfg(test)]
    row_label_scans: usize,
    #[cfg(test)]
    native_route_invariants: usize,
}

#[derive(Default)]
pub(crate) struct ShadowEdit {
    pub used: bool,
    pub alternatives: BTreeMap<u32, String>,
}

impl Census {
    pub(crate) fn region_view(&self) -> Self {
        Self {
            length_stops: self.length_stops.clone(),
            row_markup: self.row_markup.clone(),
            uniform: self.uniform.clone(),
            scheme_cookie: self.scheme_cookie.clone(),
            lang: self.lang.clone(),
            control_paint: self.control_paint.clone(),
            control_aliases: self.control_aliases.clone(),
            frame_sizing: self.frame_sizing.clone(),
            pointer: self.pointer.clone(),
            sdui_document: self.sdui_document,
            #[cfg(test)]
            publication_work: self.publication_work.clone(),
            ..Self::default()
        }
    }

    pub(crate) fn region_template(&self) -> Self {
        Self {
            region_template: true,
            mixed: true,
            ..self.region_view()
        }
    }

    pub(crate) fn defer_activation(&self) -> bool {
        self.inspector_documents > 1 && self.inspector.is_some() && !self.data_regions
    }

    pub(crate) fn read_settings(
        &mut self,
        manifest: &serde_json::Value,
        plan: &mut Plan,
    ) -> Result<(), Box<exact_diag::Diagnostic>> {
        use crate::{diagnostic::input_error, shortcuts, web_persist};
        self.web_auth = contract::web_auth(manifest).ok().flatten();
        self.webpage_origin = manifest["app"]["origin"]
            .as_str()
            .or_else(|| manifest["app"]["webpageOrigin"].as_str())
            .map(str::to_owned);
        self.mounted_refs = manifest["web_mounted_references"] == true;
        plan.facts.mounted_refs = self.mounted_refs;
        self.settings = web_persist::Settings::read(manifest, plan, &self.restored).map_err(
            input_error("Declare root persisted states in web_settings.slots in app.json"),
        )?;
        plan.facts.window_slots = web_persist::window_slots(plan, self);
        self.tooltips = contract::TooltipSettings::from_manifest(manifest)
            .map_err(input_error("Check the web_tooltips settings in app.json"))?;
        self.shortcuts = shortcuts::read(manifest, plan).map_err(input_error(
            "Declare web_shortcuts with optional in_editors and repeat chord lists",
        ))?;
        Ok(())
    }

    pub(crate) fn has_omitted_styles(&self) -> bool {
        self.sites.iter().any(|site| site.omitted().is_some())
    }

    pub(crate) fn uses_omitted_style_reader(&self) -> bool {
        self.keep_omitted_style_reader || self.has_omitted_styles()
    }

    pub(crate) fn inputs(&self) -> impl Fn() -> Self + Send + Sync + use<> {
        crate::route_documents::worker_inputs!(
            self,
            agent_manifest,
            test_hooks,
            worlds,
            uniform,
            tooltips,
            shortcuts,
            modules,
            motion,
            media,
            length_stops,
            frame_sizing,
            control_paint,
            control_aliases,
            literal_regions,
            split_regions,
            tx_split,
            sdui_document,
            data_regions,
            shell_entry,
            shared_region_url,
            deferred_route_hrefs,
            route_launch,
            development,
            dev_previews,
            session_selection,
            prepare_requests,
            title,
            lang,
            app_id,
            mounted_refs,
            settings,
            restored,
            keeps_early,
            web_auth,
            webpage_origin,
            scheme_cookie,
            pointer,
            edit_scheme,
            mixed,
            findings,
        )
    }

    pub(crate) fn worker(&self) -> impl Fn() -> Self + Send + Sync + '_ {
        let inputs = self.inputs();
        let sites = self.sites.len();
        let selections = self
            .selections
            .as_ref()
            .map(crate::provenance::Selections::worker);
        let documents = self.inspector_documents;
        let sheet = &self.css_sheet;
        let shared_cache = self.activation_cache.as_ref();
        move || Self {
            css_sheet: sheet.for_thread(),
            activation_cache: shared_cache.cloned(),
            sites: vec![crate::provenance::Site::default(); sites],
            selections: selections.as_ref().map(|selections| selections()),
            inspector_documents: documents,
            ..inputs()
        }
    }

    /// Whether [`Self::view_worker`] has all that this page's view reads. An embed, an edit and a
    /// page with fixed choices keep state here that only their own thread can use.
    pub(crate) fn shares_view(&self) -> bool {
        self.development
            && self.fragment.is_none()
            && self.fragment_mode.is_none()
            && self.embed.is_none()
            && self.paint.is_none()
            && self.edit_scripts.is_none()
            && self.shadow_edit.is_none()
            && self.row_markup.is_none()
            && self.literal_window.is_none()
            && !self.region_template
    }

    /// [`Self::worker`] for a part of the view of this page.
    pub(crate) fn view_worker(&self) -> impl Fn() -> Self + Send + Sync + '_ {
        let worker = self.worker();
        let (mounted_shadows, inline_ground) = (&self.mounted_shadows, self.inline_ground);
        let unreachable_destructive = &self.unreachable_destructive;
        let (view_outlet, route_targets) = (&self.view_outlet, &self.route_targets);
        move || Self {
            view_outlet: view_outlet.clone(),
            route_targets: route_targets.clone(),
            mounted_shadows: mounted_shadows.clone(),
            unreachable_destructive: unreachable_destructive.clone(),
            inline_ground,
            ..worker()
        }
    }

    fn extract_worker_delta(
        &mut self,
        next_sheet: crate::css_sheet::Sheet,
        next_mixed: bool,
    ) -> WorkerCensusDelta {
        // The tables that hold these scripts leave with the delta.
        self.taken_scripts = Default::default();
        let styles = std::mem::take(&mut self.styles);
        let mut site_patches = Vec::new();
        if !self.sites.is_empty() {
            for &id in styles.keys() {
                if let Some(slot) = self.sites.get_mut(id) {
                    site_patches.push((id, slot.take_patch()));
                }
            }
        }
        WorkerCensusDelta {
            boots: std::mem::take(&mut self.boots),
            css_sheet: std::mem::replace(&mut self.css_sheet, next_sheet),
            mixed: std::mem::replace(&mut self.mixed, next_mixed),
            scripted: std::mem::take(&mut self.scripted),
            emitted_live: std::mem::take(&mut self.emitted_live),
            local_turn: std::mem::take(&mut self.local_turn),
            input: std::mem::take(&mut self.input),
            events_multiple: std::mem::take(&mut self.events_multiple),
            mode_children: std::mem::take(&mut self.mode_children),
            editable_button_layout: std::mem::take(&mut self.editable_button_layout),
            emitted_handlers: std::mem::take(&mut self.emitted_handlers),
            route_selectors: std::mem::take(&mut self.route_selectors),
            image_requests: std::mem::take(&mut self.image_requests),
            refusals: std::mem::take(&mut self.refusals),
            emitted: std::mem::take(&mut self.emitted),
            document_handlers: std::mem::take(&mut self.document_handlers),
            row_tables: std::mem::take(&mut self.row_tables),
            covered: std::mem::take(&mut self.covered),
            shared_buttons: std::mem::take(&mut self.shared_buttons),
            layout_defaults: std::mem::take(&mut self.layout_defaults),
            press_rules: std::mem::take(&mut self.press_rules),
            styles,
            site_patches,
            #[cfg(test)]
            thread: std::thread::current().id(),
            #[cfg(test)]
            row_label_scans: self.publication_work.row_label_scans.replace(0),
            #[cfg(test)]
            native_route_invariants: self.publication_work.native_route_invariants.replace(0),
        }
    }

    /// Extract and reset the `Send` accumulated delta produced by a worker `Census` so the
    /// worker can reuse immutable inputs across items.
    pub(crate) fn take_worker_delta(
        &mut self,
        initial_mixed: bool,
        base_control_paint: &BTreeMap<usize, String>,
    ) -> WorkerCensusDelta {
        let next_sheet = self.css_sheet.for_thread();
        if !self.press_rules.is_empty() {
            self.control_paint.clone_from(base_control_paint);
        }
        self.extract_worker_delta(next_sheet, initial_mixed)
    }

    /// Extract the `Send` accumulated delta produced by a worker `Census` that projected whole
    /// documents. What describes one document stays with the worker, which has written it.
    pub(crate) fn into_worker_delta(mut self) -> WorkerCensusDelta {
        self.document_handlers.clear();
        self.shared_buttons.clear();
        self.layout_defaults = Default::default();
        self.press_rules.clear();
        self.styles.clear();
        self.mode_children = false;
        self.extract_worker_delta(crate::css_sheet::Sheet::default(), false)
    }

    /// Merge a completed worker delta back into the publication `Census` in deterministic order.
    pub(crate) fn merge_worker(&mut self, other: WorkerCensusDelta, offset: usize) {
        self.boots.extend(other.boots);
        self.css_sheet.merge(other.css_sheet, offset);
        self.mixed |= other.mixed;
        self.scripted.extend(other.scripted);
        self.emitted_live |= other.emitted_live;
        self.local_turn |= other.local_turn;
        self.input |= other.input;
        self.events_multiple |= other.events_multiple;
        self.mode_children |= other.mode_children;
        self.editable_button_layout |= other.editable_button_layout;
        self.emitted_handlers += other.emitted_handlers;
        self.route_selectors.extend(other.route_selectors);
        self.image_requests.extend(other.image_requests);
        self.refused += other.refusals.len();
        for (k, d) in other.refusals {
            self.refusals.entry(k).or_insert(d);
        }
        for (k, classes) in other.emitted {
            self.emitted.entry(k).or_default().extend(classes);
        }
        for (k, classes) in other.document_handlers {
            self.document_handlers.entry(k).or_default().extend(classes);
        }
        self.row_tables.extend(other.row_tables);
        self.covered.extend(other.covered);
        self.shared_buttons.extend(other.shared_buttons);
        self.layout_defaults.include(&other.layout_defaults);
        for (site, rule) in other.press_rules {
            self.press_rule(site, &rule);
        }
        if self.inspector.is_none() {
            self.styles.extend(other.styles);
            for (id, patch) in other.site_patches {
                if let Some(site) = self.sites.get_mut(id) {
                    if patch.button_layout.is_some() {
                        site.patch().button_layout = patch.button_layout;
                    }
                    if patch.tuple.is_some() {
                        site.patch().tuple = patch.tuple;
                    }
                    if patch.tokens.is_some() {
                        site.patch().tokens = patch.tokens;
                    }
                }
            }
        }
        #[cfg(test)]
        {
            let work = &self.publication_work;
            work.projection_threads.borrow_mut().insert(other.thread);
            work.native_route_invariants
                .update(|n| n + other.native_route_invariants);
            work.row_label_scans.update(|n| n + other.row_label_scans);
        }
    }

    pub fn design() -> Self {
        Self {
            edit_only: true,
            shadow_edit: Some(ShadowEdit::default()),
            edit_scripts: Some(Default::default()),
            ..Self::default()
        }
    }

    /// Whether this document was refused. What an earlier one lacks says nothing about it.
    pub(crate) fn refuses_document(&self) -> bool {
        self.refused != self.refused_before
    }

    /// Notes the error that ended a document. The caller returns the first of them in `failed`.
    pub(crate) fn fail_document(
        &mut self,
        failed: &mut Option<Box<exact_diag::Diagnostic>>,
        d: Box<exact_diag::Diagnostic>,
    ) {
        let place = |d: &exact_diag::Diagnostic| {
            let at = d.range.as_ref().map(|at| (at.file.clone(), at.start));
            format!("document {at:?}")
        };
        match failed {
            None => *failed = Some(d),
            // A mistake that the documents share fails each of them.
            Some(first) if first.message == d.message && place(first) == place(&d) => {}
            Some(_) => self.record_refusal(place(&d), *d),
        }
    }

    pub fn record_refusal(&mut self, site: impl Into<String>, diagnostic: exact_diag::Diagnostic) {
        self.refused += 1;
        self.refusals
            .insert((site.into(), diagnostic.message.clone(), None), diagnostic);
    }
    pub fn refuse(&mut self, site: impl Into<String>, message: impl Into<String>) {
        self.refuse_at(site.into(), message.into(), None);
    }
    fn refuse_at(&mut self, site: String, message: String, action: Option<ActionSite>) {
        self.refused += 1;
        self.refusals
            .entry((site.clone(), message.clone(), action))
            .or_insert_with(|| {
                refusal(
                    STATIC,
                    message,
                    "Remove the named requirement or add its web lowering",
                )
                .actual(site)
            });
    }
    pub(crate) fn refuse_unmapped_node(
        &mut self,
        ancestor: Option<exact_plan::NodesId>,
        mut diagnostic: exact_diag::Diagnostic,
    ) {
        let owner = ancestor.map_or_else(
            || "node".into(),
            |site| {
                let owner = format!("node:{}", site.0);
                diagnostic.actual = Some(owner.clone());
                owner
            },
        );
        self.refused += 1;
        self.refusals
            .entry((owner, diagnostic.message.clone(), None))
            .or_insert(diagnostic);
    }
    pub fn take<T>(
        &mut self,
        site: impl Into<String>,
        result: Result<T, String>,
        placeholder: T,
    ) -> T {
        match result {
            Ok(value) => value,
            Err(why) => {
                self.refuse(site, why);
                placeholder
            }
        }
    }
    pub(crate) fn expression(
        &mut self,
        plan: &Plan,
        code: exact_plan::Code,
        scope: &crate::expr::Scope,
        site: &str,
    ) -> String {
        self.check_expression(plan, code, scope, site, None)
    }

    pub(crate) fn action_expression(
        &mut self,
        plan: &Plan,
        action: exact_plan::ActionsId,
        scope: &crate::expr::Scope,
        site: &str,
    ) -> String {
        let note = crate::route_results::note(plan, self, action, scope, site);
        let body = plan.action(action).body;
        note + &self.check_expression(plan, body, scope, site, Some(action))
    }

    fn check_expression(
        &mut self,
        plan: &Plan,
        code: exact_plan::Code,
        scope: &crate::expr::Scope,
        site: &str,
        action: Option<exact_plan::ActionsId>,
    ) -> String {
        let mut scope = scope.clone();
        scope.shares_fns = true;
        scope.action = action;
        let (value, errors) = crate::expr::collect_with_sites(plan, code, &scope);
        #[cfg(test)]
        let errors = if self.first_expression_refusal {
            errors.into_iter().take(1).collect()
        } else {
            errors
        };
        for error in errors {
            let place = |id| error.command_pc.map(|pc| plan.authored_place(id, pc));
            let source = action.map(|id| (id, place(id)));
            self.refuse_at(site.into(), error.message, source);
        }
        value
    }

    pub fn diagnostics(
        &self,
        plan: &Plan,
        map: &contract::SourceMap,
        app: &std::path::Path,
    ) -> Vec<exact_diag::Diagnostic> {
        let mut binding_nodes = None;
        let mut refused_resources = None;
        self.refusals
            .iter()
            .map(|((site, _, action), d)| {
                let mut d = d.clone();
                let (kind, id) = site.split_once(':').unwrap_or((site, ""));
                let id = id.split(':').next().and_then(|id| id.parse::<usize>().ok());
                let node = id.and_then(|id| match kind {
                    "node" => Some(id),
                    "binding" => {
                        let owners = binding_nodes.get_or_insert_with(|| {
                            let mut owners = vec![None; plan.bindings.len()];
                            for (index, node) in plan.nodes.iter().enumerate() {
                                for binding in node.bindings.iter() {
                                    owners[binding.0 as usize].get_or_insert(index);
                                }
                            }
                            owners
                        });
                        owners.get(id).copied().flatten()
                    }
                    "handler" => plan
                        .nodes
                        .iter()
                        .position(|n| n.handlers.iter().any(|h| h.0 as usize == id)),
                    _ => None,
                });
                if let Some((id, Some(pc))) = *action {
                    d.range = d.range.or_else(|| crate::provenance::command(map, id, pc, app));
                }
                let timer = id.filter(|_| kind == "def_timer").map(|id| &plan.timers[id]);
                if let Some(timer) = timer {
                    d.actual = Some(format!("task `{}` ({site})", plan.str(timer.name)));
                }
                if kind == "binding" {
                    if let Some(bid) = id.filter(|&i| i < plan.bindings.len()) {
                        let b = plan.binding(exact_plan::BindingsId(bid as u32));
                        let (kind, fallback) = match b.kind {
                            exact_plan::BindingKind::Style => (
                                "style",
                                exact_kernel_style::StyleId::from_bit(u32::from(b.id))
                                    .map(|s| s.name().replace('_', "-")),
                            ),
                            exact_plan::BindingKind::Prop => (
                                "prop",
                                exact_kernel_style::PropId::from_wire(b.id).map(|p| p.name().to_owned()),
                            ),
                        };
                        let authored = node.and_then(|node| crate::provenance::binding(map, node, &b, app));
                        let name = if let Some((name, range)) = authored {
                            d.range.get_or_insert(range);
                            Some(name)
                        } else {
                            fallback.as_deref()
                        };
                        if let Some(name) = name {
                            d.actual = Some(format!("{kind} `{name}` ({site})"));
                            if let Some(path) = crate::expr::alternative_path(plan, b.expr, &d.message) {
                                d.actual = Some(format!("{kind} `{name}` → {path} ({site})"));
                            }
                            if let Some(member) = d.message.strip_prefix("Invalid enum member ")
                                .filter(|_| b.kind == exact_plan::BindingKind::Style || b.id == exact_kernel_style::PropId::BackgroundMaterial as u16)
                            {
                                d.message = format!("`{name}` cannot use enum member {member}");
                                if let Some(fix) = d.fixes.first_mut() {
                                    fix.title = format!("Map this member to a valid `{name}` value or change its spelling in the enum");
                                }
                            } else if d.message.starts_with("value needs finite constant alternatives")
                                || d.message.starts_with("choose between literal strings")
                                || d.message.starts_with("Style(")
                                || d.message.starts_with("StyleKind {")
                            {
                                d.message = format!("`{name}`: {}", d.message);
                                if let Some(fix) = d.fixes.first_mut() {
                                    fix.title = format!("Choose between valid literal values for `{name}` with a condition");
                                }
                            }
                        }
                        if b.kind == exact_plan::BindingKind::Style
                            && d.message
                                .contains("replace the unbounded result with literal arms")
                        {
                            if let Some(fix) = d.fixes.first_mut().filter(|_| crate::bindings::length(&b)) {
                                fix.title = "Bind a number or choose between literal lengths with a condition".into();
                            }
                            if plan.any_instruction(vec![b.expr], |i| i.op == exact_plan::Opcode::LoadResource) {
                                d.fixes.push(exact_diag::Fix::command(
                                    "Move style values out of `app.ts`/resources into a Contract `derive` with literal arms or theme tokens",
                                    exact_diag::Applicability::None,
                                    ["exact", "--static-web", "build", "APP", "--out", "DIRECTORY"],
                                ));
                            }
                        }
                    }
                }
                d.range = d
                    .range
                    .or_else(|| node.and_then(|n| crate::provenance::range(map, n, app).ok()))
                    .or_else(|| {
                        if matches!(kind, "plan" | "region") {
                            let missing = crate::bindings::missing::range(plan, map, app, &d.message);
                            if missing.is_some() {
                                return missing;
                            }
                        }
                        let name = match (kind, *action) {
                            ("plan", _) => {
                                let names = refused_resources.get_or_insert_with(|| {
                                    let mut names = BTreeMap::new();
                                    for row in plan.resources.iter() {
                                        if let Some(why) = crate::resource::sources::refusal(plan, row) {
                                            names.entry(why).or_insert(row.name);
                                        }
                                    }
                                    names
                                });
                                *names.get(&d.message)?
                            }
                            ("mutation" | "use_action", Some((id, _))) => plan.action(id).name,
                            ("def_timer", _) => plan.action(timer?.action).name,
                            ("slot", _) => plan.slots[id?].name,
                            // A curried argument is written at the component call.
                            ("use_action", None) => {
                                let call = exact_plan::ComponentUsesId(id? as u32);
                                let (file, (first, last)) = map.component_use(call)?;
                                return crate::provenance::location(
                                    map,
                                    file,
                                    [first.line, first.col, last.line, last.end_col],
                                    app,
                                )
                                .ok();
                            }
                            _ => return None,
                        };
                        crate::provenance::declared(map, plan.str(name), app).ok().flatten()
                    });
                d
            })
            .collect()
    }
    pub(crate) fn shared_press(&mut self, site: usize, press: &str) -> String {
        self.shared_buttons.insert(site);
        self.view_functions.constant(press, None)
    }
    pub fn one_handler(count: u32) -> Result<(), String> {
        if count > 1 {
            Err("one handler per node is required".into())
        } else {
            Ok(())
        }
    }
    pub fn handler_count(&self, plan: &Plan, count: usize) -> Result<(), String> {
        let recorded = self
            .document_handlers
            .values()
            .filter(|classes| !classes.contains("build"))
            .count();
        #[cfg(test)]
        let recorded = match self.publication_work.count_publication_handlers {
            true => (self.emitted.iter())
                .filter(|(k, classes)| k.starts_with("handler ") && !classes.contains("build"))
                .count(),
            false => recorded,
        };
        let planned = crate::regions::handler_count(plan);
        // A refused handler has its own message, and no record.
        let refused = (self.refusals.keys())
            .filter_map(|(site, ..)| site.strip_prefix("handler:"))
            .collect::<BTreeSet<_>>();
        if count == recorded && count <= planned && planned - count <= refused.len() {
            Ok(())
        } else {
            Err(format!(
                "Handler census: {count} emitted, {recorded} recorded, {planned} planned{}",
                self.miscounted(plan)
            ))
        }
    }

    /// The handlers that the plan and the script do not share, by their places in the source.
    fn miscounted(&self, plan: &Plan) -> String {
        const NAMED: usize = 10;
        let id = |key: &str, kind| key.strip_prefix(kind)?.parse::<u32>().ok();
        let recorded: BTreeSet<_> = (self.document_handlers.iter())
            .filter(|(_, classes)| !classes.contains("build"))
            .filter_map(|(key, _)| id(key, "handler "))
            .collect();
        let refused: BTreeSet<_> = (self.refusals.keys())
            .filter_map(|(site, ..)| id(site, "handler:"))
            .collect();
        let planned: BTreeSet<_> = (crate::regions::planned_handlers(plan))
            .map(|id| id.0)
            .collect();
        let lost = &(&planned - &recorded) - &refused;
        let extra = &recorded - &planned;
        let mut text = String::new();
        for (what, ids) in [
            ("Planned and not emitted", lost),
            ("Emitted and not planned", extra),
        ] {
            // Copies of a component share their places.
            let mut places = BTreeMap::<String, usize>::new();
            for (site, node) in plan.nodes.iter().enumerate() {
                for handler in node.handlers.iter().filter(|id| ids.contains(&id.0)) {
                    let place = handler_place(plan, site, handler);
                    *places.entry(place).or_default() += 1;
                }
            }
            let mut names = Vec::new();
            let mut rest = ids.len();
            for (place, copies) in places.into_iter().take(NAMED) {
                rest -= copies;
                names.push(if copies == 1 {
                    place
                } else {
                    format!("{place} ({copies} times)")
                });
            }
            if !names.is_empty() {
                text.push_str(&format!(". {what}: {}", names.join(", ")));
                text.push_if(rest > 0, &format!(" and {rest} more"));
            }
        }
        text
    }

    pub fn want(&mut self, key: String) {
        self.expected.insert(key);
    }
    pub fn record(&mut self, key: String, class: &'static str) {
        let key: Arc<str> = key.into();
        if key.starts_with("handler ") {
            let classes = self.document_handlers.entry(key.clone()).or_default();
            classes.insert(class);
        }
        self.emitted.entry(key).or_default().insert(class);
    }
    pub(crate) fn control_number(&self, site: usize) -> Option<usize> {
        self.control_paint
            .contains_key(&site)
            .then_some(site)
            .or_else(|| self.control_aliases.get(&site).copied())
    }

    /// Keeps the rule of a pressed style that a script can select.
    pub(crate) fn press_rule(&mut self, site: usize, rule: &str) {
        let rules = self.control_paint.entry(site).or_default();
        if !rules.contains(rule) {
            rules.push_str(rule);
        }
        self.press_rules.push((site, rule.to_owned()));
    }
    pub fn drops(&self, _key: &str) -> bool {
        #[cfg(test)]
        return self.omit.as_deref() == Some(_key);
        #[cfg(not(test))]
        false
    }
    pub fn plan(&mut self, plan: &Plan) {
        for (idx, node) in plan.nodes.iter().enumerate() {
            let node_id = exact_plan::NodesId(idx as u32);
            if self.spare(plan, &node) {
                continue;
            }
            self.expected.extend(sites(node_id, &node));
            if !crate::regions::emitted_node(plan, &node) {
                self.unshown(plan, node_id, &node);
            }
        }
        self.expected
            .extend((0..plan.resources.len()).map(|id| format!("resource {id}")));
    }
    /// Each document numbers the resources that its own page reads (`page_data`), so the
    /// publication as a whole accounts for none.
    pub(crate) fn own_resources(&mut self) {
        self.mixed = true;
        self.expected.retain(|key| !key.starts_with("resource "));
    }
    /// Whether the row only keeps a number free in a view of `exact dev` (LLP 1243.001 D6). It is no
    /// part of the app, so nothing accounts for it.
    fn spare(&self, plan: &Plan, node: &exact_plan::NodesRow) -> bool {
        self.dev_split && node.arm.is_some_and(|arm| !plan.baked_arm(arm))
    }
    /// Settle only sites absent from every document and template.
    pub(crate) fn unshown(
        &mut self,
        plan: &Plan,
        node_id: exact_plan::NodesId,
        node: &exact_plan::NodesRow,
    ) {
        if self.spare(plan, node) {
            return;
        }
        for key in sites(node_id, node) {
            if !self.emitted.contains_key(key.as_str()) && !self.drops(&key) {
                self.record(key, "build");
            }
        }
    }
    pub fn finish(
        &mut self,
        plan: &Plan,
        live: bool,
        documents: &[(String, String)],
        map: &contract::SourceMap,
        app: &std::path::Path,
    ) -> Result<(), Box<exact_diag::Diagnostic>> {
        let shown_arms = std::cell::LazyCell::new(|| crate::focus::shown_arms(plan));
        let shows =
            |arm: Option<exact_plan::ArmsId>| arm.is_none_or(|arm| shown_arms[arm.0 as usize]);
        let writes = |view: &Plan| {
            let actions = active::action_roots(view, |parent, arm| {
                shows(arm) && crate::regions::included(view, parent, arm)
            });
            active::stores(view, actions, false)
        };
        let written = std::cell::LazyCell::new(|| writes(plan));
        for (idx, node) in plan.nodes.iter().enumerate() {
            let node_id = exact_plan::NodesId(idx as u32);
            if sites(node_id, &node).all(|key| self.emitted.contains_key(key.as_str())) {
                continue;
            }
            if !shows(node.arm) || !crate::regions::included(plan, node.parent, node.arm) {
                self.unshown(plan, node_id, &node);
            } else if !live || self.mixed {
                for id in node.bindings.iter() {
                    let key = binding_key(node_id, id);
                    if !self.emitted.contains_key(key.as_str())
                        && !active::reads_any(plan, plan.binding(id).expr, &written)
                    {
                        self.record(key, "build");
                    }
                }
            }
        }
        let mut failures = self.failures();
        let mut views = Vec::new();
        if !failures.is_empty() && !plan.routes.is_empty() {
            views = crate::regions::route_views(plan, documents);
            // Each page of an app without a routed session starts from the first values, so a
            // write on another page changes nothing here. A script with turns still has to hold the
            // binding.
            let apart = !crate::routes::stateful(plan);
            let written: Vec<_> = (views.iter())
                .map(|view| std::cell::LazyCell::new(move || writes(view)))
                .collect();
            for (idx, node) in plan.nodes.iter().enumerate() {
                let node_id = exact_plan::NodesId(idx as u32);
                let pages: Vec<_> = (views.iter().zip(&written).enumerate())
                    .filter(|(_, (view, _))| crate::regions::included(view, node.parent, node.arm))
                    .collect();
                if pages.is_empty() {
                    self.unshown(plan, node_id, &node);
                } else if apart && !pages.iter().any(|(route, _)| self.scripted.contains(route)) {
                    for id in node.bindings.iter() {
                        let key = binding_key(node_id, id);
                        let expr = plan.binding(id).expr;
                        if !self.emitted.contains_key(key.as_str())
                            && !self.drops(&key)
                            && !(pages.iter())
                                .any(|(_, (view, written))| active::reads_any(view, expr, written))
                        {
                            self.record(key, "build");
                        }
                    }
                }
            }
            failures = self.failures();
        }
        if failures.is_empty() {
            return Ok(());
        }
        Err(Self::unaccounted(plan, &views, map, app, &failures).into())
    }

    fn unaccounted(
        plan: &Plan,
        views: &[Plan],
        map: &contract::SourceMap,
        app: &std::path::Path,
        failures: &[String],
    ) -> exact_diag::Diagnostic {
        let items = format!("Unaccounted plan items: {}", failures.join(", "));
        let mut lost = (plan.nodes.iter().enumerate()).filter(|(idx, node)| {
            sites(exact_plan::NodesId(*idx as u32), node)
                .any(|key| failures.binary_search(&key).is_ok())
        });
        let first = lost.next();
        // A route with no sample can leave a nested view undecided. Point to the
        // route test around the view, even when the missing item is inside a match.
        if !views.is_empty() {
            let guards = crate::regions::route_guard_regions(plan);
            // A condition can compute with the route, as `top(nav).name.length > 20` does.
            let route = plan.router.map(|slot| slot.0).into_iter().collect();
            let reads_route = |id: exact_plan::RegionsId| {
                let region = plan.region(id);
                region.kind != exact_plan::RegionKind::Each
                    && active::reads_any(plan, region.subject, &route)
            };
            let condition = first.iter().cloned().chain(lost).find_map(|(_, node)| {
                plan.lexical_arms(node.arm)
                    .into_iter()
                    .rev()
                    .find_map(|(_, id)| {
                        if !(guards.contains(&id.0) || reads_route(id))
                            || !views.iter().any(|view| {
                                view.route_arm(id.0).is_none()
                                    && crate::regions::included(view, node.parent, node.arm)
                            })
                        {
                            return None;
                        }
                        crate::provenance::first_line(map, map.region(id.0 as usize)?, app)
                    })
            });
            if let Some((condition, at)) = condition {
                let mut refused = refusal(
                    STATIC,
                    format!("The web build cannot tell which routes show the view under `{condition}`. {items}"),
                    r#"Use a separate `top(nav).name == "route"` test for each route that shows this view, replacing `route` with its name"#,
                );
                refused.range = Some(at);
                return refused;
            }
        }
        let mut refused = refusal(
            STATIC,
            format!("{items}. The web build could not verify the output for this declaration"),
            "Isolate the highlighted declaration in a small app and report it with this message",
        );
        let range = |site| crate::provenance::range(map, site, app).ok();
        refused.range = first.and_then(|(site, _)| range(site)).or_else(|| {
            failures.iter().find_map(|key| {
                let (kind, id) = key.split_once(' ')?;
                match kind {
                    "resource" => {
                        let at = map.resource_source(exact_plan::ResourcesId(id.parse().ok()?))?;
                        crate::provenance::span(map, at, app).ok()
                    }
                    "property" | "style" => range(id.split_once(':')?.0.parse().ok()?),
                    _ => None,
                }
            })
        });
        refused
    }

    /// The items that no document or script accounts for.
    fn failures(&self) -> Vec<String> {
        let unsettled = |key: &&String| {
            self.emitted.get(key.as_str()).is_none_or(|c| {
                c.iter().count() != 1 && !(self.mixed && c.iter().eq(["markup", "script"]))
            })
        };
        self.expected.iter().filter(unsettled).cloned().collect()
    }
}

fn handler_place(plan: &Plan, site: usize, id: exact_plan::HandlersId) -> String {
    let handler = plan.handler(id);
    let event = plan
        .view_event_name(&handler)
        .unwrap_or(handler.event.name());
    let element = plan
        .places
        .and_then(|(map, app)| crate::provenance::element(map, site, app));
    match element {
        Some((place, element)) => format!("{place} `{event}` on `{element}`"),
        None => format!("`{event}` of node {site}"),
    }
}

/// Nodes can share a binding range, so a binding is accounted for at each node.
pub(crate) fn binding_key(node: exact_plan::NodesId, id: exact_plan::BindingsId) -> String {
    format!("binding {}:{}", node.0, id.0)
}

pub(crate) fn sites(
    node_id: exact_plan::NodesId,
    node: &exact_plan::NodesRow,
) -> impl Iterator<Item = String> + '_ {
    let handlers = node.handlers.iter().map(|id| format!("handler {}", id.0));
    handlers.chain(node.bindings.iter().map(move |id| binding_key(node_id, id)))
}

#[cfg(test)]
impl Census {
    pub(crate) fn observe_routes(&self, plan: &mut Plan) {
        plan.facts.scan_route_patterns = self.scan_route_patterns;
        plan.facts.publication_work = self.publication_work.clone();
    }
}
