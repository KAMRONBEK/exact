//! Specialize initial documents and sibling modules for a shared route session.
use crate::control_emission::{choose, pick};
use crate::events::Template;
use crate::{active, plan::Plan, route_scroll};
use exact_plan::{bytecode::Instruction, Opcode, Stdlib};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

/// Drawing arguments participate in binding dependencies. The delivery and
/// cold patch predicates below still keep the drawing hooks in the runtime.
pub(crate) fn release_single_session(
    plan: &Plan,
    options: &crate::Build,
    census: &crate::census::Census,
    tx_split: bool,
) -> bool {
    let large_range = |r: &exact_plan::RegionsRow| {
        crate::list_hint::literal_range_count(plan, r.subject) >= Some(48)
    };
    let large = || plan.nodes.len() >= 48 || plan.regions.iter().any(large_range);
    options.fragment.is_none()
        && whole_release(plan, options.development, census)
        && (tx_split || large() || shared_columns(plan, census))
}

fn whole_release(plan: &Plan, development: bool, census: &crate::census::Census) -> bool {
    !development
        && census.embed.is_none()
        && !census.edit_only
        && !census.split_regions
        && !crate::window_mode::repaints(plan)
}

/// Without a length in the source, a list whose rows hold state can be long. An edit in
/// one of its rows must cost the same however many there are, on a small page too.
pub(crate) fn open_row_edits(
    plan: &Plan,
    development: bool,
    census: &crate::census::Census,
) -> bool {
    use crate::list_hint::{literal_list_count, literal_range_count};
    census.fragment.is_none()
        && whole_release(plan, development, census)
        && crate::bindings::stateful_lists(plan).any(|id| {
            let subject = plan.region(id).subject;
            literal_range_count(plan, subject).is_none()
                && literal_list_count(plan, subject).is_none()
        })
}

// Copies of one shared column add data, so crossing the size threshold
// must not change the functions shipped for that column.
fn shared_columns(plan: &Plan, census: &crate::census::Census) -> bool {
    let probe = plan.selection();
    let (_, graph) = crate::bindings::selection(plan);
    probe.facts.binding_graph.set(graph);
    crate::shapes::Shapes::select(&probe, census).selected()
}

pub(crate) fn fast_scopes(plan: &Plan) -> bool {
    plan.facts.tx_split || plan.facts.release_single_session || plan.nodes.len() >= 48
}

/// True when a release single-session plan has zero resources and only `newest`-mode mutations,
/// enabling generator-fact pruning of dead resource/queue/parallel machinery. A send whose argument
/// names the server can fail before its request exists, which that machinery reports.
pub(crate) fn newest_only_no_resources(plan: &Plan, development: bool) -> bool {
    no_resources(plan, development)
        && !plan.mutations.is_empty()
        && plan.mutation_failures.is_empty()
        && plan.conditional_mutations().is_empty()
        && plan.fetches.iter().all(|f| plan.fetch_server(f).is_none())
        && plan
            .mutations
            .iter()
            .all(|m| m.mode == exact_plan::MutationMode::Newest)
}

/// True when a release single-session plan has zero resources (even if mixed mutation modes).
pub(crate) fn no_resources(plan: &Plan, development: bool) -> bool {
    !development
        && (plan.facts.tx_split || plan.facts.release_single_session)
        && plan.resources.is_empty()
}

/// The development route inspector can use the local turn's empty request log.
pub(crate) fn no_delivery_routed(plan: &Plan, development: bool, cold: bool) -> bool {
    (!development || crate::routes::enabled(plan))
        && !cold
        && plan.fetches.is_empty()
        && plan.resources.is_empty()
        && plan.mutations.is_empty()
        && plan.timers.is_empty()
        && !crate::commands::enabled(plan)
        && !plan.facts.drawings.enabled()
        && !crate::window_mode::repaints(plan)
}

/// True when the cold view of `plan` (under `plan.facts.route_arms`) carries at least one
/// non-navigation interactive handler (press, input, change, submit, etc.).
pub(crate) fn has_cold_interactive_handlers(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        plan.events(&node)
            .any(|event| event != exact_plan::EventKind::Navigate)
            && crate::regions::included(plan, node.parent, node.arm)
    })
}

/// The guards of a page read and note in `saved` what waits for the commit, also in its first
/// turn. On other pages the body of the settled cold turn does nothing and no state needs a
/// rollback, so it needs no copy of large state tables. A refused view must still discard its
/// cache writes.
pub(crate) fn skip_cold_snapshot(plan: &Plan, js: &str) -> String {
    let close = pick(plan.facts.binding_graph.get(), "else cacheRefuse();");
    js.replace(
        "const saved=snapshot();",
        "const saved=coldPatch?null:snapshot();",
    )
    .replace(
        "putBack(saved);",
        &format!("if(saved)putBack(saved);{close}"),
    )
}

/// Whether an action assigns a newest mutation that the page sends and that refreshes a
/// resource, as cancelling its pending send does.
pub(crate) fn cancellation_refreshes(plan: &Plan) -> bool {
    let has = |code: Opcode, row: u32| {
        plan.actions
            .iter()
            .flat_map(|action| exact_plan::bytecode::instructions(plan.code(action.body)).flatten())
            .any(|op| op.op == code && op.args[0] as u32 == row)
    };
    plan.mutations.iter().enumerate().any(|(index, m)| {
        m.mode == exact_plan::MutationMode::Newest
            && m.refreshes.len > 0
            && has(Opcode::StoreSlot, m.slot.0)
            && has(Opcode::Send, index as u32)
    })
}

/// Keep the smaller writer for pages without mutations. A mutation turn
/// reads the live slots after its body, so immediate changes survive, then
/// stages the edits in order and installs the result before guards run.
pub(crate) fn apply_write(plan: &Plan, development: bool) -> &'static str {
    if plan.mutations.is_empty() {
        "function applyWrite(i,v){const a=read();a[i]=v;restore(a);}"
    } else if !development
        && plan.router.is_none()
        && plan
            .mutations
            .iter()
            .all(|m| !active::writable(plan).contains(&m.slot.0))
    {
        // Sending a mutation alone never queues a write to its result slot.
        "function applyWrite(i,v,a){/*kept.apply-write*/a[i]=v;}"
    } else if !plan.conditional_mutations().is_empty() && cancellation_refreshes(plan) {
        "function applyWrite(i,v,a){/*kept.apply-write*/a[i]=v;if(writes[i]>=0){const m=mutations[writes[i]];m.failure=null;if(m.mode==='newest'&&withdraw(m))ended.add(writes[i]);}}"
    } else if !plan.conditional_mutations().is_empty() {
        "function applyWrite(i,v,a){/*kept.apply-write*/a[i]=v;if(writes[i]>=0){const m=mutations[writes[i]];m.failure=null;if(m.mode==='newest')withdraw(m);}}"
    } else if newest_only_no_resources(plan, development) {
        "function applyWrite(i,v,a){/*kept.apply-write*/a[i]=v;if(writes[i]>=0){const m=mutations[writes[i]];m.failure=null;m.active=[];}}"
    } else if no_resources(plan, development)
        || !plan.mutation_failures.is_empty() && !cancellation_refreshes(plan)
    {
        "function applyWrite(i,v,a){/*kept.apply-write*/a[i]=v;if(writes[i]>=0){const m=mutations[writes[i]];m.failure=null;if(m.mode==='newest')m.active=[];}}"
    } else {
        "function applyWrite(i,v,a){/*kept.apply-write*/a[i]=v;if(writes[i]>=0){const m=mutations[writes[i]];m.failure=null;if(m.mode==='newest'){if(m.active.length)ended.add(writes[i]);m.active=[];}}}"
    }
}

/// The function that reads a mutation's answer. app.ts and HTTP can answer the same mutation, so
/// its caller says which one did.
fn mutation_decoder(plan: &Plan, mutation: usize) -> Result<String, String> {
    use crate::resource::sources::{decode_app, sends_app, Marks};
    let row = &plan.mutations[mutation];
    if plan.type_(row.ty).kind == exact_plan::TypeKind::Unit {
        // `null` is an empty option. Unit is `undefined`, so a named mutation that settled reads
        // as `some`. Nothing reads the slot of standalone calls, which take any reply.
        return Ok(choose(
            plan.str(row.name) == "@local/effects",
            "v=>null",
            "v=>{if(v!=null)throw Error('expected null, got '+typeof v)}",
        )
        .into());
    }
    let app = sends_app(plan, mutation).then_some("app");
    let marks = Marks::sent(plan, mutation)?;
    let decode = decode_app(plan, row.ty, plan.str(row.name), app, marks)?;
    let takes = choose(decode.contains("$fields("), "(v,app)", "v");
    Ok(format!("{takes}=>{decode}"))
}

/// Emit one mutation row literal (compact form when `newest_only_no_resources`).
fn mutation_row(
    plan: &Plan,
    development: bool,
    row: &exact_plan::MutationsRow,
    slot: usize,
    handlers: &str,
    dec: &str,
) -> String {
    if newest_only_no_resources(plan, development) {
        format!(
            "{{get value(){{return s{slot}}},set value(v){{s{slot}=v}},pending:false,failure:null,active:[],{handlers},due:Infinity,decode:{dec}}},",
        )
    } else {
        let refresh = &plan.mutation_refreshes
            [row.refreshes.start as usize..(row.refreshes.start + row.refreshes.len) as usize];
        let mode = crate::resource::quote(match row.mode {
            exact_plan::MutationMode::Newest => "newest",
            exact_plan::MutationMode::Queue => "queue",
            _ => "parallel",
        });
        let refs = crate::resource::comma(refresh.iter().map(|r| r.resource.0));
        let retired = pick(
            plan.conditional_mutations().contains_key(&row.slot.0),
            "retired:0,",
        );
        format!(
            "{{get value(){{return s{slot}}},set value(v){{s{slot}=v}},mode:{mode},{retired}pending:false,failure:null,active:[],waiting:[],{handlers},due:Infinity,next:Infinity,stalled:null,concluded:0,refresh:[{refs}],decode:{dec}}},",
        )
    }
}

/// How a start sets `keptBoot` and `coldPatch`. After a refusal (`r._refused`) nothing published is
/// adopted, and only the turn draws, because it can wait for a view.
pub(crate) fn cold_values(guards: bool) -> (&'static str, &'static str) {
    if guards {
        ("!r._refused&&keptHasAny()", "!r._refused")
    } else {
        ("keptHasAny()", "true")
    }
}

/// Emit single-pass settled cold activation boot code.
pub(crate) fn emit_cold_boot(
    js: &mut String,
    controls: &crate::control::Hooks,
    presses: bool,
    first: &crate::tx_patch::First,
    after: &str,
) {
    let (_, cold) = cold_values(first.guards);
    if first.begin(js, "", controls) {
        js.push_str("turn(()=>{});}finally{coldPatch=false;}");
    } else if let Some(adopt) = first.apart(js) {
        let _ = write!(js, "{adopt}turn(()=>{{}});}}else{{coldPatch={cold};try{{turn(()=>{{}});}}finally{{coldPatch=false;}}}}");
    } else {
        let _ = write!(
            js,
            "coldPatch={cold};try{{turn(()=>{{}});}}finally{{coldPatch=false;}}"
        );
    }
    js.push_str(after);
    controls.finish_adoption(js, presses, "verdict!=='Accepted'");
}

/// True when `plan` contains any `NodeType::List` with a `PropId::Virtualized` binding.
/// Unwindowed virtualized lists emit an empty `<div data-k="n..."></div>` placeholder at cold
/// SSR expecting boot `turn(()=>{})` to mount their rows, so `coldPatch` and `tx_lazy` must
/// not skip or defer initial list materialization.
pub(crate) fn has_virtualized_list(plan: &Plan) -> bool {
    plan.nodes.iter().any(|n| {
        n.node_type == exact_kernel_style::NodeType::List as u8
            && crate::plan::first_prop(plan, &n, exact_kernel_style::PropId::Virtualized).is_some()
    })
}

/// Both cold paths require a complete document with the ordinary row lifecycle. The document holds
/// the values of its first mode, so a page whose mode can change compares every row with it.
pub(crate) fn cold_rows(plan: &Plan, census: &crate::census::Census) -> bool {
    !plan.facts.route_options.client_shell
        && !crate::expr::dataset::has_custom_properties(plan)
        && !census.list_windows.enabled()
        && !has_virtualized_list(plan)
        && !crate::mode::retained(plan)
        && !plan.facts.drawings.enabled()
        && !plan.facts.worlds.reads_records()
        && !plan.facts.modules.has_views()
        && !plan.facts.motion.enabled()
        && !plan.facts.media.enabled()
}

/// The transactional cold patch skips binding the original readers and references.
pub(crate) fn cold_patch_eligible(plan: &Plan, census: &crate::census::Census) -> bool {
    let facts = &plan.facts;
    !facts.modules.enabled()
        && (facts.tx_split || !census.split_regions && fast_scopes(plan))
        && (census.literal_regions || facts.cold_region.as_ref().is_none_or(|cold| !cold.has_url))
        && !crate::projection::nodes::scoped_ids(plan)
        && !crate::web_persist::has_persisted_slots(plan)
        && !crate::leaf_updates::enabled(plan)
        // Adoption moves the window to the page's bound offset.
        && !crate::page_scroll::offset(plan)
}

/// Whether a cold `tx_split` document can leave out the rows of its static subtrees.
/// The cold patch is the only one that reads such a row. Any other patch needs the full rows,
/// so this must hold before the view is printed. A template in `regions/<hash>.js` builds its
/// nodes and always needs the full rows.
pub(crate) fn keeps_static(plan: &Plan, census: &crate::census::Census) -> bool {
    plan.facts.tx_split
        && !census.development
        && !census.region_template
        && plan.resources.is_empty()
        && !crate::list_window::enabled(plan)
        && !crate::resource::range_rows::own_patch(plan)
        && cold_rows(plan, census)
        && cold_patch_eligible(plan, census)
}

/// True when node `id` in a cold `tx_split` document is a maximal static-pure subtree whose
/// entire ancestry from the cold route root is unconditionally mounted.
pub(crate) fn is_unconditional_static_keep(plan: &Plan, id: usize) -> bool {
    if !plan.facts.keeps_static.get() {
        return false;
    }
    let node = plan.node(exact_plan::NodesId(id as u32));
    // The root carries the navigate handler and route outlet. Below it only
    // baked route arms guarantee that the subtree stays mounted.
    (node.parent.is_some() || node.arm.is_some())
        && plan
            .arm_path(node.arm)
            .all(|(_, id)| plan.route_arm(id.0).is_some())
        && subtree_static_pure(plan, id, false)
}

// Both route folding and cold subtree selection require stable inputs.
// The caller decides which local bindings and router reads are fixed.
pub(crate) fn needs_live_input(ins: &Instruction) -> bool {
    ins.op == Opcode::LoadSlot
        || active::reads_mutation(ins.op)
        || active::uses_resource(ins.op)
        || (ins.op == Opcode::Call
            && Stdlib::from_wire(ins.args[0] as u8).is_some_and(active::reads_host_or_url))
}

/// True when an included `Each` region on the currently selected cold route reads mutable
/// state or derives (not pure static build-time data), indicating an interactive collection
/// view that benefits from eager 0-RTT inline activation.
pub(crate) fn has_reactive_each(plan: &Plan) -> bool {
    plan.regions.iter().any(|r| {
        r.kind == exact_plan::RegionKind::Each
            && crate::regions::included(plan, r.parent, r.arm)
            && !expr_pure_static(plan, r.subject, true)
    })
}

fn expr_pure_static(plan: &Plan, code: exact_plan::Code, allow_local_item: bool) -> bool {
    let router = plan.router.map(|r| u64::from(r.0));
    let mut reads_router = false;
    for ins in active::walk(plan, vec![code]) {
        if ins.op == Opcode::LoadSlot && Some(ins.args[0]) == router {
            if plan.facts.route_arms.is_none() {
                return false;
            }
            reads_router = true;
        } else if needs_live_input(&ins)
            || (!allow_local_item
                && matches!(
                    ins.op,
                    Opcode::LoadItem | Opcode::LoadIndex | Opcode::LoadBound
                ))
        {
            return false;
        }
    }
    !reads_router || router.is_some_and(|r| crate::regions::only_route_names(plan, code, r))
}

fn region_static_pure(plan: &Plan, reg_idx: usize, allow_local_item: bool) -> bool {
    let region = &plan.regions[reg_idx];
    if let Some(selected) = plan.route_arm(reg_idx as u32) {
        return region
            .arms
            .iter()
            .nth(selected)
            .is_none_or(|arm| children_static_pure(plan, None, Some(arm), allow_local_item));
    }
    let each = region.kind == exact_plan::RegionKind::Each;
    expr_pure_static(plan, region.subject, allow_local_item)
        && (!each || expr_pure_static(plan, region.key, true))
        && region
            .arms
            .iter()
            .all(|arm| children_static_pure(plan, None, Some(arm), each || allow_local_item))
}

fn children_static_pure(
    plan: &Plan,
    parent: Option<exact_plan::NodesId>,
    arm: Option<exact_plan::ArmsId>,
    allow_local_item: bool,
) -> bool {
    // The proof also covers synthetic component regions omitted by regions_at. A component
    // compiled once is not proved: its arguments can change, and its boxes need their row keys.
    plan.nodes_at(parent, arm)
        .all(|(id, _)| subtree_static_pure(plan, id, allow_local_item))
        && plan.uses_at(parent, arm).next().is_none()
        && plan
            .regions
            .iter()
            .enumerate()
            .filter(|(_, row)| row.parent == parent && row.arm == arm)
            .all(|(id, _)| region_static_pure(plan, id, allow_local_item))
}

// A kept subtree has no mutable inputs, handlers, controls, head metadata or dynamic regions.
fn subtree_static_pure(plan: &Plan, id: usize, allow_local_item: bool) -> bool {
    use exact_kernel_style::NodeType::{self, Canvas, Control, Head, NativeView, Video};
    let node_id = exact_plan::NodesId(id as u32);
    let node = plan.node(node_id);
    let kind = NodeType::from_wire(node.node_type);
    if matches!(kind, Some(Head | Canvas | Control | Video | NativeView))
        // Repeated boxes need the row key that adoption adds to the static site key.
        || (allow_local_item && route_scroll::is_scroller(plan, id, &node))
        || !node.handlers.is_empty()
        || crate::control::row_kind(plan, id, &node) != 0
        || crate::projection::props::has_prop(plan, id, exact_kernel_style::PropId::Decorations)
        || crate::list_window::pitch(plan, node_id).is_some()
        || crate::mode::has_pin(plan, node_id)
        || crate::projection::props::artwork::role_inputs(plan, node_id)
            .next()
            .is_some()
        || crate::routes::split::pane(plan, id)
        || crate::resource::navigation_shell(plan, node_id)
    {
        return false;
    }
    crate::projection::nodes::plan_element(plan, &node)
        .is_ok_and(|(tag, _)| !matches!(tag.as_str(), "input" | "select" | "textarea" | "dialog"))
        // Static markup cannot set even a literal scroll position.
        && !crate::projection::props::moves(plan, &node)
        && crate::plan::bindings(plan, &node)
            .all(|b| expr_pure_static(plan, b.expr, allow_local_item))
        && children_static_pure(plan, Some(node_id), node.arm, allow_local_item)
}

pub(crate) const TX_COLD_NAV_MARK: &str = "/*tx.cold.nav*/";

fn needs_boot_url_parse(plan: &Plan) -> bool {
    if crate::url_inputs::first_read(plan, true).is_some() {
        return true;
    }
    let mut codes = crate::regions::codes(plan);
    codes.extend(plan.derives.iter().map(|d| d.body));
    plan.any_instruction(codes, |i| {
        i.op == Opcode::Call
            && matches!(
                Stdlib::from_wire(i.args[0] as u8),
                Some(Stdlib::SearchParam | Stdlib::Fragment)
            )
    })
}

/// True when a `tx_split` publication can defer navigation-only router machinery into
/// `regions/nav-<hash>.js` behind a synchronous `intercept()` shim.
pub(crate) fn defer_nav_eligible(
    plan: &Plan,
    census: &crate::census::Census,
    startup: bool,
) -> bool {
    !plan.facts.route_options.stack_hash
        && !census.development
        && !startup
        && census.embed.is_none()
        && !crate::routes::split::active(plan, census)
        // The first render and the router share the set of sheet presenters.
        && !crate::routes::split::stacked_sheets(plan)
        && plan.resources.is_empty()
        // Window commands and reuse messages need the URL codec before the first link.
        && !crate::route_window::enabled(plan)
        && plan.route_guards.is_empty()
        && plan.facts.route_options.fresh.is_none()
        && plan.redirects.is_empty()
        && plan.query_params.is_empty()
        // A link that changes on the page needs the codec to tell whether a route matches it.
        && !crate::routes::opens_unmatched(plan)
        // The scroll boxes of the pages it keeps register with the router as they mount.
        && !route_scroll::enabled(plan)
        // A measured band retries restoration before the first navigation.
        && !matches!(crate::list_window::kept_ports(plan, true), Some((true, _)))
        && !needs_boot_url_parse(plan)
        && !crate::routes::codec::CodecSpec::from_plan(plan).has_typed_params()
        && !plan.routes.iter().any(|r| {
            plan.str(r.pattern).contains(':')
                && (r.parent.is_some() || plan.route_static_pages(r).is_none())
        })
}

const URL_ENCODE: &str = include_str!("route-url-encode.js");

/// Whether the cold part of a deferred router defines the encoder.
pub(crate) fn encodes_paths(plan: &Plan) -> bool {
    let mut routes = plan.routes.iter();
    routes.any(|r| plan.str(r.pattern).contains(':'))
}

/// The cold session owns the key. The deferred router needs the privacy rules after it.
fn split_scope(session: &str) -> Result<(&str, &str), String> {
    session
        .split_once("const scopeKey=")
        .and_then(|(_, scope)| scope.split_once(';'))
        .ok_or_else(|| "defer_nav: expected a complete scopeKey declaration".into())
}

/// Drop the undeclared query of the address as a page with a deferred router opens
/// (LLP 1172.007 E10). Such a page declares none, and its codec arrives with the first link.
/// The reserved names stay, and `CHECK_ADDRESS` loads the codec to check them. Without tab
/// contexts it refuses each one, so an address with one keeps its whole query. That test reads the
/// serialized query, in which a value holds no `&` or `=`. An address that keeps its query is not
/// replaced: `replaceState` clears the entry's Navigation API state, which holds its visits,
/// focus and scroll.
pub(crate) fn open_address(plan: &Plan) -> &'static str {
    choose(
        crate::routes::tab_contexts(plan),
        r"(q=>q!==location.search&&history.replaceState(history.state,'',location.pathname+q+location.hash))(location.search.slice(1).split('&').filter(p=>/^_(context$|outlet\.)/.test([...new URLSearchParams(p).keys()][0])).map((p,i)=>(i?'&':'?')+p).join(''));",
        r"location.search&&(/(^|&)_(context=|outlet\.)/.test(new URLSearchParams(location.search))||history.replaceState(history.state,'',location.pathname+location.hash));",
    )
}

/// After `open_address`, only a reserved name leaves a query. Load the codec at once and refuse an
/// invalid one, as a page that starts with its router does.
const CHECK_ADDRESS: &str = "if(location.search)loadNav().then(m=>m.check(),console.error);";

/// Declare `iu`, the address that a sleeping page opened at. A page with a deferred router reads
/// it as `open_address` leaves it.
pub(crate) fn door_address(plan: &Plan, deferred: bool) -> String {
    const READ: &str = "location.pathname+location.search";
    if !deferred {
        format!("iu={READ};")
    } else if crate::routes::tab_contexts(plan) {
        let open = open_address(plan).trim_end_matches(';');
        format!("iu=({open},{READ});")
    } else {
        r"{pathname:p,search:qs,hash:hs}=location,iu=/(^|&)_(context=|outlet\.)/.test(new URLSearchParams(qs))?p+qs:(qs&&history.replaceState(history.state,'',p+hs),p);".into()
    }
}

/// Small tab tables cost less to print than to reconstruct at startup.
pub(crate) fn tab_index(plan: &Plan, mut source: String) -> String {
    if let Some(index) = source
        .lines()
        .find(|line| line.starts_with("const routeTabIndex="))
    {
        let table = format!(
            "const routeTabIndex={{{}}};",
            crate::routes::tab_entries(plan)
        );
        if table.len() < index.len() {
            source = source.replacen(index, &table, 1);
        }
    }
    source
}

/// Emit the minimal inline cold route-session core (~1.1 KB raw / ~530 B br) that preserves
/// startup history restoration, `routeScope`, `routeTop()`, and cold `routeCommit()` while
/// deferring `routeURL`, `routeMove`, `route-scroll`, and `route-focus` to `regions/nav-<hash>.js`.
pub(crate) fn cold_nav_core(plan: &Plan, full_session: &str) -> Result<String, String> {
    let (scope_key, _) = split_scope(full_session)?;
    let external = crate::routes::external_return(plan).unwrap_or_default();
    let open = open_address(plan);
    // Timers read this binding before navigation loads. The module increments it
    // through the same session context as the router.
    let revision = ",routeRevision=0";
    let revision = pick(full_session.contains(revision), revision);
    let paint = pick(plan.facts.route_blur.get(), "routePaint();");
    let expanded = crate::routes::expanded(plan);
    let tabs_helpers = if expanded {
        let lookup = include_str!("route-session.js")
            .lines()
            .find(|line| line.starts_with("const routeTab=") && line.ends_with(';'))
            .ok_or("defer_nav: expected a complete routeTab declaration")?;
        format!(
            "const routeTabIndex={{{}}};\
{lookup}\
function routeShape(v){{return Object.defineProperties(v,{{stack:{{get(){{return routeTab(this.tabs,this.tab)?.[1]||[];}},set(x){{routeTab(this.tabs,this.tab)[1]=x;}},enumerable:true}},0:{{get(){{return this.tab;}}}},1:{{get(){{return this.tabs;}}}},2:{{get(){{return this.next;}}}}}});}}",
            crate::routes::tab_entries(plan)
        )
    } else {
        String::new()
    };
    // The markup shows this router. An entry of the page's history can replace it.
    let opened = pick(
        crate::active::reached(plan).shows_stack(),
        "const shownRouter=nav;",
    );
    // The codec opens an address with `_context` again, so its entry records no router until then.
    let settled = pick(
        crate::routes::tab_contexts(plan),
        "&&(start.router||!location.search)",
    );
    let restore_router = choose(expanded, "routeShape(start.router)", "start.router");
    let url_encode = pick(encodes_paths(plan), URL_ENCODE.trim_end());
    Ok(format!(
        "const scopeKey={scope_key};{url_encode}{tabs_helpers}\
const navigation=globalThis.navigation||{{currentEntry:{{key:'0',index:0,getState:()=>history.state}},entries(){{return[this.currentEntry]}},updateCurrentEntry(o){{history.replaceState(o.state,'')}},addEventListener(t,f){{t=='currententrychange'&&addEventListener('popstate',()=>f({{navigationType:'traverse'}}))}},removeEventListener(){{}}}};\
const historyEntry=()=>navigation.currentEntry;\
let record,writing,published,traversing,publishing=0{revision},navMod,navLoad,routeMove,routeCommitFn;\
let routeHref=r=>{{{external}if(typeof r!='string'||/\\p{{Cc}}/u.test(r)||(r=r.replace(/^ +| +$/g,''),/^[/\\\\]{{2}}|^(?!(?:https?|mailto|tel):)[^/?#\\\\:]*:/i.test(r)))throw Error('Unsafe href');return /^[/\\\\]/.test(r)?r.replace(/^[^?]*/,p=>p.replace(/\\\\/g,'/')):r;}};\
const current=()=>record??=readRecord();\
function readRecord(){{const s=historyEntry().getState();if(!s)return {{}};if(typeof s.scope==='string'&&s.scope.startsWith(scopeKey))return s;const {{scope,router,visitState,focus,focusVisit,focusFrame,scroll,kept,at,left,...host}}=s;return host;}}\
const routeAddress=()=>location.pathname+location.search;{open}\
const start=current(),routeScope=start.scope||scopeKey+Math.random();\
let nav={TX_COLD_NAV_MARK};{opened}\
if(start.router?.stack?.at(-1)?.[2]===routeAddress())nav={restore_router};\
if(start.scope){{const at=historyEntry().index;for(const e of navigation.entries()){{const s=e.index===at?start:e.getState();const next=s?.router?.next;if(s?.scope===routeScope&&next>nav.next)nav.next=next;}}}}\
const routeTop=()=>nav.stack.at(-1);\
function routeCommit(){{if(routeCommitFn)return routeCommitFn();publishing++;try{{if(publishing>1)return;{paint}if(!published{settled}){{const old=current(),state={{...old,scope:routeScope,router:nav}};delete state.kept;delete state.visitState;writing=true;try{{navigation.updateCurrentEntry({{state}});if(record===old)record=state;}}finally{{writing=false;}}}}published=nav;}}finally{{publishing--;}}}}"
    ))
}

/// Build the `visit[4]` positional parameter array literal matching `route-session.js`'s
/// `paramNames.map(n => params?.[n] || '')` for one cold document URL.
fn cold_visit_params(plan: &Plan, url: &str, param_names: &[String]) -> String {
    if param_names.is_empty() {
        return "[]".to_owned();
    }
    let matched = plan.route_table().matches(url);
    let values: Vec<&str> = param_names
        .iter()
        .map(|name| {
            matched
                .as_ref()
                .and_then(|m| m.params.get(name).map(String::as_str))
                .unwrap_or("")
        })
        .collect();
    crate::sanitize::escape_inline_script(&serde_json::to_string(&values).unwrap())
}

/// Emit the compile-time-baked initial `nav` expression for a specific cold route document.
pub(crate) fn cold_nav_init(
    plan: &Plan,
    route_name: &str,
    url: &str,
    boot: &mut crate::tx_lazy::Boot,
) -> Result<String, String> {
    let target_idx = plan
        .routes
        .iter()
        .position(|r| plan.str(r.name) == route_name)
        .ok_or_else(|| format!("defer_nav: unknown cold route {route_name}"))?;
    let q = crate::resource::quote;
    let param_names = crate::routes::codec::CodecSpec::from_plan(plan).param_names();
    let empty_params = serde_json::to_string(&vec![""; param_names.len()]).unwrap();
    let target_params = cold_visit_params(plan, url, &param_names);
    let tabs = crate::routes::stacks(plan);
    let mut chain: Vec<_> = crate::regions::opened_stack(plan, target_idx).collect();
    chain.reverse();
    let root_idx = crate::routes::peer_tab(&plan.routes[chain[0]]).unwrap_or(chain[0]);
    let root_name = plan.str(plan.routes[root_idx].name);

    boot.wrapped_shape = crate::routes::expanded(plan);
    let mut visit = |js: &mut String, id: usize, index: usize, root: &str| {
        let row = &plan.routes[index];
        write!(js, "[{id},{},", q(plan.str(row.name))).unwrap();
        let params = if index == target_idx {
            boot.address = js.len();
            js.push_str("routeAddress()");
            &target_params
        } else {
            js.push_str(&q(&exact_location::url::canonical(plan.str(row.pattern))));
            &empty_params
        };
        write!(js, ",{},{params},'']", q(root)).unwrap();
    };
    let mut js = String::new();
    if boot.wrapped_shape {
        // Root visits own the first IDs, before the selected tab's descendants.
        let mut next = tabs.clone().count();
        js.push_str("routeShape({tabs:[");
        for (id, (idx, row)) in tabs.enumerate() {
            js.push_if(id > 0, ",");
            let name = plan.str(row.name);
            write!(js, "[{},[", q(name)).unwrap();
            let has_default = idx != root_idx || idx == chain[0];
            if has_default {
                visit(&mut js, id, idx, name);
            }
            if idx == root_idx {
                for (i, &page) in chain.iter().enumerate().skip(usize::from(has_default)) {
                    js.push_if(i > 0, ",");
                    visit(&mut js, next, page, name);
                    next += 1;
                }
            }
            js.push_str("]]");
        }
        write!(js, "],tab:{},next:{next}}})", q(root_name)).unwrap();
    } else {
        js.push_str("{stack:[");
        for (id, &idx) in chain.iter().enumerate() {
            js.push_if(id > 0, ",");
            visit(&mut js, id, idx, root_name);
        }
        write!(js, "],next:{}}}", chain.len()).unwrap();
    }
    Ok(js)
}

/// Another link can interrupt the first while its page is still visible. Update the
/// capture only if Back has returned to the source entry. Replacing it or handing
/// the capture to the router disables this listener’s capture for good.
pub(crate) fn leave(event: &str) -> String {
    format!("const key=navigation.currentEntry.key;\
if(r._left===undefined||r._left.key===key)r._left={event}.navigationType==='push'&&{{key,node:document.activeElement}};")
}

/// Emit the tiny inline synchronous `intercept()` + `currententrychange` shim for deferred
/// parallel loading of `regions/nav-<hash>.js` and destination/cold route chunks.
pub(crate) fn cold_nav_intercept(plan: &Plan) -> Result<String, String> {
    let authored = crate::routes::has_navigate_handler(plan);
    let action = pick(
        authored,
        "if(owner){owner._navigateRun({location:raw,stopPropagation(){}});return;}",
    );
    let owner_expr = crate::routes::link_owner(authored);
    let native = crate::routes::NATIVE_LINK;
    let external = crate::routes::external_guard(plan, "a");
    let leave = leave("event");
    let scroll = route_scroll::link_scroll(plan, "url");
    // A stamped fragment can need placement before the first link. A gesture while
    // the router loads cancels that placement without superseding a later link.
    let resume = pick(
        route_scroll::places(plan),
        "if(start.scope&&location.hash){const stop=new AbortController();\
for(const type of ['wheel','touchmove','pointerdown','keydown'])\
addEventListener(type,()=>regionNavSeq||=1,{capture:true,passive:true,signal:stop.signal});\
loadNav().catch(console.error).finally(()=>stop.abort());}",
    );
    // Only the accepted link owns the turn. A superseded handler can finish while the
    // next link is loading, or after Back has restored the source. When a file is missing, the
    // address is in place already. Assigning it would come back to this listener without end.
    Ok(format!(
        "function routeInput(raw,owner){{traversing='link';try{{{action}turn(()=>{{nav=routeMove('go',nav,raw)}});}}finally{{traversing=false;}}}}\
async function regionRunLink(event,url,a){{{owner_expr}const guess=regionUrlMap[url.pathname],seq=++regionNavSeq;\
try{{const [nm]=await Promise.all([loadNav(),guess?regionLoad(guess):null]);event.signal.throwIfAborted();if(seq===regionNavSeq)await nm.handleLink(event,url,owner,seq);}}\
catch(error){{if(!event.signal.aborted)location.reload();}}}}\
function regionEntryChange(e){{if(navMod)return navMod.onEntryChange(e);if(writing){{writing=false;return;}}record=null;if(e.navigationType!=='traverse')return;\
const seq=++regionNavSeq,guess=regionUrlMap[location.pathname];Promise.all([loadNav(),guess?regionLoad(guess):null]).then(([nm])=>{{if(seq===regionNavSeq&&!hidden)nm.onEntryChange(e);}},()=>{{if(seq===regionNavSeq&&!hidden)location.reload();}});}}\
navigation.addEventListener('navigate',event=>{{if(publishing||!r.isConnected||!event.canIntercept||event.hashChange||event.formData||event.sourceElement?.formMethod==='post'||event.downloadRequest!==null||!['push','replace'].includes(event.navigationType))return;\
const a=event.sourceElement?.closest('a');if(a?.matches('{native}'))return;\
const url=new URL(event.destination.url);if(url.origin!==location.origin)return;{external}\
{leave}event.intercept({{focusReset:'manual',scroll:{scroll},handler:()=>regionRunLink(event,url,a)}});\
}});\
navigation.addEventListener('currententrychange',regionEntryChange);{resume}{CHECK_ADDRESS}"
    ))
}

/// Build the raw body of the shared deferred navigation module `regions/nav-<hash>.js` from
/// the canonical `routes::prelude` + `routes::session` output, stripping only declarations
/// already owned by `cold_nav_core` and assigning live router hooks back into the session context.
pub(crate) fn build_nav_module(plan: &Plan) -> Result<String, String> {
    let full = crate::routes::session(
        plan,
        crate::routes::Session {
            // The first link can commit before the page stamps its own entry.
            cold_opener: crate::routes::split::modal_session(plan),
            deferred_local: no_delivery_routed(plan, false, false),
            ..Default::default()
        },
    )?;
    // Each section ends at the next declaration, which belongs to the next section.
    // Some templates have an alternate spelling. Prefer the first anchor if both exist.
    let mut rest = full.as_str();
    let mut take = |anchors: &[&str], name: &str| {
        let offset = anchors
            .iter()
            .find_map(|a| rest.find(a))
            .ok_or_else(|| format!("nav_module: missing {name}"))?;
        let (part, tail) = rest.split_at(offset);
        rest = tail;
        Ok::<_, String>(part)
    };
    // The codec prelude supplies routeURL, routeRows, urlDecode and urlEncode.
    // Preserve any prefix before scopeKey and keep routeAncestor with routeMove.
    let codec_part =
        crate::routes::prelude(plan, true, false) + take(&["const scopeKey="], "scopeKey")?;
    // In an app with a password, the rules that keep private rows out of history come next.
    let scope_part = take(&["function routeShape(", "const routeTop="], "routeTop")?;
    let (_, private_rules) = split_scope(scope_part)?;
    take(&["function routeMove("], "routeMove")?;
    // The first departure happens before this module loads, so its entry records no scope. The
    // visit that the page opened with comes back under its own ID all the same.
    let move_part = take(&["let nav="], "let nav")?
        .replacen("function routeMove(", "function _routeMove(", 1)
        .replace(
            "current().scope===routeScope",
            "(arrival===launch||current().scope===routeScope)",
        );

    // Keep native-pop and scroll locals without redeclaring the cold session's bindings.
    let mid_decls = take(&["function writeRecord("], "writeRecord")?;
    let mut local_decls = String::new();
    for (declared, locals) in [
        (
            "const requests=new Map(),opener=Symbol();",
            "let entry,pending;const requests=new Map(),opener=Symbol();",
        ),
        ("foreign,fresh={}", "let foreign,fresh={};"),
    ] {
        local_decls.push_if(mid_decls.contains(declared), locals);
    }

    let mut write_record_part = take(
        &["const start=current(),", "const routeAddress="],
        "routeAddress",
    )?
    .to_owned();
    take(&["function stamp("], "stamp")?;
    let mut stamp_part = take(
        &["try{const d=routeURL(", "try{\n  const d=routeURL("],
        "boot try",
    )?
    .to_owned();
    // The page opened before the codec, so Back or a link can bring another spelling of this
    // address. The new spelling keeps its part.
    stamp_part.patch(
        "published?url:url+location.hash",
        "url+(routeURL(routeAddress(),true).url===url?location.hash:'')",
    )?;
    take(&["function routeFocus(", "function routePath("], "focus")?;
    // The tail owns focus, scroll, commit, pop, entrychange and pageshow.
    let mut tail_part = rest.to_owned();
    tail_part.patch("function routeCommit(){", "function _routeCommit(){")?;
    // Convert `navigation.addEventListener('currententrychange',(...)=>{...});addEventListener('pageshow'`
    // into `const onEntryChange=(...)=>{...};addEventListener('pageshow'`.
    tail_part.patch(
        "navigation.addEventListener('currententrychange',(",
        "const onEntryChange=(",
    )?;
    tail_part.patch(
        "});addEventListener('pageshow'",
        "};addEventListener('pageshow'",
    )?;
    // Use local `_routeMove` inside `onEntryChange` and elsewhere in nav module.
    tail_part = tail_part.replace("routeMove(", "_routeMove(");

    // The cold page saved no router in its own entry. The one it started with finds that visit,
    // also at an address that the codec would write in another way. An interrupted link leaves
    // an entry without a router too, sometimes at the same address. The page's own entry is the
    // first one of this document.
    tail_part.patch(
        "txFrom=current().router;",
        "txFrom=current().router??(txRaw===launch.stack.at(-1)[2]&&navigation.entries().find(e=>e.sameDocument)===historyEntry()?launch:void 0);",
    )?;

    // Adoption skips the children of a kept block. Their markup can omit keys
    // or repeat one site key for several rows. Only the block itself has a row key.
    tail_part.after(
        "for(let key of path){",
        "if(typeof key==='number'){node=node?.children[key];continue;}",
    )?;
    let contexts = crate::routes::tab_contexts(plan);
    tail_part.push_if(contexts, &open_context(plan));
    let show = pick(contexts, "if(!published)turn(()=>{});");
    tail_part.push_script(
        "function routeTrace(node){
          const path=[];
          function trace(node){
            if(node===r)return;
            const parent=node.parentElement,kept=trace(parent);
            path.push(!kept&&node.dataset.k||[].indexOf.call(parent.children,node));
            return kept||node._row?.keep;
          }
          if(r.contains(node))trace(node);
          return path;
        }
        let left=r._left;
        r._left=false;
        if(left){
          const {key,node}=left;
          left={key,publication:scopeKey,at:Date.now(),focus:routeTrace(node),focusVisit:routeTop()[0]",
    );
    tail_part.patch("routePath(node);", "routeTrace(node);")?;
    // Back can recreate a visit with a new ID. Its frame identifies which key to update.
    let frames = tail_part.contains("focusFrame:routeOwner(node)");
    tail_part.push_str(choose(
        frames,
        ",focusFrame:routeOwner(node)",
        ",focusFrame:null",
    ));

    let boxes = route_scroll::scroll_kinds(plan);
    let places = route_scroll::places(plan);
    let private = tail_part.contains("savePaths(");
    if places {
        let node =
            crate::routes::select_template(route_scroll::SCROLL_NODE, "frame-record", frames);
        let (nodes, ..) = route_scroll::capture_nodes(plan, &boxes, None, &node, false);
        tail_part +=
            &format!(",scroll:{{visit:routeTop()[0],window:[scrollX,scrollY],nodes:{nodes}}}");
    }
    tail_part.push_str("};}");
    if places {
        tail_part.push_str("if(!regionNavSeq&&!hidden)routeScrollRestore(true);");
    }
    // The page left its own entry before this module loaded, and only the current entry can be
    // written. Every entry that this document writes carries the capture until Back takes it, so
    // it outlives a reload. History never holds the path of a private row.
    let public_scroll = pick(
        places,
        ",scroll:{...left.scroll,nodes:left.scroll.nodes.filter(([path])=>publicPath(path))}",
    );
    let public = format!("{{...left,focus:publicPath(left.focus)?left.focus:[]{public_scroll}}}");
    write_record_part.patch(
        "...old,...fields",
        &format!(
            "...old,...!fields.router&&{{at:Date.now()}},...fields,...left&&{{left:{}}}",
            choose(private, public.as_str(), "left")
        ),
    )?;
    // The newest capture of the entry wins: its own, or that of a document that left it before
    // the router loaded.
    let save = choose(private, "savePaths", "writeRecord");
    let read = choose(private, "entryPaths()", "current()");
    let scroll = pick(!boxes.is_empty(), ",scroll");
    tail_part.patch(
        "let node=routeNode(record.focus",
        &format!(
            "const key=historyEntry().key,\
from=left?.key===key?left:navigation.entries().map(e=>e.getState()?.left).filter(l=>l?.key===key&&l.publication===scopeKey&&!(l.at<=record.at)).sort((a,b)=>b.at-a.at)[0];\
if(from){{const {{focus,focusVisit,focusFrame{scroll}}}=from;if(from===left)left=null;\
{save}({{focus,focusVisit,focusFrame{scroll}}});record={read};}}\
let node=routeNode(record.focus"
        ),
    )?;

    let href_code = crate::routes::href_helper(plan)?.replacen(
        "function routeHref(",
        "function _routeHref(",
        1,
    );

    Ok(format!(
        "(()=>{{let launch=nav;{codec_part}{private_rules}{local_decls}{move_part}{write_record_part}{stamp_part}{tail_part}{href_code}\
routeMove=_routeMove;routeHref=_routeHref;routeCommitFn=_routeCommit;\
return {{async handleLink(event,url,owner,seq){{let destination;try{{destination=routeURL(url.pathname+url.search).url;}}catch(error){{event.preventDefault?.();routeInput(url.pathname+url.search,owner);return;}}const target=routeURL(destination).row.name;await regionLoad(target);event.signal.throwIfAborted();if(seq!==regionNavSeq)return;routeInput(destination,owner);}},onEntryChange,\
check(){{if(routeTop()[2]===routeAddress())try{{routeURL(routeAddress(),true);}}catch(refusal){{r.textContent=JSON.stringify(refusal);return;}}{show}}}}};}})()"
    ))
}

/// The router before it opens an address.
pub(crate) fn empty_router(plan: &Plan) -> &'static str {
    choose(
        crate::routes::expanded(plan),
        "routeShape({tabs:[],tab:'',next:0})",
        "{stack:[],next:0}",
    )
}

/// Open the page's address again in the tab that `_context` names, unless its history entry has a
/// router. The first commit of the page then follows, in `check`. A link or Back that brought this
/// module has left the address and commits the page that it opens.
fn open_context(plan: &Plan) -> String {
    let empty = empty_router(plan);
    format!(
        "{{const at=launch.stack.at(-1)[2];if(at.includes('?')&&start.router?.stack?.at(-1)?.[2]!==at)try{{\
const d=routeURL(at,true),left=at!==routeAddress();published=undefined;launch=nav=_routeMove('open',{empty},d.url,d);if(left)published=nav;\
}}catch{{}}}}"
    )
}

/// Build the JSON literal mapping literal and small static-pages route URLs to route names
/// for 1-RTT parallel chunk discovery inside the inline `navigate` intercept shim.
pub(crate) fn literal_url_map_json(plan: &Plan) -> String {
    let mut map: std::collections::BTreeMap<String, &str> = std::collections::BTreeMap::new();
    for row in &plan.routes {
        if !row.notfound {
            let pat = plan.str(row.pattern);
            let name = plan.str(row.name);
            if !pat.contains(':') {
                map.insert(exact_location::url::canonical(pat), name);
            } else if let Ok(docs) = crate::static_pages::expand_route_documents(plan, row) {
                if docs.len() <= 32 {
                    for (url, _) in docs {
                        map.insert(url, name);
                    }
                }
            }
        }
    }
    crate::sanitize::escape_inline_script(&serde_json::to_string(&map).unwrap())
}

/// Tree-shake unused top-level fields of folded constant record derives (e.g., `data` tables)
/// strictly for the route selected in `plan.facts.route_arms`.
///
/// Only prunes a folded derive `id` when every reachable bytecode occurrence of `LoadDerive(id)`
/// in the route's active non-folded closure is immediately followed by `Opcode::Field(idx)`.
/// Unused field slots are replaced with `0` so every live field index stays unchanged.
pub(crate) fn prune_constant_record_fields(
    plan: &Plan,
    runner: &exact_core_engine::DevStyleSnapshot,
    folded: &mut BTreeMap<u32, String>,
) {
    if !plan.facts.tx_split || plan.facts.route_arms.is_none() || folded.is_empty() {
        return;
    }
    let mut queue = crate::regions::codes(plan);
    queue.extend(plan.slots.iter().map(|s| s.init));
    active::extend_async_inputs(plan, &mut queue);
    for d in &plan.derives {
        if d.owner.is_none() && crate::derive::validation_candidate(plan, d.body) {
            queue.push(d.body);
        }
    }

    let mut seen_derives = BTreeSet::new();
    let mut used_fields = BTreeMap::<u32, BTreeSet<usize>>::new();
    let mut escaped = BTreeSet::new();
    while let Some(code) = queue.pop() {
        let Ok(ops) = crate::plan::decode(plan, code) else {
            return;
        };
        for (idx, ins) in ops.iter().enumerate() {
            if ins.op != Opcode::LoadDerive {
                continue;
            }
            let did = ins.args[0] as u32;
            if !folded.contains_key(&did) {
                if seen_derives.insert(did) {
                    queue.extend(plan.derives.get(did as usize).map(|d| d.body));
                }
            } else if let Some(next) = ops.get(idx + 1).filter(|op| op.op == Opcode::Field) {
                let field = next.args[0] as usize;
                used_fields.entry(did).or_default().insert(field);
            } else {
                escaped.insert(did);
            }
        }
    }

    use crate::resource::js_value;
    use exact_plan::Value;
    for (did, used) in used_fields {
        if escaped.contains(&did) {
            continue;
        }
        let name = plan.str(plan.derives[did as usize].name);
        let Some(Value::Record(fields)) = runner.derive(name) else {
            continue;
        };
        if used.len() >= fields.len() {
            continue;
        }
        let fields = fields.iter().enumerate().map(|(i, value)| {
            if used.contains(&i) {
                value.clone()
            } else {
                Value::Number(0.0)
            }
        });
        let literal = folded.get_mut(&did).unwrap();
        if let Some(shorter) =
            js_value(&Value::Record(fields.collect())).filter(|s| s.len() < literal.len())
        {
            *literal = shorter;
        }
    }
}

/// True when sibling mutation bodies (request builders, JSON decoders, `then` continuations)
/// can be hoisted out of cold `tx_split` documents into sibling `regions/<hash>.js` chunks
/// while keeping the complete root slot table and stub `mutations[]` rows intact.
fn hoist_mutations_eligible(plan: &Plan, development: bool) -> bool {
    plan.facts.tx_split
        && newest_only_no_resources(plan, development)
        && plan.facts.route_arms.is_some()
        && plan.mutations.len() > 1
}

#[derive(Default)]
struct RouteRequests {
    mutations: BTreeSet<usize>,
    fetches: BTreeSet<usize>,
}

/// Include sends reached transitively through mutation handlers.
fn route_requests(plan: &Plan) -> RouteRequests {
    let mut reached = RouteRequests::default();
    let roots = crate::regions::codes_with_timer_actions(plan);
    active::visit(plan, roots, |ops, pending| {
        for ins in ops.iter().filter(|i| i.op == Opcode::Send) {
            let m = ins.args[0] as usize;
            let name = plan.str(exact_plan::StrId(ins.args[1] as u32));
            if let Some(index) = crate::resource::sources::fetch_index(plan, name) {
                reached.fetches.insert(index);
            }
            if reached.mutations.insert(m) {
                pending.extend(plan.mutation_arms(m).map(|id| plan.action(id).body));
            }
        }
    });
    reached
}

fn request_factory(plan: &Plan, fetch: &exact_plan::FetchesRow) -> Result<String, String> {
    let request = crate::mutation::request(plan, fetch)?;
    Ok(crate::admission::auth::factory(plan, fetch, request))
}

fn mutation_handler(
    plan: &Plan,
    census: &mut crate::census::Census,
    index: usize,
    action: Option<exact_plan::ActionsId>,
    reply_slot: Option<u32>,
) -> String {
    let Some(id) = action else {
        return "null".into();
    };
    let owner = plan.slot(plan.mutations[index].slot).owner;
    let mut scope = crate::expr::Scope::at_arm(plan, owner);
    scope.instances = owner.is_some();
    scope.reply_slot = reply_slot;
    // The handler takes the row list of a routed page. No view function binds `v` around it.
    scope.flat = scope.uses_route_frames(plan);
    let body = census.action_expression(plan, id, &scope, &format!("mutation:{index}"));
    let params = match (
        plan.action(id).params.len,
        crate::window_mode::argument(plan),
    ) {
        (0, mode) => mode,
        (_, "") => choose(plan.has_send_keys(), "p0,p1", "p0"),
        _ => choose(plan.has_send_keys(), "p0,p1,mode", "p0,mode"),
    };
    let key = if plan.mutation_status(index).is_some() {
        format!(
            "k,[{}],",
            crate::shapes::environment(plan, &scope).join(",")
        )
    } else {
        String::new()
    };
    format!("({key}{params})=>{{{body}}}")
}

/// Compare the complete handlers with only their own result reads marked.
/// A local mutation still needs the frame of its instance.
fn reply_callbacks(
    plan: &Plan,
    census: &mut crate::census::Census,
    development: bool,
    reached: &[u32],
    route: Option<&RouteRequests>,
    js: &mut String,
) -> Result<Vec<String>, String> {
    let mut callbacks = vec![String::new(); plan.mutations.len()];
    let mut groups = BTreeMap::<String, Vec<(usize, usize)>>::new();
    for (index, row) in plan.mutations.iter().enumerate() {
        if route.is_some_and(|r| !r.mutations.contains(&index)) {
            continue;
        }
        let share = !development && plan.mutations.len() > 1 && plan.slot(row.slot).owner.is_none();
        let body = mutation_handler(plan, census, index, row.then, share.then_some(row.slot.0));
        if !share || !body.contains(crate::expr::REPLY_READ) {
            callbacks[index] = body;
            continue;
        }
        let slot = reached
            .binary_search(&row.slot.0)
            .map_err(|_| "mutation slot")?;
        groups.entry(body).or_default().push((index, slot));
    }
    for (body, callers) in groups {
        let first = callers[0].0;
        if callers.len() > 1 {
            // Read at the original point, even in a deferred write. Each
            // mutation still owns its queue and its result.
            let name = format!("$a{first}");
            let declaration = format!(
                ",{name}=$v=>{}",
                body.replace(crate::expr::REPLY_READ, "$v()")
            );
            let reads = body.matches(crate::expr::REPLY_READ).count();
            let mut inline = 0;
            let mut shared = declaration.len();
            for &(index, slot) in &callers {
                let binding = format!("s{slot}");
                inline += body.len() + reads * (binding.len() - 1);
                callbacks[index] = format!("{name}(()=>{binding})");
                shared += callbacks[index].len();
            }
            if shared < inline {
                js.push_str(&declaration);
                continue;
            }
        }
        for (index, slot) in callers {
            callbacks[index] = body.replace(crate::expr::REPLY_READ, &format!("s{slot}"));
        }
    }
    Ok(callbacks)
}

/// Emit `const sources=[...],resources=[...],mutations=[...` tables, applying
/// sibling-mutation hoisting on eligible cold `tx_split` documents.
/// Returns `true` if any resource uses reply sources.
pub(crate) fn emit_source_tables(
    plan: &Plan,
    development: bool,
    reached: &[u32],
    page: &crate::projection::Page,
    census: &mut crate::census::Census,
    js: &mut String,
    direct: bool,
) -> Result<bool, String> {
    let route = hoist_mutations_eligible(plan, development).then(|| route_requests(plan));
    let mut reply_source = false;
    let mut sources_js = String::from("const sources=[");
    for (index, f) in plan.fetches.iter().enumerate() {
        if route.as_ref().is_some_and(|r| !r.fetches.contains(&index)) {
            sources_js.push_str("null");
        } else if page.request_head.sources.contains(&index) {
            sources_js.push_str(&format!("formatters[{index}]"));
        } else {
            sources_js.push_str(&request_factory(plan, f)?);
        }
        sources_js.push(',');
    }
    let mut resource_rows: Vec<String> = Vec::with_capacity(plan.resources.len());
    for (i, row) in plan.resources.iter().enumerate() {
        use crate::resource::sources;
        let mut scalar = false;
        let emitted = if let Some(page) = plan.pagination(exact_plan::ResourcesId(i as u32)) {
            reply_source |= !crate::app_data::esm::resource(plan, row);
            sources::paginated_row(plan, page)?
        } else if sources::platform(plan, row) {
            sources::platform_row(plan, row)?
        } else if crate::world::resource(plan, row) {
            crate::world::resource_row(plan, row)?
        } else if crate::modules::resource(plan, row) {
            reply_source = true;
            crate::modules::local::resource_row(plan, row)?
        } else if crate::app_data::esm::resource(plan, row) {
            crate::app_data::esm::resource_row(plan, row)?
        } else {
            reply_source = true;
            // Issue scalar and page requests in declaration order before item members.
            if sources::keyed(plan) && (plan.resource_pages.is_empty() || !row.each.is_empty()) {
                sources::keyed_row(plan, row)?
            } else {
                scalar = true;
                sources::scalar_row(plan, row, direct)?
            }
        };
        resource_rows.push(emitted);
        let key = format!("resource {i}");
        if !scalar || !census.drops(&key) {
            census.record(key, "script");
        }
    }
    // Account changes reset every mutation, including on a read-only account page.
    let emit_mutations =
        !(crate::resource::sources::read_only(plan) && !crate::admission::auth::declared(plan));
    let mut mutation_rows: Vec<String> = Vec::new();
    let mut shared = String::new();
    if emit_mutations {
        mutation_rows.reserve(plan.mutations.len());
        let callbacks = reply_callbacks(
            plan,
            census,
            development,
            reached,
            route.as_ref(),
            &mut shared,
        )?;
        for (mutation_id, row) in plan.mutations.iter().enumerate() {
            let slot = reached
                .binary_search(&row.slot.0)
                .map_err(|_| "mutation slot")?;
            if route
                .as_ref()
                .is_some_and(|r| !r.mutations.contains(&mutation_id))
            {
                mutation_rows.push(format!(
                    "{{get value(){{return s{slot}}},set value(v){{s{slot}=v}},pending:false,failure:null,active:[],then:null,due:Infinity}}"
                ));
                continue;
            }
            let mut handlers = format!("then:{}", callbacks[mutation_id]);
            if let Some([pending, failure]) = plan.mutation_status(mutation_id) {
                let at = |id| reached.binary_search(&id).map_or(-1, |i| i as i64);
                handlers.push_str(&format!(
                    ",slots:[{slot},{},{}]",
                    at(pending.0),
                    at(failure.0)
                ));
            }
            handlers.push_if(plan.receives_replies(mutation_id), ",takes:true");
            let failure = plan.failure_action(mutation_id);
            if failure.is_some() || plan.receives_replies(mutation_id) {
                let failed = mutation_handler(plan, census, mutation_id, failure, None);
                handlers.push_str(&format!(",completed:[],failed:{failed}"));
            }
            let id = exact_plan::MutationsId(mutation_id as u32);
            if plan.send_key_type(id).is_some() {
                handlers.push_str(",keys:[]");
            }
            let dec = mutation_decoder(plan, mutation_id)?;
            let mut row_js = mutation_row(plan, development, row, slot, &handlers, &dec);
            if row_js.ends_with(',') {
                row_js.pop();
            }
            mutation_rows.push(row_js);
        }
    }
    let hoisted = intern_source_table_closures(&mut resource_rows, &mut mutation_rows);
    js.push_str(&hoisted);
    js.push_str(&sources_js);
    js.push_str("],resources=[");
    for row in &resource_rows {
        js.push_str(row);
        js.push(',');
    }
    if emit_mutations {
        js.push(']');
        js.push_str(&shared);
        js.push_str(",mutations=[");
        for row in &mutation_rows {
            js.push_str(row);
            js.push(',');
        }
    }
    Ok(reply_source)
}

/// Extract exact top-level `field:<value>` spans from a single-line JS object literal `{...}`
/// for pure structural closure fields (`decode`, `gate`, `args`).
fn top_level_field_span(obj: &str, target: &str) -> Option<(usize, usize)> {
    let bytes = obj.as_bytes();
    if bytes.first() != Some(&b'{') || bytes.last() != Some(&b'}') {
        return None;
    }
    let mut depth = 0usize;
    let mut in_str: Option<u8> = None;
    let mut esc = false;
    let mut start = 1usize;
    let end = bytes.len() - 1;
    for i in 1..=end {
        let at_end = i == end;
        let c = if at_end { b',' } else { bytes[i] };
        if let Some(q) = in_str {
            if esc {
                esc = false;
            } else if c == b'\\' {
                esc = true;
            } else if c == q {
                in_str = None;
            }
            continue;
        }
        if !at_end && matches!(c, b'"' | b'\'' | b'`') {
            in_str = Some(c);
            continue;
        }
        if !at_end {
            match c {
                b'{' | b'[' | b'(' => depth += 1,
                b'}' | b']' | b')' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        if c == b',' && depth == 0 {
            let field = &obj[start..i];
            if let Some(rest) = field.strip_prefix(target) {
                if rest.starts_with(':') {
                    return Some((start + target.len() + 1, i));
                }
            }
            start = i + 1;
        }
    }
    None
}

/// Intern exact repeated structural closures (`decode`, `gate`, `args`) across `resources` and
/// `mutations` rows when net UTF-8 bytes strictly decrease. Preserves every row index, evaluation
/// order, cache scope, diagnostic message, and runtime semantics.
fn intern_source_table_closures(
    resource_rows: &mut [String],
    mutation_rows: &mut [String],
) -> String {
    // Exclude `platform`: runtime mutates per-row fields (`observed`, `sequence`, `gateFrom`, `gateKey`) directly on `row.platform`.
    const FIELDS: &[&str] = &["decode", "gate", "args"];
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for row in resource_rows.iter().chain(mutation_rows.iter()) {
        for &field in FIELDS {
            if let Some((lo, hi)) = top_level_field_span(row, field) {
                let val = &row[lo..hi];
                if val.len() >= 18 {
                    *counts.entry(val.to_owned()).or_default() += 1;
                }
            }
        }
    }
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    let mut defs = String::new();
    let mut next_id = 0usize;
    for (val, count) in counts {
        if count < 2 {
            continue;
        }
        let name = format!("$rd{next_id}");
        // Declaration cost: `name=val,` (plus 6 B `const ` amortized once) vs `(count-1)*val.len() - count*name.len()`.
        let saved = (count - 1) * val.len();
        let declaration = if defs.is_empty() { "const ".len() } else { 0 };
        let overhead = (count + 1) * name.len() + 2 + declaration;
        if saved <= overhead {
            continue;
        }
        if defs.is_empty() {
            defs.push_str("const ");
        } else {
            defs.push(',');
        }
        defs.push_str(&name);
        defs.push('=');
        defs.push_str(&val);
        names.insert(val, name);
        next_id += 1;
    }
    if defs.is_empty() {
        return defs;
    }
    defs.push(';');
    for row in resource_rows.iter_mut().chain(mutation_rows.iter_mut()) {
        let mut edits: Vec<(usize, usize, &str)> = Vec::new();
        for &field in FIELDS {
            if let Some((lo, hi)) = top_level_field_span(row, field) {
                if let Some(name) = names.get(&row[lo..hi]) {
                    edits.push((lo, hi, name.as_str()));
                }
            }
        }
        if edits.is_empty() {
            continue;
        }
        edits.sort_by_key(|e| std::cmp::Reverse(e.0));
        for (lo, hi, name) in edits {
            row.replace_range(lo..hi, name);
        }
    }
    defs
}

/// Emit `regionRegisterMutations(srcs, muts);` inside a sibling `regions/<hash>.js` module for
/// every source and mutation reachable from that route.
pub(crate) fn emit_sibling_mutation_registration(
    plan: &Plan,
    census: &mut crate::census::Census,
    common: &BTreeSet<String>,
) -> Result<String, String> {
    if !newest_only_no_resources(plan, false) || plan.mutations.len() <= 1 {
        return Ok(String::new());
    }
    let route = route_requests(plan);
    if route.mutations.is_empty() && route.fetches.is_empty() {
        return Ok(String::new());
    }
    let mut srcs = Vec::new();
    for fi in route.fetches {
        let req_js = request_factory(plan, &plan.fetches[fi])?;
        srcs.push(format!("[{fi},{req_js}]"));
    }
    let mut muts = Vec::new();
    for m in route.mutations {
        let row = &plan.mutations[m];
        let dec = mutation_decoder(plan, m)?;
        let then_fn = mutation_handler(plan, census, m, row.then, None);
        muts.push(format!("[{m},{dec},{then_fn}]"));
    }
    let mut registration = format!(
        "regionRegisterMutations([{}],[{}]);",
        srcs.join(","),
        muts.join(",")
    );
    // A route can open from any document, including one with no mutation handlers.
    for (name, used) in [
        ("scalar", &plan.facts.scalar_decoder),
        ("array", &plan.facts.array_decoder),
    ] {
        if used.get() && !common.contains(name) {
            let source = include_str!("mutation.js");
            let start = source.find(&format!("function {name}(")).expect("decoder");
            let decoder = source[start..].split("/*}else{*/").next();
            registration
                .extend(decoder.map(|js| crate::resource::sources::engine_words(plan, js.into())));
        }
    }
    Ok(registration)
}

#[cfg(test)]
#[path = "tx_opt_tests.rs"]
mod tests;
