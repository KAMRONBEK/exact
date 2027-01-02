//! Transactional mutation lowering, compared with the runner (LLP 1172.011 E10).
use crate::control_emission::{choose, optional, pick};
use crate::events::Template;
use crate::plan::Plan;
use crate::tx_patch::First;
use crate::{
    census::Census,
    projection::Page,
    resource::{quote, slots, sources, view},
    window_mode,
};
use exact_plan::{Opcode, TypeKind};
type Checked<T> = Result<T, String>;

const COLD_TRANSPORT_MIN_VIEW_ROWS: usize = 1200;
/// The elements of a document whose start can be a long task on a phone.
const LARGE_START: usize = 500;
pub(crate) const BIND_STYLE: &str =
    "if(name==='style'){hostBindStyle(node,row.attrs['data-site'],value);continue;}";

pub(crate) fn large_view(shell: &Plan) -> bool {
    shell.nodes.len()
        + shell.regions.len()
        + shell.arms.len()
        + shell
            .bindings
            .iter()
            .filter(|b| !crate::projection::props::hatch(b))
            .count()
        >= COLD_TRANSPORT_MIN_VIEW_ROWS
}

/// Whether the document shows enough elements that its start should pause.
pub(crate) fn large_start(page: &Page) -> bool {
    page.keyed >= LARGE_START
}

/// What the stages of a script ask about its page and the build.
#[derive(Clone, Copy)]
struct Build {
    development: bool,
    routed: bool,
    route_blur: bool,
    startup: bool,
    launch: bool,
    platform: bool,
    delivery: bool,
    data_module: bool,
    instances: bool,
    has_kept: bool,
    viewport_lists: bool,
    cold_patch: bool,
    cooperative: bool,
    retire: bool,
    hover: bool,
    guards: bool,
    focus: bool,
    variable_address: bool,
    journal: bool,
    late: bool,
    popovers: bool,
    locale: bool,
    persisted: bool,
    component_keys: bool,
    restore_controls: bool,
    fast_adopt: bool,
    panes: bool,
    shaped: bool,
    offsets: bool,
}

/// Whether `send` queues arguments for a request that can fail before transport.
pub(crate) fn preparation_failures(plan: &Plan) -> bool {
    let handlers = !plan.mutation_failures.is_empty();
    let prepares = handlers || sources::queued(plan);
    !plan.mutations.is_empty()
        && plan.fetches.iter().any(|f| {
            plan.fetch_server(f).is_some()
                || prepares
                    && (!f.headers.is_empty()
                        || plan.str(f.origin) == exact_plan::Plan::SERVING_ORIGIN)
        })
}

pub(crate) fn script(
    plan: &Plan,
    page: &mut Page,
    census: &mut Census,
    development: bool,
    authored: Option<&Plan>,
) -> Checked<()> {
    use crate::active::events;
    use exact_plan::EventKind as E;
    crate::commands::share_dialog_copies(plan, authored)?;
    plan.facts
        .length_stops
        .get_or_init(|| census.length_stops.clone());
    let plan_hover = events::hover(authored.unwrap_or(plan));
    let popovers = crate::commands::popovers(authored.unwrap_or(plan), census.fragment.is_some());
    let cold = plan.facts.cold_region.is_some();
    let detached = census.literal_regions && !census.split_regions;
    let kinds = if cold {
        crate::regions::handlers(plan)
    } else {
        events::kinds(plan)
    };
    let hover = kinds.contains(&E::Hover);
    let retire = (if cold { hover } else { plan_hover })
        || events::picture_lifecycle(&kinds)
        || kinds.contains(&E::Beforeunload)
        || kinds.contains(&E::Resize)
        || kinds.contains(&E::Truncationchange)
        || kinds.contains(&E::Intersect)
        || kinds.contains(&E::Pointerdown);
    let platform = crate::resource::sources::platforms(plan);
    let no_requests =
        plan.fetches.is_empty() && plan.resources.is_empty() && plan.mutations.is_empty();
    if let Some(why) = crate::admission::auth::refusal(plan, census, true) {
        return Err(why.into());
    }
    let deferred_local = census.split_regions && !cold && no_requests;
    let commands = crate::commands::selected(plan);
    // A change of locale replaces only text the page already holds, so its turn settles here.
    let local = selection::local(
        plan,
        development,
        cold,
        no_requests,
        deferred_local,
        plan_hover,
    ) || commands.locale
        && !crate::commands::browser(plan)
        && no_requests
        && plan.timers.is_empty()
        && !cold;
    if census.split_regions && local {
        local_request_rows(plan)?;
    }
    let (mut reply_source, app_mutations) = host::mutation_sends(plan)?;
    // The page and the route files of a split run in one session, so they take the app's decisions.
    let app = (plan.facts.tx_split || census.region_template).then(|| plan.selection());
    let cap_plan = app.as_ref().unwrap_or(plan);
    crate::bindings::select_graph(cap_plan);
    crate::bindings::share_graph(cap_plan, plan);
    // A split's page and route files share one patcher, so any route can need it.
    let media = plan.facts.media.enabled();
    plan.facts
        .leaving
        .set(crate::leaving::held(cap_plan, media));
    let instances = selection::instances(cap_plan, authored);
    let mut instance_slots = crate::routes::InstanceSlots::select(plan, development, instances)?;
    // A task's mount retires as state of its own does.
    instance_slots.ordinary |=
        instances && crate::component_factories::mounts_tasks(plan, &instance_slots);
    let flat = selection::flat(plan, census, cold);
    plan.facts.flat_view.set(flat);
    plan.facts
        .open_row_edits
        .set(crate::tx_opt::open_row_edits(plan, development, census));
    let reached = slots(plan);
    if let Some(continuation) = authored.filter(|original| original.facts.cold_region.is_some()) {
        if reached != slots(continuation) {
            return Err("Cold entry and continuation have different slot layouts".into());
        }
    }
    let emitted_start = census.emitted_handlers;
    let mut controls = crate::control::Hooks::for_plan(
        authored.unwrap_or(plan),
        plan,
        retire,
        census.fragment.is_some(),
    );
    controls.continuation = census.split_regions;
    controls.presses = page.cold.ordered();
    controls.picks = page.cold.picks.is_some();
    controls.cold_ime = page.cold.reader;
    controls.persisted_text = page.cold.persisted_text;
    controls.keeps_visits = instance_slots.keeps();
    if !census.split_regions && !plan.facts.tx_split {
        controls.fresh_only(page.cold_control.is_some(), page.cold);
    }
    controls.adopt_discrete = page.cold.discrete && !controls.activates_early();
    use crate::regions::Edit;
    let mut js = String::with_capacity(4096);
    js.push_str(crate::expr::SCRIPT_START);
    const ROOT: &str = "const r=document.currentScript.parentElement;";
    // The shared data runtime removes its script and passes the root to the activation.
    let data_module = census.data_regions && !cold;
    let module_url = data_module
        || plan
            .facts
            .cold_region
            .as_ref()
            .is_some_and(|cold| cold.module_url);
    if census.split_regions {
        page.region_edits
            .push(Edit::at(js.len(), ROOT, String::new()));
    }
    let remove = if data_module {
        ""
    } else if module_url {
        js.push_str("const r=regionScript.parentElement;");
        "regionScript.remove();"
    } else if let Some(id) = &census.fragment {
        let root = crate::embed_build::fragment_root(id);
        js.push_str(&format!("const r={root};"));
        "document.currentScript?.remove();"
    } else {
        js.push_str(ROOT);
        if census.shell_entry.is_some() {
            // Capture the address before removing this script. The import runs later.
            js.push_str(r"const $appEntry=document.currentScript.dataset.exactModule;if(!/^\/exact-app-modules\/[a-f0-9]{12}\/index\.m?js$/.test($appEntry))throw Error('Invalid app module');");
        }
        if crate::texts::separate(plan, census) {
            // attach_launch schedules a microtask to retire unclaimed requests. Wait here
            // so the opening turn can claim the replies before that microtask runs.
            js.push_str(&crate::texts::open(plan, census)?);
            ""
        } else {
            "document.currentScript.remove();"
        }
    };
    if cold || census.split_regions {
        js.extend(crate::press_keys::split(plan));
    } else if !data_module && !census.tx_split && census.embed.is_none() {
        let start = js.len();
        js.extend(crate::press_keys::held(authored.unwrap_or(cap_plan), false));
        page.boot.held_len = js.len() - start;
    }
    if let Some(drag) = crate::height_drag::selected(plan) {
        page.drag_style = drag.style()?;
        drag.script(&mut js);
    }
    let launch = !page.request_head.sources.is_empty();
    let routed = crate::routes::activated(plan, development);
    let standalone =
        routed && local && !development && selection::standalone(authored.unwrap_or(plan), census);
    if standalone {
        js.push_str(&crate::routes::codec::opening(plan));
        js.push_str(&crate::routes::opening_address());
    }
    let routed = routed && !standalone;
    let route_blur = routed && crate::active::departing_field(plan);
    plan.facts.route_blur.set(route_blur);
    controls.route_blur = route_blur;
    let kept_windows = if routed {
        crate::list_window::kept_ports(
            cap_plan,
            crate::resource::repeat_keys_qualified(plan, instances, census),
        )
    } else {
        None
    };
    // Count the authored view before launch sharing and mode-specific lowering.
    let shell = authored.unwrap_or(plan);
    let startup = routed && page.initial_read && !platform && large_view(shell);
    if launch {
        js.push_str(&crate::routes::requests::attach_launch(plan, startup));
        js.push_if(development, "r.routeRequestWork=launch.work;");
    }
    js.push_str(&page.cold.replay(plan));
    let startup_readers = startup && controls.has_field_readers();
    let restore_controls = startup_readers && !controls.keeps_visits;
    controls.startup_restore = restore_controls;
    let bootstrap = controls.bootstrap(startup, page.cold.actions() && page.cold.choice_reader)?;
    if census.split_regions && !controls.retire().is_empty() {
        page.region_edits.push(Edit::template(
            js.len(),
            &bootstrap,
            "r.addEventListener('input',controlObserve,true);",
            "regionListen(r,'input',controlObserve,true);",
        )?);
    }
    if census.split_regions && controls.change {
        page.region_edits.push(Edit::template(
            js.len(), &bootstrap, "const controlOffers=r._controlOffers??=new Set();",
            "const controlOffers=r._controlOffers??new Set();regionSetup.push(()=>{r._controlOffers??=controlOffers;});",
        )?);
    }
    js.push_str(&bootstrap);
    let shape_start = js.len();
    let shapes = plan
        .facts
        .shapes
        .get_or_init(|| crate::shapes::Shapes::select(plan, census));
    let remove_script = page.cold.actions() || crate::projection::nodes::controlled(plan);
    if remove_script {
        if census.split_regions {
            page.region_edits
                .push(Edit::at(js.len(), remove, String::new()));
        }
        js.push_str(remove);
    }
    if development {
        js.push_str("const $work={derives:{},bindings:0,writes:0,parses:0,turns:0,leafWork:0");
        js.push_if(platform, ",rowVisits:0,patchRows:0,domScans:0");
        js.push_str("};r.turnWork=$work;");
    }
    let maximum_start = js.len();
    if let Some(cold) = &plan.facts.cold_region {
        js.push_str(&cold.prelude);
    }
    let delivery = !cold && !local;
    let kept_indices = (delivery && !development)
        .then(|| crate::web_keep::eligible_indices(plan, census))
        .unwrap_or_default();
    let has_kept = !kept_indices.is_empty();
    // A tab panel can contain a stack of visits without its own Back action.
    let tabpanel = crate::output::plan_has_tabpanel(plan);
    let panes =
        crate::routes::joined(plan) && (tabpanel || crate::resource::outlet_key(plan).is_some());
    let picture_refresh =
        plan.facts.kept_pictures.is_some() && crate::routes::requests::refreshable(plan);
    if routed {
        let split_active = crate::routes::split::active(plan, census);
        let cover = crate::output::covering_script_if(
            plan,
            panes && !page.covered && census.embed.is_none() && !split_active,
        );
        if census.split_regions && !cover.is_empty() {
            page.region_edits.push(Edit::covering(js.len(), &cover));
        }
        js.push_str(&cover);
        // Split documents share one navigation module and must agree on when to load it.
        let defer_nav =
            plan.facts.tx_split && crate::tx_opt::defer_nav_eligible(cap_plan, census, startup);
        if data_module && plan.facts.route_options.client_shell {
            census.shell_codec = Some(crate::regions::data_split::shell_codec(
                plan, launch, &mut js,
            ));
        } else if !launch && !census.region_template && !defer_nav {
            if census.shared_region_url {
                page.region_edits.push(Edit::route_url(js.len()));
            } else {
                js.push_str(&crate::routes::prelude(plan, true, split_active));
            }
        }
        plan.facts.embed_non_doc.set(
            census
                .embed
                .as_ref()
                .is_some_and(|e| e.history != crate::route_embed::HistoryMode::Document),
        );
        js.push_if(route_blur, "const routeBlur={};");
        let build_session = |deferred_local, has_continuation| {
            let options = crate::routes::Session {
                deferred_local,
                cold_opener: false,
                has_continuation,
                startup: startup && !has_continuation,
                data_module,
                kept_windows: kept_windows.unwrap_or_default(),
                hydrate: has_kept,
            };
            let mut session = crate::routes::session(plan, options)?;
            if picture_refresh && !deferred_local && !crate::tx_opt::no_resources(plan, development)
            {
                session.after(
                    "function routeGates(){",
                    "pictureGates(runRouteGates)}function runRouteGates(){",
                )?;
            }
            Ok::<_, String>(session)
        };
        let full_session = build_session(local, false)?;
        let session = if defer_nav {
            crate::tx_opt::cold_nav_core(plan, &full_session)?
        } else {
            full_session
        };
        if census.split_regions {
            let continuation = build_session(deferred_local, true)?;
            page.region_edits
                .push(Edit::at(js.len(), &session, continuation));
        }
        page.boot.session = js.len() - crate::expr::SCRIPT_START.len();
        page.boot.session_len = session.len();
        if defer_nav {
            page.boot.nav = Some(
                session
                    .find(crate::tx_opt::TX_COLD_NAV_MARK)
                    .ok_or("Missing cold navigation initializer")?,
            );
        }
        js.push_str(&session);
    }
    let texts = crate::texts::runtime(plan, census)?;
    if census.split_regions && crate::texts::loads(plan) {
        (page.region_edits).extend(crate::texts::continued(plan, &texts, js.len()));
    }
    js.push_str(&texts);
    let persisted_slots = crate::web_persist::eligible_slots(plan, census, &reached);
    if !persisted_slots.is_empty() {
        js.push_str(&crate::web_persist::runtime(
            plan,
            &persisted_slots,
            census,
        )?);
    } else if crate::commands::selected(plan).forgets {
        js.push_str("const persistForget=(_,value)=>value;");
    }
    let adoption_inputs =
        crate::viewport_list::select(plan, !persisted_slots.is_empty(), page.window_baked);
    let mut published = String::new();
    let initial = js.len();
    for (i, id) in reached.iter().enumerate() {
        census.record(format!("slot {id}"), "script");
        let mut init = crate::resource::sources::initial(plan, *id, census);
        if crate::texts::writes(plan).any(|slot| slot == *id) {
            init = crate::texts::first(plan, census, init);
        }
        if !persisted_slots.is_empty() && adoption_inputs.defaults.contains(id) {
            write!(published, "s{i}={init};").unwrap();
        }
        let init = crate::web_persist::wrap_init(&persisted_slots, i, init);
        let declaration = format!("let s{i}={init};");
        if census.split_regions {
            page.region_edits.push(Edit::at(
                js.len(),
                &declaration,
                format!(
                    "let s{i}=Object.hasOwn(regionState.slots,{i})?regionState.slots[{i}]:{init};"
                ),
            ));
        }
        js.push_str(&declaration);
    }
    let initializers = crate::resource::sources::root_initializers(plan, census);
    let late = initializers.is_some();
    if let Some(initializers) = initializers {
        js.push_str(&initializers);
    }
    let mut early_equality = js[initial..].contains("equal(");
    use std::fmt::Write;
    js.push_str("const read=()=>[");
    let start = js.len();
    for i in 0..reached.len() {
        let _ = write!(js, "{}s{i}", if i > 0 { "," } else { "" });
    }
    let values = start..js.len();
    // Row defaults never change. Only session slots need setters for edits
    // and rollback. Pages with mutations already stage their writes together.
    let session = || {
        reached
            .iter()
            .enumerate()
            .filter(|(_, id)| plan.slots[**id as usize].owner.is_none())
    };
    let sparse = instances
        && !cold
        && plan.mutations.is_empty()
        && plan.direct_local_defaults()
        && session().count() * 4 <= reached.len();
    if sparse {
        js.push_str("],$setSlot=[");
        let mut next = 0;
        for (i, _) in session() {
            js.extend(std::iter::repeat_n(',', i - next));
            let _ = write!(js, "v=>s{i}=v,");
            next = i + 1;
        }
        js.push_str("],restore=v=>$setSlot.forEach((set,i)=>set(v[i]))");
    } else {
        js.push_str("],restore=v=>{[");
        js.extend_from_within(values);
        js.push_str("]=v}");
    }
    if !plan.mutations.is_empty() {
        js.push_str(",writes=[");
        for (i, id) in reached.iter().enumerate() {
            let p = plan
                .mutations
                .iter()
                .position(|m| m.slot.0 == *id)
                .map_or(-1, |i| i as isize);
            let _ = write!(js, "{}{p}", if i > 0 { "," } else { "" });
        }
        js.push(']');
    }
    js.push(';');
    let preparation_failures = preparation_failures(plan);
    if crate::resource::sources::extended(plan) {
        let mut helpers = crate::resource::sources::common_helpers(plan);
        if preparation_failures {
            helpers.patch(
                "would have a line break');",
                "would have a line break',{cause:'error'});",
            )?;
        }
        js.push_str(&helpers);
    }
    let write_start = js.len();
    js.push_str(if sparse {
        "function applyWrite(i,v){$setSlot[i](v);}"
    } else {
        crate::tx_opt::apply_write(plan, development)
    });
    let write_span = write_start..js.len();
    let direct = routed && !launch && crate::routes::requests::scalar_reads(plan);
    reply_source |= crate::tx_opt::emit_source_tables(
        plan,
        development,
        &reached,
        page,
        census,
        &mut js,
        direct,
    )?;
    js.push_str("];const k='';");
    if crate::routes::joined(plan) {
        js.push_str("const items=[];");
    }
    let guards = routed && !plan.route_guards.is_empty();
    if guards {
        let checks = crate::routes::emit_guards(plan, &reached)?;
        early_equality |= !startup && checks.contains("equal(");
        js.push_str(&checks);
    }
    let f = &plan.facts;
    for flag in [
        &f.view_each,
        &f.range_selection,
        &f.mapped_range,
        &f.range_prior,
        &f.filtered_text,
        &f.filtered_rows,
        &f.covered_regions,
        &f.member_collection,
        &f.member_version,
        &f.visit_resource_inputs,
    ] {
        flag.set(false);
    }
    f.fixed_buttons.set(None);
    f.compared_rows.borrow_mut().clear();
    f.display_rows.borrow_mut().clear();
    let head_helpers = f.expr_helpers.take();
    census.mode_children = false;
    census.list_windows = Default::default();
    let focus = crate::commands::selected(plan).focus;
    let variable_address = f.variable_address;
    let cold_writer = !platform && !focus && !retire && (!startup_readers || controls.ordinary);
    f.keeps_static
        .set(!variable_address && cold_writer && crate::tx_opt::keeps_static(plan, census));
    let view = view(plan, None, None, census, instances);
    if plan.facts.tx_split {
        census.list_windows.include_siblings(plan, cap_plan);
    }
    page.view_helpers = f.expr_helpers.get();
    f.expr_helpers.set(head_helpers.union(page.view_helpers));
    // The opening document also patches rows from sibling route modules.
    if (f.tx_split || census.split_regions) && crate::expr::dataset::split_custom_writer(cap_plan) {
        crate::expr::Helper::Custom.require(plan);
    }
    // A split page's continuation takes over lists that the first script has already filled.
    let continued = census.split_regions && census.list_windows.enabled();
    let adopt_windows = page.window_baked || continued;
    let component_keys = !census.emitted_component_defs.is_empty();
    census.emitted_component_defs.clear();
    if crate::shapes::shares_literals(plan) {
        census.view_functions.share_reads();
    }
    let view_functions = census.view_functions.take();
    let mut view = view?;
    let direct_ranges = plan.facts.range_selection.get()
        || plan.facts.mapped_range.get()
        || plan.facts.fixed_buttons.get().is_some()
        || plan.facts.filtered_text.get();
    let ranges_only = if f.tx_split {
        instances && crate::resource::range_rows::split_ranges_only(cap_plan)
    } else {
        direct_ranges
    };
    let root_only = direct_ranges
        && ranges_only
        && (no_requests || crate::resource::sources::subscription_only(plan))
        && crate::resource::range_rows::root_cache(plan);
    let instances = instances && !root_only;
    let paths = instances.then(|| instance_slots.paths(plan, development));
    // A nested blur can replace mounted owners even on a route with no covered regions.
    let journal = plan.facts.covered_regions.get()
        || route_blur && instances && plan.facts.binding_graph.get();
    plan.facts.cache_journal.set(journal);
    if route_blur && !journal {
        js.push_script(&crate::bindings::field_runtime(plan, false));
    }
    let scoped = crate::bindings::scoped(plan) && !root_only;
    let mut head = std::mem::take(&mut js);
    let bare = delivery && crate::tx_opt::no_resources(plan, development);
    let split_reads = if data_module {
        crate::routes::requests::split_reads(plan)
    } else {
        vec![]
    };
    let transport = crate::routes::requests::Transport {
        startup,
        eager: page.request_head.eager,
        development,
        after_history: routed && crate::routes::defers_until_stamp(plan, data_module),
        keyed: crate::resource::sources::keyed(plan),
        mutations: !plan.mutations.is_empty(),
        bare,
        direct,
        app_mutations,
        copies: crate::commands::orders_sent_copies(plan),
        misfit: crate::resource::sources::misfit(plan),
        account: crate::admission::auth::declared(plan),
        modules: !plan.modules.is_empty(),
        shares: crate::commands::sends_share(plan),
        ranges: crate::text_ranges::commits(plan),
        permissions: commands.permission_send,
        models: commands.model_send,
        timeouts: plan.has_timeouts(),
        pictures: plan.has_pictures(),
        kept: plan.facts.kept_pictures.is_some(),
        split_reads: &split_reads,
    };
    if transport.mutations {
        stages::mutation_tables(plan, &mut js);
    }
    let (range_validation, mut derive_validation, boot_validation) = if f.derive_cache.get() {
        crate::derive::validation(plan)?
    } else {
        Default::default()
    };
    derive_validation.push_if(
        plan.facts.tx_split && !plan.derives.is_empty(),
        crate::region_tx::TX_VAL_MARK,
    );
    js.push_str(&range_validation);
    // The resident browser helper reads the cause on the host wire.
    let reply_cause = development && census.session_selection && reply_source;
    let read_only = crate::resource::sources::read_only(plan);
    let writes = delivery && !read_only;
    // Queue writes on a single draft. A refused view still restores the original slots.
    // Direct selection handlers write through to the live slots. A draft would overwrite them.
    let draft = root_only
        && !plan.facts.range_selection.get()
        && crate::resource::transactional(plan)
        && local
        && no_requests
        && !cold
        && !routed
        && !census.split_regions
        && plan.timers.is_empty()
        && !plan_hover
        && range_validation.is_empty();
    if draft {
        head.replace_range(write_span, "");
    }
    let runtime = if cold {
        crate::routes::select_template(
            include_str!("region-turn.js"),
            "batch",
            !plan.mutations.is_empty(),
        )
    } else {
        let mut template = host::page_request_template(
            plan,
            development,
            delivery,
            [bare, draft, preparation_failures, has_kept],
        );
        if crate::local_collection::writable(plan).next().is_some() {
            template.before(
                "/*paths.turn-enter*/",
                "const outerEdit=localEdit;try{localEdit=[];",
            )?;
            template.after("/*paths.turn-leave*/", "}finally{localEdit=outerEdit}")?;
            template.before("/*persist.commit*/", "localCommit();")?;
        }
        let cached_paths = paths.as_ref().is_some_and(|paths| paths.cache);
        template.patch(
            "/*paths.turn-enter*/",
            if cached_paths {
                "const p=paths;try{paths={};"
            } else {
                ""
            },
        )?;
        template.patch(
            "/*paths.turn-leave*/",
            if cached_paths {
                "}finally{paths=p}"
            } else {
                ""
            },
        )?;
        let template = crate::admission::auth::reply_fields(plan, &template)?;
        let template = reply_recovery(&template, reply_source, reply_cause)?;
        let template = crate::resource::request_mount(&template, plan)?;
        let template = crate::commands::turn_template(plan, &template, popovers)?;
        let mut template = template;
        if transport.ranges {
            template.before("/*persist.commit*/", "seeRanges();")?;
        }
        // A scroll or a focus change can still refuse the turn after the history stamp.
        if crate::web_persist::fences(plan) {
            template.before(
                "/*persist.commit*/",
                "if(routeFenceNext)routeFenceCommit();else ",
            )?;
        }
        let template = crate::web_persist::wire_commit(!persisted_slots.is_empty(), &template)?;
        let template = checkpoint(
            &template,
            local,
            late,
            (instances && instance_slots.snapshot(plan)).then_some(&instance_slots),
        )?;
        let mut template = plan.facts.replies.transport(plan, template, launch)?;
        if transport.pictures {
            let pictures = crate::control_emission::select_template(
                include_str!("pictures.js"),
                "kept",
                transport.kept,
            );
            let decoder = crate::image_decoder::selected(plan);
            let pictures = crate::control_emission::select_template(&pictures, "decoder", decoder);
            let embed = census.embed.is_some();
            let pictures = crate::control_emission::select_template(&pictures, "embed", embed);
            template.before("function release(){", &pictures)?;
            template.after("function release(){", "dropPictures();")?;
            if let Some(kept) = &plan.facts.kept_pictures {
                kept.link(plan, &mut template)?;
            }
        }
        let mut runtime = transaction_with_requests(
            &template,
            local,
            launch,
            transport,
            crate::resource::sources::extended(plan),
            has_kept,
            plan.facts
                .drawings
                .enabled()
                .then(|| crate::drawing::runtime(plan))
                .as_deref()
                .map(|runtime| (runtime, crate::viewport_list::enabled(plan))),
        )?;
        if transport.shares {
            runtime.push_str(&crate::outbound::script(plan));
        }
        if transport.ranges {
            runtime.push_str(&crate::text_ranges::script(plan));
        }
        if transport.permissions {
            runtime.push_str(&crate::world::permission::script(plan));
        }
        if transport.models {
            runtime.push_str(&crate::world::model::script(plan));
        }
        if transport.permissions || transport.models {
            runtime.push_str(&crate::world::model::ask(transport.models));
        }
        crate::admission::auth::runtime(plan, census.web_auth.as_ref(), data_module, runtime)?
    };
    kept::writes(plan, &mut head)?;
    let runtime = crate::bindings::cache_turn(plan, &runtime, instances, data_module)?;
    let shaped = plan
        .view_nodes()
        .any(|(site, _)| shapes.site(site).is_some());
    let offsets = crate::projection::props::offsets(plan);
    let adopt_site = stages::adopted_row(
        plan,
        page,
        census,
        &mut js,
        &controls,
        adoption_inputs,
        (shaped, offsets, focus, development),
    );
    let viewport_lists = crate::viewport_list::enabled(plan);
    // The viewport scan excludes fragment stylesheets from row removal.
    let sheet = census.fragment.is_some() && !viewport_lists;
    let ordered = root_only
        && plan.facts.fixed_buttons.get().is_none()
        && !sheet
        && (!platform || plan.regions.len() == 1 && plan.facts.mapped_range.get());
    let cold_rows = !development
        && !variable_address
        && !ordered
        && !sheet
        && !plan.facts.range_selection.get()
        && !(routed && crate::routes::split::active(plan, census))
        // Only a routed, unsplit cold patch can compare the markup again after a
        // different language loads. Other pages need the ordinary first patch.
        && (routed && !plan.facts.tx_split || !crate::texts::separate(plan, census))
        && crate::tx_opt::cold_rows(plan, census);
    let cold_patch = cold_rows
        && cold_writer
        && !viewport_lists
        && crate::tx_opt::cold_patch_eligible(plan, census);
    let first = cold_patch.then(|| {
        First::new(
            plan,
            &mut page.boot,
            [
                routed,
                has_kept,
                guards,
                crate::request_answers::enabled(plan, census),
            ],
            &crate::texts::redrawn(plan, census),
        )
    });
    if plan.facts.live_rows.borrow().kept && !cold_patch {
        return Err("A static subtree has no row, and this page's patch needs every row".into());
    }
    page.boot.cold = cold_patch
        && !module_url
        && !census.split_regions
        && !shapes.selected()
        && page.drag_style.is_empty()
        && !crate::projection::nodes::shows_several(plan);
    page.boot.early_actions = page.cold.actions();
    page.boot.early_choices = page.cold.picks.is_some();
    page.boot.queued = page.cold.queued || page.boot.early_choices;
    // Deferred activation can open a different history entry before adoption.
    let fast_adopt = cold_rows && viewport_lists && !startup;
    // The projected spans belong to the editor and have no authored child rows.
    let mut descend = String::from(pick(adopt_windows, "&&row.windowPitch===undefined"));
    let editor = f.replies.upgrade_row();
    if f.replies.upgrades() {
        descend.push_str(&format!("&&!{editor}"));
    }
    let mut adoption = if cold_patch {
        String::new()
    } else if variable_address {
        let body = optional(!adopt_site.is_empty(), || {
            let flatten = pick(viewport_lists, "rows=rowLeaves(rows);");
            format!("{flatten}const old=new Map(Array.from(parent.children,n=>[n.dataset.k,n]));for(const row of rows){{const node=old.get(row.key);if(!node)continue;{adopt_site}if(row.children{descend})adopt(node,row.children);}}")
        });
        format!("function adopt(parent,rows){{{body}}}")
    } else if fast_adopt {
        // A matching passive row can skip the first patch entirely.
        crate::control_emission::parts(crate::viewport_list::COLD, &[("adopt-site", &adopt_site)])?
    } else {
        // Document metadata has no cold child in the keyed pane.
        let head = pick(crate::head::enabled(plan), "if(parent.children.length!==rows.length)rows=rows.filter(row=>!row.attrs?.['data-head']);");
        // The fragment's stylesheet and scripts are siblings of its rows.
        let filter_root = startup || census.fragment.is_some();
        let rows = crate::viewport_list::adopt_rows(plan, development, filter_root);
        format!("function adopt(parent,rows){{{head}{rows}node.dataset.k=row.key;{adopt_site}if(row.children{descend})adopt(node,row.children);}});}}")
    };
    if f.replies.upgrades() {
        // List adoption matches a cursor before the development host checks the chosen node.
        for target in ["cursor", "node"] {
            let mismatch = format!("{target}.localName!==row.tag");
            if adoption.contains(&mismatch) {
                adoption.after(&mismatch, &format!("&&!({editor}&&{target}._styled)"))?;
            }
        }
    }
    let symbols = f.live_rows.borrow().symbols;
    if routed && !adoption.is_empty() && !variable_address {
        adoption = crate::viewport_list::adopt_own_site(adoption, development, symbols)?;
    }
    let mut runtime = crate::control_emission::parts(&runtime, &[("adoption", &adoption)])?;
    // The script of a whole document pauses by itself. An embed or a fragment starts at once for
    // the page around it, and so does a page whose action must hear the window.
    let whole = !cold
        && !crate::events::hears_window(plan)
        && !census.split_regions
        && !plan.facts.tx_split
        && census.embed.is_none()
        && census.fragment.is_none();
    let cooperative = fast_adopt && platform && (data_module || whole && large_start(page));
    census.cooperative_boot |= cooperative && data_module;
    if routed {
        let keep_rows = local && !deferred_local || transport.after_history;
        runtime = route_turn(plan, runtime, [local, bare], keep_rows)?;
    }
    crate::texts::prepare(plan, &mut runtime)?;
    let build = Build {
        development,
        routed,
        route_blur,
        startup,
        launch,
        platform,
        delivery,
        data_module,
        instances,
        has_kept,
        viewport_lists,
        cold_patch,
        cooperative,
        retire,
        hover,
        guards,
        focus,
        variable_address,
        journal,
        late,
        popovers,
        locale: commands.locale,
        persisted: !persisted_slots.is_empty(),
        component_keys,
        restore_controls,
        fast_adopt,
        panes,
        shaped,
        offsets,
    };
    let (runtime, turn) = turn::wire(
        plan,
        (page, census),
        build,
        &kinds,
        &instance_slots,
        adoption_inputs,
        &derive_validation,
        runtime,
    )?;
    let mut runtime = kept::wire(plan, &reached, runtime)?;
    let Turn {
        locals,
        window_pins,
        patch_guard,
        after_scroll,
        ..
    } = turn;
    runtime = crate::admission::clock::wire(
        plan,
        runtime,
        writes,
        census.split_regions && !cold,
        transport.after_history,
    )?;
    if (f.binding_graph.get()
        || f.replies.atoms
        || f.worlds.reads_records()
        || delivery && transport.keyed)
        && (!delivery || plan.resource_pages.is_empty())
    {
        if flat && f.binding_graph.get() {
            // Surface records and replies decode fresh arrays. Share each comparison across
            // retained rows without keeping either immutable input alive.
            js.push_script(&crate::control_emission::select_template(
                include_str!("cache-lists.js"),
                "lists",
                crate::bindings::compares_lists(plan),
            ));
        } else {
            js.push_str(crate::bindings::EQUALITY);
        }
    }
    // Register derives read only by stream callbacks before selecting the caches to retire.
    let callbacks = crate::live_replies::stream_callbacks(plan, census);
    let tools = crate::routes::covered::opened(plan).to_owned() + &crate::webmcp::runtime(plan)?;
    let module_events = crate::modules::events(plan)?;
    if f.binding_graph.get() {
        js.push_str(&crate::bindings::cache_runtime(
            plan,
            scoped,
            root_only,
            census.split_regions || plan.facts.tx_split,
            instances && !cold,
        ));
        runtime = crate::bindings::rollback(&runtime, plan.facts.cold_region.is_some())?;
    } else if viewport_lists {
        return Err("Retained viewport rows need a binding cache for rollback".into());
    }
    runtime = crate::app_data::esm::wire(plan, runtime, delivery)?;
    runtime = crate::modules::note_refreshes(plan, runtime);
    if has_kept {
        runtime.insert_str(
            0,
            &crate::web_keep::runtime(plan, &kept_indices, cold_patch),
        );
    }
    if delivery && !plan.resource_pages.is_empty() {
        runtime = gates::order_page_gates(plan, routed.then_some(&mut head), runtime)?;
    }
    if picture_refresh && runtime.contains("function gates(){") {
        runtime.after(
            "function gates(){",
            "pictureGates(runGates)}function runGates(){",
        )?;
    }
    js.push_str(&crate::app_data::esm::runtime(plan));
    js.push_str(&crate::world::runtime(plan, development));
    js.push_str(&module_events);
    js.push_str(&crate::modules::runtime(plan, census));
    js.push_str(&crate::motion::runtime(plan));
    js.push_str(&crate::media::runtime(plan, page.cold));
    js.push_str(crate::wall_time::elements(plan));
    let picks = page.cold.picks.is_some();
    crate::live_replies::emit(plan, picks, &callbacks, development, &mut js);
    crate::decorations::emit(plan, &mut js);
    // Timers and stream callbacks can be the only callers of a field command.
    let commands = crate::commands::selected(plan);
    if commands.fields {
        runtime.patch(
            "/*field-command*/",
            pick(
                commands.field_command.get(),
                include_str!("field-command.js"),
            ),
        )?;
    }
    let has_derives = crate::derive::needed(plan);
    // A derive can run before the transaction body. Define its helpers beside it.
    // The first values and guards run before that body, so they need it with the first definitions.
    let equality = pick(
        (has_derives || !cold && !early_equality) && crate::expr::Helper::Equal.needed(plan),
        crate::derive::equality(),
    );
    if !cold {
        runtime =
            events::replace_once(&runtime, "/*turn.equality*/", pick(!has_derives, equality))?;
    }
    crate::webmcp::turn(plan, &mut runtime)?;
    js.push_str(&crate::control_emission::compact(&runtime));
    let omit_dead_each = !development
        && !plan
            .regions
            .iter()
            .any(|r| r.kind == exact_plan::RegionKind::Each);
    let needs_each = plan.facts.view_each.get() || plan.facts.filtered_text.get();
    if needs_each || !cold && !ranges_only && !omit_dead_each {
        let each = crate::resource::RUNTIME
            .lines()
            .find(|s| s.starts_with("function each("))
            .ok_or("Restore the keyed row runtime")?;
        let named =
            flat && (needs_each || plan.facts.tx_split || crate::viewport_list::enabled(plan));
        js.push_str(&crate::resource::each_runtime(plan, each, named)?);
        js.push('\n');
    }
    let count_platform = development && platform;
    let count_scans = count_platform && !viewport_lists;
    let pins = match (census.mode_children, window_pins) {
        (false, _) => "",
        (true, true) => "if(row.pins||row.mode)pinChildren(node,row);",
        (true, false) => "if(row.pins)pinChildren(node,row);",
    };
    // A retained row must use the same event table as the continuation.
    let retained_events =
        census.list_windows.enabled() && kinds.iter().copied().any(events::extended);
    let multi = if cold && !plan_hover && !retained_events {
        census.events_multiple
    } else {
        plan.multiple_handlers()
    };
    let drawing = plan.facts.drawings.enabled();
    let rows::Rows {
        hooks: mut row_hooks,
        retire: range_retire,
        inert,
        split,
    } = rows::hooks(
        plan,
        (authored, cap_plan),
        (page, census),
        (&mut head, &mut js),
        &mut controls,
        build,
        &kinds,
        &turn,
        multi,
    )?;
    let (mut event_helpers, mut dom) = events::row_wire(
        &kinds,
        cold,
        multi,
        row_hooks.row_input && (!cold || census.input),
        &row_hooks,
        &inert,
        routed,
    )?;
    if development && crate::window_mode::bare(plan).is_some() {
        dom.patch("node.onclick=row.press?node._door:null;", "if(row.press&&!node._modePress)node.addEventListener('click',node._modePress=node._door);")?;
    }
    if census.split_regions && kinds.contains(&E::Submit) {
        stages::continued_submit(page, &mut head, &mut event_helpers)?;
    }
    dom = event_helpers + &dom;
    if plan.facts.binding_graph.get() {
        dom = crate::bindings::dom(&dom, sheet, pins, count_scans, row_hooks.placement())?;
    } else if sheet {
        crate::bindings::index_rows(&mut dom, true, count_scans)?;
    }
    stages::retained_rows(plan, &mut dom, &row_hooks, split, retire)?;
    dom = crate::viewport_list::dom(plan, dom, &range_retire, row_hooks.after_patch)?;
    if !ordered {
        dom = crate::viewport_list::preserve(plan, dom, &row_hooks)?;
    }
    if count_platform {
        dom.after("for(const row of rows){", "$work.patchRows++;")?;
    }
    if cold_patch {
        dom = crate::tx_patch::wire_cold_patch(
            dom,
            crate::head::enabled(authored.unwrap_or(plan)),
            (routed && (!omit_dead_each || !plan.component_uses.is_empty())).then(|| {
                let guard = crate::tx_patch::repeated_key_guard(plan);
                (guard, crate::tx_patch::frame_step(plan))
            }),
            (plan.facts.live_rows.borrow().has_artwork(), offsets),
            plan.facts.fixed_buttons.get(),
            row_hooks.mount,
            row_hooks.placement(),
            &row_hooks.remove(),
            row_hooks.after_patch,
        )?;
    }
    dom = First::compare(&first, plan.facts.replies.patch(dom, cold_patch)?, symbols)?;
    if let Some(rebind) = row_hooks.rebind.take() {
        page.region_edits
            .push(Edit::at(head.len(), &row_hooks.binding, rebind));
        page.rebind_controls = true;
    }
    head.push_str(&row_hooks.binding);
    let plain = plan.facts.mapped_range.get()
        && pins.is_empty()
        && !retire
        && row_hooks.mount.is_empty()
        && row_hooks.record.is_empty()
        && kinds.iter().all(|k| *k == E::Press);
    let mixed = routed && no_requests && !cold && !split && !sheet && !row_hooks.window_rows;
    if ordered || mixed && plain && !cold_patch && plan.facts.view_each.get() {
        dom = crate::resource::range_rows::ordered_dom(plan, &mut js, dom, plain, &row_hooks)?;
    }
    if plan.facts.range_selection.get() {
        let mut selection = crate::resource::range_rows::selection(plan);
        if row_hooks.holds_leaving {
            crate::leaving::selection(&mut selection)?;
        }
        js.push_str(&selection);
        dom = crate::resource::range_rows::dom(dom)?;
    } else if viewport_lists && row_hooks.mount.is_empty() {
        // Scroll mounts use the same guard to register passive elements once.
        dom.patch("if(!node._door){node._door=", "if(row.press){node._door??=")?;
    }
    let unbound = !cold_patch && !deferred_local && !sheet && !retire;
    if unbound && !census.list_windows.enabled() {
        dom = crate::resource::range_rows::unbound_dom(plan, dom)?;
    }
    // A route continuation can mount a whole template at once (LLP 1177.022 §4.3).
    // Index the keys without allocating pairs. Only a reused element needs to leave the map.
    if census.split_regions && !cold && dom.contains(crate::control_emission::CLAIM_ROWS) {
        dom.patch(
            "new Map(rows.map(row=>[row.key,0]));",
            "new Map;for(const row of rows)old.set(row.key,0);",
        )?;
        dom.before("old.delete(row.key);", "if(node)")?;
    }
    if plan.facts.binding_graph.get() && crate::leaf_updates::text_preview(plan) {
        js.extend(include_str!("preview-text.js").lines().map(str::trim_start));
        dom.patch(
            "if(node._text.data!==value)node._text.data=value;",
            "previewText(node._text,value);",
        )?;
    }
    if routed && crate::routes::split::declared_sheets(plan) {
        crate::routes::split::change_pages(&mut dom)?;
    }
    // The guard covers the whole patch, including placing and starting exits.
    crate::projection::nodes::specialize(plan, page, census.list_windows.lazy, &mut dom)?;
    if row_hooks.holds_leaving {
        let lists = crate::viewport_list::enabled(plan);
        let records = |script: &str| script.contains("._row=") || script.contains("._rows=");
        let compares = census.list_windows.enabled() || records(&dom) || records(&js);
        let held = plan.facts.leaving.get();
        crate::leaving::wire(&mut dom, &row_hooks, lists, compares, held)?;
    }
    crate::leaving::preserve_moves(cap_plan, &mut dom);
    if patch_guard {
        dom = events::guard_patch(&dom)?;
    }
    js.push_str(&dom);
    js.push_str(&row_hooks.listeners);
    if census.list_windows.enabled() {
        let scoped_ids = crate::projection::nodes::scoped_ids(plan);
        let mut windows = crate::list_window::runtime(
            development,
            // Kept heights serve a restore. A page with only `manual` boxes has none.
            (
                routed,
                kept_windows.is_some() && crate::route_scroll::places(plan),
            ),
            routed
                && authored.is_some_and(|plan| {
                    crate::routes::input(plan) && plan.facts.cold_region.is_none()
                }),
            census.list_windows,
            after_scroll,
            crate::list_window::Adoption {
                publication: adopt_windows.then_some(adoption_inputs),
                continued,
                cold,
                artwork: (cold || continued) && page.boot.rows.has_artwork(),
            },
            viewport_lists,
            (kinds.contains(&E::Intersect), plan.facts.leaving.get().rows),
            (
                crate::bindings::scoped(plan),
                crate::resource::repeat_keys_qualified(plan, instances, census),
                scoped_ids,
                scoped_ids && crate::projection::props::idref::shared_suffix(plan),
            ),
        )?;
        if census.list_windows.recycle {
            windows.patch("node._press(e)", row_hooks.press)?;
            stages::press_door(&mut windows, &row_hooks, retire)?;
        }
        crate::list_window::wire_recycling(&mut windows, plan, census, page.boot.rows)?;
        crate::local_collection::windows(plan, &mut windows)?;
        js.push_str(&windows);
    }
    js = crate::leaf_updates::wire(plan, js)?;
    if census.mode_children {
        js.push_str(&crate::mode::child_runtime(window_pins));
    }

    js.push_str(&crate::dial::runtime(plan, census)?);
    js.push_str(&window_mode::runtime(
        plan,
        &page.root_mode,
        census,
        window_pins,
    ));
    stages::development(plan, &mut js, development, local, read_only, routed);
    if let Some(paths) = paths.filter(|_| !census.refuses_document()) {
        view = crate::routes::instances(
            plan,
            (&mut head, &mut js),
            view,
            development,
            startup,
            routed,
            (&instance_slots, paths),
        )?;
    }
    if cold_patch && plan.route_guards.is_empty() {
        js = crate::tx_opt::skip_cold_snapshot(plan, &js);
    }
    if plan.facts.tx_split {
        page.boot.writer = crate::region_tx::Writer::record(&mut js);
    }
    // Positional adoption stamps component and list keys only if the root has one child per row.
    // The startup and split readers already skip the script. Platform pages remove it below.
    let count_keyed_rows =
        page.stamp_keys && !cold_patch && !startup && !plan.facts.tx_split && !platform;
    let navigation_shell = || {
        crate::routes::joined(plan)
            && plan.nodes.iter().enumerate().any(|(id, _)| {
                crate::resource::navigation_shell(plan, exact_plan::NodesId(id as u32))
            })
    };
    let mut tail_remove = None;
    if !remove_script && (count_keyed_rows || navigation_shell()) {
        tail_remove = Some(js.len());
        js.push_str(remove);
    }
    let mut edit_tables = None;
    if development {
        edit_tables = stages::host_session(plan, census, &mut js, &reached, (routed, reply_cause))?;
    }
    crate::routes::covered::wire(plan, &mut js)?;
    crate::routes::split::watch_asks(plan, &mut js);
    // Instance gates, keys and delays are read before the view commits (`clock-instances.js`).
    js.push_if(!plan.component_def_timers.is_empty(), "const timedCommit=commitView;commitView=(...args)=>{const staged=clockStage();timedCommit(...args);clockStaged=staged;};");
    js.push_if(drawing && delivery, "const drawCommit=commitView;commitView=(...args)=>{const n=drawBatch.length;try{drawCommit(...args);}catch(e){drawBatch.length=n;throw e;}finishDraw();};");
    js.push_if(platform && (controls.ordinary || !remove_script), remove);
    let boot::Boot {
        opening,
        asks,
        adopt,
    } = boot::activate(
        plan,
        (page, census),
        (&mut head, &mut js),
        &controls,
        build,
        (&instance_slots, adoption_inputs),
        first.as_ref(),
        (published, &boot_validation),
        locals,
        &tools,
    )?;
    let tail_length = js.len();
    if plan.facts.tx_split {
        page.boot.split = Some(tail_length - "})();</script>".len() - adopt);
    }
    page.boot.tail_remove = tail_remove.map(|at| tail_length - "})();</script>".len() - at);
    page.viewport_activation = platform;
    census.handler_count(plan, census.emitted_handlers - emitted_start)?;
    let view_code = shapes.runtime(plan, reached.len(), detached || module_url) + &view_functions;
    let mut definitions = String::new();
    plan.facts.append_actions(&mut definitions);
    if has_derives || !plan.derives.is_empty() {
        let derives = crate::derive::emit_reachable_definitions_checked(
            plan,
            &[
                &head,
                &view,
                &view_code,
                &js,
                &boot_validation,
                &definitions,
            ],
            census.split_regions,
        )?;
        if has_derives {
            definitions.push_str(equality);
            definitions.push_str(&crate::derive::for_page(plan, scoped, journal, root_only));
            definitions.push_str(&derives);
        }
    }
    let mut insert_head = |at: usize, code: &str| {
        head.insert_str(at, code);
        page.region_edits
            .iter_mut()
            .for_each(|e| e.shift(at, code.len()));
    };
    let maximum_code =
        crate::list_maximum::runtime(plan, development, crate::list_maximum::Carrier::Transaction);
    insert_head(maximum_start, &maximum_code);
    let view_start = shape_start + definitions.len();
    let added = definitions.len() + view_code.len();
    page.boot.session += added + maximum_code.len();
    if remove_script {
        page.boot.remove = Some(shape_start + added - crate::expr::SCRIPT_START.len());
    }
    insert_head(shape_start, &(definitions + &view_code));
    if census.literal_regions {
        if census.split_regions && !view_code.is_empty() {
            page.region_edits
                .push(Edit::at(view_start, &view_code, String::new()));
        } else if detached && !cold {
            census.region_view_code = view_code;
        }
    }
    tail::cold_links(plan, census, &mut head)?;
    let encodes = tail::encodes(plan, page, launch, routed || standalone);
    let mut activation = head;
    if plan.facts.tx_split {
        let _ = write!(activation, "const coldView=()=>{view};const view=()=>{{const n=routeTop()[1],f=regionViews.get(n);if(!f)throw Error('Region not loaded: '+n);return f();}};");
    } else {
        activation.push_str("const view=");
        let start = activation.len();
        if crate::expr::Helper::SlotGroup.needed(plan) {
            let _ = write!(activation, "()=>$withSlots(()=>{view});");
        } else {
            let _ = write!(activation, "()=>{view};");
        }
        page.activation_view = Some(start..activation.len() - 1);
    }
    if census.split_regions {
        let start = activation.len();
        tail::split(page, start, &js, adopt, tail_remove, remove);
        if guards && !startup {
            // A continuation asks in the turn that follows the link.
            (page.region_edits).push(Edit::at(start + asks, &opening, String::new()));
        }
    }
    page.edit_activation = edit_tables.map(|tables| {
        let mut script = activation.clone();
        script.push_str(&js[..tables.start]);
        script.push_str(&js[tables.end..]);
        script
    });
    activation.push_str(&js);
    let activation = crate::expr::script(
        plan,
        activation,
        !equality.is_empty(),
        encodes,
        census,
        Some(page),
    )?;
    #[cfg(test)]
    {
        let bytes = &census.publication_work.activation_bytes;
        bytes.set(bytes.get() + activation.len());
    }
    page.activation = activation.into();
    page.control_hooks = Some(controls);
    if !detached && !data_module {
        page.shape_data = shapes.data();
    }
    page.activation_module = data_module;
    Ok(())
}

#[path = "mutation_boot.rs"]
mod boot;
#[path = "mutation_gates.rs"]
mod gates;
#[path = "kept_mutations.rs"]
mod kept;
pub(crate) use kept::select as kept_template;
#[path = "mutation_rows.rs"]
mod rows;
#[path = "mutation_selection.rs"]
mod selection;
#[path = "mutation_stages.rs"]
mod stages;
#[path = "mutation_tail.rs"]
mod tail;
#[path = "mutation_turn.rs"]
mod turn;
pub(crate) use boot::listen_before_start;
pub(crate) use gates::{
    can_cycle_gates, guard_gates, guarded, keyed_gate, order_route_gates, repeat_page_gates,
    resource_gate, unread_router,
};
use turn::Turn;

#[path = "mutation_host.rs"]
mod host;
#[cfg(test)]
pub(crate) use host::template_tests::{full_transaction, plan_transaction};
pub(crate) use host::Inspector;
pub(crate) use host::{check_local_delivery, replace_many, request};
use host::{
    checkpoint, host_runtime, local_request_rows, reply_recovery, route_turn,
    transaction_with_requests,
};
