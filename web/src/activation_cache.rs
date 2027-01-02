//! Pure-input memoization of `resource::script` across concrete documents of a publication
//! (`LLP 1243.001` D4).
//!
//! Large multi-document publications (`apps/shop`, Curve B1, Curve E2 with 256+ interactive
//! `pages="@static"` documents) project many concrete documents that share identical
//! `resource::script` inputs. This module captures the complete set of inputs that
//! `resource::script` reads from `Plan`, `Page`, and `Census` into an explicit hashable key
//! `ActivationInput`, stores the emitted `ActivationOutput`, and replays it identically on
//! cache hits. Route workers share one cache. A worker that needs a script another one is
//! computing waits for it.

use crate::census::{Census, Records};
use crate::plan::{Facts, Plan};
use crate::projection::{styles::LayoutDefaults, Page};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};

/// Complete key of every input `resource::script` reads across documents of one publication.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ActivationInput {
    route_arms: Option<BTreeMap<u32, usize>>,
    cold: crate::control::ColdControls,
    /// The script reads these two fields of `page.request_head`. Its `html` names the route.
    request_head_sources: BTreeSet<usize>,
    request_head_eager: bool,
    tab_keys: crate::tab_keys::Selection,
    fragment_mode: Option<String>,
    unreachable_destructive: BTreeSet<u32>,
    viewport_bake_keys: Vec<(u32, bool)>,
    tx_constant_derives_hash: [u8; 32],
    mounted_shadows: BTreeSet<usize>,
    inline_ground: Option<u32>,
    flags: [bool; 24],
    /// What the page and earlier pages selected. The output holds the same flags after the
    /// script, so a page takes it only when it starts from the same ones.
    script_flags: ScriptFlags<bool>,
    selections: [bool; 12],
}

/// Complete output written by `resource::script` onto `Page` and `Census`.
#[derive(Default)]
pub(crate) struct ActivationOutput {
    activation: Arc<String>,
    activation_view: Option<Range<usize>>,
    activation_module: bool,
    region_edits: Vec<crate::regions::Edit>,
    control_hooks: Option<crate::control::Hooks>,
    shape_data: String,
    view_helpers: crate::expr::Helpers,
    boot: crate::tx_lazy::Boot,
    row_helpers: String,
    drag_style: String,
    css_uses_delta: Vec<(Arc<str>, usize)>,
    // Census deltas
    layout_defaults: LayoutDefaults,
    press_rules: Vec<(usize, String)>,
    ink_order: &'static str,
    route_selectors: BTreeMap<(String, String), usize>,
    mode_css: BTreeMap<(String, usize), String>,
    emitted: Records,
    document_handlers: Records,
    emitted_handlers: usize,
    local_insets: u32,
    row_tables: BTreeSet<u32>,
    covered: BTreeSet<usize>,
    list_windows: crate::list_window::Selection,
    selections: [bool; 12],
    // Plan fact flags toggled during script generation
    expr_helpers: crate::expr::Helpers,
    flags: ScriptFlags<bool>,
    materials: BTreeSet<String>,
    part_rules: BTreeSet<String>,
    local_insets_fact: u32,
}

// These selections accumulate across scripts. Use the same order to capture and replay.
fn selections<'a>(page: &'a mut Page, census: &'a mut Census) -> [&'a mut bool; 12] {
    [
        &mut page.viewport_activation,
        &mut page.has_inline_script,
        &mut page.route_href,
        &mut page.deferred_href,
        &mut page.rebind_controls,
        &mut census.root_height,
        &mut census.sides.pair,
        &mut census.sides.system,
        &mut census.sides.fixed,
        &mut census.input,
        &mut census.events_multiple,
        &mut census.editable_button_layout,
    ]
}

// Replay enables the flags captured for this script and preserves earlier selections.
type ScriptFlags<T> = [T; 21];

fn script_flags(facts: &Facts) -> ScriptFlags<&Cell<bool>> {
    [
        &facts.expr_finite,
        &facts.list_maximum,
        &facts.flat_view,
        &facts.open_row_edits,
        &facts.view_each,
        &facts.covered_regions,
        &facts.member_collection,
        &facts.member_version,
        &facts.visit_resource_inputs,
        &facts.binding_graph,
        &facts.derive_cache,
        &facts.route_href,
        &facts.fragment_href,
        &facts.route_encode,
        &facts.embed_non_doc,
        &facts.dynamic_setter,
        &facts.transition_css,
        &facts.container_units,
        &facts.emitted_press_haptic,
        &facts.scoped_dialog,
        &facts.unscoped_dialog,
    ]
}

#[derive(Clone, Default)]
struct Bounded {
    /// The finished scripts from the oldest on.
    order: VecDeque<ActivationInput>,
    /// The bytes of their text.
    bytes: usize,
    /// The bytes of the longest script so far, or none before the first one is finished.
    longest: Option<usize>,
}

#[derive(Default)]
pub(crate) struct ActivationCache {
    /// `None` while a worker computes the script.
    entries: HashMap<ActivationInput, Option<Arc<ActivationOutput>>>,
    /// The scripts that cannot be printed. Whoever tried has recorded why.
    refused: HashSet<ActivationInput>,
    /// The limits of a check, which keeps no document that could hold the scripts as well.
    bounded: Option<Bounded>,
    #[cfg(test)]
    pub(crate) hits: usize,
    #[cfg(test)]
    pub(crate) misses: usize,
    #[cfg(test)]
    waiting: usize,
}

#[derive(Default)]
pub(crate) struct SharedActivationCache {
    state: Mutex<ActivationCache>,
    ready: Condvar,
}

/// The right to compute one script. Dropping it hands over the output, or, after a refusal,
/// an error or a panic, lets a waiting worker compute the script.
struct Claim<'a> {
    cache: &'a SharedActivationCache,
    key: ActivationInput,
    output: Option<ActivationOutput>,
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        let mut cache = self.cache.lock();
        if let Some(output) = self.output.take() {
            #[cfg(test)]
            {
                cache.misses += 1;
            }
            cache.keep(&self.key, output);
        } else {
            cache.entries.remove(&self.key);
        }
        self.cache.ready.notify_all();
    }
}

/// The most text that a check keeps for documents that can repeat a script. A document past it
/// prints its script again, with the same findings. Printing takes several times the memory of the
/// script, so the workers of a check also print no more text than this at once, judged by the
/// longest script so far.
const CHECK_BYTES: usize = 64 << 20;

impl SharedActivationCache {
    /// A cache for a check, which keeps no document that could hold the scripts as well.
    pub(crate) fn for_check() -> Arc<Self> {
        let state = ActivationCache {
            bounded: Some(Default::default()),
            ..Default::default()
        };
        Arc::new(Self {
            state: state.into(),
            ..Default::default()
        })
    }

    /// A panic leaves the table whole: it is only held to look up or replace an entry.
    pub(crate) fn lock(&self) -> MutexGuard<'_, ActivationCache> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Release cached activation payloads once all route projections have completed,
    /// before `cache_session` / `tx_lazy` / `region_tx` allocate their own copies.
    pub(crate) fn clear_entries(&self) {
        let mut cache = self.lock();
        cache.entries.clear();
        if let Some(bounded) = &mut cache.bounded {
            *bounded = Default::default();
        }
    }

    /// The output for `key`, or the right to compute it.
    fn output(&self, key: ActivationInput) -> Result<Arc<ActivationOutput>, Claim<'_>> {
        let mut cache = self.lock();
        loop {
            match cache.entries.get(&key) {
                Some(Some(output)) => {
                    let output = Arc::clone(output);
                    #[cfg(test)]
                    {
                        cache.hits += 1;
                    }
                    return Ok(output);
                }
                None if cache.can_print() => break,
                _ => {}
            }
            #[cfg(test)]
            {
                cache.waiting += 1;
            }
            let woken = self.ready.wait(cache);
            cache = woken.unwrap_or_else(PoisonError::into_inner);
        }
        cache.entries.insert(key.clone(), None);
        Err(Claim {
            cache: self,
            key,
            output: None,
        })
    }
}

impl ActivationCache {
    /// Whether another worker can print a script now.
    fn can_print(&self) -> bool {
        let Some(bounded) = &self.bounded else {
            return true;
        };
        let printing = self.entries.len() - bounded.order.len();
        let longest = bounded.longest.unwrap_or(CHECK_BYTES);
        printing == 0 || (printing + 1) * longest <= CHECK_BYTES
    }

    fn keep(&mut self, key: &ActivationInput, output: ActivationOutput) {
        if let Some(Bounded {
            order,
            bytes,
            longest,
        }) = &mut self.bounded
        {
            order.push_back(key.clone());
            *bytes += output.activation.len();
            *longest = (*longest).max(Some(output.activation.len()));
            while *bytes > CHECK_BYTES && order.len() > 1 {
                let oldest = order.pop_front().expect("more than one script");
                if let Some(Some(old)) = self.entries.remove(&oldest) {
                    *bytes -= old.activation.len();
                }
            }
        }
        self.entries.insert(key.clone(), Some(Arc::new(output)));
    }

    /// Whether `resource::script` can be safely memoized for this build mode.
    pub(crate) fn eligible(plan: &Plan, census: &Census) -> bool {
        census.paint.is_none()
            && census.edit_scripts.is_none()
            && (census.development || census.sites.is_empty())
            && census.embed.is_none()
            && census.fragment.is_none()
            && plan.facts.cold_region.is_none()
    }

    pub(crate) fn key(plan: &Plan, page: &mut Page, census: &mut Census) -> ActivationInput {
        ActivationInput {
            route_arms: plan.facts.route_arms.clone(),
            cold: page.cold,
            request_head_sources: page.request_head.sources.clone(),
            request_head_eager: page.request_head.eager,
            tab_keys: plan.facts.tab_keys.clone(),
            fragment_mode: census.fragment_mode.clone(),
            unreachable_destructive: census.unreachable_destructive.iter().map(|n| n.0).collect(),
            viewport_bake_keys: plan
                .facts
                .viewport_bake
                .iter()
                .map(|(&k, (_, b))| (k, *b))
                .collect(),
            tx_constant_derives_hash: plan.facts.tx_constant_derives.hash(),
            mounted_shadows: census.mounted_shadows.clone(),
            inline_ground: census.inline_ground.map(|site| site.0),
            script_flags: script_flags(&plan.facts).map(Cell::get),
            selections: selections(page, census).map(|flag| *flag),
            flags: [
                census.pattern_cover,
                plan.facts.variable_address,
                plan.facts.late_popovers,
                census.defer_cover,
                census.defer_route_links,
                census.test_hooks,
                census.split_regions,
                census.data_regions,
                census.literal_regions,
                census.shared_region_url,
                census.region_template,
                census.route_launch,
                page.cold_control.is_some(),
                page.initial_read,
                page.window_baked,
                page.covered,
                // A control writer already removes the script on every document.
                page.stamp_keys && !crate::projection::nodes::controlled(plan),
                plan.facts.mounted_turn,
                plan.facts.live_length,
                census.row_markup.is_some(),
                plan.facts.tx_split,
                plan.facts.release_single_session,
                census.css_sheet.enabled,
                crate::mutation::large_start(page),
            ],
        }
    }

    pub(crate) fn run(plan: &Plan, page: &mut Page, census: &mut Census) -> Result<(), String> {
        census.press_rules.clear();
        let cache = census.activation_cache.clone();
        let Some(cache) = cache.filter(|_| Self::eligible(plan, census)) else {
            census.taken_scripts.last = Weak::new();
            return crate::resource::script(plan, page, census);
        };
        let key = Self::key(plan, page, census);
        if cache.lock().refused.contains(&key) {
            census.taken_scripts.last = Weak::new();
            census.refused += 1;
            return Ok(());
        }
        let refused = census.refused;
        let mut claim = match cache.output(key) {
            Ok(output) => {
                apply_output(plan, page, census, &output);
                return Ok(());
            }
            Err(claim) => claim,
        };
        census.taken_scripts.last = Weak::new();
        let prev_emitted_handlers = census.emitted_handlers;
        let prev_css_uses = census.css_sheet.snapshot_uses();
        // What the document's own markup selected is not the script's.
        let materials = plan.facts.materials.take();
        let part_rules = plan.facts.part_rules.take();
        let layout_defaults = std::mem::take(&mut census.layout_defaults);
        // The entry holds what this script adds, not what earlier documents emitted.
        let emitted = std::mem::take(&mut census.emitted);
        #[cfg(test)]
        if census.publication_work.count_publication_handlers {
            census.emitted.clone_from(&emitted);
        }
        let printed = crate::resource::script(plan, page, census);
        let own = std::mem::replace(&mut census.emitted, emitted);
        include(&mut census.emitted, &own);
        if printed.is_err() || census.refused != refused {
            cache.lock().refused.insert(claim.key.clone());
        }
        printed?;
        if census.refused == refused {
            claim.output = Some(ActivationOutput {
                activation: Arc::clone(&page.activation),
                activation_view: page.activation_view.clone(),
                activation_module: page.activation_module,
                region_edits: page.region_edits.clone(),
                control_hooks: page.control_hooks.clone(),
                shape_data: page.shape_data.clone(),
                view_helpers: page.view_helpers,
                boot: page.boot,
                row_helpers: page.row_helpers.clone(),
                drag_style: page.drag_style.clone(),
                css_uses_delta: census.css_sheet.diff_uses(&prev_css_uses),
                layout_defaults: census.layout_defaults,
                press_rules: std::mem::take(&mut census.press_rules),
                ink_order: census.ink_order,
                route_selectors: census.route_selectors.clone(),
                mode_css: census.mode_css.clone(),
                emitted: own,
                document_handlers: census.document_handlers.clone(),
                emitted_handlers: census
                    .emitted_handlers
                    .saturating_sub(prev_emitted_handlers),
                local_insets: census.local_insets,
                row_tables: census.row_tables.clone(),
                covered: census.covered.clone(),
                list_windows: census.list_windows,
                expr_helpers: plan.facts.expr_helpers.get(),
                flags: script_flags(&plan.facts).map(Cell::get),
                selections: selections(page, census).map(|flag| *flag),
                materials: plan.facts.materials.borrow().clone(),
                part_rules: plan.facts.part_rules.borrow().clone(),
                local_insets_fact: plan.facts.local_insets.get(),
            });
        }
        drop(claim);
        plan.facts.materials.borrow_mut().extend(materials);
        plan.facts.part_rules.borrow_mut().extend(part_rules);
        census.layout_defaults.include(&layout_defaults);
        Ok(())
    }
}

/// Adds the records of one script. A script of the whole app has about as many as the census, so
/// this walks the two sorted tables side by side. It searches for the few of a single page.
pub(crate) fn include(into: &mut Records, from: &Records) {
    if from.len() < into.len() / 16 {
        for (key, classes) in from {
            match into.get_mut(key) {
                Some(own) => own.extend(*classes),
                None => _ = into.insert(key.clone(), *classes),
            }
        }
        return;
    }
    let mut known = into.iter_mut().peekable();
    let mut new = Vec::new();
    for (key, classes) in from {
        while known.next_if(|(other, _)| *other < key).is_some() {}
        match known.next_if(|(other, _)| *other == key) {
            Some((_, own)) => own.extend(*classes),
            None => new.push((key.clone(), *classes)),
        }
    }
    into.extend(new);
}

/// The shared scripts that a census has taken over. A page that repeats one adds no records.
#[derive(Default)]
pub(crate) struct Taken {
    scripts: Vec<Weak<ActivationOutput>>,
    /// The script of the last page, unless that page printed its own. Two scripts can select a
    /// route by the same call, and the later one counts.
    last: Weak<ActivationOutput>,
}

impl Taken {
    /// Whether the census lacks the records of `out`, and whether it lacks the selectors.
    fn take(&mut self, out: &Arc<ActivationOutput>) -> (bool, bool) {
        let out = Arc::downgrade(out);
        let records = !self.scripts.iter().any(|taken| taken.ptr_eq(&out));
        if records {
            self.scripts.push(out.clone());
        }
        let selectors = !self.last.ptr_eq(&out);
        self.last = out;
        (records, selectors)
    }
}

fn apply_output(plan: &Plan, page: &mut Page, census: &mut Census, out: &Arc<ActivationOutput>) {
    page.activation = Arc::clone(&out.activation);
    census.css_sheet.replay_uses(&out.css_uses_delta);
    page.activation_view.clone_from(&out.activation_view);
    page.activation_module = out.activation_module;
    page.region_edits.clone_from(&out.region_edits);
    page.control_hooks.clone_from(&out.control_hooks);
    page.shape_data.clone_from(&out.shape_data);
    page.view_helpers = out.view_helpers;
    page.boot = out.boot;
    page.row_helpers.clone_from(&out.row_helpers);
    page.drag_style.clone_from(&out.drag_style);

    census.layout_defaults.include(&out.layout_defaults);
    for (site, rule) in &out.press_rules {
        census.press_rule(*site, rule);
    }
    if !out.ink_order.is_empty() {
        census.ink_order = out.ink_order;
    }
    let (records, selectors) = census.taken_scripts.take(out);
    if records {
        plan.count_shared_visits(out.emitted.len());
        include(&mut census.emitted, &out.emitted);
    }
    if selectors {
        for (k, v) in &out.route_selectors {
            if census.route_selectors.get(k) != Some(v) {
                census.route_selectors.insert(k.clone(), *v);
            }
        }
    }
    for (k, v) in &out.mode_css {
        if census.mode_css.get(k) != Some(v) {
            census.mode_css.insert(k.clone(), v.clone());
        }
    }
    include(&mut census.document_handlers, &out.document_handlers);
    census.emitted_handlers += out.emitted_handlers;
    census.local_insets |= out.local_insets;
    census.row_tables.extend(out.row_tables.iter().copied());
    census.covered.extend(out.covered.iter().copied());
    census.list_windows.merge_from(&out.list_windows);

    let facts = &plan.facts;
    let materials = out.materials.clone();
    facts.materials.borrow_mut().extend(materials);
    let part_rules = out.part_rules.clone();
    facts.part_rules.borrow_mut().extend(part_rules);
    facts.expr_helpers.set(out.expr_helpers);
    facts
        .local_insets
        .set(facts.local_insets.get() | out.local_insets_fact);
    for (flag, enabled) in selections(page, census).into_iter().zip(out.selections) {
        *flag |= enabled;
    }
    for (flag, enabled) in script_flags(facts).into_iter().zip(out.flags) {
        if enabled {
            flag.set(true);
        }
    }
}

#[cfg(test)]
#[path = "activation_cache_tests.rs"]
mod tests;
